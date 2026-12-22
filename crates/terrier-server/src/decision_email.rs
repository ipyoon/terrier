mod delivery;

use std::collections::BTreeMap;

use anyhow::Context;
use axum::{Json, Router, extract::State, routing::get};
use sea_orm::{
    ActiveValue::Set,
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
    sea_query::{Expr, OnConflict},
};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    audit::{Audit, Scope},
    audited,
    auth::policy::{Auth, ManageApplications},
    entities::{
        application, decision_email_outbox as outbox, decision_email_settings as email_settings,
        hackathon, reimbursement_application,
        sea_orm_active_enums::{ApplicationStatus, ReimbursementStatus},
        user,
    },
    error::{ApiError, ErrorResponse},
    reimbursements::travel_release_message,
    state::AppState,
};

pub use delivery::DecisionEmailDelivery;

#[derive(OpenApi)]
#[openapi(paths(read, save))]
pub struct DecisionEmailApiDoc;

#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct DecisionEmailTemplate {
    subject: String,
    message: String,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct DecisionEmailSettings {
    enabled: bool,
    accepted: DecisionEmailTemplate,
    waitlisted: DecisionEmailTemplate,
    rejected: DecisionEmailTemplate,
}

impl Default for DecisionEmailSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            accepted: DecisionEmailTemplate {
                subject: "{hackathon}: You're accepted".into(),
                message: "Congratulations! We'd love to see you at {hackathon}. Open your application to confirm or decline your offer.".into(),
            },
            waitlisted: DecisionEmailTemplate {
                subject: "{hackathon}: You're on the waitlist".into(),
                message: "Thank you for applying to {hackathon}. We've placed you on the waitlist. You can check your application for updates.".into(),
            },
            rejected: DecisionEmailTemplate {
                subject: "{hackathon}: Application decision".into(),
                message: "Thank you for applying to {hackathon}. We aren't able to offer you a spot this year. We appreciate the time you put into your application.".into(),
            },
        }
    }
}

impl DecisionEmailSettings {
    fn validate(&self) -> Result<(), ApiError> {
        let mut errors = BTreeMap::new();
        for (outcome, template) in [
            ("accepted", &self.accepted),
            ("waitlisted", &self.waitlisted),
            ("rejected", &self.rejected),
        ] {
            if template.subject.trim().is_empty()
                || template.subject.chars().count() > 200
                || template.subject.chars().any(char::is_control)
            {
                errors.insert(
                    format!("{outcome}.subject"),
                    "Enter a subject of 1 to 200 characters on one line.".into(),
                );
            }
            if template.message.trim().is_empty() || template.message.chars().count() > 10000 {
                errors.insert(
                    format!("{outcome}.message"),
                    "Enter a message of 1 to 10,000 characters.".into(),
                );
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Validation(errors))
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
struct DecisionEmailConfiguration {
    version: i32,
    settings: DecisionEmailSettings,
}

async fn configuration(
    db: &impl ConnectionTrait,
    hackathon_id: Uuid,
) -> Result<DecisionEmailConfiguration, ApiError> {
    match email_settings::Entity::find_by_id(hackathon_id)
        .one(db)
        .await?
    {
        Some(row) => Ok(DecisionEmailConfiguration {
            version: row.version,
            settings: serde_json::from_value(row.settings)
                .context("read decision email settings")
                .map_err(ApiError::Internal)?,
        }),
        None => Ok(DecisionEmailConfiguration {
            version: 0,
            settings: DecisionEmailSettings::default(),
        }),
    }
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/hackathons/{slug}/decision-email", get(read).put(save))
}

#[utoipa::path(get, path = "/api/hackathons/{slug}/decision-email", operation_id = "read_decision_email",
    params(("slug" = String, Path)),
    responses((status = OK, body = DecisionEmailConfiguration), (status = FORBIDDEN, body = ErrorResponse)))]
async fn read(
    auth: Auth<ManageApplications>,
    State(state): State<AppState>,
) -> Result<Json<DecisionEmailConfiguration>, ApiError> {
    Ok(Json(
        configuration(&state.db, auth.data.hackathon_id).await?,
    ))
}

#[utoipa::path(put, path = "/api/hackathons/{slug}/decision-email", operation_id = "save_decision_email",
    params(("slug" = String, Path)), request_body = DecisionEmailConfiguration,
    responses((status = OK, body = DecisionEmailConfiguration), (status = CONFLICT, body = ErrorResponse),
        (status = FORBIDDEN, body = ErrorResponse), (status = UNPROCESSABLE_ENTITY, body = ErrorResponse)))]
async fn save(
    auth: Auth<ManageApplications>,
    audit: Audit,
    Json(input): Json<DecisionEmailConfiguration>,
) -> Result<Json<DecisionEmailConfiguration>, ApiError> {
    input.settings.validate()?;
    let id = auth.data.hackathon_id;
    let saved = audited!(audit, Scope::HackathonExclusive(id), |db| {
        let current = configuration(db, id).await?;
        if current.version != input.version {
            return Err(ApiError::Stale(
                "Email settings changed. Reload before saving.".into(),
            ));
        }
        let version = current.version + 1;
        let settings = serde_json::to_value(&input.settings)
            .context("serialize decision email settings")
            .map_err(ApiError::Internal)?;
        email_settings::Entity::insert(email_settings::ActiveModel {
            hackathon_id: Set(id),
            version: Set(version),
            settings: Set(settings),
        })
        .on_conflict(
            OnConflict::column(email_settings::Column::HackathonId)
                .update_columns([
                    email_settings::Column::Version,
                    email_settings::Column::Settings,
                ])
                .to_owned(),
        )
        .exec_without_returning(db)
        .await?;
        Ok(DecisionEmailConfiguration {
            version,
            settings: input.settings,
        })
    })
    .await?;
    Ok(Json(saved))
}

async fn partial_messages(
    db: &DatabaseTransaction,
    hackathon_id: Uuid,
    released: &[application::Model],
) -> Result<BTreeMap<Uuid, Vec<String>>, ApiError> {
    use reimbursement_application::Column;

    let accepted = released
        .iter()
        .filter(|model| model.status == Some(ApplicationStatus::Accepted))
        .map(|model| model.id)
        .collect::<Vec<_>>();
    let mut messages = BTreeMap::<Uuid, Vec<String>>::new();
    if accepted.is_empty() {
        return Ok(messages);
    }
    let requests = reimbursement_application::Entity::find()
        .select_only()
        .columns([Column::ApplicationId, Column::PartialMessage])
        .filter(Column::HackathonId.eq(hackathon_id))
        .filter(Column::ApplicationId.is_in(accepted))
        .filter(Column::Status.eq(ReimbursementStatus::Partial))
        .order_by_asc(Column::CategoryKey)
        .into_tuple::<(Uuid, String)>()
        .all(db)
        .await?;
    for (id, message) in requests {
        messages.entry(id).or_default().push(message);
    }
    Ok(messages)
}

pub(crate) async fn supersede_queued(
    db: &DatabaseTransaction,
    application_ids: impl IntoIterator<Item = Uuid>,
) -> Result<(), ApiError> {
    outbox::Entity::update_many()
        .col_expr(outbox::Column::Status, Expr::val("superseded"))
        .filter(outbox::Column::ApplicationId.is_in(application_ids))
        .filter(outbox::Column::Status.eq("queued"))
        .exec(db)
        .await?;
    Ok(())
}

pub(crate) async fn enqueue(
    db: &DatabaseTransaction,
    hackathon_id: Uuid,
    released: &[application::Model],
) -> Result<(), ApiError> {
    if released.is_empty() {
        return Ok(());
    }
    supersede_queued(db, released.iter().map(|model| model.id)).await?;
    let settings = configuration(db, hackathon_id).await?.settings;
    if !settings.enabled {
        return Ok(());
    }
    let event = hackathon::Entity::find_by_id(hackathon_id)
        .one(db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let path = format!("hackathons/{}/apply/", event.slug);
    let funding = partial_messages(db, hackathon_id, released).await?;
    for model in released {
        let template = match model.status {
            Some(ApplicationStatus::Accepted) => &settings.accepted,
            Some(ApplicationStatus::Waitlisted) => &settings.waitlisted,
            Some(ApplicationStatus::Rejected) => &settings.rejected,
            _ => {
                return Err(ApiError::Internal(anyhow::anyhow!(
                    "released application has no decision"
                )));
            }
        };
        let recipient = user::Entity::find_by_id(model.user_id)
            .one(db)
            .await?
            .ok_or(ApiError::NotFound)?;
        let safe_name = event.name.replace(char::is_control, " ");
        let subject = template.subject.trim().replace("{hackathon}", &safe_name);
        let mut message = template.message.trim().replace("{hackathon}", &event.name);
        if let Some(offers) = funding.get(&model.id) {
            for offer in offers {
                message.push_str("\n\n");
                message.push_str(offer.trim());
            }
        }
        if model.status == Some(ApplicationStatus::Accepted)
            && let Some(travel) = travel_release_message(db, &event, model).await?
        {
            message.push_str("\n\n");
            message.push_str(&travel);
        }
        let confirmation_deadline_label = model
            .confirmation_deadline
            .map(|deadline| {
                let zone = jiff::tz::TimeZone::get(&event.time_zone)?;
                let timestamp: jiff::Timestamp = deadline.to_rfc3339().parse()?;
                let local = timestamp.to_zoned(zone);
                let format = if event.confirmation_window_days.is_some() {
                    "%B %-d, %Y"
                } else {
                    "%B %-d, %Y at %-I:%M %p %Z"
                };
                Ok::<_, jiff::Error>(local.strftime(format).to_string())
            })
            .transpose()
            .context("format confirmation deadline")
            .map_err(ApiError::Internal)?;
        outbox::Entity::insert(outbox::ActiveModel {
            id: Set(Uuid::new_v4()),
            application_id: Set(model.id),
            release_version: Set(model.version),
            recipient: Set(recipient.email),
            subject: Set(subject),
            message: Set(message),
            application_path: Set(path.clone()),
            confirmation_deadline: Set(model.confirmation_deadline),
            confirmation_deadline_label: Set(confirmation_deadline_label),
            ..Default::default()
        })
        .exec_without_returning(db)
        .await?;
    }
    Ok(())
}
