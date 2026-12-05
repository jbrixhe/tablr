//! HTTP routes and middleware.

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{MatchedPath, Request, State},
    http::{HeaderName, Response, StatusCode},
    routing::get,
};
use serde::Serialize;
use tablr_platform::db::Db;
use tower_http::{
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    trace::TraceLayer,
};
use tracing::{Span, info_span};
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

#[derive(OpenApi)]
#[openapi(info(title = "Tablr API"))]
struct ApiDoc;

/// Shared by every request handler.
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    /// Tablr's own address, e.g. `https://book.example.be`.
    pub public_url: String,
    /// The built Booking Widget (`apps/widget/dist`), served at `/widget/`.
    pub widget_dir: Option<std::path::PathBuf>,
    /// The built Staff app, served at `/`.
    pub staff_dir: Option<std::path::PathBuf>,
    /// `None` when logins are not configured.
    pub auth: Option<crate::auth::Auth>,
    /// `None` when Tablr cannot create Rauthy accounts (invitations then
    /// need the account made by hand).
    pub accounts: Option<tablr_identity::accounts::RauthyAccounts>,
    /// `None` when the Booking Widget's bot check is off: every public
    /// Booking then counts as an AI Assistant's (Unverified).
    pub turnstile: Option<crate::public::BotCheck>,
}

/// The public OpenAPI document, which any site may read (as the public API).
fn public_json(api: utoipa::openapi::OpenApi) -> impl axum::response::IntoResponse {
    (
        [(axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")],
        Json(api),
    )
}

/// The whole application: API routes, the OpenAPI document and request logging.
pub fn app(state: AppState) -> Router {
    let state_for_origin = state.clone();
    let public_url = state.public_url.clone();
    let site = crate::site::router(&state).with_state(state.clone());
    let (router, api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health))
        .merge(crate::auth::routes())
        .merge(crate::people::routes())
        .merge(crate::staff::routes())
        .merge(crate::setup::routes())
        .merge(crate::setup_layout::routes())
        .merge(crate::public::routes())
        .merge(crate::site::api_routes())
        .with_state(state)
        .split_for_parts();

    // What AI Assistants and other developers need: the public endpoints
    // only, and a guide to them (M7).
    let mut public_api = api.clone();
    public_api
        .paths
        .paths
        .retain(|path, _| path.starts_with("/api/public/"));
    public_api.info.title = "Tablr public booking API".into();
    public_api.info.description = Some(format!(
        "Find restaurants and book them for a Guest. Guide: {base}/llms.txt",
        base = public_url.trim_end_matches('/')
    ));
    let guide = include_str!("llms.txt").replace("{base}", public_url.trim_end_matches('/'));

    router
        .route("/openapi.json", get(move || async move { Json(api) }))
        .route(
            "/api/public/openapi.json",
            get(move || async move { public_json(public_api) }),
        )
        .route(
            "/llms.txt",
            get(move || async move {
                (
                    [(
                        axum::http::header::CONTENT_TYPE,
                        "text/markdown; charset=utf-8",
                    )],
                    guide,
                )
            }),
        )
        .merge(site)
        .layer(axum::middleware::from_fn_with_state(
            state_for_origin,
            same_origin,
        ))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(request_span)
                .on_request(())
                .on_response(log_response)
                // log_response already records 5xx statuses; no second line.
                .on_failure(()),
        )
        .layer(PropagateRequestIdLayer::new(REQUEST_ID))
        .layer(SetRequestIdLayer::new(REQUEST_ID, MakeRequestUuid))
}

/// Refuses changes (anything but GET, HEAD and OPTIONS) that a browser sends
/// from another site, so a page elsewhere cannot use a logged-in person's
/// cookies (CSRF). `SameSite=Lax` cookies already stop most of it; this is the
/// second lock. Requests without browser headers (e.g. curl) pass.
async fn same_origin(
    State(state): State<AppState>,
    request: Request,
    next: axum::middleware::Next,
) -> Response<axum::body::Body> {
    use axum::{http::Method, response::IntoResponse};
    let safe = matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    // The public API takes no cookies: any site may embed the Booking Widget.
    let public = request.uri().path().starts_with("/api/public/");
    let headers = request.headers();
    let cross_site = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == "cross-site");
    let foreign_origin = match (headers.get("origin"), &state.auth) {
        (Some(origin), Some(auth)) => origin.to_str().ok() != Some(auth.origin.as_str()),
        (Some(_), None) => false,
        (None, _) => false,
    };
    if !safe && !public && (cross_site || foreign_origin) {
        tracing::warn!("cross-site change refused");
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": "cross_site",
                "message": "changes must come from Tablr itself",
            })),
        )
            .into_response();
    }
    next.run(request).await
}

/// The span for one request. Only the route pattern is recorded: the raw URI can
/// carry Guest data in its path or query string.
fn request_span(request: &Request) -> Span {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str);
    let request_id = request
        .headers()
        .get(REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    info_span!("request", method = %request.method(), route, request_id)
}

fn log_response<B>(response: &Response<B>, latency: Duration, _span: &Span) {
    tracing::info!(
        status = response.status().as_u16(),
        latency_ms = latency.as_millis() as u64,
        "response"
    );
}

#[derive(Serialize, ToSchema)]
struct Health {
    status: &'static str,
}

/// The server is up and its database answers.
#[utoipa::path(
    get,
    path = "/health",
    responses(
        (status = 200, description = "Serving", body = Health),
        (status = 503, description = "The database does not answer", body = Health),
    )
)]
async fn health(State(state): State<AppState>) -> (StatusCode, Json<Health>) {
    if state.db.is_reachable().await {
        (StatusCode::OK, Json(Health { status: "ok" }))
    } else {
        tracing::warn!("health check: database unreachable");
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(Health {
                status: "unavailable",
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        sync::{Arc, Mutex},
    };

    use axum::{body::Body, http::StatusCode};
    use http_body_util::BodyExt;
    use serde_json::Value;
    use tower::ServiceExt;
    use tracing_subscriber::{fmt::MakeWriter, layer::SubscriberExt};

    use super::*;

    /// A pool to a database that does not exist: every query fails fast.
    fn unreachable_db() -> AppState {
        let db = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_secs(1))
            .connect_lazy("postgres://nobody@127.0.0.1:1/none")
            .unwrap();
        AppState {
            db: Db::from_pool(db),
            public_url: "http://localhost:8000".into(),
            widget_dir: None,
            staff_dir: None,
            auth: None,
            accounts: None,
            turnstile: None,
        }
    }

    async fn get_json_with(state: AppState, uri: &str) -> (StatusCode, Value) {
        let response = app(state)
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get_json(uri: &str) -> (StatusCode, Value) {
        get_json_with(unreachable_db(), uri).await
    }

    #[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
    async fn health_answers_ok_when_the_database_answers(pool: sqlx::PgPool) {
        assert_eq!(
            get_json_with(
                AppState {
                    db: Db::from_pool(pool),
                    public_url: "http://localhost:8000".into(),
                    widget_dir: None,
                    staff_dir: None,
                    auth: None,
                    accounts: None,
                    turnstile: None,
                },
                "/health"
            )
            .await,
            (StatusCode::OK, serde_json::json!({ "status": "ok" }))
        );
    }

    #[tokio::test]
    async fn health_answers_503_when_the_database_is_down() {
        assert_eq!(
            get_json("/health").await,
            (
                StatusCode::SERVICE_UNAVAILABLE,
                serde_json::json!({ "status": "unavailable" })
            )
        );
    }

    #[tokio::test]
    async fn openapi_documents_health() {
        let (status, doc) = get_json("/openapi.json").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(doc["info"]["title"], "Tablr API");
        assert!(doc["paths"]["/health"]["get"].is_object());
    }

    #[tokio::test]
    async fn responses_carry_a_request_id() {
        let response = app(unreachable_db())
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(response.headers().contains_key(REQUEST_ID));
    }

    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for Captured {
        type Writer = Self;
        fn make_writer(&'a self) -> Self {
            self.clone()
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn request_logs_hold_no_guest_data() {
        let captured = Captured::default();
        let subscriber = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .json()
                .with_current_span(true)
                .with_writer(captured.clone()),
        );
        let _guard = tracing::subscriber::set_default(subscriber);

        for uri in [
            "/health?email=marie.dupont@example.com",
            "/guests/marie.dupont@example.com",
        ] {
            app(unreachable_db())
                .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
        }

        let logs = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
        assert!(logs.contains(r#""route":"/health""#), "{logs}");
        assert!(logs.contains(r#""status":503"#), "{logs}");
        assert!(logs.contains(r#""route":"unmatched""#), "{logs}");
        assert!(logs.contains(r#""status":404"#), "{logs}");
        assert!(!logs.contains("marie.dupont"), "{logs}");
    }
}
