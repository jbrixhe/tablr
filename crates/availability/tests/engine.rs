//! The availability engine, by example and by property.

use jiff::{Timestamp, ZonedDateTime, civil::date, tz::TimeZone};
use proptest::prelude::*;
use tablr_availability::{
    Assignment, Channel, Hold, Offer, Refusal, Request, SeatingAvailability, assign, availability,
};
use tablr_restaurants::{
    layout::{Area, AreaId, CombinationId, Layout, PartySizes, Table, TableCombination, TableId},
    rules::BookingRules,
    schedule::SeatingOn,
    text::Translated,
};

// --- A small Restaurant -----------------------------------------------------

struct Demo {
    layout: Layout,
    salle: AreaId,
    terrasse: AreaId,
}

impl Demo {
    fn table(&self, name: &str) -> TableId {
        self.layout
            .tables
            .iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
    }
    fn combination(&self, name: &str) -> CombinationId {
        self.layout
            .combinations
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
    }
}

/// The seeded demo: Salle T1–T6, Terrasse T10–T12, Combinations T3+T4 (5–8),
/// T5+T6 (7–12) and T11+T12 (5–8).
fn demo() -> Demo {
    let area = |fr: &str| Area {
        id: AreaId::new(),
        name: Translated::of([("fr", fr)]),
    };
    let (salle, terrasse) = (area("Salle"), area("Terrasse"));
    let tables: Vec<Table> = [
        (salle.id, "T1", 1, 2),
        (salle.id, "T2", 1, 2),
        (salle.id, "T3", 2, 4),
        (salle.id, "T4", 2, 4),
        (salle.id, "T5", 4, 6),
        (salle.id, "T6", 4, 6),
        (terrasse.id, "T10", 1, 2),
        (terrasse.id, "T11", 2, 4),
        (terrasse.id, "T12", 2, 4),
    ]
    .into_iter()
    .map(|(area, name, min, max)| Table {
        id: TableId::new(),
        area,
        name: name.into(),
        party_sizes: PartySizes::new(min, max).unwrap(),
    })
    .collect();
    let id = |name: &str| tables.iter().find(|t| t.name == name).unwrap().id;
    let combinations = [
        (salle.id, "T3", "T4", 5, 8),
        (salle.id, "T5", "T6", 7, 12),
        (terrasse.id, "T11", "T12", 5, 8),
    ]
    .into_iter()
    .map(|(area, a, b, min, max)| TableCombination {
        id: CombinationId::new(),
        area,
        name: format!("{a}+{b}"),
        party_sizes: PartySizes::new(min, max).unwrap(),
        tables: vec![id(a), id(b)],
    })
    .collect();
    Demo {
        salle: salle.id,
        terrasse: terrasse.id,
        layout: Layout {
            areas: vec![salle, terrasse],
            tables,
            combinations,
        },
    }
}

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

/// Friday 15 January 2027, dinner 19:00–23:00 in Brussels (UTC+1), Last
/// Arrival 21:30.
fn dinner() -> SeatingOn {
    SeatingOn {
        name: Translated::of([("fr", "Dîner")]),
        date: date(2027, 1, 15),
        starts: ts("2027-01-15T18:00:00Z"),
        last_arrival: ts("2027-01-15T20:30:00Z"),
        ends: ts("2027-01-15T22:00:00Z"),
    }
}

/// The same day's lunch, 12:00–14:30, which ends before dinner starts.
fn lunch() -> SeatingOn {
    SeatingOn {
        name: Translated::of([("fr", "Déjeuner")]),
        date: date(2027, 1, 15),
        starts: ts("2027-01-15T11:00:00Z"),
        last_arrival: ts("2027-01-15T12:00:00Z"),
        ends: ts("2027-01-15T13:30:00Z"),
    }
}

fn held(table: TableId, seating: &SeatingOn) -> Hold {
    Hold {
        table,
        starts: seating.starts,
        ends: seating.ends,
    }
}

fn now(utc: &str) -> ZonedDateTime {
    ts(utc).to_zoned_datetime(TimeZone::get("Europe/Brussels").unwrap())
}

fn guest(party_size: i32) -> Request {
    Request {
        party_size,
        area: None,
        channel: Channel::Guest,
        now: now("2027-01-10T09:00:00Z"),
    }
}

fn staff(party_size: i32) -> Request {
    Request {
        channel: Channel::Staff,
        ..guest(party_size)
    }
}

fn offer_for(demo: &Demo, holds: &[Hold], request: &Request) -> Offer {
    let mut found = availability(
        &demo.layout,
        &BookingRules::default(),
        &[dinner()],
        holds,
        request,
    )
    .unwrap();
    assert_eq!(found.len(), 1);
    found.pop().unwrap().offer
}

fn tables_of(offer: &Offer) -> &Assignment {
    match offer {
        Offer::Tables { assignment, .. } => assignment,
        other => panic!("expected Tables, got {other:?}"),
    }
}

// --- Examples ---------------------------------------------------------------

#[test]
fn a_couple_gets_the_smallest_table_that_fits() {
    let d = demo();
    let offer = offer_for(&d, &[], &guest(2));
    assert_eq!(tables_of(&offer).tables, [d.table("T1")]);
}

#[test]
fn held_tables_are_skipped_until_the_seating_is_full() {
    let d = demo();
    let mut holds = vec![
        held(d.table("T1"), &dinner()),
        held(d.table("T2"), &dinner()),
    ];
    assert_eq!(
        tables_of(&offer_for(&d, &holds, &guest(2))).tables,
        [d.table("T10")]
    );
    // Every Table seating 2 held: T3/T4/T11/T12 take 2 to 4.
    for t in ["T10", "T3", "T4", "T11", "T12"] {
        holds.push(held(d.table(t), &dinner()));
    }
    assert_eq!(offer_for(&d, &holds, &guest(2)), Offer::Full);
}

#[test]
fn a_hold_in_another_seating_does_not_block() {
    let d = demo();
    let holds = [held(d.table("T1"), &lunch())];
    assert_eq!(
        tables_of(&offer_for(&d, &holds, &guest(2))).tables,
        [d.table("T1")]
    );
}

#[test]
fn a_combination_needs_all_its_tables_free() {
    let d = demo();
    // 7 fits T5+T6 (7–12), and T3+T4 and T11+T12 (5–8), which are smaller;
    // the Salle comes first.
    let offer = offer_for(&d, &[], &guest(7));
    assert_eq!(tables_of(&offer).combination, Some(d.combination("T3+T4")));
    let holds = [
        held(d.table("T4"), &dinner()),
        held(d.table("T12"), &dinner()),
    ];
    let offer = offer_for(&d, &holds, &guest(7));
    assert_eq!(tables_of(&offer).combination, Some(d.combination("T5+T6")));
}

#[test]
fn a_single_table_comes_before_a_combination_of_the_same_size() {
    let mut d = demo();
    d.layout.tables.push(Table {
        id: TableId::new(),
        area: d.salle,
        name: "T7".into(),
        party_sizes: PartySizes::new(5, 8).unwrap(),
    });
    // 7 fits T7 (5–8), T3+T4 and T11+T12 (5–8 too): the single Table wins.
    assert_eq!(
        tables_of(&offer_for(&d, &[], &guest(7))).tables,
        [d.table("T7")]
    );
}

#[test]
fn equal_fits_follow_the_area_order_then_table_numbers() {
    let mut d = demo();
    let held_salle = [held(d.table("T1"), &dinner())];
    // T2 (Salle) before T10 (Terrasse): Salle is the first Area, and 2 < 10.
    assert_eq!(
        tables_of(&offer_for(&d, &held_salle, &guest(2))).tables,
        [d.table("T2")]
    );
    // A Manager who puts the Terrasse first fills it first.
    d.layout.areas.reverse();
    assert_eq!(
        tables_of(&offer_for(&d, &[], &guest(2))).tables,
        [d.table("T10")]
    );
}

#[test]
fn the_requested_area_is_a_hard_requirement() {
    let d = demo();
    let on_terrace = Request {
        area: Some(d.terrasse),
        ..guest(3)
    };
    assert_eq!(
        tables_of(&offer_for(&d, &[], &on_terrace)).tables,
        [d.table("T11")]
    );
    let holds = [
        held(d.table("T11"), &dinner()),
        held(d.table("T12"), &dinner()),
    ];
    assert_eq!(offer_for(&d, &holds, &on_terrace), Offer::Full);

    let nowhere = Request {
        area: Some(AreaId::new()),
        ..guest(3)
    };
    let refused = availability(
        &d.layout,
        &BookingRules::default(),
        &[dinner()],
        &[],
        &nowhere,
    );
    assert_eq!(refused, Err(Refusal::UnknownArea));
}

#[test]
fn large_parties_need_approval_and_oversized_ones_are_on_request() {
    let d = demo();
    // The Approval Threshold is 8: the Tables are still found and held.
    match offer_for(&d, &[], &guest(8)) {
        Offer::Tables { needs_approval, .. } => assert!(needs_approval),
        other => panic!("{other:?}"),
    }
    match offer_for(&d, &[], &guest(7)) {
        Offer::Tables { needs_approval, .. } => assert!(!needs_approval),
        other => panic!("{other:?}"),
    }
    // Larger than T5+T6 (12): a Pending Booking without Tables (Q71).
    assert_eq!(offer_for(&d, &[], &guest(15)), Offer::OnRequest);
    assert_eq!(offer_for(&d, &[], &staff(40)), Offer::OnRequest);
}

#[test]
fn guests_over_the_largest_online_party_are_asked_to_call() {
    let d = demo();
    let rules = BookingRules::default();
    let refused = availability(&d.layout, &rules, &[dinner()], &[], &guest(21));
    assert_eq!(refused, Err(Refusal::CallTheRestaurant(20)));
    assert!(availability(&d.layout, &rules, &[dinner()], &[], &staff(21)).is_ok());
    assert_eq!(
        availability(&d.layout, &rules, &[dinner()], &[], &staff(0)),
        Err(Refusal::NoParty)
    );
}

fn times(found: &[SeatingAvailability]) -> Vec<String> {
    found
        .iter()
        .flat_map(|s| s.arrival_times.iter())
        .map(|t| {
            t.to_zoned_datetime(TimeZone::get("Europe/Brussels").unwrap())
                .strftime("%H:%M")
                .to_string()
        })
        .collect()
}

#[test]
fn arrival_times_run_every_15_minutes_until_the_last_arrival() {
    let d = demo();
    let found = availability(
        &d.layout,
        &BookingRules::default(),
        &[dinner()],
        &[],
        &guest(2),
    )
    .unwrap();
    let t = times(&found);
    assert_eq!(t.first().map(String::as_str), Some("19:00"));
    assert_eq!(t.last().map(String::as_str), Some("21:30"));
    assert_eq!(t.len(), 11);
}

#[test]
fn guests_book_at_least_an_hour_ahead_staff_any_time() {
    let d = demo();
    let rules = BookingRules::default();
    // 19:40 in Brussels: Guests may still arrive from 20:40.
    let late = |channel| Request {
        channel,
        now: now("2027-01-15T18:40:00Z"),
        ..guest(2)
    };
    let found = availability(&d.layout, &rules, &[dinner()], &[], &late(Channel::Guest)).unwrap();
    assert_eq!(times(&found), ["20:45", "21:00", "21:15", "21:30"]);
    let found = availability(&d.layout, &rules, &[dinner()], &[], &late(Channel::Staff)).unwrap();
    assert_eq!(times(&found).len(), 11);

    // After the Last Arrival, the Seating is gone for Guests.
    let too_late = Request {
        now: now("2027-01-15T20:00:00Z"),
        ..guest(2)
    };
    assert!(
        availability(&d.layout, &rules, &[dinner()], &[], &too_late)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn guests_book_within_the_booking_window() {
    let d = demo();
    let rules = BookingRules::default();
    // 15 January is 90 days after 17 October 2026, and 91 after the 16th.
    let on = |day: &str, channel| Request {
        channel,
        now: now(day),
        ..guest(2)
    };
    let ok = availability(
        &d.layout,
        &rules,
        &[dinner()],
        &[],
        &on("2026-10-17T10:00:00Z", Channel::Guest),
    );
    assert_eq!(ok.unwrap().len(), 1);
    let early = availability(
        &d.layout,
        &rules,
        &[dinner()],
        &[],
        &on("2026-10-16T10:00:00Z", Channel::Guest),
    );
    assert!(early.unwrap().is_empty());
    let staff = availability(
        &d.layout,
        &rules,
        &[dinner()],
        &[],
        &on("2026-10-16T10:00:00Z", Channel::Staff),
    );
    assert_eq!(staff.unwrap().len(), 1);
}

// --- Properties -------------------------------------------------------------

/// A random layout: up to 8 Tables in two Areas, and Combinations of
/// neighbouring Tables in the same Area.
fn layouts() -> impl Strategy<Value = Layout> {
    let table = (0..2usize, 1..5i32, 0..6i32);
    (
        proptest::collection::vec(table, 1..8),
        proptest::collection::vec(any::<bool>(), 8),
    )
        .prop_map(|(specs, combine)| {
            let areas: Vec<Area> = ["A", "B"]
                .iter()
                .map(|n| Area {
                    id: AreaId::new(),
                    name: Translated::of([("fr", *n)]),
                })
                .collect();
            let tables: Vec<Table> = specs
                .iter()
                .enumerate()
                .map(|(i, &(area, min, extra))| Table {
                    id: TableId::new(),
                    area: areas[area].id,
                    name: format!("T{i}"),
                    party_sizes: PartySizes::new(min, min + extra).unwrap(),
                })
                .collect();
            let combinations = tables
                .windows(2)
                .zip(combine)
                .filter(|(pair, yes)| *yes && pair[0].area == pair[1].area)
                .map(|(pair, _)| TableCombination {
                    id: CombinationId::new(),
                    area: pair[0].area,
                    name: format!("{}+{}", pair[0].name, pair[1].name),
                    party_sizes: PartySizes::new(
                        pair[0].party_sizes.min.max(pair[1].party_sizes.min),
                        pair[0].party_sizes.max + pair[1].party_sizes.max,
                    )
                    .unwrap(),
                    tables: vec![pair[0].id, pair[1].id],
                })
                .collect();
            Layout {
                areas,
                tables,
                combinations,
            }
        })
}

/// Everything a Booking could be given in the Seating: (Tables, largest Party
/// Size, Area), whether or not free.
fn candidates(layout: &Layout, party: i32) -> Vec<(Vec<TableId>, i32, AreaId)> {
    let tables = layout
        .tables
        .iter()
        .filter(|t| t.party_sizes.seats(party))
        .map(|t| (vec![t.id], t.party_sizes.max, t.area));
    let combinations = layout
        .combinations
        .iter()
        .filter(|c| c.party_sizes.seats(party))
        .map(|c| (c.tables.clone(), c.party_sizes.max, c.area));
    tables.chain(combinations).collect()
}

proptest! {
    #[test]
    fn the_assignment_is_free_fits_and_is_the_smallest(
        layout in layouts(),
        held_mask in proptest::collection::vec(any::<bool>(), 8),
        party in 1..14i32,
        area_pick in proptest::option::of(0..2usize),
    ) {
        let seating = dinner();
        let holds: Vec<Hold> = layout
            .tables
            .iter()
            .zip(&held_mask)
            .filter(|(_, h)| **h)
            .map(|(t, _)| held(t.id, &seating))
            .collect();
        let is_free = |t: &TableId| !holds.iter().any(|h| h.table == *t);
        let area = area_pick.map(|i| layout.areas[i].id);
        let fitting_free: Vec<_> = candidates(&layout, party)
            .into_iter()
            .filter(|(tables, _, a)| tables.iter().all(is_free) && area.is_none_or(|w| w == *a))
            .collect();

        match assign(&layout, &seating, &holds, party, area) {
            Some(assignment) => {
                // Free, in the Area, and seats the party.
                let (_, max, _) = fitting_free
                    .iter()
                    .find(|(tables, _, _)| *tables == assignment.tables)
                    .expect("the assignment is a free, fitting candidate in the Area");
                // Nothing free and fitting is smaller.
                prop_assert!(fitting_free.iter().all(|(_, other, _)| other >= max));
            }
            None => prop_assert!(fitting_free.is_empty(), "Full while {fitting_free:?} is free"),
        }
    }

    #[test]
    fn guests_see_a_subset_of_the_arrival_times_staff_see(
        minutes_before in 0..600i64,
        party in 1..6i32,
    ) {
        let d = demo();
        let rules = BookingRules::default();
        let at = dinner().last_arrival - jiff::SignedDuration::from_mins(minutes_before);
        let now = at.to_zoned_datetime(TimeZone::get("Europe/Brussels").unwrap());
        let guest = Request { now: now.clone(), ..guest(party) };
        let staff = Request { now, ..staff(party) };
        let g = availability(&d.layout, &rules, &[dinner()], &[], &guest).unwrap();
        let s = availability(&d.layout, &rules, &[dinner()], &[], &staff).unwrap();
        let earliest = at + rules.minimum_notice();
        for t in g.iter().flat_map(|x| &x.arrival_times) {
            prop_assert!(s[0].arrival_times.contains(t));
            prop_assert!(*t >= earliest);
        }
    }
}
