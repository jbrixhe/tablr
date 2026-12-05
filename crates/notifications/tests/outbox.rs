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
    NewBooking, Source, book_online,
    changes::{Change, change_booking},
    create_booking,
    lifecycle::{cancel, cancel_seating, confirm, decline, expire_due, verify},
    manage::find,
};
use tablr_notifications::settings::{
    NotificationSettings, notification_settings, set_notification_settings,
};
use tablr_notifications::{
    mailer::{Email, MailError, Mailer},
    outbox::{Round, Settings, forget_sent, prepare_due, send_due},
};
use tablr_platform::{
    actor::{Actor, Privileged},
    db::Db,
};
use tablr_restaurants::SetupError;

const JOB: Privileged = Privileged::Job { name: "test" };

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
    deliver(&db, &inbox, friday_evening).await;
    let to: Vec<String> = inbox.take().into_iter().map(|e| e.to_address).collect();
    // Only Jan's reminder: Ann is already there.
    assert_eq!(to, ["jan@example.be"]);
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

/// The subjects that went out, in order.
fn subjects(inbox: &Inbox) -> Vec<String> {
    inbox.take().into_iter().map(|e| e.subject).collect()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_guest_hears_how_the_restaurant_answers(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    // Two requests (8 reaches the Approval Threshold): one accepted, one declined.
    let (accepted, _) = book_online(&db, &r.public, online(8, at(19, 30), marie()), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    inbox.take();
    confirm(&db, &r.staff, accepted.id, None, now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(
        email.subject,
        "Votre réservation chez Chez Marie est confirmée"
    );
    assert!(email.text.contains("Bonne nouvelle"), "{}", email.text);

    let mut saturday = online(8, at(19, 30), ann());
    saturday.date = FRIDAY.tomorrow().unwrap();
    let (declined, _) = book_online(&db, &r.public, saturday, now()).await.unwrap();
    decline(&db, &r.staff, declined.id, now()).await.unwrap();
    deliver(&db, &inbox, now()).await;
    let sent = inbox.take();
    let email = sent.last().unwrap();
    assert_eq!(
        email.subject,
        "Votre demande chez Chez Marie n'a pas pu être acceptée"
    );
    // Over: the button books again, without the Manage Link.
    assert!(email.text.contains(&format!(
        "Réserver une autre date: https://book.example.be/book/{}?lang=fr\n",
        r.public.restaurant
    )));
    assert!(!email.text.contains("#manage="));

    // A request nobody answers is declined by Tablr, and the Guest told.
    let mut sunday = online(8, at(19, 30), ann());
    sunday.date = FRIDAY.tomorrow().unwrap().tomorrow().unwrap();
    book_online(&db, &r.public, sunday, now()).await.unwrap();
    let next_day = now() + SignedDuration::from_hours(25);
    expire_due(&db, &JOB, next_day).await.unwrap();
    deliver(&db, &inbox, next_day).await;
    assert_eq!(
        subjects(&inbox).last().unwrap(),
        "Votre demande chez Chez Marie n'a pas pu être acceptée"
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn changes_and_cancellations_are_told_to_the_guest(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    let (b, _) = book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    inbox.take();
    let later = |h, m| Change {
        arrival: Some(at(h, m)),
        ..Change::default()
    };

    change_booking(&db, &r.public, b.id, later(20, 0), now())
        .await
        .unwrap();
    change_booking(&db, &r.staff, b.id, later(20, 30), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    let sent = inbox.take();
    assert_eq!(sent.len(), 2);
    assert!(sent[0].text.contains("Votre modification est enregistrée"));
    assert!(
        sent[1]
            .text
            .contains("Le restaurant a modifié votre réservation")
    );
    // Rendered when told, with the Booking as it then was.
    assert!(sent[1].text.contains("à 20:30"), "{}", sent[1].text);
    assert!(sent[1].text.contains("#manage="));

    cancel(&db, &r.public, b.id, now()).await.unwrap();
    deliver(&db, &inbox, now()).await;
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(
        email.subject,
        "Votre réservation chez Chez Marie est annulée"
    );
    assert!(email.text.contains("Votre réservation est bien annulée."));

    // The Restaurant closes the Seating: its Guests are told.
    book_online(&db, &r.public, online(2, at(19, 30), ann()), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    inbox.take();
    let starts: Timestamp = "2027-01-15T18:00:00Z".parse().unwrap();
    cancel_seating(&db, &r.staff, FRIDAY, starts, now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(email.to_address, "ann@example.be");
    assert!(
        email.text.contains("le restaurant a dû annuler"),
        "{}",
        email.text
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_unconfirmed_ai_assistant_booking_lapses_with_a_word(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    let new = NewBooking {
        source: Source::AiAssistant,
        ..online(2, at(19, 30), marie())
    };
    book_online(&db, &r.public, new, now()).await.unwrap();
    let later = now() + SignedDuration::from_mins(16);
    expire_due(&db, &JOB, later).await.unwrap();
    deliver(&db, &inbox, later).await;
    assert_eq!(
        subjects(&inbox),
        [
            "Confirmez votre réservation chez Chez Marie",
            "Votre réservation chez Chez Marie n'a pas été confirmée",
        ]
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn guests_are_reminded_once_a_day_ahead(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    // Friday 19:30 in Brussels is 18:30 UTC.
    let (_, token) = book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    inbox.take();

    let thursday = |h| -> Timestamp { format!("2027-01-14T{h}:00:00Z").parse().unwrap() };
    deliver(&db, &inbox, thursday(18)).await;
    assert_eq!(subjects(&inbox), Vec::<String>::new());
    deliver(&db, &inbox, thursday(19)).await;
    let [email] = &inbox.take()[..] else {
        panic!("one email")
    };
    assert_eq!(email.subject, "Rappel : votre réservation chez Chez Marie");
    assert!(email.text.contains("Modifier ou annuler: https://"));
    deliver(&db, &inbox, thursday(20)).await;
    assert_eq!(subjects(&inbox), Vec::<String>::new());

    // Moved to Saturday after the reminder: reminded again on Friday.
    let (id, _) = find(&db, &r.public, &token).await.unwrap();
    let saturday = Change {
        date: FRIDAY.tomorrow().ok(),
        ..Change::default()
    };
    change_booking(&db, &r.public, id, saturday, thursday(20))
        .await
        .unwrap();
    let friday: Timestamp = "2027-01-15T19:00:00Z".parse().unwrap();
    deliver(&db, &inbox, friday).await;
    assert_eq!(
        subjects(&inbox),
        [
            "Votre réservation chez Chez Marie a été modifiée",
            "Rappel : votre réservation chez Chez Marie",
        ]
    );

    // Booked the day before: the confirmation is reminder enough (D44).
    book_online(&db, &r.public, online(2, at(20, 0), ann()), now())
        .await
        .unwrap();
    sqlx::query("UPDATE bookings SET created_at = '2027-01-14T08:00:00Z' WHERE status = 'confirmed' AND arrival_at = '2027-01-15T19:00:00Z'")
        .execute(&pool)
        .await
        .unwrap();
    deliver(&db, &inbox, thursday(21)).await;
    assert_eq!(
        subjects(&inbox),
        ["Votre réservation chez Chez Marie est confirmée"]
    );
}

/// The Restaurant's emails go to `salle@chezmarie.be`, as `chose`.
async fn send_restaurant_emails(db: &Db, r: &Restaurant, chose: NotificationSettings) {
    let settings = NotificationSettings {
        email: Some("Salle@ChezMarie.be".into()),
        ..chose
    };
    set_notification_settings(db, &r.manager, settings)
        .await
        .unwrap();
}

/// What went to the Restaurant: subjects, in order.
fn to_restaurant(sent: &[Email]) -> Vec<String> {
    sent.iter()
        .filter(|e| e.to_address == "salle@chezmarie.be")
        .map(|e| e.subject.clone())
        .collect()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_restaurant_hears_what_guests_did(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    send_restaurant_emails(&db, &r, NotificationSettings::default()).await;

    let (b, _) = book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    let sent = inbox.take();
    assert_eq!(
        to_restaurant(&sent),
        ["Nouvelle réservation – Marie Dubois, vendredi 15 janvier 2027 à 19:30, 2 personnes"]
    );
    let email = sent
        .iter()
        .find(|e| e.to_address == "salle@chezmarie.be")
        .unwrap();
    assert_eq!(email.from_name, "Tablr");
    assert_eq!(email.reply_to.as_deref(), Some("marie@example.be"));
    assert!(email.text.contains("+32475123456"), "{}", email.text);
    assert!(email.text.contains("Réservée en ligne"));
    // Never the Guest's Manage Link.
    assert!(!email.text.contains("#manage="));

    // What Staff do themselves is not emailed back to them.
    create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    let change = Change {
        arrival: Some(at(20, 0)),
        ..Change::default()
    };
    change_booking(&db, &r.public, b.id, change, now())
        .await
        .unwrap();
    cancel(&db, &r.public, b.id, now()).await.unwrap();
    deliver(&db, &inbox, now()).await;
    assert_eq!(
        to_restaurant(&inbox.take()),
        [
            "Réservation modifiée – Marie Dubois, vendredi 15 janvier 2027 à 20:00, 2 personnes",
            "Réservation annulée – Marie Dubois, vendredi 15 janvier 2027 à 20:00, 2 personnes",
        ]
    );

    // A Restaurant that wants none of these gets none.
    let quiet = NotificationSettings {
        new_bookings: false,
        changes: false,
        cancellations: false,
        ..NotificationSettings::default()
    };
    send_restaurant_emails(&db, &r, quiet).await;
    let (b, _) = book_online(&db, &r.public, online(2, at(19, 30), ann()), now())
        .await
        .unwrap();
    cancel(&db, &r.public, b.id, now()).await.unwrap();
    deliver(&db, &inbox, now()).await;
    assert_eq!(to_restaurant(&inbox.take()), Vec::<String>::new());
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn requests_always_reach_the_restaurant_and_are_recalled(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    let quiet = NotificationSettings {
        new_bookings: false,
        changes: false,
        cancellations: false,
        morning_summary: false,
        ..NotificationSettings::default()
    };
    send_restaurant_emails(&db, &r, quiet).await;

    // 8 reaches the Approval Threshold; declined unanswered Monday 10:00.
    book_online(&db, &r.public, online(8, at(19, 30), marie()), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    let sent = inbox.take();
    assert_eq!(
        to_restaurant(&sent),
        ["Demande à accepter – Marie Dubois, vendredi 15 janvier 2027 à 19:30, 8 personnes"]
    );
    let email = sent
        .iter()
        .find(|e| e.to_address == "salle@chezmarie.be")
        .unwrap();
    assert!(
        email
            .text
            .contains("Sans réponse avant lundi 11 janvier 2027 à 10:00"),
        "{}",
        email.text
    );

    let monday =
        |h: i8, m: i8| -> Timestamp { format!("2027-01-11T{h:02}:{m:02}:00Z").parse().unwrap() };
    deliver(&db, &inbox, monday(7, 59)).await;
    assert_eq!(to_restaurant(&inbox.take()), Vec::<String>::new());
    deliver(&db, &inbox, monday(8, 1)).await;
    assert_eq!(
        to_restaurant(&inbox.take()),
        [
            "Rappel : demande à accepter – Marie Dubois, vendredi 15 janvier 2027 à 19:30, 8 personnes"
        ]
    );
    deliver(&db, &inbox, monday(8, 30)).await;
    assert_eq!(to_restaurant(&inbox.take()), Vec::<String>::new());

    expire_due(&db, &JOB, monday(9, 0)).await.unwrap();
    deliver(&db, &inbox, monday(9, 0)).await;
    assert_eq!(
        to_restaurant(&inbox.take()),
        [
            "Demande refusée faute de réponse – Marie Dubois, vendredi 15 janvier 2027 à 19:30, 8 personnes"
        ]
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_morning_summary_lists_the_day_once(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    send_restaurant_emails(&db, &r, NotificationSettings::default()).await;
    let mut request = online(8, at(20, 0), ann());
    request.note = Some("Anniversaire".into());
    book_online(&db, &r.public, request, now()).await.unwrap();
    book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    deliver(&db, &inbox, now()).await;
    inbox.take();

    let friday = |h: i8| -> Timestamp { format!("2027-01-15T{h:02}:30:00Z").parse().unwrap() };
    // 07:30 in Brussels: too early.
    deliver(&db, &inbox, friday(6)).await;
    assert_eq!(to_restaurant(&inbox.take()), Vec::<String>::new());
    deliver(&db, &inbox, friday(7)).await;
    let sent = inbox.take();
    assert_eq!(
        to_restaurant(&sent),
        ["Aujourd'hui chez Chez Marie : 3 réservations, 12 personnes"]
    );
    let summary = &sent[0].text;
    assert!(summary.contains("vendredi 15 janvier 2027"), "{summary}");
    assert!(
        summary.contains("1 demande attend votre réponse."),
        "{summary}"
    );
    assert!(
        summary.contains(
            "Dîner\n19:00 · — · 2 personnes\n19:30 · Marie Dubois · 2 personnes\n20:00 · Ann Claes · 8 personnes · à accepter · « Anniversaire »"
        ),
        "{summary}"
    );
    // Once a day.
    deliver(&db, &inbox, friday(8)).await;
    assert_eq!(to_restaurant(&inbox.take()), Vec::<String>::new());

    // Nothing on a day without Bookings.
    let saturday: Timestamp = "2027-01-16T07:30:00Z".parse().unwrap();
    deliver(&db, &inbox, saturday).await;
    assert_eq!(to_restaurant(&inbox.take()), Vec::<String>::new());
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn only_a_confirmed_manager_chooses_where_emails_go(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    assert_eq!(
        notification_settings(&db, &r.staff).await.unwrap(),
        NotificationSettings::default()
    );
    let elsewhere = NotificationSettings {
        email: Some("someone@example.com".into()),
        ..NotificationSettings::default()
    };
    assert!(matches!(
        set_notification_settings(&db, &r.staff, elsewhere.clone()).await,
        Err(SetupError::Forbidden)
    ));
    let unconfirmed = Actor {
        confirmed: false,
        ..r.manager
    };
    assert!(matches!(
        set_notification_settings(&db, &unconfirmed, elsewhere.clone()).await,
        Err(SetupError::NeedsConfirmation)
    ));
    let bad = NotificationSettings {
        email: Some("not an address".into()),
        ..NotificationSettings::default()
    };
    assert!(matches!(
        set_notification_settings(&db, &r.manager, bad).await,
        Err(SetupError::Invalid(_))
    ));
    set_notification_settings(&db, &r.manager, elsewhere.clone())
        .await
        .unwrap();
    assert_eq!(
        notification_settings(&db, &r.staff).await.unwrap(),
        elsewhere
    );
    let logged: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'notifications.changed'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(logged, 1);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn sent_emails_are_forgotten_after_30_days(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let inbox = Inbox::default();
    book_online(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert_eq!(deliver(&db, &inbox, now()).await.sent, 1);
    inbox.take();

    let days = |n: i64| {
        now()
            .checked_add(SignedDuration::from_hours(24 * n))
            .unwrap()
    };
    assert_eq!(forget_sent(&db, days(29)).await.unwrap(), 0);
    assert_eq!(forget_sent(&db, days(31)).await.unwrap(), 1);
    // Forgetting it does not send it again.
    assert_eq!(deliver(&db, &inbox, days(31)).await.sent, 0);
    assert!(inbox.take().is_empty());
}
