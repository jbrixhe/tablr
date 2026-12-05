//! Creating Rauthy accounts for invited people: against a fake admin API,
//! and (ignored by default) against the real dev Rauthy (`just auth`).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sqlx::PgPool;
use tablr_identity::{
    accounts::{Account, AccountError, RauthyAccounts},
    memberships::{Invitation, invite},
};
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, Role, Who},
    db::Db,
};
use tablr_restaurants::layout::{NewRestaurant, create_restaurant};

const KEY: &str = "tablr$secret";

#[derive(Clone, Default)]
struct FakeRauthy {
    users: Arc<Mutex<HashMap<String, (String, serde_json::Value)>>>,
}

fn authorised(headers: &HeaderMap) -> bool {
    headers.get("authorization").and_then(|v| v.to_str().ok()) == Some(&format!("API-Key {KEY}"))
}

async fn create(
    State(f): State<FakeRauthy>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Response {
    if !authorised(&headers) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"message": "No API Key found"})),
        )
            .into_response();
    }
    let email = body["email"].as_str().unwrap().to_lowercase();
    let mut users = f.users.lock().unwrap();
    if users.contains_key(&email) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"message": "ID exists already"})),
        )
            .into_response();
    }
    let id = format!("rauthy-{}", users.len() + 1);
    users.insert(email, (id.clone(), body));
    Json(serde_json::json!({ "id": id })).into_response()
}

async fn by_email(
    State(f): State<FakeRauthy>,
    headers: HeaderMap,
    Path(email): Path<String>,
) -> Response {
    if !authorised(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match f.users.lock().unwrap().get(&email.to_lowercase()) {
        Some((id, _)) => Json(serde_json::json!({ "id": id })).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"message": "No results found"})),
        )
            .into_response(),
    }
}

async fn start_fake() -> (FakeRauthy, String) {
    let fake = FakeRauthy::default();
    let app = Router::new()
        .route("/auth/v1/users", post(create))
        .route("/auth/v1/users/email/{email}", get(by_email))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/auth/v1/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (fake, base)
}

async fn invited(db: &Db, email: &str) -> PersonId {
    let agency = PersonId::new();
    let mut tx = db
        .begin_privileged(&Privileged::Agency { person: agency })
        .await
        .unwrap();
    sqlx::query("INSERT INTO people (id, email, name, agency) VALUES ($1, $2, 'Agence', true)")
        .bind(agency)
        .bind(format!("agency-{agency}@tablr.test"))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let r = create_restaurant(
        db,
        &Privileged::Agency {
            person: PersonId::new(),
        },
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
        db,
        &Actor {
            restaurant: r,
            who: Who::Agency { person: agency },
            confirmed: true,
        },
        Invitation {
            email: email.into(),
            name: "Marie".into(),
            language: "nl".into(),
            role: Role::Manager,
        },
    )
    .await
    .unwrap()
}

async fn rauthy_id(pool: &PgPool, person: PersonId) -> Option<String> {
    sqlx::query_scalar("SELECT rauthy_id FROM people WHERE id = $1")
        .bind(person)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_invited_person_gets_an_account_once(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let (fake, base) = start_fake().await;
    let accounts = RauthyAccounts::new(&base, KEY).unwrap();
    let marie = invited(&db, "marie@x.be").await;

    let first = accounts
        .ensure(&db, marie, "marie@x.be", "Marie (chef)", "nl")
        .await
        .unwrap();
    assert_eq!(first, Account::Created);
    assert_eq!(rauthy_id(&pool, marie).await.as_deref(), Some("rauthy-1"));
    let sent = fake.users.lock().unwrap()["marie@x.be"].1.clone();
    assert_eq!(sent["language"], "nl");
    assert_eq!(sent["tz"], "Europe/Brussels");
    assert_eq!(sent["given_name"], "Marie chef");

    // Invited again (another Restaurant): Rauthy already knows her.
    let again = accounts
        .ensure(&db, marie, "MARIE@x.be", "Marie", "nl")
        .await
        .unwrap();
    assert_eq!(again, Account::Existing);
    assert_eq!(fake.users.lock().unwrap().len(), 1);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_account_made_outside_tablr_is_found_and_linked(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let (fake, base) = start_fake().await;
    fake.users.lock().unwrap().insert(
        "paul@x.be".into(),
        ("rauthy-paul".into(), serde_json::json!({})),
    );
    let paul = invited(&db, "paul@x.be").await;
    let accounts = RauthyAccounts::new(&base, KEY).unwrap();
    assert_eq!(
        accounts
            .ensure(&db, paul, "paul@x.be", "Paul", "fr")
            .await
            .unwrap(),
        Account::Existing
    );
    assert_eq!(rauthy_id(&pool, paul).await.as_deref(), Some("rauthy-paul"));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_wrong_key_or_a_dead_server_is_reported(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let (_, base) = start_fake().await;
    let marie = invited(&db, "marie@x.be").await;
    let wrong = RauthyAccounts::new(&base, "tablr$wrong").unwrap();
    assert!(matches!(
        wrong.ensure(&db, marie, "marie@x.be", "Marie", "fr").await,
        Err(AccountError::Refused { status: 401, .. })
    ));
    let dead = RauthyAccounts::new("http://127.0.0.1:1/auth/v1/", KEY).unwrap();
    assert!(matches!(
        dead.ensure(&db, marie, "marie@x.be", "Marie", "fr").await,
        Err(AccountError::Unreachable(_))
    ));
    assert_eq!(rauthy_id(&pool, marie).await, None);
}

/// Against the real dev Rauthy: `just auth`, then
/// `set -a; . dev/rauthy/local/tablr.env; cargo nextest run --run-ignored only -E 'test(real_rauthy)'`.
#[ignore = "needs the dev Rauthy (just auth)"]
#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn real_rauthy_creates_then_finds_the_account(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let base = std::env::var("TABLR_RAUTHY_URL").expect("TABLR_RAUTHY_URL");
    let key = std::env::var("TABLR_RAUTHY_API_KEY").expect("TABLR_RAUTHY_API_KEY");
    let accounts = RauthyAccounts::new(&base, &key).unwrap();
    let email = format!("test-{}@chezmarie.test", uuid::Uuid::now_v7().simple());
    let person = invited(&db, &email).await;
    assert_eq!(
        accounts
            .ensure(&db, person, &email, "Marie-Thérèse", "fr")
            .await
            .unwrap(),
        Account::Created
    );
    let id = rauthy_id(&pool, person).await.unwrap();
    assert_eq!(
        accounts
            .ensure(&db, person, &email, "Marie-Thérèse", "fr")
            .await
            .unwrap(),
        Account::Existing
    );
    assert_eq!(rauthy_id(&pool, person).await.unwrap(), id);
}
