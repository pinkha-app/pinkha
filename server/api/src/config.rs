//! Environment of the Lambda (set by server/terraform/api.tf) or of a local run.

use std::env;

use crate::infrastructure::app_attest::Environment;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttestMode {
    Apple(Environment),
    /// Local runs only: every attestation and assertion is accepted.
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// DynamoDB table; `None` = the in-memory store (local only).
    pub table: Option<String>,
    /// S3 bucket; `None` = fake upload URLs (local only).
    pub bucket: Option<String>,
    pub pages_host: String,
    pub attest: AttestMode,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

pub fn is_lambda() -> bool {
    env::var_os("AWS_LAMBDA_FUNCTION_NAME").is_some()
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(is_lambda(), |name| env::var(name).ok())
    }

    /// The rules, apart from the process environment, for tests.
    pub fn from_lookup(
        on_lambda: bool,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        let attest = match lookup("ATTEST_MODE").as_deref() {
            None | Some("production") => AttestMode::Apple(Environment::Production),
            Some("development") => AttestMode::Apple(Environment::Development),
            Some("off") => AttestMode::Off,
            Some(other) => return Err(ConfigError(format!("unknown ATTEST_MODE {other:?}"))),
        };
        let table = lookup("PAGES_TABLE");
        let bucket = lookup("PAGES_BUCKET");
        if on_lambda {
            if attest == AttestMode::Off {
                return Err(ConfigError("ATTEST_MODE=off is refused on Lambda".into()));
            }
            if table.is_none() || bucket.is_none() {
                return Err(ConfigError(
                    "PAGES_TABLE and PAGES_BUCKET are required on Lambda".into(),
                ));
            }
        }
        Ok(Self {
            table,
            bucket,
            pages_host: lookup("PAGES_HOST").unwrap_or_else(|| "pages.pinkha.app".into()),
            attest,
            port: lookup("PORT").and_then(|p| p.parse().ok()).unwrap_or(8787),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn production_is_the_default() {
        let config = Config::from_lookup(false, lookup(&[])).expect("valid");
        assert_eq!(config.attest, AttestMode::Apple(Environment::Production));
        assert_eq!(config.pages_host, "pages.pinkha.app");
        assert_eq!(config.table, None);
    }

    #[test]
    fn attestation_cannot_be_turned_off_on_lambda() {
        let pairs = &[
            ("ATTEST_MODE", "off"),
            ("PAGES_TABLE", "t"),
            ("PAGES_BUCKET", "b"),
        ];
        assert!(Config::from_lookup(true, lookup(pairs)).is_err());
        assert!(Config::from_lookup(false, lookup(pairs)).is_ok());
    }

    #[test]
    fn lambda_needs_its_table_and_bucket() {
        assert!(Config::from_lookup(true, lookup(&[("PAGES_TABLE", "t")])).is_err());
        let pairs = &[
            ("PAGES_TABLE", "t"),
            ("PAGES_BUCKET", "b"),
            ("ATTEST_MODE", "development"),
        ];
        let config = Config::from_lookup(true, lookup(pairs)).expect("valid");
        assert_eq!(config.attest, AttestMode::Apple(Environment::Development));
    }

    #[test]
    fn an_unknown_mode_is_refused() {
        assert!(Config::from_lookup(false, lookup(&[("ATTEST_MODE", "maybe")])).is_err());
    }
}
