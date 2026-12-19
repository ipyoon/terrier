pub use sea_orm_migration::prelude::*;

mod m20260616_200457_redesign_schema;

mod m20261105_161638_oidc_identity;
mod m20261107_205124_reconcile_database_rfc;
mod m20261107_210438_audit_transactions;
mod m20261121_120000_application_files;
mod m20261129_120000_confirmation_deadlines;
mod m20261130_235900_application_withdrawal;
mod m20261201_053320_identity_attributes;
mod m20261201_213000_bug_report_url;
mod m20261208_120000_decision_release;
mod m20261208_203500_preliminary_decisions;
mod m20261209_000000_allow_application_edits;
mod m20261209_010000_decision_email;
mod m20261209_020000_hackathon_time_zone;
mod m20261217_000000_lock_application_edits_on_decision;
mod m20261218_012436_add_partial_reimbursement;
mod m20261218_020427_add_partial_message;
mod m20261218_200000_application_forms;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20260616_200457_redesign_schema::Migration),
            Box::new(m20261105_161638_oidc_identity::Migration),
            Box::new(m20261107_205124_reconcile_database_rfc::Migration),
            Box::new(m20261107_210438_audit_transactions::Migration),
            Box::new(m20261121_120000_application_files::Migration),
            Box::new(m20261129_120000_confirmation_deadlines::Migration),
            Box::new(m20261130_235900_application_withdrawal::Migration),
            Box::new(m20261201_053320_identity_attributes::Migration),
            Box::new(m20261201_213000_bug_report_url::Migration),
            Box::new(m20261208_120000_decision_release::Migration),
            Box::new(m20261208_203500_preliminary_decisions::Migration),
            Box::new(m20261209_000000_allow_application_edits::Migration),
            Box::new(m20261209_010000_decision_email::Migration),
            Box::new(m20261209_020000_hackathon_time_zone::Migration),
            Box::new(m20261217_000000_lock_application_edits_on_decision::Migration),
            Box::new(m20261218_012436_add_partial_reimbursement::Migration),
            Box::new(m20261218_020427_add_partial_message::Migration),
            Box::new(m20261218_200000_application_forms::Migration),
        ]
    }
}
