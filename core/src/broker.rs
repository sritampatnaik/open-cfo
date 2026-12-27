//! Read-only broker snapshots. Providers own authentication and translate their
//! portfolio into a common representation; neither client handles OAuth tokens.
use crate::{Error, Result, Store, worth::Snapshot};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

mod oauth;
mod saxo;
#[cfg(test)]
mod tests;
pub use oauth::cancel;

#[derive(Clone, Debug, Serialize)]
pub struct SetupStep {
    pub title: &'static str,
    pub detail: &'static str,
    pub url: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub steps: &'static [SetupStep],
    pub guide_url: &'static str,
    pub redirect: &'static str,
    #[serde(skip)]
    session: fn(Grant) -> Result<Session>,
    #[serde(skip)]
    fetch: fn(&str) -> Result<Account>,
}

pub(crate) const PROVIDERS: &[Provider] = &[saxo::PROVIDER];

enum Grant {
    Connect(String),
    Reconnect(String),
    Refresh(String),
}

struct Session {
    access: String,
    // Provider-specific refresh credentials, held only in the OS keyring.
    saved: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Connect { provider: String, app_key: String },
    Refresh { provider: String },
    Disconnect { provider: String },
    Include { provider: String, included: bool },
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Account {
    pub provider: String,
    pub updated: String,
    pub currency: String,
    pub total: i64,
    pub cash: Vec<Cash>,
    pub positions: Vec<Holding>,
    pub included: bool,
    #[serde(skip_deserializing)]
    pub value: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cash {
    pub currency: String,
    pub amount: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Holding {
    pub name: String,
    pub quantity: String,
    pub currency: String,
    pub profit: Option<i64>,
}

const LOCKED: Error = Error::Invalid("Unlock your system credential store and try again.");
const MISSING: Error = Error::Invalid("Connect this brokerage first.");
const RECONNECT: Error = Error::Invalid("Your brokerage sign-in expired. Reconnect in Settings.");

trait Credentials {
    fn load(&self) -> Result<String>;
    fn save(&self, secret: &str) -> Result<()>;
    fn remove(&self) -> Result<()>;
}

impl Credentials for keyring::Entry {
    fn load(&self) -> Result<String> {
        self.get_password().map_err(|e| match e {
            keyring::Error::NoEntry => RECONNECT,
            _ => LOCKED,
        })
    }
    fn save(&self, secret: &str) -> Result<()> {
        self.set_password(secret).map_err(|_| LOCKED)
    }
    fn remove(&self) -> Result<()> {
        match self.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(LOCKED),
        }
    }
}

impl Store {
    pub(crate) fn broker_accounts(&self) -> Result<Vec<Account>> {
        let mut statement = self
            .0
            .prepare("SELECT data FROM brokerage ORDER BY provider")?;
        statement
            .query_map([], |row| row.get::<_, Vec<u8>>(0))?
            .map(|bytes| Ok(serde_json::from_slice(&bytes?)?))
            .collect()
    }

    pub fn broker(&self, action: Action) -> Result<Snapshot> {
        // One browser sign-in at a time, and never race a rotating refresh token.
        static BUSY: Mutex<()> = Mutex::new(());
        let _guard = BUSY
            .try_lock()
            .map_err(|_| Error::Invalid("A brokerage update is in progress."))?;
        self.broker_with(action, PROVIDERS, |id| {
            keyring::Entry::new("io.github.sritampatnaik.OpenCFO", id).map_err(|_| LOCKED)
        })
    }

    fn broker_with<C: Credentials>(
        &self,
        action: Action,
        providers: &[Provider],
        credentials: impl FnOnce(&str) -> Result<C>,
    ) -> Result<Snapshot> {
        let id = match &action {
            Action::Connect { provider, .. }
            | Action::Refresh { provider }
            | Action::Include { provider, .. }
            | Action::Disconnect { provider } => provider,
        };
        let provider = providers
            .iter()
            .find(|p| p.id == id)
            .ok_or(Error::Invalid("Unsupported brokerage."))?;
        let existing: Option<String> = self
            .0
            .query_row(
                "SELECT connection FROM brokerage WHERE provider = ?",
                [provider.id],
                |row| row.get(0),
            )
            .optional()?;
        if existing.is_none() && !matches!(action, Action::Connect { .. }) {
            return Err(MISSING);
        }
        let connection = match &existing {
            Some(id) => uuid::Uuid::parse_str(id).map_err(|_| MISSING)?,
            None => uuid::Uuid::new_v4(),
        };
        // Keep the credential namespace independent of any user-supplied ledger data.
        let credential_id = format!("Brokerage-{}-{connection}", provider.id);
        let mut save = None;
        let mut remove = None;
        // Never hold a SQLite transaction while waiting for a browser or network.
        let account = match action {
            Action::Include { included, .. } => {
                let mut account = self
                    .broker_accounts()?
                    .into_iter()
                    .find(|a| a.provider == provider.id)
                    .ok_or(MISSING)?;
                account.included = included;
                Some(account)
            }
            Action::Disconnect { .. } => {
                remove = Some(credentials(&credential_id)?);
                None
            }
            Action::Connect { .. } | Action::Refresh { .. } => {
                let store = credentials(&credential_id)?;
                let session = match action {
                    Action::Connect { app_key, .. } => {
                        let grant = if app_key.is_empty() && existing.is_some() {
                            Grant::Reconnect(store.load()?)
                        } else {
                            Grant::Connect(app_key)
                        };
                        let session = (provider.session)(grant)?;
                        save = Some((store, session.saved));
                        session.access
                    }
                    _ => {
                        let session = (provider.session)(Grant::Refresh(store.load()?))?;
                        // Rotation invalidates the previous token even if a later GET fails.
                        store.save(&session.saved)?;
                        session.access
                    }
                };
                let mut account = (provider.fetch)(&session)?;
                let current = self.worth()?;
                account.provider = provider.id.into();
                account.included = current
                    .brokers
                    .iter()
                    .find(|a| a.provider == provider.id)
                    .map_or(current.items.is_empty(), |a| a.included);
                Some(account)
            }
        };

        let tx = self.0.unchecked_transaction()?;
        if let Some(account) = account {
            tx.execute(
                "INSERT OR REPLACE INTO brokerage (provider, connection, data) VALUES (?, ?, ?)",
                params![
                    provider.id,
                    connection.to_string(),
                    serde_json::to_vec(&account)?
                ],
            )?;
        } else {
            tx.execute("DELETE FROM brokerage WHERE provider = ?", [provider.id])?;
        }
        let snapshot = self.worth()?;
        if let Some((store, secret)) = &save {
            store.save(secret)?;
        }
        if let Some(store) = remove {
            store.remove()?;
        }
        if let Err(error) = tx.commit() {
            if existing.is_none()
                && let Some((store, _)) = save
            {
                let _ = store.remove();
            }
            return Err(error.into());
        }
        Ok(snapshot)
    }
}
