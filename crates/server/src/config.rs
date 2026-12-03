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

        Ok(Self {
            database_url,
            listen_addr,
            log_format,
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
    fn requires_a_database_url() {
        assert_eq!(
            config(&[("DATABASE_URL", "")]),
            Err(ConfigError::Missing("DATABASE_URL"))
        );
    }

    #[test]
    fn never_prints_the_database_password() {
        let printed = format!("{:?}", config(&[]).unwrap());
        assert!(!printed.contains("s3cret"), "{printed}");
    }
}
