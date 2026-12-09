mod delivery;

use std::collections::BTreeMap;

use anyhow::Context;
use axum::{Json, Router, extract::State, routing::get};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, EntityTrait, Statement};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    audit::{Audit, Scope},
    audited,
    auth::policy::{Auth, ManageApplications},
    entities::{application, hackathon, sea_orm_active_enums::ApplicationStatus, user},
    error::{ApiError, ErrorResponse},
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
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT version, settings FROM decision_email_settings WHERE hackathon_id = $1",
            [hackathon_id.into()],
        ))
        .await?;
    match row {
        Some(row) => Ok(DecisionEmailConfiguration {
            version: row.try_get("", "version")?,
            settings: serde_json::from_value(row.try_get("", "settings")?)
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
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO decision_email_settings (hackathon_id, version, settings)
             VALUES ($1, $2, $3) ON CONFLICT (hackathon_id)
             DO UPDATE SET version = EXCLUDED.version, settings = EXCLUDED.settings",
            [id.into(), version.into(), settings.into()],
        ))
        .await?;
        Ok(DecisionEmailConfiguration {
            version,
            settings: input.settings,
        })
    })
    .await?;
    Ok(Json(saved))
}

pub(crate) async fn enqueue(
    db: &DatabaseTransaction,
    hackathon_id: Uuid,
    released: &[application::Model],
) -> Result<(), ApiError> {
    let settings = configuration(db, hackathon_id).await?.settings;
    if released.is_empty() {
        return Ok(());
    }
    for model in released {
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE decision_email_outbox SET status = 'superseded'
             WHERE application_id = $1 AND status = 'queued'",
            [model.id.into()],
        ))
        .await?;
    }
    if !settings.enabled {
        return Ok(());
    }
    let event = hackathon::Entity::find_by_id(hackathon_id)
        .one(db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let path = format!("hackathons/{}/apply/", event.slug);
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
        let message = template.message.trim().replace("{hackathon}", &event.name);
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO decision_email_outbox
                 (id, application_id, release_version, recipient, subject, message, application_path, confirmation_deadline)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            [Uuid::new_v4().into(), model.id.into(), model.version.into(), recipient.email.into(),
             subject.into(), message.into(), path.clone().into(), model.confirmation_deadline.into()],
        )).await?;
    }
    Ok(())
}
