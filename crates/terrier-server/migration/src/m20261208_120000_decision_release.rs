use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Decisions recorded before this migration were shown to applicants when they were made.
        // The backfill's deferred audit checks must run before the table can be altered again.
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE application ADD COLUMN decision_released_at timestamptz;
                DO $$
                DECLARE scope uuid;
                BEGIN
                    PERFORM set_config('terrier.automatic', 'true', true);
                    PERFORM set_config('terrier.audit_reason',
                        'Decisions made before preliminary decisions existed were already visible', true);
                    FOR scope IN SELECT DISTINCT hackathon_id FROM application
                        WHERE status IN ('accepted', 'rejected', 'waitlisted')
                    LOOP
                        PERFORM set_config('terrier.hackathon_id', scope::text, true);
                        UPDATE application SET decision_released_at = coalesce(decided_at, clock_timestamp())
                            WHERE hackathon_id = scope AND status IN ('accepted', 'rejected', 'waitlisted');
                    END LOOP;
                    PERFORM set_config('terrier.automatic', '', true);
                    PERFORM set_config('terrier.audit_reason', '', true);
                    PERFORM set_config('terrier.hackathon_id', '', true);
                END $$;
                SET CONSTRAINTS ALL IMMEDIATE;
                ALTER TABLE application
                    ADD CONSTRAINT application_released_decision
                        CHECK (decision_released_at IS NULL OR status IN ('accepted', 'rejected', 'waitlisted')),
                    ADD CONSTRAINT application_attendance_after_release
                        CHECK ((attendance_status IS NULL AND confirmation_deadline IS NULL)
                            OR decision_released_at IS NOT NULL)",
            )
            .await
            .map(drop)
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("ALTER TABLE application DROP COLUMN decision_released_at")
            .await
            .map(drop)
    }
}
