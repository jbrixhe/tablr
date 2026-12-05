//! What the Staff app needs for service, over HTTP: the day's Seatings,
//! Tables and Bookings, and every action on a Booking. For Members of the
//! Restaurant (logged in) and its Paired Devices. Times are the Restaurant's
//! wall clock, as `19:30`.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};
use tablr_bookings::{
    BookingId, NewBooking, Outcome, Source, Status,
    changes::{Change, change_booking},
    create_booking,
    day::{DayBooking, bookings_on, day_booking},
    lifecycle::{cancel, cancel_seating, confirm, decline, move_tables, record_outcome},
    records::{GuestRecord, GuestSummary, GuestUpdate, guest_record, search_guests, update_guest},
};
use tablr_guests::{Details, GuestId};
use tablr_platform::actor::Actor;
use tablr_restaurants::{
    layout::{AreaId, TableId, layout},
    schedule::seatings_on,
    text::Translated,
};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{ApiError, ErrorBody, InRestaurant},
    http::AppState,
    public::{local_time, parse_date, parse_time, time_zone},
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(day))
        .routes(routes!(new_booking))
        .routes(routes!(change))
        .routes(routes!(move_to_tables))
        .routes(routes!(confirm_booking))
        .routes(routes!(decline_booking))
        .routes(routes!(cancel_booking))
        .routes(routes!(set_outcome))
        .routes(routes!(close_seating))
        .routes(routes!(find_guests))
        .routes(routes!(guest, change_guest, erase_guest))
}

#[derive(Deserialize, IntoParams)]
struct DayQuery {
    /// `2027-01-15`.
    date: String,
}

#[derive(Serialize, ToSchema)]
struct Day {
    /// The Restaurant's name.
    restaurant: String,
    date: String,
    areas: Vec<AreaView>,
    tables: Vec<TableView>,
    seatings: Vec<SeatingView>,
    bookings: Vec<StaffBooking>,
}

#[derive(Serialize, ToSchema)]
struct AreaView {
    #[schema(value_type = String)]
    id: AreaId,
    #[schema(value_type = Object)]
    name: Translated,
}

#[derive(Serialize, ToSchema)]
struct TableView {
    #[schema(value_type = String)]
    id: TableId,
    #[schema(value_type = String)]
    area: AreaId,
    name: String,
    min: i32,
    max: i32,
}

#[derive(Serialize, ToSchema)]
struct SeatingView {
    #[schema(value_type = Object)]
    name: Translated,
    starts: String,
    last_arrival: String,
    ends: String,
}

/// A Booking as Staff see it.
#[derive(Serialize, ToSchema)]
struct StaffBooking {
    #[schema(value_type = String)]
    id: BookingId,
    /// `unverified`, `pending`, `confirmed`, `cancelled`, `declined` or `expired`.
    status: &'static str,
    /// `arrived` or `no_show`, once recorded.
    outcome: Option<&'static str>,
    date: String,
    /// The Seating's start, which identifies it in the day.
    seating_starts: String,
    arrival: String,
    party_size: i32,
    #[schema(value_type = Option<String>)]
    area: Option<AreaId>,
    #[schema(value_type = Vec<String>)]
    tables: Vec<TableId>,
    name: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    note: Option<String>,
    /// `online`, `ai_assistant` or `staff`.
    channel: String,
    language: String,
    /// Unverified or Pending: when it ends on its own.
    #[schema(value_type = Option<String>)]
    expires_at: Option<Timestamp>,
    /// The Guest it belongs to; none for a walk-in without details.
    guest: Option<GuestBriefView>,
}

#[derive(Serialize, ToSchema)]
struct GuestBriefView {
    #[schema(value_type = String)]
    id: GuestId,
    /// The name in the Guest's record, which may differ from the one given.
    name: String,
    note: Option<String>,
    /// Earlier Bookings marked Arrived.
    visits: i64,
    no_shows: i64,
}

fn status_name(s: Status) -> &'static str {
    match s {
        Status::Unverified => "unverified",
        Status::Pending => "pending",
        Status::Confirmed => "confirmed",
        Status::Cancelled => "cancelled",
        Status::Declined => "declined",
        Status::Expired => "expired",
    }
}

fn staff_view(d: DayBooking, tz: &TimeZone) -> StaffBooking {
    let b = d.booking;
    StaffBooking {
        id: b.id,
        status: status_name(b.status),
        outcome: b.outcome.map(|o| match o {
            Outcome::Arrived => "arrived",
            Outcome::NoShow => "no_show",
        }),
        date: b.seating.date.to_string(),
        seating_starts: local_time(b.seating.starts, tz),
        arrival: local_time(b.arrival_at, tz),
        party_size: b.party_size,
        area: b.requested_area,
        tables: b.tables,
        name: d.name,
        phone: d.phone,
        email: d.email,
        note: d.note,
        channel: d.channel,
        language: d.language,
        expires_at: b.expires_at,
        guest: d.guest.map(|g| GuestBriefView {
            id: g.id,
            name: g.name,
            note: g.note,
            visits: g.visits,
            no_shows: g.no_shows,
        }),
    }
}

/// Booking `id` as it now is.
async fn view(
    state: &AppState,
    actor: &Actor,
    id: BookingId,
) -> Result<Json<StaffBooking>, ApiError> {
    let tz = time_zone(state, actor).await?;
    Ok(Json(staff_view(
        day_booking(&state.db, actor, id).await?,
        &tz,
    )))
}

/// A day of service: the Seatings, the Tables and every Booking.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/day", tag = "staff",
    params(("restaurant" = String, Path), DayQuery),
    responses((status = 200, body = Day), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody)))]
async fn day(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Query(q): Query<DayQuery>,
) -> Result<Json<Day>, ApiError> {
    let date = parse_date(&q.date)?;
    let tz = time_zone(&state, &actor).await?;
    // Staff only: the Bookings say so before anything else is read.
    let bookings = bookings_on(&state.db, &actor, date).await?;
    let l = layout(&state.db, &actor).await?;
    let seatings = seatings_on(&state.db, &actor, date).await?;
    let name = tablr_restaurants::layout::restaurant(&state.db, &actor)
        .await?
        .name;
    Ok(Json(Day {
        restaurant: name,
        date: date.to_string(),
        areas: l
            .areas
            .into_iter()
            .map(|a| AreaView {
                id: a.id,
                name: a.name,
            })
            .collect(),
        tables: l
            .tables
            .into_iter()
            .map(|t| TableView {
                id: t.id,
                area: t.area,
                name: t.name,
                min: t.party_sizes.min,
                max: t.party_sizes.max,
            })
            .collect(),
        seatings: seatings
            .into_iter()
            .map(|s| SeatingView {
                name: s.name,
                starts: local_time(s.starts, &tz),
                last_arrival: local_time(s.last_arrival, &tz),
                ends: local_time(s.ends, &tz),
            })
            .collect(),
        bookings: bookings.into_iter().map(|b| staff_view(b, &tz)).collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
struct StaffBookingRequest {
    date: String,
    /// `19:30`; any time in a Seating, e.g. a walk-in at 19:07.
    arrival: String,
    party_size: i32,
    #[schema(value_type = Option<String>)]
    area: Option<AreaId>,
    /// None of these for a walk-in who gives no details.
    name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    note: Option<String>,
    language: Option<String>,
}

/// Books a table by phone, or records a walk-in. Confirmed, with Tables if
/// one fits.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/bookings", tag = "staff",
    params(("restaurant" = String, Path)), request_body = StaffBookingRequest,
    responses((status = 201, body = StaffBooking), (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn new_booking(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<StaffBookingRequest>,
) -> Result<(StatusCode, Json<StaffBooking>), ApiError> {
    let blank = |s: Option<String>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let (name, email, phone) = (blank(body.name), blank(body.email), blank(body.phone));
    let guest = match (name, &email, &phone) {
        (None, None, None) => None,
        (Some(name), _, _) => Some(Details { name, email, phone }),
        (None, _, _) => {
            return Err(ApiError::BadRequest(
                "a name is needed with an email address or phone number".into(),
            ));
        }
    };
    let new = NewBooking {
        date: parse_date(&body.date)?,
        arrival: parse_time(&body.arrival)?,
        party_size: body.party_size,
        requested_area: body.area,
        guest,
        language: body.language,
        note: body.note,
        // Not used for Staff Bookings.
        source: Source::Widget,
    };
    let b = create_booking(&state.db, &actor, new, Timestamp::now()).await?;
    Ok((StatusCode::CREATED, view(&state, &actor, b.id).await?))
}

#[derive(Deserialize)]
struct BookingPath {
    #[allow(dead_code)]
    restaurant: String,
    booking: BookingId,
}

#[derive(Deserialize, ToSchema)]
struct ChangeRequest {
    date: Option<String>,
    arrival: Option<String>,
    party_size: Option<i32>,
}

/// Changes a Booking's date, arrival or Party Size; it gets Tables again
/// unless its own still fit.
#[utoipa::path(patch, path = "/api/restaurants/{restaurant}/bookings/{booking}", tag = "staff",
    params(("restaurant" = String, Path), ("booking" = String, Path)),
    request_body = ChangeRequest,
    responses((status = 200, body = StaffBooking), (status = 409, body = ErrorBody)))]
async fn change(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<BookingPath>,
    Json(body): Json<ChangeRequest>,
) -> Result<Json<StaffBooking>, ApiError> {
    let change = Change {
        date: body.date.as_deref().map(parse_date).transpose()?,
        arrival: body.arrival.as_deref().map(parse_time).transpose()?,
        party_size: body.party_size,
        requested_area: None,
    };
    change_booking(&state.db, &actor, p.booking, change, Timestamp::now()).await?;
    view(&state, &actor, p.booking).await
}

#[derive(Deserialize, ToSchema)]
struct TablesRequest {
    #[schema(value_type = Vec<String>)]
    tables: Vec<TableId>,
}

/// Moves a Booking to other Tables, free and seating the party.
#[utoipa::path(put, path = "/api/restaurants/{restaurant}/bookings/{booking}/tables", tag = "staff",
    params(("restaurant" = String, Path), ("booking" = String, Path)),
    request_body = TablesRequest,
    responses((status = 200, body = StaffBooking), (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn move_to_tables(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<BookingPath>,
    Json(body): Json<TablesRequest>,
) -> Result<Json<StaffBooking>, ApiError> {
    move_tables(&state.db, &actor, p.booking, body.tables, Timestamp::now()).await?;
    view(&state, &actor, p.booking).await
}

#[derive(Deserialize, ToSchema, Default)]
struct ConfirmRequest {
    /// Only for a party too large for any Table: the Tables it gets.
    #[schema(value_type = Option<Vec<String>>)]
    tables: Option<Vec<TableId>>,
}

/// Accepts a Pending Booking; the Guest is told.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/bookings/{booking}/confirm", tag = "staff",
    params(("restaurant" = String, Path), ("booking" = String, Path)),
    request_body = ConfirmRequest,
    responses((status = 200, body = StaffBooking), (status = 409, body = ErrorBody)))]
async fn confirm_booking(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<BookingPath>,
    body: Option<Json<ConfirmRequest>>,
) -> Result<Json<StaffBooking>, ApiError> {
    let tables = body.map(|Json(b)| b).unwrap_or_default().tables;
    confirm(&state.db, &actor, p.booking, tables, Timestamp::now()).await?;
    view(&state, &actor, p.booking).await
}

/// Declines a Pending Booking; the Guest is told.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/bookings/{booking}/decline", tag = "staff",
    params(("restaurant" = String, Path), ("booking" = String, Path)),
    responses((status = 200, body = StaffBooking), (status = 409, body = ErrorBody)))]
async fn decline_booking(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<BookingPath>,
) -> Result<Json<StaffBooking>, ApiError> {
    decline(&state.db, &actor, p.booking, Timestamp::now()).await?;
    view(&state, &actor, p.booking).await
}

/// Cancels a Booking and frees its Tables; the Guest is told.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/bookings/{booking}/cancel", tag = "staff",
    params(("restaurant" = String, Path), ("booking" = String, Path)),
    responses((status = 200, body = StaffBooking), (status = 409, body = ErrorBody)))]
async fn cancel_booking(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<BookingPath>,
) -> Result<Json<StaffBooking>, ApiError> {
    cancel(&state.db, &actor, p.booking, Timestamp::now()).await?;
    view(&state, &actor, p.booking).await
}

#[derive(Deserialize, ToSchema)]
struct OutcomeRequest {
    /// `arrived`, `no_show`, or null to clear it.
    outcome: Option<String>,
}

/// Records Arrived or No-show (which frees the Tables), or clears it.
#[utoipa::path(put, path = "/api/restaurants/{restaurant}/bookings/{booking}/outcome", tag = "staff",
    params(("restaurant" = String, Path), ("booking" = String, Path)),
    request_body = OutcomeRequest,
    responses((status = 200, body = StaffBooking), (status = 409, body = ErrorBody)))]
async fn set_outcome(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<BookingPath>,
    Json(body): Json<OutcomeRequest>,
) -> Result<Json<StaffBooking>, ApiError> {
    let outcome = match body.outcome.as_deref() {
        None => None,
        Some("arrived") => Some(Outcome::Arrived),
        Some("no_show") => Some(Outcome::NoShow),
        Some(other) => {
            return Err(ApiError::BadRequest(format!(
                "{other:?}: the outcome is arrived, no_show or null"
            )));
        }
    };
    record_outcome(&state.db, &actor, p.booking, outcome, Timestamp::now()).await?;
    view(&state, &actor, p.booking).await
}

#[derive(Deserialize, ToSchema)]
struct CloseSeatingRequest {
    date: String,
    /// The Seating's start, `19:00`.
    starts: String,
}

#[derive(Serialize, ToSchema)]
struct Closed {
    /// How many Bookings were cancelled (their Guests are told).
    cancelled: usize,
}

/// Cancels every active Booking of one Seating, e.g. before closing it.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/seatings/cancel", tag = "staff",
    params(("restaurant" = String, Path)), request_body = CloseSeatingRequest,
    responses((status = 200, body = Closed), (status = 404, body = ErrorBody)))]
async fn close_seating(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<CloseSeatingRequest>,
) -> Result<Json<Closed>, ApiError> {
    let date = parse_date(&body.date)?;
    let starts = parse_time(&body.starts)?;
    let tz = time_zone(&state, &actor).await?;
    let seating = seatings_on(&state.db, &actor, date)
        .await?
        .into_iter()
        .find(|s| s.starts.to_zoned_datetime(tz.clone()).time() == starts)
        .ok_or(ApiError::Booking(tablr_bookings::BookingError::NotFound))?;
    let ids = cancel_seating(&state.db, &actor, date, seating.starts, Timestamp::now()).await?;
    Ok(Json(Closed {
        cancelled: ids.len(),
    }))
}

#[derive(Deserialize, IntoParams)]
struct GuestQuery {
    /// Part of a name, email address or phone number; empty for the latest.
    #[serde(default)]
    q: String,
}

#[derive(Serialize, ToSchema)]
struct GuestView {
    #[schema(value_type = String)]
    id: GuestId,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    note: Option<String>,
    visits: i64,
    no_shows: i64,
    cancellations: i64,
    last_visit: Option<String>,
}

impl From<GuestSummary> for GuestView {
    fn from(g: GuestSummary) -> Self {
        Self {
            id: g.id,
            name: g.name,
            email: g.email,
            phone: g.phone,
            note: g.note,
            visits: g.visits,
            no_shows: g.no_shows,
            cancellations: g.cancellations,
            last_visit: g.last_visit.map(|d| d.to_string()),
        }
    }
}

#[derive(Serialize, ToSchema)]
struct HistoryView {
    #[schema(value_type = String)]
    id: BookingId,
    date: String,
    arrival: String,
    party_size: i32,
    status: &'static str,
    outcome: Option<&'static str>,
    channel: String,
}

#[derive(Serialize, ToSchema)]
struct GuestRecordView {
    guest: GuestView,
    language: Option<String>,
    /// Newest first.
    history: Vec<HistoryView>,
}

fn record_view(r: GuestRecord, tz: &TimeZone) -> GuestRecordView {
    GuestRecordView {
        guest: r.guest.into(),
        language: r.language,
        history: r
            .history
            .into_iter()
            .map(|h| HistoryView {
                id: h.id,
                date: h.date.to_string(),
                arrival: local_time(h.arrival_at, tz),
                party_size: h.party_size,
                status: status_name(h.status),
                outcome: h.outcome.map(|o| match o {
                    Outcome::Arrived => "arrived",
                    Outcome::NoShow => "no_show",
                }),
                channel: h.channel,
            })
            .collect(),
    }
}

/// Finds Guests by name, email address or phone number.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/guests", tag = "staff",
    params(("restaurant" = String, Path), GuestQuery),
    responses((status = 200, body = Vec<GuestView>)))]
async fn find_guests(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Query(q): Query<GuestQuery>,
) -> Result<Json<Vec<GuestView>>, ApiError> {
    let found = search_guests(&state.db, &actor, &q.q).await?;
    Ok(Json(found.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize)]
struct GuestPath {
    #[allow(dead_code)]
    restaurant: String,
    guest: GuestId,
}

/// A Guest with their visit history.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/guests/{guest}", tag = "staff",
    params(("restaurant" = String, Path), ("guest" = String, Path)),
    responses((status = 200, body = GuestRecordView), (status = 404, body = ErrorBody)))]
async fn guest(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<GuestPath>,
) -> Result<Json<GuestRecordView>, ApiError> {
    let tz = time_zone(&state, &actor).await?;
    Ok(Json(record_view(
        guest_record(&state.db, &actor, p.guest).await?,
        &tz,
    )))
}

#[derive(Deserialize, ToSchema)]
struct GuestChange {
    name: String,
    email: Option<String>,
    phone: Option<String>,
    /// Staff's note, kept across visits.
    note: Option<String>,
}

/// Corrects a Guest's details or Staff's note about them.
#[utoipa::path(patch, path = "/api/restaurants/{restaurant}/guests/{guest}", tag = "staff",
    params(("restaurant" = String, Path), ("guest" = String, Path)),
    request_body = GuestChange,
    responses((status = 200, body = GuestRecordView), (status = 422, body = ErrorBody)))]
async fn change_guest(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<GuestPath>,
    Json(body): Json<GuestChange>,
) -> Result<Json<GuestRecordView>, ApiError> {
    let update = GuestUpdate {
        name: body.name,
        email: body.email,
        phone: body.phone,
        note: body.note,
    };
    let tz = time_zone(&state, &actor).await?;
    let r = update_guest(&state.db, &actor, p.guest, update).await?;
    Ok(Json(record_view(r, &tz)))
}

/// Deletes a Guest at their request (GDPR): their name, contact details,
/// notes and their Bookings' private links go; the Bookings stay, without
/// them. A Sensitive Action, refused while they have Bookings to come.
#[utoipa::path(delete, path = "/api/restaurants/{restaurant}/guests/{guest}", tag = "staff",
    params(("restaurant" = String, Path), ("guest" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn erase_guest(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<GuestPath>,
) -> Result<StatusCode, ApiError> {
    tablr_bookings::privacy::erase_guest(&state.db, &actor, p.guest, Timestamp::now()).await?;
    Ok(StatusCode::NO_CONTENT)
}
