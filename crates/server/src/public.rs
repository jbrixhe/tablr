//! The public booking API: what the Booking Widget, Booking Links and AI
//! Assistants use. No login and no cookies; any site may call it (CORS).
//!
//! A Booking sent with a valid Turnstile token comes from the Booking Widget;
//! one without comes from an AI Assistant and stays Unverified until the Guest
//! confirms it by email (ADR 0002). A Guest's private link carries a manage
//! token, sent back as `Authorization: Bearer <token>`.

use axum::{
    Json,
    extract::{FromRequestParts, Path, Query, State},
    http::{HeaderValue, Method, StatusCode, header, request::Parts},
};
use jiff::{Timestamp, civil::Date, civil::Time, tz::TimeZone};
use serde::{Deserialize, Serialize};
use tablr_availability::Offer;
use tablr_bookings::{
    Booking, NewBooking, Source, Status, book_online,
    changes::{Change, change_booking},
    lifecycle::{cancel, verify},
    manage::{ManageToken, find},
    offers,
};
use tablr_guests::Details;
use tablr_identity::turnstile::Turnstile;
use tablr_platform::actor::{Actor, RestaurantId, Who};
use tablr_restaurants::{
    layout::{AreaId, layout, restaurant},
    profile::profile,
    rules::booking_rules,
    text::Translated,
};
use tower_http::cors::{AllowOrigin, CorsLayer};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{ApiError, ErrorBody},
    http::AppState,
};

/// The Booking Widget's bot check: the site key the widget shows, and the
/// verifier for the tokens it sends back.
#[derive(Clone, Debug)]
pub struct BotCheck {
    pub site_key: String,
    pub verifier: Turnstile,
}

pub fn routes() -> OpenApiRouter<AppState> {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::any())
        .allow_methods([Method::GET, Method::POST, Method::PATCH, Method::DELETE])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::ACCEPT_LANGUAGE,
        ]);
    OpenApiRouter::new()
        .routes(routes!(directory))
        .routes(routes!(restaurant_info))
        .routes(routes!(availability))
        .routes(routes!(book))
        .routes(routes!(my_booking, change_my_booking, cancel_my_booking))
        .routes(routes!(verify_my_booking))
        .layer(cors)
}

#[derive(Deserialize, IntoParams)]
struct DirectoryQuery {
    /// Part of the Restaurant's name; case and accents do not matter.
    name: Option<String>,
    /// The city, e.g. `Liège` (or `liege`).
    city: Option<String>,
    /// A cuisine key from `cuisines` in any listing, e.g. `belgian`.
    cuisine: Option<String>,
    /// At most this price range: 1 (€) to 4 (€€€€).
    price_at_most: Option<i16>,
    /// Feature keys, comma-separated, all required: `terrace,vegan_options`.
    features: Option<String>,
    /// Near a point, `50.8467,4.3525` (latitude,longitude): nearest first.
    near: Option<String>,
    /// With `near`: at most this far, in km. Default 10.
    within_km: Option<f64>,
    /// Labels' language: `fr`, `nl`, `en` (default) or `de`.
    lang: Option<String>,
}

/// A key of Tablr's lists with its label.
#[derive(Serialize, ToSchema)]
struct Labelled {
    key: String,
    label: String,
}

/// A Restaurant found in the Directory, with what to do next.
#[derive(Serialize, ToSchema)]
struct DirectoryListing {
    #[schema(value_type = String)]
    id: RestaurantId,
    name: String,
    /// Languages the Restaurant serves Guests in; the first is its own.
    languages: Vec<String>,
    cuisines: Vec<Labelled>,
    features: Vec<Labelled>,
    /// 1 (€) to 4 (€€€€).
    price_range: Option<i16>,
    #[schema(value_type = Object)]
    speciality: Translated,
    #[schema(value_type = Object)]
    description: Translated,
    #[schema(value_type = Option<Object>)]
    address: Option<tablr_restaurants::profile::Address>,
    #[schema(value_type = Option<Object>)]
    location: Option<tablr_restaurants::profile::Location>,
    phone: Option<String>,
    website: Option<String>,
    /// From `near`.
    distance_km: Option<f64>,
    /// Hand this to the Guest to book themselves: add `?date=2027-01-15&party=4`.
    booking_link: String,
    /// Or book on their behalf: `GET {api}/availability`, then `POST {api}/bookings`.
    api: String,
}

/// Finds Restaurants by name, city, cuisine, price range, features or
/// distance (at most 20). Restaurants that opted out are never listed.
#[utoipa::path(get, path = "/api/public/directory", tag = "public",
    params(DirectoryQuery),
    responses((status = 200, body = Vec<DirectoryListing>), (status = 400, body = ErrorBody)))]
async fn directory(
    State(state): State<AppState>,
    Query(q): Query<DirectoryQuery>,
) -> Result<Json<Vec<DirectoryListing>>, ApiError> {
    use tablr_restaurants::profile::{CUISINES, FEATURES, Location, label};
    let near = match q.near.as_deref() {
        None => None,
        Some(p) => {
            let bad =
                || ApiError::BadRequest("near is latitude,longitude, e.g. 50.8467,4.3525".into());
            let (lat, lng) = p.split_once(',').ok_or_else(bad)?;
            let latitude: f64 = lat.trim().parse().map_err(|_| bad())?;
            let longitude: f64 = lng.trim().parse().map_err(|_| bad())?;
            if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
                return Err(bad());
            }
            Some(Location {
                latitude,
                longitude,
            })
        }
    };
    if q.price_at_most.is_some_and(|p| !(1..=4).contains(&p)) {
        return Err(ApiError::BadRequest("price_at_most is 1 to 4".into()));
    }
    let search = tablr_directory::Search {
        name: q.name,
        city: q.city,
        cuisine: q.cuisine,
        price_at_most: q.price_at_most,
        features: q
            .features
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_owned)
            .collect(),
        near,
        within_km: near.map(|_| q.within_km.unwrap_or(10.0)),
    };
    let lang = q.lang.unwrap_or_else(|| "en".into());
    let labelled = |list: &'static [(&'static str, [&'static str; 4])], keys: Vec<String>| {
        keys.into_iter()
            .map(|key| Labelled {
                label: label(list, &key, &lang).unwrap_or_default().to_owned(),
                key,
            })
            .collect()
    };
    let api_base = state.public_url.trim_end_matches('/').to_owned();
    let found = tablr_directory::search(&state.db, &search)
        .await
        .map_err(|e| ApiError::Setup(tablr_restaurants::SetupError::Database(e)))?;
    Ok(Json(
        found
            .into_iter()
            .map(|l| DirectoryListing {
                booking_link: crate::site::booking_link(&state, l.id),
                api: format!("{api_base}/api/public/restaurants/{}", l.id),
                id: l.id,
                name: l.name,
                languages: l.languages,
                cuisines: labelled(CUISINES, l.cuisines),
                features: labelled(FEATURES, l.features),
                price_range: l.price_range,
                speciality: l.speciality,
                description: l.description,
                address: l.address,
                location: l.location,
                phone: l.phone,
                website: l.website,
                distance_km: l.distance_km,
            })
            .collect(),
    ))
}

/// The public Actor of the Restaurant in the path.
pub struct Public(pub Actor);

#[derive(Deserialize)]
struct RestaurantPath {
    restaurant: RestaurantId,
}

impl FromRequestParts<AppState> for Public {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let Path(RestaurantPath { restaurant }) =
            Path::<RestaurantPath>::from_request_parts(parts, state)
                .await
                .map_err(|_| {
                    ApiError::Setup(tablr_restaurants::SetupError::NotFound("Restaurant"))
                })?;
        Ok(Self(Actor {
            restaurant,
            who: Who::Public,
            confirmed: false,
        }))
    }
}

/// The token of a Guest's private link, from `Authorization: Bearer`.
pub struct Bearer(pub ManageToken);

impl<S: Send + Sync> FromRequestParts<S> for Bearer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, ApiError> {
        parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v: &HeaderValue| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|t| Self(ManageToken::from_presented(t.trim())))
            .ok_or(ApiError::Booking(tablr_bookings::BookingError::NotFound))
    }
}

#[derive(Serialize, ToSchema)]
struct AreaInfo {
    #[schema(value_type = String)]
    id: AreaId,
    #[schema(value_type = Object)]
    name: Translated,
}

/// What the Booking Widget needs to show a Restaurant.
#[derive(Serialize, ToSchema)]
struct RestaurantInfo {
    name: String,
    /// The first is the default.
    languages: Vec<String>,
    time_zone: String,
    areas: Vec<AreaInfo>,
    /// Larger parties are asked to call.
    largest_online_party: i32,
    booking_window_days: i32,
    phone: Option<String>,
    #[schema(value_type = Object)]
    booking_note: Translated,
    #[schema(value_type = Object)]
    cancellation_policy: Translated,
    /// For the Turnstile widget; `null` when the bot check is off.
    turnstile_site_key: Option<String>,
    /// The Restaurant's Booking Link: add `?date=2027-01-15&party=4`, and
    /// optionally `&area=<id>&lang=nl`, to hand a Guest a pre-filled
    /// Booking Widget.
    booking_link: String,
}

/// A Restaurant, as Guests see it.
#[utoipa::path(get, path = "/api/public/restaurants/{restaurant}", tag = "public",
    params(("restaurant" = String, Path)),
    responses((status = 200, body = RestaurantInfo), (status = 404, body = ErrorBody)))]
async fn restaurant_info(
    State(state): State<AppState>,
    Public(actor): Public,
) -> Result<Json<RestaurantInfo>, ApiError> {
    let r = restaurant(&state.db, &actor).await?;
    let p = profile(&state.db, &actor).await?;
    let rules = booking_rules(&state.db, &actor).await?;
    let areas = layout(&state.db, &actor)
        .await?
        .areas
        .into_iter()
        .map(|a| AreaInfo {
            id: a.id,
            name: a.name,
        })
        .collect();
    Ok(Json(RestaurantInfo {
        name: r.name,
        languages: r.languages,
        time_zone: r.time_zone,
        areas,
        largest_online_party: rules.largest_online_party,
        booking_window_days: rules.booking_window_days,
        phone: p.phone,
        booking_note: p.booking_note,
        cancellation_policy: p.cancellation_policy,
        turnstile_site_key: state.turnstile.as_ref().map(|t| t.site_key.clone()),
        booking_link: crate::site::booking_link(&state, actor.restaurant),
    }))
}

#[derive(Deserialize, IntoParams)]
struct AvailabilityQuery {
    /// `2027-01-15`.
    date: String,
    party_size: i32,
    #[param(value_type = Option<String>)]
    area: Option<AreaId>,
}

/// One Seating a Guest may choose.
#[derive(Serialize, ToSchema)]
struct SeatingChoice {
    #[schema(value_type = Object)]
    name: Translated,
    /// Local wall-clock times, e.g. `19:30`; after midnight belongs to the
    /// same Seating.
    arrival_times: Vec<String>,
    /// `book`: confirmed at once. `request`: the Restaurant approves it.
    /// `full`: nothing fits.
    offer: &'static str,
}

/// The Seatings of a date and their arrival times, for a Party Size.
#[utoipa::path(get, path = "/api/public/restaurants/{restaurant}/availability", tag = "public",
    params(("restaurant" = String, Path), AvailabilityQuery),
    responses((status = 200, body = Vec<SeatingChoice>), (status = 422, body = ErrorBody)))]
async fn availability(
    State(state): State<AppState>,
    Public(actor): Public,
    Query(q): Query<AvailabilityQuery>,
) -> Result<Json<Vec<SeatingChoice>>, ApiError> {
    let date = parse_date(&q.date)?;
    let tz = time_zone(&state, &actor).await?;
    let seatings = offers(
        &state.db,
        &actor,
        date,
        q.party_size,
        q.area,
        Timestamp::now(),
    )
    .await?;
    Ok(Json(
        seatings
            .into_iter()
            .map(|s| SeatingChoice {
                name: s.seating.name,
                arrival_times: s
                    .arrival_times
                    .iter()
                    .map(|t| local_time(*t, &tz))
                    .collect(),
                offer: match s.offer {
                    Offer::Tables {
                        needs_approval: false,
                        ..
                    } => "book",
                    Offer::Tables { .. } | Offer::OnRequest => "request",
                    Offer::Full => "full",
                },
            })
            .collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
struct BookingRequest {
    /// `2027-01-15`.
    date: String,
    /// `19:30`, one of the arrival times offered.
    arrival: String,
    party_size: i32,
    #[schema(value_type = Option<String>)]
    area: Option<AreaId>,
    name: String,
    email: String,
    phone: String,
    /// One of the Restaurant's languages.
    language: Option<String>,
    note: Option<String>,
    /// From the Booking Widget's bot check. Without it, the Booking is an
    /// AI Assistant's: it waits for the Guest to confirm it by email.
    turnstile: Option<String>,
}

/// A Booking, as its Guest sees it.
#[derive(Serialize, ToSchema)]
struct GuestBooking {
    /// `unverified`, `pending`, `confirmed`, `cancelled`, `declined` or `expired`.
    status: &'static str,
    #[schema(value_type = Object)]
    seating: Translated,
    date: String,
    /// Local wall-clock time, e.g. `19:30`.
    arrival: String,
    party_size: i32,
    #[schema(value_type = Option<String>)]
    area: Option<AreaId>,
    /// Unverified: when it lapses. Pending: when it is declined if the
    /// Restaurant has not answered.
    #[schema(value_type = Option<String>)]
    expires_at: Option<Timestamp>,
}

#[derive(Serialize, ToSchema)]
struct Booked {
    booking: GuestBooking,
    /// The Guest's private link token, for the widget's "manage" page. Not
    /// given to AI Assistants: the Guest receives it by email.
    manage_token: Option<String>,
}

/// Books a table.
#[utoipa::path(post, path = "/api/public/restaurants/{restaurant}/bookings", tag = "public",
    params(("restaurant" = String, Path)), request_body = BookingRequest,
    responses((status = 201, body = Booked), (status = 403, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn book(
    State(state): State<AppState>,
    Public(actor): Public,
    Json(body): Json<BookingRequest>,
) -> Result<(StatusCode, Json<Booked>), ApiError> {
    let source = match (&body.turnstile, &state.turnstile) {
        (None, _) => Source::AiAssistant,
        (Some(token), Some(check)) => {
            let passes = check.verifier.passes(token).await.map_err(|e| {
                tracing::error!(error = %e, "Turnstile unreachable");
                ApiError::BotCheck
            })?;
            if !passes {
                return Err(ApiError::BotCheck);
            }
            Source::Widget
        }
        // A token but no bot check configured: it cannot be checked.
        (Some(_), None) => Source::AiAssistant,
    };
    let new = NewBooking {
        date: parse_date(&body.date)?,
        arrival: parse_time(&body.arrival)?,
        party_size: body.party_size,
        requested_area: body.area,
        guest: Some(Details {
            name: body.name,
            email: Some(body.email),
            phone: Some(body.phone),
        }),
        language: body.language,
        note: body.note,
        source,
    };
    let (booking, token) = book_online(&state.db, &actor, new, Timestamp::now()).await?;
    let tz = time_zone(&state, &actor).await?;
    let manage_token = (source == Source::Widget).then(|| token.as_str().to_owned());
    Ok((
        StatusCode::CREATED,
        Json(Booked {
            booking: guest_view(&booking, &tz),
            manage_token,
        }),
    ))
}

/// The Booking the private link opens.
#[utoipa::path(get, path = "/api/public/restaurants/{restaurant}/my-booking", tag = "public",
    params(("restaurant" = String, Path)), security(("manage_token" = [])),
    responses((status = 200, body = GuestBooking), (status = 404, body = ErrorBody)))]
async fn my_booking(
    State(state): State<AppState>,
    Public(actor): Public,
    Bearer(token): Bearer,
) -> Result<Json<GuestBooking>, ApiError> {
    let (_, booking) = find(&state.db, &actor, &token).await?;
    let tz = time_zone(&state, &actor).await?;
    Ok(Json(guest_view(&booking, &tz)))
}

#[derive(Deserialize, ToSchema)]
struct ChangeRequest {
    date: Option<String>,
    arrival: Option<String>,
    party_size: Option<i32>,
    /// A Requested Area; `null` keeps it, `""` removes it.
    area: Option<String>,
}

/// Changes the Booking the private link opens. Until the Restaurant's
/// change cutoff; a change that would need approval is refused.
#[utoipa::path(patch, path = "/api/public/restaurants/{restaurant}/my-booking", tag = "public",
    params(("restaurant" = String, Path)), request_body = ChangeRequest,
    security(("manage_token" = [])),
    responses((status = 200, body = GuestBooking), (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)))]
async fn change_my_booking(
    State(state): State<AppState>,
    Public(actor): Public,
    Bearer(token): Bearer,
    Json(body): Json<ChangeRequest>,
) -> Result<Json<GuestBooking>, ApiError> {
    let requested_area = match body.area.as_deref() {
        None => None,
        Some("") => Some(None),
        Some(id) => {
            Some(Some(id.parse::<uuid::Uuid>().map(AreaId).map_err(
                |_| ApiError::BadRequest("area is not an id".into()),
            )?))
        }
    };
    let change = Change {
        date: body.date.as_deref().map(parse_date).transpose()?,
        arrival: body.arrival.as_deref().map(parse_time).transpose()?,
        party_size: body.party_size,
        requested_area,
    };
    let (id, _) = find(&state.db, &actor, &token).await?;
    let booking = change_booking(&state.db, &actor, id, change, Timestamp::now()).await?;
    let tz = time_zone(&state, &actor).await?;
    Ok(Json(guest_view(&booking, &tz)))
}

/// Cancels the Booking the private link opens. Until the Restaurant's change
/// cutoff.
#[utoipa::path(delete, path = "/api/public/restaurants/{restaurant}/my-booking", tag = "public",
    params(("restaurant" = String, Path)), security(("manage_token" = [])),
    responses((status = 200, body = GuestBooking), (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)))]
async fn cancel_my_booking(
    State(state): State<AppState>,
    Public(actor): Public,
    Bearer(token): Bearer,
) -> Result<Json<GuestBooking>, ApiError> {
    let (id, _) = find(&state.db, &actor, &token).await?;
    let booking = cancel(&state.db, &actor, id, Timestamp::now()).await?;
    let tz = time_zone(&state, &actor).await?;
    Ok(Json(guest_view(&booking, &tz)))
}

/// The Guest confirms an AI Assistant's Booking, from the link in their
/// email.
#[utoipa::path(post, path = "/api/public/restaurants/{restaurant}/my-booking/verify", tag = "public",
    params(("restaurant" = String, Path)), security(("manage_token" = [])),
    responses((status = 200, body = GuestBooking), (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)))]
async fn verify_my_booking(
    State(state): State<AppState>,
    Public(actor): Public,
    Bearer(token): Bearer,
) -> Result<Json<GuestBooking>, ApiError> {
    let (id, _) = find(&state.db, &actor, &token).await?;
    let booking = verify(&state.db, &actor, id, Timestamp::now()).await?;
    let tz = time_zone(&state, &actor).await?;
    Ok(Json(guest_view(&booking, &tz)))
}

fn guest_view(b: &Booking, tz: &TimeZone) -> GuestBooking {
    GuestBooking {
        status: match b.status {
            Status::Unverified => "unverified",
            Status::Pending => "pending",
            Status::Confirmed => "confirmed",
            Status::Cancelled => "cancelled",
            Status::Declined => "declined",
            Status::Expired => "expired",
        },
        seating: b.seating.name.clone(),
        date: b.seating.date.to_string(),
        arrival: local_time(b.arrival_at, tz),
        party_size: b.party_size,
        area: b.requested_area,
        expires_at: b.expires_at,
    }
}

pub(crate) async fn time_zone(state: &AppState, actor: &Actor) -> Result<TimeZone, ApiError> {
    let r = restaurant(&state.db, actor).await?;
    TimeZone::get(&r.time_zone).map_err(|_| {
        ApiError::Setup(tablr_restaurants::SetupError::Invalid(
            "the Restaurant's time zone is unknown".into(),
        ))
    })
}

pub(crate) fn local_time(t: Timestamp, tz: &TimeZone) -> String {
    t.to_zoned_datetime(tz.clone())
        .time()
        .strftime("%H:%M")
        .to_string()
}

pub(crate) fn parse_date(s: &str) -> Result<Date, ApiError> {
    s.parse()
        .map_err(|_| ApiError::BadRequest(format!("{s:?} is not a date like 2027-01-15")))
}

pub(crate) fn parse_time(s: &str) -> Result<Time, ApiError> {
    s.parse()
        .map_err(|_| ApiError::BadRequest(format!("{s:?} is not a time like 19:30")))
}
