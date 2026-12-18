use sea_orm_migration::prelude::extension::postgres::PgBinOper;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum ReimbursementApplication {
    Table,
    Status,
    PartialMessage,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        use ReimbursementApplication::{PartialMessage, Status};

        // Startup can add the enum label in this transaction, before PostgreSQL allows its use.
        let partial = Expr::col(Status).cast_as(Alias::new("text")).eq("partial");
        let message = Expr::col(PartialMessage);
        let present = message.clone().is_not_null();
        let nonblank = message.binary(PgBinOper::Regex, "[^[:space:]]");
        manager
            .alter_table(
                Table::alter()
                    .table(ReimbursementApplication::Table)
                    .add_column(
                        ColumnDef::new(PartialMessage)
                            .text()
                            .check(partial.eq(present).and(nonblank)),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Custom(
            "Partial reimbursement messages are retained".into(),
        ))
    }
}
