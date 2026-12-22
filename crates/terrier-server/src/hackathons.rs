use std::collections::BTreeMap;

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    routing::{get, patch, post},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, QueryFilter, Set,
    SqlErr, Statement, entity::prelude::DateTimeWithTimeZone,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    audit::{Audit, Scope},
    audited,
    auth::{
        current_user::CurrentUser,
        policy::{
            Auth, EditHackathon, HackathonAccess, InstanceAdmin, active_hackathon, hackathon_access,
        },
    },
    entities::{
        hackathon, organizer,
        sea_orm_active_enums::{Capability, HackathonRole},
        user_hackathon_role,
    },
    error::{ApiError, ErrorResponse},
    files::{FileField, FileFields, default_file_fields, parse_file_fields, validate_file_fields},
    forms::{Form, is_key},
    state::AppState,
};

#[derive(OpenApi)]
#[openapi(paths(create, read, update))]
pub struct HackathonApiDoc;

const MAX_CONFIRMATION_WINDOW_DAYS: i32 = 365;

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Settings {
    name: String,
    description: String,
    location: String,
    contact_email: String,
    /// Optional HTTPS URL for the event's bug report form.
    bug_report_url: Option<String>,
    max_team_size: i32,
    max_participants: i32,
    #[schema(value_type = String, format = DateTime)]
    application_deadline: DateTimeWithTimeZone,
    #[schema(value_type = String, format = DateTime)]
    team_formation_deadline: DateTimeWithTimeZone,
    #[schema(value_type = String, format = DateTime)]
    submission_deadline: DateTimeWithTimeZone,
    /// The application form. See `Form` for the format.
    #[schema(value_type = Form)]
    application_schema: Value,
    /// Upload rules keyed by application field. Omitted fields default to PDFs up to 5 MB.
    #[serde(default = "default_file_fields")]
    #[schema(value_type = BTreeMap<String, FileField>)]
    file_fields: FileFields,
    /// When accepted applicants must confirm attendance, as a fixed date for everyone.
    /// Set at most one of this and `confirmation_window_days`; omit both for no deadline.
    #[serde(default)]
    #[schema(value_type = Option<String>, format = DateTime)]
    confirmation_deadline: Option<DateTimeWithTimeZone>,
    /// Days after acceptance that each applicant has to confirm attendance.
    #[serde(default)]
    confirmation_window_days: Option<i32>,
    /// Whether applicants can edit a submitted application while it is under review.
    /// Omit to retain the current setting on update. Defaults to true on create.
    allow_application_edits: Option<bool>,
    /// Whether recording a decision locks edits before it is released.
    /// Omit to retain the current setting on update. Defaults to false on create.
    lock_application_edits_on_decision: Option<bool>,
    /// Allow managers to record new travel requests from submitted applications.
    /// Defaults to false on create. Omit on update to keep the existing setting.
    allow_travel_requests: Option<bool>,
    /// Question ID used to detect travel requests. An empty string uses recorded requests only. Omit on update to retain the current question.
    travel_request_question: Option<String>,
    /// Choice option IDs that request travel funding. An empty list clears the options.
    travel_request_options: Option<Vec<String>>,
    /// IANA time zone for the event. Omit to retain the current setting on update.
    /// Defaults to America/New_York on create.
    time_zone: Option<String>,
}

impl Settings {
    fn validate(&self) -> Result<(), ApiError> {
        let mut errors = BTreeMap::new();
        for (field, value) in [
            ("name", &self.name),
            ("description", &self.description),
            ("location", &self.location),
            ("contact_email", &self.contact_email),
        ] {
            if value.trim().is_empty() || value.chars().count() > 255 {
                errors.insert(
                    format!("settings.{field}"),
                    "Use 1 to 255 characters.".into(),
                );
            }
        }
        if let Some(link) = &self.bug_report_url
            && !url::Url::parse(link).is_ok_and(|url| {
                link.starts_with("https://")
                    && link.len() <= 2048
                    && !link.chars().any(char::is_whitespace)
                    && url.host().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
            })
        {
            errors.insert(
                "settings.bug_report_url".into(),
                "Enter a valid HTTPS URL.".into(),
            );
        }
        if self.max_team_size <= 0 || self.max_team_size > self.max_participants {
            errors.insert(
                "settings.max_team_size".into(),
                "Use a positive size that fits within the participant limit.".into(),
            );
        }
        if self.application_deadline > self.team_formation_deadline
            || self.team_formation_deadline > self.submission_deadline
        {
            errors.insert(
                "settings.application_deadline".into(),
                "Set the application, team formation, and submission deadlines in order.".into(),
            );
        }
        match Form::parse(&self.application_schema) {
            Ok(form) => {
                for (path, message) in form.check_file_questions(&self.file_fields) {
                    errors.insert(format!("settings.application_schema.{path}"), message);
                }
            }
            Err(form_errors) => {
                for (path, message) in form_errors {
                    let key = if path.is_empty() {
                        "settings.application_schema".into()
                    } else {
                        format!("settings.application_schema.{path}")
                    };
                    errors.insert(key, message);
                }
            }
        }
        if self
            .travel_request_question
            .as_deref()
            .is_some_and(|id| !id.is_empty() && !is_key(id))
        {
            errors.insert(
                "settings.travel_request_question".into(),
                "Choose a valid question ID.".into(),
            );
        }
        if self.travel_request_options.as_ref().is_some_and(|options| {
            let mut unique = std::collections::BTreeSet::new();
            options.iter().any(|id| !is_key(id) || !unique.insert(id))
        }) {
            errors.insert(
                "settings.travel_request_options".into(),
                "Choose distinct travel request options.".into(),
            );
        }
        if self.confirmation_deadline.is_some() && self.confirmation_window_days.is_some() {
            errors.insert(
                "settings.confirmation_deadline".into(),
                "Choose a fixed date or a number of days, not both.".into(),
            );
        }
        if self
            .confirmation_deadline
            .is_some_and(|deadline| deadline < self.application_deadline)
        {
            errors.insert(
                "settings.confirmation_deadline".into(),
                "Set the confirmation deadline after applications close.".into(),
            );
        }
        if self
            .confirmation_window_days
            .is_some_and(|days| !(1..=MAX_CONFIRMATION_WINDOW_DAYS).contains(&days))
        {
            errors.insert(
                "settings.confirmation_window_days".into(),
                format!("Use 1 to {MAX_CONFIRMATION_WINDOW_DAYS} days."),
            );
        }
        if self.time_zone.as_deref().is_some_and(|zone| {
            zone.is_empty() || zone.trim() != zone || jiff::tz::TimeZone::get(zone).is_err()
        }) {
            errors.insert(
                "settings.time_zone".into(),
                "Enter a valid IANA time zone.".into(),
            );
        }
        validate_file_fields(&self.file_fields, &mut errors);
        if !errors.is_empty() {
            return Err(ApiError::Validation(errors));
        }
        Ok(())
    }

    /// Whether everything except the application form and its upload rules equals `current`.
    fn matches_except_form(&self, current: &hackathon::Model) -> bool {
        let (travel_question, travel_options) = travel_request_rule(
            &current.reimbursement_categories,
            &current.application_schema,
        )
        .unwrap_or_default();
        self.name == current.name
            && self.description == current.description
            && self.location == current.location
            && self.contact_email == current.contact_email
            && self.bug_report_url == current.bug_report_url
            && self.max_team_size == current.max_team_size
            && self.max_participants == current.max_participants
            && self.application_deadline == current.application_deadline
            && self.team_formation_deadline == current.team_formation_deadline
            && self.submission_deadline == current.submission_deadline
            && self.confirmation_deadline == current.confirmation_deadline
            && self.confirmation_window_days == current.confirmation_window_days
            && self
                .time_zone
                .as_ref()
                .is_none_or(|zone| *zone == current.time_zone)
            && self
                .allow_application_edits
                .is_none_or(|allowed| allowed == current.allow_application_edits)
            && self
                .lock_application_edits_on_decision
                .is_none_or(|lock| lock == current.lock_application_edits_on_decision)
            && self.allow_travel_requests.is_none_or(|allow| {
                allow == travel_requests_allowed(&current.reimbursement_categories)
            })
            && self
                .travel_request_question
                .as_deref()
                .is_none_or(|id| id == travel_question)
            && self
                .travel_request_options
                .as_ref()
                .is_none_or(|options| options.iter().map(String::as_str).eq(travel_options))
    }

    fn apply(self, model: &mut hackathon::ActiveModel) -> Result<(), ApiError> {
        model.name = Set(self.name);
        model.description = Set(self.description);
        model.location = Set(self.location);
        model.contact_email = Set(self.contact_email);
        model.bug_report_url = Set(self.bug_report_url);
        model.max_team_size = Set(self.max_team_size);
        model.max_participants = Set(self.max_participants);
        model.application_deadline = Set(self.application_deadline);
        model.team_formation_deadline = Set(self.team_formation_deadline);
        model.submission_deadline = Set(self.submission_deadline);
        model.application_schema = Set(self.application_schema);
        model.confirmation_deadline = Set(self.confirmation_deadline);
        model.confirmation_window_days = Set(self.confirmation_window_days);
        if let Some(allowed) = self.allow_application_edits {
            model.allow_application_edits = Set(allowed);
        }
        if let Some(lock) = self.lock_application_edits_on_decision {
            model.lock_application_edits_on_decision = Set(lock);
        }
        if self.allow_travel_requests.is_some()
            || self.travel_request_question.is_some()
            || self.travel_request_options.is_some()
        {
            let mut categories = model
                .reimbursement_categories
                .take()
                .unwrap_or_else(|| json!({}));
            let enabled = self
                .allow_travel_requests
                .filter(|allow| *allow != travel_requests_allowed(&categories));
            let question = self
                .travel_request_question
                .filter(|id| id != stored_travel_question(&categories));
            let options = self
                .travel_request_options
                .or_else(|| question.as_ref().map(|_| Vec::new()));
            let options = options.filter(|options| {
                !options
                    .iter()
                    .map(String::as_str)
                    .eq(stored_travel_options(&categories))
            });
            if enabled.is_some() || question.is_some() || options.is_some() {
                let travel = categories
                    .as_object_mut()
                    .context("invalid reimbursement categories")
                    .map_err(ApiError::Internal)?
                    .entry("travel")
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                    .context("invalid travel reimbursement category")
                    .map_err(ApiError::Internal)?;
                if let Some(enabled) = enabled {
                    travel.insert("enabled".into(), json!(enabled));
                }
                if let Some(question) = question {
                    travel.insert("request_question".into(), json!(question));
                }
                if let Some(options) = options {
                    travel.insert("request_options".into(), json!(options));
                }
            }
            model.reimbursement_categories = Set(categories);
        }
        if let Some(zone) = self.time_zone {
            model.time_zone = Set(zone);
        }
        model.file_fields = Set(serde_json::to_value(self.file_fields)
            .context("serialize file fields")
            .map_err(ApiError::Internal)?);
        Ok(())
    }
}

pub(crate) fn travel_requests_allowed(categories: &Value) -> bool {
    categories.pointer("/travel/enabled") == Some(&Value::Bool(true))
}

fn stored_travel_question(categories: &Value) -> &str {
    categories
        .pointer("/travel/request_question")
        .and_then(Value::as_str)
        .unwrap_or("travel_reimbursement")
}

fn stored_travel_options(categories: &Value) -> impl Iterator<Item = &str> {
    categories
        .pointer("/travel/request_options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

pub(crate) fn travel_request_rule<'a>(
    categories: &'a Value,
    schema: &'a Value,
) -> Option<(&'a str, Vec<&'a str>)> {
    let question = stored_travel_question(categories);
    if question.is_empty() {
        return None;
    }
    let field = schema
        .get("sections")?
        .as_array()?
        .iter()
        .filter_map(|section| section.get("rows")?.as_array())
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
        .find(|field| field.get("id").and_then(Value::as_str) == Some(question))?;
    match field.get("type")?.as_str()? {
        "checkbox" => Some((question, Vec::new())),
        "single_choice" | "dropdown" | "multi_choice" => {
            let choices = field.get("options")?.as_array()?;
            let options = stored_travel_options(categories)
                .filter(|id| {
                    choices
                        .iter()
                        .any(|option| option.get("id").and_then(Value::as_str) == Some(id))
                })
                .collect::<Vec<_>>();
            (!options.is_empty()).then_some((question, options))
        }
        _ => None,
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CreateHackathon {
    slug: String,
    settings: Settings,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct UpdateHackathon {
    version: i32,
    settings: Option<Settings>,
    is_active: Option<bool>,
}

#[derive(Serialize, ToSchema)]
struct Hackathon {
    slug: String,
    version: i32,
    is_active: bool,
    settings: Settings,
}

impl TryFrom<hackathon::Model> for Hackathon {
    type Error = ApiError;

    fn try_from(model: hackathon::Model) -> Result<Self, ApiError> {
        let (travel_question, travel_options) =
            travel_request_rule(&model.reimbursement_categories, &model.application_schema)
                .unwrap_or_default();
        let travel_question = travel_question.to_owned();
        let travel_options = travel_options.into_iter().map(str::to_owned).collect();
        Ok(Self {
            slug: model.slug,
            version: model.version,
            is_active: model.is_active,
            settings: Settings {
                name: model.name,
                description: model.description,
                location: model.location,
                contact_email: model.contact_email,
                bug_report_url: model.bug_report_url,
                max_team_size: model.max_team_size,
                max_participants: model.max_participants,
                application_deadline: model.application_deadline,
                team_formation_deadline: model.team_formation_deadline,
                submission_deadline: model.submission_deadline,
                application_schema: model.application_schema,
                file_fields: parse_file_fields(model.file_fields)?,
                confirmation_deadline: model.confirmation_deadline,
                confirmation_window_days: model.confirmation_window_days,
                allow_application_edits: Some(model.allow_application_edits),
                lock_application_edits_on_decision: Some(model.lock_application_edits_on_decision),
                allow_travel_requests: Some(travel_requests_allowed(
                    &model.reimbursement_categories,
                )),
                travel_request_question: Some(travel_question),
                travel_request_options: Some(travel_options),
                time_zone: Some(model.time_zone),
            },
        })
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/hackathons", post(create))
        .route("/hackathons/{slug}", patch(update))
}

pub fn public_routes() -> Router<AppState> {
    Router::new().route("/hackathons/{slug}", get(read))
}

#[utoipa::path(post, path = "/api/hackathons", request_body = CreateHackathon,
    responses((status = 201, body = Hackathon), (status = 400, body = ErrorResponse),
        (status = 401, body = ErrorResponse), (status = 403, body = ErrorResponse),
        (status = 409, body = ErrorResponse), (status = 422, body = ErrorResponse),
        (status = 500, body = ErrorResponse)))]
async fn create(
    auth: Auth<InstanceAdmin>,
    audit: Audit,
    input: Result<Json<CreateHackathon>, JsonRejection>,
) -> Result<(StatusCode, Json<Hackathon>), ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    if input.slug.len() > 80
        || input.slug.split('-').any(|segment| {
            segment.is_empty()
                || !segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
    {
        return Err(ApiError::Validation(BTreeMap::from([(
            "slug".into(),
            "Use up to 80 lowercase letters, numbers, and single hyphens.".into(),
        )])));
    }
    input.settings.validate()?;
    let id = Uuid::new_v4();
    let user_id = auth.data;
    let saved = audited!(audit, Scope::NewHackathon(id), |db| {
        let mut model = hackathon::ActiveModel {
            id: Set(id),
            slug: Set(input.slug),
            is_active: Set(true),
            data: Set(json!({})),
            ..Default::default()
        };
        input.settings.apply(&mut model)?;
        let saved = model
            .insert(db)
            .await
            .map_err(|error| match error.sql_err() {
                Some(SqlErr::UniqueConstraintViolation(_)) => {
                    ApiError::Conflict("This slug is already in use.".into())
                }
                _ => error.into(),
            })?;
        user_hackathon_role::ActiveModel {
            user_id: Set(user_id),
            hackathon_id: Set(id),
            role: Set(HackathonRole::Organizer),
            is_active: Set(true),
            ..Default::default()
        }
        .insert(db)
        .await?;
        organizer::ActiveModel {
            user_id: Set(user_id),
            hackathon_id: Set(id),
            capabilities: Set(vec![Capability::HackathonAdmin]),
            is_active: Set(true),
            ..Default::default()
        }
        .insert(db)
        .await?;
        Ok(saved)
    })
    .await?;
    Ok((StatusCode::CREATED, Json(saved.try_into()?)))
}

#[utoipa::path(get, path = "/api/hackathons/{slug}", params(("slug" = String, Path)),
    responses((status = 200, body = Hackathon), (status = 404, body = ErrorResponse),
        (status = 500, body = ErrorResponse)))]
async fn read(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Json<Hackathon>, ApiError> {
    Ok(Json(active_hackathon(&state.db, &slug).await?.try_into()?))
}

#[utoipa::path(patch, path = "/api/hackathons/{slug}", params(("slug" = String, Path)),
    request_body = UpdateHackathon,
    responses((status = 200, body = Hackathon), (status = 400, body = ErrorResponse),
        (status = 401, body = ErrorResponse), (status = 403, body = ErrorResponse),
        (status = 404, body = ErrorResponse), (status = 409, body = ErrorResponse),
        (status = 422, body = ErrorResponse), (status = 500, body = ErrorResponse)))]
async fn update(
    auth: Auth<EditHackathon>,
    user: CurrentUser,
    audit: Audit,
    input: Result<Json<UpdateHackathon>, JsonRejection>,
) -> Result<Json<Hackathon>, ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    if input.is_active == Some(true) || (input.is_active.is_none() && input.settings.is_none()) {
        return Err(ApiError::BadRequest(
            "Send settings or set is_active to false.".into(),
        ));
    }
    if let Some(settings) = &input.settings {
        settings.validate()?;
    }
    let id = auth.data.id;
    let user_id = user.user().id;
    let saved = audited!(audit, Scope::HackathonExclusive(id), |db| {
        let access = hackathon_access(db, user_id, id).await?;
        let current = hackathon::Entity::find_by_id(id)
            .filter(hackathon::Column::IsActive.eq(true))
            .one(db)
            .await?
            .ok_or(ApiError::NotFound)?;
        if current.version != input.version {
            return Err(ApiError::Stale(
                "The settings changed. Reload before saving.".into(),
            ));
        }
        if access != HackathonAccess::Admin {
            // Checked after the version, so a form editor whose copy is stale gets a conflict rather than a permission error for settings someone else just changed.
            let form_only = input.is_active.is_none()
                && input
                    .settings
                    .as_ref()
                    .is_some_and(|settings| settings.matches_except_form(&current));
            if !form_only {
                return Err(ApiError::Forbidden);
            }
        }
        let mut model: hackathon::ActiveModel = current.into();
        if let Some(settings) = input.settings {
            let oversized_team = db
                .query_one_raw(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    "SELECT 1 FROM team_member m JOIN team t ON t.id=m.team_id
                 WHERE t.hackathon_id=$1 AND m.status='active'
                 GROUP BY t.id HAVING count(*) > $2 LIMIT 1",
                    [id.into(), settings.max_team_size.into()],
                ))
                .await?;
            if oversized_team.is_some() {
                return Err(ApiError::Conflict(
                    "Resolve oversized teams before reducing team size.".into(),
                ));
            }
            settings.apply(&mut model)?;
        }
        if input.is_active == Some(false) {
            model.is_active = Set(false);
        }
        Ok(model.update(db).await?)
    })
    .await?;
    Ok(Json(saved.try_into()?))
}
