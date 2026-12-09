use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("hackathon"))
                    .add_column(
                        ColumnDef::new(Alias::new("time_zone"))
                            .text()
                            .not_null()
                            .default("America/New_York"),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("decision_email_outbox"))
                    .add_column(ColumnDef::new(Alias::new("confirmation_deadline_label")).text())
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("decision_email_outbox"))
                    .drop_column(Alias::new("confirmation_deadline_label"))
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("hackathon"))
                    .drop_column(Alias::new("time_zone"))
                    .to_owned(),
            )
            .await
    }
}
