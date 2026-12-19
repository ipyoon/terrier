use std::sync::Arc;

use axum::{
    Extension,
    extract::{FromRequestParts, Path},
    http::request::Parts,
};
use leash::Policy;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter};
use uuid::Uuid;

use super::{config::AuthConfig, current_user::CurrentUser};
use crate::{
    entities::{
        application, hackathon, organizer,
        sea_orm_active_enums::{ApplicationStatus, AttendanceStatus, Capability, HackathonRole},
        user_hackathon_role,
    },
    error::ApiError,
    state::AppState,
};

pub type Auth<P> = leash::Authorized<P, AppState>;

pub struct OwnProfile;

impl Policy<AppState> for OwnProfile {
    type Output = CurrentUser;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Path(id) = Path::<Uuid>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid user ID.".into()))?;
        if user.user().id != id {
            return Err(ApiError::Forbidden);
        }
        Ok(user)
    }
}

/// How the caller may see an application.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ApplicationAccess {
    Owner,
    Manager,
    Organizer,
}

async fn organizer_access(
    db: &DatabaseConnection,
    user_id: Uuid,
    hackathon_id: Uuid,
) -> Result<Option<ApplicationAccess>, ApiError> {
    if user_hackathon_role::Entity::find_by_id((user_id, hackathon_id))
        .filter(user_hackathon_role::Column::IsActive.eq(true))
        .one(db)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    if let Some(row) = organizer::Entity::find_by_id((user_id, hackathon_id))
        .filter(organizer::Column::IsActive.eq(true))
        .one(db)
        .await?
    {
        let manages = row.capabilities.iter().any(|capability| {
            matches!(
                capability,
                Capability::ApplicationManagement | Capability::HackathonAdmin
            )
        });
        return Ok(Some(if manages {
            ApplicationAccess::Manager
        } else {
            ApplicationAccess::Organizer
        }));
    }
    let role = user_hackathon_role::Entity::find_by_id((user_id, hackathon_id))
        .filter(user_hackathon_role::Column::IsActive.eq(true))
        .filter(user_hackathon_role::Column::Role.eq(HackathonRole::Organizer))
        .one(db)
        .await?;
    Ok(role.map(|_| ApplicationAccess::Organizer))
}

pub(crate) async fn active_hackathon(
    db: &DatabaseConnection,
    slug: &str,
) -> Result<hackathon::Model, ApiError> {
    hackathon::Entity::find()
        .filter(hackathon::Column::Slug.eq(slug))
        .filter(hackathon::Column::IsActive.eq(true))
        .one(db)
        .await?
        .ok_or(ApiError::NotFound)
}

pub struct Applicant {
    pub user_id: Uuid,
    pub hackathon_id: Uuid,
    pub has_role: bool,
}

pub struct OwnApplication;

impl Policy<AppState> for OwnApplication {
    type Output = Applicant;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Path((slug, user_id)) = Path::<(String, Uuid)>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid user ID.".into()))?;
        if user.user().id != user_id {
            return Err(ApiError::Forbidden);
        }
        let hackathon = active_hackathon(&state.db, &slug).await?;
        let role = user_hackathon_role::Entity::find_by_id((user_id, hackathon.id))
            .one(&state.db)
            .await?;
        Ok(Applicant {
            user_id,
            hackathon_id: hackathon.id,
            has_role: role.is_some(),
        })
    }
}

pub struct ApplicationTarget {
    pub hackathon_id: Uuid,
    pub applicant_id: Uuid,
    pub access: ApplicationAccess,
}

pub struct ReadApplication;

impl Policy<AppState> for ReadApplication {
    type Output = ApplicationTarget;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let Path((slug, applicant_id)) = Path::<(String, Uuid)>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid user ID.".into()))?;
        application_target(parts, state, &slug, applicant_id).await
    }
}

/// Same access as `ReadApplication`, plus the requested file ID.
pub struct ReadApplicationFile;

impl Policy<AppState> for ReadApplicationFile {
    type Output = (ApplicationTarget, Uuid);
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let Path((slug, applicant_id, file_id)) =
            Path::<(String, Uuid, Uuid)>::from_request_parts(parts, state)
                .await
                .map_err(|_error| ApiError::BadRequest("Invalid user or file ID.".into()))?;
        Ok((
            application_target(parts, state, &slug, applicant_id).await?,
            file_id,
        ))
    }
}

async fn application_target(
    parts: &mut Parts,
    state: &AppState,
    slug: &str,
    applicant_id: Uuid,
) -> Result<ApplicationTarget, ApiError> {
    let user = CurrentUser::from_request_parts(parts, state).await?;
    let hackathon = active_hackathon(&state.db, slug).await?;
    let access = if user.user().id == applicant_id {
        ApplicationAccess::Owner
    } else {
        organizer_access(&state.db, user.user().id, hackathon.id)
            .await?
            .ok_or(ApiError::Forbidden)?
    };
    Ok(ApplicationTarget {
        hackathon_id: hackathon.id,
        applicant_id,
        access,
    })
}

pub struct Decider {
    pub hackathon_id: Uuid,
    pub applicant_id: Uuid,
    pub decider_id: Uuid,
}

/// Application managers and hackathon admins may decide other users' applications.
pub struct DecideApplication;

impl Policy<AppState> for DecideApplication {
    type Output = Decider;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Path((slug, applicant_id)) = Path::<(String, Uuid)>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid user ID.".into()))?;
        let hackathon = active_hackathon(&state.db, &slug).await?;
        let decider_id = user.user().id;
        if decider_id == applicant_id
            || organizer_access(&state.db, decider_id, hackathon.id).await?
                != Some(ApplicationAccess::Manager)
        {
            return Err(ApiError::Forbidden);
        }
        Ok(Decider {
            hackathon_id: hackathon.id,
            applicant_id,
            decider_id,
        })
    }
}

pub struct Manager {
    pub hackathon_id: Uuid,
    pub manager_id: Uuid,
}

/// Application managers and hackathon admins may decide and release applications in bulk.
pub struct ManageApplications;

impl Policy<AppState> for ManageApplications {
    type Output = Manager;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Path(slug) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid hackathon.".into()))?;
        let hackathon = active_hackathon(&state.db, &slug).await?;
        let manager_id = user.user().id;
        if organizer_access(&state.db, manager_id, hackathon.id).await?
            != Some(ApplicationAccess::Manager)
        {
            return Err(ApiError::Forbidden);
        }
        Ok(Manager {
            hackathon_id: hackathon.id,
            manager_id,
        })
    }
}

/// Application managers and hackathon admins may export the hackathon's submitted applications.
pub struct ExportApplications;

impl Policy<AppState> for ExportApplications {
    type Output = hackathon::Model;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Path(slug) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid hackathon.".into()))?;
        let hackathon = active_hackathon(&state.db, &slug).await?;
        if organizer_access(&state.db, user.user().id, hackathon.id).await?
            != Some(ApplicationAccess::Manager)
        {
            return Err(ApiError::Forbidden);
        }
        Ok(hackathon)
    }
}

pub struct ListApplications;

impl Policy<AppState> for ListApplications {
    type Output = (Uuid, ApplicationAccess);
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Path(slug) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid hackathon.".into()))?;
        let hackathon = active_hackathon(&state.db, &slug).await?;
        let access = organizer_access(&state.db, user.user().id, hackathon.id)
            .await?
            .ok_or(ApiError::Forbidden)?;
        Ok((hackathon.id, access))
    }
}

/// Organizers and confirmed attendees of the hackathon may browse its participant directory.
pub struct BrowseDirectory;

impl Policy<AppState> for BrowseDirectory {
    type Output = hackathon::Model;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Path(slug) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid hackathon.".into()))?;
        let hackathon = active_hackathon(&state.db, &slug).await?;
        if organizer_access(&state.db, user.user().id, hackathon.id)
            .await?
            .is_some()
        {
            return Ok(hackathon);
        }
        application::Entity::find()
            .filter(application::Column::UserId.eq(user.user().id))
            .filter(application::Column::HackathonId.eq(hackathon.id))
            .filter(application::Column::FormSlug.is_null())
            .filter(application::Column::IsActive.eq(true))
            .filter(application::Column::Status.eq(ApplicationStatus::Accepted))
            .filter(application::Column::AttendanceStatus.eq(AttendanceStatus::Confirmed))
            .one(&state.db)
            .await?
            .ok_or(ApiError::Forbidden)?;
        Ok(hackathon)
    }
}

pub struct FormViewer {
    pub hackathon: hackathon::Model,
    pub user_id: Uuid,
    pub can_edit: bool,
}

/// Any signed-in user may list a hackathon's forms. The handler limits which ones they see.
pub struct ListForms;

impl Policy<AppState> for ListForms {
    type Output = FormViewer;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Path(slug) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid hackathon.".into()))?;
        let hackathon = active_hackathon(&state.db, &slug).await?;
        let user_id = user.user().id;
        let can_edit = match hackathon_access(&state.db, user_id, hackathon.id).await {
            Ok(_) => true,
            Err(ApiError::Forbidden) => false,
            Err(error) => return Err(error),
        };
        Ok(FormViewer {
            hackathon,
            user_id,
            can_edit,
        })
    }
}

#[derive(serde::Deserialize)]
struct HackathonPath {
    slug: String,
}

pub struct ManageOrganizers;

impl Policy<AppState> for ManageOrganizers {
    type Output = hackathon::Model;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;

        let Path(HackathonPath { slug }) = Path::<HackathonPath>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid hackathon slug.".into()))?;

        let hackathon = active_hackathon(&state.db, &slug).await?;
        ensure_manager(&state.db, user.user().id, hackathon.id).await?;
        Ok(hackathon)
    }
}

pub struct InstanceAdmin;

impl Policy<AppState> for InstanceAdmin {
    type Output = Uuid;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Uuid, ApiError> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let Extension(config) = Extension::<Arc<AuthConfig>>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::Internal(anyhow::anyhow!("Missing auth configuration")))?;
        if !config
            .instance_admin_subjects
            .contains(&user.user().oidc_subject)
        {
            return Err(ApiError::Forbidden);
        }
        Ok(user.user().id)
    }
}

/// What a caller may change about a hackathon's setup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HackathonAccess {
    /// Full control: every setting, plus deactivating the hackathon.
    Admin,
    /// May edit the application form, its upload rules and the other forms, nothing else.
    ApplicationManager,
}

/// Resolves the caller's setup access from their active role and organizer grant.
pub(crate) async fn hackathon_access(
    db: &impl ConnectionTrait,
    user: Uuid,
    event: Uuid,
) -> Result<HackathonAccess, ApiError> {
    let membership = user_hackathon_role::Entity::find_by_id((user, event))
        .filter(user_hackathon_role::Column::IsActive.eq(true))
        .one(db)
        .await?;
    let grant = organizer::Entity::find_by_id((user, event))
        .filter(organizer::Column::IsActive.eq(true))
        .one(db)
        .await?;
    let (Some(_), Some(grant)) = (membership, grant) else {
        return Err(ApiError::Forbidden);
    };
    if grant.capabilities.contains(&Capability::HackathonAdmin) {
        Ok(HackathonAccess::Admin)
    } else if grant
        .capabilities
        .contains(&Capability::ApplicationManagement)
    {
        Ok(HackathonAccess::ApplicationManager)
    } else {
        Err(ApiError::Forbidden)
    }
}

/// Requires full administrative access to the hackathon.
pub(crate) async fn ensure_manager(
    db: &impl ConnectionTrait,
    user: Uuid,
    event: Uuid,
) -> Result<(), ApiError> {
    match hackathon_access(db, user, event).await? {
        HackathonAccess::Admin => Ok(()),
        HackathonAccess::ApplicationManager => Err(ApiError::Forbidden),
    }
}

/// Anyone who may change some part of the hackathon's setup. The handler narrows what they may change using `hackathon_access`.
pub struct EditHackathon;

impl Policy<AppState> for EditHackathon {
    type Output = hackathon::Model;
    type Error = ApiError;

    async fn check(parts: &mut Parts, state: &AppState) -> Result<Self::Output, Self::Error> {
        let user = CurrentUser::from_request_parts(parts, state).await?;

        let Path(HackathonPath { slug }) = Path::<HackathonPath>::from_request_parts(parts, state)
            .await
            .map_err(|_error| ApiError::BadRequest("Invalid hackathon slug.".into()))?;

        let hackathon = active_hackathon(&state.db, &slug).await?;
        hackathon_access(&state.db, user.user().id, hackathon.id).await?;
        Ok(hackathon)
    }
}
