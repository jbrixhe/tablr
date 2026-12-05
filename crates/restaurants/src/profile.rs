//! The Restaurant Profile and the Restaurant's own Guest-facing texts.
//!
//! Cuisines and features come from Tablr's fixed lists, translated by Tablr,
//! so the Directory can filter on them in every language (Q72). A free
//! speciality line, the description and the three Guest-facing texts (Q74)
//! are the Restaurant's own words, per language. The address comes with map
//! coordinates entered at setup, for "near me" search (Q73).

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::types::Json;
use tablr_platform::audit;
use tablr_platform::{actor::Actor, db::Db};

use crate::{SetupError, text::Translated};

/// Tablr's cuisines: key, then the label in French, Dutch, English, German.
pub const CUISINES: &[(&str, [&str; 4])] = &[
    ("belgian", ["Belge", "Belgisch", "Belgian", "Belgisch"]),
    ("french", ["Française", "Frans", "French", "Französisch"]),
    (
        "italian",
        ["Italienne", "Italiaans", "Italian", "Italienisch"],
    ),
    ("spanish", ["Espagnole", "Spaans", "Spanish", "Spanisch"]),
    (
        "portuguese",
        ["Portugaise", "Portugees", "Portuguese", "Portugiesisch"],
    ),
    ("greek", ["Grecque", "Grieks", "Greek", "Griechisch"]),
    (
        "mediterranean",
        [
            "Méditerranéenne",
            "Mediterraans",
            "Mediterranean",
            "Mediterran",
        ],
    ),
    (
        "lebanese",
        ["Libanaise", "Libanees", "Lebanese", "Libanesisch"],
    ),
    ("turkish", ["Turque", "Turks", "Turkish", "Türkisch"]),
    (
        "moroccan",
        ["Marocaine", "Marokkaans", "Moroccan", "Marokkanisch"],
    ),
    (
        "african",
        ["Africaine", "Afrikaans", "African", "Afrikanisch"],
    ),
    ("indian", ["Indienne", "Indiaas", "Indian", "Indisch"]),
    ("thai", ["Thaïlandaise", "Thais", "Thai", "Thailändisch"]),
    (
        "vietnamese",
        ["Vietnamienne", "Vietnamees", "Vietnamese", "Vietnamesisch"],
    ),
    ("chinese", ["Chinoise", "Chinees", "Chinese", "Chinesisch"]),
    ("japanese", ["Japonaise", "Japans", "Japanese", "Japanisch"]),
    ("korean", ["Coréenne", "Koreaans", "Korean", "Koreanisch"]),
    (
        "mexican",
        ["Mexicaine", "Mexicaans", "Mexican", "Mexikanisch"],
    ),
    (
        "south_american",
        [
            "Sud-américaine",
            "Zuid-Amerikaans",
            "South American",
            "Südamerikanisch",
        ],
    ),
    (
        "american",
        ["Américaine", "Amerikaans", "American", "Amerikanisch"],
    ),
    (
        "seafood",
        [
            "Poissons et fruits de mer",
            "Vis en zeevruchten",
            "Fish and seafood",
            "Fisch und Meeresfrüchte",
        ],
    ),
    (
        "grill",
        [
            "Grillades",
            "Grill",
            "Grill and steakhouse",
            "Grill und Steakhaus",
        ],
    ),
    (
        "vegetarian",
        ["Végétarienne", "Vegetarisch", "Vegetarian", "Vegetarisch"],
    ),
    ("vegan", ["Végane", "Veganistisch", "Vegan", "Vegan"]),
    (
        "brasserie",
        ["Brasserie", "Brasserie", "Brasserie", "Brasserie"],
    ),
    ("bistro", ["Bistrot", "Bistro", "Bistro", "Bistro"]),
    (
        "fine_dining",
        [
            "Gastronomique",
            "Gastronomisch",
            "Fine dining",
            "Gehobene Küche",
        ],
    ),
    ("pizza", ["Pizzeria", "Pizzeria", "Pizza", "Pizzeria"]),
    ("burgers", ["Burgers", "Burgers", "Burgers", "Burger"]),
    ("brunch", ["Brunch", "Brunch", "Brunch", "Brunch"]),
    ("fusion", ["Fusion", "Fusion", "Fusion", "Fusion"]),
    (
        "world",
        [
            "Cuisine du monde",
            "Wereldkeuken",
            "World cuisine",
            "Internationale Küche",
        ],
    ),
];

/// Tablr's features: key, then the label in French, Dutch, English, German.
pub const FEATURES: &[(&str, [&str; 4])] = &[
    ("terrace", ["Terrasse", "Terras", "Terrace", "Terrasse"]),
    ("garden", ["Jardin", "Tuin", "Garden", "Garten"]),
    (
        "private_room",
        ["Salle privée", "Privézaal", "Private room", "Separee"],
    ),
    (
        "wheelchair_access",
        [
            "Accès PMR",
            "Rolstoeltoegankelijk",
            "Wheelchair access",
            "Rollstuhlgerecht",
        ],
    ),
    (
        "child_friendly",
        [
            "Adapté aux enfants",
            "Kindvriendelijk",
            "Child-friendly",
            "Kinderfreundlich",
        ],
    ),
    (
        "kids_menu",
        ["Menu enfant", "Kindermenu", "Kids' menu", "Kindermenü"],
    ),
    (
        "dogs_welcome",
        [
            "Chiens bienvenus",
            "Honden welkom",
            "Dogs welcome",
            "Hunde willkommen",
        ],
    ),
    (
        "groups_welcome",
        [
            "Groupes bienvenus",
            "Groepen welkom",
            "Groups welcome",
            "Gruppen willkommen",
        ],
    ),
    (
        "vegetarian_options",
        [
            "Options végétariennes",
            "Vegetarische opties",
            "Vegetarian options",
            "Vegetarische Optionen",
        ],
    ),
    (
        "vegan_options",
        [
            "Options véganes",
            "Veganistische opties",
            "Vegan options",
            "Vegane Optionen",
        ],
    ),
    (
        "gluten_free_options",
        [
            "Options sans gluten",
            "Glutenvrije opties",
            "Gluten-free options",
            "Glutenfreie Optionen",
        ],
    ),
    ("halal", ["Halal", "Halal", "Halal", "Halal"]),
    ("organic", ["Bio", "Bio", "Organic", "Bio"]),
    ("wine_bar", ["Bar à vins", "Wijnbar", "Wine bar", "Weinbar"]),
    (
        "craft_beer",
        [
            "Bières artisanales",
            "Speciaalbieren",
            "Craft beer",
            "Craft-Bier",
        ],
    ),
    (
        "cocktails",
        ["Cocktails", "Cocktails", "Cocktails", "Cocktails"],
    ),
    (
        "open_late",
        ["Ouvert tard", "Laat open", "Open late", "Spät geöffnet"],
    ),
    (
        "view",
        ["Belle vue", "Mooi uitzicht", "View", "Schöne Aussicht"],
    ),
    (
        "fireplace",
        ["Feu ouvert", "Open haard", "Fireplace", "Kamin"],
    ),
    ("parking", ["Parking", "Parking", "Parking", "Parkplätze"]),
    (
        "air_conditioning",
        [
            "Climatisation",
            "Airconditioning",
            "Air conditioning",
            "Klimaanlage",
        ],
    ),
    (
        "takeaway",
        ["À emporter", "Afhalen", "Takeaway", "Zum Mitnehmen"],
    ),
];

/// Languages the lists are translated into, in the order of their labels.
const LIST_LANGUAGES: [&str; 4] = ["fr", "nl", "en", "de"];

/// Countries a Restaurant may be in: Belgium and its neighbours.
pub const COUNTRIES: [&str; 5] = ["BE", "NL", "LU", "FR", "DE"];

const MAX_CUISINES: usize = 3;
const MAX_SPECIALITY: usize = 120;
const MAX_DESCRIPTION: usize = 2000;
const MAX_NOTE: usize = 1000;

/// The label of a cuisine or feature key in `lang`, or in English.
pub fn label(list: &[(&str, [&'static str; 4])], key: &str, lang: &str) -> Option<&'static str> {
    let (_, labels) = list.iter().find(|(k, _)| *k == key)?;
    let i = LIST_LANGUAGES.iter().position(|l| *l == lang).unwrap_or(2);
    Some(labels[i])
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub street: String,
    pub postcode: String,
    pub city: String,
    /// ISO 3166 code: BE, NL, LU, FR or DE.
    pub country: String,
}

/// Map coordinates (WGS 84), as copied from a map pin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// Up to 3 keys from [`CUISINES`].
    pub cuisines: Vec<String>,
    /// Keys from [`FEATURES`].
    pub features: Vec<String>,
    /// 1 (€) to 4 (€€€€).
    pub price_range: Option<i16>,
    /// One line of the Restaurant's own: "Moules-frites toute l'année".
    pub speciality: Translated,
    pub description: Translated,
    pub address: Option<Address>,
    pub location: Option<Location>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
    /// Listed in the Directory; Restaurants are listed unless they opt out.
    pub listed: bool,
    /// Shown in the Booking Widget before the Guest confirms.
    pub booking_note: Translated,
    /// Added to the confirmation email.
    pub confirmation_note: Translated,
    /// Shown in the Booking Widget and in emails.
    pub cancellation_policy: Translated,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            cuisines: vec![],
            features: vec![],
            price_range: None,
            speciality: Translated::default(),
            description: Translated::default(),
            address: None,
            location: None,
            phone: None,
            email: None,
            website: None,
            listed: true,
            booking_note: Translated::default(),
            confirmation_note: Translated::default(),
            cancellation_policy: Translated::default(),
        }
    }
}

impl Profile {
    /// Checks the Profile against Tablr's lists and the Restaurant's
    /// `languages`, and tidies it: trims contact details and drops empty ones.
    pub fn validate(mut self, languages: &[String]) -> Result<Self, SetupError> {
        let invalid = |msg: String| Err(SetupError::Invalid(msg));
        if self.cuisines.len() > MAX_CUISINES {
            return invalid(format!("at most {MAX_CUISINES} cuisines"));
        }
        known_and_distinct("cuisine", &self.cuisines, CUISINES)?;
        known_and_distinct("feature", &self.features, FEATURES)?;
        if self.price_range.is_some_and(|p| !(1..=4).contains(&p)) {
            return invalid("the price range is € to €€€€ (1 to 4)".into());
        }

        self.speciality
            .validate_optional("The speciality", languages, MAX_SPECIALITY)?;
        self.description
            .validate_optional("The description", languages, MAX_DESCRIPTION)?;
        self.booking_note
            .validate_optional("The booking note", languages, MAX_NOTE)?;
        self.confirmation_note
            .validate_optional("The confirmation note", languages, MAX_NOTE)?;
        self.cancellation_policy.validate_optional(
            "The cancellation policy",
            languages,
            MAX_NOTE,
        )?;

        if let Some(a) = &mut self.address {
            for (what, field) in [
                ("street", &mut a.street),
                ("postcode", &mut a.postcode),
                ("city", &mut a.city),
                ("country", &mut a.country),
            ] {
                *field = field.trim().to_owned();
                if field.is_empty() {
                    return invalid(format!("the address needs a {what}"));
                }
            }
            a.country = a.country.to_uppercase();
            if !COUNTRIES.contains(&a.country.as_str()) {
                return invalid(format!("the country is one of {}", COUNTRIES.join(", ")));
            }
        }
        if let Some(l) = self.location
            && !((41.0..=56.0).contains(&l.latitude) && (-6.0..=16.0).contains(&l.longitude))
        {
            return invalid("the map coordinates are not in Belgium or a neighbouring country (latitude first, then longitude)".into());
        }

        self.phone = tidy(self.phone);
        self.email = tidy(self.email);
        self.website = tidy(self.website);
        if let Some(phone) = &self.phone {
            let digits = phone.chars().filter(char::is_ascii_digit).count();
            let allowed = phone
                .chars()
                .all(|c| c.is_ascii_digit() || " +()-./".contains(c));
            if !allowed || !(8..=15).contains(&digits) {
                return invalid(format!("{phone:?} is not a phone number"));
            }
        }
        if let Some(email) = &self.email {
            let ok = email.split_once('@').is_some_and(|(local, domain)| {
                !local.is_empty() && domain.contains('.') && !domain.starts_with('.')
            }) && !email.contains(char::is_whitespace);
            if !ok {
                return invalid(format!("{email:?} is not an email address"));
            }
        }
        if let Some(website) = &self.website
            && !(website.starts_with("https://") || website.starts_with("http://"))
        {
            return invalid(format!("the website {website:?} starts with https://"));
        }
        Ok(self)
    }
}

fn known_and_distinct(
    what: &str,
    keys: &[String],
    list: &[(&str, [&str; 4])],
) -> Result<(), SetupError> {
    for (i, key) in keys.iter().enumerate() {
        if !list.iter().any(|(k, _)| k == key) {
            return Err(SetupError::Invalid(format!("unknown {what} {key:?}")));
        }
        if keys[..i].contains(key) {
            return Err(SetupError::Invalid(format!("{what} {key:?} appears twice")));
        }
    }
    Ok(())
}

fn tidy(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

// --- Database ---------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct Row {
    cuisines: Vec<String>,
    features: Vec<String>,
    price_range: Option<i16>,
    speciality: Json<Translated>,
    description: Json<Translated>,
    street: Option<String>,
    postcode: Option<String>,
    city: Option<String>,
    country: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    phone: Option<String>,
    email: Option<String>,
    website: Option<String>,
    listed: bool,
    booking_note: Json<Translated>,
    confirmation_note: Json<Translated>,
    cancellation_policy: Json<Translated>,
}

impl From<Row> for Profile {
    fn from(r: Row) -> Self {
        let address = match (r.street, r.postcode, r.city, r.country) {
            (Some(street), Some(postcode), Some(city), Some(country)) => Some(Address {
                street,
                postcode,
                city,
                country,
            }),
            _ => None,
        };
        let location = r
            .latitude
            .zip(r.longitude)
            .map(|(latitude, longitude)| Location {
                latitude,
                longitude,
            });
        Self {
            cuisines: r.cuisines,
            features: r.features,
            price_range: r.price_range,
            speciality: r.speciality.0,
            description: r.description.0,
            address,
            location,
            phone: r.phone,
            email: r.email,
            website: r.website,
            listed: r.listed,
            booking_note: r.booking_note.0,
            confirmation_note: r.confirmation_note.0,
            cancellation_policy: r.cancellation_policy.0,
        }
    }
}

/// The Restaurant's Profile; an empty one (listed) until it is first saved.
pub async fn profile(db: &Db, actor: &Actor) -> Result<Profile, SetupError> {
    let mut tx = db.begin(actor).await?;
    let row: Option<Row> = sqlx::query_as(
        "SELECT cuisines, features, price_range, speciality, description,
                street, postcode, city, country, latitude, longitude,
                phone, email, website, listed,
                booking_note, confirmation_note, cancellation_policy
         FROM restaurant_profiles",
    )
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row.map(Profile::from).unwrap_or_default())
}

/// Replaces the Restaurant's Profile. Managers only. Returns it as saved.
pub async fn set_profile(db: &Db, actor: &Actor, profile: Profile) -> Result<Profile, SetupError> {
    crate::require_sensitive(actor)?;
    let mut tx = db.begin(actor).await?;
    let languages: Vec<String> = sqlx::query_scalar("SELECT languages FROM restaurants")
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(SetupError::NotFound("Restaurant"))?;
    let p = profile.validate(&languages)?;
    let a = p.address.as_ref();
    sqlx::query(
        "INSERT INTO restaurant_profiles (
            restaurant_id, cuisines, features, price_range, speciality, description,
            street, postcode, city, country, latitude, longitude,
            phone, email, website, listed,
            booking_note, confirmation_note, cancellation_policy, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
                 $13, $14, $15, $16, $17, $18, $19, now())
         ON CONFLICT (restaurant_id) DO UPDATE SET
            cuisines = EXCLUDED.cuisines, features = EXCLUDED.features,
            price_range = EXCLUDED.price_range, speciality = EXCLUDED.speciality,
            description = EXCLUDED.description, street = EXCLUDED.street,
            postcode = EXCLUDED.postcode, city = EXCLUDED.city, country = EXCLUDED.country,
            latitude = EXCLUDED.latitude, longitude = EXCLUDED.longitude,
            phone = EXCLUDED.phone, email = EXCLUDED.email, website = EXCLUDED.website,
            listed = EXCLUDED.listed, booking_note = EXCLUDED.booking_note,
            confirmation_note = EXCLUDED.confirmation_note,
            cancellation_policy = EXCLUDED.cancellation_policy, updated_at = now()",
    )
    .bind(actor.restaurant)
    .bind(&p.cuisines)
    .bind(&p.features)
    .bind(p.price_range)
    .bind(Json(&p.speciality))
    .bind(Json(&p.description))
    .bind(a.map(|a| &a.street))
    .bind(a.map(|a| &a.postcode))
    .bind(a.map(|a| &a.city))
    .bind(a.map(|a| &a.country))
    .bind(p.location.map(|l| l.latitude))
    .bind(p.location.map(|l| l.longitude))
    .bind(&p.phone)
    .bind(&p.email)
    .bind(&p.website)
    .bind(p.listed)
    .bind(Json(&p.booking_note))
    .bind(Json(&p.confirmation_note))
    .bind(Json(&p.cancellation_policy))
    .execute(&mut *tx)
    .await?;
    audit::record(&mut tx, actor, "profile.changed", json!({})).await?;
    tx.commit().await?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs() -> Vec<String> {
        vec!["fr".into(), "en".into()]
    }

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| (*k).to_owned()).collect()
    }

    #[test]
    fn every_list_entry_is_unique_and_translated() {
        for list in [CUISINES, FEATURES] {
            for (i, (key, labels)) in list.iter().enumerate() {
                assert!(!list[..i].iter().any(|(k, _)| k == key), "{key} twice");
                assert!(labels.iter().all(|l| !l.trim().is_empty()), "{key}");
            }
        }
        assert!(CUISINES.len() >= 30 && FEATURES.len() >= 20);
    }

    #[test]
    fn labels_follow_the_language_and_fall_back_to_english() {
        assert_eq!(label(CUISINES, "belgian", "nl"), Some("Belgisch"));
        assert_eq!(label(FEATURES, "terrace", "en"), Some("Terrace"));
        assert_eq!(label(FEATURES, "terrace", "it"), Some("Terrace"));
        assert_eq!(label(CUISINES, "martian", "fr"), None);
    }

    #[test]
    fn cuisines_and_features_come_from_the_lists() {
        let ok = Profile {
            cuisines: keys(&["belgian", "brasserie"]),
            features: keys(&["terrace", "kids_menu"]),
            price_range: Some(2),
            ..Profile::default()
        };
        assert!(ok.clone().validate(&langs()).is_ok());
        for bad in [
            Profile {
                cuisines: keys(&["belgian", "french", "italian", "greek"]),
                ..ok.clone()
            },
            Profile {
                cuisines: keys(&["belge"]),
                ..ok.clone()
            },
            Profile {
                features: keys(&["terrace", "terrace"]),
                ..ok.clone()
            },
            Profile {
                price_range: Some(5),
                ..ok.clone()
            },
        ] {
            assert!(bad.clone().validate(&langs()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_location_is_in_belgium_or_a_neighbour() {
        let at = |latitude, longitude| Profile {
            location: Some(Location {
                latitude,
                longitude,
            }),
            ..Profile::default()
        };
        // Place Flagey, Ixelles.
        assert!(at(50.8275, 4.3725).validate(&langs()).is_ok());
        // Latitude and longitude swapped.
        assert!(at(4.3725, 50.8275).validate(&langs()).is_err());
    }

    #[test]
    fn contact_details_are_tidied_and_checked() {
        let p = Profile {
            phone: Some(" +32 2 123 45 67 ".into()),
            email: Some("".into()),
            website: Some("https://chez-marie.be".into()),
            address: Some(Address {
                street: " Rue du Bailli 1 ".into(),
                postcode: "1050".into(),
                city: "Ixelles".into(),
                country: "be".into(),
            }),
            ..Profile::default()
        }
        .validate(&langs())
        .unwrap();
        assert_eq!(p.phone.as_deref(), Some("+32 2 123 45 67"));
        assert_eq!(p.email, None);
        let a = p.address.unwrap();
        assert_eq!(
            (a.street.as_str(), a.country.as_str()),
            ("Rue du Bailli 1", "BE")
        );

        for bad in [
            Profile {
                phone: Some("call us".into()),
                ..Profile::default()
            },
            Profile {
                email: Some("marie@".into()),
                ..Profile::default()
            },
            Profile {
                website: Some("chez-marie.be".into()),
                ..Profile::default()
            },
            Profile {
                address: Some(Address {
                    street: "Rue du Bailli 1".into(),
                    postcode: "1050".into(),
                    city: "Ixelles".into(),
                    country: "IT".into(),
                }),
                ..Profile::default()
            },
        ] {
            assert!(bad.clone().validate(&langs()).is_err(), "{bad:?}");
        }
    }
}
