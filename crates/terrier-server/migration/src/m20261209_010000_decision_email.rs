use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE decision_email_settings (
                hackathon_id uuid PRIMARY KEY REFERENCES hackathon(id),
                version integer NOT NULL,
                settings jsonb NOT NULL
            );
            CREATE TABLE decision_email_outbox (
                id uuid PRIMARY KEY,
                application_id uuid NOT NULL REFERENCES application(id),
                release_version integer NOT NULL,
                recipient text NOT NULL,
                subject text NOT NULL,
                message text NOT NULL,
                application_path text NOT NULL,
                confirmation_deadline timestamptz,
                status text NOT NULL DEFAULT 'queued'
                    CHECK (status IN ('queued', 'sent', 'failed', 'superseded')),
                attempts integer NOT NULL DEFAULT 0,
                next_attempt_at timestamptz NOT NULL DEFAULT now(),
                lease_id uuid,
                UNIQUE (application_id, release_version)
            );
            CREATE INDEX decision_email_due ON decision_email_outbox (next_attempt_at)
                WHERE status = 'queued';",
            )
            .await
            .map(drop)
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "DROP TABLE decision_email_outbox; DROP TABLE decision_email_settings;",
            )
            .await
            .map(drop)
    }
}
