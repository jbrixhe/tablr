//! Guests: each Restaurant's own, recognised by email address or phone
//! number (Q75). Nothing about a Guest is shared between Restaurants.

use serde::Serialize;
use tablr_platform::{db::Tx, id};

id!(
    /// A Guest of one Restaurant.
    GuestId
);

#[derive(Debug, thiserror::Error)]
pub enum GuestError {
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// Contact details as typed by a Guest or by Staff.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
}

/// Contact details, checked and in their stored form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Contact {
    pub name: String,
    /// Lower-case.
    pub email: Option<String>,
    /// `+<country code><number>`, digits only.
    pub phone: Option<String>,
}

impl Details {
    /// Checks the details and puts them in stored form. A phone number
    /// without a country code is read as a number in `country` (ISO 3166,
    /// e.g. `BE`).
    pub fn contact(&self, country: &str) -> Result<Contact, GuestError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(GuestError::Invalid("a name is required".into()));
        }
        if name.chars().count() > 200 {
            return Err(GuestError::Invalid("the name is too long".into()));
        }
        let given = |v: &Option<String>| {
            v.as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        Ok(Contact {
            name: name.to_owned(),
            email: given(&self.email).map(|e| email(&e)).transpose()?,
            phone: given(&self.phone).map(|p| phone(&p, country)).transpose()?,
        })
    }
}

/// An email address, lower-cased.
pub fn email(raw: &str) -> Result<String, GuestError> {
    let e = raw.trim().to_lowercase();
    let ok = !e.contains(char::is_whitespace)
        && e.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && !domain.contains('@')
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        });
    if ok {
        Ok(e)
    } else {
        Err(GuestError::Invalid(format!(
            "{raw:?} is not an email address"
        )))
    }
}

/// Calling codes of the countries a Restaurant may be in.
fn calling_code(country: &str) -> Option<&'static str> {
    Some(match country {
        "BE" => "32",
        "NL" => "31",
        "LU" => "352",
        "FR" => "33",
        "DE" => "49",
        _ => return None,
    })
}

/// A phone number as `+<country code><number>`. "0475 12 34 56" in Belgium
/// becomes "+32475123456"; "0032 …" and "+32 (0) …" are read the same way.
pub fn phone(raw: &str, country: &str) -> Result<String, GuestError> {
    let invalid = || GuestError::Invalid(format!("{raw:?} is not a phone number"));
    let trimmed = raw.trim().replace("(0)", "");
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || " +()-./".contains(c))
        || trimmed.chars().skip(1).any(|c| c == '+')
    {
        return Err(invalid());
    }
    let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
    let international = if trimmed.starts_with('+') {
        digits
    } else if let Some(rest) = digits.strip_prefix("00") {
        rest.to_owned()
    } else {
        let code = calling_code(country).ok_or_else(invalid)?;
        match digits.strip_prefix('0') {
            Some(national) => format!("{code}{national}"),
            // Luxembourg numbers have no leading 0.
            None if country == "LU" => format!("{code}{digits}"),
            None => return Err(invalid()),
        }
    };
    if !(8..=15).contains(&international.len()) || international.starts_with('0') {
        return Err(invalid());
    }
    Ok(format!("+{international}"))
}

/// The Guest these details belong to, created if new (Q75): the Guest with
/// this email address, otherwise the one with this phone number. A missing
/// email or phone number is filled in when no other Guest has it. Runs in a
/// transaction isolated to the Restaurant.
pub async fn find_or_create(
    tx: &mut Tx,
    contact: &Contact,
    language: &str,
) -> Result<GuestId, GuestError> {
    // One matching at a time per Restaurant, so two Bookings for the same new
    // Guest do not both create one.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('guests:' || current_restaurant_id()::text, 0))")
        .execute(&mut **tx)
        .await?;

    let by_email = match &contact.email {
        Some(e) => {
            sqlx::query_scalar::<_, GuestId>("SELECT id FROM guests WHERE email = $1")
                .bind(e)
                .fetch_optional(&mut **tx)
                .await?
        }
        None => None,
    };
    let by_phone = match &contact.phone {
        Some(p) => {
            sqlx::query_scalar::<_, GuestId>("SELECT id FROM guests WHERE phone = $1")
                .bind(p)
                .fetch_optional(&mut **tx)
                .await?
        }
        None => None,
    };

    if let Some(id) = by_email.or(by_phone) {
        // Fill in what the Guest did not have yet, unless another Guest has it.
        sqlx::query(
            "UPDATE guests SET
                email = coalesce(email, CASE WHEN NOT EXISTS
                    (SELECT 1 FROM guests g WHERE g.email = $2) THEN $2 END),
                phone = coalesce(phone, CASE WHEN NOT EXISTS
                    (SELECT 1 FROM guests g WHERE g.phone = $3) THEN $3 END)
             WHERE id = $1",
        )
        .bind(id)
        .bind(&contact.email)
        .bind(&contact.phone)
        .execute(&mut **tx)
        .await?;
        return Ok(id);
    }

    let id = GuestId::new();
    sqlx::query(
        "INSERT INTO guests (id, restaurant_id, name, email, phone, language)
         VALUES ($1, current_restaurant_id(), $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(&contact.name)
    .bind(&contact.email)
    .bind(&contact.phone)
    .bind(language)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn belgian_numbers_in_every_usual_form_are_the_same() {
        for raw in [
            "0475 12 34 56",
            "0475/12.34.56",
            "+32 475 12 34 56",
            "+32 (0)475 123456",
            "0032 475 12 34 56",
        ] {
            assert_eq!(phone(raw, "BE").unwrap(), "+32475123456", "{raw}");
        }
        assert_eq!(phone("02 123 45 67", "BE").unwrap(), "+3221234567");
    }

    #[test]
    fn numbers_follow_the_restaurants_country_unless_international() {
        assert_eq!(phone("06 12 34 56 78", "FR").unwrap(), "+33612345678");
        assert_eq!(phone("621 123 456", "LU").unwrap(), "+352621123456");
        assert_eq!(phone("+33 6 12 34 56 78", "BE").unwrap(), "+33612345678");
    }

    #[test]
    fn what_is_not_a_phone_number_is_refused() {
        for raw in [
            "call me",
            "123",
            "+32 475 +12",
            "475 12 34 56",
            "0000000000000000",
        ] {
            assert!(phone(raw, "BE").is_err(), "{raw}");
        }
    }

    #[test]
    fn emails_are_lower_cased_and_checked() {
        assert_eq!(email(" Marie@Example.BE ").unwrap(), "marie@example.be");
        for raw in [
            "marie",
            "marie@",
            "@example.be",
            "marie@example",
            "ma rie@example.be",
        ] {
            assert!(email(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn details_need_a_name_and_tidy_the_rest() {
        let c = Details {
            name: " Marie ".into(),
            email: Some(" ".into()),
            phone: Some("0475 12 34 56".into()),
        }
        .contact("BE")
        .unwrap();
        assert_eq!(c.name, "Marie");
        assert_eq!(c.email, None);
        assert_eq!(c.phone.as_deref(), Some("+32475123456"));
        assert!(Details::default().contact("BE").is_err());
    }
}
