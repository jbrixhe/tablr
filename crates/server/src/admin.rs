//! Command-line tools for the Agency before its own pages exist (M6):
//! `tablr-server agency <email> <name>` and
//! `tablr-server invite <restaurant id or name> <email> <name> <manager|staff> [language]`.

use tablr_identity::{
    accounts::{Account, RauthyAccounts},
    memberships::{Invitation, invite},
};
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, RestaurantId, Role, Who},
    db::Db,
};

type Error = Box<dyn std::error::Error>;

/// Makes `email` an Agency person (created if new), with a login at Rauthy
/// if Tablr can make one.
pub async fn agency(
    db: &Db,
    accounts: Option<&RauthyAccounts>,
    email: &str,
    name: &str,
) -> Result<PersonId, Error> {
    let email = email.trim().to_lowercase();
    let job = Privileged::Job {
        name: "add Agency person",
    };
    let mut tx = db.begin_privileged(&job).await?;
    let person: PersonId = sqlx::query_scalar(
        "INSERT INTO people (id, email, name, language, agency) VALUES (uuidv7(), $1, $2, 'fr', true)
         ON CONFLICT (email) DO UPDATE SET agency = true
         RETURNING id",
    )
    .bind(&email)
    .bind(name.trim())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(%person, "Agency person added");
    if let Some(accounts) = accounts {
        let account = accounts.ensure(db, person, &email, name, "fr").await?;
        println!("{}", describe(account));
    } else {
        println!("TABLR_RAUTHY_URL is not set: create the login at Rauthy yourself");
    }
    Ok(person)
}

/// Invites someone into a Restaurant on the Agency's behalf.
pub async fn invite_member(
    db: &Db,
    accounts: Option<&RauthyAccounts>,
    restaurant: &str,
    invitation: Invitation,
) -> Result<PersonId, Error> {
    let job = Privileged::Job {
        name: "invite from the command line",
    };
    let mut tx = db.begin_privileged(&job).await?;
    let found: Option<RestaurantId> = sqlx::query_scalar(
        "SELECT id FROM restaurants WHERE id::text = $1 OR name = $1 ORDER BY created_at LIMIT 1",
    )
    .bind(restaurant)
    .fetch_optional(&mut *tx)
    .await?;
    let agency: Option<PersonId> =
        sqlx::query_scalar("SELECT id FROM people WHERE agency ORDER BY created_at LIMIT 1")
            .fetch_optional(&mut *tx)
            .await?;
    tx.commit().await?;
    let restaurant = found.ok_or_else(|| format!("no Restaurant {restaurant:?}"))?;
    let agency = agency.ok_or("add an Agency person first: tablr-server agency <email> <name>")?;
    // The Agency at the keyboard, trusted like the seed: confirmed.
    let actor = Actor {
        restaurant,
        who: Who::Agency { person: agency },
        confirmed: true,
    };
    let email = invitation.email.trim().to_lowercase();
    let (name, language) = (invitation.name.clone(), invitation.language.clone());
    let person = invite(db, &actor, invitation).await?;
    if let Some(accounts) = accounts {
        let account = accounts
            .ensure(db, person, &email, &name, &language)
            .await?;
        println!("{}", describe(account));
    } else {
        println!("TABLR_RAUTHY_URL is not set: create the login at Rauthy yourself");
    }
    Ok(person)
}

pub fn role(s: &str) -> Result<Role, Error> {
    match s {
        "manager" => Ok(Role::Manager),
        "staff" => Ok(Role::Staff),
        other => Err(format!("role {other:?}: use manager or staff").into()),
    }
}

fn describe(account: Account) -> &'static str {
    match account {
        Account::Created => "login created: Rauthy emailed a link to choose a password",
        Account::Existing => "login already existed: linked",
    }
}
