//! The Restaurant's Layout (Areas, Tables, Table Combinations) and its
//! Profile over HTTP, for a Manager's settings in the Staff app. Every
//! change is a Sensitive Action; reading is open to Staff and Paired Devices.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use tablr_restaurants::{
    layout::{
        Area, AreaId, CombinationId, Layout, PartySizes, Table, TableCombination, TableId,
        add_area, add_combination, add_table, layout, remove_combination, remove_table, restaurant,
        set_table_party_sizes,
    },
    profile::{CUISINES, FEATURES, Profile, label, profile, set_profile},
    text::Translated,
};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{ApiError, ErrorBody, InRestaurant},
    http::AppState,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(the_layout))
        .routes(routes!(new_area))
        .routes(routes!(new_table))
        .routes(routes!(resize_table, drop_table))
        .routes(routes!(new_combination))
        .routes(routes!(drop_combination))
        .routes(routes!(the_profile, change_profile))
}

#[derive(Serialize, ToSchema)]
struct LayoutView {
    /// Area names are given in these; the first is required.
    languages: Vec<String>,
    #[serde(flatten)]
    #[schema(value_type = Object)]
    layout: Layout,
}

/// The Areas, Tables and Table Combinations.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/layout", tag = "setup",
    params(("restaurant" = String, Path)),
    responses((status = 200, body = LayoutView)))]
async fn the_layout(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
) -> Result<Json<LayoutView>, ApiError> {
    Ok(Json(LayoutView {
        languages: restaurant(&state.db, &actor).await?.languages,
        layout: layout(&state.db, &actor).await?,
    }))
}

#[derive(Deserialize, ToSchema)]
struct NewArea {
    #[schema(value_type = Object)]
    name: Translated,
}

/// Adds an Area, after the others. A Sensitive Action.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/areas", tag = "setup",
    params(("restaurant" = String, Path)), request_body = NewArea,
    responses((status = 201, body = Object), (status = 403, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn new_area(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<NewArea>,
) -> Result<(StatusCode, Json<Area>), ApiError> {
    Ok((
        StatusCode::CREATED,
        Json(add_area(&state.db, &actor, body.name).await?),
    ))
}

#[derive(Deserialize, ToSchema)]
struct NewTable {
    #[schema(value_type = String)]
    area: AreaId,
    name: String,
    min: i32,
    max: i32,
}

/// Adds a Table to an Area. A Sensitive Action.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/tables", tag = "setup",
    params(("restaurant" = String, Path)), request_body = NewTable,
    responses((status = 201, body = Object), (status = 403, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn new_table(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<NewTable>,
) -> Result<(StatusCode, Json<Table>), ApiError> {
    let sizes = PartySizes::new(body.min, body.max)?;
    let table = add_table(&state.db, &actor, body.area, &body.name, sizes).await?;
    Ok((StatusCode::CREATED, Json(table)))
}

#[derive(Deserialize)]
struct TablePath {
    #[allow(dead_code)]
    restaurant: String,
    table: TableId,
}

#[derive(Deserialize, ToSchema)]
struct Sizes {
    min: i32,
    max: i32,
}

/// Changes the Party Sizes a Table seats. Refused (`affects_bookings`)
/// when an upcoming Booking would no longer fit. A Sensitive Action.
#[utoipa::path(patch, path = "/api/restaurants/{restaurant}/tables/{table}", tag = "setup",
    params(("restaurant" = String, Path), ("table" = String, Path)), request_body = Sizes,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn resize_table(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<TablePath>,
    Json(body): Json<Sizes>,
) -> Result<StatusCode, ApiError> {
    let sizes = PartySizes::new(body.min, body.max)?;
    set_table_party_sizes(&state.db, &actor, p.table, sizes).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Removes a Table, and the Table Combinations it is part of. Refused
/// (`affects_bookings`) while upcoming Bookings hold it. A Sensitive Action.
#[utoipa::path(delete, path = "/api/restaurants/{restaurant}/tables/{table}", tag = "setup",
    params(("restaurant" = String, Path), ("table" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn drop_table(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<TablePath>,
) -> Result<StatusCode, ApiError> {
    remove_table(&state.db, &actor, p.table).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
struct NewCombination {
    name: String,
    /// Two or more Tables of one Area.
    #[schema(value_type = Vec<String>)]
    tables: Vec<TableId>,
    min: i32,
    max: i32,
}

/// Joins Tables of one Area into a Table Combination. A Sensitive Action.
#[utoipa::path(post, path = "/api/restaurants/{restaurant}/combinations", tag = "setup",
    params(("restaurant" = String, Path)), request_body = NewCombination,
    responses((status = 201, body = Object), (status = 403, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn new_combination(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Json(body): Json<NewCombination>,
) -> Result<(StatusCode, Json<TableCombination>), ApiError> {
    let sizes = PartySizes::new(body.min, body.max)?;
    let made = add_combination(&state.db, &actor, &body.name, &body.tables, sizes).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

#[derive(Deserialize)]
struct CombinationPath {
    #[allow(dead_code)]
    restaurant: String,
    combination: CombinationId,
}

/// Removes a Table Combination; its Tables stay. A Sensitive Action.
#[utoipa::path(delete, path = "/api/restaurants/{restaurant}/combinations/{combination}",
    tag = "setup", params(("restaurant" = String, Path), ("combination" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn drop_combination(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Path(p): Path<CombinationPath>,
) -> Result<StatusCode, ApiError> {
    remove_combination(&state.db, &actor, p.combination).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
struct Choice {
    key: &'static str,
    label: &'static str,
}

#[derive(Serialize, ToSchema)]
struct ProfileView {
    #[schema(value_type = Object)]
    profile: Profile,
    /// The Restaurant's own texts are given in these; the first is required.
    languages: Vec<String>,
    /// Tablr's lists to choose from, labelled in the language asked for.
    cuisines: Vec<Choice>,
    features: Vec<Choice>,
}

#[derive(Deserialize, IntoParams)]
struct Lang {
    /// The labels' language: `fr`, `nl`, `en` or `de`.
    lang: Option<String>,
}

async fn profile_view(
    state: &AppState,
    actor: &tablr_platform::actor::Actor,
    lang: &str,
) -> Result<ProfileView, ApiError> {
    let choices = |list: &'static [(&'static str, [&'static str; 4])]| {
        list.iter()
            .map(|(key, _)| Choice {
                key,
                label: label(list, key, lang).unwrap_or(key),
            })
            .collect()
    };
    Ok(ProfileView {
        profile: profile(&state.db, actor).await?,
        languages: restaurant(&state.db, actor).await?.languages,
        cuisines: choices(CUISINES),
        features: choices(FEATURES),
    })
}

/// The Restaurant Profile, with Tablr's lists of cuisines and features.
#[utoipa::path(get, path = "/api/restaurants/{restaurant}/profile", tag = "setup",
    params(("restaurant" = String, Path), Lang),
    responses((status = 200, body = ProfileView)))]
async fn the_profile(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Query(q): Query<Lang>,
) -> Result<Json<ProfileView>, ApiError> {
    let lang = q.lang.unwrap_or_else(|| "fr".into());
    Ok(Json(profile_view(&state, &actor, &lang).await?))
}

/// Replaces the Restaurant Profile. A Sensitive Action.
#[utoipa::path(put, path = "/api/restaurants/{restaurant}/profile", tag = "setup",
    params(("restaurant" = String, Path), Lang), request_body = Object,
    responses((status = 200, body = ProfileView), (status = 403, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn change_profile(
    State(state): State<AppState>,
    InRestaurant(actor): InRestaurant,
    Query(q): Query<Lang>,
    Json(body): Json<Profile>,
) -> Result<Json<ProfileView>, ApiError> {
    set_profile(&state.db, &actor, body).await?;
    let lang = q.lang.unwrap_or_else(|| "fr".into());
    Ok(Json(profile_view(&state, &actor, &lang).await?))
}
