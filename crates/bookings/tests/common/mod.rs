//! The small Restaurant the Booking tests share.
#![allow(dead_code)]

use std::collections::HashMap;

use jiff::{
    Timestamp,
    civil::{Date, Time, Weekday, date, time},
};
use tablr_bookings::{NewBooking, Source};
use tablr_guests::Details;
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, Role, Who},
    db::Db,
};
use tablr_restaurants::{
    layout::{
        NewRestaurant, PartySizes, TableId, add_area, add_combination, add_table, create_restaurant,
    },
    schedule::{Seating, set_weekly_seatings},
    text::Translated,
};

pub const AGENCY: Privileged = Privileged::Agency {
    person: PersonId(uuid::Uuid::nil()),
};

pub struct Restaurant {
    pub manager: Actor,
    pub staff: Actor,
    pub public: Actor,
    pub tables: HashMap<&'static str, TableId>,
}

/// Salle: T1, T2 (1–2), T3, T4 (2–4), Combination T3+T4 (5–8); Terrasse: T10
/// (1–2). Dinner every day 19:00–23:00, Last Arrival 21:30.
pub async fn restaurant(db: &Db, tables: &[(&'static str, i32, i32)]) -> Restaurant {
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
    let manager = member(Role::Manager);
    let salle = add_area(db, &manager, Translated::of([("fr", "Salle")]))
        .await
        .unwrap()
        .id;
    let mut ids = HashMap::new();
    for &(name, min, max) in tables {
        let t = add_table(
            db,
            &manager,
            salle,
            name,
            PartySizes::new(min, max).unwrap(),
        )
        .await
        .unwrap();
        ids.insert(name, t.id);
    }
    if ids.contains_key("T3") && ids.contains_key("T4") {
        add_combination(
            db,
            &manager,
            "T3+T4",
            &[ids["T3"], ids["T4"]],
            PartySizes::new(5, 8).unwrap(),
        )
        .await
        .unwrap();
    }
    let dinner = Seating::new(
        Translated::of([("fr", "Dîner")]),
        time(19, 0, 0, 0),
        Some(time(21, 30, 0, 0)),
        time(23, 0, 0, 0),
    )
    .unwrap();
    for day in [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ] {
        set_weekly_seatings(db, &manager, day, vec![dinner.clone()])
            .await
            .unwrap();
    }
    Restaurant {
        manager,
        staff: member(Role::Staff),
        public: Actor {
            restaurant: r.id,
            who: Who::Public,
            confirmed: false,
        },
        tables: ids,
    }
}

pub const SALLE: &[(&str, i32, i32)] = &[("T1", 1, 2), ("T2", 1, 2), ("T3", 2, 4), ("T4", 2, 4)];

/// Sunday 10 January 2027, 10:00 in Brussels.
pub fn now() -> Timestamp {
    "2027-01-10T09:00:00Z".parse().unwrap()
}

/// Friday 15 January 2027.
pub const FRIDAY: Date = date(2027, 1, 15);

pub fn marie() -> Details {
    Details {
        name: "Marie Dubois".into(),
        email: Some("marie@example.be".into()),
        phone: Some("0475 12 34 56".into()),
    }
}

pub fn online(party_size: i32, arrival: Time, guest: Details) -> NewBooking {
    NewBooking {
        date: FRIDAY,
        arrival,
        party_size,
        requested_area: None,
        guest: Some(guest),
        language: None,
        note: None,
        source: Source::Widget,
    }
}

pub fn walk_in(party_size: i32, arrival: Time) -> NewBooking {
    NewBooking {
        guest: None,
        ..online(party_size, arrival, Details::default())
    }
}

pub fn at(h: i8, m: i8) -> Time {
    time(h, m, 0, 0)
}
