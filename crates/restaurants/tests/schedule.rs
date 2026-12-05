//! The Weekly Schedule and Schedule Exceptions, through the database.

use jiff::{
    SignedDuration, Timestamp,
    civil::{Date, Time, Weekday, date, time},
};
use sqlx::PgPool;
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, Role, Who},
    db::{Db, unisolated_tables},
};
use tablr_restaurants::{
    SetupError,
    layout::{NewRestaurant, create_restaurant},
    schedule::{
        Seating, add_exception, close_seating, exceptions_from, remove_exception, seatings_on,
        set_weekly_seatings,
    },
    text::Translated,
};

const AGENCY: Privileged = Privileged::Agency {
    person: PersonId(uuid::Uuid::nil()),
};

async fn restaurant(db: &Db) -> (Actor, Actor) {
    let r = create_restaurant(
        db,
        &AGENCY,
        NewRestaurant {
            name: "Chez Marie".into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap();
    let member = |role| Actor {
        restaurant: r.id,
        who: Who::Member {
            person: PersonId::new(),
            role,
        },
        confirmed: true,
    };
    (member(Role::Manager), member(Role::Staff))
}

fn seating(fr: &str, starts: Time, ends: Time) -> Seating {
    Seating::new(Translated::of([("fr", fr)]), starts, None, ends).unwrap()
}

fn lunch() -> Seating {
    seating("Déjeuner", time(12, 0, 0, 0), time(14, 30, 0, 0))
}

fn late_dinner() -> Seating {
    seating("Dîner", time(19, 0, 0, 0), time(1, 0, 0, 0))
}

fn utc(s: &str) -> Timestamp {
    s.parse().unwrap()
}

async fn names_on(db: &Db, actor: &Actor, day: Date) -> Vec<String> {
    seatings_on(db, actor, day)
        .await
        .unwrap()
        .into_iter()
        .map(|s| s.name.get("fr", "fr").unwrap().to_owned())
        .collect()
}

/// A pilot-like week: lunch and a late dinner Wednesday to Saturday, lunch on
/// Sunday, closed Monday and Tuesday.
async fn pilot_week(db: &Db, manager: &Actor) {
    use Weekday::*;
    for day in [Wednesday, Thursday, Friday, Saturday] {
        set_weekly_seatings(db, manager, day, vec![late_dinner(), lunch()])
            .await
            .unwrap();
    }
    set_weekly_seatings(db, manager, Sunday, vec![lunch()])
        .await
        .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_weekly_schedule_gives_each_date_its_seatings(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, staff) = restaurant(&db).await;
    pilot_week(&db, &manager).await;

    // Friday 15 January 2027 (winter, UTC+1).
    let friday = seatings_on(&db, &staff, date(2027, 1, 15)).await.unwrap();
    assert_eq!(friday.len(), 2);
    assert_eq!(
        (friday[0].starts, friday[0].ends),
        (utc("2027-01-15T11:00:00Z"), utc("2027-01-15T13:30:00Z"))
    );
    assert_eq!(
        (friday[1].starts, friday[1].last_arrival, friday[1].ends),
        (
            utc("2027-01-15T18:00:00Z"),
            utc("2027-01-15T22:30:00Z"),
            utc("2027-01-16T00:00:00Z")
        )
    );
    assert!(
        names_on(&db, &staff, date(2027, 1, 18)).await.is_empty(),
        "Monday"
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_late_dinner_is_right_across_both_clock_changes(pool: PgPool) {
    // The M1 demo: Saturdays around the clock changes.
    let db = Db::from_pool(pool);
    let (manager, staff) = restaurant(&db).await;
    pilot_week(&db, &manager).await;
    let dinner_on = |day| {
        let (db, staff) = (&db, &staff);
        async move { seatings_on(db, staff, day).await.unwrap().pop().unwrap() }
    };

    let before_spring = dinner_on(date(2027, 3, 20)).await;
    let spring = dinner_on(date(2027, 3, 27)).await; // clocks go forward that night
    let summer = dinner_on(date(2027, 4, 3)).await;
    let autumn = dinner_on(date(2027, 10, 30)).await; // clocks go back that night

    assert_eq!(before_spring.starts, utc("2027-03-20T18:00:00Z"));
    assert_eq!(spring.starts, utc("2027-03-27T18:00:00Z"));
    // 01:00 on Sunday is still winter time: the clocks jump at 02:00.
    assert_eq!(spring.ends, utc("2027-03-28T00:00:00Z"));
    assert_eq!(summer.starts, utc("2027-04-03T17:00:00Z"));
    assert_eq!(autumn.starts, utc("2027-10-30T17:00:00Z"));
    assert_eq!(autumn.ends, utc("2027-10-30T23:00:00Z"));
    for d in [before_spring, spring, summer, autumn] {
        // 19:00 to 01:00 is six hours: the changes happen at 02:00 and 03:00.
        assert_eq!(
            d.ends.duration_since(d.starts),
            SignedDuration::from_hours(6)
        );
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn seatings_of_a_day_cannot_overlap(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, _) = restaurant(&db).await;
    let early_dinner = seating("Dîner", time(14, 0, 0, 0), time(18, 0, 0, 0));
    assert!(matches!(
        set_weekly_seatings(&db, &manager, Weekday::Friday, vec![lunch(), early_dinner]).await,
        Err(SetupError::Invalid(_))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn only_managers_change_the_weekly_schedule(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, staff) = restaurant(&db).await;
    assert!(matches!(
        set_weekly_seatings(&db, &staff, Weekday::Friday, vec![lunch()]).await,
        Err(SetupError::Forbidden)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_close_a_date_range_and_open_it_again(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, staff) = restaurant(&db).await;
    pilot_week(&db, &manager).await;
    let holiday = add_exception(
        &db,
        &staff,
        date(2027, 8, 1),
        date(2027, 8, 21),
        vec![],
        Some("Congés"),
    )
    .await
    .unwrap();

    assert!(names_on(&db, &staff, date(2027, 8, 6)).await.is_empty());
    assert_eq!(
        names_on(&db, &staff, date(2027, 8, 27)).await,
        ["Déjeuner", "Dîner"]
    );

    remove_exception(&db, &staff, holiday).await.unwrap();
    assert_eq!(
        names_on(&db, &staff, date(2027, 8, 6)).await,
        ["Déjeuner", "Dîner"]
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_exception_can_offer_different_seatings(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, staff) = restaurant(&db).await;
    pilot_week(&db, &manager).await;
    let reveillon = seating("Réveillon", time(19, 30, 0, 0), time(3, 0, 0, 0));
    add_exception(
        &db,
        &staff,
        date(2027, 12, 31),
        date(2027, 12, 31),
        vec![reveillon],
        None,
    )
    .await
    .unwrap();

    let nye = seatings_on(&db, &staff, date(2027, 12, 31)).await.unwrap();
    assert_eq!(nye.len(), 1);
    assert_eq!(nye[0].ends, utc("2028-01-01T02:00:00Z"));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn exceptions_cannot_overlap(pool: PgPool) {
    // Q69 (b): refused, rather than one silently winning.
    let db = Db::from_pool(pool);
    let (_, staff) = restaurant(&db).await;
    add_exception(
        &db,
        &staff,
        date(2027, 8, 1),
        date(2027, 8, 21),
        vec![],
        None,
    )
    .await
    .unwrap();
    let event = seating("Privé", time(19, 0, 0, 0), time(23, 0, 0, 0));
    assert!(matches!(
        add_exception(
            &db,
            &staff,
            date(2027, 8, 15),
            date(2027, 8, 15),
            vec![event],
            None
        )
        .await,
        Err(SetupError::Invalid(_))
    ));
    // Touching ranges are fine.
    add_exception(
        &db,
        &staff,
        date(2027, 8, 22),
        date(2027, 8, 22),
        vec![],
        None,
    )
    .await
    .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn seating_names_need_the_default_language(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, _) = restaurant(&db).await;
    let english_only = Seating::new(
        Translated::of([("en", "Lunch")]),
        time(12, 0, 0, 0),
        None,
        time(14, 0, 0, 0),
    )
    .unwrap();
    assert!(matches!(
        set_weekly_seatings(&db, &manager, Weekday::Friday, vec![english_only]).await,
        Err(SetupError::Invalid(_))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn one_restaurants_schedule_never_reaches_another(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (marie, _) = restaurant(&db).await;
    let (jan, _) = restaurant(&db).await;
    pilot_week(&db, &marie).await;
    let closed = add_exception(
        &db,
        &marie,
        date(2027, 1, 15),
        date(2027, 1, 15),
        vec![],
        None,
    )
    .await
    .unwrap();

    assert!(names_on(&db, &jan, date(2027, 1, 16)).await.is_empty());
    assert!(matches!(
        remove_exception(&db, &jan, closed).await,
        Err(SetupError::NotFound(_))
    ));
    // Jan may use the same dates: exceptions only conflict within a Restaurant.
    add_exception(
        &db,
        &jan,
        date(2027, 1, 15),
        date(2027, 1, 15),
        vec![],
        None,
    )
    .await
    .unwrap();
    assert!(unisolated_tables(&db).await.unwrap().is_empty());
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_close_one_seating_of_a_day(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, staff) = restaurant(&db).await;
    pilot_week(&db, &manager).await;
    let friday = date(2027, 1, 15);
    let dinner = time(19, 0, 0, 0);

    close_seating(&db, &staff, friday, dinner, Some("Privatisation"))
        .await
        .unwrap();
    assert_eq!(names_on(&db, &staff, friday).await, ["Déjeuner"]);
    assert_eq!(
        names_on(&db, &staff, date(2027, 1, 22)).await,
        ["Déjeuner", "Dîner"],
        "only that Friday"
    );
    // Then lunch too: the same one-day Exception, now closed all day.
    close_seating(&db, &staff, friday, time(12, 0, 0, 0), None)
        .await
        .unwrap();
    assert!(names_on(&db, &staff, friday).await.is_empty());
    let listed = exceptions_from(&db, &staff, date(2027, 1, 1))
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].first, listed[0].last), (friday, friday));
    assert!(listed[0].seatings.is_empty());
    assert_eq!(
        listed[0].note.as_deref(),
        Some("Privatisation"),
        "the note stays"
    );

    // No Seating at that time; a day inside a longer Exception.
    assert!(matches!(
        close_seating(&db, &staff, date(2027, 1, 22), time(18, 0, 0, 0), None).await,
        Err(SetupError::NotFound(_))
    ));
    add_exception(
        &db,
        &staff,
        date(2027, 8, 1),
        date(2027, 8, 21),
        vec![lunch()],
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        close_seating(&db, &staff, date(2027, 8, 6), time(12, 0, 0, 0), None).await,
        Err(SetupError::Invalid(m)) if m.contains("2027-08-01 to 2027-08-21")
    ));
    // Listed from a date: the past ones drop off.
    let upcoming = exceptions_from(&db, &staff, date(2027, 2, 1))
        .await
        .unwrap();
    assert_eq!(
        upcoming.iter().map(|e| e.first).collect::<Vec<_>>(),
        [date(2027, 8, 1)]
    );
    assert_eq!(upcoming[0].seatings.len(), 1);
}
