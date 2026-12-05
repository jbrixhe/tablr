//! Logging in through the identity server, end to end against a fake one.

mod fake_oidc;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use fake_oidc::{CLIENT_ID, Fake, Identity, REDIRECT};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use tablr_identity::{
    audit::audit_log,
    login::{Oidc, OidcConfig},
    memberships::{Invitation, invite},
};
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, RestaurantId, Role, Who},
    db::Db,
};
use tablr_restaurants::layout::{NewRestaurant, create_restaurant};
use tablr_server::{
    auth::{Auth, COOKIE},
    http::{AppState, app},
};
use tower::ServiceExt;

struct World {
    app: Router,
    fake: Fake,
    db: Db,
    pool: PgPool,
    restaurant: RestaurantId,
    agency: PersonId,
}

async fn world(pool: PgPool) -> World {
    let db = Db::from_pool(pool.clone());
    let fake = fake_oidc::start().await;
    let agency = PersonId::new();
    sqlx::query(
        "INSERT INTO people (id, email, name, agency) VALUES ($1, 'agency@tablr.test', 'Agence', true)",
    )
    .bind(agency)
    .execute(&pool)
    .await
    .unwrap();
    let restaurant = create_restaurant(
        &db,
        &Privileged::Agency { person: agency },
        NewRestaurant {
            name: "Chez Marie".into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap()
    .id;
    invite(
        &db,
        &Actor {
            restaurant,
            who: Who::Agency { person: agency },
            confirmed: true,
        },
        Invitation {
            email: "marie@chezmarie.be".into(),
            name: "Marie".into(),
            language: "fr".into(),
            role: Role::Manager,
        },
    )
    .await
    .unwrap();
    let auth = Auth {
        oidc: Oidc::new(OidcConfig {
            issuer: fake.issuer.clone(),
            client_id: CLIENT_ID.into(),
            redirect_url: REDIRECT.into(),
        })
        .unwrap(),
        secure_cookies: false,
        origin: "http://localhost:8000".into(),
    };
    World {
        app: app(AppState {
            db: db.clone(),
            public_url: "http://localhost:8000".into(),
            widget_dir: None,
            staff_dir: None,
            auth: Some(auth),
            accounts: None,
            turnstile: None,
        }),
        fake,
        db,
        pool,
        restaurant,
        agency,
    }
}

#[derive(Debug)]
struct Reply {
    status: StatusCode,
    location: Option<String>,
    cookie: Option<String>,
    body: Value,
}

impl World {
    async fn call(&self, method: &str, uri: &str, cookie: Option<&str>) -> Reply {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(c) = cookie {
            request = request.header(header::COOKIE, format!("{COOKIE}={c}"));
        }
        let response = self
            .app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let header = |name| {
            response
                .headers()
                .get(name)
                .map(|v: &axum::http::HeaderValue| v.to_str().unwrap().to_owned())
        };
        let location = header(header::LOCATION);
        let cookie = header(header::SET_COOKIE);
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        Reply {
            status,
            location,
            cookie,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// Sends JSON with the session cookie and optional extra headers.
    async fn send(
        &self,
        method: &str,
        uri: &str,
        cookie: Option<&str>,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Reply {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(c) = cookie {
            request = request.header(header::COOKIE, c);
        }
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
        let cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .map(|v| v.to_str().unwrap().to_owned());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        Reply {
            status,
            location: None,
            cookie,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// Follows a Tablr redirect through the fake identity server and back:
    /// returns Tablr's answer to the callback.
    async fn through_identity_server(&self, to_identity_server: &str) -> Reply {
        let http = openidconnect::reqwest::ClientBuilder::new()
            .redirect(openidconnect::reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let back = http.get(to_identity_server).send().await.unwrap();
        assert_eq!(back.status(), 303, "{:?}", back.text().await);
        let callback = back.headers()["location"].to_str().unwrap().to_owned();
        let path = callback.strip_prefix("http://localhost:8000").unwrap();
        self.call("GET", path, None).await
    }

    /// Logs `who` in; returns the session cookie's value, or Tablr's refusal.
    async fn log_in(&self, who: Identity) -> Result<String, Reply> {
        self.fake.next_login(who);
        let start = self
            .call("GET", "/auth/login?return_to=/home&lang=fr", None)
            .await;
        assert_eq!(start.status, StatusCode::SEE_OTHER, "{:?}", start.body);
        let reply = self.through_identity_server(&start.location.unwrap()).await;
        if reply.status != StatusCode::SEE_OTHER {
            return Err(reply);
        }
        assert_eq!(reply.location.as_deref(), Some("/home"));
        let set = reply.cookie.unwrap();
        assert!(
            set.contains("HttpOnly") && set.contains("SameSite=Lax"),
            "{set}"
        );
        let value = set
            .strip_prefix(&format!("{COOKIE}="))
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        Ok(value.to_owned())
    }
}

fn marie() -> Identity {
    Identity::new("rauthy-marie", "marie@chezmarie.be")
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_invited_manager_logs_in_and_sees_their_restaurant(pool: PgPool) {
    let w = world(pool.clone()).await;
    let cookie = w.log_in(marie()).await.unwrap();
    assert_eq!(w.fake.seen().ui_locales.as_deref(), Some("fr"));

    let me = w.call("GET", "/api/me", Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["name"], "Marie");
    assert_eq!(me.body["agency"], false);
    assert_eq!(me.body["recently_confirmed"], true);
    assert_eq!(me.body["restaurants"][0]["name"], "Chez Marie");
    assert_eq!(me.body["restaurants"][0]["role"], "manager");

    // Linked to Rauthy's id, joined, and logged in the Audit Log.
    let rauthy: Option<String> =
        sqlx::query_scalar("SELECT rauthy_id FROM people WHERE email = 'marie@chezmarie.be'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rauthy.as_deref(), Some("rauthy-marie"));
    let agency = Actor {
        restaurant: w.restaurant,
        who: Who::Agency { person: w.agency },
        confirmed: true,
    };
    let log = audit_log(&w.db, &agency, None, 10).await.unwrap();
    assert_eq!(log[0].action, "session.logged_in");

    // Next time Rauthy's id is enough, even with another email there.
    let renamed = Identity::new("rauthy-marie", "marie.dupont@gmail.example");
    w.log_in(renamed).await.unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn strangers_and_unverified_emails_cannot_log_in(pool: PgPool) {
    let w = world(pool).await;
    let stranger = w
        .log_in(Identity::new("rauthy-eve", "eve@example.com"))
        .await
        .unwrap_err();
    assert_eq!(stranger.status, StatusCode::FORBIDDEN);
    assert_eq!(stranger.body["error"], "unknown_person");
    let unverified = w
        .log_in(Identity {
            email_verified: false,
            ..marie()
        })
        .await
        .unwrap_err();
    assert_eq!(unverified.body["error"], "unknown_person");
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_agency_needs_a_passkey(pool: PgPool) {
    let w = world(pool).await;
    let agency = Identity::new("rauthy-agency", "agency@tablr.test");
    let refused = w.log_in(agency.clone()).await.unwrap_err();
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.body["error"], "passkey_required");
    let cookie = w
        .log_in(Identity {
            passkey: true,
            ..agency
        })
        .await
        .unwrap();
    let set_lifetime = w.call("GET", "/api/me", Some(&cookie)).await;
    assert_eq!(set_lifetime.body["agency"], true);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_login_link_works_once_and_returns_only_to_tablr(pool: PgPool) {
    let w = world(pool).await;
    w.fake.next_login(marie());
    let start = w.call("GET", "/auth/login", None).await;
    let first = w.through_identity_server(&start.location.unwrap()).await;
    assert_eq!(first.status, StatusCode::SEE_OTHER);
    assert_eq!(first.location.as_deref(), Some("/"));

    let replay = w
        .call(
            "GET",
            "/auth/callback?code=code-x&state=used-or-made-up",
            None,
        )
        .await;
    assert_eq!(replay.status, StatusCode::BAD_REQUEST);
    assert_eq!(replay.body["error"], "login_expired");

    for bad in ["https://evil.example", "//evil.example"] {
        let r = w
            .call("GET", &format!("/auth/login?return_to={bad}"), None)
            .await;
        assert_eq!(r.body["error"], "bad_return_to", "{bad}");
    }
    let denied = w
        .call("GET", "/auth/callback?error=access_denied&state=x", None)
        .await;
    assert_eq!(denied.status, StatusCode::BAD_GATEWAY);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn logging_out_ends_the_session(pool: PgPool) {
    let w = world(pool).await;
    let cookie = w.log_in(marie()).await.unwrap();
    let out = w.call("POST", "/auth/logout", Some(&cookie)).await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert!(out.cookie.unwrap().contains("Max-Age=0"));
    let me = w.call("GET", "/api/me", Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
    assert_eq!(me.body["error"], "not_logged_in");
    assert_eq!(
        w.call("GET", "/api/me", None).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_sensitive_action_confirmation_asks_rauthy_again(pool: PgPool) {
    let w = world(pool).await;
    // Logged in with a Rauthy session from an hour ago.
    let cookie = w
        .log_in(Identity {
            authenticated_ago: 3600,
            ..marie()
        })
        .await
        .unwrap();
    let me = w.call("GET", "/api/me", Some(&cookie)).await;
    assert_eq!(me.body["recently_confirmed"], false);

    // A colleague at the keyboard cannot confirm for Marie.
    invite(
        &w.db,
        &Actor {
            restaurant: w.restaurant,
            who: Who::Agency { person: w.agency },
            confirmed: true,
        },
        Invitation {
            email: "paul@chezmarie.be".into(),
            name: "Paul".into(),
            language: "fr".into(),
            role: Role::Staff,
        },
    )
    .await
    .unwrap();
    w.fake
        .next_login(Identity::new("rauthy-paul", "paul@chezmarie.be"));
    let start = w
        .call("GET", "/auth/confirm?return_to=/tables", Some(&cookie))
        .await;
    let wrong = w.through_identity_server(&start.location.unwrap()).await;
    assert_eq!(wrong.body["error"], "not_confirmed");

    // Marie herself, just now.
    w.fake.next_login(marie());
    let start = w
        .call("GET", "/auth/confirm?return_to=/tables", Some(&cookie))
        .await;
    let seen_url = start.location.unwrap();
    let back = w.through_identity_server(&seen_url).await;
    let seen = w.fake.seen();
    assert_eq!(seen.prompt.as_deref(), Some("login"));
    assert_eq!(seen.max_age.as_deref(), Some("0"));
    assert_eq!(seen.login_hint.as_deref(), Some("marie@chezmarie.be"));
    assert_eq!(back.status, StatusCode::SEE_OTHER);
    assert_eq!(back.location.as_deref(), Some("/tables"));
    assert!(back.cookie.is_none(), "same session, no new cookie");
    let me = w.call("GET", "/api/me", Some(&cookie)).await;
    assert_eq!(me.body["recently_confirmed"], true);

    // An old Rauthy login does not count as a confirmation.
    w.fake.next_login(Identity {
        authenticated_ago: 600,
        ..marie()
    });
    let start = w.call("GET", "/auth/confirm", Some(&cookie)).await;
    let stale = w.through_identity_server(&start.location.unwrap()).await;
    assert_eq!(stale.body["error"], "not_confirmed");

    // Confirming needs a session.
    assert_eq!(
        w.call("GET", "/auth/confirm", None).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn without_an_identity_server_nobody_logs_in(pool: PgPool) {
    let off = app(AppState {
        db: Db::from_pool(pool),
        public_url: "http://localhost:8000".into(),
        widget_dir: None,
        staff_dir: None,
        auth: None,
        accounts: None,
        turnstile: None,
    });
    let response = off
        .oneshot(Request::get("/auth/login").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn people_and_paired_devices_act_only_in_their_restaurant(pool: PgPool) {
    let w = world(pool).await;
    let cookie = w.log_in(marie()).await.unwrap();
    let mine = format!("/api/restaurants/{}/acting", w.restaurant);
    let acting = w.call("GET", &mine, Some(&cookie)).await;
    assert_eq!(acting.status, StatusCode::OK);
    assert_eq!(acting.body["role"], "manager");
    assert_eq!(acting.body["may_make_sensitive_change"], true);

    let other = create_restaurant(
        &w.db,
        &Privileged::Agency { person: w.agency },
        NewRestaurant {
            name: "Le Bistrot".into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap()
    .id;
    let theirs = format!("/api/restaurants/{other}/acting");
    assert_eq!(
        w.call("GET", &theirs, Some(&cookie)).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.call("GET", &mine, None).await.status,
        StatusCode::UNAUTHORIZED
    );

    // Marie pairs the front-desk tablet.
    let marie_actor = Actor {
        restaurant: w.restaurant,
        who: Who::Member {
            person: sqlx::query_scalar("SELECT id FROM people WHERE email = 'marie@chezmarie.be'")
                .fetch_one(&w.pool)
                .await
                .unwrap(),
            role: Role::Manager,
        },
        confirmed: true,
    };
    let code = tablr_identity::devices::start_pairing(
        &w.db,
        &marie_actor,
        "Tablette accueil",
        jiff::Timestamp::now(),
    )
    .await
    .unwrap();
    let response = w
        .app
        .clone()
        .oneshot(
            Request::post("/auth/pair")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "code": code.code }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let set = response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_owned();
    let device = set
        .strip_prefix("tablr_device=")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let as_device = |uri: String| {
        w.app.clone().oneshot(
            Request::get(uri)
                .header(header::COOKIE, format!("tablr_device={device}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    let r = as_device(mine.clone()).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&r.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["role"], "device");
    assert_eq!(body["may_make_sensitive_change"], false);
    assert_eq!(
        as_device(theirs).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    // A device is not a person.
    assert_eq!(
        as_device("/api/me".into()).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

fn session(cookie: &str) -> String {
    format!("{COOKIE}={cookie}")
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_manages_members_over_http_after_confirming(pool: PgPool) {
    let w = world(pool).await;
    // Logged in with a Rauthy login from an hour ago: not confirmed.
    let cookie = w
        .log_in(Identity {
            authenticated_ago: 3600,
            ..marie()
        })
        .await
        .unwrap();
    let members = format!("/api/restaurants/{}/members", w.restaurant);
    let paul = serde_json::json!({
        "email": "paul@chezmarie.be", "name": "Paul", "language": "fr", "role": "staff"
    });
    let refused = w
        .send(
            "POST",
            &members,
            Some(&session(&cookie)),
            Some(paul.clone()),
            &[],
        )
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.body["error"], "confirmation_required");

    // Confirm at the identity server, then try again.
    w.fake.next_login(marie());
    let start = w.call("GET", "/auth/confirm", Some(&cookie)).await;
    w.through_identity_server(&start.location.unwrap()).await;
    let invited = w
        .send("POST", &members, Some(&session(&cookie)), Some(paul), &[])
        .await;
    assert_eq!(invited.status, StatusCode::CREATED, "{:?}", invited.body);
    assert_eq!(
        invited.body["account"], "not_created",
        "no Rauthy admin in tests"
    );
    let paul_id = invited.body["person"].as_str().unwrap().to_owned();

    let list = w
        .send("GET", &members, Some(&session(&cookie)), None, &[])
        .await;
    let names: Vec<&str> = list
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Marie", "Paul"]);

    let paul_uri = format!("{members}/{paul_id}");
    let promoted = w
        .send(
            "PATCH",
            &paul_uri,
            Some(&session(&cookie)),
            Some(serde_json::json!({ "role": "manager" })),
            &[],
        )
        .await;
    assert_eq!(promoted.status, StatusCode::NO_CONTENT);
    let removed = w
        .send("DELETE", &paul_uri, Some(&session(&cookie)), None, &[])
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);

    let log = w
        .send(
            "GET",
            &format!("/api/restaurants/{}/audit-log?limit=3", w.restaurant),
            Some(&session(&cookie)),
            None,
            &[],
        )
        .await;
    let actions: Vec<&str> = log
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert_eq!(
        actions,
        [
            "membership.removed",
            "membership.role_changed",
            "membership.invited"
        ]
    );
    assert_eq!(log.body[0]["by"]["kind"], "member");
    assert_eq!(log.body[0]["by"]["name"], "Marie");
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_pairs_and_revokes_a_tablet_over_http(pool: PgPool) {
    let w = world(pool).await;
    let marie = w.log_in(marie()).await.unwrap();
    let devices = format!("/api/restaurants/{}/devices", w.restaurant);
    let code = w
        .send(
            "POST",
            &format!("{devices}/pairings"),
            Some(&session(&marie)),
            Some(serde_json::json!({ "name": "Tablette accueil" })),
            &[],
        )
        .await;
    assert_eq!(code.status, StatusCode::CREATED, "{:?}", code.body);
    let paired = w
        .send(
            "POST",
            "/auth/pair",
            None,
            Some(serde_json::json!({ "code": code.body["code"] })),
            &[],
        )
        .await;
    assert_eq!(paired.status, StatusCode::OK);
    let tablet = paired.cookie.unwrap().split(';').next().unwrap().to_owned();
    let acting = format!("/api/restaurants/{}/acting", w.restaurant);
    assert_eq!(
        w.send("GET", &acting, Some(&tablet), None, &[]).await.body["role"],
        "device"
    );
    // The tablet has Staff rights only.
    assert_eq!(
        w.send("GET", &devices, Some(&tablet), None, &[])
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    let list = w
        .send("GET", &devices, Some(&session(&marie)), None, &[])
        .await;
    let id = list.body[0]["id"].as_str().unwrap().to_owned();
    let revoked = w
        .send(
            "DELETE",
            &format!("{devices}/{id}"),
            Some(&session(&marie)),
            None,
            &[],
        )
        .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert_eq!(
        w.send("GET", &acting, Some(&tablet), None, &[])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn changes_from_another_site_are_refused(pool: PgPool) {
    let w = world(pool).await;
    let marie = w.log_in(marie()).await.unwrap();
    let pairings = format!("/api/restaurants/{}/devices/pairings", w.restaurant);
    let body = serde_json::json!({ "name": "Evil" });
    for headers in [
        &[("origin", "https://evil.example")][..],
        &[("sec-fetch-site", "cross-site")][..],
    ] {
        let r = w
            .send(
                "POST",
                &pairings,
                Some(&session(&marie)),
                Some(body.clone()),
                headers,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{headers:?}");
        assert_eq!(r.body["error"], "cross_site");
    }
    let ok = w
        .send(
            "POST",
            &pairings,
            Some(&session(&marie)),
            Some(body),
            &[
                ("origin", "http://localhost:8000"),
                ("sec-fetch-site", "same-origin"),
            ],
        )
        .await;
    assert_eq!(ok.status, StatusCode::CREATED);
    // Reading from elsewhere is harmless and allowed (the browser keeps the answer from the other site).
    let read = w
        .send(
            "GET",
            &format!("/api/restaurants/{}/acting", w.restaurant),
            Some(&session(&marie)),
            None,
            &[("sec-fetch-site", "cross-site")],
        )
        .await;
    assert_eq!(read.status, StatusCode::OK);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_changes_the_rules_and_weekly_schedule_after_confirming(pool: PgPool) {
    let w = world(pool).await;
    let cookie = w
        .log_in(Identity {
            authenticated_ago: 3600,
            ..marie()
        })
        .await
        .unwrap();
    let base = format!("/api/restaurants/{}", w.restaurant);
    let c = session(&cookie);
    let rules = w
        .send("GET", &format!("{base}/rules"), Some(&c), None, &[])
        .await;
    assert_eq!(rules.body["approval_threshold"], 8);
    let mut changed = rules.body.clone();
    changed["approval_threshold"] = serde_json::json!(10);
    changed["change_cutoff_minutes"] = serde_json::json!(120);
    let refused = w
        .send(
            "PUT",
            &format!("{base}/rules"),
            Some(&c),
            Some(changed.clone()),
            &[],
        )
        .await;
    assert_eq!(refused.body["error"], "confirmation_required");

    w.fake.next_login(marie());
    let start = w.call("GET", "/auth/confirm", Some(&cookie)).await;
    w.through_identity_server(&start.location.unwrap()).await;
    let saved = w
        .send(
            "PUT",
            &format!("{base}/rules"),
            Some(&c),
            Some(changed),
            &[],
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.body);
    assert_eq!(saved.body["approval_threshold"], 10);
    assert_eq!(saved.body["change_cutoff_minutes"], 120);
    let mut wrong = saved.body.clone();
    wrong["arrival_interval_minutes"] = serde_json::json!(7);
    let invalid = w
        .send("PUT", &format!("{base}/rules"), Some(&c), Some(wrong), &[])
        .await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);

    // Friday: lunch, and a dinner ending after midnight.
    let friday = serde_json::json!([
        { "name": { "fr": "Dîner" }, "starts": "19:00", "ends": "00:30" },
        { "name": { "fr": "Midi" }, "starts": "12:00", "last_arrival": "13:30", "ends": "14:30" },
    ]);
    let week = w
        .send(
            "PUT",
            &format!("{base}/schedule/5"),
            Some(&c),
            Some(friday),
            &[],
        )
        .await;
    assert_eq!(week.status, StatusCode::OK, "{:?}", week.body);
    let fri = &week.body["days"][4];
    assert_eq!(fri["weekday"], 5);
    assert_eq!(fri["seatings"][0]["starts"], "12:00");
    assert_eq!(fri["seatings"][1]["last_arrival"], "23:00");
    assert_eq!(week.body["days"][0]["seatings"], serde_json::json!([]));
    assert_eq!(week.body["languages"][0], "fr");

    let overlap = serde_json::json!([
        { "name": { "fr": "A" }, "starts": "12:00", "ends": "15:00" },
        { "name": { "fr": "B" }, "starts": "14:00", "ends": "16:00" },
    ]);
    let refused = w
        .send(
            "PUT",
            &format!("{base}/schedule/5"),
            Some(&c),
            Some(overlap),
            &[],
        )
        .await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    let bad_day = w
        .send(
            "PUT",
            &format!("{base}/schedule/8"),
            Some(&c),
            Some(serde_json::json!([])),
            &[],
        )
        .await;
    assert_eq!(bad_day.status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_confirmed_manager_sets_up_tables_and_the_profile(pool: PgPool) {
    let w = world(pool).await;
    let cookie = w.log_in(marie()).await.unwrap();
    let base = format!("/api/restaurants/{}", w.restaurant);
    let c = session(&cookie);
    use serde_json::json;
    let send = |method: &'static str, path: String, body: Option<Value>| {
        let c = c.clone();
        let w = &w;
        async move { w.send(method, &path, Some(&c), body, &[]).await }
    };

    let area = send(
        "POST",
        format!("{base}/areas"),
        Some(json!({ "name": { "fr": "Terrasse" } })),
    )
    .await;
    assert_eq!(area.status, StatusCode::CREATED, "{:?}", area.body);
    let area = area.body["id"].as_str().unwrap().to_owned();
    let mut tables = vec![];
    for name in ["T1", "T2"] {
        let t = send(
            "POST",
            format!("{base}/tables"),
            Some(json!({ "area": area, "name": name, "min": 2, "max": 4 })),
        )
        .await;
        assert_eq!(t.status, StatusCode::CREATED, "{:?}", t.body);
        tables.push(t.body["id"].as_str().unwrap().to_owned());
    }
    let taken = send(
        "POST",
        format!("{base}/tables"),
        Some(json!({ "area": area, "name": "T1", "min": 2, "max": 4 })),
    )
    .await;
    assert_eq!(taken.status, StatusCode::UNPROCESSABLE_ENTITY);
    let both = send(
        "POST",
        format!("{base}/combinations"),
        Some(json!({ "name": "T1+T2", "tables": tables, "min": 5, "max": 8 })),
    )
    .await;
    assert_eq!(both.status, StatusCode::CREATED, "{:?}", both.body);
    let resized = send(
        "PATCH",
        format!("{base}/tables/{}", tables[0]),
        Some(json!({ "min": 1, "max": 2 })),
    )
    .await;
    assert_eq!(resized.status, StatusCode::NO_CONTENT);
    let layout = send("GET", format!("{base}/layout"), None).await;
    assert_eq!(layout.body["languages"][0], "fr");
    assert_eq!(
        layout.body["tables"][0]["party_sizes"],
        json!({ "min": 1, "max": 2 })
    );
    assert_eq!(layout.body["combinations"][0]["name"], "T1+T2");
    let gone = send(
        "DELETE",
        format!("{base}/combinations/{}", both.body["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    let gone = send("DELETE", format!("{base}/tables/{}", tables[1]), None).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    let layout = send("GET", format!("{base}/layout"), None).await;
    assert_eq!(layout.body["tables"].as_array().unwrap().len(), 1);
    assert_eq!(layout.body["combinations"], json!([]));

    let view = send("GET", format!("{base}/profile?lang=en"), None).await;
    assert!(
        view.body["cuisines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["key"] == "belgian" && c["label"] == "Belgian")
    );
    let mut p = view.body["profile"].clone();
    p["cuisines"] = json!(["belgian"]);
    p["price_range"] = json!(2);
    p["speciality"] = json!({ "fr": "Moules-frites toute l'année" });
    p["phone"] = json!(" +32 2 512 00 00 ");
    let saved = send("PUT", format!("{base}/profile?lang=fr"), Some(p.clone())).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.body);
    assert_eq!(saved.body["profile"]["cuisines"], json!(["belgian"]));
    assert_eq!(saved.body["profile"]["phone"], "+32 2 512 00 00");
    p["cuisines"] = json!(["martian"]);
    let refused = send("PUT", format!("{base}/profile"), Some(p)).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_confirmed_manager_chooses_the_restaurants_emails(pool: PgPool) {
    use serde_json::json;
    let w = world(pool).await;
    let cookie = w.log_in(marie()).await.unwrap();
    let uri = format!("/api/restaurants/{}/emails", w.restaurant);
    let c = session(&cookie);
    let now = w.send("GET", &uri, Some(&c), None, &[]).await;
    assert_eq!(
        now.body,
        json!({ "email": null, "new_bookings": true, "changes": true,
                "cancellations": true, "morning_summary": true })
    );
    let chosen = json!({ "email": " Salle@ChezMarie.be ", "new_bookings": true,
        "changes": false, "cancellations": true, "morning_summary": false });
    let saved = w.send("PUT", &uri, Some(&c), Some(chosen), &[]).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.body);
    assert_eq!(saved.body["email"], "salle@chezmarie.be");
    assert_eq!(saved.body["changes"], false);
    let bad = json!({ "email": "not an address", "new_bookings": true,
        "changes": true, "cancellations": true, "morning_summary": true });
    let refused = w.send("PUT", &uri, Some(&c), Some(bad), &[]).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
}
