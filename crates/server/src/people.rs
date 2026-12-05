//! People and devices of a Restaurant, over HTTP: Members, Paired Devices,
//! the emails the Restaurant gets, and the Audit Log. Changes are Sensitive Actions: without a recent
//! confirmation they answer 403 `confirmation_required`; the browser then
//! goes to `/auth/confirm?return_to=…` and tries again.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tablr_identity::{
    accounts::{Account, AccountError},
    audit::{Entry, audit_log},
    devices::{self, Device, PairingCode},
    memberships::{self, Invitation, Member},
};
use tablr_notifications::settings::{
    NotificationSettings, notification_settings, set_notification_settings,
};
use tablr_platform::{
    actor::{DeviceId, PersonId, Role},
    audit::EntryId,
};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{ApiError, ErrorBody, InRestaurant},
    http::AppState,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_members, invite_member))
        .routes(routes!(change_role, remove_member))
        .routes(routes!(list_devices))
        .routes(routes!(start_pairing))
        .routes(routes!(revoke_device))
        .routes(routes!(read_audit_log))
        .routes(routes!(emails, change_emails))
}

/// Which emails the Restaurant gets about its Bookings, and where. Staff
/// may read them.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/emails",
    params(("restaurant" = String, Path)),
    responses((status = 200, body = Object), (status = 403, body = ErrorBody)))]
async fn emails(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
) -> Result<Json<NotificationSettings>, ApiError> {
    Ok(Json(notification_settings(&state.db, &actor).await?))
}

/// Changes them. A Sensitive Action: where Guests' details are sent.
#[utoipa::path(put, path = "/api/restaurants/{restaurant}/emails",
    params(("restaurant" = String, Path)), request_body = Object,
    responses((status = 200, body = Object), (status = 403, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn change_emails(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<NotificationSettings>,
) -> Result<Json<NotificationSettings>, ApiError> {
    Ok(Json(
        set_notification_settings(&state.db, &actor, body).await?,
    ))
}

fn role(s: &str) -> Result<Role, ApiError> {
    match s {
        "manager" => Ok(Role::Manager),
        "staff" => Ok(Role::Staff),
        _ => Err(tablr_identity::IdentityError::Invalid("role is manager or staff".into()).into()),
    }
}

/// The Restaurant's Members. Managers only.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/members",
    params(("restaurant" = String, Path)),
    responses((status = 200, body = Vec<Object>), (status = 403, body = ErrorBody)))]
async fn list_members(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
) -> Result<Json<Vec<Member>>, ApiError> {
    Ok(Json(memberships::members(&state.db, &actor).await?))
}

#[derive(Deserialize, ToSchema)]
struct InviteBody {
    email: String,
    name: String,
    /// `fr`, `nl`, `en` or `de`.
    language: String,
    /// `manager` or `staff`.
    role: String,
}

#[derive(Serialize, ToSchema)]
struct Invited {
    #[schema(value_type = String)]
    person: PersonId,
    /// `created`: the identity server emailed them a link to choose a
    /// password. `existing`: they already have a login (another Restaurant).
    /// `not_created`: their login could not be made now; ask the Agency.
    account: &'static str,
}

/// Invites someone as a Manager or Staff. A Sensitive Action.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/members",
    params(("restaurant" = String, Path)), request_body = InviteBody,
    responses((status = 201, body = Invited), (status = 403, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn invite_member(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<InviteBody>,
) -> Result<(StatusCode, Json<Invited>), ApiError> {
    let invitation = Invitation {
        email: body.email,
        name: body.name,
        language: body.language,
        role: role(&body.role)?,
    };
    let person = memberships::invite(&state.db, &actor, invitation.clone()).await?;
    // The Membership stands even if the identity server is down: the
    // account can be made later, and the answer says so.
    let account = match &state.accounts {
        Some(accounts) => match accounts
            .ensure(
                &state.db,
                person,
                &invitation.email.trim().to_lowercase(),
                &invitation.name,
                &invitation.language,
            )
            .await
        {
            Ok(Account::Created) => "created",
            Ok(Account::Existing) => "existing",
            Err(AccountError::Identity(e)) => return Err(e.into()),
            Err(error) => {
                tracing::error!(%error, "could not create the invited person's account");
                "not_created"
            }
        },
        None => "not_created",
    };
    Ok((StatusCode::CREATED, Json(Invited { person, account })))
}

#[derive(Deserialize, ToSchema)]
struct RoleBody {
    /// `manager` or `staff`.
    role: String,
}

#[derive(Deserialize)]
struct MemberPath {
    #[allow(dead_code)]
    restaurant: uuid::Uuid,
    person: PersonId,
}

/// Changes a Member's role. A Sensitive Action; the last Manager stays one.
#[utoipa::path(patch, path = "/api/restaurants/{restaurant}/members/{person}",
    params(("restaurant" = String, Path), ("person" = String, Path)), request_body = RoleBody,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn change_role(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(path): Path<MemberPath>,
    Json(body): Json<RoleBody>,
) -> Result<StatusCode, ApiError> {
    memberships::set_role(&state.db, &actor, path.person, role(&body.role)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Removes a Member from the Restaurant. A Sensitive Action.
#[utoipa::path(delete, path = "/api/restaurants/{restaurant}/members/{person}",
    params(("restaurant" = String, Path), ("person" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn remove_member(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(path): Path<MemberPath>,
) -> Result<StatusCode, ApiError> {
    memberships::remove(&state.db, &actor, path.person).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The Restaurant's Paired Devices, revoked ones included. Managers only.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/devices",
    params(("restaurant" = String, Path)),
    responses((status = 200, body = Vec<Object>), (status = 403, body = ErrorBody)))]
async fn list_devices(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
) -> Result<Json<Vec<Device>>, ApiError> {
    Ok(Json(devices::devices(&state.db, &actor).await?))
}

#[derive(Deserialize, ToSchema)]
struct PairingBody {
    /// e.g. "Tablette accueil".
    name: String,
}

/// Starts pairing a device: returns the code to type on it within 10
/// minutes. A Sensitive Action.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/devices/pairings",
    params(("restaurant" = String, Path)), request_body = PairingBody,
    responses((status = 201, body = Object), (status = 403, body = ErrorBody)))]
async fn start_pairing(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<PairingBody>,
) -> Result<(StatusCode, Json<PairingCode>), ApiError> {
    let code = devices::start_pairing(&state.db, &actor, &body.name, Timestamp::now()).await?;
    Ok((StatusCode::CREATED, Json(code)))
}

#[derive(Deserialize)]
struct DevicePath {
    #[allow(dead_code)]
    restaurant: uuid::Uuid,
    device: DeviceId,
}

/// Revokes a Paired Device at once. A Sensitive Action.
#[utoipa::path(delete, path = "/api/restaurants/{restaurant}/devices/{device}",
    params(("restaurant" = String, Path), ("device" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn revoke_device(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(path): Path<DevicePath>,
) -> Result<StatusCode, ApiError> {
    devices::revoke(&state.db, &actor, path.device, Timestamp::now()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
struct Page {
    /// The last entry of the previous page.
    #[param(value_type = Option<String>)]
    before: Option<EntryId>,
    /// 1 to 200, default 50.
    limit: Option<i64>,
}

/// The Audit Log, newest first. Managers only.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/audit-log",
    params(("restaurant" = String, Path), Page),
    responses((status = 200, body = Vec<Object>), (status = 403, body = ErrorBody)))]
async fn read_audit_log(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Query(page): Query<Page>,
) -> Result<Json<Vec<Entry>>, ApiError> {
    Ok(Json(
        audit_log(&state.db, &actor, page.before, page.limit.unwrap_or(50)).await?,
    ))
}
