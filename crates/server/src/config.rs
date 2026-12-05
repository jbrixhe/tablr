//! Server configuration, read from environment variables only.

use std::net::SocketAddr;

/// Where the server listens, how it logs and which database it uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// `DATABASE_URL`, required.
    pub database_url: DatabaseUrl,
    /// `TABLR_LISTEN_ADDR`, default `127.0.0.1:8000`.
    pub listen_addr: SocketAddr,
    /// `TABLR_LOG_FORMAT`: `json` (default) or `pretty`.
    pub log_format: LogFormat,
    /// `TABLR_PUBLIC_URL`: where browsers reach Tablr, default
    /// `http://localhost:8000`. Cookies are `Secure` when it is `https`.
    pub public_url: String,
    /// `TABLR_OIDC_ISSUER` and `TABLR_OIDC_CLIENT_ID`, both or neither:
    /// without them nobody can log in.
    pub oidc: Option<Oidc>,
    /// `TABLR_RAUTHY_URL` and `TABLR_RAUTHY_API_KEY` (`name$secret`), both or
    /// neither: Rauthy's admin API, to create accounts for invited people.
    pub rauthy_admin: Option<RauthyAdmin>,
    /// `TABLR_TURNSTILE_SITE_KEY` and `TABLR_TURNSTILE_SECRET`, both or
    /// neither: the Booking Widget's bot check.
    pub turnstile: Option<TurnstileKeys>,
    /// `TABLR_SMTP_URL` and `TABLR_MAIL_FROM`, both or neither: where emails
    /// go out and the address they come from. Without them emails wait.
    pub mail: Option<Mail>,
    /// `TABLR_WIDGET_DIR`: the built Booking Widget; default
    /// `apps/widget/dist` when it exists.
    pub widget_dir: Option<std::path::PathBuf>,
    /// `TABLR_STAFF_DIR`: the built Staff app, served at `/`; default
    /// `apps/staff/dist` when it exists.
    pub staff_dir: Option<std::path::PathBuf>,
}

/// Cloudflare Turnstile keys. The secret never shows in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct TurnstileKeys {
    pub site_key: String,
    pub secret: String,
}

impl std::fmt::Debug for TurnstileKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnstileKeys")
            .field("site_key", &self.site_key)
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// The SMTP server and From address. The URL can hold a password, so it
/// never shows in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Mail {
    pub smtp_url: String,
    pub from: String,
}

impl std::fmt::Debug for Mail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mail")
            .field("smtp_url", &"<redacted>")
            .field("from", &self.from)
            .finish()
    }
}

/// Rauthy's admin API. Its key never shows in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct RauthyAdmin {
    pub url: String,
    pub api_key: String,
}

impl std::fmt::Debug for RauthyAdmin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RauthyAdmin")
            .field("url", &self.url)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

/// Where Rauthy is, and Tablr's client id there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Oidc {
    pub issuer: String,
    pub client_id: String,
}

/// A database URL. It can hold a password, so `Debug` never prints it.
#[derive(Clone, PartialEq, Eq)]
pub struct DatabaseUrl(String);

impl DatabaseUrl {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for DatabaseUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DatabaseUrl(<redacted>)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Json,
    Pretty,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{name} is invalid: {value:?} ({reason})")]
    Invalid {
        name: &'static str,
        value: String,
        reason: &'static str,
    },
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads the configuration through `lookup`, so tests need not touch the environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let database_url = lookup("DATABASE_URL")
            .filter(|v| !v.is_empty())
            .map(DatabaseUrl)
            .ok_or(ConfigError::Missing("DATABASE_URL"))?;

        let listen_addr = match lookup("TABLR_LISTEN_ADDR") {
            None => SocketAddr::from(([127, 0, 0, 1], 8000)),
            Some(value) => value.parse().map_err(|_| ConfigError::Invalid {
                name: "TABLR_LISTEN_ADDR",
                value,
                reason: "expected an address such as 127.0.0.1:8000",
            })?,
        };

        let log_format = match lookup("TABLR_LOG_FORMAT").as_deref() {
            None | Some("json") => LogFormat::Json,
            Some("pretty") => LogFormat::Pretty,
            Some(other) => {
                return Err(ConfigError::Invalid {
                    name: "TABLR_LOG_FORMAT",
                    value: other.to_owned(),
                    reason: "expected json or pretty",
                });
            }
        };

        let public_url = lookup("TABLR_PUBLIC_URL")
            .unwrap_or_else(|| "http://localhost:8000".into())
            .trim_end_matches('/')
            .to_owned();
        if !(public_url.starts_with("https://") || public_url.starts_with("http://")) {
            return Err(ConfigError::Invalid {
                name: "TABLR_PUBLIC_URL",
                value: public_url,
                reason: "expected an http(s) URL",
            });
        }

        let oidc = match (
            lookup("TABLR_OIDC_ISSUER").filter(|v| !v.is_empty()),
            lookup("TABLR_OIDC_CLIENT_ID").filter(|v| !v.is_empty()),
        ) {
            (Some(issuer), Some(client_id)) => Some(Oidc { issuer, client_id }),
            (None, None) => None,
            (Some(_), None) => return Err(ConfigError::Missing("TABLR_OIDC_CLIENT_ID")),
            (None, Some(_)) => return Err(ConfigError::Missing("TABLR_OIDC_ISSUER")),
        };

        let rauthy_admin = match (
            lookup("TABLR_RAUTHY_URL").filter(|v| !v.is_empty()),
            lookup("TABLR_RAUTHY_API_KEY").filter(|v| !v.is_empty()),
        ) {
            (Some(url), Some(api_key)) => Some(RauthyAdmin { url, api_key }),
            (None, None) => None,
            (Some(_), None) => return Err(ConfigError::Missing("TABLR_RAUTHY_API_KEY")),
            (None, Some(_)) => return Err(ConfigError::Missing("TABLR_RAUTHY_URL")),
        };

        let turnstile = match (
            lookup("TABLR_TURNSTILE_SITE_KEY").filter(|v| !v.is_empty()),
            lookup("TABLR_TURNSTILE_SECRET").filter(|v| !v.is_empty()),
        ) {
            (Some(site_key), Some(secret)) => Some(TurnstileKeys { site_key, secret }),
            (None, None) => None,
            (Some(_), None) => return Err(ConfigError::Missing("TABLR_TURNSTILE_SECRET")),
            (None, Some(_)) => return Err(ConfigError::Missing("TABLR_TURNSTILE_SITE_KEY")),
        };

        let mail = match (
            lookup("TABLR_SMTP_URL").filter(|v| !v.is_empty()),
            lookup("TABLR_MAIL_FROM").filter(|v| !v.is_empty()),
        ) {
            (Some(smtp_url), Some(from)) => Some(Mail { smtp_url, from }),
            (None, None) => None,
            (Some(_), None) => return Err(ConfigError::Missing("TABLR_MAIL_FROM")),
            (None, Some(_)) => return Err(ConfigError::Missing("TABLR_SMTP_URL")),
        };

        Ok(Self {
            database_url,
            listen_addr,
            log_format,
            public_url,
            oidc,
            rauthy_admin,
            turnstile,
            mail,
            widget_dir: lookup("TABLR_WIDGET_DIR")
                .filter(|v| !v.is_empty())
                .map(Into::into)
                .or_else(|| {
                    let built = std::path::PathBuf::from("apps/widget/dist");
                    built.is_dir().then_some(built)
                }),
            staff_dir: lookup("TABLR_STAFF_DIR")
                .filter(|v| !v.is_empty())
                .map(Into::into)
                .or_else(|| {
                    let built = std::path::PathBuf::from("apps/staff/dist");
                    built.is_dir().then_some(built)
                }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const DB: &str = "postgres://tablr:s3cret@localhost/tablr";

    /// `vars` plus a `DATABASE_URL`, unless `vars` sets one itself.
    fn config(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let mut vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        vars.entry("DATABASE_URL".into()).or_insert(DB.into());
        Config::from_lookup(|name| vars.get(name).cloned())
    }

    #[test]
    fn defaults_when_only_the_database_is_set() {
        assert_eq!(
            config(&[]),
            Ok(Config {
                database_url: DatabaseUrl(DB.into()),
                listen_addr: "127.0.0.1:8000".parse().unwrap(),
                log_format: LogFormat::Json,
                public_url: "http://localhost:8000".into(),
                oidc: None,
                rauthy_admin: None,
                turnstile: None,
                mail: None,
                widget_dir: None,
                staff_dir: None,
            })
        );
    }

    #[test]
    fn reads_both_variables() {
        let c = config(&[
            ("TABLR_LISTEN_ADDR", "0.0.0.0:9000"),
            ("TABLR_LOG_FORMAT", "pretty"),
        ])
        .unwrap();
        assert_eq!(c.listen_addr, "0.0.0.0:9000".parse().unwrap());
        assert_eq!(c.log_format, LogFormat::Pretty);
    }

    #[test]
    fn rejects_invalid_values() {
        assert!(matches!(
            config(&[("TABLR_LISTEN_ADDR", "localhost")]),
            Err(ConfigError::Invalid {
                name: "TABLR_LISTEN_ADDR",
                ..
            })
        ));
        assert!(matches!(
            config(&[("TABLR_LOG_FORMAT", "xml")]),
            Err(ConfigError::Invalid {
                name: "TABLR_LOG_FORMAT",
                ..
            })
        ));
    }

    #[test]
    fn reads_the_login_settings_together() {
        let c = config(&[
            ("TABLR_PUBLIC_URL", "https://app.example.be/"),
            ("TABLR_OIDC_ISSUER", "https://auth.example.be/auth/v1/"),
            ("TABLR_OIDC_CLIENT_ID", "tablr"),
        ])
        .unwrap();
        assert_eq!(c.public_url, "https://app.example.be");
        assert_eq!(
            c.oidc,
            Some(Oidc {
                issuer: "https://auth.example.be/auth/v1/".into(),
                client_id: "tablr".into()
            })
        );
        assert_eq!(
            config(&[("TABLR_OIDC_ISSUER", "https://auth.example.be/auth/v1/")]),
            Err(ConfigError::Missing("TABLR_OIDC_CLIENT_ID"))
        );
        assert!(matches!(
            config(&[("TABLR_PUBLIC_URL", "app.example.be")]),
            Err(ConfigError::Invalid {
                name: "TABLR_PUBLIC_URL",
                ..
            })
        ));
    }

    #[test]
    fn requires_a_database_url() {
        assert_eq!(
            config(&[("DATABASE_URL", "")]),
            Err(ConfigError::Missing("DATABASE_URL"))
        );
    }

    #[test]
    fn never_prints_the_database_password_or_the_api_key() {
        let printed = format!(
            "{:?}",
            config(&[
                ("TABLR_RAUTHY_URL", "http://localhost:8080/auth/v1/"),
                ("TABLR_RAUTHY_API_KEY", "tablr$k3ysecret"),
                ("TABLR_TURNSTILE_SITE_KEY", "0x4AAsite"),
                ("TABLR_TURNSTILE_SECRET", "0x4AAturn5ecret"),
                (
                    "TABLR_SMTP_URL",
                    "smtp://login:sm7pkey@smtp-relay.brevo.com:587"
                ),
                ("TABLR_MAIL_FROM", "reservations@tablr.test"),
            ])
            .unwrap()
        );
        assert!(!printed.contains("sm7pkey"), "{printed}");
        assert!(!printed.contains("s3cret"), "{printed}");
        assert!(!printed.contains("k3ysecret"), "{printed}");
        assert!(!printed.contains("turn5ecret"), "{printed}");
        assert!(printed.contains("localhost:8080"), "{printed}");
    }
}
