use crate::{Error, Result, Store};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Enabled,
    Paused,
}

#[derive(Deserialize)]
#[serde(tag = "action", content = "key", rename_all = "lowercase")]
pub enum Change {
    Save(String),
    Pause,
    Resume,
    Remove,
}

const LOCKED: Error = Error::Invalid(
    "Cannot access secure storage. Unlock your system credential store and try again.",
);

fn credential() -> Result<keyring::Entry> {
    keyring::Entry::new("io.github.sritampatnaik.OpenCFO", "OpenAI").map_err(|_| LOCKED)
}

pub(super) fn load() -> Result<String> {
    credential()?.get_password().map_err(|e| match e {
        keyring::Error::NoEntry => Error::Invalid("OpenAI key missing. Add a key in Settings."),
        _ => LOCKED,
    })
}

impl Store {
    pub fn configure_openai(&self, change: Change) -> Result<Mode> {
        self.configure_with(change, credential)
    }

    fn configure_with(
        &self,
        change: Change,
        entry: impl FnOnce() -> Result<keyring::Entry>,
    ) -> Result<Mode> {
        let mode = match change {
            Change::Save(key) => {
                let key = key.trim();
                if !key.starts_with("sk-")
                    || key.len() < 20
                    || !key.bytes().all(|c| c.is_ascii_graphic())
                {
                    return Err(Error::Invalid(
                        "Enter a valid OpenAI API key starting with sk-.",
                    ));
                }
                entry()?.set_password(key).map_err(|_| LOCKED)?;
                Mode::Enabled
            }
            Change::Pause => {
                if self.openai_mode()? == Mode::Off {
                    return Ok(Mode::Off);
                }
                Mode::Paused
            }
            Change::Resume => {
                if self.openai_mode()? != Mode::Paused {
                    return Err(Error::Invalid("Save a key to enable automatic imports."));
                }
                entry()?.get_password().map_err(|_| LOCKED)?;
                Mode::Enabled
            }
            Change::Remove => {
                // Disable sending even if the OS refuses deletion. Keep the
                // paused setting until deletion succeeds so users can retry.
                self.set_openai_mode(Mode::Paused)?;
                match entry()?.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => {}
                    Err(_) => return Err(LOCKED),
                }
                Mode::Off
            }
        };
        self.set_openai_mode(mode)?;
        Ok(mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_preferences_and_portfolio_survive_independently() {
        use crate::worth::{self, Position};

        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("ledger.sqlite");
        let db = Store::open(&file).unwrap();
        let stock = Position {
            name: "ABC".into(),
            currency: "USD".into(),
            shares: "2.5".into(),
            amount: "200".into(),
            ..Default::default()
        };
        db.change_worth(worth::Change::Save(stock)).unwrap();
        assert_eq!(db.openai_mode().unwrap(), Mode::Off);
        db.set_openai_mode(Mode::Enabled).unwrap();
        db.change_worth(worth::Change::Rate {
            currency: "USD".into(),
            rate: "1.35".into(),
        })
        .unwrap();
        drop(db);

        let db = Store::open(&file).unwrap();
        assert_eq!(db.openai_mode().unwrap(), Mode::Enabled);
        assert!(!db.worth().unwrap().connected);
        db.configure_openai(Change::Pause).unwrap();
        assert_eq!(db.worth().unwrap().total, 67_500);
        assert_eq!(db.openai_mode().unwrap(), Mode::Paused);
    }

    #[test]
    fn no_keyring_access_for_invalid_input_or_pause_and_fail_closed_on_delete() {
        let db = Store::open(":memory:").unwrap();
        assert_eq!(db.openai_mode().unwrap(), Mode::Off);
        let unused = || panic!("must not prompt for credentials");
        assert!(
            db.configure_with(Change::Save("invalid".into()), unused)
                .is_err()
        );
        assert!(db.configure_with(Change::Resume, unused).is_err());
        assert_eq!(db.openai_mode().unwrap(), Mode::Off);
        db.set_openai_mode(Mode::Enabled).unwrap();
        assert_eq!(
            db.configure_with(Change::Pause, unused).unwrap(),
            Mode::Paused
        );
        db.set_openai_mode(Mode::Enabled).unwrap();
        assert!(db.configure_with(Change::Remove, || Err(LOCKED)).is_err());
        assert_eq!(db.openai_mode().unwrap(), Mode::Paused);
    }

    #[test]
    #[ignore = "requires an unlocked OS credential store; uses an isolated synthetic key"]
    fn os_credential_round_trip_and_restart() {
        let service = format!("OpenCFO-test-{}", uuid::Uuid::new_v4());
        let entry = || Ok(keyring::Entry::new(&service, "synthetic").unwrap());
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("ledger.sqlite");
        let db = Store::open(&file).unwrap();
        let key = "sk-synthetic-not-a-real-key";
        assert_eq!(
            db.configure_with(Change::Save(key.into()), entry).unwrap(),
            Mode::Enabled
        );
        drop(db);
        let db = Store::open(&file).unwrap();
        assert_eq!(db.openai_mode().unwrap(), Mode::Enabled);
        assert_eq!(entry().unwrap().get_password().unwrap(), key);
        assert_eq!(
            db.configure_with(Change::Pause, entry).unwrap(),
            Mode::Paused
        );
        assert_eq!(
            db.configure_with(Change::Resume, entry).unwrap(),
            Mode::Enabled
        );
        assert_eq!(db.configure_with(Change::Remove, entry).unwrap(), Mode::Off);
        assert!(matches!(
            entry().unwrap().get_password(),
            Err(keyring::Error::NoEntry)
        ));
        assert!(
            !std::fs::read(file)
                .unwrap()
                .windows(key.len())
                .any(|s| s == key.as_bytes())
        );
    }
}
