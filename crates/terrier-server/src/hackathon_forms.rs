use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{FromRequestParts, Query, State},
    http::request::Parts,
    routing::get,
};
use sea_orm::{
    ActiveEnum, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QuerySelect,
    entity::prelude::DateTimeWithTimeZone, sea_query::Expr,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    applications::applications_in,
    auth::policy::{ApplicationAccess, Auth, FormViewer, ListForms},
    entities::{
        application, hackathon,
        sea_orm_active_enums::{ApplicationStatus, AttendanceStatus, HackathonRole},
        user_hackathon_role,
    },
    error::ApiError,
    files::{FileField, FileFields, validate_file_fields},
    forms::Form,
    hackathons::is_slug,
    state::AppState,
};

const TITLE_LIMIT: usize = 255;
const DESCRIPTION_LIMIT: usize = 1000;

#[derive(OpenApi)]
#[openapi(paths(list_forms))]
pub struct HackathonFormsApiDoc;

pub fn routes() -> Router<AppState> {
    Router::new().route("/hackathons/{slug}/forms", get(list_forms))
}

/// Selects one of the hackathon's forms.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct FormQuery {
    /// Slug of one of the hackathon's other forms. Omit it for the hackathon application.
    pub form: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for FormQuery {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(query) = Query::<Self>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Choose one form.".into()))?;
        Ok(query)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FormKind {
    /// Collects answers only.
    Information,
    /// Application managers accept, waitlist or reject each response.
    Decision,
}

/// People who can fill in a form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Audience {
    /// Hackers who submitted the hackathon application and did not withdraw it.
    Applicants,
    /// Applicants whose acceptance was released.
    Accepted,
    /// Accepted applicants who confirmed attendance.
    Attendees,
    Judges,
    Sponsors,
    Organizers,
}

/// A form organizers add beside the hackathon application.
#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct HackathonForm {
    /// Identifies the form in links and its responses, so it can't change once people respond.
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub kind: FormKind,
    /// Anyone in at least one of these groups can fill in the form.
    pub audience: BTreeSet<Audience>,
    /// When people can start filling in the form. Omit it to open the form now.
    #[serde(default)]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub opens_at: Option<DateTimeWithTimeZone>,
    /// When the form stops accepting changes. Omit it to keep the form open.
    #[serde(default)]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub closes_at: Option<DateTimeWithTimeZone>,
    /// Whether people can edit a submitted response while the form is open and undecided.
    #[serde(default = "enabled")]
    pub allow_edits: bool,
    /// Whether recording a decision locks edits before it is released.
    #[serde(default)]
    pub lock_edits_on_decision: bool,
    /// The questions, in the same format as the application form.
    #[schema(value_type = Form)]
    pub form_schema: Value,
    /// Upload rules keyed by file question.
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, FileField>)]
    pub file_fields: FileFields,
}

const fn enabled() -> bool {
    true
}

impl HackathonForm {
    pub fn invites(&self, groups: &BTreeSet<Audience>) -> bool {
        !self.audience.is_disjoint(groups)
    }

    fn has_opened(&self, now: DateTimeWithTimeZone) -> bool {
        self.opens_at.is_none_or(|opens_at| opens_at <= now)
    }

    pub fn ensure_open(&self, now: DateTimeWithTimeZone) -> Result<(), ApiError> {
        if !self.has_opened(now) {
            return Err(ApiError::Conflict("This form isn't open yet.".into()));
        }
        if self.closes_at.is_some_and(|closes_at| closes_at <= now) {
            return Err(ApiError::Conflict("This form is closed.".into()));
        }
        Ok(())
    }
}

/// The forms saved in a hackathon's `data`.
fn stored(data: &Value) -> Result<Vec<HackathonForm>, ApiError> {
    let Some(forms) = data.get("forms") else {
        return Ok(Vec::new());
    };
    serde_json::from_value(forms.clone())
        .context("stored hackathon forms are invalid")
        .map_err(ApiError::Internal)
}

/// Finds a form in a hackathon's `data`.
pub(crate) fn find(data: &Value, slug: &str) -> Result<HackathonForm, ApiError> {
    stored(data)?
        .into_iter()
        .find(|form| form.slug == slug)
        .ok_or(ApiError::NotFound)
}

pub(crate) async fn load(
    db: &impl ConnectionTrait,
    hackathon_id: Uuid,
    slug: &str,
) -> Result<HackathonForm, ApiError> {
    let data = hackathon::Entity::find_by_id(hackathon_id)
        .filter(hackathon::Column::IsActive.eq(true))
        .select_only()
        .column(hackathon::Column::Data)
        .into_tuple::<Value>()
        .one(db)
        .await?
        .ok_or(ApiError::NotFound)?;
    find(&data, slug)
}

/// The groups a user belongs to in a hackathon. A preliminary acceptance doesn't count, so a form can't reveal it.
pub(crate) async fn groups(
    db: &impl ConnectionTrait,
    user_id: Uuid,
    hackathon_id: Uuid,
) -> Result<BTreeSet<Audience>, ApiError> {
    let membership = user_hackathon_role::Entity::find_by_id((user_id, hackathon_id))
        .filter(user_hackathon_role::Column::IsActive.eq(true))
        .one(db)
        .await?;
    let Some(membership) = membership else {
        return Ok(BTreeSet::new());
    };
    match membership.role {
        HackathonRole::Judge => return Ok(BTreeSet::from([Audience::Judges])),
        HackathonRole::Sponsor => return Ok(BTreeSet::from([Audience::Sponsors])),
        HackathonRole::Organizer => return Ok(BTreeSet::from([Audience::Organizers])),
        HackathonRole::Hacker => {}
    }
    let current = applications_in(hackathon_id, ApplicationAccess::Owner)
        .filter(application::Column::UserId.eq(user_id))
        .one(db)
        .await?;
    let mut groups = BTreeSet::new();
    let Some(current) = current else {
        return Ok(groups);
    };
    if current
        .status
        .as_ref()
        .is_some_and(|status| *status != ApplicationStatus::Withdrawn)
    {
        groups.insert(Audience::Applicants);
    }
    if current.status == Some(ApplicationStatus::Accepted) {
        groups.insert(Audience::Accepted);
    }
    if current.attendance_status == Some(AttendanceStatus::Confirmed) {
        groups.insert(Audience::Attendees);
    }
    Ok(groups)
}

pub(crate) fn validate(forms: &[HackathonForm]) -> Result<(), ApiError> {
    let mut errors = BTreeMap::new();
    let mut slugs = HashSet::new();
    for (index, form) in forms.iter().enumerate() {
        let at = |part: &str| format!("forms[{index}].{part}");
        if !is_slug(&form.slug) {
            errors.insert(
                at("slug"),
                "Use up to 80 lowercase letters, numbers, and single hyphens.".into(),
            );
        } else if !slugs.insert(form.slug.as_str()) {
            errors.insert(at("slug"), "Another form already uses this slug.".into());
        }
        if form.title.trim().is_empty() || form.title.chars().count() > TITLE_LIMIT {
            errors.insert(at("title"), format!("Use 1 to {TITLE_LIMIT} characters."));
        }
        if form.description.chars().count() > DESCRIPTION_LIMIT {
            errors.insert(
                at("description"),
                format!("Use at most {DESCRIPTION_LIMIT} characters."),
            );
        }
        if form.audience.is_empty() {
            errors.insert(at("audience"), "Choose who can fill in this form.".into());
        }
        if let (Some(opens_at), Some(closes_at)) = (form.opens_at, form.closes_at)
            && closes_at <= opens_at
        {
            errors.insert(
                at("closes_at"),
                "Set the closing time after the opening time.".into(),
            );
        }
        let question_errors = match Form::parse(&form.form_schema) {
            Ok(questions) => questions.check_file_questions(&form.file_fields),
            Err(question_errors) => question_errors,
        };
        for (path, message) in question_errors {
            let key = if path.is_empty() {
                at("form_schema")
            } else {
                at(&format!("form_schema.{path}"))
            };
            errors.insert(key, message);
        }
        validate_file_fields(&at("file_fields"), &form.file_fields, &mut errors);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ApiError::Validation(errors))
    }
}

/// Returns the hackathon's `data` with its forms replaced, keeping every form that has responses.
pub(crate) async fn replace(
    db: &impl ConnectionTrait,
    current: &hackathon::Model,
    forms: &[HackathonForm],
) -> Result<Value, ApiError> {
    let answered: HashSet<String> = application::Entity::find()
        .filter(application::Column::HackathonId.eq(current.id))
        .filter(application::Column::FormSlug.is_not_null())
        .select_only()
        .column(application::Column::FormSlug)
        .distinct()
        .into_tuple()
        .all(db)
        .await?
        .into_iter()
        .collect();
    for form in stored(&current.data)? {
        if !answered.contains(&form.slug) {
            continue;
        }
        let title = &form.title;
        match forms.iter().find(|next| next.slug == form.slug) {
            None => {
                return Err(ApiError::Conflict(format!(
                    "People have responded to \"{title}\", so it can't be deleted. Set a closing time instead."
                )));
            }
            Some(next) if next.kind != form.kind => {
                return Err(ApiError::Conflict(format!(
                    "People have responded to \"{title}\", so its type can't change."
                )));
            }
            Some(_) => {}
        }
    }
    let mut data = current.data.clone();
    data.as_object_mut()
        .context("hackathon data is not an object")
        .map_err(ApiError::Internal)?
        .insert(
            "forms".into(),
            serde_json::to_value(forms)
                .context("serialize hackathon forms")
                .map_err(ApiError::Internal)?,
        );
    Ok(data)
}

/// The caller's own response to a form.
#[derive(Serialize, ToSchema)]
struct FormResponse {
    /// `null` while the response is a draft. A submitted response to an information form stays `pending`.
    status: Option<String>,
    submitted_at: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct ListedForm {
    #[serde(flatten)]
    form: HackathonForm,
    /// Whether the caller is in the form's audience.
    invited: bool,
    /// Omitted until the caller saves a response.
    #[serde(skip_serializing_if = "Option::is_none")]
    response: Option<FormResponse>,
}

#[derive(Serialize, ToSchema)]
struct FormList {
    forms: Vec<ListedForm>,
    /// Whether the caller may edit the forms. Editors also get forms they can't fill in.
    can_edit: bool,
    /// Whether the hackathon application is for the caller. Judges, sponsors and organizers don't apply.
    can_apply: bool,
    /// The hackathon version these forms were read from. Send it back when saving forms.
    version: i32,
}

#[utoipa::path(get, path = "/api/hackathons/{slug}/forms", tag = "applications",
    description = "Lists the hackathon's other forms: those open or closed to the caller's group and those \
        they responded to. People who may edit forms get all of them. The hackathon application is not listed.",
    params(("slug" = String, Path, description = "Hackathon slug")),
    responses((status = 200, body = FormList),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn list_forms(
    auth: Auth<ListForms>,
    State(state): State<AppState>,
) -> Result<Json<FormList>, ApiError> {
    let FormViewer {
        hackathon,
        user_id,
        can_edit,
    } = auth.data;
    let now = hackathon::Entity::find_by_id(hackathon.id)
        .select_only()
        .expr_as(Expr::cust("statement_timestamp()"), "now")
        .into_tuple::<DateTimeWithTimeZone>()
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let groups = groups(&state.db, user_id, hackathon.id).await?;
    let can_apply = groups.is_disjoint(&BTreeSet::from([
        Audience::Judges,
        Audience::Sponsors,
        Audience::Organizers,
    ]));
    let mut responses: HashMap<String, FormResponse> = application::Entity::find()
        .filter(application::Column::HackathonId.eq(hackathon.id))
        .filter(application::Column::UserId.eq(user_id))
        .filter(application::Column::IsActive.eq(true))
        .filter(application::Column::FormSlug.is_not_null())
        .all(&state.db)
        .await?
        .into_iter()
        .filter_map(|model| {
            let response = FormResponse {
                status: model.status.map(|status| status.to_value()),
                submitted_at: model.submitted_at.map(|at| at.to_rfc3339()),
            };
            Some((model.form_slug?, response))
        })
        .collect();
    let forms = stored(&hackathon.data)?
        .into_iter()
        .filter_map(|form| {
            let invited = form.invites(&groups);
            let response = responses.remove(&form.slug);
            (can_edit || response.is_some() || (invited && form.has_opened(now))).then_some(
                ListedForm {
                    form,
                    invited,
                    response,
                },
            )
        })
        .collect();
    Ok(Json(FormList {
        forms,
        can_edit,
        can_apply,
        version: hackathon.version,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn form(changes: &Value) -> anyhow::Result<HackathonForm> {
        let mut form = json!({
            "slug": "travel",
            "title": "Travel",
            "kind": "information",
            "audience": ["accepted"],
            "form_schema": {"sections": []},
        });
        for (key, value) in changes.as_object().into_iter().flatten() {
            form[key] = value.clone();
        }
        Ok(serde_json::from_value(form)?)
    }

    fn invalid(forms: &[HackathonForm]) -> Vec<String> {
        match validate(forms) {
            Err(ApiError::Validation(errors)) => errors.into_keys().collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn form_settings_are_checked() -> anyhow::Result<()> {
        assert!(validate(&[form(&json!({}))?]).is_ok());
        for (changes, key) in [
            (json!({"slug": "Travel Form"}), "forms[0].slug"),
            (json!({"title": " "}), "forms[0].title"),
            (json!({"audience": []}), "forms[0].audience"),
            (
                json!({"opens_at": "2027-01-02T00:00:00Z", "closes_at": "2027-01-01T00:00:00Z"}),
                "forms[0].closes_at",
            ),
            (
                json!({"form_schema": {"sections": [{"title": "", "rows": []}]}}),
                "forms[0].form_schema.sections[0].title",
            ),
            (
                json!({"file_fields": {"Bad Key": {}}}),
                "forms[0].file_fields.Bad Key",
            ),
        ] {
            assert_eq!(invalid(&[form(&changes)?]), [key], "{changes}");
        }
        assert_eq!(
            invalid(&[form(&json!({}))?, form(&json!({}))?]),
            ["forms[1].slug"]
        );
        Ok(())
    }

    #[test]
    fn forms_accept_responses_between_their_times() -> anyhow::Result<()> {
        let window = form(
            &json!({"opens_at": "2027-01-01T00:00:00Z", "closes_at": "2027-01-02T00:00:00Z"}),
        )?;
        for (now, open) in [
            ("2026-12-31T23:59:59Z", false),
            ("2027-01-01T00:00:00Z", true),
            ("2027-01-02T00:00:00Z", false),
        ] {
            let now = DateTimeWithTimeZone::parse_from_rfc3339(now)?;
            assert_eq!(window.ensure_open(now).is_ok(), open, "{now}");
        }
        assert!(
            form(&json!({}))?
                .ensure_open(DateTimeWithTimeZone::parse_from_rfc3339(
                    "2027-01-01T00:00:00Z"
                )?)
                .is_ok()
        );
        Ok(())
    }
}
