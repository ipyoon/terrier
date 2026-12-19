use axum::Router;
use utoipa::{OpenApi, openapi};

use crate::{
    applications, decision_email, directory, exports, files, hackathon_forms, hackathons,
    organizers, profile, reimbursements, state::AppState,
};

pub fn routes() -> (Router<AppState>, openapi::OpenApi) {
    [
        (profile::routes(), profile::ProfileApiDoc::openapi()),
        (
            reimbursements::routes(),
            reimbursements::ReimbursementApiDoc::openapi(),
        ),
        (
            applications::routes(),
            applications::ApplicationsApiDoc::openapi(),
        ),
        (
            decision_email::routes(),
            decision_email::DecisionEmailApiDoc::openapi(),
        ),
        (exports::routes(), exports::ExportsApiDoc::openapi()),
        (organizers::routes(), organizers::OrganizerApiDoc::openapi()),
        (directory::routes(), directory::DirectoryApiDoc::openapi()),
        (hackathons::routes(), hackathons::HackathonApiDoc::openapi()),
        (
            hackathon_forms::routes(),
            hackathon_forms::HackathonFormsApiDoc::openapi(),
        ),
        (files::routes(), files::FilesApiDoc::openapi()),
    ]
    .into_iter()
    .fold(
        (Router::new(), openapi::OpenApi::default()),
        |(router, mut api), (routes, document)| {
            api.merge(document);
            (router.merge(routes), api)
        },
    )
}
