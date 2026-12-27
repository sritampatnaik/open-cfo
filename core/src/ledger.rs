use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use uuid::Uuid;

// Display names are part of the original Mac ledger's on-disk JSON format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountKind {
    #[serde(rename = "Unconfirmed")]
    Unknown,
    #[serde(rename = "Bank / debit")]
    Debit,
    #[serde(rename = "Credit card")]
    Credit,
}

impl AccountKind {
    pub const ALL: [Self; 3] = [Self::Unknown, Self::Debit, Self::Credit];
}

impl fmt::Display for AccountKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unknown => "Unconfirmed",
            Self::Debit => "Bank / debit",
            Self::Credit => "Credit card",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Category {
    Dining,
    Groceries,
    Shopping,
    Transport,
    Travel,
    Housing,
    Bills,
    Subscriptions,
    Health,
    Entertainment,
    Income,
    Transfer,
    Other,
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl Category {
    pub const ALL: [Self; 13] = [
        Self::Dining,
        Self::Groceries,
        Self::Shopping,
        Self::Transport,
        Self::Travel,
        Self::Housing,
        Self::Bills,
        Self::Subscriptions,
        Self::Health,
        Self::Entertainment,
        Self::Income,
        Self::Transfer,
        Self::Other,
    ];

    pub fn suggest(description: &str) -> Self {
        use Category::*;
        const RULES: &[(Category, &[&str])] = &[
            (Income, &["salary", "payroll", "dividend", "interest paid"]),
            (
                Transfer,
                &[
                    "own account transfer",
                    "internal transfer",
                    "card payment",
                    "payment thank you",
                    "cc payment",
                ],
            ),
            (
                Groceries,
                &[
                    "groceries",
                    "grocery",
                    "supermarket",
                    "fairprice",
                    "ntuc",
                    "cold storage",
                    "sheng siong",
                ],
            ),
            (
                Dining,
                &[
                    "restaurant",
                    "cafe",
                    "coffee",
                    "grabfood",
                    "foodpanda",
                    "deliveroo",
                    "starbucks",
                    "mcdonalds",
                    "pizza",
                ],
            ),
            (
                Transport,
                &[
                    "grab", "gojek", "uber", "mrt", "simplygo", "bus", "taxi", "petrol", "parking",
                ],
            ),
            (
                Shopping,
                &[
                    "amazon", "amzn", "shopee", "lazada", "ikea", "uniqlo", "mall", "shopping",
                ],
            ),
            (Travel, &["hotel", "airlines", "airbnb", "flight", "agoda"]),
            (Housing, &["rent", "mortgage"]),
            (
                Bills,
                &[
                    "electricity",
                    "utilities",
                    "singtel",
                    "starhub",
                    "insurance",
                    "internet",
                ],
            ),
            (
                Subscriptions,
                &["netflix", "spotify", "subscription", "icloud", "openai"],
            ),
            (
                Health,
                &["clinic", "pharmacy", "hospital", "dental", "medical"],
            ),
            (Entertainment, &["cinema", "movies", "concert", "theatre"]),
        ];
        let mut text = String::from(" ");
        for word in description
            .split(|c: char| !c.is_alphanumeric())
            .filter(|v| !v.is_empty())
        {
            text.push_str(&word.to_lowercase());
            text.push(' ');
        }
        RULES
            .iter()
            .find(|(_, words)| words.iter().any(|w| text.contains(&format!(" {w} "))))
            .map_or(Other, |(category, _)| *category)
    }
}

pub fn valid_date(value: &str) -> bool {
    value.len() == 10
        && NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .is_ok_and(|day| (1900..=2199).contains(&day.year()) && day.to_string() == value)
}

/// Parse an edited amount without floating point rounding. Zero is a valid
/// intermediate value but `Entry::valid` rejects it when saving a posting.
pub fn parse_cents(text: &str) -> Option<i64> {
    let text = text.trim();
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if !(1..=12).contains(&whole.len())
        || fraction.len() > 2
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let pennies = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i64>().ok()? * 10,
        _ => fraction.parse::<i64>().ok()?,
    };
    let amount = whole.parse::<i64>().ok()? * 100 + pennies;
    Some(if text.starts_with('-') {
        -amount
    } else {
        amount
    })
}

#[test]
fn edited_amounts_use_exact_cents_and_reject_partial_or_oversized_values() {
    assert_eq!(parse_cents("-999999999999.99"), Some(-99_999_999_999_999));
    assert_eq!(parse_cents("+12.3"), Some(1230));
    assert_eq!(parse_cents(" 1. "), Some(100));
    for invalid in [
        "",
        "-",
        "--1",
        "1.2.",
        "1.234",
        "1000000000000",
        "1e3",
        "1.-1",
    ] {
        assert_eq!(parse_cents(invalid), None);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: Uuid,
    pub date: String,
    pub detail: String,
    pub cents: i64,
    pub category: Category,
}

impl Entry {
    pub fn new(date: String, detail: String, cents: i64) -> Self {
        Self {
            id: Uuid::new_v4(),
            date,
            category: Category::suggest(&detail),
            detail,
            cents,
        }
    }

    pub fn valid(&self) -> bool {
        valid_date(&self.date)
            && !self.detail.trim().is_empty()
            && (1..=99_999_999_999_999).contains(&self.cents.unsigned_abs())
    }

    pub fn month(&self) -> &str {
        self.date.get(..7).unwrap_or_default()
    }

    // The editor can contain zero while a signed amount is being typed.
    pub(crate) fn add_cash_flow(&self, inflow: &mut i128, outflow: &mut i128) -> Direction {
        if self.category == Category::Transfer {
            return Direction::Transfer;
        }
        match self.cents.cmp(&0) {
            std::cmp::Ordering::Greater => {
                *inflow += i128::from(self.cents);
                Direction::Inflow
            }
            std::cmp::Ordering::Less => {
                *outflow -= i128::from(self.cents);
                Direction::Outflow
            }
            std::cmp::Ordering::Equal => Direction::Unassigned,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Inflow,
    Outflow,
    Transfer,
    Unassigned,
}

/// A single statement's full activity, in cents, in original row order.
/// Unlike the dashboard this includes postings outside the filing month.
#[derive(Debug, Serialize)]
pub struct StatementFlow {
    pub inflow: i128,
    pub outflow: i128,
    pub directions: Vec<Direction>,
    pub transfers: usize,
    pub invalid_rows: Vec<usize>,
    pub details_error: Option<&'static str>,
    pub rows_error: Option<&'static str>,
}

const INVALID_ROWS: &str = "Check transaction dates, descriptions and amounts.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statement {
    pub id: String,
    pub filename: String,
    pub bank: String,
    pub kind: AccountKind,
    pub currency: String,
    pub start: String,
    pub end: String,
    pub entries: Vec<Entry>,
}

impl Statement {
    pub fn cash_flow(&self) -> StatementFlow {
        let (mut inflow, mut outflow) = (0, 0);
        let mut transfers = 0;
        let mut directions = Vec::with_capacity(self.entries.len());
        let mut invalid_rows = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let direction = entry.add_cash_flow(&mut inflow, &mut outflow);
            transfers += usize::from(direction == Direction::Transfer);
            directions.push(direction);
            if !entry.valid() {
                invalid_rows.push(index);
            }
        }
        StatementFlow {
            inflow,
            outflow,
            directions,
            transfers,
            details_error: self.details_error(),
            rows_error: (!invalid_rows.is_empty()).then_some(INVALID_ROWS),
            invalid_rows,
        }
    }

    pub fn month(&self) -> &str {
        self.end.get(..7).unwrap_or_default()
    }

    pub fn validation_error(&self) -> Option<&'static str> {
        self.details_error().or_else(|| {
            self.entries
                .iter()
                .any(|entry| !entry.valid())
                .then_some(INVALID_ROWS)
        })
    }

    fn details_error(&self) -> Option<&'static str> {
        if self.bank.trim().is_empty() {
            return Some("Enter the bank name.");
        }
        if self.kind == AccountKind::Unknown {
            return Some("Choose a bank account or credit card.");
        }
        if iso_currency::Currency::from_code(&self.currency).is_none() {
            return Some("Enter a currency code, e.g. SGD.");
        }
        if !valid_date(&self.start) || !valid_date(&self.end) || self.start > self.end {
            return Some("Choose a valid statement month.");
        }
        None
    }

    pub fn resembles(&self, other: &Self) -> bool {
        // Preserve repeated postings but ignore ordering, UUIDs and local corrections to categories.
        fn postings(statement: &Statement) -> Vec<(&str, String, i64)> {
            let mut items: Vec<_> = statement
                .entries
                .iter()
                .map(|e| (e.date.as_str(), e.detail.to_lowercase(), e.cents))
                .collect();
            items.sort_unstable();
            items
        }
        !self.entries.is_empty()
            && self.entries.len() == other.entries.len()
            && self.bank.to_lowercase() == other.bank.to_lowercase()
            && self.kind == other.kind
            && self.currency == other.currency
            // Older imports can have precise billing periods, while month-only
            // imports use calendar bounds. Compare their filing months instead.
            && self.month() == other.month()
            && postings(self) == postings(other)
    }

    pub fn covers(&self, month: &str) -> bool {
        self.month() == month || self.entries.iter().any(|entry| entry.month() == month)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ParseResult {
    pub statement: Statement,
    pub warnings: Vec<String>,
    /// Import only: never exposed to a client or saved with a statement.
    #[serde(skip)]
    pub(crate) masked_text: String,
}

pub fn months(statements: &[Statement]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for statement in statements {
        set.insert(statement.month());
        set.extend(statement.entries.iter().map(Entry::month));
    }
    set.into_iter().rev().map(str::to_owned).collect()
}

pub fn currencies(statements: &[Statement], month: &str) -> Vec<String> {
    statements
        .iter()
        .filter(|s| s.covers(month))
        .map(|s| s.currency.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Totals are integer cents in one currency. Use a wider accumulator than the
/// stored amount so even many large postings don't overflow or lose pennies.
#[derive(Debug, Default, Serialize)]
pub struct MonthSummary {
    pub entries: Vec<Entry>,
    pub sources: BTreeSet<String>,
    pub inflow: i128,
    pub outflow: i128,
    pub spending: BTreeMap<Category, i128>,
}

impl MonthSummary {
    pub fn new(statements: &[Statement], month: &str, currency: &str) -> Self {
        let mut summary = Self::default();
        for statement in statements
            .iter()
            .filter(|s| s.currency == currency && s.covers(month))
        {
            summary.sources.insert(statement.id.clone());
            for entry in statement.entries.iter().filter(|e| e.month() == month) {
                summary.push(entry);
            }
        }
        summary.sort();
        summary
    }

    /// Compute the Mac workspace snapshot once per change, not on each redraw.
    pub fn grouped(statements: &[Statement]) -> BTreeMap<String, BTreeMap<String, Self>> {
        let mut index = BTreeMap::<String, BTreeMap<String, Self>>::new();
        for statement in statements {
            let mut add = |month: &str, entry: Option<&Entry>| {
                let summary = index
                    .entry(month.to_string())
                    .or_default()
                    .entry(statement.currency.clone())
                    .or_default();
                summary.sources.insert(statement.id.clone());
                if let Some(entry) = entry {
                    summary.push(entry);
                }
            };
            add(statement.month(), None);
            for entry in &statement.entries {
                add(entry.month(), Some(entry));
            }
        }
        for summary in index.values_mut().flat_map(|group| group.values_mut()) {
            summary.sort();
        }
        index
    }

    fn sort(&mut self) {
        self.entries.sort_by(|a, b| b.date.cmp(&a.date));
    }

    fn push(&mut self, row: &Entry) {
        self.entries.push(row.clone());
        if row.add_cash_flow(&mut self.inflow, &mut self.outflow) == Direction::Outflow {
            *self.spending.entry(row.category).or_insert(0) -= i128::from(row.cents);
        }
    }
}
