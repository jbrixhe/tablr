//! What Tablr serves to browsers outside the API: the Booking Widget's script,
//! the hosted page behind each Booking Link, and a Restaurant's schema.org
//! data for its website.
//!
//! A Booking Link is `{public url}/book/{restaurant}?date=2027-01-15&party=4&area=…&lang=nl`;
//! a Manage Link is the same page with `#manage=<token>`, which stays in the
//! browser.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use tablr_platform::actor::{Actor, RestaurantId, Who};
use tablr_restaurants::{
    SetupError, layout::restaurant, profile::profile, schedule::weekly_schedule, schema_org,
};
use tower::ServiceExt;
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};
use utoipa::IntoParams;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{ApiError, ErrorBody},
    http::AppState,
};

/// The widget's script and the Booking Link page. Not part of the API.
pub fn router(state: &AppState) -> Router<AppState> {
    let mut router = Router::new().route("/book/{restaurant}", get(booking_page));
    if let Some(dir) = &state.widget_dir {
        // Websites load the widget as a module from another origin: CORS.
        // It keeps its name across versions, so caches keep it briefly.
        let widget = Router::new()
            .fallback_service(ServeDir::new(dir))
            .layer(CorsLayer::new().allow_origin(AllowOrigin::any()))
            .layer(SetResponseHeaderLayer::overriding(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=300"),
            ));
        router = router.nest("/widget", widget);
    }
    if let Some(dir) = &state.staff_dir {
        // Any other path is the Staff app's own (e.g. /day/2027-01-15):
        // its index.html, which then shows the right screen. Its scripts and
        // styles carry a hash in their names; the page itself is checked
        // again each time, so a new version shows at the next load.
        let files = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
        router = router.fallback(move |request: axum::extract::Request| {
            let files = files.clone();
            async move {
                let path = request.uri().path();
                if path.starts_with("/api/") || path.starts_with("/auth/") {
                    return not_found();
                }
                let mut response = files.oneshot(request).await.into_response();
                response
                    .headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                response
            }
        });
    }
    router
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "error": "not_found", "message": "no such page" })),
    )
        .into_response()
}

pub fn api_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(schema))
}

/// A Restaurant's Booking Link, without parameters.
pub fn booking_link(state: &AppState, restaurant: RestaurantId) -> String {
    format!(
        "{}/book/{restaurant}",
        state.public_url.trim_end_matches('/')
    )
}

fn public(restaurant: RestaurantId) -> Actor {
    Actor {
        restaurant,
        who: Who::Public,
        confirmed: false,
    }
}

#[derive(Deserialize)]
struct PagePath {
    restaurant: RestaurantId,
}

#[derive(Deserialize)]
struct Prefill {
    date: Option<String>,
    party: Option<String>,
    area: Option<String>,
    lang: Option<String>,
}

/// The hosted Booking Widget for a Booking Link or a Manage Link.
async fn booking_page(
    State(state): State<AppState>,
    Path(PagePath { restaurant: id }): Path<PagePath>,
    Query(prefill): Query<Prefill>,
) -> Response {
    let r = match restaurant(&state.db, &public(id)).await {
        Ok(r) => r,
        Err(SetupError::NotFound(_)) => {
            return (
                StatusCode::NOT_FOUND,
                Html("<!doctype html><title>404</title>"),
            )
                .into_response();
        }
        Err(e) => return ApiError::from(e).into_response(),
    };
    let lang = prefill
        .lang
        .as_deref()
        .filter(|l| r.languages.iter().any(|x| x == l))
        .unwrap_or(&r.languages[0]);
    let mut attributes = format!(r#" restaurant="{id}" lang="{lang}""#);
    for (name, value) in [
        ("date", &prefill.date),
        ("party", &prefill.party),
        ("area", &prefill.area),
    ] {
        if let Some(v) = value {
            attributes.push_str(&format!(r#" {name}="{}""#, escape(v)));
        }
    }
    let page = format!(
        r##"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>{name}</title>
<script type="module" src="/widget/tablr-booking.js"></script>
<style>body{{margin:0 auto;max-width:36rem;padding:1rem;font-family:system-ui,sans-serif}}h1{{font-size:1.5rem;margin:.5rem 1rem}}</style>
</head>
<body>
<h1>{name}</h1>
<tablr-booking{attributes}></tablr-booking>
<script>
  const token = new URLSearchParams(location.hash.slice(1)).get("manage");
  if (token) document.querySelector("tablr-booking").setAttribute("manage", token);
</script>
</body>
</html>
"##,
        name = escape(&r.name),
    );
    let mut response = Html(page).into_response();
    // The Manage Link's token never leaves the page through a Referer.
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

/// HTML-escapes text for an element or a double-quoted attribute.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[derive(Deserialize, IntoParams)]
struct SchemaQuery {
    /// One of the Restaurant's languages; default its first.
    lang: Option<String>,
}

/// The Restaurant as schema.org JSON-LD, built from its Restaurant Profile and
/// Weekly Schedule, with a ReserveAction to its Booking Link. Restaurant
/// websites embed it at build time.
#[utoipa::path(get, path = "/api/public/restaurants/{restaurant}/schema.org", tag = "public",
    params(("restaurant" = String, Path), SchemaQuery),
    responses((status = 200, body = Object), (status = 404, body = ErrorBody)))]
async fn schema(
    State(state): State<AppState>,
    Path(PagePath { restaurant: id }): Path<PagePath>,
    Query(q): Query<SchemaQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let actor = public(id);
    let r = restaurant(&state.db, &actor).await?;
    let p = profile(&state.db, &actor).await?;
    let weekly = weekly_schedule(&state.db, &actor).await?;
    let base = state.public_url.trim_end_matches('/');
    let link = booking_link(&state, id);
    let api = format!("{base}/api/public/restaurants/{id}");
    let guide = format!("{base}/llms.txt");
    let doc = schema_org::restaurant(
        &r,
        &p,
        &weekly,
        schema_org::Links {
            booking_link: &link,
            api: &api,
            guide: &guide,
        },
        q.lang.as_deref().unwrap_or(""),
    );
    Ok(([(header::CONTENT_TYPE, "application/ld+json")], Json(doc)))
}

#[cfg(test)]
mod tests {
    use super::escape;

    #[test]
    fn escapes_what_could_break_out_of_html() {
        assert_eq!(
            escape(r#"Chez "Marie" <script>&'"#),
            "Chez &quot;Marie&quot; &lt;script&gt;&amp;&#39;"
        );
    }
}
