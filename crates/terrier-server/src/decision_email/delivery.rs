use std::{path::PathBuf, time::Duration};

use anyhow::Context;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use sea_orm::{
    ColumnTrait, DatabaseConnection, EntityTrait, ExprTrait, QueryFilter, QueryOrder, QuerySelect,
    TransactionTrait,
    sea_query::{Expr, LockBehavior, LockType},
};
use url::Url;
use uuid::Uuid;

use crate::entities::decision_email_outbox as outbox;

enum Transport {
    Capture(PathBuf),
    Smtp {
        client: Box<AsyncSmtpTransport<Tokio1Executor>>,
        sender: Mailbox,
        reply_to: Mailbox,
    },
}

pub struct DecisionEmailDelivery {
    transport: Transport,
    origin: Url,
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
                client: Box::new(client),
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
        let transaction = db.begin().await?;
        let job = outbox::Entity::find()
            .filter(outbox::Column::Status.eq("queued"))
            .filter(Expr::col(outbox::Column::NextAttemptAt).lte(Expr::current_timestamp()))
            .order_by_asc(outbox::Column::NextAttemptAt)
            .order_by_asc(outbox::Column::Id)
            .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
            .one(&transaction)
            .await?;
        let Some(job) = job else {
            transaction.commit().await?;
            return Ok(false);
        };
        let claimed = outbox::Entity::update_many()
            .col_expr(outbox::Column::LeaseId, Expr::val(lease))
            .col_expr(
                outbox::Column::Attempts,
                Expr::col(outbox::Column::Attempts).add(1),
            )
            .col_expr(
                outbox::Column::NextAttemptAt,
                Expr::cust("CURRENT_TIMESTAMP + INTERVAL '5 minutes'"),
            )
            .filter(outbox::Column::Id.eq(job.id))
            .exec_with_returning(&transaction)
            .await?;
        let [job]: [outbox::Model; 1] = claimed
            .try_into()
            .map_err(|_| anyhow::anyhow!("expected one claimed decision email"))?;
        transaction.commit().await?;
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
        outbox::Entity::update_many()
            .col_expr(outbox::Column::Status, Expr::val(status))
            .col_expr(outbox::Column::LeaseId, Expr::val(None::<Uuid>))
            .col_expr(
                outbox::Column::NextAttemptAt,
                Expr::cust_with_values(
                    "CURRENT_TIMESTAMP + make_interval(secs => $1)",
                    [f64::from(delay)],
                ),
            )
            .filter(outbox::Column::Id.eq(job.id))
            .filter(outbox::Column::LeaseId.eq(lease))
            .filter(outbox::Column::Status.eq("queued"))
            .exec(db)
            .await?;
        Ok(true)
    }

    async fn deliver(&self, job: &outbox::Model) -> ResultStatus {
        let Ok(recipient) = job.recipient.parse::<Mailbox>() else {
            return ResultStatus::Failed;
        };
        let Ok(link) = self.origin.join(&job.application_path) else {
            return ResultStatus::Failed;
        };
        let mut body = job.message.clone();
        if let Some(label) = &job.confirmation_deadline_label {
            body.push_str(&format!("\n\nConfirm by {label}."));
        } else if let Some(deadline) = job.confirmation_deadline {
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
