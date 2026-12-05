//! Logging in and out, and who is behind a request (ADR 0006).
//!
//! The browser holds a session token in the `tablr_session` cookie
//! (HTTP-only, `SameSite=Lax`, `Secure` over HTTPS); handlers take an
//! [`Authenticated`] to require one.

use axum::{
    Json,
    extract::{FromRequestParts, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Redirect, Response},
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tablr_identity::devices;
use tablr_identity::{
    IdentityError,
    login::{Finished, LoginError, Oidc, Purpose},
    memberships::{me, memberships_of},
    sessions::{self, AGENCY_LIFETIME, MEMBER_IDLE, Session, Token},
};
use tablr_platform::actor::{Actor, PersonId, RestaurantId, Role, Who};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::AppState;

pub const COOKIE: &str = "tablr_session";
/// A Paired Device's own cookie, kept apart from people's sessions.
pub const DEVICE_COOKIE: &str = "tablr_device";
/// The longest a browser keeps a cookie (Chrome caps at 400 days); the
/// device stays paired server-side until revoked or unused for 90 days.
const DEVICE_COOKIE_DAYS: i64 = 400;

/// Logins, when configured.
#[derive(Clone)]
pub struct Auth {
    pub oidc: Oidc,
    /// `Secure` cookies: Tablr is served over HTTPS.
    pub secure_cookies: bool,
    /// Tablr's own origin, e.g. `https://app.example.be`: browsers sending a
    /// change from anywhere else are refused.
    pub origin: String,
}

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(login))
        .routes(routes!(confirm))
        .routes(routes!(callback))
        .routes(routes!(logout))
        .routes(routes!(current_person))
        .routes(routes!(pair))
        .routes(routes!(whoami))
}

/// A request from a logged-in person.
pub struct Authenticated(pub Session);

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let token = session_token(&parts.headers).ok_or(ApiError::NotLoggedIn)?;
        sessions::authenticate(&state.db, &token, Timestamp::now())
            .await?
            .map(Authenticated)
            .ok_or(ApiError::NotLoggedIn)
    }
}

/// Who acts in the Restaurant named by the path's `{restaurant}`: a logged-in
/// person through their Membership (or the Agency), or a Paired Device of
/// that Restaurant. Anyone else gets 404, as for a Restaurant that does not
/// exist.
pub struct InRestaurant(pub Actor);

#[derive(Deserialize)]
struct RestaurantPath {
    restaurant: RestaurantId,
}

impl FromRequestParts<AppState> for InRestaurant {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let Path(RestaurantPath { restaurant }) =
            Path::<RestaurantPath>::from_request_parts(parts, state)
                .await
                .map_err(|_| ApiError::Identity(IdentityError::NotFound("Restaurant")))?;
        let now = Timestamp::now();
        if let Some(token) = session_token(&parts.headers)
            && let Some(session) = sessions::authenticate(&state.db, &token, now).await?
        {
            return Ok(Self(
                sessions::actor_in(&state.db, &session, restaurant, now).await?,
            ));
        }
        if let Some(token) = device_token(&parts.headers)
            && let Some(device) = devices::authenticate(&state.db, &token, now).await?
        {
            return if device.restaurant == restaurant {
                Ok(Self(device))
            } else {
                Err(IdentityError::NotFound("Restaurant").into())
            };
        }
        Err(ApiError::NotLoggedIn)
    }
}

fn session_token(headers: &HeaderMap) -> Option<Token> {
    cookie_value(headers, COOKIE)
}

fn device_token(headers: &HeaderMap) -> Option<Token> {
    cookie_value(headers, DEVICE_COOKIE)
}

fn cookie_value(headers: &HeaderMap, cookie: &str) -> Option<Token> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == cookie)
        .map(|(_, value)| Token(value.to_owned()))
        .filter(|t| !t.0.is_empty())
}

fn cookie(value: &str, max_age_secs: i64, secure: bool) -> HeaderValue {
    named_cookie(COOKIE, value, max_age_secs, secure)
}

fn named_cookie(name: &str, value: &str, max_age_secs: i64, secure: bool) -> HeaderValue {
    let secure = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}{secure}"
    ))
    .expect("a cookie made of URL-safe characters")
}

/// An API failure, as JSON `{ "error": code, "message": text }`.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("log in first")]
    NotLoggedIn,
    #[error("logins are not configured on this server")]
    LoginsOff,
    #[error(transparent)]
    Login(#[from] LoginError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Booking(#[from] tablr_bookings::BookingError),
    #[error(transparent)]
    Setup(#[from] tablr_restaurants::SetupError),
    /// The Booking Widget's bot check failed.
    #[error("the check that you are a person failed: please try again")]
    BotCheck,
    #[error("{0}")]
    BadRequest(String),
}

#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    error: &'static str,
    message: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            ApiError::NotLoggedIn => (StatusCode::UNAUTHORIZED, "not_logged_in"),
            ApiError::LoginsOff => (StatusCode::SERVICE_UNAVAILABLE, "logins_off"),
            ApiError::Login(e) => match e {
                LoginError::UnknownAttempt => (StatusCode::BAD_REQUEST, "login_expired"),
                LoginError::Provider(_) => (StatusCode::BAD_GATEWAY, "identity_server"),
                LoginError::UnknownPerson => (StatusCode::FORBIDDEN, "unknown_person"),
                LoginError::AgencyNeedsPasskey => (StatusCode::FORBIDDEN, "passkey_required"),
                LoginError::NoMembership => (StatusCode::FORBIDDEN, "no_membership"),
                LoginError::NotConfirmed => (StatusCode::FORBIDDEN, "not_confirmed"),
                LoginError::BadReturnTo => (StatusCode::BAD_REQUEST, "bad_return_to"),
                LoginError::Identity(e) => identity_status(e),
            },
            ApiError::Identity(e) => identity_status(e),
            ApiError::Booking(e) => booking_status(e),
            ApiError::Setup(e) => setup_status(e),
            ApiError::BotCheck => (StatusCode::FORBIDDEN, "bot_check_failed"),
            ApiError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
        };
        if status.is_server_error() {
            tracing::error!(error = %self, "request failed");
        } else if matches!(self, ApiError::Login(LoginError::Provider(_))) {
            tracing::warn!(error = %self, "login failed at the identity server");
        }
        let message = if status == StatusCode::INTERNAL_SERVER_ERROR {
            "something went wrong on our side".to_owned()
        } else {
            self.to_string()
        };
        (
            status,
            Json(ErrorBody {
                error: code,
                message,
            }),
        )
            .into_response()
    }
}

fn identity_status(e: &IdentityError) -> (StatusCode, &'static str) {
    match e {
        IdentityError::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
        IdentityError::NeedsConfirmation => (StatusCode::FORBIDDEN, "confirmation_required"),
        IdentityError::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
        IdentityError::NotFound("pairing code") => (StatusCode::BAD_REQUEST, "bad_pairing_code"),
        IdentityError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
        IdentityError::LastManager => (StatusCode::CONFLICT, "last_manager"),
        IdentityError::Database(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
    }
}

fn booking_status(e: &tablr_bookings::BookingError) -> (StatusCode, &'static str) {
    use tablr_availability::Refusal;
    use tablr_bookings::BookingError as E;
    match e {
        E::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
        E::NeedsConfirmation => (StatusCode::FORBIDDEN, "confirmation_required"),
        E::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
        E::Refused(Refusal::CallTheRestaurant(_)) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "call_the_restaurant")
        }
        E::Refused(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
        E::NoSuchArrival => (StatusCode::CONFLICT, "no_such_arrival"),
        E::Full => (StatusCode::CONFLICT, "full"),
        E::AlreadyBooked => (StatusCode::CONFLICT, "already_booked"),
        E::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        E::NotNow(_) => (StatusCode::CONFLICT, "not_now"),
        E::TooLateToChange => (StatusCode::CONFLICT, "too_late"),
        E::NeedsApproval => (StatusCode::CONFLICT, "needs_approval"),
        E::TablesTaken => (StatusCode::CONFLICT, "full"),
        E::Database(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
    }
}

fn setup_status(e: &tablr_restaurants::SetupError) -> (StatusCode, &'static str) {
    use tablr_restaurants::SetupError as E;
    match e {
        E::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
        E::NeedsConfirmation => (StatusCode::FORBIDDEN, "confirmation_required"),
        E::Invalid(_) | E::NameTaken(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
        E::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
        E::AffectsBookings(_) => (StatusCode::CONFLICT, "affects_bookings"),
        E::Database(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
    }
}

fn auth(state: &AppState) -> Result<&Auth, ApiError> {
    state.auth.as_ref().ok_or(ApiError::LoginsOff)
}

#[derive(Deserialize, utoipa::IntoParams)]
struct Start {
    /// A path on Tablr to come back to, default `/`.
    return_to: Option<String>,
    /// The login page's language: `fr`, `nl`, `en` or `de`.
    lang: Option<String>,
}

/// Sends the browser to the identity server to log in.
#[utoipa::path(get, path = "/auth/login", params(Start), responses(
    (status = 303, description = "To the identity server"),
    (status = 400, body = ErrorBody),
))]
async fn login(
    State(state): State<AppState>,
    Query(q): Query<Start>,
) -> Result<Response, ApiError> {
    let url = auth(&state)?
        .oidc
        .start(
            &state.db,
            Purpose::Login,
            None,
            q.return_to.as_deref().unwrap_or("/"),
            q.lang.as_deref(),
            Timestamp::now(),
        )
        .await?;
    Ok(Redirect::to(&url).into_response())
}

/// Sends a logged-in person to the identity server to confirm who they are,
/// before a Sensitive Action.
#[utoipa::path(get, path = "/auth/confirm", params(Start), responses(
    (status = 303, description = "To the identity server"),
    (status = 401, body = ErrorBody),
))]
async fn confirm(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
    Query(q): Query<Start>,
) -> Result<Response, ApiError> {
    let url = auth(&state)?
        .oidc
        .start(
            &state.db,
            Purpose::Confirm,
            Some(&session),
            q.return_to.as_deref().unwrap_or("/"),
            q.lang.as_deref(),
            Timestamp::now(),
        )
        .await?;
    Ok(Redirect::to(&url).into_response())
}

#[derive(Deserialize, utoipa::IntoParams)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Where the identity server sends the browser back.
#[utoipa::path(get, path = "/auth/callback", params(Callback), responses(
    (status = 303, description = "Logged in (cookie set) or confirmed; back to return_to"),
    (status = 400, body = ErrorBody),
    (status = 403, body = ErrorBody),
))]
async fn callback(
    State(state): State<AppState>,
    Query(q): Query<Callback>,
) -> Result<Response, ApiError> {
    let auth = auth(&state)?;
    if let Some(error) = q.error {
        return Err(LoginError::Provider(format!(
            "{error} {}",
            q.error_description.unwrap_or_default()
        ))
        .into());
    }
    let (Some(code), Some(st)) = (q.code, q.state) else {
        return Err(LoginError::UnknownAttempt.into());
    };
    match auth
        .oidc
        .finish(&state.db, &code, &st, Timestamp::now())
        .await?
    {
        Finished::LoggedIn {
            token,
            session,
            return_to,
        } => {
            let lifetime = if session.agency {
                AGENCY_LIFETIME
            } else {
                MEMBER_IDLE
            };
            let mut response = Redirect::to(&return_to).into_response();
            response.headers_mut().insert(
                header::SET_COOKIE,
                cookie(&token.0, lifetime.as_secs(), auth.secure_cookies),
            );
            Ok(response)
        }
        Finished::Confirmed { return_to } => Ok(Redirect::to(&return_to).into_response()),
    }
}

/// Logs out of Tablr (the identity server's own session stays).
#[utoipa::path(post, path = "/auth/logout", responses((status = 204, description = "Logged out")))]
async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    if let Some(token) = session_token(&headers) {
        sessions::close(&state.db, &token).await?;
    }
    let secure = state.auth.as_ref().is_some_and(|a| a.secure_cookies);
    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, cookie("", 0, secure));
    Ok(response)
}

/// The logged-in person and the Restaurants they work at.
#[derive(Serialize, ToSchema)]
pub struct Me {
    #[schema(value_type = String)]
    person: PersonId,
    name: String,
    email: String,
    language: String,
    agency: bool,
    /// Whether they may make a Sensitive Action now without confirming again.
    recently_confirmed: bool,
    restaurants: Vec<MyRestaurant>,
}

#[derive(Serialize, ToSchema)]
pub struct MyRestaurant {
    #[schema(value_type = String)]
    id: RestaurantId,
    name: String,
    /// `manager` or `staff`.
    role: &'static str,
}

/// Who is logged in.
#[utoipa::path(get, path = "/api/me", responses(
    (status = 200, body = Me),
    (status = 401, body = ErrorBody),
))]
async fn current_person(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<Json<Me>, ApiError> {
    let person = me(&state.db, session.person).await?;
    let restaurants = memberships_of(&state.db, session.person)
        .await?
        .into_iter()
        .map(|m| MyRestaurant {
            id: m.restaurant,
            name: m.restaurant_name,
            role: match m.role {
                Role::Manager => "manager",
                Role::Staff => "staff",
            },
        })
        .collect();
    Ok(Json(Me {
        person: person.id,
        name: person.name,
        email: person.email,
        language: person.language,
        agency: person.agency,
        recently_confirmed: session.confirmed_recently(Timestamp::now()),
        restaurants,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct Pairing {
    /// The code a Manager got, e.g. `K7Q4-M2XP`; case, spaces and dashes do
    /// not matter.
    code: String,
}

#[derive(Serialize, ToSchema)]
pub struct PairedDevice {
    #[schema(value_type = String)]
    restaurant: RestaurantId,
    name: String,
}

/// Pairs this device with the Restaurant whose Manager gave the code; it
/// then acts with Staff rights (cookie `tablr_device`).
#[utoipa::path(post, path = "/auth/pair", request_body = Pairing, responses(
    (status = 200, body = PairedDevice),
    (status = 400, body = ErrorBody),
))]
async fn pair(
    State(state): State<AppState>,
    Json(body): Json<Pairing>,
) -> Result<Response, ApiError> {
    let paired =
        tablr_identity::devices::complete_pairing(&state.db, &body.code, Timestamp::now()).await?;
    let secure = state.auth.as_ref().is_some_and(|a| a.secure_cookies);
    let mut response = Json(PairedDevice {
        restaurant: paired.actor.restaurant,
        name: paired.name,
    })
    .into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        named_cookie(
            DEVICE_COOKIE,
            &paired.token.0,
            DEVICE_COOKIE_DAYS * 24 * 3600,
            secure,
        ),
    );
    Ok(response)
}

/// How the caller acts in a Restaurant.
#[derive(Serialize, ToSchema)]
pub struct Acting {
    /// `manager`, `staff`, `agency` or `device`.
    role: &'static str,
    /// Whether a Sensitive Action would be allowed now.
    may_make_sensitive_change: bool,
}

/// How the logged-in person or this Paired Device acts in a Restaurant.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/acting",
    params(("restaurant" = String, Path)),
    responses(
        (status = 200, body = Acting),
        (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody),
    ))]
async fn whoami(InRestaurant(actor): InRestaurant) -> Json<Acting> {
    Json(Acting {
        role: match actor.who {
            Who::Member {
                role: Role::Manager,
                ..
            } => "manager",
            Who::Member {
                role: Role::Staff, ..
            } => "staff",
            Who::Agency { .. } => "agency",
            Who::PairedDevice(_) => "device",
            Who::Public => "public",
        },
        may_make_sensitive_change: actor.may_make_sensitive_change(),
    })
}
