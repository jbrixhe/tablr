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

/// A stand-in for the built Booking Widget.
fn widget_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("tablr-widget-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("tablr-booking.js"),
        "customElements.define('tablr-booking', class extends HTMLElement {});",
    )
    .unwrap();
    dir
}

struct World {
    app: Router,
    base: String,
    friday: String,
    id: String,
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
        public_url: "http://localhost:8000".into(),
        widget_dir: Some(widget_dir()),
        staff_dir: None,
        auth: None,
        accounts: None,
        turnstile: Some(turnstile),
    });
    World {
        app,
        base: format!("/api/public/restaurants/{id}"),
        friday: friday.to_string(),
        id: id.to_string(),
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

impl World {
    async fn get(
        &self,
        uri: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, axum::http::HeaderMap, String) {
        let mut request = Request::get(uri);
        for (k, v) in headers {
            request = request.header(*k, *v);
        }
        let response = self
            .app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_booking_link_opens_the_widget_already_filled_in(pool: PgPool) {
    let w = world(pool).await;
    let info = w.send("GET", "", None, &[]).await;
    let link = info.body["booking_link"].as_str().unwrap().to_owned();
    assert_eq!(link, format!("http://localhost:8000/book/{}", w.id));

    let uri = format!("/book/{}?date={}&party=4&lang=en", w.id, w.friday);
    let (status, headers, page) = w.get(&uri, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        page.contains(&format!(
            r#"<tablr-booking restaurant="{}" lang="en" date="{}" party="4"></tablr-booking>"#,
            w.id, w.friday
        )),
        "{page}"
    );
    assert!(page.contains(r#"<html lang="en">"#));
    assert!(page.contains("<title>Restaurant Démo</title>"));
    assert_eq!(headers["referrer-policy"], "no-referrer");

    // A language the Restaurant does not offer falls back to its first.
    let (_, _, page) = w.get(&format!("/book/{}?lang=xx", w.id), &[]).await;
    assert!(page.contains(r#"lang="fr""#));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_booking_link_cannot_inject_markup(pool: PgPool) {
    let w = world(pool).await;
    let uri = format!(
        "/book/{}?party=%22%3E%3Cscript%3Ealert(1)%3C/script%3E",
        w.id
    );
    let (status, _, page) = w.get(&uri, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!page.contains("<script>alert"), "{page}");
    assert!(page.contains(r#"party="&quot;&gt;&lt;script&gt;alert(1)&lt;/script&gt;""#));

    let (status, _, _) = w.get(&format!("/book/{}", uuid::Uuid::nil()), &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn any_site_may_load_the_widget_script(pool: PgPool) {
    let w = world(pool).await;
    let (status, headers, body) = w
        .get(
            "/widget/tablr-booking.js",
            &[("origin", "https://chezmarie.be")],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("tablr-booking"));
    assert_eq!(headers["access-control-allow-origin"], "*");
    assert_eq!(headers["cache-control"], "public, max-age=300");
    assert!(
        headers["content-type"]
            .to_str()
            .unwrap()
            .contains("javascript")
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_restaurant_website_gets_its_schema_org_data(pool: PgPool) {
    let w = world(pool).await;
    let (status, headers, body) = w
        .get(
            &format!("/api/public/restaurants/{}/schema.org?lang=en", w.id),
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/ld+json");
    let doc: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(doc["@type"], "Restaurant");
    assert_eq!(doc["name"], "Restaurant Démo");
    assert!(doc["openingHoursSpecification"].as_array().unwrap().len() >= 6);
    assert_eq!(
        doc["potentialAction"]["target"][0]["urlTemplate"],
        format!(
            "http://localhost:8000/book/{}?date={{date}}&party={{party}}&lang=en",
            w.id
        )
    );
}

/// Another Restaurant, with its Profile.
async fn another(db: &Db, name: &str, profile: tablr_restaurants::profile::Profile) {
    use tablr_platform::actor::Privileged;
    use tablr_restaurants::{
        layout::{NewRestaurant, create_restaurant},
        profile::set_profile,
    };
    let agency = tablr_server::admin::agency(db, None, "agence@tablr.test", "Agence")
        .await
        .unwrap();
    let r = create_restaurant(
        db,
        &Privileged::Agency { person: agency },
        NewRestaurant {
            name: name.into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap();
    let actor = Actor {
        restaurant: r.id,
        who: Who::Agency { person: agency },
        confirmed: true,
    };
    set_profile(db, &actor, profile).await.unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_ai_assistant_finds_restaurants_in_the_directory(pool: PgPool) {
    use tablr_restaurants::profile::{Address, Location, Profile};
    let db = Db::from_pool(pool.clone());
    let place = |city: &str, latitude, longitude| {
        (
            Some(Address {
                street: "Rue 1".into(),
                postcode: "4000".into(),
                city: city.into(),
                country: "BE".into(),
            }),
            Some(Location {
                latitude,
                longitude,
            }),
        )
    };
    let (address, location) = place("Liège", 50.6326, 5.5797);
    another(
        &db,
        "Chez Marie",
        Profile {
            cuisines: vec!["french".into()],
            price_range: Some(3),
            address,
            location,
            ..Profile::default()
        },
    )
    .await;
    let (address, location) = place("Ixelles", 50.8275, 4.3725);
    another(
        &db,
        "Brasserie Ça Va",
        Profile {
            cuisines: vec!["belgian".into()],
            features: vec!["terrace".into()],
            price_range: Some(2),
            address,
            location,
            ..Profile::default()
        },
    )
    .await;
    let (address, location) = place("Ixelles", 50.83, 4.37);
    another(
        &db,
        "Le Secret",
        Profile {
            listed: false,
            address,
            location,
            ..Profile::default()
        },
    )
    .await;
    let w = world(pool).await;
    let find = |q: &'static str| {
        let app = w.app.clone();
        async move {
            let response = app
                .oneshot(
                    Request::get(format!("/api/public/directory?{q}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            (status, body)
        }
    };
    let names = |body: &Value| -> Vec<String> {
        body.as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_owned())
            .collect()
    };

    // The demo Restaurant stays out of the Directory.
    assert!(names(&find("name=demo").await.1).is_empty());
    let (status, cava) = find("name=ca%20va&lang=fr").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(names(&cava), ["Brasserie Ça Va"]);
    let cava = &cava[0];
    assert_eq!(
        cava["cuisines"][0],
        json!({ "key": "belgian", "label": "Belge" })
    );
    assert_eq!(cava["address"]["city"], "Ixelles");
    let id = cava["id"].as_str().unwrap();
    assert_eq!(
        cava["booking_link"],
        format!("http://localhost:8000/book/{id}")
    );
    assert_eq!(
        cava["api"],
        format!("http://localhost:8000/api/public/restaurants/{id}")
    );

    assert_eq!(names(&find("city=liege").await.1), ["Chez Marie"]);
    assert_eq!(
        names(&find("city=IXELLES").await.1),
        ["Brasserie Ça Va"],
        "Le Secret opted out"
    );
    assert_eq!(names(&find("name=secret").await.1), Vec::<String>::new());
    assert_eq!(
        names(&find("cuisine=belgian&features=terrace").await.1),
        ["Brasserie Ça Va"]
    );
    assert!(names(&find("features=terrace,garden").await.1).is_empty());
    assert_eq!(names(&find("price_at_most=2").await.1), ["Brasserie Ça Va"]);

    // From the Grand-Place: the demo is close, Liège is not.
    let (_, near) = find("near=50.8467,4.3525").await;
    assert_eq!(names(&near), ["Brasserie Ça Va"]);
    assert!(near[0]["distance_km"].as_f64().unwrap() < 5.0);
    assert_eq!(
        names(&find("near=50.8467,4.3525&within_km=120").await.1),
        ["Brasserie Ça Va", "Chez Marie"]
    );

    assert_eq!(find("near=here").await.0, StatusCode::BAD_REQUEST);
    assert_eq!(find("price_at_most=9").await.0, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn ai_assistants_find_a_guide_to_the_public_api(pool: PgPool) {
    let w = world(pool).await;
    let get = |uri: String| {
        let app = w.app.clone();
        async move {
            let response = app
                .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = response.status();
            let headers = response.headers().clone();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
        }
    };

    let (status, headers, guide) = get("/llms.txt".into()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/markdown")
    );
    assert!(guide.contains("GET http://localhost:8000/api/public/directory"));
    assert!(!guide.contains("{base}"));

    let (status, headers, doc) = get("/api/public/openapi.json".into()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let doc: Value = serde_json::from_str(&doc).unwrap();
    let paths: Vec<&String> = doc["paths"].as_object().unwrap().keys().collect();
    assert!(
        paths.iter().all(|p| p.starts_with("/api/public/")),
        "{paths:?}"
    );
    // Every endpoint the guide sends assistants to is in the public API.
    for path in [
        "/api/public/directory",
        "/api/public/restaurants/{restaurant}",
        "/api/public/restaurants/{restaurant}/availability",
        "/api/public/restaurants/{restaurant}/bookings",
    ] {
        assert!(paths.iter().any(|p| *p == path), "{path} missing");
    }
    for step in [
        "{api}/availability?date=",
        "POST {api}/bookings",
        "`GET {api}`",
    ] {
        assert!(guide.contains(step), "the guide no longer says {step}");
    }

    // A Restaurant's website points assistants at the API and the guide.
    let (_, _, schema) = get(format!("/api/public/restaurants/{}/schema.org", w.id)).await;
    let schema: Value = serde_json::from_str(&schema).unwrap();
    let api = &schema["potentialAction"]["target"][1];
    assert_eq!(
        api["urlTemplate"],
        format!(
            "http://localhost:8000/api/public/restaurants/{}/bookings",
            w.id
        )
    );
    assert_eq!(api["httpMethod"], "POST");
    assert_eq!(api["url"], "http://localhost:8000/llms.txt");
}
