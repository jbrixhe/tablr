//! From a Booking to the Guest's inbox: each event is told once, with the
//! Guest's Manage Link, and a failing mail server is tried again.

#[path = "../../bookings/tests/common/mod.rs"]
mod common;

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use common::*;
use jiff::{SignedDuration, Timestamp};
use sqlx::PgPool;
use tablr_bookings::{
    NewBooking, Source, book_online, create_booking, lifecycle::verify, manage::find,
};
use tablr_notifications::{
    mailer::{Email, MailError, Mailer},
    outbox::{Round, Settings, prepare_due, send_due},
};
use tablr_platform::db::Db;

#[derive(Default)]
struct Inbox {
    received: Mutex<Vec<Email>>,
    down: AtomicBool,
}

impl Mailer for Inbox {
    async fn send(&self, email: &Email) -> Result<(), MailError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(MailError("connection refused".into()));
        }
        self.received.lock().unwrap().push(email.clone());
        Ok(())
    }
}

impl Inbox {
    fn take(&self) -> Vec<Email> {
        std::mem::take(&mut self.received.lock().unwrap())
    }
}

fn settings() -> Settings {
    Settings {
        public_url: "https://book.example.be/".into(),
    }
}

/// Prepares and sends everything due `now`.
async fn deliver(db: &Db, inbox: &Inbox, now: Timestamp) -> Round {
    prepare_due(db, &settings(), now).await.unwrap();
    send_due(db, inbox, now).await.unwrap()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guest_gets_one_confirmation_with_their_manage_link(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    let (_, token) = book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();

    assert_eq!(deliver(&db, &inbox, now()).await.sent, 1);
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(email.to_address, "marie@example.be");
    assert_eq!(email.from_name, "Chez Marie");
    assert_eq!(
        email.subject,
        "Votre réservation chez Chez Marie est confirmée"
    );
    let link = format!(
        "https://book.example.be/book/{}?lang=fr#manage={}",
        r.public.restaurant,
        token.as_str()
    );
    assert!(
        email.text.contains("vendredi 15 janvier 2027"),
        "{}",
        email.text
    );
    assert!(
        email.text.contains("à 19:30 · 2 personnes"),
        "{}",
        email.text
    );
    assert!(email.text.contains(&format!("Modifier ou annuler: {link}")));
    assert!(email.html.contains(&format!(r#"href="{link}""#)));

    // Told once: nothing more on the next rounds.
    assert_eq!(deliver(&db, &inbox, now()).await, Round::default());
    // Sent emails no longer hold the link.
    let kept: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT html, body FROM emails")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(kept, vec![(None, None)]);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_ai_assistant_booking_asks_the_guest_to_confirm(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    let new = NewBooking {
        source: Source::AiAssistant,
        ..online(2, at(19, 30), marie())
    };
    let (_, token) = book_online(&db, &r.public, new, now()).await.unwrap();
    deliver(&db, &inbox, now()).await;
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(email.subject, "Confirmez votre réservation chez Chez Marie");
    // 15 minutes from 10:00 in Brussels.
    assert!(email.text.contains("avant 10:15"), "{}", email.text);
    assert!(email.text.contains("Confirmer ma réservation: https://"));

    // The Guest confirms from the link: now the confirmation.
    let (id, _) = find(&db, &r.public, &token).await.unwrap();
    verify(&db, &r.public, id, now()).await.unwrap();
    deliver(&db, &inbox, now()).await;
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(
        email.subject,
        "Votre réservation chez Chez Marie est confirmée"
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_request_tells_the_guest_the_restaurant_will_answer(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    // 8 reaches the Approval Threshold.
    book_online(&db, &r.public, online(8, at(19, 30), marie()), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(
        email.subject,
        "Votre demande de réservation chez Chez Marie"
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_bookings_email_guests_who_gave_an_address(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    // A walk-in without details, and one by phone without an email address.
    create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    let no_email = tablr_guests::Details {
        email: None,
        ..marie()
    };
    create_booking(&db, &r.staff, online(2, at(19, 0), no_email), now())
        .await
        .unwrap();
    assert_eq!(deliver(&db, &inbox, now()).await.sent, 0);

    // By phone with an email address: confirmed, with a Manage Link (D40).
    let jan = tablr_guests::Details {
        name: "Jan Peeters".into(),
        email: Some("jan@example.be".into()),
        phone: None,
    };
    create_booking(&db, &r.staff, online(2, at(20, 0), jan), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(email.to_address, "jan@example.be");
    assert!(email.text.contains("#manage="));

    // A Booking recorded once the Guest is there tells nobody.
    let friday_evening: Timestamp = "2027-01-15T18:30:00Z".parse().unwrap();
    let ann = tablr_guests::Details {
        name: "Ann".into(),
        email: Some("ann@example.be".into()),
        phone: None,
    };
    create_booking(&db, &r.staff, online(2, at(19, 30), ann), friday_evening)
        .await
        .unwrap();
    assert_eq!(deliver(&db, &inbox, friday_evening).await.sent, 0);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn emails_go_to_the_address_given_for_the_booking(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    // Same phone, so the same Guest: but this Booking was made by Marc,
    // with his own address.
    let marc = tablr_guests::Details {
        name: "Marc Dubois".into(),
        email: Some("marc@example.be".into()),
        ..marie()
    };
    let mut other_day = online(2, at(19, 30), marc);
    other_day.date = FRIDAY.tomorrow().unwrap();
    book_online(&db, &r.public, other_day, now()).await.unwrap();
    deliver(&db, &inbox, now()).await;
    let sent: Vec<(String, String)> = inbox
        .take()
        .into_iter()
        .map(|e| (e.to_address, e.text.lines().next().unwrap().to_owned()))
        .collect();
    assert_eq!(
        sent,
        [
            ("marie@example.be".into(), "Bonjour Marie Dubois,".into()),
            ("marc@example.be".into(), "Bonjour Marc Dubois,".into()),
        ]
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_failing_mail_server_is_tried_again_then_given_up(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    inbox.down.store(true, Ordering::SeqCst);
    let round = deliver(&db, &inbox, now()).await;
    assert_eq!(round.failed, 1);
    // Not again before its time…
    let soon = now() + SignedDuration::from_secs(30);
    assert_eq!(send_due(&db, &inbox, soon).await.unwrap(), Round::default());
    // …then sent once the server is back.
    inbox.down.store(false, Ordering::SeqCst);
    let later = now() + SignedDuration::from_mins(1);
    assert_eq!(send_due(&db, &inbox, later).await.unwrap().sent, 1);

    // Another that never gets through: Tablr stops after six attempts.
    book_online(&db, &r.public, online(2, at(20, 0), ann()), now())
        .await
        .unwrap();
    inbox.down.store(true, Ordering::SeqCst);
    prepare_due(&db, &settings(), now()).await.unwrap();
    let mut at = now();
    let mut total = Round::default();
    for _ in 0..8 {
        let round = send_due(&db, &inbox, at).await.unwrap();
        total.failed += round.failed;
        total.given_up += round.given_up;
        at += SignedDuration::from_hours(5);
    }
    assert_eq!((total.failed, total.given_up), (5, 1));
    let left: Option<String> =
        sqlx::query_scalar("SELECT html FROM emails WHERE given_up_at IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, None);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn tablr_itself_cannot_read_emails_or_manage_links(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    for table in ["emails", "manage_links", "booking_events"] {
        let mut tx = db.begin(&r.manager).await.unwrap();
        let err = sqlx::query(&format!("SELECT * FROM {table}"))
            .fetch_all(&mut *tx)
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("permission denied"),
            "{table}: {err}"
        );
    }
}

fn ann() -> tablr_guests::Details {
    tablr_guests::Details {
        name: "Ann Claes".into(),
        email: Some("ann@example.be".into()),
        phone: Some("0476 00 00 00".into()),
    }
}
