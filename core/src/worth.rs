//! Current balances, independent of monthly transaction flows.
use crate::{Error, Result, Store, broker, parse_cents, reports::Reports};
use chrono::{DateTime, Utc};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::SystemTime};

mod quotes;
pub use quotes::{Quote, fetch_quote};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Stock,
    Savings,
    Debt,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Position {
    pub id: Option<String>,
    pub kind: Kind,
    pub name: String,
    pub currency: String,
    pub shares: String,
    pub amount: String,
    #[serde(default)]
    pub updated: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Snapshot {
    pub base: String,
    pub rates: BTreeMap<String, String>,
    pub items: Vec<Position>,
    pub connected: bool,
    #[serde(skip_deserializing)]
    pub providers: Vec<broker::Provider>,
    #[serde(skip_deserializing)]
    pub brokers: Vec<broker::Account>,
    #[serde(skip_deserializing)]
    pub reports: Reports,
    #[serde(skip_deserializing, rename = "brokerTotal")]
    pub broker_total: i64,
    // Computed fields are returned to the clients but never trusted on load.
    #[serde(skip_deserializing)]
    pub values: Vec<Option<i64>>,
    #[serde(skip_deserializing)]
    pub stocks: i64,
    #[serde(skip_deserializing)]
    pub savings: i64,
    #[serde(skip_deserializing)]
    pub debts: i64,
    #[serde(skip_deserializing)]
    pub total: i64,
}

#[derive(Deserialize)]
#[serde(tag = "action", content = "data", rename_all = "camelCase")]
pub enum Change {
    Save(Position),
    Remove(String),
    Base(String),
    Rate { currency: String, rate: String },
    Connect(String),
    Disconnect,
    Quote(Quote),
}

const SCALE: i128 = 1_000_000;
const TOO_LARGE: Error = Error::Invalid("Value too large. Check quantities, prices and rates.");
const MISSING: Error = Error::Invalid("This holding no longer exists. Reopen Net Worth.");

// Exact millionths for fractional shares, share prices and FX rates.
fn positive(text: &str) -> Option<i128> {
    let (units, fraction) = text.split_once('.').unwrap_or((text, ""));
    if units.len() > 12
        || fraction.len() > 6
        || !units
            .bytes()
            .chain(fraction.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let scaled = format!("{units}{fraction:0<6}").parse::<i128>().ok()?;
    (scaled > 0).then_some(scaled)
}

pub(crate) fn code(s: &str) -> Result<String> {
    let c = s.trim().to_ascii_uppercase();
    if iso_currency::Currency::from_code(&c).is_none() {
        return Err(Error::Invalid("Enter a currency code, e.g. SGD or USD."));
    }
    Ok(c)
}

fn ticker(name: &str) -> Result<String> {
    let symbol = name.trim().to_ascii_uppercase();
    if !(1..=20).contains(&symbol.len())
        || !symbol.as_bytes()[0].is_ascii_alphanumeric()
        || !symbol
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return Err(Error::Invalid("Enter a ticker such as AAPL or BRK.B."));
    }
    Ok(symbol)
}

fn rate(text: &str) -> Result<i128> {
    positive(text).ok_or(Error::Invalid(
        "Enter a positive exchange rate with up to 6 decimal places.",
    ))
}

impl Position {
    fn value(&self, base: &str, rates: &BTreeMap<String, String>) -> Result<Option<i64>> {
        let scaled = if self.kind == Kind::Stock {
            let shares = positive(&self.shares).ok_or(Error::Invalid(
                "Enter positive shares with up to 6 decimal places.",
            ))?;
            if self.amount.is_empty() {
                return Ok(None);
            }
            let price = positive(&self.amount).ok_or(Error::Invalid(
                "Enter a positive price with up to 6 decimal places or leave it blank.",
            ))?;
            shares * price
        } else {
            let cents = parse_cents(&self.amount)
                .filter(|v| *v >= 0)
                .ok_or(Error::Invalid(
                    "Enter a non-negative balance with up to 2 decimal places.",
                ))?;
            i128::from(cents) * CENT
        };
        let signed = if self.kind == Kind::Debt {
            -scaled
        } else {
            scaled
        };
        convert(signed, &self.currency, base, rates)
    }
}

// Quantities and prices are both in millionths. Round once, after conversion,
// including negative brokerage equity, so displayed line items always add up.
const CENT: i128 = SCALE * SCALE / 100;
fn convert(
    amount: i128,
    currency: &str,
    base: &str,
    rates: &BTreeMap<String, String>,
) -> Result<Option<i64>> {
    let fx = if currency == base {
        SCALE
    } else if let Some(text) = rates.get(currency) {
        rate(text)?
    } else {
        return Ok(None);
    };
    let divisor = CENT * SCALE;
    let scaled = amount
        .abs()
        .checked_mul(fx)
        .and_then(|v| v.checked_add(divisor / 2))
        .ok_or(TOO_LARGE)?;
    let cents = i64::try_from(scaled / divisor).map_err(|_| TOO_LARGE)?;
    Ok(Some(if amount < 0 { -cents } else { cents }))
}

impl Snapshot {
    fn calculate(mut self) -> Result<Self> {
        for item in &self.items {
            let value = item.value(&self.base, &self.rates)?;
            self.values.push(value);
            if let Some(cents) = value {
                let subtotal = match item.kind {
                    Kind::Stock => &mut self.stocks,
                    Kind::Savings => &mut self.savings,
                    Kind::Debt => &mut self.debts,
                };
                *subtotal = subtotal.checked_add(cents.abs()).ok_or(TOO_LARGE)?;
            }
        }
        for account in self.brokers.iter_mut().filter(|a| a.included) {
            account.value = convert(
                i128::from(account.total) * CENT,
                &account.currency,
                &self.base,
                &self.rates,
            )?;
            if let Some(value) = account.value {
                self.broker_total = self.broker_total.checked_add(value).ok_or(TOO_LARGE)?;
            }
        }
        // Reports are snapshots, not flows. Convert the latest included SGD
        // balances once each, never historical months or both totals and rows.
        for report in [&mut self.reports.endowus, &mut self.reports.cpf]
            .into_iter()
            .flatten()
        {
            report.value = convert(
                i128::from(report.total) * CENT,
                "SGD",
                &self.base,
                &self.rates,
            )?;
        }
        let endowus = self
            .reports
            .endowus
            .as_ref()
            .and_then(|r| r.value)
            .unwrap_or(0);
        self.broker_total = self.broker_total.checked_add(endowus).ok_or(TOO_LARGE)?;
        let cpf = self.reports.cpf.as_ref().and_then(|r| r.value).unwrap_or(0);
        let manual = self.stocks.checked_add(self.savings).ok_or(TOO_LARGE)? - self.debts;
        self.total = manual
            .checked_add(self.broker_total)
            .and_then(|sum| sum.checked_add(cpf))
            .ok_or(TOO_LARGE)?;
        Ok(self)
    }

    fn save(&mut self, mut item: Position) -> Result<()> {
        item.currency = code(&item.currency)?;
        item.name = item.name.trim().to_owned();
        item.amount = item.amount.trim().to_owned();
        if item.kind == Kind::Stock {
            item.name = ticker(&item.name)?;
            item.shares = item.shares.trim().to_owned();
            if self.items.iter().any(|p| {
                p.id != item.id
                    && p.kind == Kind::Stock
                    && p.name == item.name
                    && p.currency == item.currency
            }) {
                return Err(Error::Invalid(
                    "This stock is already tracked. Edit its share count instead.",
                ));
            }
        } else {
            if item.name.is_empty()
                || item.name.chars().count() > 80
                || item.name.chars().any(char::is_control)
            {
                return Err(Error::Invalid("Enter an account name of 1–80 characters."));
            }
            item.shares.clear();
        }
        item.updated = if item.amount.is_empty() {
            String::new()
        } else {
            let now: DateTime<Utc> = SystemTime::now().into();
            format!("Manual · {}", now.format("%d %b %Y"))
        };
        if item.id.is_some() {
            let old = self
                .items
                .iter_mut()
                .find(|p| p.id == item.id)
                .ok_or(MISSING)?;
            if old.kind != item.kind {
                return Err(Error::Invalid("Add a new entry to change account type."));
            }
            if old.name == item.name && old.currency == item.currency && old.amount == item.amount {
                item.updated.clone_from(&old.updated);
            }
            *old = item;
        } else {
            item.id = Some(uuid::Uuid::new_v4().to_string());
            self.items.push(item);
        }
        Ok(())
    }

    fn apply(&mut self, change: Change) -> Result<()> {
        match change {
            Change::Save(item) => self.save(item)?,
            Change::Remove(id) => {
                let index = self
                    .items
                    .iter()
                    .position(|p| p.id.as_ref() == Some(&id))
                    .ok_or(MISSING)?;
                self.items.remove(index);
            }
            Change::Base(input) => {
                let base = code(&input)?;
                if base != self.base {
                    self.base = base;
                    self.rates.clear();
                }
            }
            Change::Rate {
                currency,
                rate: text,
            } => {
                let currency = code(&currency)?;
                if currency == self.base {
                    return Err(Error::Invalid("Use the currency you want to convert from."));
                }
                rate(text.trim())?;
                self.rates.insert(currency, text.trim().to_owned());
            }
            Change::Connect(key) => {
                quotes::connect(&key)?;
                self.connected = true;
            }
            Change::Disconnect => {
                quotes::disconnect()?;
                self.connected = false;
            }
            Change::Quote(quote) => {
                if !self.connected {
                    return Err(Error::Invalid("Connect Finnhub to refresh US prices."));
                }
                let stock = self
                    .items
                    .iter_mut()
                    .find(|p| {
                        p.kind == Kind::Stock && p.name == quote.symbol && p.currency == "USD"
                    })
                    .ok_or(MISSING)?;
                stock.amount = quote.price;
                stock.updated = quote.updated;
            }
        }
        Ok(())
    }
}

impl Store {
    fn load_portfolio(&self) -> Result<Snapshot> {
        let bytes: Option<Vec<u8>> = self
            .0
            .query_row("SELECT data FROM portfolio WHERE id = 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        let mut snapshot: Snapshot = match bytes {
            Some(bytes) => serde_json::from_slice(&bytes)?,
            None => Snapshot {
                base: "SGD".into(),
                ..Default::default()
            },
        };
        snapshot.providers = broker::PROVIDERS.to_vec();
        snapshot.brokers = self.broker_accounts()?;
        snapshot.reports = self.reports()?;
        Ok(snapshot)
    }

    pub fn worth(&self) -> Result<Snapshot> {
        self.load_portfolio()?.calculate()
    }

    pub fn change_worth(&self, change: Change) -> Result<Snapshot> {
        let tx = self.0.unchecked_transaction()?;
        let mut snapshot = self.load_portfolio()?;
        snapshot.apply(change)?;
        // Persist only the inputs. Derived totals aren't a second source of truth.
        let data = serde_json::to_vec(&serde_json::json!({
            "base": snapshot.base, "rates": snapshot.rates, "items": snapshot.items,
            "connected": snapshot.connected
        }))?;
        let view = snapshot.calculate()?;
        tx.execute(
            "INSERT OR REPLACE INTO portfolio (id, data) VALUES (1, ?)",
            [data],
        )?;
        tx.commit()?;
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: Kind, name: &str, currency: &str, shares: &str, amount: &str) -> Position {
        Position {
            kind,
            name: name.into(),
            currency: currency.into(),
            shares: shares.into(),
            amount: amount.into(),
            ..Default::default()
        }
    }

    #[test]
    fn total_is_current_not_monthly_and_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ledger.sqlite");
        let db = Store::open(&file).unwrap();
        assert_eq!(db.worth().unwrap().total, 0);
        for p in [
            item(Kind::Savings, "Bank", "SGD", "", "100.25"),
            item(Kind::Savings, "Cash", "SGD", "", "5"),
            item(Kind::Debt, "Loan", "SGD", "", "110"),
            item(Kind::Stock, " abc ", "usd", "1.5", "10.01"),
        ] {
            db.change_worth(Change::Save(p)).unwrap();
        }
        let partial = db.worth().unwrap();
        assert_eq!(partial.total, -475);
        assert_eq!(partial.values, [Some(10025), Some(500), Some(-11000), None]);
        db.change_worth(Change::Rate {
            currency: "USD".into(),
            rate: "1.3".into(),
        })
        .unwrap();
        drop(db);
        let db = Store::open(&file).unwrap();
        let snapshot = db.worth().unwrap();
        assert_eq!(snapshot.items[3].name, "ABC");
        assert_eq!(snapshot.stocks, 1952);
        assert_eq!(snapshot.total, 1477);
        assert!(db.all().unwrap().is_empty());
        let mut stock = snapshot.items[3].clone();
        stock.shares = "2".into();
        let id = stock.id.clone().unwrap();
        assert_eq!(db.change_worth(Change::Save(stock)).unwrap().total, 2128);
        let changed = db.change_worth(Change::Base("USD".into())).unwrap();
        assert!(changed.rates.is_empty());
        assert_eq!(changed.values, [None, None, None, Some(2002)]);
        assert_eq!(db.change_worth(Change::Remove(id)).unwrap().items.len(), 3);
    }

    #[test]
    fn invalid_inputs_leave_the_portfolio_intact() {
        let db = Store::open(":memory:").unwrap();
        let stock = item(Kind::Stock, "ABC", "SGD", ".001", "5");
        assert_eq!(
            db.change_worth(Change::Save(stock.clone())).unwrap().total,
            1
        );
        for invalid in [
            stock,
            item(Kind::Stock, "DEF", "SGD", "1e4", "1"),
            item(Kind::Stock, "DEF", "SGD", "-1", "1"),
            item(Kind::Stock, "DEF", "SGD", "0.0000001", "1"),
            item(Kind::Stock, "DEF", "SGD", "999999999999", "999999999999"),
            item(Kind::Savings, "", "SGD", "", "1"),
            item(Kind::Debt, "Loan", "SGD", "", "-1"),
            item(Kind::Savings, "Cash", "XYZ", "", "2"),
        ] {
            assert!(db.change_worth(Change::Save(invalid)).is_err());
        }
        assert_eq!(db.worth().unwrap().items.len(), 1);
        assert_eq!(db.worth().unwrap().total, 1);
    }

    #[test]
    fn missing_price_is_not_zero_and_only_matching_us_stock_is_refreshed() {
        let db = Store::open(":memory:").unwrap();
        db.change_worth(Change::Base("USD".into())).unwrap();
        let mut snapshot = db
            .change_worth(Change::Save(item(Kind::Stock, "ABC", "USD", "2", "")))
            .unwrap();
        assert_eq!(snapshot.values, [None]);
        let quote = || {
            Change::Quote(Quote {
                symbol: "ABC".into(),
                price: "5.04".into(),
                updated: "Finnhub".into(),
            })
        };
        assert!(snapshot.apply(quote()).is_err());
        snapshot.connected = true;
        snapshot.apply(quote()).unwrap();
        assert_eq!(snapshot.items[0].amount, "5.04");
        snapshot.items[0].currency = "SGD".into();
        assert!(snapshot.apply(quote()).is_err());
    }
}
