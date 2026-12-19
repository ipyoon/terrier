use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Context;

use axum::{
    Json, Router,
    extract::{
        Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    routing::{get, patch, post},
};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend,
    EntityTrait, FromQueryResult, JoinType, QueryFilter, QueryOrder, QuerySelect, RelationTrait,
    Select, SelectTwo, Set, Statement, TryInsertResult,
    entity::prelude::DateTimeWithTimeZone,
    sea_query::{Expr, SimpleExpr},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    audit::{Audit, Scope},
    audited,
    auth::{
        current_user::CurrentUser,
        policy::{
            Applicant, ApplicationAccess, Auth, DecideApplication, Decider, ListApplications,
            ManageApplications, OwnApplication, ReadApplication,
        },
    },
    entities::{
        application, audit_event, hackathon,
        sea_orm_active_enums::{self as db_enum, HackathonRole},
        user, user_hackathon_role,
    },
    error::ApiError,
    files::{
        Attachment, FileFields, FileInfo, mark_submitted, parse_file_fields, referenced_files,
        visible_files,
    },
    forms::{Answer, FieldType, Form, VisibilityValue},
    hackathon_forms::{self, FormKind, FormQuery},
    state::AppState,
};

#[derive(OpenApi)]
#[openapi(paths(
    list_applications,
    read_application,
    save_application,
    withdraw_application,
    respond_to_offer,
    decide_application,
    decide_applications,
    release_decisions,
    release_all_decisions
))]
pub struct ApplicationsApiDoc;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/hackathons/{slug}/applications", get(list_applications))
        .route(
            "/hackathons/{slug}/applications/decisions",
            post(decide_applications),
        )
        .route(
            "/hackathons/{slug}/applications/release",
            post(release_decisions),
        )
        .route(
            "/hackathons/{slug}/applications/release-all",
            post(release_all_decisions),
        )
        .route(
            "/hackathons/{slug}/applications/{user_id}",
            get(read_application).put(save_application),
        )
        .route(
            "/hackathons/{slug}/applications/{user_id}/withdraw",
            post(withdraw_application),
        )
        .route(
            "/hackathons/{slug}/applications/{user_id}/attendance",
            post(respond_to_offer),
        )
        .route(
            "/hackathons/{slug}/applications/{user_id}/status",
            patch(decide_application),
        )
}

#[derive(Serialize, ToSchema)]
struct Application {
    id: String,
    user_id: String,
    applicant: ApplicantIdentity,
    /// `pending`, `accepted`, `rejected`, `waitlisted` or `withdrawn`; `null` while still a draft.
    /// Reviewers see a preliminary decision when one exists. Applicants see the published status.
    status: Option<String>,
    /// The applicant-visible status when the response includes a preliminary decision.
    published_status: Option<String>,
    /// The latest submitted revision, keyed by question `id`. Empty until the first submission.
    #[schema(value_type = BTreeMap<String, Answer>)]
    data: Value,
    /// The applicant's saved working copy. Returned only to the applicant.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<BTreeMap<String, Answer>>)]
    draft_data: Option<Value>,
    /// Whether edits are locked while the application is still under review. Returned to the applicant on read when locked.
    #[serde(skip_serializing_if = "Option::is_none")]
    edits_locked: Option<bool>,
    /// Changes with every update. Send it back with the next save.
    version: i32,
    submitted_at: Option<String>,
    /// `pending`, `confirmed`, `declined`, `expired` or `revoked`; `null` until accepted.
    attendance_status: Option<String>,
    confirmation_deadline: Option<String>,
    /// When the decision was shown to the applicant; `null` while it is preliminary.
    decision_released_at: Option<String>,
    /// Uploaded files. Application managers see only files used by a submitted revision.
    files: Vec<FileInfo>,
    /// Labels for selected options from the submitted form, keyed by question and option ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    submitted_choice_labels: Option<BTreeMap<String, BTreeMap<String, String>>>,
    /// Typed inline answers for selected options, keyed by question and option ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    submitted_inline_answers: Option<BTreeMap<String, BTreeMap<String, String>>>,
}

/// The applicant's account, kept in sync with their sign-in
#[derive(Serialize, ToSchema)]
struct ApplicantIdentity {
    email: String,
    display_name: String,
    given_name: Option<String>,
    family_name: Option<String>,
}

impl From<&user::Model> for ApplicantIdentity {
    fn from(user: &user::Model) -> Self {
        Self {
            email: user.email.clone(),
            display_name: user.display_name.clone(),
            given_name: user.given_name.clone(),
            family_name: user.family_name.clone(),
        }
    }
}

impl Application {
    fn view(
        model: application::Model,
        applicant: &user::Model,
        access: ApplicationAccess,
    ) -> Result<Self, ApiError> {
        let preliminary = (access == ApplicationAccess::Manager)
            .then_some(model.preliminary_status.as_ref())
            .flatten();
        let status = preliminary.or(model.status.as_ref());
        Ok(Self {
            files: visible_files(&model, access)?,
            id: model.id.to_string(),
            user_id: model.user_id.to_string(),
            applicant: applicant.into(),
            status: status.map(ActiveEnum::to_value),
            published_status: preliminary
                .and(model.status.as_ref())
                .map(ActiveEnum::to_value),
            data: model.data,
            draft_data: (access == ApplicationAccess::Owner).then_some(model.draft_data),
            edits_locked: None,
            submitted_at: model.submitted_at.map(|at| at.to_rfc3339()),
            attendance_status: model.attendance_status.map(|status| status.to_value()),
            confirmation_deadline: model.confirmation_deadline.map(|at| at.to_rfc3339()),
            decision_released_at: model.decision_released_at.map(|at| at.to_rfc3339()),
            version: model.version,
            submitted_choice_labels: None,
            submitted_inline_answers: None,
        })
    }
}

#[derive(Serialize, ToSchema)]
struct ApplicationDetail {
    #[serde(flatten)]
    application: Application,
    /// Form at the latest submission, or null while the application is a draft.
    submitted_form_schema: Option<Form>,
    can_manage: bool,
}

#[derive(Serialize, ToSchema)]
struct ApplicationList {
    applications: Vec<Application>,
    can_manage: bool,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct ApplicationFilter {
    /// Only applications with this status: `pending`, `accepted`, `rejected` or `waitlisted`.
    status: Option<String>,
}

/// An applicant's draft save or submission.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct SaveApplication {
    /// Answers to the form, keyed by question `id`.
    #[schema(value_type = BTreeMap<String, Answer>)]
    data: Value,
    /// `true` submits `data` as the next revision; `false` only saves the working copy.
    #[serde(default)]
    submit: bool,
    /// The application `version` these answers are based on. Omit it to create the application.
    /// A save based on an older version fails with `stale_revision` unless it changes nothing.
    #[serde(default)]
    version: Option<i32>,
}

/// Matches responses to one of the hackathon's other forms, or applications when `form` is `None`.
pub(crate) fn answers_form(form: Option<&str>) -> SimpleExpr {
    match form {
        Some(slug) => application::Column::FormSlug.eq(slug),
        None => application::Column::FormSlug.is_null(),
    }
}

/// What messages call a saved row.
pub(crate) fn response_name(form: Option<&str>) -> &'static str {
    if form.is_some() {
        "response"
    } else {
        "application"
    }
}

/// Applications to the hackathon. Responses to its other forms are separate; see [`responses_in`].
pub(crate) fn applications_in(
    hackathon_id: Uuid,
    access: ApplicationAccess,
) -> Select<application::Entity> {
    responses_in(hackathon_id, None, access)
}

/// Responses to one of the hackathon's other forms, or applications when `form` is `None`.
pub(crate) fn responses_in(
    hackathon_id: Uuid,
    form: Option<&str>,
    access: ApplicationAccess,
) -> Select<application::Entity> {
    let query = application::Entity::find()
        .filter(application::Column::HackathonId.eq(hackathon_id))
        .filter(answers_form(form))
        .filter(application::Column::IsActive.eq(true));
    match access {
        ApplicationAccess::Owner => query,
        ApplicationAccess::Manager => query.filter(application::Column::Status.is_not_null()),
        ApplicationAccess::Organizer => query
            .filter(application::Column::Status.eq(db_enum::ApplicationStatus::Accepted))
            .filter(application::Column::AttendanceStatus.eq(db_enum::AttendanceStatus::Confirmed)),
    }
}

pub(crate) fn reviewer_status_filter(status: db_enum::ApplicationStatus) -> sea_orm::Condition {
    sea_orm::Condition::any()
        .add(application::Column::PreliminaryStatus.eq(status.clone()))
        .add(
            sea_orm::Condition::all()
                .add(application::Column::PreliminaryStatus.is_null())
                .add(application::Column::Status.eq(status)),
        )
}

pub(crate) fn with_applicant(
    query: Select<application::Entity>,
) -> SelectTwo<application::Entity, user::Entity> {
    query
        .join(JoinType::InnerJoin, application::Relation::User1.def())
        .select_also(user::Entity)
}

#[utoipa::path(get, path = "/api/hackathons/{slug}/applications", tag = "applications",
    params(("slug" = String, Path, description = "Hackathon slug"), ApplicationFilter, FormQuery),
    responses((status = 200, body = ApplicationList),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn list_applications(
    auth: Auth<ListApplications>,
    State(state): State<AppState>,
    FormQuery { form }: FormQuery,
    filter: Result<Query<ApplicationFilter>, QueryRejection>,
) -> Result<Json<ApplicationList>, ApiError> {
    let Query(filter) =
        filter.map_err(|_error| ApiError::BadRequest("Invalid application filter.".into()))?;
    let (hackathon_id, access) = auth.data;
    if let Some(slug) = &form {
        hackathon_forms::load(&state.db, hackathon_id, slug).await?;
    }
    let mut query = responses_in(hackathon_id, form.as_deref(), access);
    if let Some(status) = filter.status {
        let status = db_enum::ApplicationStatus::try_from_value(&status)
            .map_err(|_error| ApiError::BadRequest("Unknown application status.".into()))?;
        query = if access == ApplicationAccess::Manager {
            query.filter(reviewer_status_filter(status))
        } else {
            query.filter(application::Column::Status.eq(status))
        };
    }
    let applications = query
        .order_by_asc(application::Column::SubmittedAt)
        .order_by_asc(application::Column::Id)
        .all(&state.db)
        .await?;
    Ok(Json(list_views(&state.db, applications, access).await?))
}

async fn applicants(
    db: &impl ConnectionTrait,
    user_ids: impl IntoIterator<Item = Uuid>,
) -> Result<HashMap<Uuid, user::Model>, ApiError> {
    Ok(user::Entity::find()
        .filter(user::Column::Id.is_in(user_ids))
        .all(db)
        .await?
        .into_iter()
        .map(|user| (user.id, user))
        .collect())
}

async fn list_views(
    db: &impl ConnectionTrait,
    applications: Vec<application::Model>,
    access: ApplicationAccess,
) -> Result<ApplicationList, ApiError> {
    let applicants = applicants(db, applications.iter().map(|model| model.user_id)).await?;
    let snapshots: HashMap<_, _> = audit_event::Entity::find()
        .filter(
            audit_event::Column::Id.is_in(
                applications
                    .iter()
                    .filter_map(|model| model.submitted_audit_id),
            ),
        )
        .select_only()
        .column(audit_event::Column::Id)
        .column(audit_event::Column::AfterData)
        .into_tuple::<(Uuid, Option<Value>)>()
        .all(db)
        .await?
        .into_iter()
        .collect();

    let applications = applications
        .into_iter()
        .map(|model| {
            let applicant = applicants
                .get(&model.user_id)
                .ok_or_else(|| missing_applicant(model.user_id))?;
            let audit_id = model.submitted_audit_id;
            let mut view = Application::view(model, applicant, access)?;
            if let Some(audit_id) = audit_id {
                let snapshot = snapshots.get(&audit_id).cloned().flatten();
                let form = submitted_form(audit_id, snapshot)?;
                let labels = submitted_choice_labels(&form, &view.data);
                let inline = submitted_inline_answers(&form, &view.data, &labels);
                if !inline.is_empty() {
                    view.submitted_inline_answers = Some(inline);
                }
                if !labels.is_empty() {
                    view.submitted_choice_labels = Some(labels);
                }
            }
            Ok::<_, ApiError>(view)
        })
        .collect::<Result<_, _>>()?;
    Ok(ApplicationList {
        applications,
        can_manage: access == ApplicationAccess::Manager,
    })
}

fn submitted_choice_labels(
    form: &Form,
    data: &Value,
) -> BTreeMap<String, BTreeMap<String, String>> {
    form.fields()
        .filter_map(|(_, field)| {
            let answer = data.get(&field.id)?;
            let labels: BTreeMap<_, _> = field
                .options
                .iter()
                .filter(|option| {
                    answer.as_str() == Some(&option.id)
                        || answer.as_array().is_some_and(|answers| {
                            answers
                                .iter()
                                .any(|answer| answer.as_str() == Some(&option.id))
                        })
                })
                .map(|option| (option.id.clone(), option.label.clone()))
                .collect();
            (!labels.is_empty()).then(|| (field.id.clone(), labels))
        })
        .collect()
}

fn submitted_inline_answers(
    form: &Form,
    data: &Value,
    labels: &BTreeMap<String, BTreeMap<String, String>>,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut answers: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for section in &form.sections {
        let mut pairs = BTreeMap::new();
        for field in section.rows.iter().flatten() {
            let Some(rule) = &field.show_when else {
                continue;
            };
            let VisibilityValue::Answer(option) = &rule.value else {
                continue;
            };
            if field.kind != FieldType::Text || rule.inline != Some(true) {
                continue;
            }
            if !section
                .rows
                .iter()
                .flatten()
                .any(|source| source.id == rule.field_id)
                || !labels
                    .get(&rule.field_id)
                    .is_some_and(|choices| choices.contains_key(option))
            {
                continue;
            }
            let value = data
                .get(&field.id)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty());
            pairs
                .entry((&rule.field_id, option))
                .and_modify(|answer| *answer = None)
                .or_insert(value);
        }
        for ((field, option), value) in pairs {
            if let Some(value) = value {
                answers
                    .entry(field.clone())
                    .or_default()
                    .insert(option.clone(), value.into());
            }
        }
    }
    answers
}

fn missing_applicant(user_id: Uuid) -> ApiError {
    ApiError::Internal(anyhow::anyhow!("applicant {user_id} has no user row"))
}

#[utoipa::path(get, path = "/api/hackathons/{slug}/applications/{user_id}", tag = "applications",
    params(("slug" = String, Path, description = "Hackathon slug"),
        ("user_id" = String, Path, description = "Applicant's Terrier user UUID"), FormQuery),
    responses((status = 200, body = ApplicationDetail),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn read_application(
    auth: Auth<ReadApplication>,
    State(state): State<AppState>,
    FormQuery { form }: FormQuery,
) -> Result<Json<ApplicationDetail>, ApiError> {
    let target = auth.data;
    let model = responses_in(target.hackathon_id, form.as_deref(), target.access)
        .filter(application::Column::UserId.eq(target.applicant_id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let applicant = user::Entity::find_by_id(model.user_id)
        .one(&state.db)
        .await?
        .ok_or_else(|| missing_applicant(model.user_id))?;
    let submitted_form_schema = if let Some(id) = model.submitted_audit_id {
        let snapshot = audit_event::Entity::find_by_id(id)
            .select_only()
            .column(audit_event::Column::AfterData)
            .into_tuple::<Option<Value>>()
            .one(&state.db)
            .await?
            .flatten();
        Some(submitted_form(id, snapshot)?)
    } else {
        None
    };

    let edits_locked = if target.access == ApplicationAccess::Owner
        && appears_pending(&model)
        && model.preliminary_status.is_some()
    {
        match &form {
            Some(slug) => {
                hackathon_forms::load(&state.db, target.hackathon_id, slug)
                    .await?
                    .lock_edits_on_decision
            }
            None => hackathon::Entity::find_by_id(target.hackathon_id)
                .select_only()
                .column(hackathon::Column::LockApplicationEditsOnDecision)
                .into_tuple::<bool>()
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound)?,
        }
    } else {
        false
    };
    let mut application = Application::view(model, &applicant, target.access)?;
    application.edits_locked = edits_locked.then_some(true);
    Ok(Json(ApplicationDetail {
        application,
        submitted_form_schema,
        can_manage: target.access == ApplicationAccess::Manager,
    }))
}

/// The form an application was submitted with, from its submission audit event's `after_data`.
pub(crate) fn submitted_form(audit_id: Uuid, after_data: Option<Value>) -> Result<Form, ApiError> {
    let schema = after_data
        .as_ref()
        .and_then(|snapshot| snapshot.get("form_schema"))
        .with_context(|| format!("submission audit event {audit_id} is missing its form schema"))
        .map_err(ApiError::Internal)?;
    serde_json::from_value(schema.clone())
        .with_context(|| format!("submission audit event {audit_id} has an invalid form schema"))
        .map_err(ApiError::Internal)
}

#[utoipa::path(put, path = "/api/hackathons/{slug}/applications/{user_id}", tag = "applications",
    params(("slug" = String, Path, description = "Hackathon slug"),
        ("user_id" = String, Path, description = "The signed-in user's Terrier UUID"), FormQuery),
    request_body = SaveApplication,
    responses((status = 200, body = Application),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 409, body = crate::error::ErrorResponse),
        (status = 422, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn save_application(
    auth: Auth<OwnApplication>,
    user: CurrentUser,
    audit: Audit,
    FormQuery { form }: FormQuery,
    input: Result<Json<SaveApplication>, JsonRejection>,
) -> Result<Json<Application>, ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let Value::Object(answers) = input.data else {
        return Err(ApiError::Validation(BTreeMap::from([(
            "data".into(),
            "Application data must be a JSON object.".into(),
        )])));
    };
    let applicant = auth.data;
    // Saving the application adds the applicant to the hackathon. Other forms are only for people already in it.
    if form.is_some() && !applicant.has_role {
        return Err(ApiError::Forbidden);
    }
    let scope = if applicant.has_role {
        Scope::Hackathon(applicant.hackathon_id)
    } else {
        Scope::HackathonExclusive(applicant.hackathon_id)
    };
    let account = user.user().clone();
    let saved = audited!(audit, scope, |db| {
        write_application(
            db,
            &applicant,
            &account,
            form.as_deref(),
            answers,
            input.submit,
            input.version,
        )
        .await
    })
    .await?;
    Ok(Json(Application::view(
        saved,
        user.user(),
        ApplicationAccess::Owner,
    )?))
}

#[derive(Deserialize, ToSchema)]
struct WithdrawApplication {
    version: i32,
}

#[utoipa::path(post, path = "/api/hackathons/{slug}/applications/{user_id}/withdraw", tag = "applications",
    params(("slug" = String, Path, description = "Hackathon slug"),
        ("user_id" = String, Path, description = "The signed-in user's Terrier UUID"), FormQuery),
    request_body = WithdrawApplication,
    responses((status = 200, body = Application),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 409, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn withdraw_application(
    auth: Auth<OwnApplication>,
    user: CurrentUser,
    audit: Audit,
    FormQuery { form }: FormQuery,
    input: Result<Json<WithdrawApplication>, JsonRejection>,
) -> Result<Json<Application>, ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let applicant = auth.data;
    let saved = audited!(audit, Scope::Hackathon(applicant.hackathon_id), |db| {
        ensure_takes_decisions(db, applicant.hackathon_id, form.as_deref()).await?;
        let current = application::Entity::find()
            .filter(application::Column::UserId.eq(applicant.user_id))
            .filter(application::Column::HackathonId.eq(applicant.hackathon_id))
            .filter(answers_form(form.as_deref()))
            .filter(application::Column::IsActive.eq(true))
            .lock_exclusive()
            .one(db)
            .await?
            .ok_or(ApiError::NotFound)?;
        if current.status == Some(db_enum::ApplicationStatus::Withdrawn) {
            return Ok(current);
        }
        if current.version != input.version {
            return Err(ApiError::Conflict(STALE.into()));
        }
        if !appears_pending(&current) {
            let name = response_name(form.as_deref());
            return Err(ApiError::Conflict(format!(
                "Only {name}s under review can be withdrawn."
            )));
        }

        let mut change = application::ActiveModel::from(current);
        change.status = Set(Some(db_enum::ApplicationStatus::Withdrawn));
        change.preliminary_status = Set(None);
        Ok(change.update(db).await?)
    })
    .await?;
    Ok(Json(Application::view(
        saved,
        user.user(),
        ApplicationAccess::Owner,
    )?))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct AttendanceResponse {
    attending: bool,
    version: i32,
}

#[utoipa::path(post, path = "/api/hackathons/{slug}/applications/{user_id}/attendance", tag = "applications",
    params(("slug" = String, Path), ("user_id" = String, Path)),
    request_body = AttendanceResponse,
    responses(
        (status = 200, body = Application),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 409, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)
    ))]
async fn respond_to_offer(
    auth: Auth<OwnApplication>,
    user: CurrentUser,
    audit: Audit,
    input: Result<Json<AttendanceResponse>, JsonRejection>,
) -> Result<Json<Application>, ApiError> {
    use db_enum::{ApplicationStatus, AttendanceStatus};

    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let applicant = auth.data;
    let status = if input.attending {
        AttendanceStatus::Confirmed
    } else {
        AttendanceStatus::Declined
    };
    let saved = audited!(audit, Scope::Hackathon(applicant.hackathon_id), |db| {
        let current = applications_in(applicant.hackathon_id, ApplicationAccess::Owner)
            .filter(application::Column::UserId.eq(applicant.user_id))
            .lock_exclusive()
            .one(db)
            .await?
            .ok_or(ApiError::NotFound)?;
        if current.status != Some(ApplicationStatus::Accepted) {
            return Err(ApiError::Conflict(
                "You do not have an offer to respond to.".into(),
            ));
        }
        if current.attendance_status.as_ref() == Some(&status) {
            return Ok(current);
        }
        if current.version != input.version {
            return Err(ApiError::Stale(
                "Your application changed. Reload before responding.".into(),
            ));
        }
        if current.attendance_status != Some(AttendanceStatus::Pending) {
            return Err(ApiError::Conflict(
                "This offer already has a response or is closed.".into(),
            ));
        }
        let rules = confirmation_rules(db, applicant.hackathon_id).await?;
        if current
            .confirmation_deadline
            .is_some_and(|deadline| deadline <= rules.now)
        {
            return Err(ApiError::Conflict(
                "The attendance confirmation deadline has passed.".into(),
            ));
        }
        let mut change = application::ActiveModel::from(current);
        change.attendance_status = Set(Some(status));
        if input.attending {
            change.preliminary_status = Set(None);
        }
        Ok(change.update(db).await?)
    })
    .await?;
    Ok(Json(Application::view(
        saved,
        user.user(),
        ApplicationAccess::Owner,
    )?))
}

pub(crate) fn statement(sql: &str, values: impl IntoIterator<Item = sea_orm::Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, sql, values)
}

const STALE: &str =
    "This application was changed in another tab or window. Reload it to see the latest answers.";

/// Whether saving `answers` creates a submitted revision.
fn is_new_revision(current: &application::Model, submitted: &Map<String, Value>) -> bool {
    current.status.is_none() || current.data.as_object() != Some(submitted)
}

async fn write_application(
    db: &DatabaseTransaction,
    applicant: &Applicant,
    account: &user::Model,
    form_slug: Option<&str>,
    mut answers: Map<String, Value>,
    submit: bool,
    version: Option<i32>,
) -> Result<application::Model, ApiError> {
    let Applicant {
        user_id,
        hackathon_id,
        has_role,
    } = *applicant;
    if !has_role {
        user_hackathon_role::Entity::insert(user_hackathon_role::ActiveModel {
            user_id: Set(user_id),
            hackathon_id: Set(hackathon_id),
            role: Set(HackathonRole::Hacker),
            ..Default::default()
        })
        .on_conflict_do_nothing()
        .exec(db)
        .await?;
    }
    let role = user_hackathon_role::Entity::find_by_id((user_id, hackathon_id))
        .one(db)
        .await?
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("hackathon role is missing")))?;
    if !role.is_active {
        return Err(ApiError::Forbidden);
    }
    if form_slug.is_none() && role.role != HackathonRole::Hacker {
        return Err(ApiError::Conflict(
            "Your account has a different role in this hackathon.".into(),
        ));
    }

    let existing = application::Entity::find()
        .filter(application::Column::UserId.eq(user_id))
        .filter(application::Column::HackathonId.eq(hackathon_id))
        .filter(answers_form(form_slug))
        .lock_exclusive()
        .one(db)
        .await?;

    let OpenForm {
        file_fields,
        form,
        now,
        allow_application_edits,
        lock_application_edits_on_decision,
    } = open_rules(db, hackathon_id, user_id, form_slug).await?;
    form.apply_identity(&mut answers, account);

    let submitted = submit.then(|| form.submission_answers(&answers));
    if let Some(current) = &existing {
        ensure_editable(current, lock_application_edits_on_decision)?;
        // Repeating a save, such as a retry after a lost response, succeeds without a new revision.
        if !submitted
            .as_ref()
            .is_some_and(|data| is_new_revision(current, data))
            && current.draft_data.as_object() == Some(&answers)
        {
            return Ok(current.clone());
        }
        ensure_submission_edits_allowed(current, allow_application_edits)?;
    }
    if existing.as_ref().map(|current| current.version) != version {
        return Err(ApiError::Stale(STALE.into()));
    }

    let no_answers = Map::new();
    let stored = existing
        .as_ref()
        .and_then(|current| current.draft_data.as_object())
        .unwrap_or(&no_answers);
    let errors = form.check(&answers, stored, submit);
    if !errors.is_empty() {
        return Err(ApiError::Validation(
            errors
                .into_iter()
                .map(|(field, message)| (format!("data.{field}"), message))
                .collect(),
        ));
    }

    let Some(current) = existing else {
        // Uploads need an existing application, so a new one cannot reference files yet.
        let data = Value::Object(answers);
        referenced_files(&file_fields, &[], &data)?;
        let created = application::Entity::insert(application::ActiveModel {
            id: Set(Uuid::new_v4()),
            user_id: Set(user_id),
            hackathon_id: Set(hackathon_id),
            status: Set(submit.then_some(db_enum::ApplicationStatus::Pending)),
            data: Set(Value::Object(submitted.unwrap_or_default())),
            draft_data: Set(data),
            submitted_at: Set(submit.then_some(now)),
            form_slug: Set(form_slug.map(str::to_owned)),
            ..Default::default()
        })
        .on_conflict_do_nothing_on([
            application::Column::UserId,
            application::Column::HackathonId,
            application::Column::FormSlug,
        ])
        .exec_with_returning(db)
        .await?;
        return match created {
            TryInsertResult::Inserted(model) => Ok(model),
            TryInsertResult::Conflicted | TryInsertResult::Empty => {
                Err(ApiError::Stale(STALE.into()))
            }
        };
    };

    let data = Value::Object(answers);
    let mut attachments = Attachment::list(&current)?;
    referenced_files(&file_fields, &attachments, &data)?;
    let new_revision = submitted.filter(|data| is_new_revision(&current, data));
    let mut change = application::ActiveModel::from(current);
    if let Some(submitted) = new_revision {
        let submitted = Value::Object(submitted);
        let referenced = referenced_files(&file_fields, &attachments, &submitted)?;
        mark_submitted(&mut attachments, &referenced);
        change.status = Set(Some(db_enum::ApplicationStatus::Pending));
        change.preliminary_status = Set(None);
        change.data = Set(submitted);
        change.submitted_at = Set(Some(now));
        change.attachments = Set(serde_json::to_value(&attachments)
            .context("serialize attachments")
            .map_err(ApiError::Internal)?);
    }
    change.draft_data = Set(data);
    Ok(change.update(db).await?)
}

fn is_decision(status: &db_enum::ApplicationStatus) -> bool {
    matches!(
        status,
        db_enum::ApplicationStatus::Accepted
            | db_enum::ApplicationStatus::Rejected
            | db_enum::ApplicationStatus::Waitlisted
    )
}

/// Whether the applicant sees a submitted application as under review, including while its decision is preliminary.
fn appears_pending(current: &application::Model) -> bool {
    current.status == Some(db_enum::ApplicationStatus::Pending)
}

pub(crate) fn ensure_editable(
    current: &application::Model,
    lock_on_decision: bool,
) -> Result<(), ApiError> {
    let name = response_name(current.form_slug.as_deref());
    if !current.is_active {
        return Err(ApiError::Conflict(format!(
            "This {name} was deactivated. Contact the organizers."
        )));
    }
    if (current.status.is_some() && !appears_pending(current))
        || (lock_on_decision && current.preliminary_status.is_some())
    {
        return Err(ApiError::Conflict(format!(
            "This {name} can no longer be edited."
        )));
    }
    Ok(())
}

pub(crate) fn ensure_submission_edits_allowed(
    current: &application::Model,
    allowed: bool,
) -> Result<(), ApiError> {
    if !allowed && current.submitted_at.is_some() {
        let owner = if current.form_slug.is_some() {
            "form"
        } else {
            "hackathon"
        };
        return Err(ApiError::Conflict(format!(
            "This {owner} does not allow edits after submission."
        )));
    }
    Ok(())
}

/// The rules of a form that is accepting answers.
pub(crate) struct OpenForm {
    pub file_fields: FileFields,
    pub form: Form,
    pub allow_application_edits: bool,
    pub lock_application_edits_on_decision: bool,
    /// The database time at which the deadline was checked.
    pub now: DateTimeWithTimeZone,
}

#[derive(FromQueryResult)]
struct StoredRules {
    now: DateTimeWithTimeZone,
    application_deadline: DateTimeWithTimeZone,
    allow_application_edits: bool,
    lock_application_edits_on_decision: bool,
    file_fields: Value,
    application_schema: Value,
}

#[derive(FromQueryResult)]
struct StoredForms {
    now: DateTimeWithTimeZone,
    data: Value,
}

/// Returns a form's rules while `user_id` may fill it in. `None` is the hackathon application.
pub(crate) async fn open_rules(
    db: &DatabaseTransaction,
    hackathon_id: Uuid,
    user_id: Uuid,
    form_slug: Option<&str>,
) -> Result<OpenForm, ApiError> {
    let Some(slug) = form_slug else {
        return open_hackathon(db, hackathon_id).await;
    };
    let stored = hackathon::Entity::find_by_id(hackathon_id)
        .filter(hackathon::Column::IsActive.eq(true))
        .select_only()
        .column(hackathon::Column::Data)
        .expr_as(Expr::cust("statement_timestamp()"), "now")
        .into_model::<StoredForms>()
        .one(db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let settings = hackathon_forms::find(&stored.data, slug)?;
    if !settings.invites(&hackathon_forms::groups(db, user_id, hackathon_id).await?) {
        return Err(ApiError::Forbidden);
    }
    settings.ensure_open(stored.now)?;
    Ok(OpenForm {
        form: stored_form(hackathon_id, &settings.form_schema, &settings.file_fields)?,
        file_fields: settings.file_fields,
        now: stored.now,
        allow_application_edits: settings.allow_edits,
        lock_application_edits_on_decision: settings.lock_edits_on_decision,
    })
}

/// Parses a saved form, which was checked when organizers saved it.
fn stored_form(
    hackathon_id: Uuid,
    schema: &Value,
    file_fields: &FileFields,
) -> Result<Form, ApiError> {
    let invalid = |errors: BTreeMap<String, String>| {
        ApiError::Internal(anyhow::anyhow!(
            "hackathon {hackathon_id} has an invalid form: {errors:?}"
        ))
    };
    let form = Form::parse(schema).map_err(invalid)?;
    let errors = form.check_file_questions(file_fields);
    if !errors.is_empty() {
        return Err(invalid(errors));
    }
    Ok(form)
}

/// Returns the hackathon's application rules while applications are open.
async fn open_hackathon(
    db: &DatabaseTransaction,
    hackathon_id: Uuid,
) -> Result<OpenForm, ApiError> {
    let stored = hackathon::Entity::find_by_id(hackathon_id)
        .filter(hackathon::Column::IsActive.eq(true))
        .select_only()
        .column(hackathon::Column::ApplicationDeadline)
        .column(hackathon::Column::AllowApplicationEdits)
        .column(hackathon::Column::LockApplicationEditsOnDecision)
        .column(hackathon::Column::FileFields)
        .column(hackathon::Column::ApplicationSchema)
        .expr_as(Expr::cust("statement_timestamp()"), "now")
        .into_model::<StoredRules>()
        .one(db)
        .await?
        .ok_or(ApiError::NotFound)?;
    if stored.application_deadline <= stored.now {
        return Err(ApiError::Conflict(
            "The application deadline has passed.".into(),
        ));
    }
    let file_fields = parse_file_fields(stored.file_fields)?;
    Ok(OpenForm {
        form: stored_form(hackathon_id, &stored.application_schema, &file_fields)?,
        file_fields,
        now: stored.now,
        allow_application_edits: stored.allow_application_edits,
        lock_application_edits_on_decision: stored.lock_application_edits_on_decision,
    })
}

/// Responses to information forms have no decision to make, release or withdraw from.
async fn ensure_takes_decisions(
    db: &DatabaseTransaction,
    hackathon_id: Uuid,
    form: Option<&str>,
) -> Result<(), ApiError> {
    if let Some(slug) = form
        && hackathon_forms::load(db, hackathon_id, slug).await?.kind == FormKind::Information
    {
        return Err(ApiError::Conflict(
            "This form only collects answers, so its responses aren't accepted, rejected or withdrawn."
                .into(),
        ));
    }
    Ok(())
}

/// An application manager's decision on a submitted application.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Decision {
    /// `accepted`, `rejected` or `waitlisted`.
    status: String,
    /// The application `version` this decision is based on.
    version: i32,
    /// Why the decision changed. Required to change a released acceptance or rejection.
    #[serde(default)]
    reason: Option<String>,
}

const MAX_REASON_CHARS: usize = 1000;

/// Validates a requested decision and its optional reason.
fn parse_decision(
    status: &str,
    reason: Option<&str>,
) -> Result<(db_enum::ApplicationStatus, Option<String>), ApiError> {
    let status = db_enum::ApplicationStatus::try_from_value(&status.to_owned())
        .ok()
        .filter(is_decision)
        .ok_or_else(|| {
            ApiError::Validation(BTreeMap::from([(
                "status".into(),
                "Choose accepted, rejected or waitlisted.".into(),
            )]))
        })?;
    let reason = reason
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .map(str::to_owned);
    if reason
        .as_ref()
        .is_some_and(|reason| reason.chars().count() > MAX_REASON_CHARS)
    {
        return Err(ApiError::Validation(BTreeMap::from([(
            "reason".into(),
            format!("Use at most {MAX_REASON_CHARS} characters."),
        )])));
    }
    Ok((status, reason))
}

#[utoipa::path(patch, path = "/api/hackathons/{slug}/applications/{user_id}/status", tag = "applications",
    description = "Records a preliminary decision, which the applicant sees once it is released. \
        A change to a released decision is shown to the applicant immediately.",
    params(("slug" = String, Path, description = "Hackathon slug"),
        ("user_id" = String, Path, description = "Applicant's Terrier user UUID"), FormQuery),
    request_body = Decision,
    responses((status = 200, body = Application),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 409, body = crate::error::ErrorResponse),
        (status = 422, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn decide_application(
    auth: Auth<DecideApplication>,
    audit: Audit,
    FormQuery { form }: FormQuery,
    input: Result<Json<Decision>, JsonRejection>,
) -> Result<Json<Application>, ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let (status, reason) = parse_decision(&input.status, input.reason.as_deref())?;
    let decider = auth.data;
    let scope = Scope::Hackathon(decider.hackathon_id);
    let recorded = reason.clone();
    let (saved, applicant) = audit
        .write(scope, reason.as_deref(), |db| {
            Box::pin(async move {
                let form = form.as_deref();
                ensure_takes_decisions(db, decider.hackathon_id, form).await?;
                let saved = decide(db, &decider, form, status, input.version, recorded).await?;
                let applicant = user::Entity::find_by_id(saved.user_id)
                    .one(db)
                    .await?
                    .ok_or_else(|| missing_applicant(saved.user_id))?;
                Ok((saved, applicant))
            })
        })
        .await?;
    Ok(Json(Application::view(
        saved,
        &applicant,
        ApplicationAccess::Manager,
    )?))
}

/// One application in a bulk decision.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct DecisionTarget {
    /// Applicant's Terrier user UUID.
    user_id: String,
    /// The application `version` this decision is based on.
    version: i32,
}

/// The same decision for several submitted applications.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct BulkDecision {
    /// `accepted`, `rejected` or `waitlisted`.
    status: String,
    applications: Vec<DecisionTarget>,
    /// Why the decisions changed. Required to change a released acceptance or rejection.
    #[serde(default)]
    reason: Option<String>,
}

#[utoipa::path(post, path = "/api/hackathons/{slug}/applications/decisions", tag = "applications",
    description = "Records the same decision for several applications at once, as the single \
        decision endpoint does. Nothing changes if any application can't be decided.",
    params(("slug" = String, Path, description = "Hackathon slug"), FormQuery),
    request_body = BulkDecision,
    responses((status = 200, body = ApplicationList),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 409, body = crate::error::ErrorResponse),
        (status = 422, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn decide_applications(
    auth: Auth<ManageApplications>,
    audit: Audit,
    FormQuery { form }: FormQuery,
    input: Result<Json<BulkDecision>, JsonRejection>,
) -> Result<Json<ApplicationList>, ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let (status, reason) = parse_decision(&input.status, input.reason.as_deref())?;
    let targets = input
        .applications
        .iter()
        .map(|target| Ok((parse_user_id(&target.user_id)?, target.version)))
        .collect::<Result<Vec<_>, ApiError>>()?;
    let user_ids: Vec<Uuid> = targets.iter().map(|(user_id, _)| *user_id).collect();
    ensure_distinct(&user_ids, "applications")?;
    let manager = auth.data;
    if user_ids.contains(&manager.manager_id) {
        return Err(ApiError::Forbidden);
    }
    let recorded = reason.clone();
    let list = audit
        .write(
            Scope::Hackathon(manager.hackathon_id),
            reason.as_deref(),
            |db| {
                Box::pin(async move {
                    let form = form.as_deref();
                    ensure_takes_decisions(db, manager.hackathon_id, form).await?;
                    let applicants = applicants(db, user_ids).await?;
                    let mut decided = Vec::with_capacity(targets.len());
                    for (applicant_id, version) in targets {
                        let decider = Decider {
                            hackathon_id: manager.hackathon_id,
                            applicant_id,
                            decider_id: manager.manager_id,
                        };
                        let saved = decide(
                            db,
                            &decider,
                            form,
                            status.clone(),
                            version,
                            recorded.clone(),
                        )
                        .await
                        .map_err(|error| naming_applicant(error, applicants.get(&applicant_id)))?;
                        decided.push(saved);
                    }
                    list_views(db, decided, ApplicationAccess::Manager).await
                })
            },
        )
        .await?;
    Ok(Json(list))
}

/// Applicants whose decisions should be released.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ReleaseDecisions {
    /// Applications and versions shown in the release confirmation.
    applications: Vec<DecisionTarget>,
}

#[utoipa::path(post, path = "/api/hackathons/{slug}/applications/release", tag = "applications",
    description = "Shows the selected applicants their preliminary decisions and starts the \
        confirmation deadline for acceptances. Returns the applications released by this request.",
    params(("slug" = String, Path, description = "Hackathon slug"), FormQuery),
    request_body = ReleaseDecisions,
    responses((status = 200, body = ApplicationList),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 409, body = crate::error::ErrorResponse),
        (status = 422, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn release_decisions(
    auth: Auth<ManageApplications>,
    audit: Audit,
    target: FormQuery,
    input: Result<Json<ReleaseDecisions>, JsonRejection>,
) -> Result<Json<ApplicationList>, ApiError> {
    release_confirmed(auth, audit, target, input, false).await
}

#[utoipa::path(post, path = "/api/hackathons/{slug}/applications/release-all", tag = "applications",
    description = "Shows every applicant with a preliminary decision their decision and starts the \
        confirmation deadline for acceptances. Returns the applications released by this request.",
    params(("slug" = String, Path, description = "Hackathon slug"), FormQuery),
    request_body = ReleaseDecisions,
    responses((status = 200, body = ApplicationList),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 409, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn release_all_decisions(
    auth: Auth<ManageApplications>,
    audit: Audit,
    target: FormQuery,
    input: Result<Json<ReleaseDecisions>, JsonRejection>,
) -> Result<Json<ApplicationList>, ApiError> {
    release_confirmed(auth, audit, target, input, true).await
}

async fn release_confirmed(
    auth: Auth<ManageApplications>,
    audit: Audit,
    FormQuery { form }: FormQuery,
    input: Result<Json<ReleaseDecisions>, JsonRejection>,
    all: bool,
) -> Result<Json<ApplicationList>, ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let targets = input
        .applications
        .iter()
        .map(|target| Ok((parse_user_id(&target.user_id)?, target.version)))
        .collect::<Result<Vec<_>, ApiError>>()?;
    let ids: Vec<_> = targets.iter().map(|(id, _)| *id).collect();
    if !all || !ids.is_empty() {
        ensure_distinct(&ids, "applications")?;
    }
    let versions: HashMap<_, _> = targets.into_iter().collect();
    let hackathon_id = auth.data.hackathon_id;
    let list = audited!(audit, Scope::HackathonExclusive(hackathon_id), |db| {
        let form = form.as_deref();
        ensure_takes_decisions(db, hackathon_id, form).await?;
        let released = release(db, hackathon_id, form, &versions, all).await?;
        // Decision email templates describe admission to the hackathon.
        if form.is_none() {
            crate::decision_email::enqueue(db, hackathon_id, &released).await?;
        }
        list_views(db, released, ApplicationAccess::Manager).await
    })
    .await?;
    Ok(Json(list))
}

fn parse_user_id(id: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(id).map_err(|_error| ApiError::BadRequest("Invalid user ID.".into()))
}

fn ensure_distinct(user_ids: &[Uuid], field: &str) -> Result<(), ApiError> {
    if user_ids.is_empty() {
        return Err(ApiError::Validation(BTreeMap::from([(
            field.into(),
            "Choose at least one applicant.".into(),
        )])));
    }
    if user_ids.iter().collect::<HashSet<_>>().len() != user_ids.len() {
        return Err(ApiError::Validation(BTreeMap::from([(
            field.into(),
            "Choose each applicant once.".into(),
        )])));
    }
    Ok(())
}

/// Adds the applicant's name to a conflict from a bulk change, so the manager knows which one failed.
fn naming_applicant(error: ApiError, applicant: Option<&user::Model>) -> ApiError {
    let Some(applicant) = applicant else {
        return error;
    };
    let name = &applicant.display_name;
    match error {
        ApiError::Conflict(message) => ApiError::Conflict(format!("{name}: {message}")),
        ApiError::Stale(message) => ApiError::Stale(format!("{name}: {message}")),
        error => error,
    }
}

#[derive(FromQueryResult)]
struct ConfirmationRules {
    now: DateTimeWithTimeZone,
    confirmation_deadline: Option<DateTimeWithTimeZone>,
    /// The deadline for an offer made now, when the hackathon gives a number of days.
    window_deadline: Option<DateTimeWithTimeZone>,
}

async fn confirmation_rules(
    db: &DatabaseTransaction,
    hackathon_id: Uuid,
) -> Result<ConfirmationRules, ApiError> {
    hackathon::Entity::find_by_id(hackathon_id)
        .select_only()
        .column(hackathon::Column::ConfirmationDeadline)
        .expr_as(Expr::cust("statement_timestamp()"), "now")
        .expr_as(
            Expr::cust(
                "(date_trunc('day', statement_timestamp() AT TIME ZONE time_zone)
                    + make_interval(days => confirmation_window_days + 1)
                    - interval '1 microsecond') AT TIME ZONE time_zone",
            ),
            "window_deadline",
        )
        .into_model::<ConfirmationRules>()
        .one(db)
        .await?
        .ok_or(ApiError::NotFound)
}

/// Shows `status` to the applicant now. Accepted applications also get a confirmation deadline; other forms don't offer a place at the hackathon.
fn show_decision(
    change: &mut application::ActiveModel,
    form: Option<&str>,
    status: &db_enum::ApplicationStatus,
    rules: &ConfirmationRules,
) -> Result<(), ApiError> {
    if form.is_none() && *status == db_enum::ApplicationStatus::Accepted {
        if rules
            .confirmation_deadline
            .is_some_and(|deadline| deadline <= rules.now)
        {
            return Err(ApiError::Conflict(
                "The confirmation deadline in settings has passed. Change it before releasing acceptances."
                    .into(),
            ));
        }
        change.attendance_status = Set(Some(db_enum::AttendanceStatus::Pending));
        change.confirmation_deadline = Set(rules.confirmation_deadline.or(rules.window_deadline));
    } else {
        change.attendance_status = Set(None);
        change.confirmation_deadline = Set(None);
    }
    change.status = Set(Some(status.clone()));
    change.preliminary_status = Set(None);
    change.decision_released_at = Set(Some(rules.now));
    Ok(())
}

const DECISION_STALE: &str =
    "This application changed since you opened it. Reload it to see the latest decision.";

async fn decide(
    db: &DatabaseTransaction,
    decider: &Decider,
    form: Option<&str>,
    status: db_enum::ApplicationStatus,
    version: i32,
    reason: Option<String>,
) -> Result<application::Model, ApiError> {
    use db_enum::{ApplicationStatus, AttendanceStatus};

    let current = responses_in(decider.hackathon_id, form, ApplicationAccess::Manager)
        .filter(application::Column::UserId.eq(decider.applicant_id))
        .lock_exclusive()
        .one(db)
        .await?
        .ok_or(ApiError::NotFound)?;
    if current.version != version {
        return Err(ApiError::Stale(DECISION_STALE.into()));
    }
    if current.status == Some(ApplicationStatus::Withdrawn) {
        return Err(ApiError::Conflict(
            "This applicant withdrew their application, so it can't be decided.".into(),
        ));
    }
    if current
        .preliminary_status
        .as_ref()
        .or(current.status.as_ref())
        == Some(&status)
    {
        return Ok(current);
    }
    if current.status.as_ref() != Some(&status)
        && matches!(
            current.status,
            Some(ApplicationStatus::Accepted | ApplicationStatus::Rejected)
        )
        && reason.is_none()
    {
        return Err(ApiError::Validation(BTreeMap::from([(
            "reason".into(),
            "Give a reason for changing this decision.".into(),
        )])));
    }
    if current.attendance_status == Some(AttendanceStatus::Confirmed) {
        return Err(ApiError::Conflict(
            "This applicant already confirmed attendance, so the decision can't change.".into(),
        ));
    }

    let rules = confirmation_rules(db, decider.hackathon_id).await?;
    let mut change = application::ActiveModel::from(current.clone());
    change.preliminary_status = Set((current.status.as_ref() != Some(&status)).then_some(status));
    change.decided_by = Set(Some(decider.decider_id));
    change.decided_at = Set(Some(rules.now));
    change.decision_reason = Set(reason);
    change.reviewed_audit_id = Set(current.submitted_audit_id);
    Ok(change.update(db).await?)
}

/// Releases the confirmed versions after checking the batch under the hackathon lock.
async fn release(
    db: &DatabaseTransaction,
    hackathon_id: Uuid,
    form: Option<&str>,
    versions: &HashMap<Uuid, i32>,
    all: bool,
) -> Result<Vec<application::Model>, ApiError> {
    let applications = responses_in(hackathon_id, form, ApplicationAccess::Manager);
    let query = if all {
        applications.filter(application::Column::PreliminaryStatus.is_not_null())
    } else {
        applications.filter(application::Column::UserId.is_in(versions.keys().copied()))
    };
    let current = query
        .order_by_asc(application::Column::Id)
        .lock_exclusive()
        .all(db)
        .await?;
    if current.len() != versions.len()
        || current
            .iter()
            .any(|model| versions.get(&model.user_id) != Some(&model.version))
    {
        return Err(ApiError::Stale(
            "The decisions changed after you opened the confirmation. Reload and review them before releasing."
                .into(),
        ));
    }

    let rules = confirmation_rules(db, hackathon_id).await?;
    let mut released = Vec::new();
    for model in current {
        let Some(status) = model.preliminary_status.clone() else {
            if model.decision_released_at.is_some() {
                continue;
            }
            return Err(ApiError::Stale(
                "An applicant no longer has a decision to release.".into(),
            ));
        };
        if model.attendance_status == Some(db_enum::AttendanceStatus::Confirmed) {
            return Err(ApiError::Conflict(
                "An applicant confirmed attendance before this change was released.".into(),
            ));
        }
        let mut change = application::ActiveModel::from(model);
        show_decision(&mut change, form, &status, &rules)?;
        released.push(change.update(db).await?);
    }
    Ok(released)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn submitted(
        status: db_enum::ApplicationStatus,
        released: bool,
    ) -> anyhow::Result<application::Model> {
        let at = DateTimeWithTimeZone::parse_from_rfc3339("2026-12-01T00:00:00Z")?;
        Ok(application::Model {
            id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            hackathon_id: Uuid::new_v4(),
            status: Some(if !released && is_decision(&status) {
                db_enum::ApplicationStatus::Pending
            } else {
                status.clone()
            }),
            preliminary_status: (!released && is_decision(&status)).then_some(status),
            data: Value::Object(Map::new()),
            draft_data: Value::Object(Map::new()),
            submitted_audit_id: None,
            reviewed_audit_id: None,
            decided_by: None,
            submitted_at: Some(at),
            decided_at: None,
            decision_reason: None,
            attendance_status: None,
            confirmation_deadline: None,
            decision_released_at: released.then_some(at),
            is_active: true,
            version: 1,
            attachments: Value::Array(Vec::new()),
            form_slug: None,
        })
    }

    #[test]
    fn only_released_decisions_are_visible_to_applicants() -> anyhow::Result<()> {
        use db_enum::ApplicationStatus::{Accepted, Pending, Rejected, Waitlisted, Withdrawn};
        for (status, released, pending) in [
            (Pending, false, true),
            (Accepted, false, true),
            (Rejected, false, true),
            (Waitlisted, false, true),
            (Accepted, true, false),
            (Rejected, true, false),
            (Waitlisted, true, false),
            (Withdrawn, false, false),
        ] {
            let model = submitted(status.clone(), released)?;
            assert_eq!(appears_pending(&model), pending, "{status:?} {released}");
            assert_eq!(
                ensure_editable(&model, false).is_ok(),
                pending,
                "{status:?} {released}"
            );
        }
        Ok(())
    }

    #[test]
    fn lock_on_decision_blocks_edits_before_release() -> anyhow::Result<()> {
        use db_enum::ApplicationStatus::{Accepted, Pending, Rejected, Waitlisted};

        for status in [Accepted, Rejected, Waitlisted] {
            let model = submitted(status, false)?;
            assert!(appears_pending(&model));
            assert!(matches!(
                ensure_editable(&model, true),
                Err(ApiError::Conflict(_))
            ));
        }
        let mut model = submitted(Pending, false)?;
        assert!(ensure_editable(&model, true).is_ok());
        model.status = None;
        model.submitted_at = None;
        assert!(ensure_editable(&model, true).is_ok());
        Ok(())
    }

    #[test]
    fn bulk_targets_are_distinct_and_nonempty() {
        let id = Uuid::new_v4();
        assert!(ensure_distinct(&[], "user_ids").is_err());
        assert!(ensure_distinct(&[id, id], "user_ids").is_err());
        assert!(ensure_distinct(&[id, Uuid::new_v4()], "user_ids").is_ok());
    }
}
