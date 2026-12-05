//! `tablr-server evening [date]`: the M6 demo. Fills the seeded demo
//! Restaurant's dinner on `date` (default today) with a realistic service:
//! Bookings made online, by phone, by an AI Assistant, a large party waiting
//! for an answer, and notes. Then run the evening on the tablet. Run it
//! before the afternoon for every online Booking to stay online (the
//! Minimum Notice); cancel the Seating from the tablet to run it again.

use jiff::{
    Timestamp,
    civil::{Date, Time, time},
    tz::TimeZone,
};
use tablr_bookings::{NewBooking, Source, create_booking};
use tablr_guests::Details;
use tablr_platform::{
    actor::{Actor, PersonId, Role, Who},
    db::Db,
};

use crate::seed::{self, Seeded};

#[derive(Clone, Copy)]
enum How {
    Online,
    Phone,
    AiAssistant,
}

struct Party {
    how: How,
    arrival: Time,
    size: i32,
    name: &'static str,
    note: Option<&'static str>,
}

const fn party(how: How, h: i8, m: i8, size: i32, name: &'static str) -> Party {
    Party {
        how,
        arrival: time(h, m, 0, 0),
        size,
        name,
        note: None,
    }
}

fn service() -> Vec<Party> {
    use How::*;
    // Nine Tables at dinner, each held for the whole Seating: eight
    // parties, the largest at the T5+T6 Combination (T3+T4 seats 8 only).
    // Booked first, so it gets them.
    vec![
        // Above the Approval Threshold: waits for Staff to accept.
        Party {
            note: Some("Menu dégustation pour tout le groupe"),
            ..party(Online, 20, 30, 10, "Association des Amis du Vin")
        },
        party(Online, 19, 0, 2, "Claire Dubois"),
        Party {
            note: Some("Anniversaire : bougie sur le dessert"),
            ..party(Phone, 19, 0, 4, "Jan Peeters")
        },
        party(Online, 19, 15, 2, "Lucas Martin"),
        Party {
            note: Some("Allergie aux fruits à coque"),
            ..party(Online, 19, 30, 3, "Emma Janssens")
        },
        party(Phone, 19, 30, 2, "Famille Leroy"),
        party(AiAssistant, 19, 45, 2, "Noah Willems"),
        Party {
            note: Some("Chaise haute"),
            ..party(Online, 20, 0, 4, "Sophie Lambert")
        },
    ]
}

pub async fn run(db: &Db, date: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
    let id = match seed::seed(db).await? {
        Seeded::Created(id) | Seeded::AlreadyThere(id) => id,
    };
    let brussels = TimeZone::get("Europe/Brussels")?;
    let now = Timestamp::now();
    let date: Date = match date {
        Some(d) => d
            .parse()
            .map_err(|_| format!("{d:?} is not a date like 2027-01-15"))?,
        None => now.to_zoned_datetime(brussels.clone()).date(),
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
    println!("{} — {date}, dinner", seed::DEMO_NAME);
    for (i, p) in service().into_iter().enumerate() {
        let slug: String = p
            .name
            .to_lowercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let guest = Details {
            name: p.name.into(),
            email: Some(format!("{slug}@example.invalid")),
            phone: Some(format!("0470 {:02}{:04}", i, now.as_second() % 10_000)),
        };
        let new = |source| NewBooking {
            date,
            arrival: p.arrival,
            party_size: p.size,
            requested_area: None,
            guest: Some(guest.clone()),
            language: None,
            note: p.note.map(Into::into),
            source,
        };
        let (who, how) = match p.how {
            How::Online => (&public, "online"),
            How::AiAssistant => (&public, "AI Assistant"),
            How::Phone => (&staff, "by phone"),
        };
        let source = match p.how {
            How::AiAssistant => Source::AiAssistant,
            _ => Source::Widget,
        };
        let mut result = create_booking(db, who, new(source), now).await;
        let mut how = how;
        // Too late in the day to book online: the Guest phones instead.
        if result.is_err() && !matches!(p.how, How::Phone) {
            result = create_booking(db, &staff, new(Source::Widget), now).await;
            how = "by phone (too late online)";
        }
        let at = p.arrival.strftime("%H:%M");
        match result {
            Ok(b) => println!(
                "  {at}  {:<28} {:>2} people  {how:<27} → {:?}",
                p.name, p.size, b.status
            ),
            Err(e) => println!("  {at}  {:<28} {:>2} people  refused: {e}", p.name, p.size),
        }
    }
    println!("Open Tablr on the tablet at that date to run the service.");
    Ok(())
}
