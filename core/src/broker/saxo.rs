//! Personal Saxo OpenAPI application. The only POST is the OAuth token grant.
use super::{Account, Cash, Grant, Holding, Provider, RECONNECT, Session, SetupStep, oauth};
use crate::{Error, Result, worth::code};
use chrono::{DateTime, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Number;
use std::{
    collections::BTreeMap,
    time::{Duration, SystemTime},
};

pub(super) const PROVIDER: Provider = Provider {
    id: "saxo",
    name: "Saxo",
    steps: &[
        SetupStep {
            title: "Create a Saxo developer account",
            detail: "Sign in to the developer portal, then create and test a SIM app.",
            url: Some("https://www.developer.saxo/accounts/sim/signup"),
        },
        SetupStep {
            title: "Request a LIVE app",
            detail: "In Live Apps, link your funded account held directly with Saxo. Keep the app read-only.",
            url: Some("https://www.developer.saxo/openapi/appmanagement#/"),
        },
        SetupStep {
            title: "Choose PKCE, not plain Code",
            detail: "Select Authorization Code Grant (PKCE). Register this redirect URL without a port.",
            url: None,
        },
    ],
    guide_url: "https://www.developer.saxo/openapi/learn/direct-clients-request-for-openapi-application-credentials-for-the-live-environ",
    redirect: oauth::REDIRECT,
    session: |grant| LIVE.session(grant),
    fetch: |token| LIVE.fetch(token),
};

struct Environment {
    auth: &'static str,
    portfolio: &'static str,
}

const LIVE: Environment = Environment {
    auth: "https://live.logonvalidation.net",
    portfolio: "https://gateway.saxobank.com/openapi/port/v1",
};
const INVALID: Error =
    Error::Invalid("Saxo returned incomplete portfolio data. Try refreshing again.");
const FAILED: Error = Error::Invalid("Cannot reach Saxo. Check your connection and try again.");
const KEY: Error = Error::Invalid("Enter your Saxo App Key, not a password, secret or OpenAI key.");

#[derive(Serialize, Deserialize)]
struct Saved {
    app_key: String,
    verifier: String,
    refresh_token: String,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into()
}

fn request_error(error: ureq::Error) -> Error {
    match error {
        ureq::Error::StatusCode(401) => RECONNECT,
        ureq::Error::StatusCode(403) => {
            Error::Invalid("Check your Saxo app’s read permissions and account access.")
        }
        ureq::Error::StatusCode(429) => {
            Error::Invalid("Saxo’s rate limit was reached. Try again later.")
        }
        _ => FAILED,
    }
}

impl Environment {
    fn session(&self, grant: Grant) -> Result<Session> {
        let request = agent().post(format!("{}/token", self.auth));
        let (app_key, verifier, response) = match grant {
            Grant::Reconnect(secret) => {
                let saved: Saved = serde_json::from_str(&secret).map_err(|_| KEY)?;
                return self.session(Grant::Connect(saved.app_key));
            }
            Grant::Connect(input) => {
                let key = input.trim();
                if !(8..=96).contains(&key.len())
                    || key.starts_with("sk-")
                    || !key
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                {
                    return Err(KEY);
                }
                let auth = oauth::sign_in(&format!("{}/authorize", self.auth), key)?;
                let response = request
                    .send_form([
                        ("grant_type", "authorization_code"),
                        ("client_id", key),
                        ("redirect_uri", &auth.redirect),
                        ("code", &auth.code),
                        ("code_verifier", &auth.verifier),
                    ])
                    .map_err(|e| match e {
                        ureq::Error::StatusCode(400 | 401) => {
                            Error::Invalid("Check your Saxo App Key, PKCE flow and redirect URL.")
                        }
                        _ => request_error(e),
                    })?;
                (key.to_owned(), auth.verifier, response)
            }
            Grant::Refresh(secret) => {
                let saved: Saved = serde_json::from_str(&secret).map_err(|_| RECONNECT)?;
                // Saxo requires the original verifier on every PKCE refresh.
                let response = request
                    .send_form([
                        ("grant_type", "refresh_token"),
                        ("refresh_token", &saved.refresh_token),
                        ("code_verifier", &saved.verifier),
                    ])
                    .map_err(|e| match e {
                        ureq::Error::StatusCode(400) => RECONNECT,
                        _ => request_error(e),
                    })?;
                (saved.app_key, saved.verifier, response)
            }
        };
        let tokens: Tokens = response
            .into_body()
            .into_with_config()
            .limit(65_536)
            .read_json()
            .map_err(|_| RECONNECT)?;
        if tokens.access_token.is_empty() || tokens.refresh_token.is_empty() {
            return Err(RECONNECT);
        }
        Ok(Session {
            access: tokens.access_token,
            saved: serde_json::to_string(&Saved {
                app_key,
                verifier,
                refresh_token: tokens.refresh_token,
            })?,
        })
    }

    fn fetch(&self, token: &str) -> Result<Account> {
        let client = agent();
        portfolio(|path, params| {
            client
                .get(format!("{}/{path}", self.portfolio))
                .query_pairs(params.iter().copied())
                .header("Authorization", format!("Bearer {token}"))
                .call()
                .map_err(request_error)?
                .into_body()
                .into_with_config()
                .limit(4 * 1024 * 1024)
                .read_to_vec()
                .map_err(|_| INVALID)
        })
    }
}

// Parse only the fields we display. Neither account keys nor the raw responses
// are persisted, and no error surfaces the token or response body.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Balance {
    currency: String,
    calculation_reliability: String,
    total_value: Number,
    cash_balance: Number,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Subaccount {
    client_key: String,
    account_key: String,
    active: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Position {
    net_position_base: Base,
    net_position_view: View,
    display_and_format: Option<Display>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Base {
    amount: Number,
    uic: u64,
    asset_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct View {
    profit_loss_on_trade_in_base_currency: Option<Number>,
    status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Display {
    symbol: Option<String>,
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(rename = "Data")]
    data: Vec<T>,
    __next: Option<String>,
    __count: Option<usize>,
}

type Get<'a> = dyn FnMut(&str, &[(&str, &str)]) -> Result<Vec<u8>> + 'a;

fn pages<T: DeserializeOwned>(
    get: &mut Get,
    path: &str,
    fields: &[(&str, &str)],
) -> Result<Vec<T>> {
    let mut rows = Vec::new();
    for _ in 0..100 {
        // Never follow a response-supplied URL carrying a Bearer token.
        let offset = rows.len().to_string();
        let mut params = vec![("$skip", offset.as_str()), ("$top", "100")];
        params.extend_from_slice(fields);
        let page: Page<T> = serde_json::from_slice(&get(path, &params)?).map_err(|_| INVALID)?;
        let count = page.data.len();
        rows.extend(page.data);
        if page.__next.is_none() && page.__count.is_none_or(|total| total == rows.len()) {
            return Ok(rows);
        }
        if count == 0 {
            break;
        }
    }
    Err(INVALID)
}

fn decimal(number: &Number) -> Result<Decimal> {
    number.as_str().parse().map_err(|_| INVALID)
}

fn cents(number: &Number) -> Result<i64> {
    let rounded = decimal(number)?
        .checked_mul(Decimal::from(100))
        .ok_or(INVALID)?
        .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    i64::try_from(rounded).map_err(|_| INVALID)
}

fn balance(bytes: &[u8]) -> Result<Balance> {
    let b: Balance = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if b.calculation_reliability != "Ok" {
        return Err(Error::Invalid(
            "Saxo couldn’t value the account reliably. Try again later.",
        ));
    }
    Ok(b)
}

fn portfolio(mut get: impl FnMut(&str, &[(&str, &str)]) -> Result<Vec<u8>>) -> Result<Account> {
    // Only the client-level TotalValue contributes to Net Worth. Cash, positions
    // and unrealised gains are breakdowns, not additional assets.
    let aggregate = balance(&get("balances/me", &[])?)?;
    let currency = code(&aggregate.currency)?;
    let accounts: Vec<Subaccount> = pages(&mut get, "accounts/me", &[])?;
    let mut cash = BTreeMap::<String, i64>::new();
    for account in accounts.into_iter().filter(|a| a.active) {
        let b = balance(&get(
            "balances",
            &[
                ("ClientKey", &account.client_key),
                ("AccountKey", &account.account_key),
            ],
        )?)?;
        let sum = cash.entry(code(&b.currency)?).or_default();
        *sum = sum.checked_add(cents(&b.cash_balance)?).ok_or(INVALID)?;
    }
    if cash.is_empty() {
        return Err(INVALID);
    }
    let rows: Vec<Position> = pages(
        &mut get,
        "netpositions/me",
        &[(
            "FieldGroups",
            "DisplayAndFormat,NetPositionBase,NetPositionView",
        )],
    )?;
    let mut positions = Vec::new();
    for row in rows {
        let base = row.net_position_base;
        let view = row.net_position_view;
        if view.status.as_deref() == Some("Closed") {
            continue;
        }
        let name = row
            .display_and_format
            .and_then(|d| d.symbol)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{} · {}", base.asset_type, base.uic));
        positions.push(Holding {
            name,
            quantity: decimal(&base.amount)?.normalize().to_string(),
            currency: currency.clone(),
            profit: view
                .profit_loss_on_trade_in_base_currency
                .as_ref()
                .map(cents)
                .transpose()?,
        });
    }
    let now: DateTime<Utc> = SystemTime::now().into();
    Ok(Account {
        updated: now.format("%d %b %Y %H:%M UTC").to_string(),
        total: cents(&aggregate.total_value)?,
        currency,
        positions,
        cash: cash
            .into_iter()
            .map(|(currency, amount)| Cash { currency, amount })
            .collect(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_pages_without_persisting_account_ids_or_recounting_cash() {
        let result = portfolio(|path, params| {
            let body = match path {
                "balances/me" => r#"{"Currency":"SGD","TotalValue":12000.435,"CashBalance":13,"CalculationReliability":"Ok"}"#,
                "accounts/me" if params.contains(&("$skip", "0")) => r#"{"__next":"https://example.invalid/next","Data":[
                    {"Active":true,"ClientKey":"private","AccountKey":"a"},
                    {"Active":false,"ClientKey":"private","AccountKey":"b"}]}"#,
                "accounts/me" => {
                    assert!(params.contains(&("$skip","2")));
                    r#"{"Data":[{"Active":true,"ClientKey":"private","AccountKey":"c"}]}"#
                }
                "balances" if params.contains(&("AccountKey","a")) => r#"{"Currency":"USD","TotalValue":30,"CashBalance":-4.005,"CalculationReliability":"Ok"}"#,
                "balances" => {
                    assert!(params.contains(&("ClientKey","private")));
                    assert!(params.contains(&("AccountKey","c")));
                    r#"{"Currency":"SGD","TotalValue":12500,"CashBalance":18,"CalculationReliability":"Ok"}"#
                }
                "netpositions/me" => r#"{"Data":[
                    {"DisplayAndFormat":{"Symbol":"ABC:xnas"},"NetPositionBase":{"Amount":0.125,"Uic":7,"AssetType":"Stock"},"NetPositionView":{"ProfitLossOnTradeInBaseCurrency":4.33}},
                    {"NetPositionBase":{"Amount":-3,"Uic":4,"AssetType":"Etf"},"NetPositionView":{}},
                    {"NetPositionBase":{"Amount":0,"Uic":1,"AssetType":"Stock"},"NetPositionView":{"Status":"Closed"}}
                ]}"#,
                _ => panic!("unexpected request"),
            };
            Ok(body.as_bytes().to_vec())
        }).unwrap();
        assert_eq!(result.total, 1_200_044);
        assert_eq!(result.cash.len(), 2);
        assert_eq!(result.cash[1].currency, "USD");
        assert_eq!(result.cash[1].amount, -401);
        assert_eq!(result.positions.len(), 2);
        assert_eq!(result.positions[0].name, "ABC:xnas");
        assert_eq!(result.positions[0].quantity, "0.125");
        assert_eq!(result.positions[0].profit, Some(433));
        assert_eq!(result.positions[0].currency, "SGD");
        assert_eq!(result.positions[1].profit, None);
        assert!(!serde_json::to_string(&result).unwrap().contains("private"));
    }

    #[test]
    fn rejects_bad_keys_and_incomplete_or_unreliable_snapshots() {
        for key in ["", "sk-not-a-saxo-key", "key&state=x"] {
            assert!(LIVE.session(Grant::Connect(key.into())).is_err());
        }
        assert!(LIVE.session(Grant::Refresh("bad".into())).is_err());
        assert!(portfolio(|_, _| Ok(b"{}".to_vec())).is_err());
        assert!(balance(br#"{"Currency":"USD","CalculationReliability":"Error","CashBalance":0,"TotalValue":0}"#).is_err());
        assert!(
            pages::<Position>(
                &mut |_, _| Ok(br#"{"__count":2,"Data":[]}"#.to_vec()),
                "netpositions/me",
                &[]
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "interactive Saxo SIM sign-in, no live requests or local storage"]
    fn saxo_simulation() -> Result<()> {
        let sim = Environment {
            auth: "https://sim.logonvalidation.net",
            portfolio: "https://gateway.saxobank.com/sim/openapi/port/v1",
        };
        let key = std::env::var("SAXO_SIM_APP_KEY").map_err(|_| KEY)?;
        let initial = sim.session(Grant::Connect(key))?;
        sim.fetch(&initial.access)?;
        let refreshed = sim.session(Grant::Refresh(initial.saved))?;
        sim.fetch(&refreshed.access)?;
        Ok(())
    }
}
