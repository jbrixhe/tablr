//! A Restaurant as schema.org JSON-LD, for its website and for search engines
//! and AI Assistants: built from the Restaurant Profile and Weekly Schedule
//! (ADR 0002), with a ReserveAction pointing at its Booking Link.

use jiff::civil::Weekday;
use serde_json::{Value, json};

use crate::{
    layout::Restaurant,
    profile::{CUISINES, FEATURES, Profile, label},
    schedule::Seating,
};

/// The JSON-LD of a Restaurant in `lang` (else its first language).
/// `booking_link` is its Booking Link without parameters.
pub fn restaurant(
    r: &Restaurant,
    profile: &Profile,
    weekly: &[(Weekday, Seating)],
    booking_link: &str,
    lang: &str,
) -> Value {
    let lang = if r.languages.iter().any(|l| l == lang) {
        lang
    } else {
        &r.languages[0]
    };
    let default = r.languages[0].as_str();
    let mut doc = json!({
        "@context": "https://schema.org",
        "@type": "Restaurant",
        "name": r.name,
        "inLanguage": lang,
        "acceptsReservations": booking_link,
        "potentialAction": {
            "@type": "ReserveAction",
            "target": {
                "@type": "EntryPoint",
                "urlTemplate": format!("{booking_link}?date={{date}}&party={{party}}&lang={lang}"),
                "inLanguage": r.languages,
                "actionPlatform": [
                    "https://schema.org/DesktopWebPlatform",
                    "https://schema.org/MobileWebPlatform",
                ],
            },
            "result": { "@type": "FoodEstablishmentReservation" },
        },
    });
    let o = doc.as_object_mut().expect("an object");
    let text = |t: &crate::text::Translated| t.get(lang, default).map(str::to_owned);
    if let Some(d) = text(&profile.description) {
        o.insert("description".into(), d.into());
    }
    if let Some(s) = text(&profile.speciality) {
        o.insert("slogan".into(), s.into());
    }
    let cuisines: Vec<&str> = profile
        .cuisines
        .iter()
        .filter_map(|c| label(CUISINES, c, lang))
        .collect();
    if !cuisines.is_empty() {
        o.insert("servesCuisine".into(), json!(cuisines));
    }
    if let Some(p) = profile.price_range {
        o.insert(
            "priceRange".into(),
            "€".repeat(p.clamp(1, 4) as usize).into(),
        );
    }
    for (key, value) in [
        ("telephone", &profile.phone),
        ("email", &profile.email),
        ("url", &profile.website),
    ] {
        if let Some(v) = value {
            o.insert(key.into(), v.clone().into());
        }
    }
    if let Some(a) = &profile.address {
        o.insert(
            "address".into(),
            json!({
                "@type": "PostalAddress",
                "streetAddress": a.street,
                "postalCode": a.postcode,
                "addressLocality": a.city,
                "addressCountry": a.country,
            }),
        );
    }
    if let Some(l) = &profile.location {
        o.insert(
            "geo".into(),
            json!({ "@type": "GeoCoordinates", "latitude": l.latitude, "longitude": l.longitude }),
        );
    }
    let features: Vec<Value> = profile
        .features
        .iter()
        .filter_map(|f| label(FEATURES, f, lang))
        .map(|name| json!({ "@type": "LocationFeatureSpecification", "name": name, "value": true }))
        .collect();
    if !features.is_empty() {
        o.insert("amenityFeature".into(), features.into());
    }
    let hours: Vec<Value> = weekly
        .iter()
        .map(|(day, s)| {
            json!({
                "@type": "OpeningHoursSpecification",
                "dayOfWeek": format!("https://schema.org/{}", day_name(*day)),
                "opens": s.starts().strftime("%H:%M").to_string(),
                // A Seating past midnight closes "the next day": schema.org
                // reads a closing time before the opening time that way.
                "closes": s.ends().strftime("%H:%M").to_string(),
            })
        })
        .collect();
    if !hours.is_empty() {
        o.insert("openingHoursSpecification".into(), hours.into());
    }
    doc
}

fn day_name(d: Weekday) -> &'static str {
    match d {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::time;

    use super::*;
    use tablr_platform::actor::RestaurantId;

    use crate::{
        profile::{Address, Location},
        text::Translated,
    };

    fn chez_marie() -> (Restaurant, Profile, Vec<(Weekday, Seating)>) {
        let r = Restaurant {
            id: RestaurantId::new(),
            name: "Chez Marie".into(),
            time_zone: "Europe/Brussels".into(),
            languages: vec!["fr".into(), "nl".into()],
        };
        let profile = Profile {
            cuisines: vec!["belgian".into()],
            features: vec!["terrace".into()],
            price_range: Some(2),
            description: Translated::of([("fr", "Une brasserie."), ("nl", "Een brasserie.")]),
            address: Some(Address {
                street: "Rue Haute 1".into(),
                postcode: "1000".into(),
                city: "Bruxelles".into(),
                country: "BE".into(),
            }),
            location: Some(Location {
                latitude: 50.84,
                longitude: 4.35,
            }),
            phone: Some("+3221234567".into()),
            ..Profile::default()
        };
        let dinner = Seating::new(
            Translated::of([("fr", "Dîner")]),
            time(19, 0, 0, 0),
            None,
            time(23, 0, 0, 0),
        )
        .unwrap();
        (r, profile, vec![(Weekday::Friday, dinner)])
    }

    #[test]
    fn describes_the_restaurant_and_how_to_book() {
        let (r, p, weekly) = chez_marie();
        let doc = restaurant(&r, &p, &weekly, "https://tablr.test/book/x", "nl");
        assert_eq!(doc["@type"], "Restaurant");
        assert_eq!(doc["description"], "Een brasserie.");
        assert_eq!(doc["servesCuisine"], json!(["Belgisch"]));
        assert_eq!(doc["priceRange"], "€€");
        assert_eq!(doc["address"]["addressLocality"], "Bruxelles");
        assert_eq!(doc["amenityFeature"][0]["name"], "Terras");
        assert_eq!(
            doc["openingHoursSpecification"],
            json!([{
                "@type": "OpeningHoursSpecification",
                "dayOfWeek": "https://schema.org/Friday",
                "opens": "19:00",
                "closes": "23:00",
            }])
        );
        assert_eq!(
            doc["potentialAction"]["target"]["urlTemplate"],
            "https://tablr.test/book/x?date={date}&party={party}&lang=nl"
        );
    }

    #[test]
    fn falls_back_to_the_first_language_and_leaves_out_what_is_unknown() {
        let (r, _, _) = chez_marie();
        let doc = restaurant(&r, &Profile::default(), &[], "https://t/book/x", "de");
        assert_eq!(doc["inLanguage"], "fr");
        for absent in [
            "description",
            "priceRange",
            "address",
            "openingHoursSpecification",
        ] {
            assert!(doc.get(absent).is_none(), "{absent}");
        }
    }
}
