//! Parse both locally detected periods and literal date arguments from tools.
//! All bounds are inclusive. An unqualified month uses the selected year.
use super::range::Dates;
use crate::{Error, Result, month_bounds, valid_date};
use chrono::{Datelike, Days, Months, NaiveDate};
use regex::Regex;
use std::sync::LazyLock;

const INVALID: Error =
    Error::Invalid("Choose valid dates in order, e.g. “Spending from 2026-01-10 to 2026-02-15”.");
const AMBIGUOUS: Error = Error::Invalid(
    "Use one range or compare two periods with “vs”, e.g. “January 2026 vs December 2025”.",
);
const MONTH: &str = r"(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:tember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)";
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?ix)\b(?:
        [0-9]{{4}}-[0-9]{{1,2}}(?:-[0-9]{{1,2}})?
        |[0-9]{{1,2}}\s+{MONTH}(?:\s+[0-9]{{4}})?
        |{MONTH}(?:\s+[0-9]{{1,2}},?)?(?:\s+[0-9]{{4}})?
        |q[1-4](?:\s+[0-9]{{4}})?
        |(?:last|past)\s+[0-9]+\s+(?:days?|months?)
        |(?:this|current|last|previous)\s+(?:(?:whole|entire|calendar)\s+)?(?:year|quarter|month)
        |year[-\s]+to[-\s]+date|ytd|(?:19|20|21)[0-9]{{2}}
        )\b"
    ))
    .unwrap()
});
static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:(?:in|for|during|over|throughout|from|between|on)\s+)?(?:the\s+)?$")
        .unwrap()
});
static VS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:vs\.?|versus|compared? (?:(?:that|it|those) )?(?:with|to|against)|against)\s+",
    )
    .unwrap()
});

impl Dates {
    pub fn month(month: &str) -> Result<Self> {
        let (start, end) = month_bounds(month)?;
        Ok(Self { start, end })
    }

    fn new(start: NaiveDate, end: NaiveDate) -> Result<Self> {
        let dates = Self {
            start: start.to_string(),
            end: end.to_string(),
        };
        if start > end || !valid_date(&dates.start) || !valid_date(&dates.end) {
            return Err(INVALID);
        }
        Ok(dates)
    }

    fn span(year: i32, month: u32, months: u32, today: NaiveDate) -> Result<Self> {
        let first = NaiveDate::from_ymd_opt(year, month, 1).ok_or(INVALID)?;
        let last = (first + Months::new(months)).pred_opt().ok_or(INVALID)?;
        Self::new(
            first,
            if months > 1 && first <= today {
                last.min(today)
            } else {
                last
            },
        )
    }
}

fn endpoint(token: &str, selected: &str, year: i32, today: NaiveDate) -> Result<Dates> {
    let token = token.to_ascii_lowercase().replace(',', "");
    if let Ok(date) = token.parse::<NaiveDate>() {
        return Dates::new(date, date);
    }
    if token.as_bytes().get(4) == Some(&b'-') && token.starts_with(|c: char| c.is_ascii_digit()) {
        return Dates::month(&token);
    }
    if let Ok(y) = token.parse::<i32>() {
        return Dates::span(y, 1, 12, today);
    }
    let prior = token.starts_with("last ") || token.starts_with("previous ");
    let words: Vec<_> = token.split_whitespace().collect();
    if let ["last" | "past", n, unit] = words.as_slice()
        && let Ok(n) = n.parse::<u32>()
    {
        if unit.starts_with("day") && (1..=366).contains(&n) {
            return Dates::new(today - Days::new(u64::from(n - 1)), today);
        }
        if unit.starts_with("month") && (1..=120).contains(&n) {
            let first = today.with_day(1).ok_or(INVALID)? - Months::new(n - 1);
            return Dates::new(first, today);
        }
        return Err(Error::Invalid("Choose 1–366 days or 1–120 months."));
    }
    if token.ends_with("year") || token.ends_with("date") || token == "ytd" {
        return Dates::span(today.year() - i32::from(prior), 1, 12, today);
    }
    if token.ends_with("quarter") {
        let d = today - Months::new(if prior { 3 } else { 0 });
        return Dates::span(d.year(), d.month0() / 3 * 3 + 1, 3, today);
    }
    if token.ends_with("month") {
        return if prior {
            Dates::month(&super::previous(selected)?)
        } else {
            Dates::month(selected)
        };
    }
    let year = words
        .last()
        .filter(|w| w.len() == 4)
        .and_then(|w| w.parse().ok())
        .unwrap_or(year);
    if let Some(q) = token
        .strip_prefix('q')
        .and_then(|q| q.chars().next())
        .and_then(|q| q.to_digit(10))
    {
        return Dates::span(year, 1 + (q - 1) * 3, 3, today);
    }
    let month = words
        .iter()
        .find_map(|w| w.parse::<chrono::Month>().ok())
        .ok_or(INVALID)?;
    if let Some(day) = words
        .iter()
        .filter(|w| w.len() <= 2)
        .find_map(|w| w.parse().ok())
    {
        let date = NaiveDate::from_ymd_opt(year, month.number_from_month(), day).ok_or(INVALID)?;
        return Dates::new(date, date);
    }
    Dates::span(year, month.number_from_month(), 1, today)
}

pub(super) struct Periods {
    pub rest: String,
    pub primary: Option<Dates>,
    pub baseline: Option<Dates>,
}

/// Leave a single ordinary month to the original monthly tools unless this
/// is part of a more specific query. Comparisons use the first period minus
/// the second, with no assumptions about which came first chronologically.
pub(super) fn extract(
    text: &str,
    selected: &str,
    today: NaiveDate,
    force: bool,
) -> Result<Option<Periods>> {
    let tokens: Vec<_> = TOKEN
        .find_iter(text)
        .filter(|m| {
            // Don't mistake amount filters, bank identifiers or a merchant like
            // "Forever 2025" for calendar years.
            let bare = m.as_str().len() == 4 && m.as_str().parse::<i32>().is_ok();
            !bare
                || m.start() == 0
                || text[..m.start()]
                    .split_whitespace()
                    .next_back()
                    .is_some_and(|w| {
                        matches!(
                            w.to_ascii_lowercase().as_str(),
                            "in" | "for"
                                | "during"
                                | "throughout"
                                | "vs"
                                | "versus"
                                | "from"
                                | "between"
                                | "to"
                                | "and"
                                | "with"
                                | "compare"
                                | "against"
                        )
                    })
        })
        .collect();
    let Some(first) = tokens.first() else {
        return Ok(None);
    };
    if tokens.len() == 1
        && !force
        && super::planner::PERIOD
            .find(first.as_str())
            .is_some_and(|m| m.as_str() == first.as_str())
    {
        return Ok(None);
    }
    let year = tokens
        .iter()
        .find_map(|m| {
            let s = m.as_str();
            if s.contains('-') {
                s.get(..4)
            } else {
                s.split_whitespace().next_back()
            }
            .filter(|s| s.len() == 4)?
            .parse()
            .ok()
        })
        .or_else(|| selected.get(..4)?.parse().ok())
        .unwrap_or(today.year());
    let prefix = &text[..first.start()];
    let mut start = PREFIX.find(prefix).map_or(first.start(), |m| m.start());
    let mut primary = Some(endpoint(first.as_str(), selected, year, today)?);
    let mut baseline = None;
    if let Some(vs) = VS.find(&text[..start]).filter(|m| m.end() == start) {
        start = vs.start();
        baseline = primary.take();
    }
    let prefix = prefix.to_ascii_lowercase();
    let between = prefix.trim_end().ends_with("between");
    let comparing = prefix.contains("compar") && !between && tokens.len() == 2;
    let mut i = 0;
    let mut extended = false;
    while i + 1 < tokens.len() {
        let sep = text[tokens[i].end()..tokens[i + 1].start()]
            .trim()
            .to_ascii_lowercase();
        let next = endpoint(tokens[i + 1].as_str(), selected, year, today)?;
        if matches!(
            sep.as_str(),
            "vs" | "vs."
                | "versus"
                | "against"
                | "compared to"
                | "compared with"
                | "compared against"
        ) || (comparing && matches!(sep.as_str(), "and" | "with" | "to"))
        {
            if baseline.is_some() {
                return Err(AMBIGUOUS);
            }
            baseline = Some(next);
            extended = false;
        } else if !extended
            && (matches!(sep.as_str(), "to" | "through" | "until" | "–" | "—" | "-")
                || (sep == "and" && between))
        {
            let span = baseline.as_mut().or(primary.as_mut()).ok_or(INVALID)?;
            if span.start > next.end {
                return Err(INVALID);
            }
            span.end = next.end;
            extended = true;
        } else {
            return Err(AMBIGUOUS);
        }
        i += 1;
    }
    let rest = format!("{} {}", &text[..start], &text[tokens[i].end()..]);
    Ok(Some(Periods {
        rest,
        primary,
        baseline,
    }))
}

pub(super) fn literal(text: &str, selected: &str, today: NaiveDate) -> Result<Dates> {
    let parsed = extract(text, selected, today, true)?.ok_or(INVALID)?;
    if !parsed.rest.trim().is_empty() || parsed.baseline.is_some() {
        return Err(INVALID);
    }
    parsed.primary.ok_or(INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_and_calendar_bounds_use_the_right_anchor() {
        let today = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        for (input, start, end) in [
            ("this quarter", "2024-01-01", "2024-02-29"),
            ("last quarter", "2023-10-01", "2023-12-31"),
            ("last 3 months", "2023-12-01", "2024-02-29"),
            ("Q3 2022", "2022-07-01", "2022-09-30"),
            ("last month", "2021-12-01", "2021-12-31"),
            ("March to May", "2022-03-01", "2022-05-31"),
            ("February 29, 2024", "2024-02-29", "2024-02-29"),
        ] {
            let period = literal(input, "2022-01", today).unwrap();
            assert_eq!(
                (period.start.as_str(), period.end.as_str()),
                (start, end),
                "{input}"
            );
        }
        for input in [
            "last 121 months",
            "last 0 months",
            "February 29, 2025",
            "March to Jan",
            "2022-19",
            "2000 to 2020 to 2021",
        ] {
            assert!(literal(input, "2022-01", today).is_err(), "{input}");
        }
    }
}
