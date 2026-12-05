//! The Restaurant's setup over HTTP, for the Staff app's settings: closures
//! (Schedule Exceptions) for every Staff member and Paired Device; booking
//! rules and the Weekly Schedule for Managers, as Sensitive Actions (a
//! `confirmation_required` refusal sends them to `/auth/confirm`). Times
//! are the Restaurant's wall clock, as `19:30`.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use jiff::Timestamp;
use jiff::civil::Weekday;
use serde::{Deserialize, Serialize};
use tablr_restaurants::{
    layout::restaurant,
    rules::{BookingRules, booking_rules, set_booking_rules},
    schedule::{
        ExceptionId, Seating, add_exception, close_seating, exceptions_from, remove_exception,
        set_weekly_seatings, weekly_schedule,
    },
    text::Translated,
};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{ApiError, ErrorBody, InRestaurant},
    http::AppState,
    public::{parse_date, parse_time, time_zone},
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(closures, add_closure))
        .routes(routes!(reopen))
        .routes(routes!(close_one_seating))
        .routes(routes!(rules, change_rules))
        .routes(routes!(schedule))
        .routes(routes!(change_day))
}

/// The booking rules.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/rules", tag = "setup",
    params(("restaurant" = String, Path)),
    responses((status = 200, body = Object)))]
async fn rules(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
) -> Result<Json<BookingRules>, ApiError> {
    Ok(Json(booking_rules(&state.db, &actor).await?))
}

/// Replaces the booking rules. A Sensitive Action.
#[utoipa::path(put, path = "/api/restaurants/{restaurant}/rules", tag = "setup",
    params(("restaurant" = String, Path)), request_body = Object,
    responses((status = 200, body = Object), (status = 403, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn change_rules(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<BookingRules>,
) -> Result<Json<BookingRules>, ApiError> {
    set_booking_rules(&state.db, &actor, body).await?;
    Ok(Json(booking_rules(&state.db, &actor).await?))
}

#[derive(Serialize, ToSchema)]
struct WeekDay {
    /// 1 is Monday, 7 Sunday.
    weekday: i8,
    seatings: Vec<SeatingTimes>,
}

#[derive(Serialize, ToSchema)]
struct Schedule {
    /// The languages Seating names are given in; the first is required.
    languages: Vec<String>,
    /// All seven days, Monday first; a day without Seatings is closed.
    days: Vec<WeekDay>,
}

/// The Weekly Schedule.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/schedule", tag = "setup",
    params(("restaurant" = String, Path)),
    responses((status = 200, body = Schedule)))]
async fn schedule(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
) -> Result<Json<Schedule>, ApiError> {
    let languages = restaurant(&state.db, &actor).await?.languages;
    let weekly = weekly_schedule(&state.db, &actor).await?;
    let days = (1..=7)
        .map(|n| WeekDay {
            weekday: n,
            seatings: weekly
                .iter()
                .filter(|(d, _)| d.to_monday_one_offset() == n)
                .map(|(_, s)| seating_times(s))
                .collect(),
        })
        .collect();
    Ok(Json(Schedule { languages, days }))
}

#[derive(Deserialize, ToSchema)]
struct SeatingInput {
    #[schema(value_type = Object)]
    name: Translated,
    starts: String,
    /// Default: 90 minutes before the end.
    last_arrival: Option<String>,
    /// At or before the start means the next day.
    ends: String,
}

#[derive(Deserialize)]
struct DayPath {
    #[allow(dead_code)]
    restaurant: String,
    weekday: i8,
}

/// Replaces one day's Seatings in the Weekly Schedule. A Sensitive Action;
/// refused (`affects_bookings`) when upcoming Bookings would lose their
/// Seating.
#[utoipa::path(put, path = "/api/restaurants/{restaurant}/schedule/{weekday}", tag = "setup",
    params(("restaurant" = String, Path), ("weekday" = i8, Path)),
    request_body = Vec<SeatingInput>,
    responses((status = 200, body = Schedule), (status = 403, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn change_day(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<DayPath>,
    Json(body): Json<Vec<SeatingInput>>,
) -> Result<Json<Schedule>, ApiError> {
    let day = Weekday::from_monday_one_offset(p.weekday)
        .map_err(|_| ApiError::BadRequest("the weekday is 1 (Monday) to 7 (Sunday)".into()))?;
    let mut seatings = Vec::with_capacity(body.len());
    for s in body {
        seatings.push(Seating::new(
            s.name,
            parse_time(&s.starts)?,
            s.last_arrival.as_deref().map(parse_time).transpose()?,
            parse_time(&s.ends)?,
        )?);
    }
    set_weekly_seatings(&state.db, &actor, day, seatings).await?;
    schedule(State(state), InRestaurant(actor)).await
}

#[derive(Serialize, ToSchema)]
pub(crate) struct SeatingTimes {
    #[schema(value_type = Object)]
    pub name: Translated,
    pub starts: String,
    pub last_arrival: String,
    pub ends: String,
}

pub(crate) fn seating_times(s: &Seating) -> SeatingTimes {
    let hm = |t: jiff::civil::Time| t.strftime("%H:%M").to_string();
    SeatingTimes {
        name: s.name.clone(),
        starts: hm(s.starts()),
        last_arrival: hm(s.last_arrival()),
        ends: hm(s.ends()),
    }
}

#[derive(Serialize, ToSchema)]
struct Closure {
    #[schema(value_type = String)]
    id: ExceptionId,
    first: String,
    last: String,
    /// The Seatings still offered on those days; empty when closed.
    seatings: Vec<SeatingTimes>,
    note: Option<String>,
}

#[derive(Deserialize, IntoParams)]
struct FromQuery {
    /// `2027-01-15`; default today.
    from: Option<String>,
}

/// The Schedule Exceptions still to come: closed days and days with other
/// Seatings.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/closures", tag = "setup",
    params(("restaurant" = String, Path), FromQuery),
    responses((status = 200, body = Vec<Closure>)))]
async fn closures(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Query(q): Query<FromQuery>,
) -> Result<Json<Vec<Closure>>, ApiError> {
    let from = match q.from {
        Some(d) => parse_date(&d)?,
        None => {
            let tz = time_zone(&state, &actor).await?;
            Timestamp::now().to_zoned_datetime(tz).date()
        }
    };
    let found = exceptions_from(&state.db, &actor, from).await?;
    Ok(Json(
        found
            .into_iter()
            .map(|e| Closure {
                id: e.id,
                first: e.first.to_string(),
                last: e.last.to_string(),
                seatings: e.seatings.iter().map(seating_times).collect(),
                note: e.note,
            })
            .collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
struct NewClosure {
    first: String,
    /// The last day closed, the first for one day.
    last: Option<String>,
    note: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct Created {
    #[schema(value_type = String)]
    id: ExceptionId,
}

/// Closes the Restaurant from `first` to `last`. Refused while Bookings
/// remain on those days.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/closures", tag = "setup",
    params(("restaurant" = String, Path)), request_body = NewClosure,
    responses((status = 201, body = Created), (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn add_closure(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<NewClosure>,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    let first = parse_date(&body.first)?;
    let last = body
        .last
        .as_deref()
        .map(parse_date)
        .transpose()?
        .unwrap_or(first);
    let id = add_exception(&state.db, &actor, first, last, vec![], body.note.as_deref()).await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

#[derive(Deserialize)]
struct ClosurePath {
    #[allow(dead_code)]
    restaurant: String,
    closure: ExceptionId,
}

/// Removes a Schedule Exception: the Weekly Schedule applies again.
#[utoipa::path(delete, path = "/api/restaurants/{restaurant}/closures/{closure}", tag = "setup",
    params(("restaurant" = String, Path), ("closure" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn reopen(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<ClosurePath>,
) -> Result<StatusCode, ApiError> {
    remove_exception(&state.db, &actor, p.closure).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
struct CloseSeating {
    date: String,
    /// The Seating's start, `19:00`.
    starts: String,
    note: Option<String>,
}

/// Closes one Seating on one day, keeping the day's others. Refused while
/// it has Bookings (`affects_bookings`): cancel them first.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/seatings/close", tag = "setup",
    params(("restaurant" = String, Path)), request_body = CloseSeating,
    responses((status = 201, body = Created), (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)))]
async fn close_one_seating(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<CloseSeating>,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    let id = close_seating(
        &state.db,
        &actor,
        parse_date(&body.date)?,
        parse_time(&body.starts)?,
        body.note.as_deref(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}
