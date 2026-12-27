//! Conservative SGD-only suggestions for human review, not transaction parsing.
use super::{Balance, Kind, Report};
use crate::{Error, Result, detect_month, digest, parse_cents};
use regex::Regex;
use std::sync::LazyLock;

static MONEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:SGD\s*|S?\$\s*)?([0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)\.[0-9]{2}\b").unwrap()
});
static OTHER_CURRENCY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:USD|HKD|EUR|GBP|AUD|JPY|MYR|US\$|HK\$)|[€£¥]").unwrap());

fn amounts(line: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    MONEY.find_iter(line).filter_map(|m| {
        let before = line[..m.start()].trim_end();
        if before.ends_with(['-', '−', '('])
            || line[..m.start()].ends_with(['.', ','])
            || line[m.end()..]
                .trim_start()
                .starts_with(['%', ')', '-', '−'])
        {
            return None;
        }
        let amount: String = m
            .as_str()
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        parse_cents(&amount).map(|_| (m.start(), amount))
    })
}

fn cpf(lines: &[&str], rows: &mut [Balance]) {
    static ACCOUNT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(ordinary account|special account|medisave account|OA|SA|MA)\b").unwrap()
    });
    let mut pending = Vec::new();
    for line in lines {
        let upper = line.to_ascii_uppercase();
        if upper.contains("TRANSACTION HISTORY") || upper.contains("CONTRIBUTION HISTORY") {
            break;
        }
        if OTHER_CURRENCY.is_match(line)
            || upper.contains("CONTRIBUTION")
            || upper.contains("INTEREST")
            || upper.contains("RETIREMENT ACCOUNT")
            || upper.contains("WITHDRAWAL")
        {
            pending.clear();
            continue;
        }
        let mut labels = Vec::new();
        for m in ACCOUNT.find_iter(&upper) {
            let index = match m.as_str().as_bytes()[0] {
                b'O' => 0,
                b'S' => 1,
                _ => 2,
            };
            if !labels.contains(&index) {
                labels.push(index);
            }
        }
        let values: Vec<_> = amounts(line).map(|(_, v)| v).collect();
        if !labels.is_empty() {
            pending = labels;
        }
        // Allow a single labeled balance, or the three account headings over
        // a row of values. Don't guess at unrelated columns or mixed totals.
        if !pending.is_empty() && pending.len() == values.len() {
            for (index, amount) in pending.drain(..).zip(values) {
                if rows[index].amount.is_empty() {
                    rows[index].amount = amount;
                }
            }
        } else if !values.is_empty() || ACCOUNT.find(&upper).is_none() {
            pending.clear();
        }
        if rows.iter().all(|r| !r.amount.is_empty()) {
            break;
        }
    }
}

fn endowus(lines: &[&str]) -> Vec<Balance> {
    static SOURCE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(CPF(?:[- ]?OA|[- ]?SA|IS)?|SRS|CASH)\b").unwrap());
    static VALUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)\b(?:latest value|market value|current value|investment value|closing value|ending balance)\b"
    ).unwrap()
    });
    let mut funds = Vec::new();
    let mut goals = Vec::new();
    let mut cash = None;
    let mut in_table = false;
    let mut fund_table = false;
    let mut source = "Other";
    let mut goal = None;
    let mut transactions = false;
    for line in lines {
        let upper = line.to_ascii_uppercase();
        if [
            "TRANSACTIONS",
            "TRANSACTION HISTORY",
            "TRADE DATE",
            "REDEMPTIONS",
            "DISTRIBUTIONS",
            "FEE PAID",
            "ASSET ALLOCATION",
        ]
        .iter()
        .any(|word| upper.contains(word))
        {
            in_table = false;
            fund_table = false;
            goal = None;
            source = "Other";
            transactions = true;
            continue;
        }
        if OTHER_CURRENCY.is_match(line)
            || upper.starts_with("TOTAL")
            || upper.starts_with("SUBTOTAL")
            || upper.contains("STARTING BALANCE")
            || upper.contains("GAIN/LOSS")
            || upper.contains("ALL INVESTMENT GOALS")
        {
            continue;
        }
        // A product can itself have "Cash" in its name. The funding
        // column follows the name, so prefer the last funding marker.
        let funding_marker = SOURCE.find_iter(&upper).last();
        let funding = funding_marker.map(|m| match m.as_str() {
            "SRS" => "SRS",
            "CASH" => "Cash",
            _ => "CPF",
        });
        let Some((offset, amount)) = amounts(line).last() else {
            if (upper.contains("FUND NAME")
                || upper.contains("GOAL NAME")
                || upper.contains("HOLDINGS")
                || upper.contains("INVESTMENTS"))
                && !upper.contains(':')
            {
                in_table = true;
                transactions = false;
                fund_table = upper.contains("FUND NAME") || upper.contains("HOLDINGS");
            }
            if upper.starts_with("FUNDING SOURCE")
                || upper.starts_with("CPF")
                || upper.starts_with("CASH")
                || upper.starts_with("SRS")
            {
                source = funding.unwrap_or("Other");
            }
            if upper.starts_with("GOAL NAME:") || upper.starts_with("INVESTMENT GOAL:") {
                goal = line.split_once(':').map(|(_, s)| s.trim());
                transactions = false;
                in_table = false;
                fund_table = false;
                source = "Other";
            }
            continue;
        };
        let prefix = &line[..offset];
        let label = VALUE.find(prefix);
        if transactions || (!in_table && label.is_none() && funding.is_none()) {
            continue;
        }
        if upper.starts_with(|c: char| c.is_ascii_digit())
            || [
                "DEPOSIT",
                "WITHDRAWAL",
                "CONTRIBUTION",
                "TRANSFER",
                "PURCHASE",
                "DIVIDEND",
                "REBALANCING",
                "NET INVESTMENT",
            ]
            .iter()
            .any(|word| upper.contains(word))
        {
            continue;
        }
        // Strip units and NAV columns from a fund table. A summary figure
        // without a named goal is never an additional holding.
        let mut name = label.map_or(prefix, |m| &prefix[..m.start()]).to_owned();
        if let Some(marker) = funding_marker
            && marker.end() <= name.len()
            && !(marker.start() == 0 && upper.starts_with("CASH SMART"))
        {
            name.replace_range(marker.range(), "");
        }
        let name = name
            .split_whitespace()
            .take_while(|word| {
                word.replace(',', "")
                    .trim_end_matches('%')
                    .parse::<f64>()
                    .is_err()
            })
            .collect::<Vec<_>>()
            .join(" ");
        let name = name
            .trim_end_matches("SGD")
            .trim_matches([' ', ':', '-', '|', '(', ')', '·']);
        let source = funding.unwrap_or(source);
        let cash_balance =
            upper.contains("CASH ENDING BALANCE") || upper.starts_with("CASH BALANCE");
        let name = if cash_balance {
            "Cash balance"
        } else if name.is_empty() || name.eq_ignore_ascii_case("investment") {
            match goal {
                Some(name) => name,
                _ => continue,
            }
        } else {
            name
        };
        if name.chars().count() > 160 || name.to_ascii_uppercase().contains("TOTAL") {
            continue;
        }
        let balance = Balance {
            name: name.into(),
            funding: source.into(),
            amount,
            included: true,
        };
        if cash_balance {
            cash = Some(balance);
        } else if fund_table && label.is_none() {
            funds.push(balance);
        } else {
            goals.push(balance);
        }
        if funds.len() + goals.len() >= 500 {
            break;
        }
    }
    // A report can list both the goal summary and its underlying funds.
    // Never add two different levels of that hierarchy together.
    let mut rows = if funds.is_empty() { goals } else { funds };
    if rows.len() < 500 {
        rows.extend(cash);
    }
    rows
}

pub fn parse(kind: Kind, text: &str, filename: &str, pdf: &[u8]) -> Result<Report> {
    if !pdf.starts_with(b"%PDF-") || pdf.len() > 100_000_000 {
        return Err(Error::Invalid("Choose a valid PDF up to 100 MB."));
    }
    let month = detect_month(text, filename, false).month;
    let lines: Vec<_> = text
        .split(['\n', '\r', '\x0c', '\u{2028}', '\u{2029}'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() < 4096)
        .take(50_000)
        .collect();
    let mut report = match kind {
        Kind::Cpf => {
            let mut draft = Report::cpf(&month);
            cpf(&lines, &mut draft.rows);
            draft
        }
        Kind::Endowus => Report {
            kind,
            month,
            rows: endowus(&lines),
            ..Report::default()
        },
    };
    report.filename = filename.into();
    report.digest = digest(pdf);
    report.warning = match report.checked_total() {
        Err(_) => "Some balances could not be read. Enter them from the PDF in SGD.",
        Ok(total) => {
            report.total = total;
            match kind {
                Kind::Cpf => {
                    "Check all three account balances against your statement before saving."
                }
                Kind::Endowus => {
                    "Check the SGD closing values. Exclude duplicates and subtotals before saving."
                }
            }
        }
    }
    .into();
    Ok(report)
}
