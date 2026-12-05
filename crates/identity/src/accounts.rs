//! Creating login accounts at Rauthy through its admin API (ADR 0006), so
//! that Rauthy sends an invited person its email to choose a password, in
//! their language. Tablr keeps Rauthy's id, so their first login is
//! recognised even before Rauthy has verified their email.

use openidconnect::reqwest;
use serde::Deserialize;
use serde_json::json;
use tablr_platform::{
    actor::{PersonId, Privileged},
    db::Db,
};

use crate::IdentityError;

/// Rauthy's admin API, with an API key allowed to create and read users.
#[derive(Clone)]
pub struct RauthyAccounts {
    /// e.g. `https://auth.example.be/auth/v1/` (with its trailing slash).
    base: String,
    /// `name$secret`.
    api_key: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for RauthyAccounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RauthyAccounts")
            .field("base", &self.base)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    /// Created now: Rauthy emails them a link to choose a password.
    Created,
    /// They already had one (e.g. they work at another Restaurant).
    Existing,
}

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("the identity server could not be reached: {0}")]
    Unreachable(String),
    #[error("the identity server refused ({status}): {message}")]
    Refused { status: u16, message: String },
    #[error(transparent)]
    Identity(#[from] IdentityError),
}

#[derive(Deserialize)]
struct UserResponse {
    id: String,
}

#[derive(Deserialize)]
struct ErrorResponse {
    message: Option<String>,
}

impl RauthyAccounts {
    pub fn new(base: &str, api_key: &str) -> Result<Self, IdentityError> {
        let http = reqwest::ClientBuilder::new()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| IdentityError::Invalid(format!("HTTP client: {e}")))?;
        let base = if base.ends_with('/') {
            base.to_owned()
        } else {
            format!("{base}/")
        };
        Ok(Self {
            base,
            api_key: api_key.to_owned(),
            http,
        })
    }

    fn authorization(&self) -> String {
        format!("API-Key {}", self.api_key)
    }

    /// Makes sure `person` has a Rauthy account and Tablr knows its id.
    pub async fn ensure(
        &self,
        db: &Db,
        person: PersonId,
        email: &str,
        name: &str,
        language: &str,
    ) -> Result<Account, AccountError> {
        let mut body = json!({
            "email": email,
            "language": language,
            "roles": [],
            "tz": "Europe/Brussels",
        });
        if let Some(given) = rauthy_name(name) {
            body["given_name"] = given.into();
        }
        let response = self
            .http
            .post(format!("{}users", self.base))
            .header("Authorization", self.authorization())
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| AccountError::Unreachable(e.to_string()))?;
        let status = response.status().as_u16();
        let (id, account) = if status == 200 {
            let user: UserResponse = read_json(response).await?;
            (user.id, Account::Created)
        } else if status == 400 || status == 406 || status == 409 {
            // Rauthy 0.38 answers 400 "ID exists already" for a known email.
            (self.find(email).await?, Account::Existing)
        } else {
            return Err(refused(status, response).await);
        };
        link(db, person, &id).await?;
        Ok(account)
    }

    /// The Rauthy id of the account with this email.
    async fn find(&self, email: &str) -> Result<String, AccountError> {
        let mut url = reqwest::Url::parse(&format!("{}users/email/", self.base))
            .map_err(|e| AccountError::Unreachable(e.to_string()))?;
        url.path_segments_mut()
            .map_err(|()| AccountError::Unreachable("bad base URL".into()))?
            .pop_if_empty()
            .push(email);
        let response = self
            .http
            .get(url)
            .header("Authorization", self.authorization())
            .send()
            .await
            .map_err(|e| AccountError::Unreachable(e.to_string()))?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(refused(status, response).await);
        }
        let user: UserResponse = read_json(response).await?;
        Ok(user.id)
    }
}

async fn refused(status: u16, response: reqwest::Response) -> AccountError {
    let message = read_json::<ErrorResponse>(response)
        .await
        .ok()
        .and_then(|e| e.message)
        .unwrap_or_default();
    AccountError::Refused { status, message }
}

async fn read_json<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<T, AccountError> {
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AccountError::Unreachable(e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|e| AccountError::Unreachable(e.to_string()))
}

/// Records Rauthy's id for `person`, unless one is already known.
async fn link(db: &Db, person: PersonId, rauthy_id: &str) -> Result<(), IdentityError> {
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let current: Option<Option<String>> =
        sqlx::query_scalar("SELECT rauthy_id FROM people WHERE id = $1")
            .bind(person)
            .fetch_optional(&mut *tx)
            .await?;
    match current {
        None => return Err(IdentityError::NotFound("person")),
        Some(Some(known)) if known != rauthy_id => {
            tracing::warn!(%person, "person already linked to another Rauthy account");
        }
        Some(Some(_)) => {}
        Some(None) => {
            sqlx::query("UPDATE people SET rauthy_id = $2 WHERE id = $1")
                .bind(person)
                .bind(rauthy_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// A name Rauthy accepts as `given_name`: letters, marks, digits, spaces,
/// `'`, `.` and `-`, at most 32 characters; `None` if nothing is left.
fn rauthy_name(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || "'.-".contains(*c))
        .take(32)
        .collect();
    let kept = kept.trim().to_owned();
    (!kept.is_empty()).then_some(kept)
}

#[cfg(test)]
mod tests {
    use super::rauthy_name;

    #[test]
    fn names_are_made_acceptable_to_rauthy() {
        assert_eq!(
            rauthy_name("Marie-Thérèse O'Neil").as_deref(),
            Some("Marie-Thérèse O'Neil")
        );
        assert_eq!(
            rauthy_name("Chef (cuisine) 🍳").as_deref(),
            Some("Chef cuisine")
        );
        assert_eq!(rauthy_name("🍳").as_deref(), None);
        assert_eq!(rauthy_name(&"a".repeat(40)).unwrap().len(), 32);
    }
}
