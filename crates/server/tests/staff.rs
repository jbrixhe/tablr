//! The Staff API over HTTP, as the front-desk tablet (a Paired Device) uses
//! it during service.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use jiff::{Timestamp, ToSpan, civil::Weekday, tz::TimeZone};
use serde_json::{Value, json};
use sqlx::PgPool;
use tablr_platform::{
    actor::{Actor, Who},
    db::Db,
};
use tablr_restaurants::schedule::seatings_on;
use tablr_server::{
    http::{AppState, app},
    seed::{Seeded, seed},
};
use tower::ServiceExt;

struct Tablet {
    app: Router,
    cookie: String,
    base: String,
    friday: String,
}

impl Tablet {
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call_as(
            method,
            &format!("{}{path}", self.base),
            body,
            Some(&self.cookie),
        )
        .await
    }

    async fn call_as(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
        cookie: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let response = self.app.clone().oneshot(req).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
}

/// The seeded Restaurant's tablet, paired by the Agency.
async fn tablet(pool: PgPool) -> Tablet {
    let db = Db::from_pool(pool);
    let (Seeded::Created(id) | Seeded::AlreadyThere(id)) = seed(&db).await.unwrap();
    let agency = tablr_server::admin::agency(&db, None, "agence@tablr.test", "Agence")
        .await
        .unwrap();
    let actor = Actor {
        restaurant: id,
        who: Who::Agency { person: agency },
        confirmed: true,
    };
    let code = tablr_identity::devices::start_pairing(&db, &actor, "Accueil", Timestamp::now())
        .await
        .unwrap();
    // The first Friday a week or more ahead that the Restaurant is open.
    let mut friday = Timestamp::now()
        .to_zoned_datetime(TimeZone::get("Europe/Brussels").unwrap())
        .date()
        + 7.days();
    while friday.weekday() != Weekday::Friday
        || seatings_on(&db, &actor, friday).await.unwrap().is_empty()
    {
        friday = friday.tomorrow().unwrap();
    }
    let app = app(AppState {
        db,
        public_url: "http://localhost:8000".into(),
        widget_dir: None,
        staff_dir: None,
        auth: None,
        accounts: None,
        turnstile: None,
    });
    let response = app
        .clone()
        .oneshot(
            Request::post("/auth/pair")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "code": code.code }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    Tablet {
        app,
        cookie,
        base: format!("/api/restaurants/{id}"),
        friday: friday.to_string(),
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_tablet_runs_a_service(pool: PgPool) {
    let t = tablet(pool).await;
    let day_path = format!("/day?date={}", t.friday);

    let (status, empty) = t.call("GET", &day_path, None).await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert!(!empty["seatings"].as_array().unwrap().is_empty());
    assert!(!empty["tables"].as_array().unwrap().is_empty());
    assert_eq!(empty["bookings"], json!([]));
    let dinner = empty["seatings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"]["en"] == "Dinner")
        .unwrap()
        .clone();
    let starts = dinner["starts"].as_str().unwrap().to_owned();

    // By phone.
    let (status, phoned) = t
        .call(
            "POST",
            "/bookings",
            Some(
                json!({ "date": t.friday, "arrival": "20:00", "party_size": 2,
                "name": "Jan Peeters", "phone": "0476 11 22 33", "note": "Fenêtre" }),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{phoned}");
    assert_eq!(phoned["status"], "confirmed");
    assert_eq!(phoned["name"], "Jan Peeters");
    assert_eq!(phoned["phone"], "+32476112233");
    assert_eq!(phoned["channel"], "staff");
    assert_eq!(phoned["seating_starts"], starts);
    assert_eq!(phoned["tables"].as_array().unwrap().len(), 1);

    // A walk-in who gives nothing.
    let (status, walk_in) = t
        .call(
            "POST",
            "/bookings",
            Some(json!({ "date": t.friday, "arrival": "20:07", "party_size": 2 })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{walk_in}");
    assert_eq!(walk_in["name"], Value::Null);
    // A phone number without a name is refused.
    let (status, _) = t
        .call(
            "POST",
            "/bookings",
            Some(
                json!({ "date": t.friday, "arrival": "20:00", "party_size": 2,
                "phone": "0476 11 22 33" }),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Move Jan to a free Table that seats two.
    let (_, now) = t.call("GET", &day_path, None).await;
    let held: Vec<&Value> = now["bookings"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|b| b["tables"].as_array().unwrap())
        .collect();
    let free = now["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tb| tb["max"].as_i64().unwrap() >= 2 && !held.contains(&&tb["id"]))
        .unwrap()["id"]
        .clone();
    let jan = format!("/bookings/{}", phoned["id"].as_str().unwrap());
    let (status, moved) = t
        .call(
            "PUT",
            &format!("{jan}/tables"),
            Some(json!({ "tables": [free] })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["tables"], json!([free]));
    // Onto the walk-in's Table: taken.
    let (status, taken) = t
        .call(
            "PUT",
            &format!("{jan}/tables"),
            Some(json!({ "tables": walk_in["tables"] })),
        )
        .await;
    assert_eq!(
        (status, taken["error"].clone()),
        (StatusCode::CONFLICT, json!("full"))
    );

    // Later the same evening, a later arrival.
    let (status, changed) = t
        .call("PATCH", &jan, Some(json!({ "arrival": "20:30" })))
        .await;
    assert_eq!(
        (status, changed["arrival"].clone()),
        (StatusCode::OK, json!("20:30"))
    );

    // Arrived only once the Seating has started; nothing to decline.
    let (status, _) = t
        .call(
            "PUT",
            &format!("{jan}/outcome"),
            Some(json!({ "outcome": "arrived" })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = t.call("POST", &format!("{jan}/decline"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, cancelled) = t.call("POST", &format!("{jan}/cancel"), None).await;
    assert_eq!(
        (status, cancelled["status"].clone()),
        (StatusCode::OK, json!("cancelled"))
    );

    // Closing the Seating cancels what is left: the walk-in.
    let (status, closed) = t
        .call(
            "POST",
            "/seatings/cancel",
            Some(json!({ "date": t.friday, "starts": starts })),
        )
        .await;
    assert_eq!(
        (status, closed["cancelled"].clone()),
        (StatusCode::OK, json!(1))
    );
    let (_, after) = t.call("GET", &day_path, None).await;
    let statuses: Vec<&Value> = after["bookings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| &b["status"])
        .collect();
    assert_eq!(statuses, [&json!("cancelled"), &json!("cancelled")]);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn only_the_restaurants_own_people_and_devices_see_its_day(pool: PgPool) {
    let t = tablet(pool.clone()).await;
    let uri = format!("{}/day?date={}", t.base, t.friday);
    let (status, _) = t.call_as("GET", &uri, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // The tablet in another Restaurant.
    let other = format!(
        "/api/restaurants/{}/day?date={}",
        uuid::Uuid::now_v7(),
        t.friday
    );
    let (status, _) = t.call_as("GET", &other, None, Some(&t.cookie)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // A booking id from nowhere.
    let (status, _) = t
        .call(
            "POST",
            &format!("/bookings/{}/cancel", uuid::Uuid::now_v7()),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Every endpoint of a Restaurant, as the OpenAPI document lists them: none
/// answers without a login, and none lets the tablet into another Restaurant.
#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn every_restaurant_endpoint_is_closed_to_strangers(pool: PgPool) {
    let t = tablet(pool).await;
    let (_, doc) = t.call_as("GET", "/openapi.json", None, None).await;
    let paths = doc["paths"].as_object().unwrap();
    let mut checked = 0;
    for (path, operations) in paths {
        let Some(rest) = path.strip_prefix("/api/restaurants/{restaurant}") else {
            continue;
        };
        for method in operations.as_object().unwrap().keys() {
            let method = method.to_uppercase();
            // Any other path parameter gets an id that exists nowhere.
            let rest: String = rest
                .split('/')
                .map(|part| {
                    if part.starts_with('{') {
                        uuid::Uuid::now_v7().to_string()
                    } else {
                        part.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("/");
            let mine = format!("{}{rest}?date={}", t.base, t.friday);
            let (status, _) = t.call_as(&method, &mine, Some(json!({})), None).await;
            assert_eq!(
                status,
                StatusCode::UNAUTHORIZED,
                "{method} {path} without a login"
            );
            let theirs = format!(
                "/api/restaurants/{}{rest}?date={}",
                uuid::Uuid::now_v7(),
                t.friday
            );
            let (status, _) = t
                .call_as(&method, &theirs, Some(json!({})), Some(&t.cookie))
                .await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "{method} {path} in another Restaurant"
            );
            checked += 1;
        }
    }
    assert!(checked >= 15, "only {checked} endpoints checked");
}

/// The Staff app at `/`: its files, its index.html for its own paths, and
/// never for the API's.
#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_server_hosts_the_staff_app(pool: PgPool) {
    let dir = std::env::temp_dir().join(format!("tablr-staff-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("index.html"), "<!doctype html><div id=root></div>").unwrap();
    std::fs::write(dir.join("assets/index-abc.js"), "console.log(1)").unwrap();
    let app = app(AppState {
        db: Db::from_pool(pool),
        public_url: "http://localhost:8000".into(),
        widget_dir: None,
        staff_dir: Some(dir),
        auth: None,
        accounts: None,
        turnstile: None,
    });
    let get = |uri: &'static str| {
        let app = app.clone();
        async move {
            let r = app
                .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = r.status();
            let kind = r.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .to_owned();
            let body = r.into_body().collect().await.unwrap().to_bytes();
            (status, kind, String::from_utf8(body.to_vec()).unwrap())
        }
    };
    let (status, kind, body) = get("/").await;
    assert_eq!(
        (status, kind.starts_with("text/html")),
        (StatusCode::OK, true)
    );
    assert!(body.contains("id=root"));
    let (status, _, body) = get("/day?date=2027-01-15").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("id=root"));
    let (status, kind, _) = get("/assets/index-abc.js").await;
    assert_eq!(
        (status, kind.contains("javascript")),
        (StatusCode::OK, true)
    );
    let (status, kind, _) = get("/api/no-such-thing").await;
    assert_eq!(
        (status, kind.as_str()),
        (StatusCode::NOT_FOUND, "application/json")
    );
    let (status, _, _) = get("/health").await;
    assert_ne!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_tablet_finds_a_guest_and_keeps_a_note(pool: PgPool) {
    let t = tablet(pool).await;
    let (status, _) = t
        .call(
            "POST",
            "/bookings",
            Some(
                json!({ "date": t.friday, "arrival": "20:00", "party_size": 2,
                "name": "Jan Peeters", "phone": "0476 11 22 33" }),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, found) = t.call("GET", "/guests?q=0476%2011", None).await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found.as_array().unwrap().len(), 1);
    let id = found[0]["id"].as_str().unwrap().to_owned();

    let (status, record) = t
        .call(
            "PATCH",
            &format!("/guests/{id}"),
            Some(json!({ "name": "Jan Peeters", "phone": "0476 11 22 33",
                "note": "Préfère la terrasse" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["guest"]["note"], "Préfère la terrasse");
    assert_eq!(record["history"][0]["arrival"], "20:00");
    assert_eq!(record["history"][0]["status"], "confirmed");

    let (_, day) = t
        .call("GET", &format!("/day?date={}", t.friday), None)
        .await;
    let guest = &day["bookings"][0]["guest"];
    assert_eq!(guest["note"], "Préfère la terrasse");
    assert_eq!(
        (guest["visits"].clone(), guest["no_shows"].clone()),
        (json!(0), json!(0))
    );

    let (status, refused) = t
        .call(
            "PATCH",
            &format!("/guests/{id}"),
            Some(json!({ "name": " " })),
        )
        .await;
    assert_eq!(
        (status, refused["error"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("invalid"))
    );

    // Deleting a Guest is a Manager's Sensitive Action, never the tablet's.
    let (status, refused) = t.call("DELETE", &format!("/guests/{id}"), None).await;
    assert_eq!(
        (status, refused["error"].clone()),
        (StatusCode::FORBIDDEN, json!("forbidden"))
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_tablet_closes_a_seating_once_its_bookings_are_cancelled(pool: PgPool) {
    let t = tablet(pool).await;
    let (_, day) = t
        .call("GET", &format!("/day?date={}", t.friday), None)
        .await;
    let seatings = day["seatings"].as_array().unwrap().len();
    let dinner = day["seatings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"]["en"] == "Dinner")
        .unwrap()["starts"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, _) = t
        .call(
            "POST",
            "/bookings",
            Some(json!({ "date": t.friday, "arrival": "20:00", "party_size": 2 })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let close = json!({ "date": t.friday, "starts": dinner, "note": "Privatisation" });
    let (status, refused) = t.call("POST", "/seatings/close", Some(close.clone())).await;
    assert_eq!(
        (status, refused["error"].clone()),
        (StatusCode::CONFLICT, json!("affects_bookings"))
    );
    t.call(
        "POST",
        "/seatings/cancel",
        Some(json!({ "date": t.friday, "starts": dinner })),
    )
    .await;
    let (status, closed) = t.call("POST", "/seatings/close", Some(close)).await;
    assert_eq!(status, StatusCode::CREATED, "{closed}");
    let (_, day) = t
        .call("GET", &format!("/day?date={}", t.friday), None)
        .await;
    assert_eq!(day["seatings"].as_array().unwrap().len(), seatings - 1);

    let (_, listed) = t.call("GET", "/closures", None).await;
    let closure = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["first"] == t.friday.as_str())
        .unwrap();
    assert_eq!(closure["note"], "Privatisation");
    assert_eq!(closure["seatings"].as_array().unwrap().len(), seatings - 1);

    let id = closure["id"].as_str().unwrap();
    let (status, _) = t.call("DELETE", &format!("/closures/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, day) = t
        .call("GET", &format!("/day?date={}", t.friday), None)
        .await;
    assert_eq!(day["seatings"].as_array().unwrap().len(), seatings);

    // A week's holiday, from the tablet too.
    let (status, _) = t
        .call(
            "POST",
            "/closures",
            Some(json!({ "first": "2027-08-01", "last": "2027-08-07", "note": "Congés" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, day) = t.call("GET", "/day?date=2027-08-04", None).await;
    assert_eq!(day["seatings"], json!([]));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_tablet_reads_the_rules_and_schedule_but_cannot_change_them(pool: PgPool) {
    let t = tablet(pool).await;
    let (status, rules) = t.call("GET", "/rules", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, refused) = t.call("PUT", "/rules", Some(rules)).await;
    assert_eq!(
        (status, refused["error"].clone()),
        (StatusCode::FORBIDDEN, json!("forbidden"))
    );
    let (status, week) = t.call("GET", "/schedule", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(week["days"].as_array().unwrap().len(), 7);
    let (status, _) = t.call("PUT", "/schedule/1", Some(json!([]))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_tablet_reads_the_layout_and_profile_but_cannot_change_them(pool: PgPool) {
    let t = tablet(pool).await;
    let (status, layout) = t.call("GET", "/layout", None).await;
    assert_eq!(status, StatusCode::OK);
    let table = layout["tables"][0]["id"].as_str().unwrap().to_owned();
    let (status, _) = t
        .call(
            "PATCH",
            &format!("/tables/{table}"),
            Some(json!({ "min": 1, "max": 9 })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = t.call("DELETE", &format!("/tables/{table}"), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, view) = t.call("GET", "/profile", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = t
        .call("PUT", "/profile", Some(view["profile"].clone()))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_tablet_sees_which_emails_go_out_but_cannot_change_them(pool: PgPool) {
    let t = tablet(pool).await;
    let (status, now) = t.call("GET", "/emails", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = t.call("PUT", "/emails", Some(now)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for path in ["/members", "/devices", "/audit-log"] {
        let (status, _) = t.call("GET", path, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
}
