use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE application ADD COLUMN preliminary_status application_status;
                DO $$
                DECLARE scope uuid;
                BEGIN
                    PERFORM set_config('terrier.automatic', 'true', true);
                    PERFORM set_config('terrier.audit_reason', 'Move unreleased decisions to preliminary status', true);
                    FOR scope IN SELECT DISTINCT hackathon_id FROM application
                        WHERE status IN ('accepted', 'rejected', 'waitlisted') AND decision_released_at IS NULL
                    LOOP
                        PERFORM set_config('terrier.hackathon_id', scope::text, true);
                        UPDATE application SET preliminary_status = status, status = 'pending'
                            WHERE hackathon_id = scope AND status IN ('accepted', 'rejected', 'waitlisted')
                                AND decision_released_at IS NULL;
                    END LOOP;
                END $$;
                SET CONSTRAINTS ALL IMMEDIATE;
                ALTER TABLE application ADD CONSTRAINT application_preliminary_status
                    CHECK (preliminary_status IS NULL OR (
                        preliminary_status IN ('accepted', 'rejected', 'waitlisted')
                        AND status IS NOT NULL AND status IN ('pending', 'accepted', 'rejected', 'waitlisted')
                        AND status <> preliminary_status
                    ))",
            )
            .await
            .map(drop)
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Custom(
            "Preliminary decisions cannot be collapsed into published decisions".into(),
        ))
    }
}
