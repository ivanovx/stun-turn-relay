//! Typed access to environment variables. Blank values count as unset.

use crate::auth::HmacAlgo;
use crate::error::ConfigError;
use std::fmt::Display;
use std::str::FromStr;

pub(super) struct Env<F> {
    get: F,
}

impl<F: Fn(&str) -> Option<String>> Env<F> {
    pub fn new(get: F) -> Self {
        Env { get }
    }

    pub fn text(&self, key: &str) -> Option<String> {
        (self.get)(key).filter(|value| !value.trim().is_empty())
    }

    pub fn optional<T>(&self, key: &'static str) -> Result<Option<T>, ConfigError>
    where
        T: FromStr<Err: Display>,
    {
        self.text(key).map(|raw| parse(key, &raw)).transpose()
    }

    pub fn or<T>(&self, key: &'static str, default: T) -> Result<T, ConfigError>
    where
        T: FromStr<Err: Display>,
    {
        Ok(self.optional(key)?.unwrap_or(default))
    }

    /// Comma separated values; empty entries are skipped.
    pub fn list<T>(&self, key: &'static str) -> Result<Vec<T>, ConfigError>
    where
        T: FromStr<Err: Display>,
    {
        self.text(key)
            .unwrap_or_default()
            .split(',')
            .filter(|item| !item.trim().is_empty())
            .map(|item| parse(key, item))
            .collect()
    }

    /// "sha1" (coturn), "sha256" (default) or "sha1,sha256" (migration), without duplicates.
    pub fn algorithms(&self, key: &'static str) -> Result<Vec<HmacAlgo>, ConfigError> {
        let Some(raw) = self.text(key) else {
            return Ok(vec![HmacAlgo::Sha256]);
        };
        let mut algos = Vec::new();
        for algo in self.list(key)? {
            if !algos.contains(&algo) {
                algos.push(algo);
            }
        }
        if algos.is_empty() {
            return Err(ConfigError::new(
                key,
                raw,
                "must list at least one of sha1, sha256",
            ));
        }
        Ok(algos)
    }
}

fn parse<T>(key: &'static str, raw: &str) -> Result<T, ConfigError>
where
    T: FromStr<Err: Display>,
{
    let value = raw.trim();
    value
        .parse()
        .map_err(|error: T::Err| ConfigError::new(key, value, error.to_string()))
}
