//! Server configuration, read from environment variables only.

use std::net::SocketAddr;

/// Where the server listens and how it logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// `TABLR_LISTEN_ADDR`, default `127.0.0.1:8000`.
    pub listen_addr: SocketAddr,
    /// `TABLR_LOG_FORMAT`: `json` (default) or `pretty`.
    pub log_format: LogFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Json,
    Pretty,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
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
            listen_addr,
            log_format,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|name| vars.get(name).cloned())
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        assert_eq!(
            config(&[]),
            Ok(Config {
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
}
