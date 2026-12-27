//! Explicit date ranges use one local ledger scan, not one model call per month.
use super::{Filter, Flow, Plan, Reply, label, money, planner};
use crate::{Direction, Error, Result, Statement};
use chrono::{Datelike, Days, NaiveDate};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Dates {
    pub start: String,
    pub end: String,
}

static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?ix)\b(?:(?:(?:in|for|during|over|throughout)\s+)?(?:the\s+)?",
        r"(?:(this|current|last|previous)\s+(?:(?:whole|entire|calendar)\s+)?year",
        r"|year[-\s]+to[-\s]+date|ytd|(?:last|past)\s+([0-9]+)\s+days?)",
        r"|(?:in|for|during|throughout)\s+((?:19|20|21)[0-9]{2}))\b"
    ))
    .unwrap()
});

const ONE_PERIOD: Error = Error::Invalid(
    "Ask about one period at a time, e.g. “How much did I spend on Grab last year?”",
);

/// Remove the time phrase before asking the existing planner for the subject.
/// The clock is read only for a range query, and can be fixed in tests.
pub(super) fn plan(
    question: &str,
    today: impl FnOnce() -> Result<NaiveDate>,
) -> Result<Option<Plan>> {
    let Some(parts) = PERIOD.captures(question) else {
        return Ok(None);
    };
    let span = parts.get(0).unwrap();
    if parts.get(3).is_some() && question[span.end()..].starts_with('-') {
        return Ok(None); // e.g. "in 2026-01" is a single month.
    }
    if PERIOD.find_iter(question).count() > 1 || planner::PERIOD.is_match(question) {
        return Err(ONE_PERIOD);
    }
    let today = today()?;
    let (start, end) = if let Some(number) = parts.get(2) {
        let days = number
            .as_str()
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=366).contains(n))
            .ok_or(Error::Invalid("Choose between 1 and 366 days."))?;
        (today - Days::new(days - 1), today)
    } else {
        let year = if let Some(year) = parts.get(3) {
            year.as_str().parse().map_err(|_| ONE_PERIOD)?
        } else if parts.get(1).is_some_and(|s| {
            matches!(
                s.as_str().to_ascii_lowercase().as_str(),
                "last" | "previous"
            )
        }) {
            today.year() - 1
        } else {
            today.year()
        };
        let first = NaiveDate::from_ymd_opt(year, 1, 1).ok_or(ONE_PERIOD)?;
        let last = NaiveDate::from_ymd_opt(year, 12, 31).ok_or(ONE_PERIOD)?;
        (first, if year == today.year() { today } else { last })
    };
    let query = format!("{} {}", &question[..span.start()], &question[span.end()..]);
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    let query = query.trim_matches([',', ' ', '?', '.', '!']);
    let mut plan = planner::builtin(query);
    if !plan.supports_range() {
        return Err(Error::Invalid(
            "For a date range, ask about spending, income or cash flow. For other tasks, choose a single month.",
        ));
    }
    let unrecognized_scope = !plan.followup
        && plan.merchant.is_empty()
        && plan.category.is_none()
        && !planner::SIMPLE_TOTAL.is_match(query);
    if unrecognized_scope
        || query
            .split_whitespace()
            .any(|word| word.eq_ignore_ascii_case("and") || word.eq_ignore_ascii_case("or"))
    {
        return Err(Error::Invalid(
            "Ask about one merchant or category at a time, e.g. “How much did I spend on Grab this year?”",
        ));
    }
    plan.range = Some(Dates {
        start: start.to_string(),
        end: end.to_string(),
    });
    Ok(Some(plan))
}

#[derive(Default)]
struct Totals {
    spent: i128,
    received: i128,
    count: usize,
}

impl Totals {
    fn display(&self, flow: Flow) -> String {
        match flow {
            Flow::Expenses => money(self.spent),
            Flow::Inflows => money(self.received),
            Flow::All => format!("In {} · Out {}", money(self.received), money(self.spent)),
        }
    }
}

pub(super) fn answer(statements: &[Statement], filter: &Filter) -> Result<Reply> {
    let mut months = BTreeMap::new();
    for statement in statements.iter().filter(|s| s.currency == filter.currency) {
        for row in &statement.entries {
            if !filter.in_period(row) {
                continue;
            }
            // Count data coverage independently of the merchant. A month with
            // no imported transactions is unknown, not a zero-spending month.
            let month = months.entry(row.month()).or_insert_with(Totals::default);
            if filter.matches_subject(row)
                && row.add_cash_flow(&mut month.received, &mut month.spent) != Direction::Transfer
            {
                month.count += 1;
            }
        }
    }
    let description = filter.description();
    if months.is_empty() {
        return Ok(Reply::say(format!(
            "{description}\nNo saved transactions for this period and currency. Import statements for these dates."
        )));
    }
    let mut total = Totals::default();
    let mut reply = Reply::default();
    for (month, sums) in months {
        total.count += sums.count;
        total.received += sums.received;
        total.spent += sums.spent;
        reply
            .lines
            .push(format!("{}   {}", label(month), sums.display(filter.flow)));
    }
    let result = match filter.flow {
        _ if total.count == 0 => "No matching transactions".into(),
        Flow::Expenses => format!("Spent {}", total.display(filter.flow)),
        Flow::Inflows => format!("Received {}", total.display(filter.flow)),
        Flow::All => total.display(filter.flow),
    };
    let count = total.count;
    reply.text = format!(
        "{description}\n{result} · {count} transaction{}\nOnly months with imported activity are shown.",
        if count == 1 { "" } else { "s" }
    );
    reply.context = Some(serde_json::to_string(filter)?);
    Ok(reply)
}
