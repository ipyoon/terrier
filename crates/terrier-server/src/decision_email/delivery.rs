use std::{path::PathBuf, time::Duration};

use anyhow::Context;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, FromQueryResult, Statement};
use url::Url;
use uuid::Uuid;

enum Transport {
    Capture(PathBuf),
    Smtp {
        client: AsyncSmtpTransport<Tokio1Executor>,
        sender: Mailbox,
        reply_to: Mailbox,
    },
}

pub struct DecisionEmailDelivery {
    transport: Transport,
    origin: Url,
}

#[derive(FromQueryResult)]
struct Job {
    id: Uuid,
    recipient: String,
    subject: String,
    message: String,
    application_path: String,
    confirmation_deadline: Option<sea_orm::entity::prelude::DateTimeWithTimeZone>,
    attempts: i32,
}

enum ResultStatus {
    Sent,
    Retry,
    Failed,
}

impl DecisionEmailDelivery {
    pub fn from_env(origin: Url) -> anyhow::Result<Option<Self>> {
        let capture = std::env::var_os("DECISION_EMAIL_CAPTURE_DIR");
        let smtp = [
            "EMAIL_FROM",
            "EMAIL_INBOX",
            "SMTP_HOST",
            "SMTP_PORT",
            "SMTP_USERNAME",
            "SMTP_PASSWORD",
        ];
        let smtp_configured = smtp.iter().any(|key| std::env::var_os(key).is_some());
        if capture.is_none() && !smtp_configured {
            return Ok(None);
        }
        anyhow::ensure!(
            capture.is_none() || !smtp_configured,
            "configure either SMTP or decision email capture"
        );
        anyhow::ensure!(
            capture.is_some() || origin.scheme() == "https",
            "APP_URL must use HTTPS for SMTP delivery"
        );
        let transport = if let Some(dir) = capture {
            let dir = PathBuf::from(dir);
            anyhow::ensure!(
                dir.is_absolute() && dir.is_dir(),
                "DECISION_EMAIL_CAPTURE_DIR must be an existing absolute directory"
            );
            Transport::Capture(dir)
        } else {
            let client = AsyncSmtpTransport::<Tokio1Executor>::relay(&required("SMTP_HOST")?)?
                .port(
                    required("SMTP_PORT")?
                        .parse()
                        .context("invalid SMTP_PORT")?,
                )
                .credentials(Credentials::new(
                    required("SMTP_USERNAME")?,
                    required("SMTP_PASSWORD")?,
                ))
                .timeout(Some(Duration::from_secs(20)))
                .build();
            Transport::Smtp {
                client,
                sender: required("EMAIL_FROM")?
                    .parse()
                    .context("invalid EMAIL_FROM")?,
                reply_to: required("EMAIL_INBOX")?
                    .parse()
                    .context("invalid EMAIL_INBOX")?,
            }
        };
        Ok(Some(Self { transport, origin }))
    }

    pub async fn run(self, db: DatabaseConnection) {
        loop {
            match self.process(&db).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => tracing::error!(%error, "decision email queue operation failed"),
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    async fn process(&self, db: &DatabaseConnection) -> anyhow::Result<bool> {
        let lease = Uuid::new_v4();
        let job = Job::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "WITH claim AS (
                SELECT id FROM decision_email_outbox
                WHERE status = 'queued' AND next_attempt_at <= now()
                ORDER BY next_attempt_at, id
                LIMIT 1 FOR UPDATE SKIP LOCKED
            )
            UPDATE decision_email_outbox o
            SET lease_id = $1, attempts = attempts + 1, next_attempt_at = now() + interval '5 minutes'
            FROM claim WHERE o.id = claim.id
            RETURNING o.id, recipient, subject, message, application_path, confirmation_deadline, attempts",
            [lease.into()],
        )).one(db).await?;
        let Some(job) = job else { return Ok(false) };
        let result = if job.attempts > 5 {
            ResultStatus::Failed
        } else {
            self.deliver(&job).await
        };
        let (status, delay) = match result {
            ResultStatus::Sent => ("sent", 0),
            ResultStatus::Retry if job.attempts < 5 => ("queued", 30 * (1 << (job.attempts - 1))),
            ResultStatus::Retry | ResultStatus::Failed => {
                tracing::warn!(email_id = %job.id, attempts = job.attempts, "decision email delivery failed");
                ("failed", 0)
            }
        };
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE decision_email_outbox SET status = $3, lease_id = NULL,
                next_attempt_at = now() + make_interval(secs => $4)
             WHERE id = $1 AND lease_id = $2 AND status = 'queued'",
            [
                job.id.into(),
                lease.into(),
                status.into(),
                f64::from(delay).into(),
            ],
        ))
        .await?;
        Ok(true)
    }

    async fn deliver(&self, job: &Job) -> ResultStatus {
        let Ok(recipient) = job.recipient.parse::<Mailbox>() else {
            return ResultStatus::Failed;
        };
        let Ok(link) = self.origin.join(&job.application_path) else {
            return ResultStatus::Failed;
        };
        let mut body = job.message.clone();
        if let Some(deadline) = job.confirmation_deadline {
            body.push_str(&format!(
                "\n\nConfirm by {}.",
                deadline.format("%B %-d, %Y at %-I:%M %p %:z")
            ));
        }
        body.push_str(&format!("\n\nOpen your application: {link}\n"));
        let mut message = Message::builder()
            .to(recipient)
            .message_id(Some(format!(
                "<{}@{}>",
                job.id,
                self.origin.host_str().unwrap_or("localhost")
            )))
            .subject(&job.subject)
            .header(ContentType::TEXT_PLAIN);
        message = match &self.transport {
            Transport::Capture(_) => message.from(
                "Terrier <capture@example.test>"
                    .parse()
                    .expect("valid capture sender"),
            ),
            Transport::Smtp {
                sender, reply_to, ..
            } => message.from(sender.clone()).reply_to(reply_to.clone()),
        };
        let Ok(message) = message.body(body) else {
            return ResultStatus::Failed;
        };
        match &self.transport {
            Transport::Capture(dir) => {
                let pending = dir.join(format!("{}.tmp", job.id));
                let final_path = dir.join(format!("{}.eml", job.id));
                if tokio::fs::write(&pending, message.formatted())
                    .await
                    .is_ok()
                    && tokio::fs::rename(pending, final_path).await.is_ok()
                {
                    ResultStatus::Sent
                } else {
                    ResultStatus::Retry
                }
            }
            Transport::Smtp { client, .. } => match client.send(message).await {
                Ok(_) => ResultStatus::Sent,
                Err(error) if error.is_permanent() => ResultStatus::Failed,
                Err(_) => ResultStatus::Retry,
            },
        }
    }
}

fn required(key: &str) -> anyhow::Result<String> {
    let value =
        std::env::var(key).with_context(|| format!("{key} must be set for decision email"))?;
    anyhow::ensure!(!value.trim().is_empty(), "{key} must not be empty");
    Ok(value)
}
