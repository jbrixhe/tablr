//! How long sessions last, through the database.

use jiff::{SignedDuration, Timestamp};
use sqlx::PgPool;
use tablr_identity::{
    login::{LoginError, Proof, log_in},
    memberships::{Invitation, invite},
    sessions::{actor_in, authenticate, close, purge_expired},
};
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, Role, Who},
    db::Db,
};
use tablr_restaurants::layout::{NewRestaurant, create_restaurant};

fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn days(n: i64) -> SignedDuration {
    SignedDuration::from_hours(24 * n)
}

async fn setup(pool: &PgPool) -> (Db, tablr_platform::actor::RestaurantId) {
    let db = Db::from_pool(pool.clone());
    let agency = PersonId::new();
    sqlx::query(
        "INSERT INTO people (id, email, name, agency, rauthy_id)
         VALUES ($1, 'agency@tablr.test', 'Agence', true, 'r-agency')",
    )
    .bind(agency)
    .execute(pool)
    .await
    .unwrap();
    let r = create_restaurant(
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
            restaurant: r,
            who: Who::Agency { person: agency },
            confirmed: true,
        },
        Invitation {
            email: "marie@x.be".into(),
            name: "Marie".into(),
            language: "fr".into(),
            role: Role::Manager,
        },
    )
    .await
    .unwrap();
    (db, r)
}

fn proof(subject: &str, email: Option<&str>, passkey: bool, when: Timestamp) -> Proof {
    Proof {
        subject: subject.into(),
        email: email.map(str::to_owned),
        passkey,
        authenticated_at: when,
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_member_stays_logged_in_while_using_tablr_every_month(pool: PgPool) {
    let (db, r) = setup(&pool).await;
    let t0 = at("2027-01-01T10:00:00Z");
    let (token, session) = log_in(&db, &proof("r-marie", Some("marie@x.be"), false, t0), t0)
        .await
        .unwrap();
    assert_eq!(session.expires_at, t0 + days(30));
    // Used after 25 days: good for 30 more.
    let used = authenticate(&db, &token, t0 + days(25))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(used.expires_at, t0 + days(55));
    assert!(
        authenticate(&db, &token, t0 + days(54))
            .await
            .unwrap()
            .is_some()
    );
    // Then unused for 30 days: gone.
    assert!(
        authenticate(&db, &token, t0 + days(85))
            .await
            .unwrap()
            .is_none()
    );

    let actor = actor_in(&db, &used, r, t0 + days(25)).await.unwrap();
    assert!(actor.is_manager());
    assert_eq!(purge_expired(&db, t0 + days(85)).await.unwrap(), 1);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_agency_logs_in_again_after_twelve_hours(pool: PgPool) {
    let (db, r) = setup(&pool).await;
    let t0 = at("2027-01-01T08:00:00Z");
    let (token, session) = log_in(&db, &proof("r-agency", None, true, t0), t0)
        .await
        .unwrap();
    assert!(session.agency);
    let busy = authenticate(&db, &token, t0 + SignedDuration::from_hours(11))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        busy.expires_at,
        t0 + SignedDuration::from_hours(12),
        "not extended"
    );
    assert!(
        authenticate(&db, &token, t0 + SignedDuration::from_hours(12))
            .await
            .unwrap()
            .is_none()
    );
    // The Agency acts in any Restaurant, as the Agency.
    let actor = actor_in(&db, &busy, r, t0).await.unwrap();
    assert!(matches!(actor.who, Who::Agency { .. }));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_member_acts_only_where_they_work(pool: PgPool) {
    let (db, _) = setup(&pool).await;
    let other = create_restaurant(
        &db,
        &Privileged::Agency {
            person: PersonId::new(),
        },
        NewRestaurant {
            name: "Le Bistrot".into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap()
    .id;
    let t0 = at("2027-01-01T10:00:00Z");
    let (token, session) = log_in(&db, &proof("r-marie", Some("marie@x.be"), false, t0), t0)
        .await
        .unwrap();
    assert!(actor_in(&db, &session, other, t0).await.is_err());
    close(&db, &token).await.unwrap();
    assert!(authenticate(&db, &token, t0).await.unwrap().is_none());
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_person_without_a_restaurant_cannot_log_in(pool: PgPool) {
    let (db, _) = setup(&pool).await;
    sqlx::query("INSERT INTO people (id, email, name) VALUES (uuidv7(), 'left@x.be', 'Left')")
        .execute(&pool)
        .await
        .unwrap();
    let t0 = at("2027-01-01T10:00:00Z");
    assert!(matches!(
        log_in(&db, &proof("r-left", Some("left@x.be"), false, t0), t0).await,
        Err(LoginError::NoMembership)
    ));
}
