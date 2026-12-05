//! From the outbox to the Guest's inbox, in two steps the server runs every
//! few seconds:
//!
//! 1. [`prepare_due`] turns each new Booking event into the emails it calls
//!    for, written to `emails` in the same transaction that marks the event
//!    handled: each event is told once.
//! 2. [`send_due`] sends the queued emails, trying again later when the mail
//!    server fails, and clears an email's content once it is sent.

use jiff::{SignedDuration, Timestamp};
use tablr_bookings::{
    BookingError, BookingId, Status,
    events::{By, Event},
    lifecycle,
};
use tablr_platform::{
    actor::{Actor, Privileged, RestaurantId, Who},
    db::{Db, Tx},
    id,
};
use tablr_restaurants::{SetupError, layout::restaurant, profile::profile};

use jiff::tz::TimeZone;
use sqlx::types::Json;
use tablr_restaurants::text::Translated;

use crate::{
    guest::{About, GuestEmail, render},
    mailer::{Email, Mailer},
    restaurant::{Booker, RestaurantEmail, SummaryLine, render_booking, render_summary},
    settings::NotificationSettings,
};

id!(
    /// A queued email.
    EmailId
);

/// Guests are reminded this long before they arrive…
const REMIND_BEFORE: SignedDuration = SignedDuration::from_hours(24);
/// …unless they booked this close to arriving: the confirmation is fresh (D44).
const NO_REMINDER_WITHIN: SignedDuration = SignedDuration::from_hours(36);

/// A request still waiting this long before Tablr declines it is recalled
/// to the Restaurant, if it had at least twice as long to answer.
const REQUEST_REMINDER_BEFORE: SignedDuration = SignedDuration::from_hours(1);
/// The morning summary goes out from 08:00 until 11:00, Restaurant time.
const SUMMARY_FROM_HOUR: i8 = 8;
const SUMMARY_UNTIL_HOUR: i8 = 11;

/// Events handled, and emails sent, per round at most.
const BATCH: i64 = 50;
/// How long to wait after each failed attempt; then Tablr gives up.
const RETRY_AFTER: [SignedDuration; 5] = [
    SignedDuration::from_mins(1),
    SignedDuration::from_mins(5),
    SignedDuration::from_mins(15),
    SignedDuration::from_hours(1),
    SignedDuration::from_hours(4),
];

#[derive(Debug, thiserror::Error)]
pub enum NotifyError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Setup(#[from] SetupError),
    #[error(transparent)]
    Booking(#[from] BookingError),
}

/// What [`prepare_due`] needs to know about Tablr.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Where Guests open their Manage Link, e.g. `https://book.tablr.be`.
    pub public_url: String,
}

/// Turns new Booking events into queued emails, and queues the reminders
/// that are due. Returns how many emails it queued.
pub async fn prepare_due(
    db: &Db,
    settings: &Settings,
    now: Timestamp,
) -> Result<usize, NotifyError> {
    let mut tx = db.begin_privileged(&Privileged::Outbox).await?;
    type EventRow = (uuid::Uuid, RestaurantId, BookingId, String, String, String);
    let events: Vec<EventRow> = sqlx::query_as(
        "SELECT id, restaurant_id, booking_id, kind, by, status FROM booking_events
         WHERE handled_at IS NULL
         ORDER BY created_at
         LIMIT $1
         FOR UPDATE SKIP LOCKED",
    )
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;

    let mut queued = 0;
    for (event_id, restaurant_id, booking_id, kind, by, status) in events {
        let (Some(event), Some(by), Some(status)) =
            (Event::parse(&kind), By::parse(&by), Status::parse(&status))
        else {
            tracing::warn!(%event_id, kind, "an event Tablr cannot read: skipped");
            continue;
        };
        if let Some(email) = GuestEmail::after(event, by, status)
            && let Some(e) =
                guest_email(db, settings, restaurant_id, booking_id, email, now).await?
        {
            queue(
                &mut tx,
                restaurant_id,
                Some(booking_id),
                email.kind(),
                &e,
                now,
            )
            .await?;
            queued += 1;
        }
        let to = recipient(&mut tx, restaurant_id).await?;
        if let Some((address, chose)) = &to
            && let Some(email) = RestaurantEmail::after(event, by, status, chose)
        {
            let e = restaurant_email(
                db,
                &mut tx,
                settings,
                restaurant_id,
                booking_id,
                email,
                address,
            )
            .await?;
            queue(
                &mut tx,
                restaurant_id,
                Some(booking_id),
                email.kind(),
                &e,
                now,
            )
            .await?;
            queued += 1;
        }
        sqlx::query("UPDATE booking_events SET handled_at = $2::timestamptz WHERE id = $1")
            .bind(event_id)
            .bind(now.to_string())
            .execute(&mut *tx)
            .await?;
    }

    // Confirmed Bookings a day ahead, reminded once for their arrival time:
    // again only if moved after the reminder.
    let due: Vec<(RestaurantId, BookingId)> = sqlx::query_as(
        "SELECT b.restaurant_id, b.id
         FROM bookings b
         JOIN manage_links l ON l.booking_id = b.id
         WHERE b.status = 'confirmed' AND b.outcome IS NULL AND l.email IS NOT NULL
           AND b.arrival_at > $1::timestamptz
           AND b.arrival_at <= $1::timestamptz + $2::interval
           AND b.created_at <= b.arrival_at - $3::interval
           AND NOT EXISTS (SELECT 1 FROM emails e
                           WHERE e.booking_id = b.id AND e.kind = 'guest.reminder'
                             AND e.created_at >= b.arrival_at - $2::interval)
         ORDER BY b.arrival_at
         LIMIT $4",
    )
    .bind(now.to_string())
    .bind(format!("{} seconds", REMIND_BEFORE.as_secs()))
    .bind(format!("{} seconds", NO_REMINDER_WITHIN.as_secs()))
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;
    for (restaurant_id, booking_id) in due {
        let email = GuestEmail::Reminder;
        if let Some(e) = guest_email(db, settings, restaurant_id, booking_id, email, now).await? {
            queue(
                &mut tx,
                restaurant_id,
                Some(booking_id),
                email.kind(),
                &e,
                now,
            )
            .await?;
            queued += 1;
        }
    }

    queued += request_reminders(db, &mut tx, settings, now).await?;
    queued += morning_summaries(db, &mut tx, settings, now).await?;
    tx.commit().await?;
    Ok(queued)
}

/// Where the Restaurant wants its emails and which, unless it has no address.
async fn recipient(
    tx: &mut Tx,
    restaurant_id: RestaurantId,
) -> Result<Option<(String, NotificationSettings)>, NotifyError> {
    type Row = (
        Option<String>,
        Option<bool>,
        Option<bool>,
        Option<bool>,
        Option<bool>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT coalesce(s.email, p.email), s.new_bookings, s.changes, s.cancellations,
                s.morning_summary
         FROM restaurants r
         LEFT JOIN notification_settings s ON s.restaurant_id = r.id
         LEFT JOIN restaurant_profiles p ON p.restaurant_id = r.id
         WHERE r.id = $1",
    )
    .bind(restaurant_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((Some(address), new_bookings, changes, cancellations, morning_summary)) = row else {
        return Ok(None);
    };
    let all = NotificationSettings::default();
    Ok(Some((
        address,
        NotificationSettings {
            email: None,
            new_bookings: new_bookings.unwrap_or(all.new_bookings),
            changes: changes.unwrap_or(all.changes),
            cancellations: cancellations.unwrap_or(all.cancellations),
            morning_summary: morning_summary.unwrap_or(all.morning_summary),
        },
    )))
}

/// The email to the Restaurant about one Booking. Replies go to the Guest.
async fn restaurant_email(
    db: &Db,
    tx: &mut Tx,
    settings: &Settings,
    restaurant_id: RestaurantId,
    booking_id: BookingId,
    email: RestaurantEmail,
    address: &str,
) -> Result<Email, NotifyError> {
    // The name and address given for the Booking, else the Guest's.
    type Row = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    );
    let (name, phone, guest_email, note, channel): Row = sqlx::query_as(
        "SELECT coalesce(l.name, g.name), g.phone, coalesce(l.email, g.email), b.note, b.channel
         FROM bookings b
         LEFT JOIN manage_links l ON l.booking_id = b.id
         LEFT JOIN guests g ON g.id = b.guest_id
         WHERE b.id = $1",
    )
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await?;
    let reader = reader(restaurant_id);
    let booking = lifecycle::booking(db, &reader, booking_id).await?;
    let restaurant = restaurant(db, &reader).await?;
    let who = Booker {
        name: name.unwrap_or_else(|| "—".into()),
        phone,
        email: guest_email,
        note,
        channel,
    };
    let (subject, content) =
        render_booking(email, &restaurant, &booking, &who, &app_link(settings));
    Ok(Email {
        from_name: "Tablr".into(),
        to_address: address.to_owned(),
        to_name: Some(restaurant.name.clone()),
        reply_to: who.email.clone(),
        subject,
        html: content.html(),
        text: content.text(),
    })
}

/// Requests still waiting an hour before Tablr declines them, recalled once.
async fn request_reminders(
    db: &Db,
    tx: &mut Tx,
    settings: &Settings,
    now: Timestamp,
) -> Result<usize, NotifyError> {
    let due: Vec<(RestaurantId, BookingId)> = sqlx::query_as(
        "SELECT b.restaurant_id, b.id FROM bookings b
         WHERE b.status = 'pending'
           AND b.expires_at > $1::timestamptz
           AND b.expires_at <= $1::timestamptz + $2::interval
           AND b.created_at <= b.expires_at - 2 * $2::interval
           AND NOT EXISTS (SELECT 1 FROM emails e
                           WHERE e.booking_id = b.id AND e.kind = 'restaurant.request_reminder')
         LIMIT $3",
    )
    .bind(now.to_string())
    .bind(format!("{} seconds", REQUEST_REMINDER_BEFORE.as_secs()))
    .bind(BATCH)
    .fetch_all(&mut **tx)
    .await?;
    let mut queued = 0;
    for (restaurant_id, booking_id) in due {
        let Some((address, _)) = recipient(tx, restaurant_id).await? else {
            continue;
        };
        let email = RestaurantEmail::RequestReminder;
        let e =
            restaurant_email(db, tx, settings, restaurant_id, booking_id, email, &address).await?;
        queue(tx, restaurant_id, Some(booking_id), email.kind(), &e, now).await?;
        queued += 1;
    }
    Ok(queued)
}

/// Each morning, each Restaurant that wants it gets the day's Bookings, once.
async fn morning_summaries(
    db: &Db,
    tx: &mut Tx,
    settings: &Settings,
    now: Timestamp,
) -> Result<usize, NotifyError> {
    let restaurants: Vec<(RestaurantId, String)> = sqlx::query_as(
        "SELECT r.id, r.time_zone FROM restaurants r
         LEFT JOIN notification_settings s ON s.restaurant_id = r.id
         WHERE coalesce(s.morning_summary, true)",
    )
    .fetch_all(&mut **tx)
    .await?;
    let mut queued = 0;
    for (restaurant_id, time_zone) in restaurants {
        let Ok(tz) = TimeZone::get(&time_zone) else {
            continue;
        };
        let local = now.to_zoned_datetime(tz);
        if !(SUMMARY_FROM_HOUR..SUMMARY_UNTIL_HOUR).contains(&local.hour()) {
            continue;
        }
        let today = local.date();
        let Ok(midnight) = local.start_of_day() else {
            continue;
        };
        let sent: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM emails WHERE restaurant_id = $1
                AND kind = 'restaurant.summary' AND created_at >= $2::timestamptz)",
        )
        .bind(restaurant_id)
        .bind(midnight.timestamp().to_string())
        .fetch_one(&mut **tx)
        .await?;
        if sent {
            continue;
        }
        let Some((address, _)) = recipient(tx, restaurant_id).await? else {
            continue;
        };
        type Row = (
            Json<Translated>,
            i64,
            Option<String>,
            i32,
            String,
            Option<String>,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT b.seating_name, (extract(epoch FROM b.arrival_at) * 1000000)::int8,
                    coalesce(l.name, g.name), b.party_size, b.status, b.note
             FROM bookings b
             LEFT JOIN manage_links l ON l.booking_id = b.id
             LEFT JOIN guests g ON g.id = b.guest_id
             WHERE b.restaurant_id = $1 AND b.seating_date = $2::date
               AND b.status IN ('confirmed', 'pending')
             ORDER BY b.seating_starts, b.arrival_at",
        )
        .bind(restaurant_id)
        .bind(today.to_string())
        .fetch_all(&mut **tx)
        .await?;
        let lines: Vec<SummaryLine> = rows
            .into_iter()
            .filter_map(|(seating, arrival, name, party_size, status, note)| {
                Some(SummaryLine {
                    seating: seating.0,
                    arrival_at: Timestamp::from_microsecond(arrival).ok()?,
                    name,
                    party_size,
                    pending: status == "pending",
                    note,
                })
            })
            .collect();
        let restaurant = restaurant(db, &reader(restaurant_id)).await?;
        let Some((subject, content)) =
            render_summary(&restaurant, today, &lines, &app_link(settings))
        else {
            continue;
        };
        let e = Email {
            from_name: "Tablr".into(),
            to_address: address,
            to_name: Some(restaurant.name.clone()),
            reply_to: None,
            subject,
            html: content.html(),
            text: content.text(),
        };
        queue(tx, restaurant_id, None, "restaurant.summary", &e, now).await?;
        queued += 1;
    }
    Ok(queued)
}

/// Where Staff open Tablr; the Staff app arrives in M6.
fn app_link(settings: &Settings) -> String {
    format!("{}/", settings.public_url.trim_end_matches('/'))
}

/// Reads what an email shows as that Restaurant sees it.
fn reader(restaurant: RestaurantId) -> Actor {
    Actor {
        restaurant,
        who: Who::Public,
        confirmed: false,
    }
}

async fn queue(
    tx: &mut Tx,
    restaurant_id: RestaurantId,
    booking_id: Option<BookingId>,
    kind: &str,
    e: &Email,
    now: Timestamp,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO emails (id, restaurant_id, booking_id, kind, to_address, to_name,
            from_name, reply_to, subject, html, body, created_at, next_attempt_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::timestamptz, $12::timestamptz)",
    )
    .bind(EmailId::new())
    .bind(restaurant_id)
    .bind(booking_id)
    .bind(kind)
    .bind(&e.to_address)
    .bind(&e.to_name)
    .bind(&e.from_name)
    .bind(&e.reply_to)
    .bind(&e.subject)
    .bind(&e.html)
    .bind(&e.text)
    .bind(now.to_string())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The email to the Guest, unless there is nobody to write to: no email
/// address, or a Booking whose time has come (a walk-in).
async fn guest_email(
    db: &Db,
    settings: &Settings,
    restaurant_id: RestaurantId,
    booking_id: BookingId,
    email: GuestEmail,
    now: Timestamp,
) -> Result<Option<Email>, NotifyError> {
    let mut tx = db.begin_privileged(&Privileged::Outbox).await?;
    // The name and address given for this Booking (D41), its language and
    // the link's token.
    type Row = (String, Option<String>, String, String);
    let row: Option<Row> = sqlx::query_as(
        "SELECT l.name, l.email, b.language, l.token
         FROM manage_links l
         JOIN bookings b ON b.id = l.booking_id
         WHERE l.booking_id = $1",
    )
    .bind(booking_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let Some((name, Some(address), language, token)) = row else {
        return Ok(None);
    };

    let reader = reader(restaurant_id);
    let booking = lifecycle::booking(db, &reader, booking_id).await?;
    if booking.arrival_at <= now {
        return Ok(None);
    }
    let restaurant = restaurant(db, &reader).await?;
    let profile = profile(db, &reader).await?;
    let booking_link = format!(
        "{}/book/{restaurant_id}?lang={language}",
        settings.public_url.trim_end_matches('/')
    );
    let manage_link = format!("{booking_link}#manage={token}");
    let about = About {
        restaurant: &restaurant,
        profile: &profile,
        booking: &booking,
        guest_name: &name,
        language: &language,
        manage_link: &manage_link,
        booking_link: &booking_link,
    };
    let (subject, content) = render(email, &about);
    Ok(Some(Email {
        from_name: restaurant.name.clone(),
        to_address: address,
        to_name: Some(name.clone()),
        reply_to: profile.email.clone(),
        subject,
        html: content.html(),
        text: content.text(),
    }))
}

/// What [`send_due`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Round {
    pub sent: usize,
    /// To be tried again later.
    pub failed: usize,
    /// Failed too often: Tablr stopped trying.
    pub given_up: usize,
}

/// Sends the queued emails that are due.
pub async fn send_due(db: &Db, mailer: &impl Mailer, now: Timestamp) -> Result<Round, NotifyError> {
    let mut tx = db.begin_privileged(&Privileged::Outbox).await?;
    type Row = (
        EmailId,
        String,
        String,
        Option<String>,
        String,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        i32,
    );
    let due: Vec<Row> = sqlx::query_as(
        "SELECT id, kind, to_address, to_name, from_name, reply_to, subject, html, body, attempts
         FROM emails
         WHERE sent_at IS NULL AND given_up_at IS NULL AND next_attempt_at <= $1::timestamptz
         ORDER BY next_attempt_at
         LIMIT $2
         FOR UPDATE SKIP LOCKED",
    )
    .bind(now.to_string())
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;

    let mut round = Round::default();
    for (id, kind, to_address, to_name, from_name, reply_to, subject, html, body, attempts) in due {
        let email = Email {
            from_name,
            to_address,
            to_name,
            reply_to,
            subject,
            html: html.unwrap_or_default(),
            text: body.unwrap_or_default(),
        };
        match mailer.send(&email).await {
            Ok(()) => {
                sqlx::query(
                    "UPDATE emails SET sent_at = $2::timestamptz, attempts = attempts + 1,
                        html = NULL, body = NULL, last_error = NULL
                     WHERE id = $1",
                )
                .bind(id)
                .bind(now.to_string())
                .execute(&mut *tx)
                .await?;
                round.sent += 1;
            }
            Err(error) => {
                // Never the address: it is the Guest's.
                tracing::warn!(email = %id, kind, %error, "could not send an email");
                let wait = RETRY_AFTER.get(attempts as usize);
                sqlx::query(
                    "UPDATE emails SET attempts = attempts + 1, last_error = $2,
                        next_attempt_at = coalesce($3::timestamptz, next_attempt_at),
                        given_up_at = CASE WHEN $3 IS NULL THEN $4::timestamptz END,
                        html = CASE WHEN $3 IS NULL THEN NULL ELSE html END,
                        body = CASE WHEN $3 IS NULL THEN NULL ELSE body END
                     WHERE id = $1",
                )
                .bind(id)
                .bind(error.to_string())
                .bind(wait.map(|w| (now + *w).to_string()))
                .bind(now.to_string())
                .execute(&mut *tx)
                .await?;
                if wait.is_some() {
                    round.failed += 1;
                } else {
                    round.given_up += 1;
                }
            }
        }
    }
    tx.commit().await?;
    Ok(round)
}

/// How long Tablr keeps the record of an email (recipient, subject) once it
/// was sent or given up.
pub const EMAILS_KEPT_FOR_DAYS: i32 = 30;

/// Deletes the records of emails sent or given up more than
/// [`EMAILS_KEPT_FOR_DAYS`] ago. The outbox only looks back a day or so to
/// avoid sending twice, so nothing it needs goes.
pub async fn forget_sent(db: &Db, now: Timestamp) -> Result<u64, sqlx::Error> {
    let mut tx = db
        .begin_privileged(&Privileged::Job {
            name: "forget sent emails",
        })
        .await?;
    let gone = sqlx::query(
        "DELETE FROM emails
         WHERE COALESCE(sent_at, given_up_at) < $1::timestamptz - make_interval(days => $2)",
    )
    .bind(now.to_string())
    .bind(EMAILS_KEPT_FOR_DAYS)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(gone)
}
