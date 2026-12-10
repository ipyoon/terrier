use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Settings::Table)
                    .col(
                        ColumnDef::new(Settings::HackathonId)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Settings::Version).integer().not_null())
                    .col(
                        ColumnDef::new(Settings::TemplateData)
                            .json_binary()
                            .not_null(),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(Settings::Table, Settings::HackathonId)
                            .to(Alias::new("hackathon"), Alias::new("id")),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(Outbox::Table)
                    .col(ColumnDef::new(Outbox::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Outbox::ApplicationId).uuid().not_null())
                    .col(ColumnDef::new(Outbox::ReleaseVersion).integer().not_null())
                    .col(ColumnDef::new(Outbox::Recipient).text().not_null())
                    .col(ColumnDef::new(Outbox::Subject).text().not_null())
                    .col(ColumnDef::new(Outbox::Message).text().not_null())
                    .col(ColumnDef::new(Outbox::ApplicationPath).text().not_null())
                    .col(ColumnDef::new(Outbox::ConfirmationDeadline).timestamp_with_time_zone())
                    .col(
                        ColumnDef::new(Outbox::Status)
                            .text()
                            .not_null()
                            .default("queued")
                            .check(Expr::col(Outbox::Status).is_in([
                                "queued",
                                "sent",
                                "failed",
                                "superseded",
                            ])),
                    )
                    .col(
                        ColumnDef::new(Outbox::Attempts)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Outbox::NextAttemptAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(ColumnDef::new(Outbox::LeaseId).uuid())
                    .foreign_key(
                        ForeignKey::create()
                            .from(Outbox::Table, Outbox::ApplicationId)
                            .to(Alias::new("application"), Alias::new("id")),
                    )
                    .index(
                        Index::create()
                            .unique()
                            .col(Outbox::ApplicationId)
                            .col(Outbox::ReleaseVersion),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("decision_email_due")
                    .table(Outbox::Table)
                    .col(Outbox::NextAttemptAt)
                    .and_where(Expr::col(Outbox::Status).eq("queued"))
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Outbox::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Settings::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum Settings {
    #[sea_orm(iden = "decision_email_settings")]
    Table,
    HackathonId,
    Version,
    #[sea_orm(iden = "settings")]
    TemplateData,
}

#[derive(DeriveIden)]
enum Outbox {
    #[sea_orm(iden = "decision_email_outbox")]
    Table,
    Id,
    ApplicationId,
    ReleaseVersion,
    Recipient,
    Subject,
    Message,
    ApplicationPath,
    ConfirmationDeadline,
    Status,
    Attempts,
    NextAttemptAt,
    LeaseId,
}
