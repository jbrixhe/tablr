//! Logging in through Rauthy (ADR 0006): OpenID Connect authorization code
//! flow with PKCE, then Tablr's own rules and session.
//!
//! - Only people Tablr knows may log in: found by Rauthy's user id, or the
//!   first time by their verified email (there is no self sign-up).
//! - The Agency must log in with a passkey (`amr` holds `mfa`): Rauthy alone
//!   does not stop a password login to Tablr.
//! - A confirmation (for a Sensitive Action) asks Rauthy for the credentials
//!   again (`prompt=login`, `max_age=0`) and must come back for the same
//!   person, freshly authenticated.

use jiff::{SignedDuration, Timestamp};
use openidconnect::{
    AuthorizationCode, ClientId, CsrfToken, IssuerUrl, LoginHint, Nonce, PkceCodeChallenge,
    PkceCodeVerifier, RedirectUrl, Scope, TokenResponse,
    core::{CoreAuthPrompt, CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
    reqwest,
};
use serde_json::json;
use tablr_platform::{
    actor::{PersonId, Privileged, RestaurantId},
    audit,
    db::{Db, Tx},
};

use crate::{
    IdentityError,
    sessions::{self, Session, SessionId, Token, random_secret, sha256},
};

/// How long a login may take at Rauthy.
const ATTEMPT_LIFETIME: SignedDuration = SignedDuration::from_mins(10);
/// Clock difference tolerated between Rauthy and Tablr for a confirmation.
const CLOCK_SKEW: SignedDuration = SignedDuration::from_secs(30);

/// Where Rauthy is and who Tablr is to it.
#[derive(Debug, Clone)]
pub struct OidcConfig {
    /// e.g. `https://auth.example.be/auth/v1/` (with its trailing slash).
    pub issuer: String,
    pub client_id: String,
    /// Tablr's callback, e.g. `https://app.example.be/auth/callback`.
    pub redirect_url: String,
}

/// Talks to Rauthy.
#[derive(Clone)]
pub struct Oidc {
    config: OidcConfig,
    http: reqwest::Client,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Login,
    /// Re-confirming who they are before a Sensitive Action.
    Confirm,
}

#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error("the login link has expired or was already used: please log in again")]
    UnknownAttempt,
    #[error("the identity server refused: {0}")]
    Provider(String),
    #[error("this account has no access to Tablr")]
    UnknownPerson,
    #[error("Agency accounts must log in with a passkey")]
    AgencyNeedsPasskey,
    #[error("this account has no Restaurant: ask its Manager for a new invitation")]
    NoMembership,
    #[error("the confirmation was not for the logged-in person, or not recent")]
    NotConfirmed,
    #[error("return_to must be a path on Tablr")]
    BadReturnTo,
    #[error(transparent)]
    Identity(#[from] IdentityError),
}

impl From<sqlx::Error> for LoginError {
    fn from(e: sqlx::Error) -> Self {
        Self::Identity(IdentityError::Database(e))
    }
}

/// What a finished login gives the browser.
#[derive(Debug)]
pub enum Finished {
    /// A new session: set its cookie, then go to `return_to`.
    LoggedIn {
        token: Token,
        session: Session,
        return_to: String,
    },
    /// The current session is confirmed: go back to `return_to`.
    Confirmed { return_to: String },
}

impl Oidc {
    pub fn new(config: OidcConfig) -> Result<Self, IdentityError> {
        let http = reqwest::ClientBuilder::new()
            // OIDC requests must not follow redirects (SSRF hardening).
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| IdentityError::Invalid(format!("HTTP client: {e}")))?;
        Ok(Self { config, http })
    }

    /// Rauthy's current metadata and keys. Fetched at every login, which is
    /// rare, so rotated signing keys are always known.
    async fn client(
        &self,
    ) -> Result<
        CoreClient<
            openidconnect::EndpointSet,
            openidconnect::EndpointNotSet,
            openidconnect::EndpointNotSet,
            openidconnect::EndpointNotSet,
            openidconnect::EndpointMaybeSet,
            openidconnect::EndpointMaybeSet,
        >,
        LoginError,
    > {
        let issuer = IssuerUrl::new(self.config.issuer.clone())
            .map_err(|e| LoginError::Provider(format!("issuer: {e}")))?;
        let metadata = CoreProviderMetadata::discover_async(issuer, &self.http)
            .await
            .map_err(|e| LoginError::Provider(format!("discovery: {e}")))?;
        let redirect = RedirectUrl::new(self.config.redirect_url.clone())
            .map_err(|e| LoginError::Provider(format!("redirect URL: {e}")))?;
        Ok(CoreClient::from_provider_metadata(
            metadata,
            ClientId::new(self.config.client_id.clone()),
            None,
        )
        .set_redirect_uri(redirect))
    }

    /// Starts a login, or a confirmation of `session`: returns the Rauthy URL
    /// to send the browser to.
    pub async fn start(
        &self,
        db: &Db,
        purpose: Purpose,
        session: Option<&Session>,
        return_to: &str,
        language: Option<&str>,
        now: Timestamp,
    ) -> Result<String, LoginError> {
        if !is_local_path(return_to) {
            return Err(LoginError::BadReturnTo);
        }
        let confirming = match (purpose, session) {
            (Purpose::Confirm, Some(s)) => Some(s),
            (Purpose::Confirm, None) => return Err(LoginError::NotConfirmed),
            (Purpose::Login, _) => None,
        };
        let client = self.client().await?;
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let mut request = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                || CsrfToken::new(random_secret()),
                || Nonce::new(random_secret()),
            )
            .add_scope(Scope::new("email".into()))
            .add_scope(Scope::new("profile".into()))
            .set_pkce_challenge(challenge);
        if let Some(lang) = language {
            request = request.add_ui_locale(openidconnect::LanguageTag::new(lang.into()));
        }
        let mut tx = db.begin_privileged(&Privileged::Login).await?;
        if let Some(s) = confirming {
            let email: String = sqlx::query_scalar("SELECT email FROM people WHERE id = $1")
                .bind(s.person)
                .fetch_one(&mut *tx)
                .await?;
            request = request
                .add_prompt(CoreAuthPrompt::Login)
                .set_max_age(std::time::Duration::ZERO)
                .set_login_hint(LoginHint::new(email));
        }
        let (url, state, nonce) = request.url();
        sqlx::query(
            "INSERT INTO login_attempts (state_hash, pkce_verifier, nonce, purpose, return_to,
                                         session_id, created_at, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7::timestamptz, $8::timestamptz)",
        )
        .bind(sha256(state.secret()))
        .bind(verifier.secret())
        .bind(nonce.secret())
        .bind(match purpose {
            Purpose::Login => "login",
            Purpose::Confirm => "confirm",
        })
        .bind(return_to)
        .bind(confirming.map(|s| s.id))
        .bind(now.to_string())
        .bind((now + ATTEMPT_LIFETIME).to_string())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(url.to_string())
    }

    /// Finishes a login or confirmation when Rauthy sends the browser back
    /// with `code` and `state`.
    pub async fn finish(
        &self,
        db: &Db,
        code: &str,
        state: &str,
        now: Timestamp,
    ) -> Result<Finished, LoginError> {
        // The attempt is used up whatever happens next.
        let mut tx = db.begin_privileged(&Privileged::Login).await?;
        type Attempt = (String, String, String, String, Option<SessionId>, i64);
        let attempt: Option<Attempt> = sqlx::query_as(
            "DELETE FROM login_attempts WHERE state_hash = $1 AND expires_at > $2::timestamptz
             RETURNING pkce_verifier, nonce, purpose, return_to, session_id,
                       (extract(epoch FROM created_at) * 1000000)::int8",
        )
        .bind(sha256(state))
        .bind(now.to_string())
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let (verifier, nonce, purpose, return_to, confirming, started) =
            attempt.ok_or(LoginError::UnknownAttempt)?;

        let client = self.client().await?;
        let tokens = client
            .exchange_code(AuthorizationCode::new(code.into()))
            .map_err(|e| LoginError::Provider(format!("token endpoint: {e}")))?
            .set_pkce_verifier(PkceCodeVerifier::new(verifier))
            .request_async(&self.http)
            .await
            .map_err(|e| LoginError::Provider(format!("token exchange: {e}")))?;
        let id_token = tokens
            .id_token()
            .ok_or_else(|| LoginError::Provider("no ID token".into()))?;
        let claims = id_token
            .claims(&client.id_token_verifier(), &Nonce::new(nonce))
            .map_err(|e| LoginError::Provider(format!("ID token: {e}")))?;

        let proof = Proof {
            subject: claims.subject().to_string(),
            email: claims
                .email()
                .filter(|_| claims.email_verified() == Some(true))
                .map(|e| e.to_lowercase()),
            passkey: claims
                .auth_method_refs()
                .is_some_and(|amr| amr.iter().any(|m| m.as_str() == "mfa")),
            authenticated_at: claims
                .auth_time()
                .and_then(|t| Timestamp::from_second(t.timestamp()).ok())
                .ok_or_else(|| LoginError::Provider("no auth_time in the ID token".into()))?,
        };

        match purpose.as_str() {
            "confirm" => {
                let session = confirming.ok_or(LoginError::NotConfirmed)?;
                let started = crate::memberships::micros(started)?;
                confirm(db, session, &proof, started).await?;
                Ok(Finished::Confirmed { return_to })
            }
            _ => {
                let (token, session) = log_in(db, &proof, now).await?;
                Ok(Finished::LoggedIn {
                    token,
                    session,
                    return_to,
                })
            }
        }
    }
}

/// What Rauthy vouches for, from a verified ID token.
#[derive(Debug, Clone)]
pub struct Proof {
    /// Rauthy's user id.
    pub subject: String,
    /// Only when Rauthy has verified it.
    pub email: Option<String>,
    pub passkey: bool,
    pub authenticated_at: Timestamp,
}

/// Applies Tablr's rules to a proven identity and opens a session.
pub async fn log_in(
    db: &Db,
    proof: &Proof,
    now: Timestamp,
) -> Result<(Token, Session), LoginError> {
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let (person, agency) = find_person(&mut tx, proof).await?;
    if agency && !proof.passkey {
        tracing::warn!(%person, "Agency login without a passkey refused");
        return Err(LoginError::AgencyNeedsPasskey);
    }
    let restaurants: Vec<RestaurantId> = sqlx::query_scalar(
        "UPDATE memberships SET joined_at = coalesce(joined_at, $2::timestamptz)
         WHERE person_id = $1 RETURNING restaurant_id",
    )
    .bind(person)
    .bind(now.to_string())
    .fetch_all(&mut *tx)
    .await?;
    if restaurants.is_empty() && !agency {
        return Err(LoginError::NoMembership);
    }
    let (token, session) = sessions::open(
        &mut tx,
        person,
        agency,
        proof.authenticated_at,
        proof.passkey,
        now,
    )
    .await?;
    tx.commit().await?;

    // Each Restaurant the person belongs to records the login.
    for restaurant in restaurants {
        let role = sessions::actor_in(db, &session, restaurant, now).await?;
        let mut tx = db.begin(&role).await?;
        audit::record(
            &mut tx,
            &role,
            "session.logged_in",
            json!({ "passkey": proof.passkey }),
        )
        .await?;
        tx.commit().await?;
    }
    if agency {
        tracing::info!(%person, "Agency logged in");
    }
    Ok((token, session))
}

/// Records a fresh confirmation on `session`, if `proof` is for its person
/// and was made after the confirmation started.
pub async fn confirm(
    db: &Db,
    session: SessionId,
    proof: &Proof,
    started: Timestamp,
) -> Result<(), LoginError> {
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let (person, agency) = find_person(&mut tx, proof).await?;
    let owner: Option<PersonId> =
        sqlx::query_scalar("SELECT person_id FROM sessions WHERE id = $1")
            .bind(session)
            .fetch_optional(&mut *tx)
            .await?;
    let fresh = proof.authenticated_at + CLOCK_SKEW >= started;
    if owner != Some(person) || !fresh || (agency && !proof.passkey) {
        return Err(LoginError::NotConfirmed);
    }
    sqlx::query("UPDATE sessions SET confirmed_at = $2::timestamptz, passkey = $3 WHERE id = $1")
        .bind(session)
        .bind(proof.authenticated_at.to_string())
        .bind(proof.passkey)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// The person Rauthy vouches for: by Rauthy id, or the first time by
/// verified email, which links the two.
async fn find_person(tx: &mut Tx, proof: &Proof) -> Result<(PersonId, bool), LoginError> {
    let known: Option<(PersonId, bool)> =
        sqlx::query_as("SELECT id, agency FROM people WHERE rauthy_id = $1")
            .bind(&proof.subject)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some(found) = known {
        return Ok(found);
    }
    let email = proof.email.as_ref().ok_or(LoginError::UnknownPerson)?;
    let linked: Option<(PersonId, bool)> = sqlx::query_as(
        "UPDATE people SET rauthy_id = $2 WHERE email = $1 AND rauthy_id IS NULL
         RETURNING id, agency",
    )
    .bind(email)
    .bind(&proof.subject)
    .fetch_optional(&mut **tx)
    .await?;
    linked.ok_or(LoginError::UnknownPerson)
}

/// A path on Tablr: `/…`, never `//host` or `/\host` (another site).
pub fn is_local_path(s: &str) -> bool {
    s.starts_with('/')
        && !s.starts_with("//")
        && !s.starts_with("/\\")
        && !s.chars().any(|c| c.is_control())
}

#[cfg(test)]
mod tests {
    use super::is_local_path;

    #[test]
    fn return_to_stays_on_tablr() {
        for ok in ["/", "/restaurants/1", "/a?b=c#d"] {
            assert!(is_local_path(ok), "{ok}");
        }
        for bad in [
            "",
            "https://evil.example",
            "//evil.example",
            "/\\evil.example",
            "evil",
            "/a\nb",
        ] {
            assert!(!is_local_path(bad), "{bad:?}");
        }
    }
}
