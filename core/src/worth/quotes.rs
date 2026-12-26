//! On-demand US quotes. This client accepts only a ticker, never a position.
use super::{positive, ticker};
use crate::{Error, Result};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const LOCKED: Error =
    Error::Invalid("Unlock your system credential store or enter prices manually.");
const INVALID: Error =
    Error::Invalid("No valid US quote. Check the ticker or enter a price manually.");
const FAILED: Error = Error::Invalid("Finnhub is unavailable. Your saved price is unchanged.");

fn credentials() -> Result<keyring::Entry> {
    keyring::Entry::new("io.github.sritampatnaik.OpenCFO", "Finnhub").map_err(|_| LOCKED)
}

pub(super) fn connect(key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() || key.starts_with("sk-") || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Error::Invalid(
            "Enter a Finnhub API key, not an OpenAI key.",
        ));
    }
    credentials()?.set_password(key).map_err(|_| LOCKED)
}

pub(super) fn disconnect() -> Result<()> {
    match credentials()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(LOCKED),
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Quote {
    pub(super) symbol: String,
    pub(super) price: String,
    pub(super) updated: String,
}

#[derive(Deserialize)]
struct Response {
    c: serde_json::Number,
    t: i64,
}

impl Response {
    fn quote(self, symbol: String) -> Result<Quote> {
        let price = self.c.to_string();
        let as_of = DateTime::from_timestamp(self.t, 0)
            .filter(|_| self.t > 0)
            .ok_or(INVALID)?;
        positive(&price).ok_or(INVALID)?;
        Ok(Quote {
            symbol,
            price,
            updated: format!("Finnhub · {}", as_of.format("%d %b %Y %H:%M UTC")),
        })
    }
}

pub fn fetch_quote(symbol: &str) -> Result<Quote> {
    let symbol = ticker(symbol)?;
    let key = credentials()?.get_password().map_err(|_| {
        Error::Invalid("Check your saved Finnhub key and unlock your credential store.")
    })?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .into();
    let response: Response = agent
        .get("https://finnhub.io/api/v1/quote")
        .query("symbol", &symbol)
        .header("X-Finnhub-Token", key)
        .call()
        .map_err(|error| match error {
            ureq::Error::StatusCode(401 | 403) => {
                Error::Invalid("Check your Finnhub key and market access.")
            }
            ureq::Error::StatusCode(429) => {
                Error::Invalid("Finnhub rate limit reached. Try again later.")
            }
            _ => FAILED,
        })?
        .body_mut()
        .with_config()
        .limit(16_384)
        .read_json()
        .map_err(|_| INVALID)?;
    response.quote(symbol)
}

#[test]
fn validates_quote_before_replacing_a_saved_price() {
    let parse = |s| {
        serde_json::from_str::<Response>(s)
            .unwrap()
            .quote("ABC".into())
    };
    let quote = parse(r#"{"c":12.3456,"t":1735689600}"#).unwrap();
    assert_eq!(quote.price, "12.3456");
    assert_eq!(quote.updated, "Finnhub · 01 Jan 2025 00:00 UTC");
    assert!(parse(r#"{"c":0,"t":1735689600}"#).is_err());
    assert!(parse(r#"{"c":1.23,"t":0}"#).is_err());
    assert!(fetch_quote("ABC&token=invalid").is_err());
    assert!(connect("sk-not-a-finnhub-key").is_err());
}
