//! `tablr-server seed`: a pilot-like demo Restaurant for development and demos.
//!
//! Idempotent: if the demo Restaurant exists, it is left as it is. It acts as
//! the Agency (to create the Restaurant) and then as a Manager of it, with nil
//! person ids, since no logins exist yet.

use jiff::civil::{Time, Weekday, date, time};
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, RestaurantId, Role, Who},
    db::Db,
};
use tablr_restaurants::{
    SetupError,
    layout::{NewRestaurant, PartySizes, add_area, add_combination, add_table, create_restaurant},
    profile::{Address, Location, Profile, set_profile},
    schedule::{Seating, add_exception, set_weekly_seatings},
    text::Translated,
};

pub const DEMO_NAME: &str = "Restaurant Démo";

const AGENCY: Privileged = Privileged::Agency {
    person: PersonId(uuid::Uuid::nil()),
};

/// What `seed` did.
#[derive(Debug, PartialEq, Eq)]
pub enum Seeded {
    Created(RestaurantId),
    AlreadyThere(RestaurantId),
}

/// Creates the demo Restaurant unless it exists:
///
/// - Areas: Salle (T1–T6) and Terrasse (T10–T12), with Combinations T3+T4,
///   T5+T6 and T11+T12;
/// - Wednesday to Saturday lunch, dinner until 23:00 (00:30 on Friday and
///   Saturday), Sunday lunch, closed Monday and Tuesday;
/// - closed on 25 December 2026, a Réveillon Seating on 31 December 2026;
/// - the default booking rules;
/// - a Profile with a made-up address in Ixelles.
pub async fn seed(db: &Db) -> Result<Seeded, SetupError> {
    let mut tx = db
        .begin_privileged(&Privileged::Job { name: "seed" })
        .await?;
    let existing: Option<RestaurantId> =
        sqlx::query_scalar("SELECT id FROM restaurants WHERE name = $1")
            .bind(DEMO_NAME)
            .fetch_optional(&mut *tx)
            .await?;
    tx.commit().await?;
    if let Some(id) = existing {
        return Ok(Seeded::AlreadyThere(id));
    }

    let restaurant = create_restaurant(
        db,
        &AGENCY,
        NewRestaurant {
            name: DEMO_NAME.into(),
            time_zone: None,
            languages: None,
        },
    )
    .await?;
    let m = Actor {
        restaurant: restaurant.id,
        who: Who::Member {
            person: PersonId(uuid::Uuid::nil()),
            role: Role::Manager,
        },
        confirmed: true,
    };

    let salle = add_area(
        db,
        &m,
        Translated::of([("fr", "Salle"), ("en", "Dining room")]),
    )
    .await?
    .id;
    let terrasse = add_area(
        db,
        &m,
        Translated::of([("fr", "Terrasse"), ("en", "Terrace")]),
    )
    .await?
    .id;
    let mut ids = std::collections::HashMap::new();
    for (area, name, min, max) in [
        (salle, "T1", 1, 2),
        (salle, "T2", 1, 2),
        (salle, "T3", 2, 4),
        (salle, "T4", 2, 4),
        (salle, "T5", 4, 6),
        (salle, "T6", 4, 6),
        (terrasse, "T10", 1, 2),
        (terrasse, "T11", 2, 4),
        (terrasse, "T12", 2, 4),
    ] {
        let table = add_table(db, &m, area, name, PartySizes::new(min, max)?).await?;
        ids.insert(name, table.id);
    }
    for (a, b, min, max) in [
        ("T3", "T4", 5, 8),
        ("T5", "T6", 7, 12),
        ("T11", "T12", 5, 8),
    ] {
        add_combination(
            db,
            &m,
            &format!("{a}+{b}"),
            &[ids[a], ids[b]],
            PartySizes::new(min, max)?,
        )
        .await?;
    }

    let lunch = || {
        seating(
            "Déjeuner",
            "Lunch",
            time(12, 0, 0, 0),
            time(13, 30, 0, 0),
            time(14, 30, 0, 0),
        )
    };
    let dinner = |ends: Time, last: Time| seating("Dîner", "Dinner", time(19, 0, 0, 0), last, ends);
    use Weekday::*;
    for day in [Wednesday, Thursday] {
        let d = dinner(time(23, 0, 0, 0), time(21, 30, 0, 0))?;
        set_weekly_seatings(db, &m, day, vec![lunch()?, d]).await?;
    }
    for day in [Friday, Saturday] {
        let d = dinner(time(0, 30, 0, 0), time(22, 0, 0, 0))?;
        set_weekly_seatings(db, &m, day, vec![lunch()?, d]).await?;
    }
    let sunday = seating(
        "Déjeuner",
        "Lunch",
        time(12, 0, 0, 0),
        time(14, 0, 0, 0),
        time(15, 0, 0, 0),
    )?;
    set_weekly_seatings(db, &m, Sunday, vec![sunday]).await?;

    add_exception(
        db,
        &m,
        date(2026, 12, 25),
        date(2026, 12, 25),
        vec![],
        Some("Noël"),
    )
    .await?;
    let reveillon = seating(
        "Réveillon",
        "New Year's Eve",
        time(19, 30, 0, 0),
        time(21, 0, 0, 0),
        time(2, 0, 0, 0),
    )?;
    add_exception(
        db,
        &m,
        date(2026, 12, 31),
        date(2026, 12, 31),
        vec![reveillon],
        None,
    )
    .await?;

    set_profile(
        db,
        &m,
        Profile {
            cuisines: vec!["belgian".into(), "brasserie".into()],
            features: vec![
                "terrace".into(),
                "kids_menu".into(),
                "groups_welcome".into(),
            ],
            price_range: Some(2),
            speciality: Translated::of([
                ("fr", "Moules-frites toute l'année"),
                ("en", "Mussels and fries all year round"),
            ]),
            description: Translated::of([
                ("fr", "Une brasserie de démonstration pour essayer Tablr."),
                ("en", "A demo brasserie for trying out Tablr."),
            ]),
            address: Some(Address {
                street: "Rue de la Démo 1".into(),
                postcode: "1050".into(),
                city: "Ixelles".into(),
                country: "BE".into(),
            }),
            location: Some(Location {
                latitude: 50.8275,
                longitude: 4.3725,
            }),
            phone: Some("+32 2 000 00 00".into()),
            // Its emails land in Mailcrab locally.
            email: Some("contact@demo.example".into()),
            website: Some("https://demo.example".into()),
            listed: false,
            booking_note: Translated::of([
                ("fr", "Terrasse selon la météo."),
                ("en", "Terrace depending on the weather."),
            ]),
            confirmation_note: Translated::default(),
            cancellation_policy: Translated::of([
                ("fr", "Merci de prévenir au moins 24 heures à l'avance."),
                ("en", "Please let us know at least 24 hours ahead."),
            ]),
        },
    )
    .await?;

    Ok(Seeded::Created(restaurant.id))
}

fn seating(
    fr: &str,
    en: &str,
    starts: Time,
    last: Time,
    ends: Time,
) -> Result<Seating, SetupError> {
    Seating::new(
        Translated::of([("fr", fr), ("en", en)]),
        starts,
        Some(last),
        ends,
    )
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use tablr_restaurants::{layout::layout, rules, schedule::seatings_on};

    use super::*;

    #[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
    async fn seeds_a_bookable_restaurant_once(pool: sqlx::PgPool) {
        let db = Db::from_pool(pool);
        let Seeded::Created(id) = seed(&db).await.unwrap() else {
            panic!("first run creates the Restaurant");
        };
        assert_eq!(seed(&db).await.unwrap(), Seeded::AlreadyThere(id));

        let staff = Actor {
            restaurant: id,
            who: Who::Member {
                person: PersonId::new(),
                role: Role::Staff,
            },
            confirmed: true,
        };
        let layout = layout(&db, &staff).await.unwrap();
        assert_eq!(
            (
                layout.areas.len(),
                layout.tables.len(),
                layout.combinations.len()
            ),
            (2, 9, 3)
        );
        assert_eq!(
            seatings_on(&db, &staff, date(2027, 1, 15))
                .await
                .unwrap()
                .len(),
            2,
            "Friday"
        );
        assert!(
            seatings_on(&db, &staff, date(2027, 1, 18))
                .await
                .unwrap()
                .is_empty(),
            "Monday"
        );
        assert!(
            seatings_on(&db, &staff, date(2026, 12, 25))
                .await
                .unwrap()
                .is_empty(),
            "Noël"
        );
        let profile = tablr_restaurants::profile::profile(&db, &staff)
            .await
            .unwrap();
        assert_eq!(profile.cuisines, ["belgian", "brasserie"]);
        assert!(!profile.listed, "the demo stays out of the Directory");
        assert_eq!(
            rules::booking_rules(&db, &staff).await.unwrap(),
            rules::BookingRules::default()
        );
    }
}
