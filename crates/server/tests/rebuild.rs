//! Restaurant websites are rebuilt when their Profile or Weekly Schedule
//! changes, once changes settle.

use std::sync::{
    Arc,
    atomic::{AtomicU16, AtomicUsize, Ordering},
};

use axum::{Router, http::StatusCode, routing::post};
use jiff::{SignedDuration, Timestamp, civil::Weekday};
use sqlx::PgPool;
use tablr_platform::{
    actor::{Actor, PersonId, RestaurantId, Who},
    db::Db,
};
use tablr_restaurants::{
    profile::{profile, set_profile},
    schedule::{set_weekly_seatings, weekly_schedule},
};
use tablr_server::{
    rebuild::{Round, rebuild_due, set_hook},
    seed::{Seeded, seed},
};

/// A stand-in deploy hook that counts calls and answers `status`.
struct Hook {
    url: String,
    calls: Arc<AtomicUsize>,
    status: Arc<AtomicU16>,
}

async fn hook() -> Hook {
    let calls = Arc::new(AtomicUsize::new(0));
    let status = Arc::new(AtomicU16::new(200));
    let (c, s) = (calls.clone(), status.clone());
    let app = Router::new().route(
        "/deploy",
        post(move || {
            let (c, s) = (c.clone(), s.clone());
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                StatusCode::from_u16(s.load(Ordering::SeqCst)).unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/deploy", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Hook { url, calls, status }
}

fn manager(restaurant: RestaurantId) -> Actor {
    Actor {
        restaurant,
        who: Who::Agency {
            person: PersonId::new(),
        },
        confirmed: true,
    }
}

async fn change_profile(db: &Db, m: &Actor) {
    let mut p = profile(db, m).await.unwrap();
    p.price_range = Some(p.price_range.unwrap_or(1) % 4 + 1);
    set_profile(db, m, p).await.unwrap();
}

fn later(minutes: i64) -> Timestamp {
    Timestamp::now() + SignedDuration::from_mins(minutes)
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_changed_profile_rebuilds_the_site_once_changes_settle(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (Seeded::Created(r) | Seeded::AlreadyThere(r)) = seed(&db).await.unwrap();
    let m = manager(r);
    let site = hook().await;
    let http = reqwest::Client::new();
    set_hook(&db, r, Some(&site.url)).await.unwrap();

    // Nothing changed since the hook was set.
    assert_eq!(
        rebuild_due(&db, &http, later(5)).await.unwrap(),
        Round::default()
    );

    change_profile(&db, &m).await;
    // Still settling: no call yet.
    assert_eq!(
        rebuild_due(&db, &http, Timestamp::now()).await.unwrap(),
        Round::default()
    );
    assert_eq!(rebuild_due(&db, &http, later(2)).await.unwrap().rebuilt, 1);
    assert_eq!(site.calls.load(Ordering::SeqCst), 1);
    // Once is enough.
    assert_eq!(
        rebuild_due(&db, &http, later(3)).await.unwrap(),
        Round::default()
    );

    // The Weekly Schedule counts too.
    let (_, seating) = weekly_schedule(&db, &m).await.unwrap().remove(0);
    set_weekly_seatings(&db, &m, Weekday::Monday, vec![seating])
        .await
        .unwrap();
    assert_eq!(rebuild_due(&db, &http, later(2)).await.unwrap().rebuilt, 1);
    assert_eq!(site.calls.load(Ordering::SeqCst), 2);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_failed_call_is_tried_again_later(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (Seeded::Created(r) | Seeded::AlreadyThere(r)) = seed(&db).await.unwrap();
    let site = hook().await;
    let http = reqwest::Client::new();
    set_hook(&db, r, Some(&site.url)).await.unwrap();
    site.status.store(503, Ordering::SeqCst);
    change_profile(&db, &manager(r)).await;

    assert_eq!(rebuild_due(&db, &http, later(2)).await.unwrap().failed, 1);
    // Not hammered: the next try waits ten minutes.
    assert_eq!(
        rebuild_due(&db, &http, later(5)).await.unwrap(),
        Round::default()
    );
    site.status.store(200, Ordering::SeqCst);
    assert_eq!(rebuild_due(&db, &http, later(13)).await.unwrap().rebuilt, 1);
    assert_eq!(site.calls.load(Ordering::SeqCst), 2);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn tablr_itself_cannot_read_the_hook(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (Seeded::Created(r) | Seeded::AlreadyThere(r)) = seed(&db).await.unwrap();
    set_hook(&db, r, Some("https://api.cloudflare.com/deploy/secret"))
        .await
        .unwrap();
    let mut tx = db.begin(&manager(r)).await.unwrap();
    let read = sqlx::query("SELECT url FROM site_hooks")
        .fetch_all(&mut *tx)
        .await;
    assert!(read.is_err(), "the request role must not read deploy hooks");
    drop(tx);

    // Only HTTPS, or HTTP to this machine.
    assert!(
        set_hook(&db, r, Some("http://example.com/deploy"))
            .await
            .is_err()
    );
}
