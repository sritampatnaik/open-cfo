use super::*;
use crate::worth::{Change, Kind, Position};
use std::cell::RefCell;

#[test]
fn saxo_setup_links_are_attached_to_the_relevant_steps() {
    let [account, live, auth] = saxo::PROVIDER.steps else {
        panic!("Expected three setup steps");
    };
    assert_eq!(
        account.url,
        Some("https://www.developer.saxo/accounts/sim/signup")
    );
    assert!(account.detail.contains("SIM"));
    assert_eq!(
        live.url,
        Some("https://www.developer.saxo/openapi/appmanagement#/")
    );
    assert!(live.title.contains("LIVE") && live.title.contains("read-only"));
    assert!(auth.title.contains("PKCE") && auth.detail.contains("without a port"));
    assert!(
        saxo::PROVIDER
            .guide_url
            .starts_with("https://www.developer.saxo/openapi/learn/")
    );
}

#[derive(Default)]
struct FakeStore(RefCell<Option<String>>);

impl Credentials for &FakeStore {
    fn load(&self) -> Result<String> {
        self.0.borrow().clone().ok_or(RECONNECT)
    }
    fn save(&self, secret: &str) -> Result<()> {
        self.0.replace(Some(secret.into()));
        Ok(())
    }
    fn remove(&self) -> Result<()> {
        self.0.replace(None);
        Ok(())
    }
}

fn provider() -> Provider {
    Provider {
        session: |grant| {
            let (access, saved) = match grant {
                Grant::Connect(key) => {
                    assert_eq!(key, "private-key");
                    ("private-access", "private-first")
                }
                Grant::Reconnect(previous) => {
                    assert_eq!(previous, "private-rotated");
                    ("private-access", "private-first")
                }
                Grant::Refresh(previous) => {
                    assert_eq!(previous, "private-first");
                    ("private-access-2", "private-rotated")
                }
            };
            Ok(Session {
                access: access.into(),
                saved: saved.into(),
            })
        },
        fetch: |access| {
            Ok(Account {
                currency: "USD".into(),
                total: if access == "private-access" {
                    12501
                } else {
                    -101
                },
                cash: vec![Cash {
                    amount: 200,
                    currency: "SGD".into(),
                }],
                ..Default::default()
            })
        },
        ..saxo::PROVIDER
    }
}

fn connect() -> Action {
    serde_json::from_str(r#"{"action":"connect","provider":"saxo","appKey":"private-key"}"#)
        .unwrap()
}

#[test]
fn saxo_and_local_reports_contribute_independently_of_manual_savings() {
    use crate::reports::{self, Kind as ReportKind, Report};
    let db = Store::open(":memory:").unwrap();
    let secret = FakeStore::default();
    db.broker_with(connect(), &[provider()], |_| Ok(&secret))
        .unwrap();
    db.change_worth(Change::Rate {
        currency: "USD".into(),
        rate: "1.5".into(),
    })
    .unwrap();
    db.change_worth(Change::Save(Position {
        kind: Kind::Savings,
        name: "Savings".into(),
        currency: "SGD".into(),
        amount: "100".into(),
        ..Default::default()
    }))
    .unwrap();
    let pdf = b"%PDF-1.7 sample";
    let fund = reports::parse(
        ReportKind::Endowus,
        "Equity CPF SGD 150.20",
        "2024-01.pdf",
        pdf,
    )
    .unwrap();
    db.save_report(&fund, pdf).unwrap();
    let mut cpf = Report::cpf("2024-02");
    for row in &mut cpf.rows {
        row.amount = "10.00".into();
    }
    let state = db.save_report(&cpf, &[]).unwrap();
    assert_eq!(state.broker_total, 18752 + 15020);
    assert_eq!(state.total, state.broker_total + 10000 + 3000);
    let state = db
        .broker_with(
            Action::Disconnect {
                provider: "saxo".into(),
            },
            &[provider()],
            |_| Ok(&secret),
        )
        .unwrap();
    assert_eq!(state.broker_total, 15020);
    assert_eq!(state.total, 28020);
}

#[test]
fn manual_entries_are_preserved_and_refresh_replaces_one_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ledger.sqlite");
    let db = Store::open(&path).unwrap();
    let secret = FakeStore::default();
    let entry = |_: &str| Ok(&secret);
    db.change_worth(Change::Save(Position {
        kind: Kind::Savings,
        name: "Local".into(),
        currency: "SGD".into(),
        amount: "100".into(),
        ..Default::default()
    }))
    .unwrap();
    let linked = db.broker_with(connect(), &[provider()], entry).unwrap();
    assert!(!linked.brokers[0].included);
    assert_eq!(linked.total, 10000);
    assert!(!serde_json::to_string(&linked).unwrap().contains("private-"));
    let include = Action::Include {
        provider: "saxo".into(),
        included: true,
    };
    let included = db
        .broker_with(include, &[provider()], |_| -> Result<&FakeStore> {
            panic!("including a snapshot is offline")
        })
        .unwrap();
    assert!(included.brokers[0].included);
    assert_eq!(included.brokers[0].value, None);
    let converted = db
        .change_worth(Change::Rate {
            currency: "USD".into(),
            rate: "1.5".into(),
        })
        .unwrap();
    assert_eq!(converted.total, 28752);
    drop(db);
    let db = Store::open(&path).unwrap();
    assert_eq!(db.worth().unwrap().total, 28752);
    let refreshed = db
        .broker_with(
            Action::Refresh {
                provider: "saxo".into(),
            },
            &[provider()],
            entry,
        )
        .unwrap();
    assert_eq!(refreshed.brokers.len(), 1);
    assert_eq!(refreshed.broker_total, -152);
    assert_eq!(refreshed.total, 9848);
    let reconnected = db
        .broker_with(
            Action::Connect {
                provider: "saxo".into(),
                app_key: String::new(),
            },
            &[provider()],
            entry,
        )
        .unwrap();
    assert_eq!(reconnected.total, 28752);
    assert_eq!(reconnected.brokers.len(), 1);
    assert!(!refreshed.connected);
    assert!(db.all().unwrap().is_empty());
    let disconnected = db
        .broker_with(
            Action::Disconnect {
                provider: "saxo".into(),
            },
            &[provider()],
            entry,
        )
        .unwrap();
    assert_eq!(disconnected.total, 10000);
    assert!(disconnected.brokers.is_empty());
    assert!(secret.0.borrow().is_none());
    assert!(
        !std::fs::read(path)
            .unwrap()
            .windows(8)
            .any(|s| s == b"private-")
    );
}

#[test]
fn failed_refresh_keeps_previous_snapshot_and_rotated_token() {
    let db = Store::open(":memory:").unwrap();
    db.change_worth(Change::Base("USD".into())).unwrap();
    let secret = FakeStore::default();
    let entry = |_: &str| Ok(&secret);
    let mut broker = provider();
    let linked = db.broker_with(connect(), &[broker.clone()], entry).unwrap();
    assert_eq!(linked.total, 12501);
    broker.fetch = |_| Err(Error::Invalid("Unavailable"));
    let refresh = Action::Refresh {
        provider: "saxo".into(),
    };
    assert!(db.broker_with(refresh, &[broker], entry).is_err());
    assert_eq!(secret.0.borrow().as_deref(), Some("private-rotated"));
    assert_eq!(db.worth().unwrap().total, 12501);
    assert!(
        db.broker_with(
            Action::Disconnect {
                provider: "saxo".into()
            },
            &[provider()],
            |_| -> Result<&FakeStore> { Err(LOCKED) }
        )
        .is_err()
    );
    assert_eq!(db.worth().unwrap().total, 12501);
}

#[test]
fn providers_are_independent_and_unknown_ids_cannot_request_credentials() {
    let db = Store::open(":memory:").unwrap();
    let another = Provider {
        id: "other",
        ..provider()
    };
    let providers = [provider(), another];
    let keys = [FakeStore::default(), FakeStore::default()];
    let entry = |id: &str| {
        Ok(if id.starts_with("Brokerage-saxo-") {
            &keys[0]
        } else {
            &keys[1]
        })
    };
    db.broker_with(connect(), &providers, entry).unwrap();
    db.broker_with(
        Action::Connect {
            provider: "other".into(),
            app_key: "private-key".into(),
        },
        &providers,
        entry,
    )
    .unwrap();
    let both = db.change_worth(Change::Base("USD".into())).unwrap();
    assert_eq!(both.total, 25002);
    let one = db
        .broker_with(
            Action::Disconnect {
                provider: "saxo".into(),
            },
            &providers,
            entry,
        )
        .unwrap();
    assert_eq!(one.total, 12501);
    assert!(keys[0].0.borrow().is_none());
    assert!(keys[1].0.borrow().is_some());
    let unknown = Action::Refresh {
        provider: "unknown".into(),
    };
    assert!(
        db.broker_with(unknown, &providers, |_| -> Result<&FakeStore> { panic!() })
            .is_err()
    );
}
