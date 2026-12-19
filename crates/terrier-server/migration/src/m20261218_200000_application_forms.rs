use sea_orm_migration::{prelude::*, sea_orm::ConnectionTrait};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Application {
    Table,
    UserId,
    HackathonId,
    FormSlug,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Application::Table)
                    .add_column(ColumnDef::new(Application::FormSlug).text().null())
                    .to_owned(),
            )
            .await?;
        manager
            .drop_index(
                Index::drop()
                    .name("application_user_id_hackathon_id_key")
                    .table(Application::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("application_user_id_hackathon_id_form_slug_key")
                    .table(Application::Table)
                    .col(Application::UserId)
                    .col(Application::HackathonId)
                    .col(Application::FormSlug)
                    .unique()
                    .nulls_not_distinct()
                    .to_owned(),
            )
            .await?;

        let db = manager.get_connection();
        // SeaQuery can't add a table check or change a PL/pgSQL function.
        db.execute_unprepared(
            "ALTER TABLE application ADD CONSTRAINT application_form_attendance
                CHECK (form_slug IS NULL OR attendance_status IS NULL)",
        )
        .await?;
        // Each snapshot keeps the form that was answered, so reviewers see the original questions.
        db.execute_unprepared(
            "DO $migration$
            DECLARE
                definition text := pg_get_functiondef('audit_domain_change()'::regprocedure);
                application_only constant text := '(SELECT application_schema FROM hackathon WHERE id=scope)';
                any_form constant text := '(SELECT CASE WHEN current_data->>''form_slug'' IS NULL THEN application_schema
                    ELSE (SELECT form->''form_schema'' FROM jsonb_array_elements(hackathon.data->''forms'') form
                        WHERE form->>''slug''=current_data->>''form_slug'') END
                    FROM hackathon WHERE id=scope)';
            BEGIN
                IF strpos(definition, application_only) = 0 THEN
                    RAISE EXCEPTION 'audit_domain_change does not read application_schema as expected';
                END IF;
                EXECUTE replace(definition, application_only, any_form);
            END $migration$",
        )
        .await
        .map(drop)
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Custom(
            "Form responses are retained; this migration is forward-only".into(),
        ))
    }
}
