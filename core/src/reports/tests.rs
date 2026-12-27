use super::*;
use crate::worth::Change;

const PDF: &[u8] = b"%PDF-1.7 sample";
const ENDOWUS: &str = "Endowus\nStatement period 1 Dec 2024 to 31 Dec 2024\n\
    Statement created on 7 Jan 2025\nInvestment ending balance SGD 5,500.58\n\
    Fund name   Funding source   Units   Latest NAV   Latest value (units x NAV)\n\
    Amundi World Index   CPF-OA  320.217  10.338   S$3,310.22\n\
    Income Fund   SRS  100.23  18.771  1,881.21\n\
    Cash Smart   Cash  309.15\n\
    Total holdings 5,500.58\nTransactions\n01 Dec 2024 Deposit SGD 1,000.00\n\
    Amundi World Index CPF SGD 2,000.00";

fn sample() -> Report {
    parse(Kind::Endowus, ENDOWUS, "endowus.pdf", PDF).unwrap()
}

#[test]
fn ordered_month_tracking_grace_period_and_year_boundary() {
    let january = NaiveDate::from_ymd_opt(2026, 1, 14).unwrap();
    let early = Reports::tracking(january, vec!["2025-10".into()]);
    assert_eq!(early.current, "2026-01");
    assert_eq!(early.expected, "2025-12");
    assert!(early.status.contains("mid-month"));
    assert_eq!(early.missing, ["2025-11"]);
    let late = Reports::tracking(january.succ_opt().unwrap(), vec!["2025-10".into()]);
    assert_eq!(late.missing, ["2025-12", "2025-11"]);
    assert!(late.status.contains("Upload"));
    let gaps = Reports::tracking(january, vec!["2025-12".into(), "2025-09".into()]);
    assert_eq!(gaps.missing, ["2025-11", "2025-10"]);
    assert_eq!(gaps.status, "December 2025 uploaded");
    assert!(Reports::tracking(january, vec![]).missing.is_empty());
}

#[test]
fn selects_endowus_closing_values_not_summaries_or_flows() {
    let report = sample();
    assert_eq!(report.month, "2024-12");
    assert_eq!(report.rows.len(), 3);
    assert_eq!(report.rows[0].name, "Amundi World Index");
    assert_eq!(report.rows[0].funding, "CPF");
    assert_eq!(report.rows[1].funding, "SRS");
    assert_eq!(report.rows[2].funding, "Cash");
    assert_eq!(report.rows[2].name, "Cash Smart");
    assert_eq!(report.total, 550058);
    let foreign = parse(
        Kind::Endowus,
        "Fund name · Latest value\nExample Fund USD 1,000.00",
        "Jan_2025.pdf",
        PDF,
    )
    .unwrap();
    assert!(foreign.rows.is_empty());
    assert!(!foreign.warning.is_empty());
}

#[test]
fn goals_and_funds_are_not_counted_together() {
    let text = "Endowus\nStatement for June 2025\nGoal name: Retirement\n\
                Funding source: CPF\nInvestment ending balance 2,000.00";
    let goal = parse(Kind::Endowus, text, "portfolio.pdf", PDF).unwrap();
    assert_eq!(goal.rows[0].name, "Retirement");
    assert_eq!(goal.rows[0].funding, "CPF");
    let details = format!(
        "{text}\nFund Name Latest value\nWorld Equity SGD 1,500.00\n\
                            Bonds 500.00\nCash ending balance 10.00"
    );
    let report = parse(Kind::Endowus, &details, "portfolio.pdf", PDF).unwrap();
    assert_eq!(report.rows.len(), 3);
    assert_eq!(report.total, 201000);
    assert_eq!(report.rows[0].name, "World Equity");
    assert_eq!(report.rows[2].name, "Cash balance");
}

#[test]
fn cpf_labeled_and_column_balances_not_contributions() {
    for text in [
        "Ordinary Account (OA) S$12,345.67\nSpecial Account 0.00\nMediSave Account\n$1,234.56",
        "OA   SA    MA\n$12,345.67  0.00  1,234.56\nTransaction history\nOrdinary Account 900.00",
        "MediSave Account   Ordinary Account   Special Account\n1,234.56   12,345.67   0.00",
    ] {
        let report = parse(Kind::Cpf, text, "2025-03.pdf", PDF).unwrap();
        assert_eq!(report.rows[0].amount, "12345.67");
        assert_eq!(report.rows[1].amount, "0.00");
        assert_eq!(report.rows[2].amount, "1234.56");
        assert_eq!(report.total, 1358023);
    }
    let partial = parse(
        Kind::Cpf,
        "CPF contribution\nOrdinary Account 10.00",
        "test.pdf",
        PDF,
    )
    .unwrap();
    assert!(partial.checked_total().is_err());
}

#[test]
fn later_month_wins_even_after_backfill_and_replacing_or_deleting_one_is_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ledger.sqlite");
    let store = Store::open(&path).unwrap();
    let mut report = sample();
    report.total = 1;
    report.value = Some(1);
    assert_eq!(store.save_report(&report, PDF).unwrap().total, 550058);
    report.month = "2024-10".into();
    assert!(store.save_report(&report, PDF).is_err());
    let older = b"%PDF-1.7 earlier";
    report.digest = digest(older);
    report.rows[0].included = false;
    let state = store.save_report(&report, older).unwrap();
    assert_eq!(state.reports.months, ["2024-12", "2024-10"]);
    assert!(state.reports.missing.contains(&"2024-11".into()));
    assert_eq!(state.total, 550058);
    drop(store);
    let store = Store::open(&path).unwrap();
    assert!(store.all().unwrap().is_empty());
    assert_eq!(store.report_pdf(Kind::Endowus, "2024-12").unwrap(), PDF);
    assert_eq!(
        store.report(Kind::Endowus, "2024-10").unwrap().total,
        219036
    );
    let mut revised = sample();
    revised.rows[0].amount = "-200.00".into();
    assert!(store.save_report(&revised, PDF).is_err());
    revised.rows[0].amount = "100.00".into();
    assert!(store.save_report(&revised, older).is_err());
    assert_eq!(store.worth().unwrap().total, 550058);
    assert_eq!(store.save_report(&revised, PDF).unwrap().total, 229036);
    assert_eq!(
        store.remove_report(Kind::Endowus, "2024-12").unwrap().total,
        219036
    );
    assert!(store.report_pdf(Kind::Endowus, "2024-12").is_err());
}

#[test]
fn cpf_is_one_snapshot_separate_from_investments_and_requires_fx() {
    let store = Store::open(":memory:").unwrap();
    store.save_report(&sample(), PDF).unwrap();
    let mut cpf = Report::cpf("2025-01");
    assert!(store.save_report(&cpf, &[]).is_err());
    for row in &mut cpf.rows {
        row.amount = "100".into();
    }
    let state = store.save_report(&cpf, &[]).unwrap();
    assert_eq!((state.broker_total, state.total), (550058, 580058));
    cpf.month = "2025-02".into();
    cpf.rows[1].amount = "0".into();
    assert_eq!(store.save_report(&cpf, &[]).unwrap().total, 570058);
    assert!(store.report(Kind::Cpf, "2025-01").is_err());
    let partial = store.change_worth(Change::Base("USD".into())).unwrap();
    assert_eq!(partial.total, 0);
    assert!(partial.reports.cpf.as_ref().unwrap().value.is_none());
    let fx = store
        .change_worth(Change::Rate {
            currency: "SGD".into(),
            rate: "0.75".into(),
        })
        .unwrap();
    assert_eq!(fx.total, 427544);
    assert_eq!(fx.reports.cpf.unwrap().value, Some(15000));
    assert_eq!(
        store.remove_report(Kind::Cpf, "2025-02").unwrap().total,
        412544
    );
}
