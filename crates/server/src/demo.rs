//! `tablr-server demo`: the M2 demo. Books, changes and cancels against the
//! seeded demo Restaurant, printing each step, as a Guest online and as Staff.

use jiff::{
    Timestamp,
    civil::{Date, Weekday, time},
    tz::TimeZone,
};
use tablr_bookings::{
    Booking, BookingError, NewBooking, Source,
    changes::{Change, change_booking},
    create_booking,
    lifecycle::cancel,
};
use tablr_guests::Details;
use tablr_platform::{
    actor::{Actor, PersonId, Role, Who},
    db::Db,
};
use tablr_restaurants::layout::{Layout, layout};

use crate::seed::{self, Seeded};

pub async fn run(db: &Db) -> Result<(), Box<dyn std::error::Error>> {
    let id = match seed::seed(db).await? {
        Seeded::Created(id) | Seeded::AlreadyThere(id) => id,
    };
    let public = Actor {
        restaurant: id,
        who: Who::Public,
        confirmed: false,
    };
    let staff = Actor {
        restaurant: id,
        who: Who::Member {
            person: PersonId(uuid::Uuid::nil()),
            role: Role::Staff,
        },
        confirmed: true,
    };
    let now = Timestamp::now();
    let brussels = TimeZone::get("Europe/Brussels")?;
    let friday = next(
        Weekday::Friday,
        now.to_zoned_datetime(brussels.clone()).date(),
    );
    let tables = layout(db, &staff).await?;
    println!("{} — Friday {friday}, dinner", seed::DEMO_NAME);

    let guest = Details {
        name: "Démo Guest".into(),
        email: Some(format!("demo+{}@example.invalid", now.as_second())),
        phone: Some(format!("0470 {:06}", now.as_second() % 1_000_000)),
    };
    let booked = create_booking(
        db,
        &public,
        NewBooking {
            date: friday,
            arrival: time(19, 30, 0, 0),
            party_size: 2,
            requested_area: None,
            guest: Some(guest),
            language: None,
            note: None,
            source: Source::Widget,
        },
        now,
    )
    .await;
    let booked = step("Guest books for 2 at 19:30", booked, &tables, &brussels)?;

    let grown = change_booking(
        db,
        &public,
        booked.id,
        Change {
            party_size: Some(4),
            arrival: Some(time(20, 0, 0, 0)),
            ..Change::default()
        },
        now,
    )
    .await;
    step("Guest changes to 4 at 20:00", grown, &tables, &brussels)?;

    let nine = Change {
        party_size: Some(9),
        ..Change::default()
    };
    let asked = change_booking(db, &public, booked.id, nine.clone(), now).await;
    // Refused on purpose: a Guest cannot make a Confirmed Booking need approval.
    let _ = step(
        "Guest asks for 9 (Approval Threshold 8)",
        asked,
        &tables,
        &brussels,
    );
    let by_phone = change_booking(db, &staff, booked.id, nine, now).await;
    step(
        "Staff change it to 9 by phone",
        by_phone,
        &tables,
        &brussels,
    )?;

    let cancelled = cancel(db, &public, booked.id, now).await;
    step("Guest cancels", cancelled, &tables, &brussels)?;
    Ok(())
}

fn step(
    what: &str,
    result: Result<Booking, BookingError>,
    layout: &Layout,
    tz: &TimeZone,
) -> Result<Booking, BookingError> {
    match result {
        Ok(b) => {
            let names: Vec<&str> = b
                .tables
                .iter()
                .filter_map(|t| layout.tables.iter().find(|x| x.id == *t))
                .map(|t| t.name.as_str())
                .collect();
            println!(
                "  {what:<45} → {:?}, {} people, arrival {}, Tables {}",
                b.status,
                b.party_size,
                b.arrival_at.to_zoned_datetime(tz.clone()).strftime("%H:%M"),
                if names.is_empty() {
                    "-".into()
                } else {
                    names.join("+")
                },
            );
            Ok(b)
        }
        Err(e) => {
            println!("  {what:<45} → refused: {e}");
            Err(e)
        }
    }
}

/// The first `weekday` at least a week after `today`, so it is open for
/// booking whatever the time of day.
fn next(weekday: Weekday, today: Date) -> Date {
    let mut d = today + jiff::Span::new().days(7);
    while d.weekday() != weekday {
        d = d.tomorrow().expect("a date within jiff's range");
    }
    d
}
