//! Who works at a Restaurant: Managers invite people as Managers or Staff,
//! change their role and remove them. A Restaurant always keeps a Manager.

use jiff::Timestamp;
use serde::Serialize;
use serde_json::json;
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, RestaurantId, Role},
    audit,
    db::{Db, Tx},
};

use crate::{IdentityError, parse_role, role_name};

/// Someone invited to the Restaurant.
#[derive(Debug, Clone)]
pub struct Invitation {
    pub email: String,
    pub name: String,
    /// `fr`, `nl`, `en` or `de`.
    pub language: String,
    pub role: Role,
}

/// A Member of the Restaurant, as its Managers see them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Member {
    pub person: PersonId,
    pub name: String,
    pub email: String,
    #[serde(serialize_with = "serialize_role")]
    pub role: Role,
    pub invited_at: Timestamp,
    /// `None` until their first login.
    pub joined_at: Option<Timestamp>,
}

fn serialize_role<S: serde::Serializer>(role: &Role, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(role_name(*role))
}

/// Invites someone, creating them if Tablr does not know their email yet.
/// Managers (and the Agency) only. Returns the person.
pub async fn invite(
    db: &Db,
    actor: &Actor,
    invitation: Invitation,
) -> Result<PersonId, IdentityError> {
    require_sensitive(actor)?;
    let email = invitation.email.trim().to_lowercase();
    let name = invitation.name.trim();
    if !valid_email(&email) {
        return Err(IdentityError::Invalid(format!(
            "{email:?} is not an email address"
        )));
    }
    if name.is_empty() {
        return Err(IdentityError::Invalid("a name is required".into()));
    }
    if !["fr", "nl", "en", "de"].contains(&invitation.language.as_str()) {
        return Err(IdentityError::Invalid(format!(
            "{:?} is not a language Tablr speaks",
            invitation.language
        )));
    }

    let mut tx = db.begin(actor).await?;
    let person: PersonId = sqlx::query_scalar("SELECT person_for_invitation($1, $2, $3)")
        .bind(&email)
        .bind(name)
        .bind(&invitation.language)
        .fetch_one(&mut *tx)
        .await?;
    let added = sqlx::query(
        "INSERT INTO memberships (restaurant_id, person_id, role, invited_by)
         VALUES (current_restaurant_id(), $1, $2, $3)
         ON CONFLICT DO NOTHING",
    )
    .bind(person)
    .bind(role_name(invitation.role))
    .bind(actor.person())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if added == 0 {
        return Err(IdentityError::Invalid(format!(
            "{email} is already a Member of this Restaurant"
        )));
    }
    audit::record(
        &mut tx,
        actor,
        "membership.invited",
        json!({ "person": person, "role": role_name(invitation.role) }),
    )
    .await?;
    tx.commit().await?;
    Ok(person)
}

/// The Restaurant's Members, by name. Managers only.
pub async fn members(db: &Db, actor: &Actor) -> Result<Vec<Member>, IdentityError> {
    require_manager(actor)?;
    let mut tx = db.begin(actor).await?;
    let rows: Vec<(PersonId, String, String, String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT p.id, p.name, p.email, m.role,
                (extract(epoch FROM m.invited_at) * 1000000)::int8,
                (extract(epoch FROM m.joined_at) * 1000000)::int8
         FROM memberships m JOIN people p ON p.id = m.person_id
         ORDER BY p.name, p.email",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    rows.into_iter()
        .map(|(person, name, email, role, invited, joined)| {
            Ok(Member {
                person,
                name,
                email,
                role: parse_role(&role)?,
                invited_at: micros(invited)?,
                joined_at: joined.map(micros).transpose()?,
            })
        })
        .collect()
}

/// Changes a Member's role. Managers only; the last Manager stays one.
pub async fn set_role(
    db: &Db,
    actor: &Actor,
    person: PersonId,
    role: Role,
) -> Result<(), IdentityError> {
    require_sensitive(actor)?;
    let mut tx = db.begin(actor).await?;
    let current = lock_members(&mut tx, person).await?;
    if current == role {
        return Ok(());
    }
    sqlx::query("UPDATE memberships SET role = $2 WHERE person_id = $1")
        .bind(person)
        .bind(role_name(role))
        .execute(&mut *tx)
        .await?;
    keeps_a_manager(&mut tx).await?;
    audit::record(
        &mut tx,
        actor,
        "membership.role_changed",
        json!({ "person": person, "from": role_name(current), "to": role_name(role) }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Removes a Member from the Restaurant (they keep their login and any other
/// Restaurant). Managers only; the last Manager cannot be removed.
pub async fn remove(db: &Db, actor: &Actor, person: PersonId) -> Result<(), IdentityError> {
    require_sensitive(actor)?;
    let mut tx = db.begin(actor).await?;
    let role = lock_members(&mut tx, person).await?;
    sqlx::query("DELETE FROM memberships WHERE person_id = $1")
        .bind(person)
        .execute(&mut *tx)
        .await?;
    keeps_a_manager(&mut tx).await?;
    audit::record(
        &mut tx,
        actor,
        "membership.removed",
        json!({ "person": person, "role": role_name(role) }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A person known to Tablr, at login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: PersonId,
    pub email: String,
    pub name: String,
    pub language: String,
    pub agency: bool,
}

/// A logged-in person's own details.
pub async fn me(db: &Db, person: PersonId) -> Result<Person, IdentityError> {
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let row: Option<(PersonId, String, String, String, bool)> =
        sqlx::query_as("SELECT id, email, name, language, agency FROM people WHERE id = $1")
            .bind(person)
            .fetch_optional(&mut *tx)
            .await?;
    tx.commit().await?;
    let (id, email, name, language, agency) = row.ok_or(IdentityError::NotFound("person"))?;
    Ok(Person {
        id,
        email,
        name,
        language,
        agency,
    })
}

/// One of a person's Memberships, at login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipOf {
    pub restaurant: RestaurantId,
    pub restaurant_name: String,
    pub role: Role,
}

/// A person's Memberships across Restaurants, by Restaurant name.
pub async fn memberships_of(db: &Db, person: PersonId) -> Result<Vec<MembershipOf>, IdentityError> {
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let rows: Vec<(RestaurantId, String, String)> = sqlx::query_as(
        "SELECT r.id, r.name, m.role FROM memberships m JOIN restaurants r ON r.id = m.restaurant_id
         WHERE m.person_id = $1 ORDER BY r.name, r.id",
    )
    .bind(person)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    rows.into_iter()
        .map(|(restaurant, restaurant_name, role)| {
            Ok(MembershipOf {
                restaurant,
                restaurant_name,
                role: parse_role(&role)?,
            })
        })
        .collect()
}

/// Locks the Restaurant's Memberships (so two changes cannot each remove a
/// different last Manager) and returns `person`'s role.
async fn lock_members(tx: &mut Tx, person: PersonId) -> Result<Role, IdentityError> {
    let roles: Vec<(PersonId, String)> =
        sqlx::query_as("SELECT person_id, role FROM memberships ORDER BY person_id FOR UPDATE")
            .fetch_all(&mut **tx)
            .await?;
    let (_, role) = roles
        .into_iter()
        .find(|(p, _)| *p == person)
        .ok_or(IdentityError::NotFound("Member"))?;
    parse_role(&role)
}

async fn keeps_a_manager(tx: &mut Tx) -> Result<(), IdentityError> {
    let managers: i64 =
        sqlx::query_scalar("SELECT count(*) FROM memberships WHERE role = 'manager'")
            .fetch_one(&mut **tx)
            .await?;
    if managers == 0 {
        return Err(IdentityError::LastManager);
    }
    Ok(())
}

fn require_manager(actor: &Actor) -> Result<(), IdentityError> {
    if actor.is_manager() {
        Ok(())
    } else {
        Err(IdentityError::Forbidden)
    }
}

/// Managing Memberships is a Sensitive Action.
fn require_sensitive(actor: &Actor) -> Result<(), IdentityError> {
    require_manager(actor)?;
    if actor.confirmed {
        Ok(())
    } else {
        Err(IdentityError::NeedsConfirmation)
    }
}

fn valid_email(email: &str) -> bool {
    match email.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !email.chars().any(char::is_whitespace)
                && email.len() <= 254
        }
        None => false,
    }
}

pub(crate) fn micros(us: i64) -> Result<Timestamp, IdentityError> {
    Timestamp::from_microsecond(us)
        .map_err(|_| IdentityError::Invalid("a time outside jiff's range".into()))
}
