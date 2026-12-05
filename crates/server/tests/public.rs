//! The public booking API over HTTP: what the Booking Widget, Booking Links
//! and AI Assistants call.

use std::sync::{Arc, Mutex};

use axum::{
    Form, Json, Router,
    body::Body,
    http::{Request, StatusCode, header},
    routing::post,
};
use http_body_util::BodyExt;
use jiff::{Timestamp, ToSpan, civil::Weekday, tz::TimeZone};
use serde_json::{Value, json};
use sqlx::PgPool;
use tablr_identity::turnstile::Turnstile;
use tablr_platform::{
    actor::{Actor, Who},
    db::Db,
};
use tablr_restaurants::schedule::seatings_on;
use tablr_server::{
    http::{AppState, app},
    public::BotCheck,
    seed::{Seeded, seed},
};
use tower::ServiceExt;

/// A stand-in for Cloudflare's siteverify: the token `human` passes, once.
async fn fake_turnstile() -> String {
    let used = Arc::new(Mutex::new(Vec::<String>::new()));
    let app = Router::new().route(
        "/siteverify",
        post(
            move |Form(f): Form<std::collections::HashMap<String, String>>| {
                let used = used.clone();
                async move {
                    assert_eq!(f["secret"], "test-secret");
                    let token = f["response"].clone();
                    let mut used = used.lock().unwrap();
                    let success = token == "human" && !used.contains(&token);
                    used.push(token);
                    Json(json!({ "success": success, "error-codes": [] }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/siteverify", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

struct World {
    app: Router,
    base: String,
    friday: String,
}

async fn world(pool: PgPool) -> World {
    let db = Db::from_pool(pool);
    let (Seeded::Created(id) | Seeded::AlreadyThere(id)) = seed(&db).await.unwrap();
    // The first Friday a week or more ahead that the Restaurant is open (the
    // seed closes some holidays).
    let public = Actor {
        restaurant: id,
        who: Who::Public,
        confirmed: false,
    };
    let mut friday = Timestamp::now()
        .to_zoned_datetime(TimeZone::get("Europe/Brussels").unwrap())
        .date()
        + 7.days();
    while friday.weekday() != Weekday::Friday
        || seatings_on(&db, &public, friday).await.unwrap().is_empty()
    {
        friday = friday.tomorrow().unwrap();
    }
    let turnstile = BotCheck {
        site_key: "site-key".into(),
        verifier: Turnstile::new(&fake_turnstile().await, "test-secret").unwrap(),
    };
    let app = app(AppState {
        db,
        auth: None,
        accounts: None,
        turnstile: Some(turnstile),
    });
    World {
        app,
        base: format!("/api/public/restaurants/{id}"),
        friday: friday.to_string(),
    }
}

struct Reply {
    status: StatusCode,
    body: Value,
    headers: axum::http::HeaderMap,
}

impl World {
    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Reply {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base));
        for (k, v) in headers {
            request = request.header(*k, *v);
        }
        let body = match body {
            Some(b) => {
                request = request.header(header::CONTENT_TYPE, "application/json");
                Body::from(b.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        Reply {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            headers,
        }
    }

    fn booking(&self, turnstile: Option<&str>) -> Value {
        json!({
            "date": self.friday, "arrival": "19:30", "party_size": 2,
            "name": "Marie Dubois", "email": "marie@example.be", "phone": "0475 12 34 56",
            "language": "fr", "turnstile": turnstile,
        })
    }
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guest_sees_the_restaurant_and_its_free_times(pool: PgPool) {
    let w = world(pool).await;
    let info = w.send("GET", "", None, &[]).await;
    assert_eq!(info.status, StatusCode::OK);
    assert_eq!(info.body["turnstile_site_key"], "site-key");
    assert!(info.body["areas"].as_array().unwrap().len() >= 2);

    let day = w
        .send(
            "GET",
            &format!("/availability?date={}&party_size=2", w.friday),
            None,
            &[],
        )
        .await;
    assert_eq!(day.status, StatusCode::OK, "{:?}", day.body);
    let times: Vec<&str> = day
        .body
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| {
            s["arrival_times"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t.as_str().unwrap())
        })
        .collect();
    assert!(times.contains(&"19:30"), "{times:?}");
    assert!(
        day.body
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["offer"] == "book")
    );

    let big = w
        .send(
            "GET",
            &format!("/availability?date={}&party_size=99", w.friday),
            None,
            &[],
        )
        .await;
    assert_eq!(big.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(big.body["error"], "call_the_restaurant");

    let nowhere = Router::clone(&w.app)
        .oneshot(
            Request::get(format!("/api/public/restaurants/{}", uuid::Uuid::nil()))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(nowhere.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_widget_books_then_the_guest_changes_and_cancels(pool: PgPool) {
    let w = world(pool).await;
    let booked = w
        .send("POST", "/bookings", Some(w.booking(Some("human"))), &[])
        .await;
    assert_eq!(booked.status, StatusCode::CREATED, "{:?}", booked.body);
    assert_eq!(booked.body["booking"]["status"], "confirmed");
    assert_eq!(booked.body["booking"]["arrival"], "19:30");
    let token = booked.body["manage_token"].as_str().unwrap().to_owned();
    let auth = bearer(&token);

    let mine = w
        .send("GET", "/my-booking", None, &[("authorization", &auth)])
        .await;
    assert_eq!(mine.body["party_size"], 2);

    let changed = w
        .send(
            "PATCH",
            "/my-booking",
            Some(json!({ "arrival": "20:00", "party_size": 3 })),
            &[("authorization", &auth)],
        )
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.body);
    assert_eq!(changed.body["arrival"], "20:00");
    assert_eq!(changed.body["party_size"], 3);

    let cancelled = w
        .send("DELETE", "/my-booking", None, &[("authorization", &auth)])
        .await;
    assert_eq!(cancelled.body["status"], "cancelled");

    // A made-up token, or none, opens nothing.
    for headers in [&[("authorization", "Bearer guessed")][..], &[][..]] {
        assert_eq!(
            w.send("GET", "/my-booking", None, headers).await.status,
            StatusCode::NOT_FOUND
        );
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn without_the_bot_check_a_booking_waits_for_the_guests_email(pool: PgPool) {
    let w = world(pool).await;
    // An AI Assistant: no Turnstile token.
    let booked = w
        .send("POST", "/bookings", Some(w.booking(None)), &[])
        .await;
    assert_eq!(booked.status, StatusCode::CREATED, "{:?}", booked.body);
    assert_eq!(booked.body["booking"]["status"], "unverified");
    assert!(booked.body["booking"]["expires_at"].is_string());
    assert_eq!(
        booked.body["manage_token"],
        Value::Null,
        "the Guest gets it by email"
    );

    // A failed or reused bot check is refused, not downgraded.
    let other = json!({ "email": "jan@example.be", "phone": "0486 00 00 01" });
    let mut robot = w.booking(Some("robot"));
    robot
        .as_object_mut()
        .unwrap()
        .extend(other.as_object().unwrap().clone());
    let refused = w.send("POST", "/bookings", Some(robot), &[]).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.body["error"], "bot_check_failed");
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn any_site_may_call_the_public_api(pool: PgPool) {
    let w = world(pool).await;
    // A browser's preflight from a Restaurant's own website.
    let preflight = w
        .send(
            "OPTIONS",
            "/bookings",
            None,
            &[
                ("origin", "https://chezmarie.be"),
                ("access-control-request-method", "POST"),
                ("access-control-request-headers", "content-type"),
            ],
        )
        .await;
    assert!(preflight.status.is_success(), "{}", preflight.status);
    assert_eq!(preflight.headers["access-control-allow-origin"], "*");

    // Not refused as cross-site: the public API uses no cookies.
    let booked = w
        .send(
            "POST",
            "/bookings",
            Some(w.booking(Some("human"))),
            &[
                ("origin", "https://chezmarie.be"),
                ("sec-fetch-site", "cross-site"),
            ],
        )
        .await;
    assert_eq!(booked.status, StatusCode::CREATED, "{:?}", booked.body);
    assert_eq!(booked.headers["access-control-allow-origin"], "*");
}
