use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Hackathon {
    Table,
    LockApplicationEditsOnDecision,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Hackathon::Table)
                    .add_column(
                        ColumnDef::new(Hackathon::LockApplicationEditsOnDecision)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Hackathon::Table)
                    .drop_column(Hackathon::LockApplicationEditsOnDecision)
                    .to_owned(),
            )
            .await
    }
}
