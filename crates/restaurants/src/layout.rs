//! A Restaurant and its layout: Areas, Tables and Table Combinations.

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::types::Json;
use tablr_platform::audit;
use tablr_platform::{
    actor::{Actor, Privileged, RestaurantId},
    db::{Db, Tx},
    id,
};

use crate::{SetupError, guard, text::Translated};

id!(
    /// An Area.
    AreaId
);
id!(
    /// A Table.
    TableId
);
id!(
    /// A Table Combination.
    CombinationId
);

/// The smallest and largest Party Size a Table or Table Combination seats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartySizes {
    pub min: i32,
    pub max: i32,
}

impl PartySizes {
    pub fn new(min: i32, max: i32) -> Result<Self, SetupError> {
        if min < 1 || max < min {
            return Err(SetupError::Invalid(format!(
                "Party Sizes {min} to {max}: need 1 ≤ minimum ≤ maximum"
            )));
        }
        Ok(Self { min, max })
    }

    pub fn seats(&self, party_size: i32) -> bool {
        (self.min..=self.max).contains(&party_size)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Restaurant {
    pub id: RestaurantId,
    pub name: String,
    /// IANA time zone, e.g. `Europe/Brussels`.
    pub time_zone: String,
    /// Languages offered to Guests; the first is the default.
    pub languages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Area {
    pub id: AreaId,
    pub name: Translated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Table {
    pub id: TableId,
    pub area: AreaId,
    pub name: String,
    pub party_sizes: PartySizes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TableCombination {
    pub id: CombinationId,
    pub area: AreaId,
    pub name: String,
    pub party_sizes: PartySizes,
    /// At least two Tables, all in `area`, sorted.
    pub tables: Vec<TableId>,
}

/// Everything in a Restaurant that can be booked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Layout {
    /// In the order the Manager set; the booking engine fills them in this
    /// order when Tables fit equally well.
    pub areas: Vec<Area>,
    pub tables: Vec<Table>,
    pub combinations: Vec<TableCombination>,
}

/// What the Agency fills in to set up a Restaurant.
#[derive(Debug, Clone)]
pub struct NewRestaurant {
    pub name: String,
    /// Default `Europe/Brussels`.
    pub time_zone: Option<String>,
    /// Default French, then English.
    pub languages: Option<Vec<String>>,
}

/// Sets up a new Restaurant. Only the Agency does this, across Restaurants.
pub async fn create_restaurant(
    db: &Db,
    by: &Privileged,
    new: NewRestaurant,
) -> Result<Restaurant, SetupError> {
    if !matches!(by, Privileged::Agency { .. }) {
        return Err(SetupError::Forbidden);
    }
    let name = non_empty("Restaurant name", &new.name)?;
    let time_zone = new.time_zone.unwrap_or_else(|| "Europe/Brussels".into());
    if jiff::tz::TimeZone::get(&time_zone).is_err() {
        return Err(SetupError::Invalid(format!(
            "unknown time zone {time_zone:?}"
        )));
    }
    let languages = new
        .languages
        .unwrap_or_else(|| vec!["fr".into(), "en".into()]);
    validate_languages(&languages)?;

    let restaurant = Restaurant {
        id: RestaurantId::new(),
        name,
        time_zone,
        languages,
    };
    let mut tx = db.begin_privileged(by).await?;
    sqlx::query("INSERT INTO restaurants (id, name, time_zone, languages) VALUES ($1, $2, $3, $4)")
        .bind(restaurant.id)
        .bind(&restaurant.name)
        .bind(&restaurant.time_zone)
        .bind(&restaurant.languages)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(restaurant)
}

/// The Actor's Restaurant.
pub async fn restaurant(db: &Db, actor: &Actor) -> Result<Restaurant, SetupError> {
    let mut tx = db.begin(actor).await?;
    let restaurant = load_restaurant(&mut tx).await?;
    tx.commit().await?;
    Ok(restaurant)
}

/// Adds an Area; `name` is shown to Guests, so it needs the default language.
pub async fn add_area(db: &Db, actor: &Actor, name: Translated) -> Result<Area, SetupError> {
    require_manager(actor)?;
    let mut tx = db.begin(actor).await?;
    let restaurant = load_restaurant(&mut tx).await?;
    name.validate("Area name", &restaurant.languages)?;

    let area = Area {
        id: AreaId::new(),
        name,
    };
    sqlx::query(
        "INSERT INTO areas (id, restaurant_id, name, position)
         VALUES ($1, $2, $3, (SELECT count(*) FROM areas))",
    )
    .bind(area.id)
    .bind(actor.restaurant)
    .bind(Json(&area.name))
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        actor,
        "area.added",
        json!({ "area": area.id, "name": area.name }),
    )
    .await?;
    tx.commit().await?;
    Ok(area)
}

/// Adds a Table to one of the Restaurant's Areas.
pub async fn add_table(
    db: &Db,
    actor: &Actor,
    area: AreaId,
    name: &str,
    party_sizes: PartySizes,
) -> Result<Table, SetupError> {
    require_manager(actor)?;
    let table = Table {
        id: TableId::new(),
        area,
        name: non_empty("Table name", name)?,
        party_sizes,
    };
    let mut tx = db.begin(actor).await?;
    // The composite foreign key rejects an Area of another Restaurant too;
    // checking first gives a clear error.
    area_exists(&mut tx, area).await?;
    sqlx::query(
        "INSERT INTO tables (id, restaurant_id, area_id, name, min_party_size, max_party_size)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(table.id)
    .bind(actor.restaurant)
    .bind(area)
    .bind(&table.name)
    .bind(party_sizes.min)
    .bind(party_sizes.max)
    .execute(&mut *tx)
    .await
    .map_err(|e| name_taken(e, &table.name))?;
    audit::record(&mut tx, actor, "table.added", json!({ "table": table.id, "name": table.name, "party_sizes": [table.party_sizes.min, table.party_sizes.max] })).await?;
    tx.commit().await?;
    Ok(table)
}

/// Declares that `tables` can be pushed together and assigned as a unit. They
/// must be at least two, and all in the same Area.
pub async fn add_combination(
    db: &Db,
    actor: &Actor,
    name: &str,
    tables: &[TableId],
    party_sizes: PartySizes,
) -> Result<TableCombination, SetupError> {
    require_manager(actor)?;
    let name = non_empty("Table Combination name", name)?;
    let mut members = tables.to_vec();
    members.sort();
    members.dedup();
    if members.len() < 2 {
        return Err(SetupError::Invalid(
            "a Table Combination needs at least two different Tables".into(),
        ));
    }

    let mut tx = db.begin(actor).await?;
    let areas: Vec<AreaId> = sqlx::query_scalar(
        "SELECT DISTINCT area_id FROM tables WHERE id = ANY($1) AND removed_at IS NULL",
    )
    .bind(&members)
    .fetch_all(&mut *tx)
    .await?;
    let found: i64 =
        sqlx::query_scalar("SELECT count(*) FROM tables WHERE id = ANY($1) AND removed_at IS NULL")
            .bind(&members)
            .fetch_one(&mut *tx)
            .await?;
    if found != members.len() as i64 {
        return Err(SetupError::NotFound("Table"));
    }
    let [area] = areas[..] else {
        return Err(SetupError::Invalid(
            "the Tables of a Table Combination must all be in the same Area".into(),
        ));
    };

    let combination = TableCombination {
        id: CombinationId::new(),
        area,
        name,
        party_sizes,
        tables: members,
    };
    sqlx::query(
        "INSERT INTO table_combinations
            (id, restaurant_id, area_id, name, min_party_size, max_party_size)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(combination.id)
    .bind(actor.restaurant)
    .bind(area)
    .bind(&combination.name)
    .bind(party_sizes.min)
    .bind(party_sizes.max)
    .execute(&mut *tx)
    .await
    .map_err(|e| name_taken(e, &combination.name))?;
    sqlx::query(
        "INSERT INTO table_combination_members (restaurant_id, combination_id, table_id)
         SELECT $1, $2, unnest($3::uuid[])",
    )
    .bind(actor.restaurant)
    .bind(combination.id)
    .bind(&combination.tables)
    .execute(&mut *tx)
    .await?;
    audit::record(&mut tx, actor, "combination.added", json!({ "combination": combination.id, "name": combination.name, "tables": combination.tables })).await?;
    tx.commit().await?;
    Ok(combination)
}

/// The Restaurant's Areas, Tables and Table Combinations.
pub async fn layout(db: &Db, actor: &Actor) -> Result<Layout, SetupError> {
    let mut tx = db.begin(actor).await?;
    let layout = load_layout(&mut tx).await?;
    tx.commit().await?;
    Ok(layout)
}

/// The layout, within a transaction already isolated to the Restaurant.
pub async fn load_layout(tx: &mut Tx) -> Result<Layout, SetupError> {
    let areas = sqlx::query_as::<_, (AreaId, Json<Translated>)>(
        "SELECT id, name FROM areas ORDER BY position, id",
    )
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .map(|(id, Json(name))| Area { id, name })
    .collect();

    let tables = sqlx::query_as::<_, (TableId, AreaId, String, i32, i32)>(
        "SELECT id, area_id, name, min_party_size, max_party_size FROM tables
         WHERE removed_at IS NULL ORDER BY name",
    )
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .map(|(id, area, name, min, max)| Table {
        id,
        area,
        name,
        party_sizes: PartySizes { min, max },
    })
    .collect();

    let combinations =
        sqlx::query_as::<_, (CombinationId, AreaId, String, i32, i32, Vec<TableId>)>(
            "SELECT c.id, c.area_id, c.name, c.min_party_size, c.max_party_size,
                array_agg(m.table_id ORDER BY m.table_id)
         FROM table_combinations c
         JOIN table_combination_members m ON m.combination_id = c.id
         WHERE c.removed_at IS NULL
         GROUP BY c.id
         ORDER BY c.name",
        )
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .map(|(id, area, name, min, max, tables)| TableCombination {
            id,
            area,
            name,
            party_sizes: PartySizes { min, max },
            tables,
        })
        .collect();

    Ok(Layout {
        areas,
        tables,
        combinations,
    })
}

/// Removes a Table, and the Table Combinations it is part of. Refused while
/// an upcoming Booking holds it. Managers only.
pub async fn remove_table(db: &Db, actor: &Actor, id: TableId) -> Result<(), SetupError> {
    require_manager(actor)?;
    let mut tx = db.begin(actor).await?;
    let removed =
        sqlx::query("UPDATE tables SET removed_at = now() WHERE id = $1 AND removed_at IS NULL")
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    if removed == 0 {
        return Err(SetupError::NotFound("Table"));
    }
    sqlx::query(
        "UPDATE table_combinations SET removed_at = now()
         WHERE removed_at IS NULL
           AND id IN (SELECT combination_id FROM table_combination_members WHERE table_id = $1)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    guard::tables_still_fit(&mut tx).await?;
    audit::record(&mut tx, actor, "table.removed", json!({ "table": id })).await?;
    tx.commit().await?;
    Ok(())
}

/// Changes the Party Sizes a Table seats. Refused if an upcoming Booking on
/// it alone would no longer fit. Managers only.
pub async fn set_table_party_sizes(
    db: &Db,
    actor: &Actor,
    id: TableId,
    party_sizes: PartySizes,
) -> Result<(), SetupError> {
    require_manager(actor)?;
    let mut tx = db.begin(actor).await?;
    let changed = sqlx::query(
        "UPDATE tables SET min_party_size = $2, max_party_size = $3
         WHERE id = $1 AND removed_at IS NULL",
    )
    .bind(id)
    .bind(party_sizes.min)
    .bind(party_sizes.max)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(SetupError::NotFound("Table"));
    }
    guard::tables_still_fit(&mut tx).await?;
    audit::record(
        &mut tx,
        actor,
        "table.party_sizes_changed",
        json!({ "table": id, "party_sizes": [party_sizes.min, party_sizes.max] }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Removes a Table Combination. Refused while an upcoming Booking uses it.
/// Managers only.
pub async fn remove_combination(
    db: &Db,
    actor: &Actor,
    id: CombinationId,
) -> Result<(), SetupError> {
    require_manager(actor)?;
    let mut tx = db.begin(actor).await?;
    let removed = sqlx::query(
        "UPDATE table_combinations SET removed_at = now() WHERE id = $1 AND removed_at IS NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if removed == 0 {
        return Err(SetupError::NotFound("Table Combination"));
    }
    guard::tables_still_fit(&mut tx).await?;
    audit::record(
        &mut tx,
        actor,
        "combination.removed",
        json!({ "combination": id }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

fn require_manager(actor: &Actor) -> Result<(), SetupError> {
    crate::require_sensitive(actor)
}

fn non_empty(what: &str, value: &str) -> Result<String, SetupError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(SetupError::Invalid(format!("{what} is empty")));
    }
    Ok(value.to_owned())
}

fn validate_languages(languages: &[String]) -> Result<(), SetupError> {
    if languages.is_empty() {
        return Err(SetupError::Invalid("a Restaurant needs a language".into()));
    }
    for (i, lang) in languages.iter().enumerate() {
        if lang.len() != 2 || !lang.bytes().all(|b| b.is_ascii_lowercase()) {
            return Err(SetupError::Invalid(format!(
                "language {lang:?}: use a two-letter code such as fr"
            )));
        }
        if languages[..i].contains(lang) {
            return Err(SetupError::Invalid(format!(
                "language {lang} is listed twice"
            )));
        }
    }
    Ok(())
}

/// The Restaurant, within a transaction already isolated to it.
pub async fn load_restaurant(tx: &mut Tx) -> Result<Restaurant, SetupError> {
    sqlx::query_as::<_, (RestaurantId, String, String, Vec<String>)>(
        "SELECT id, name, time_zone, languages FROM restaurants",
    )
    .fetch_optional(&mut **tx)
    .await?
    .map(|(id, name, time_zone, languages)| Restaurant {
        id,
        name,
        time_zone,
        languages,
    })
    .ok_or(SetupError::NotFound("Restaurant"))
}

async fn area_exists(tx: &mut Tx, area: AreaId) -> Result<(), SetupError> {
    let found: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM areas WHERE id = $1)")
        .bind(area)
        .fetch_one(&mut **tx)
        .await?;
    if found {
        Ok(())
    } else {
        Err(SetupError::NotFound("Area"))
    }
}

/// Turns a unique-name violation into [`SetupError::NameTaken`].
fn name_taken(err: sqlx::Error, name: &str) -> SetupError {
    if err.as_database_error().and_then(|e| e.code()).as_deref() == Some("23505") {
        SetupError::NameTaken(name.to_owned())
    } else {
        SetupError::Database(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn party_sizes_need_a_sensible_range() {
        assert!(PartySizes::new(2, 4).is_ok());
        assert!(PartySizes::new(0, 2).is_err());
        assert!(PartySizes::new(4, 2).is_err());
        assert!(PartySizes::new(2, 4).unwrap().seats(4));
        assert!(!PartySizes::new(2, 4).unwrap().seats(5));
    }

    #[test]
    fn languages_are_two_letter_codes_listed_once() {
        assert!(validate_languages(&["fr".into(), "en".into()]).is_ok());
        assert!(validate_languages(&[]).is_err());
        assert!(validate_languages(&["fr-BE".into()]).is_err());
        assert!(validate_languages(&["fr".into(), "fr".into()]).is_err());
    }
}
