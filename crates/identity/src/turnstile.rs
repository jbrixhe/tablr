//! Cloudflare Turnstile: the Booking Widget proves a person is booking, not a
//! script. Its token is checked once with Cloudflare's siteverify API.

use openidconnect::reqwest;
use serde::Deserialize;

/// Cloudflare's siteverify address.
pub const SITEVERIFY: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

#[derive(Clone)]
pub struct Turnstile {
    http: reqwest::Client,
    url: String,
    secret: String,
}

impl std::fmt::Debug for Turnstile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Turnstile")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TurnstileError {
    #[error("Cloudflare Turnstile could not be reached: {0}")]
    Unreachable(String),
}

#[derive(Deserialize)]
struct Answer {
    success: bool,
    #[serde(default, rename = "error-codes")]
    error_codes: Vec<String>,
}

impl Turnstile {
    /// `url` is [`SITEVERIFY`] except in tests.
    pub fn new(url: &str, secret: &str) -> Result<Self, TurnstileError> {
        let http = reqwest::ClientBuilder::new()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| TurnstileError::Unreachable(e.to_string()))?;
        Ok(Self {
            http,
            url: url.to_owned(),
            secret: secret.to_owned(),
        })
    }

    /// Whether Cloudflare accepts this token. Each token passes once.
    pub async fn passes(&self, token: &str) -> Result<bool, TurnstileError> {
        let response = self
            .http
            .post(&self.url)
            .form(&[("secret", self.secret.as_str()), ("response", token)])
            .send()
            .await
            .map_err(|e| TurnstileError::Unreachable(e.to_string()))?;
        let bytes = response
            .bytes()
            .await
            .map_err(|e| TurnstileError::Unreachable(e.to_string()))?;
        let answer: Answer = serde_json::from_slice(&bytes)
            .map_err(|e| TurnstileError::Unreachable(format!("unreadable answer: {e}")))?;
        if !answer.success {
            tracing::info!(codes = ?answer.error_codes, "Turnstile refused a token");
        }
        Ok(answer.success)
    }
}
