use open_cfo_core::{
    AccountKind, Category, Direction, Entry, Error, MonthSummary, Statement, Store, currencies,
    digest, months, parse,
};
use rusqlite::{Connection, params};

const PDF: &[u8] = b"%PDF-1.4\0\xff";

fn sample() -> Statement {
    parse(
        "DBS Savings Account Statement SGD\n\
         Period: 01/12/2025 to 31/01/2026\n\
         31 Dec Cafe -5.00\n01 Jan Salary +1,100.43\n\
         03 Jan MRT -12.31\n04 Jan Credit Card Payment -100.00",
        "test.pdf",
        &digest(PDF),
    )
    .statement
}

#[test]
fn original_swift_ledger_opens_without_conversion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ledger.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE statements (digest BLOB NOT NULL PRIMARY KEY,
                      ledger BLOB NOT NULL, document BLOB NOT NULL);",
    )
    .unwrap();
    // Swift's JSONEncoder uses uppercase UUIDs and escapes the slash in the kind label.
    let ledger = br#"{"id":"abc","filename":"bank.pdf","bank":"DBS","kind":"Bank \/ debit",
        "currency":"SGD","start":"2026-01-01","end":"2026-01-31",
        "entries":[{"id":"528CCFAE-11C8-4541-B00E-CA52ED54872C","date":"2026-01-03",
        "detail":"Amazon","cents":-4311,"category":"Shopping"}]}"#;
    db.execute(
        "INSERT INTO statements VALUES (?, ?, ?)",
        params![b"abc", ledger, PDF],
    )
    .unwrap();
    drop(db);

    let store = Store::open(&path).unwrap();
    let mut row = store.all().unwrap().remove(0);
    assert_eq!(row.kind, AccountKind::Debit);
    assert_eq!(row.entries[0].cents, -4311);
    row.entries[0].category = Category::Groceries;
    store.update(&row).unwrap();
    drop(store);
    let reopened = Store::open(path).unwrap();
    assert_eq!(reopened.all().unwrap(), [row]);
    assert_eq!(reopened.document("abc").unwrap(), PDF);
    reopened.remove("abc").unwrap();
    assert!(reopened.all().unwrap().is_empty());
    assert!(matches!(reopened.document("abc"), Err(Error::Missing)));
}

#[test]
fn failed_inserts_are_atomic_and_memory_stores_are_isolated() {
    let first = Store::open(":memory:").unwrap();
    let second = Store::open(":memory:").unwrap();
    let statement = sample();
    assert!(first.insert(&statement, b"changed").is_err());
    assert!(first.all().unwrap().is_empty());
    first.insert(&statement, PDF).unwrap();
    assert!(matches!(
        first.insert(&statement, PDF),
        Err(Error::Duplicate)
    ));
    assert!(second.all().unwrap().is_empty());
    assert_eq!(first.all().unwrap(), [statement]);
    let dir = tempfile::tempdir().unwrap();
    assert!(Store::open(dir.path()).is_err());
}

#[test]
fn monthly_views_agree_on_dates_transfers_and_currencies() {
    let sgd = sample();
    let mut usd = sgd.clone();
    usd.currency = "USD".into();
    usd.entries.clear();
    let statements = [sgd, usd];
    assert_eq!(months(&statements), ["2026-01", "2025-12"]);
    assert_eq!(currencies(&statements, "2026-01"), ["SGD", "USD"]);
    assert_eq!(currencies(&statements, "2025-12"), ["SGD"]);
    let grouped = MonthSummary::grouped(&statements);
    assert_eq!(grouped["2025-12"]["SGD"].outflow, 500);
    assert_eq!(grouped["2026-01"]["USD"].outflow, 0);
    let summary = MonthSummary::new(&statements, "2026-01", "SGD");
    assert_eq!(
        (summary.entries.len(), summary.inflow, summary.outflow),
        (3, 110043, 1231)
    );
    assert_eq!(summary.spending[&Category::Transport], 1231);
    assert_eq!(
        serde_json::to_value(&summary).unwrap(),
        serde_json::to_value(&grouped["2026-01"]["SGD"]).unwrap()
    );
}

#[test]
fn statement_review_tracks_corrections_across_dates_without_counting_transfers() {
    use Direction::*;
    let mut statement = sample();
    let flow = statement.cash_flow();
    assert_eq!((flow.inflow, flow.outflow), (110043, 1731));
    assert_eq!(flow.directions, [Outflow, Inflow, Outflow, Transfer]);

    statement.entries[0].cents = 0;
    statement.entries[1].category = Category::Transfer;
    statement.entries[2].cents = 1231; // corrected to a refund
    statement.entries[3].category = Category::Bills;
    let flow = statement.cash_flow();
    assert_eq!(flow.directions, [Unassigned, Transfer, Inflow, Outflow]);
    assert_eq!((flow.inflow, flow.outflow), (1231, 10000));
    assert_eq!(flow.transfers, 1);
    assert_eq!(flow.invalid_rows, [0]);
    assert_eq!(flow.rows_error, statement.validation_error());
    assert!(flow.details_error.is_none());

    statement.entries.remove(0);
    statement
        .entries
        .push(Entry::new("2026-01-06".into(), "Cafe".into(), -99));
    let flow = statement.cash_flow();
    let month = MonthSummary::new(&[statement.clone()], "2026-01", "SGD");
    assert_eq!((flow.inflow, flow.outflow), (month.inflow, month.outflow));
    assert_eq!(flow.outflow, 10099);
    statement.entries.clear();
    let empty = statement.cash_flow();
    assert_eq!((empty.inflow, empty.outflow), (0, 0));
    assert!(empty.directions.is_empty());
}

#[test]
fn duplicate_detection_ignores_order_not_multiplicity() {
    let mut original = sample();
    original
        .entries
        .push(Entry::new("2026-01-03".into(), "MRT".into(), -1231));
    let mut revised = original.clone();
    revised.entries.reverse();
    revised.entries[0].category = Category::Other;
    assert!(original.resembles(&revised));
    revised.start = "2026-01-01".into();
    assert!(original.resembles(&revised));
    revised.end = "2026-02-28".into();
    assert!(!original.resembles(&revised));
    revised.end.clone_from(&original.end);
    revised.entries[0].cents -= 1;
    assert!(!original.resembles(&revised));
}

#[test]
fn invalid_edits_do_not_replace_saved_data() {
    let store = Store::open(":memory:").unwrap();
    let original = sample();
    store.insert(&original, PDF).unwrap();
    let mut invalid = original.clone();
    invalid.entries[0].cents = i64::MIN;
    assert!(store.update(&invalid).is_err());
    invalid = original.clone();
    invalid.start = "2025-02-29".into();
    assert!(store.update(&invalid).is_err());
    assert_eq!(store.all().unwrap(), [original]);
}
