//! Conservative, line-oriented parsing for both extracted text and OCR.
use crate::{AccountKind, Category, Entry, ParseResult, Statement};
use chrono::{Datelike, NaiveDate};
use regex::{Match, Regex};
use std::sync::LazyLock;

mod currency;
mod month;
pub use currency::currency_options;
pub(crate) use month::MonthCue;
pub use month::{MonthHint, detect_month, detect_month_with_settings, month_bounds};

const MONTHS: [&str; 12] = [
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];
const MONTH: &str = r"(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|Jun(?:e)?|Jul(?:y)?|Aug(?:ust)?|Sep(?:t(?:ember)?)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)";
const CODES: &str = "SGD|USD|INR|GBP|EUR|AUD|HKD|MYR|CAD|NZD|CHF";

static DATES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        &r"(?ix)\b(?:
            [0-9]{4}[-/.][0-9]{1,2}[-/.][0-9]{1,2} |
            [0-9]{1,2}[-/.][0-9]{1,2}[-/.](?:[0-9]{4}|[0-9]{2}) |
            [0-9]{1,2}/[0-9]{1,2} |
            [0-9]{1,2}[-\x20]?MONTH(?:[-\x20,]+[0-9]{4})? |
            MONTH\x20+[0-9]{1,2}(?:[,\x20]+[0-9]{4})?
        )\b"
        .replace("MONTH", MONTH),
    )
    .expect("static date pattern")
});
static MONEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        &r"(?ix)(?:[+-]\s*|\(\s*)?
        (?:(?:\b(?:CODES)|[A-Z]?\$|[₹£€])\s*)?[+-]?
        (?:[0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)\.[0-9]{2}
        (?:\s*(?:CR\b|DR\b|\)|-))?"
            .replace("CODES", CODES),
    )
    .expect("static amount pattern")
});
static BANKS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
        "Bank of America",
        "Standard Chartered",
        "Citibank",
        "Bank of Singapore",
        "Maybank",
        "OCBC",
        "DBS",
        "POSB",
        "UOB",
        "HSBC",
        "Citi",
        "American Express",
        "Chase",
        "Wells Fargo",
        "Barclays",
        "Revolut",
        "HDFC",
        "ICICI",
        "SBI",
        "Axis Bank",
    ]
    .into_iter()
    .map(|name| {
        let pattern = Regex::new(&format!(r"(?i)\b{name}\b")).expect("static bank pattern");
        (name, pattern)
    })
    .collect()
});

fn date(token: &str, closing: Option<NaiveDate>, month_first: bool) -> Option<NaiveDate> {
    let upper = token.to_ascii_uppercase();
    let mut parts = upper
        .split(['-', '/', '.', ' ', ','])
        .filter(|s| !s.is_empty());
    let a = parts.next()?;
    let b = parts.next()?;
    let year = parts.next();
    let named_month = |s: &str| {
        MONTHS
            .iter()
            .position(|m| s.starts_with(m))
            .map(|i| i as u32 + 1)
    };
    let (year, month, day) = if a.len() == 4 {
        (a.parse().ok()?, b.parse().ok()?, year?.parse().ok()?)
    } else {
        let (month, day) = if let Some(month) = named_month(a) {
            (month, b.parse().ok()?)
        } else if let Some(month) = named_month(b) {
            (month, a.parse().ok()?)
        } else if month_first {
            (a.parse().ok()?, b.parse().ok()?)
        } else {
            (b.parse().ok()?, a.parse().ok()?)
        };
        let year = if let Some(s) = year {
            let y: i32 = s.parse().ok()?;
            if y < 100 { 2000 + y } else { y }
        } else {
            let end = closing?;
            end.year() - i32::from(month > end.month())
        };
        (year, month, day)
    };
    if !(1900..=2199).contains(&year) {
        return None;
    }
    NaiveDate::from_ymd_opt(year, month, day)
}

pub(crate) fn amounts(line: &str) -> impl Iterator<Item = Match<'_>> {
    // Check the boundaries outside the regex: never round a longer decimal
    // or extract an amount from the fractional part of another number.
    MONEY.find_iter(line).filter(move |m| {
        let bad_prefix = line[..m.start()].ends_with(|c: char| c == '.' || c.is_ascii_digit());
        let extra_digits = m.as_str().ends_with(|c: char| c.is_ascii_digit())
            && line[m.end()..].starts_with(|c: char| c.is_ascii_digit());
        !bad_prefix && !extra_digits
    })
}

pub(crate) fn magnitude(token: &str) -> Option<i64> {
    token
        .bytes()
        .filter(u8::is_ascii_digit)
        .try_fold(0i64, |n, b| {
            let next = n * 10 + i64::from(b - b'0');
            (next <= 99_999_999_999_999).then_some(next)
        })
}

fn rows(text: &str) -> Vec<String> {
    let mut rows = Vec::new();
    for raw in text
        .split(['\n', '\r', '\x0b', '\x0c', '\u{85}', '\u{2028}', '\u{2029}'])
        .filter(|s| !s.is_empty())
    {
        let line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut fields = amounts(&line).peekable();
        let mut start = 0;
        // Adjacent transaction and posting dates stay together. Only split
        // merged rows when an amount precedes the next date.
        for next in DATES.find_iter(&line).skip(1) {
            if fields.peek().is_some_and(|m| m.end() <= next.start()) {
                rows.push(line[start..next.start()].trim_end().to_owned());
                start = next.start();
                while fields.peek().is_some_and(|m| m.start() < start) {
                    fields.next();
                }
            }
        }
        rows.push(line[start..].to_owned());
    }
    rows
}

fn contains_any(text: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|phrase| text.contains(phrase))
}

fn period(header: &[String], month_first: bool) -> (Option<NaiveDate>, Option<NaiveDate>) {
    let mut end = None;
    for line in header {
        let mut dates = DATES
            .find_iter(line)
            .filter_map(|m| date(m.as_str(), None, month_first));
        let first = dates.next();
        if let (Some(start), Some(end), None) = (first, dates.next(), dates.next())
            && start <= end
            && amounts(line).next().is_none()
        {
            return (Some(start), Some(end));
        }
        if line.to_uppercase().contains("STATEMENT DATE") {
            end = first;
        }
    }
    (None, end)
}

fn account_kind(header: &str) -> AccountKind {
    if contains_any(
        header,
        &[
            "CREDIT CARD",
            "MINIMUM PAYMENT",
            "CARD STATEMENT",
            "CREDIT LIMIT",
        ],
    ) {
        AccountKind::Credit
    } else if contains_any(
        header,
        &[
            "SAVINGS",
            "CURRENT ACCOUNT",
            "CHECKING",
            "DEBIT CARD",
            "ACCOUNT STATEMENT",
            "STATEMENT OF ACCOUNT",
            "WITHDRAWAL",
        ],
    ) {
        AccountKind::Debit
    } else {
        AccountKind::Unknown
    }
}

struct Posting<'a> {
    detail: &'a str,
    value: i64,
    token: &'a str,
    balance: Option<i64>,
}

impl<'a> Posting<'a> {
    fn read(rest: &'a str, has_balance: bool) -> Option<Self> {
        let mut fields = amounts(rest);
        let field = fields.next()?;
        let detail = rest[..field.start()].trim();
        let value = magnitude(field.as_str())?;
        if detail.is_empty() || value == 0 {
            return None;
        }
        let balance = if has_balance {
            fields.last().and_then(|m| magnitude(m.as_str()))
        } else {
            None
        };
        Some(Self {
            detail,
            value,
            token: field.as_str(),
            balance,
        })
    }

    // A balance difference is evidence only when it matches the amount exactly.
    fn signed_amount(&self, previous_balance: Option<i64>) -> Option<i64> {
        let token = self.token.to_ascii_uppercase();
        if contains_any(&token, &["CR", "+"]) {
            return Some(self.value);
        }
        if contains_any(&token, &["DR", "-", "("]) {
            return Some(-self.value);
        }
        let change = self.balance? - previous_balance?;
        (change.abs() == self.value).then_some(change)
    }
}

const INCOMING: &[&str] = &[
    "SALARY",
    "PAYROLL",
    "REFUND",
    "DEPOSIT",
    "PAYMENT RECEIVED",
    "PAYMENT THANK YOU",
    "INTEREST CREDIT",
    "CREDIT TRANSFER",
];

// Reconstruct a minimal header instead of forwarding the address block. Only
// include candidate posting lines, never the filename or local identifiers.
fn masked_text(statement: &Statement, lines: &[String]) -> String {
    static PRIVATE_LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(account holder|cardholder|name|address|birth|nric|passport|iban|telephone|mobile no|social security|customer id|account (number|no))\b").unwrap()
    });
    static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\S+@\S+|(?:https?://|www\.)\S+|\b[a-z]{1,4}\d{5,}[a-z0-9]*\b|(?:\d{2,4}[ -]){2,}\d{2,4}\b|\d{4,}").unwrap()
    });
    let header = format!(
        "{} · {} · {} · {} to {}\n",
        statement.bank, statement.kind, statement.currency, statement.start, statement.end
    );
    let mut body = String::new();
    for line in lines {
        if PRIVATE_LINE.is_match(line) {
            continue;
        }
        // Protect actual dates and monetary amounts from numeric masking.
        let mut cursor = 0;
        let mut fields: Vec<_> = amounts(line).collect();
        // Exclude free-form headers containing dates (e.g. customer details).
        // Retain date-led lines for postings split across two lines.
        if fields.is_empty() && DATES.find(line).is_none_or(|m| m.start() != 0) {
            continue;
        }
        fields.extend(DATES.find_iter(line));
        fields.sort_by_key(|m| m.start());
        for field in fields {
            if field.start() < cursor {
                continue;
            }
            body.push_str(&IDENTIFIER.replace_all(&line[cursor..field.start()], "[masked]"));
            body.push_str(field.as_str());
            cursor = field.end();
        }
        body.push_str(&IDENTIFIER.replace_all(&line[cursor..], "[masked]"));
        body.push('\n');
        if header.len() + body.len() > crate::ai::MAX_BYTES {
            // Never send a silently truncated statement for extraction.
            return String::new();
        }
    }
    if body.is_empty() {
        return body;
    }
    header + &body
}

/// Returns a draft: even with a known period, inferred signs need review.
pub fn parse(text: &str, filename: &str, id: &str) -> ParseResult {
    parse_rows(text, filename, id, None, None)
}

/// Only called after a user confirms the filing month. Use that year when
/// interpreting yearless dates, but never move explicitly dated transactions.
pub fn parse_for_month(
    text: &str,
    filename: &str,
    id: &str,
    month: &str,
) -> crate::Result<ParseResult> {
    Ok(parse_rows(
        text,
        filename,
        id,
        Some(month::bounds(month)?),
        None,
    ))
}

/// Apply both confirmed choices before building the masked extraction input.
pub fn parse_for_import(
    text: &str,
    filename: &str,
    id: &str,
    month: &str,
    currency: &str,
) -> crate::Result<ParseResult> {
    Ok(parse_rows(
        text,
        filename,
        id,
        Some(month::bounds(month)?),
        Some(currency::confirmed(currency)?),
    ))
}

fn issuer(header: &str) -> (&'static str, bool) {
    let bank = BANKS
        .iter()
        .find(|(_, re)| re.is_match(header))
        .map_or("", |(name, _)| *name);
    let month_first =
        matches!(bank, "Bank of America" | "Chase" | "Wells Fargo") || header.contains("MM/DD");
    (bank, month_first)
}

fn parse_rows(
    text: &str,
    filename: &str,
    id: &str,
    confirmed: Option<(NaiveDate, NaiveDate)>,
    currency: Option<&str>,
) -> ParseResult {
    let lines = rows(text);
    // Don't mistake a payee or a card payment for the issuing bank or account type.
    let count = lines
        .iter()
        .take(25)
        .take_while(|line| {
            DATES.find(line).is_none_or(|m| m.start() != 0) || amounts(line).next().is_none()
        })
        .count();
    let header = lines[..count].join("\n").to_uppercase();
    let (bank, month_first) = issuer(&header);
    let kind = account_kind(&header);
    let (start, end) = match (period(&lines[..count], month_first), confirmed) {
        // Preserve real cross-month billing periods when they agree with the selection.
        ((Some(from), Some(to)), Some((first, last))) if (first..=last).contains(&to) => {
            (Some(from), Some(to))
        }
        (_, Some((first, last))) => (Some(first), Some(last)),
        (detected, None) => detected,
    };
    let has_balance = header.contains("BALANCE");
    let mut previous_balance = None;
    let mut entries = Vec::new();
    let mut skipped = 0usize;
    let mut inferred = 0usize;
    for line in &lines {
        let upper = line.to_uppercase();
        if contains_any(
            &upper,
            &["OPENING BALANCE", "BALANCE BROUGHT FORWARD", "BALANCE B/F"],
        ) {
            if let Some(last) = amounts(line).last() {
                previous_balance = magnitude(last.as_str());
            }
            continue;
        }
        let Some(first) = DATES.find(line).filter(|m| m.start() == 0) else {
            continue;
        };
        let has_amount = amounts(line).next().is_some();
        if (!has_amount && DATES.find_iter(line).count() == 2)
            || contains_any(
                &upper,
                &[
                    "CLOSING BALANCE",
                    "BALANCE C/F",
                    "PREVIOUS BALANCE",
                    "TOTAL DUE",
                ],
            )
        {
            continue;
        }
        let Some(day) = date(first.as_str(), end, month_first) else {
            skipped += usize::from(has_amount);
            continue;
        };
        let mut rest = line[first.end()..].trim();
        if let Some(next) = DATES.find(rest)
            && next.start() == 0
            && date(next.as_str(), end, month_first).is_some()
        {
            rest = rest[next.end()..].trim();
        }
        let Some(posting) = Posting::read(rest, has_balance) else {
            skipped += usize::from(has_amount || !rest.is_empty());
            previous_balance = None;
            continue;
        };
        let description = posting.detail.to_uppercase();
        let signed = posting.signed_amount(previous_balance).unwrap_or_else(|| {
            inferred += 1;
            if contains_any(&description, INCOMING) {
                posting.value
            } else {
                -posting.value
            }
        });
        previous_balance = posting.balance;
        let mut entry = Entry::new(day.to_string(), posting.detail.to_owned(), signed);
        if kind == AccountKind::Credit && description.contains("PAYMENT RECEIVED") {
            entry.category = Category::Transfer;
        }
        entries.push(entry);
    }
    let mut warnings = Vec::new();
    if start.is_none() || end.is_none() {
        warnings.push("Confirm the statement period.".to_owned());
    }
    match inferred {
        0 => (),
        1 => warnings.push("Check the sign of one unsigned amount.".to_owned()),
        n => warnings.push(format!("Check the signs of {n} unsigned amounts.")),
    }
    match skipped {
        0 => (),
        1 => warnings.push("One possible row could not be read.".to_owned()),
        n => warnings.push(format!("{n} possible rows could not be read.")),
    }
    if entries.is_empty() {
        warnings.push("No transactions detected. Add rows or save the PDF only.".to_owned());
    }
    let statement = Statement {
        id: id.to_owned(),
        filename: filename.to_owned(),
        bank: bank.to_owned(),
        kind,
        currency: currency
            .or_else(|| currency::detect(&header, bank))
            .unwrap_or_default()
            .to_owned(),
        start: start
            .map(|d| d.to_string())
            .or_else(|| entries.iter().map(|e| &e.date).min().cloned())
            .or_else(|| end.map(|d| d.to_string()))
            .unwrap_or_default(),
        end: end
            .map(|d| d.to_string())
            .or_else(|| entries.iter().map(|e| &e.date).max().cloned())
            .unwrap_or_default(),
        entries,
    };
    ParseResult {
        masked_text: masked_text(&statement, &lines),
        statement,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(text: &str) -> ParseResult {
        parse(text, "April's savings.pdf", "one")
    }

    fn cents(statement: &Statement) -> Vec<i64> {
        statement.entries.iter().map(|e| e.cents).collect()
    }

    #[test]
    fn cross_year_balances_and_card_payee() {
        let result = draft(
            "DBS Savings Account Statement SGD
            Period: 01/12/2025 to 31/01/2026
            Date Description Amount Balance
            Opening balance 120.00
            31 Dec Cafe 5.00 115.00
            01 Jan Salary 1,100.43 1,215.43
            03 Jan MRT 12.31 DR 1,203.12
            04 Jan Citibank Credit Card Payment -100.00 1,103.12
            31 Jan Closing balance 1,103.12",
        );
        assert!(result.warnings.is_empty());
        let s = result.statement;
        assert_eq!(s.id, "one");
        assert_eq!(s.filename, "April's savings.pdf");
        assert_eq!(s.bank, "DBS");
        assert_eq!(s.kind, AccountKind::Debit);
        assert_eq!(s.currency, "SGD");
        assert_eq!(s.start, "2025-12-01");
        assert_eq!(s.end, "2026-01-31");
        assert_eq!(cents(&s), [-500, 110043, -1231, -10000]);
        assert_eq!(s.entries[0].date, "2025-12-31");
        assert_eq!(s.entries[1].date, "2026-01-01");
        assert_eq!(s.entries[0].category, Category::Dining);
        assert_eq!(s.entries[1].category, Category::Income);
        assert_eq!(s.entries[2].category, Category::Transport);
        assert_eq!(s.entries[3].category, Category::Transfer);
    }

    #[test]
    fn card_signs_and_posting_dates() {
        let result = draft(
            "OCBC Credit Card Statement S$
            Statement Date 30 April 2026
            03 APR 02 APR Amazon 32.15
            04 APR Refund 12.15 CR
            05/04/2026 Cafe ($4.50)
            2026-04-06 NETFLIX -SGD 15.50
            31/04/2026 invalid 12.00",
        );
        let s = result.statement;
        assert_eq!(s.kind, AccountKind::Credit);
        assert_eq!(s.currency, "SGD");
        assert_eq!(s.start, "2026-04-03");
        assert_eq!(s.end, "2026-04-30");
        assert_eq!(cents(&s), [-3215, 1215, -450, -1550]);
        assert_eq!(s.entries[0].detail, "Amazon");
        assert_eq!(s.entries[0].category, Category::Shopping);
        assert_eq!(s.entries[3].category, Category::Subscriptions);
        assert_eq!(
            result.warnings,
            [
                "Confirm the statement period.",
                "Check the sign of one unsigned amount.",
                "One possible row could not be read.",
            ]
        );
    }

    #[test]
    fn merged_rows_keep_dual_dates_and_cross_month_order() {
        let result = draft(
            "DBS Savings Account Statement SGD Period: 01/01/2026 to 28/02/2026
            31/01/2026 Salary +1500.00   01/02/2026 02/02/2026 Cafe -25.10 03 Feb MRT 3.00-",
        );
        assert!(result.warnings.is_empty());
        let s = result.statement;
        assert_eq!(cents(&s), [150000, -2510, -300]);
        assert_eq!(s.entries[0].date, "2026-01-31");
        assert_eq!(s.entries[1].date, "2026-02-01");
        assert_eq!(s.entries[1].detail, "Cafe");
        assert_eq!(s.entries[2].date, "2026-02-03");
    }

    #[test]
    fn ambiguous_dates_default_to_day_first_except_for_us_headers() {
        let result = draft("01/04/26 Unclassified +1.00");
        let s = result.statement;
        assert_eq!(s.kind, AccountKind::Unknown);
        assert_eq!(s.entries[0].category, Category::Other);
        assert_eq!(s.start, "2026-04-01");
        assert_eq!(s.end, s.start);
        assert_eq!(result.warnings, ["Confirm the statement period."]);
        for header in [
            "Chase Checking USD",
            "MM/DD",
            "Wells Fargo",
            "Bank of America",
        ] {
            let s = draft(&format!("{header}\n01/04/26 Unclassified +1.00")).statement;
            assert_eq!(s.start, "2026-01-04");
        }
    }

    #[test]
    fn card_repayment_is_a_transfer() {
        let result = draft(
            "OCBC Credit Card Statement SGD
            01/04/2026 - 30/04/2026
            02 Apr Payment Received 110.00 CR",
        );
        assert!(result.warnings.is_empty());
        assert_eq!(cents(&result.statement), [11000]);
        assert_eq!(result.statement.entries[0].category, Category::Transfer);
    }

    #[test]
    fn explicit_sign_then_balance_change_then_description() {
        let result = draft(
            "HDFC Current Account ₹ Balance
            February 1, 2024 to February 29, 2024
            Balance B/F 15.00
            25 Feb Refund 2.00 13.00
            26 Feb Shop 1.00 14.00
            27 Feb Payroll 2.00 DR 16.00
            28 Feb Deposit 2.00 23.00
            29 Feb Café 3.00 15.00",
        );
        assert_eq!(result.statement.currency, "INR");
        assert_eq!(cents(&result.statement), [-200, 100, -200, 200, -300]);
        assert_eq!(result.warnings, ["Check the signs of 2 unsigned amounts."]);
    }

    #[test]
    fn malformed_rows_and_out_of_range_amounts_are_skipped() {
        let result = draft(
            "No rows\u{2028}29/02/2026 Invalid date +10.00
            01/01/2026 Missing amount
            02/01/2026 +2.00
            03/01/2026 Zero 0.00
            04/01/2026 Excess precision 1.234
            05/01/2026 Huge 999999999999999999999999999999999999.00
            06/01/2026 Too much 1,000,000,000,000.00
            07/01 Missing year 1.00",
        );
        assert!(result.statement.entries.is_empty());
        assert_eq!(
            result.warnings,
            [
                "Confirm the statement period.",
                "8 possible rows could not be read.",
                "No transactions detected. Add rows or save the PDF only.",
            ]
        );
        assert_eq!(draft("").warnings.len(), 2);
        let s = draft("2024-02-29 🧾\tCafé +€999,999,999,999.99").statement;
        assert_eq!(cents(&s), [99_999_999_999_999]);
        assert_eq!(s.entries[0].detail, "🧾 Café");
    }
}
