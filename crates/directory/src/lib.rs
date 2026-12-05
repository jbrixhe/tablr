//! The Directory: finding Restaurants by name, city, cuisine, price range,
//! features or distance, for AI Assistants through the public API (ADR 0002).
//!
//! It reads across Restaurants, so it runs as a privileged job, and reads
//! only what a Restaurant publishes in its Profile; Restaurants that opted
//! out (not `listed`) are never found. Names and cities match without
//! regard to case or accents ("liege" finds "Liège").

use serde::Serialize;
use tablr_platform::{
    actor::{Privileged, RestaurantId},
    db::Db,
};
use tablr_restaurants::{
    profile::{Address, Location},
    text::Translated,
};
use unicode_normalization::UnicodeNormalization;

/// At most this many Restaurants per search.
pub const MOST: usize = 20;

/// What a Guest's assistant is looking for. Every part is optional; a part
/// given must match.
#[derive(Debug, Clone, Default)]
pub struct Search {
    /// Part of the Restaurant's name.
    pub name: Option<String>,
    /// The city, whole ("Bruxelles", "brussel" does not find it).
    pub city: Option<String>,
    /// A key of Tablr's cuisines, e.g. `belgian`.
    pub cuisine: Option<String>,
    /// At most this price range, 1 (€) to 4 (€€€€).
    pub price_at_most: Option<i16>,
    /// Keys of Tablr's features, all of which the Restaurant has.
    pub features: Vec<String>,
    /// Near this point: within `within_km`, nearest first.
    pub near: Option<Location>,
    pub within_km: Option<f64>,
}

/// A Restaurant as the Directory shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Listing {
    pub id: RestaurantId,
    pub name: String,
    pub languages: Vec<String>,
    pub cuisines: Vec<String>,
    pub features: Vec<String>,
    pub price_range: Option<i16>,
    pub speciality: Translated,
    pub description: Translated,
    pub address: Option<Address>,
    pub location: Option<Location>,
    pub phone: Option<String>,
    pub website: Option<String>,
    /// From the point searched near.
    pub distance_km: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: RestaurantId,
    name: String,
    languages: Vec<String>,
    cuisines: Option<Vec<String>>,
    features: Option<Vec<String>>,
    price_range: Option<i16>,
    speciality: Option<sqlx::types::Json<Translated>>,
    description: Option<sqlx::types::Json<Translated>>,
    street: Option<String>,
    postcode: Option<String>,
    city: Option<String>,
    country: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    phone: Option<String>,
    website: Option<String>,
}

/// The Restaurants matching `search`: nearest first when searching near a
/// point, else by name; at most [`MOST`].
pub async fn search(db: &Db, search: &Search) -> Result<Vec<Listing>, sqlx::Error> {
    let mut tx = db
        .begin_privileged(&Privileged::Job { name: "directory" })
        .await?;
    // Cuisine, price and features narrow it down in the database; names
    // and cities are compared here, accents folded. A Restaurant without a
    // Profile yet is listed, as Restaurants are unless they opt out.
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT r.id, r.name, r.languages, p.cuisines, p.features, p.price_range,
                p.speciality, p.description, p.street, p.postcode, p.city, p.country,
                p.latitude, p.longitude, p.phone, p.website
         FROM restaurants r
         LEFT JOIN restaurant_profiles p ON p.restaurant_id = r.id
         WHERE COALESCE(p.listed, true)
           AND ($1::text IS NULL OR $1 = ANY (p.cuisines))
           AND ($2::smallint IS NULL OR p.price_range <= $2)
           AND COALESCE(p.features, '{}') @> $3::text[]
         ORDER BY r.name",
    )
    .bind(&search.cuisine)
    .bind(search.price_at_most)
    .bind(&search.features)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let name = search.name.as_deref().map(fold).filter(|n| !n.is_empty());
    let city = search.city.as_deref().map(fold).filter(|c| !c.is_empty());
    let mut found: Vec<Listing> = rows
        .into_iter()
        .filter(|r| {
            name.as_ref()
                .is_none_or(|n| fold(&r.name).contains(n.as_str()))
        })
        .filter(|r| {
            city.as_ref()
                .is_none_or(|c| r.city.as_deref().is_some_and(|rc| fold(rc) == *c))
        })
        .map(|r| {
            let location = r
                .latitude
                .zip(r.longitude)
                .map(|(latitude, longitude)| Location {
                    latitude,
                    longitude,
                });
            let distance_km = search.near.zip(location).map(|(a, b)| km_between(a, b));
            Listing {
                id: r.id,
                name: r.name,
                languages: r.languages,
                cuisines: r.cuisines.unwrap_or_default(),
                features: r.features.unwrap_or_default(),
                price_range: r.price_range,
                speciality: r.speciality.map(|j| j.0).unwrap_or_default(),
                description: r.description.map(|j| j.0).unwrap_or_default(),
                address: match (r.street, r.postcode, r.city, r.country) {
                    (Some(street), Some(postcode), Some(city), Some(country)) => Some(Address {
                        street,
                        postcode,
                        city,
                        country,
                    }),
                    _ => None,
                },
                location,
                phone: r.phone,
                website: r.website,
                distance_km,
            }
        })
        .collect();
    if search.near.is_some() {
        // Searching near a point: only Restaurants with a location, close enough.
        let within = search.within_km.unwrap_or(f64::INFINITY);
        found.retain(|l| l.distance_km.is_some_and(|d| d <= within));
        let km = |l: &Listing| l.distance_km.unwrap_or(f64::INFINITY);
        found.sort_by(|a, b| km(a).total_cmp(&km(b)));
    }
    found.truncate(MOST);
    Ok(found)
}

/// Lower case, accents and punctuation spacing removed: "Liège" → "liege".
fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Great-circle distance, in km, rounded to 0.1.
fn km_between(a: Location, b: Location) -> f64 {
    let (la1, la2) = (a.latitude.to_radians(), b.latitude.to_radians());
    let dla = la2 - la1;
    let dlo = (b.longitude - a.longitude).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    let km = 2.0 * 6371.0 * h.sqrt().asin();
    (km * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_without_accents_or_case() {
        assert_eq!(fold("  Liège "), "liege");
        assert_eq!(fold("Chez  MARIE"), "chez marie");
        assert_eq!(fold("Brasserie Ça Va"), "brasserie ca va");
    }

    #[test]
    fn brussels_to_antwerp_is_about_41_km() {
        let grand_place = Location {
            latitude: 50.8467,
            longitude: 4.3525,
        };
        let grote_markt = Location {
            latitude: 51.2211,
            longitude: 4.3997,
        };
        let d = km_between(grand_place, grote_markt);
        assert!((41.0..42.5).contains(&d), "{d}");
    }
}
