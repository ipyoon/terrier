use std::collections::BTreeMap;

use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    routing::get,
};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait,
    QueryFilter, QuerySelect, Set,
    prelude::{DateTimeWithTimeZone, Decimal},
    sea_query::Expr,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    applications::applications_in,
    audit::{Audit, Scope},
    audited,
    auth::policy::{ApplicationAccess, Auth, DecideApplication, Decider, hackathon_access},
    entities::{
        application, hackathon, reimbursement_application as request,
        sea_orm_active_enums::{ApplicationStatus, ReimbursementStatus as Status},
    },
    error::{ApiError, ErrorResponse},
    hackathons::{travel_request_rule, travel_requests_allowed},
    state::AppState,
};

#[derive(OpenApi)]
#[openapi(paths(read_travel, save_travel))]
pub struct ReimbursementApiDoc;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/hackathons/{slug}/applications/{user_id}/travel-reimbursement",
        get(read_travel).put(save_travel),
    )
}

#[derive(Serialize, ToSchema)]
pub(crate) struct TravelReimbursement {
    status: String,
    version: i32,
    partial_message: Option<String>,
    approved_amount: Option<String>,
    currency: Option<String>,
}

impl From<request::Model> for TravelReimbursement {
    fn from(row: request::Model) -> Self {
        Self {
            status: row.status.to_value(),
            version: row.version,
            partial_message: row.partial_message,
            approved_amount: row.approved_amount.map(|amount| amount.to_string()),
            currency: row.currency,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct TravelDecision {
    /// Revision of the submitted application the manager reviewed.
    application_version: i32,
    /// Required for an existing request. Omit for the first decision.
    version: Option<i32>,
    /// Confirm the applicant asked for travel funding before creating a request.
    #[serde(default)]
    requested: bool,
    /// One of partial, approved or denied.
    status: String,
    /// Applicant-facing text for partial funding only.
    partial_message: Option<String>,
    /// Exact nonnegative decimal for full approval only.
    approved_amount: Option<String>,
    /// Three uppercase letters for full approval only.
    currency: Option<String>,
}

fn invalid(field: &str, message: &str) -> ApiError {
    ApiError::Validation(BTreeMap::from([(field.into(), message.into())]))
}

impl TravelDecision {
    fn apply(&self, row: &mut request::ActiveModel) -> Result<(), ApiError> {
        let status = match self.status.as_str() {
            "partial" => Status::Partial,
            "approved" => Status::Approved,
            "denied" => Status::Denied,
            _ => return Err(invalid("status", "Choose partial, approved or denied.")),
        };
        let message = self.partial_message.as_deref().map(str::trim);
        if status == Status::Partial {
            if message.is_none_or(|text| text.is_empty() || text.contains('\0')) {
                return Err(invalid(
                    "partial_message",
                    "Enter the funding offer for the acceptance email.",
                ));
            }
        } else if message.is_some() {
            return Err(invalid(
                "partial_message",
                "Only partial funding can include a message.",
            ));
        }
        let amount = if status == Status::Approved {
            let amount = self
                .approved_amount
                .as_deref()
                .filter(|text| text.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
                .and_then(|text| Decimal::from_str_exact(text).ok())
                .ok_or_else(|| invalid("approved_amount", "Enter a nonnegative decimal amount."))?;
            if !self
                .currency
                .as_deref()
                .is_some_and(|code| code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()))
            {
                return Err(invalid(
                    "currency",
                    "Enter a three-letter currency code such as USD.",
                ));
            }
            Some(amount)
        } else {
            if self.approved_amount.is_some() || self.currency.is_some() {
                return Err(invalid(
                    "approved_amount",
                    "Only full approval takes an amount and currency.",
                ));
            }
            None
        };
        row.status = Set(status);
        row.partial_message = Set(message.map(str::to_owned));
        row.approved_amount = Set(amount);
        row.currency = Set(self.currency.clone());
        Ok(())
    }
}

fn submitted(decider: &Decider) -> sea_orm::Select<application::Entity> {
    applications_in(decider.hackathon_id, ApplicationAccess::Manager)
        .filter(application::Column::UserId.eq(decider.applicant_id))
}

fn travel(application_id: Uuid) -> sea_orm::Select<request::Entity> {
    request::Entity::find()
        .filter(request::Column::ApplicationId.eq(application_id))
        .filter(request::Column::CategoryKey.eq("travel"))
}

pub(crate) const TRAVEL_DENIAL: &str = "Your travel reimbursement request was denied.";

pub(crate) async fn travel_outcome(
    db: &impl ConnectionTrait,
    application_id: Uuid,
) -> Result<Option<TravelReimbursement>, ApiError> {
    Ok(travel(application_id)
        .filter(request::Column::Status.is_in([
            Status::Approved,
            Status::Partial,
            Status::Paid,
            Status::Denied,
            Status::Rejected,
        ]))
        .one(db)
        .await?
        .map(Into::into))
}

pub(crate) async fn travel_release_message(
    db: &DatabaseTransaction,
    event: &hackathon::Model,
    application: &application::Model,
) -> Result<Option<String>, ApiError> {
    const NO_TRAVEL_FUNDING: &str = "You will not receive a travel reimbursement.";

    let rule = travel_request_rule(&event.reimbursement_categories, &event.application_schema);
    if let Some(existing) = travel(application.id).lock_exclusive().one(db).await? {
        if existing.status != Status::Pending {
            return Ok(match existing.status {
                Status::Denied | Status::Rejected => Some(TRAVEL_DENIAL.into()),
                Status::Approved | Status::Paid => {
                    Some(match (existing.approved_amount, existing.currency) {
                        (Some(amount), Some(currency)) => format!(
                            "Your travel reimbursement request was approved for {amount} {currency}."
                        ),
                        _ => "Your travel reimbursement request was approved.".into(),
                    })
                }
                _ => None,
            });
        }
        let mut change = request::ActiveModel::from(existing);
        change.status = Set(Status::Denied);
        change.decided_at = Set(application.decision_released_at);
        change.decision_reason = Set(Some(
            "No travel funding was approved before acceptance.".into(),
        ));
        change.update(db).await?;
        return Ok(rule.is_none().then(|| NO_TRAVEL_FUNDING.into()));
    }
    let Some((question, options)) = rule else {
        return Ok(None);
    };
    let requested = application.data.get(question).is_some_and(|answer| {
        if options.is_empty() {
            return answer.as_bool() == Some(true);
        }
        answer.as_str().is_some_and(|id| options.contains(&id))
            || answer.as_array().is_some_and(|answers| {
                answers
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .any(|id| options.contains(&id))
            })
    });
    if !travel_requests_allowed(&event.reimbursement_categories) || !requested {
        return Ok(None);
    }
    request::ActiveModel {
        id: Set(Uuid::new_v4()),
        application_id: Set(application.id),
        hackathon_id: Set(event.id),
        category_key: Set("travel".into()),
        status: Set(Status::Denied),
        data: Set(json!({})),
        decided_at: Set(application.decision_released_at),
        decision_reason: Set(Some(
            "No travel funding was approved before acceptance.".into(),
        )),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(None)
}

#[utoipa::path(get, path = "/api/hackathons/{slug}/applications/{user_id}/travel-reimbursement", tag = "applications",
    params(("slug" = String, Path), ("user_id" = String, Path)),
    responses((status = 200, body = Option<TravelReimbursement>),
        (status = 400, body = ErrorResponse), (status = 401, body = ErrorResponse),
        (status = 403, body = ErrorResponse), (status = 404, body = ErrorResponse),
        (status = 500, body = ErrorResponse)))]
async fn read_travel(
    auth: Auth<DecideApplication>,
    State(state): State<AppState>,
) -> Result<Json<Option<TravelReimbursement>>, ApiError> {
    let application = submitted(&auth.data)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(
        travel(application.id).one(&state.db).await?.map(Into::into),
    ))
}

#[utoipa::path(put, path = "/api/hackathons/{slug}/applications/{user_id}/travel-reimbursement", tag = "applications",
    params(("slug" = String, Path), ("user_id" = String, Path)), request_body = TravelDecision,
    responses((status = 200, body = TravelReimbursement),
        (status = 400, body = ErrorResponse), (status = 401, body = ErrorResponse),
        (status = 403, body = ErrorResponse), (status = 404, body = ErrorResponse),
        (status = 409, body = ErrorResponse), (status = 422, body = ErrorResponse),
        (status = 500, body = ErrorResponse)))]
async fn save_travel(
    auth: Auth<DecideApplication>,
    audit: Audit,
    input: Result<Json<TravelDecision>, JsonRejection>,
) -> Result<Json<TravelReimbursement>, ApiError> {
    let Json(input) = input.map_err(|_| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let decider = auth.data;
    let id = decider.hackathon_id;
    let saved = audited!(audit, Scope::Hackathon(id), |db| {
        hackathon_access(db, decider.decider_id, id).await?;
        let application = submitted(&decider)
            .lock_exclusive()
            .one(db)
            .await?
            .ok_or(ApiError::NotFound)?;
        if application.version != input.application_version {
            return Err(ApiError::Stale(
                "The application changed. Review it again before saving.".into(),
            ));
        }
        if application.status == Some(ApplicationStatus::Withdrawn) {
            return Err(ApiError::Conflict(
                "This applicant withdrew their application.".into(),
            ));
        }
        let current = travel(application.id).lock_exclusive().one(db).await?;
        if current.as_ref().map(|row| row.version) != input.version {
            return Err(ApiError::Stale(
                "Travel funding changed. Reload before saving.".into(),
            ));
        }
        let (categories, now) = hackathon::Entity::find_by_id(id)
            .select_only()
            .column(hackathon::Column::ReimbursementCategories)
            .expr_as(Expr::current_timestamp(), "now")
            .into_tuple::<(serde_json::Value, DateTimeWithTimeZone)>()
            .one(db)
            .await?
            .ok_or(ApiError::NotFound)?;
        let mut row = if let Some(existing) = current {
            if matches!(existing.status, Status::Paid | Status::Withdrawn) {
                return Err(ApiError::Conflict("This travel request is closed.".into()));
            }
            request::ActiveModel::from(existing)
        } else {
            if !travel_requests_allowed(&categories) {
                return Err(ApiError::Conflict(
                    "New travel requests are disabled for this hackathon.".into(),
                ));
            }
            if !input.requested {
                return Err(invalid(
                    "requested",
                    "Confirm that the applicant requested travel funding.",
                ));
            }
            request::ActiveModel {
                id: Set(Uuid::new_v4()),
                application_id: Set(application.id),
                hackathon_id: Set(id),
                category_key: Set("travel".into()),
                data: Set(json!({})),
                ..Default::default()
            }
        };
        input.apply(&mut row)?;
        row.decided_by = Set(Some(decider.decider_id));
        row.decided_at = Set(Some(now));
        row.decision_reason = Set(None);
        if input.version.is_some() {
            row.update(db).await.map_err(ApiError::from)
        } else {
            row.insert(db).await.map_err(ApiError::from)
        }
    })
    .await?;
    Ok(Json(saved.into()))
}
