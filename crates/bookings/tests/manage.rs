//! A Guest's private link to their Booking, and what Guests may choose.

mod common;

use common::*;
use sqlx::PgPool;
use tablr_availability::Offer;
use tablr_bookings::{
    BookingError, NewBooking, Source, Status, book_online,
    changes::{Change, change_booking},
    create_booking,
    lifecycle::cancel,
    manage::{ManageToken, by_token, find},
    offers,
};
use tablr_platform::db::Db;

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_link_opens_only_that_booking(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let (booked, token) = book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert_eq!(by_token(&db, &r.public, &token).await.unwrap(), booked);
    assert!(!format!("{token:?}").contains(token.as_str()));

    let forged = ManageToken::from_presented("not-a-token");
    assert!(matches!(
        by_token(&db, &r.public, &forged).await,
        Err(BookingError::NotFound)
    ));
    // Another Restaurant does not know the token.
    let other = restaurant(&db, SALLE).await;
    assert!(matches!(
        by_token(&db, &other.public, &token).await,
        Err(BookingError::NotFound)
    ));
    // Staff work with Booking ids, not Guests' links.
    assert!(matches!(
        by_token(&db, &r.staff, &token).await,
        Err(BookingError::Forbidden)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guest_changes_and_cancels_through_the_link(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let (_, token) = book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    let (id, _) = find(&db, &r.public, &token).await.unwrap();
    let changed = change_booking(
        &db,
        &r.public,
        id,
        Change {
            arrival: Some(at(20, 0)),
            ..Change::default()
        },
        now(),
    )
    .await
    .unwrap();
    assert_eq!(changed.status, Status::Confirmed);
    let cancelled = cancel(&db, &r.public, id, now()).await.unwrap();
    assert_eq!(cancelled.status, Status::Cancelled);
    assert_eq!(
        by_token(&db, &r.public, &token).await.unwrap().status,
        Status::Cancelled
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn only_guests_book_online(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    assert!(matches!(
        book_online(&db, &r.staff, online(2, at(19, 30), marie()), now()).await,
        Err(BookingError::Forbidden)
    ));
    // An AI Assistant's Booking gets a link too; it stays Unverified.
    let (b, _) = book_online(
        &db,
        &r.public,
        NewBooking {
            source: Source::AiAssistant,
            ..online(2, at(19, 30), marie())
        },
        now(),
    )
    .await
    .unwrap();
    assert_eq!(b.status, Status::Unverified);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn guests_see_the_arrival_times_and_what_is_left(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let day = FRIDAY;
    let before = offers(&db, &r.public, day, 2, None, now()).await.unwrap();
    assert!(!before.is_empty());
    assert!(before.iter().all(|s| !s.arrival_times.is_empty()));
    assert!(matches!(
        before[0].offer,
        Offer::Tables {
            needs_approval: false,
            ..
        }
    ));

    // Fill every Table of the dinner Seating with Staff Bookings for 2.
    while create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .is_ok()
    {}
    let after = offers(&db, &r.public, day, 2, None, now()).await.unwrap();
    assert!(
        after.iter().all(|s| matches!(s.offer, Offer::Full)),
        "{after:?}"
    );
    assert!(matches!(
        offers(&db, &r.public, day, 0, None, now()).await,
        Err(BookingError::Refused(_))
    ));
}
