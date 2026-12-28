//! A closed, read-only query vocabulary shared by the built-in parser and
//! both model providers. All arithmetic and date resolution happen locally.
use super::{Action, Plan, Request, dates, planner, range::Dates};
use crate::{Category, Error, Result, parse_cents};
use chrono::NaiveDate;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

const INVALID: Error = Error::Invalid(
    "I couldn't verify the filters. Try “Spending on Grab over $10 by month this year”.",
);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Group {
    Month,
    Category,
    Bank,
    Merchant,
    Transactions,
}

fn grouping(name: &str) -> Result<Option<Group>> {
    Ok(Some(match name {
        "" => return Ok(None),
        "month" => Group::Month,
        "category" => Group::Category,
        "bank" => Group::Bank,
        "merchant" => Group::Merchant,
        "transactions" => Group::Transactions,
        _ => return Err(INVALID),
    }))
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) enum Amount {
    Over(i64),
    Under(i64),
    AtLeast(i64),
    AtMost(i64),
}

impl Amount {
    pub fn includes(&self, cents: i64) -> bool {
        let value = cents.unsigned_abs();
        match *self {
            Self::Over(n) => value > n as u64,
            Self::Under(n) => value < n as u64,
            Self::AtLeast(n) => value >= n as u64,
            Self::AtMost(n) => value <= n as u64,
        }
    }

    pub fn label(&self) -> String {
        let (op, n) = match *self {
            Self::Over(n) => (">", n),
            Self::Under(n) => ("<", n),
            Self::AtLeast(n) => ("≥", n),
            Self::AtMost(n) => ("≤", n),
        };
        format!("{op} {}", super::money(n))
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Options {
    pub group: Option<Group>,
    pub bank: String,
    pub amount: Option<Amount>,
    pub baseline: Option<Dates>,
}

impl Options {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    pub fn refine(&mut self, next: &Self, new_period: bool) {
        self.group = next.group.or(self.group);
        if !next.bank.is_empty() {
            self.bank.clone_from(&next.bank);
        }
        if next.amount.is_some() {
            self.amount.clone_from(&next.amount);
        }
        if new_period || next.baseline.is_some() {
            self.baseline.clone_from(&next.baseline);
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Params {
    metric: String,
    period: String,
    compare_to: String,
    group_by: String,
    merchant: String,
    category: Option<Category>,
    bank: String,
    amount: String,
    followup: bool,
}

impl Params {
    pub fn resolve(self, request: &Request, today: NaiveDate) -> Result<Plan> {
        let question = request.question.to_lowercase();
        for literal in [
            &self.merchant,
            &self.bank,
            &self.amount,
            &self.period,
            &self.compare_to,
        ] {
            if literal.chars().count() > 80 || !question.contains(&literal.to_lowercase()) {
                return Err(INVALID);
            }
        }
        let parse = |text: &str| {
            (!text.is_empty())
                .then(|| dates::literal(text, &request.month, today))
                .transpose()
        };
        let action = match self.metric.as_str() {
            "spending" => Action::Spending,
            "income" => Action::Inflow,
            "cashflow" => Action::Summary,
            "previous" if self.followup => Action::List,
            _ => return Err(INVALID),
        };
        let mut threshold = self.amount.to_lowercase();
        let amount = take_amount(&mut threshold, &request.currency)?;
        if !threshold.trim().is_empty() || self.category == Some(Category::Transfer) {
            return Err(INVALID);
        }
        let mut plan = Plan {
            action,
            merchant: self.merchant,
            category: self.category,
            followup: self.followup,
            range: parse(&self.period)?,
            options: Options {
                group: grouping(&self.group_by)?,
                bank: self.bank,
                baseline: parse(&self.compare_to)?,
                amount,
            },
            ..Plan::default()
        };
        if plan.range.is_none() && !plan.followup {
            plan.range = Some(Dates::month(&request.month)?);
        }
        Ok(plan)
    }
}

static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(over|above|more than|under|below|less than|at least|at most)\s+(?:([a-z]{3})\s*)?\$?([0-9][0-9,]*(?:\.[0-9]+)?)\b").unwrap()
});

fn take_amount(text: &mut String, currency: &str) -> Result<Option<Amount>> {
    let Some(caps) = AMOUNT.captures(text) else {
        return Ok(None);
    };
    if AMOUNT.find_iter(text).count() != 1
        || caps
            .get(2)
            .is_some_and(|code| !code.as_str().eq_ignore_ascii_case(currency))
    {
        return Err(INVALID);
    }
    let raw = &caps[3];
    let value = parse_cents(&raw.replace(',', "")).ok_or(INVALID)?;
    if raw.contains(',') && !super::money(value).starts_with(raw) {
        return Err(INVALID);
    }
    let amount = match &caps[1] {
        "over" | "above" | "more than" => Amount::Over(value),
        "under" | "below" | "less than" => Amount::Under(value),
        "at least" => Amount::AtLeast(value),
        _ => Amount::AtMost(value),
    };
    text.replace_range(caps.get(0).unwrap().range(), " ");
    Ok(Some(amount))
}

static GROUP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:(?:grouped |group |broken down )?by |per |each )(category|bank|merchant|month)\b",
    )
    .unwrap()
});
static TOP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:what (?:were|are)|show(?: me)?) )?(?:my )?(?:top|biggest) (merchants|categories|banks)\b").unwrap()
});
static BANK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b(?:bank[: ]+"([^"]+)"|(?:bank[: ]+|(?:using|with|from|on|at|via|only) (?:my )?)(dbs|ocbc|uob|posb|hsbc|citibank|citi|standard chartered|maybank|revolut|wise|trust bank)\b)"#).unwrap()
});

// Also accept a leading merchant (“Grab spending”), but never drop a
// qualifier and substitute an unfiltered total.
static LEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:show me|show|break down|what was|what is) )?(?:my )?(?:total )?([\p{L}\p{N}.'’-]+(?: [\p{L}\p{N}.'’-]+){0,2}) (?:spending|expenses|charges|purchases)$").unwrap()
});

fn subject_plan(subject: &str) -> Plan {
    if !planner::SIMPLE_TOTAL.is_match(subject)
        && let Some(captures) = LEADING.captures(subject)
    {
        let name = &captures[1];
        let category = planner::category(name);
        return Plan {
            action: Action::Spending,
            category,
            merchant: if category.is_some() {
                String::new()
            } else {
                name.into()
            },
            ..Plan::default()
        };
    }
    planner::builtin(subject)
}

pub(super) fn plan(
    request: &Request,
    today: impl FnOnce() -> Result<NaiveDate>,
) -> Result<Option<Plan>> {
    let question = request
        .question
        .trim()
        .trim_end_matches(['?', '.', '!'])
        .to_lowercase();
    if question.starts_with("search statements for ") {
        return Ok(None);
    }
    let mut text = question.clone();
    let mut options = Options::default();
    if let Some(caps) = TOP.captures(&text) {
        options.group = Some(match &caps[1] {
            "merchants" => Group::Merchant,
            "banks" => Group::Bank,
            _ => Group::Category,
        });
        text.replace_range(caps.get(0).unwrap().range(), "spending");
    }
    if let Some(caps) = GROUP.captures(&text) {
        if options.group.is_some() || GROUP.find_iter(&text).count() > 1 {
            return Err(INVALID);
        }
        options.group = grouping(&caps[1])?;
        text.replace_range(caps.get(0).unwrap().range(), " ");
    }
    if let Some(caps) = BANK.captures(&text) {
        if BANK.find_iter(&text).count() > 1 {
            return Err(INVALID);
        }
        options.bank = caps
            .get(1)
            .or_else(|| caps.get(2))
            .unwrap()
            .as_str()
            .to_owned();
        text.replace_range(caps.get(0).unwrap().range(), " ");
    }
    let recall = question.starts_with("back to ") || question.starts_with("go back");
    let refine = recall
        || question.starts_with("only ")
        || question.starts_with("just ")
        || question.starts_with("same for ")
        || question.starts_with("what about ")
        || question.starts_with("how about ")
        || question.starts_with("break it down")
        || question.starts_with("compare that")
        || question.starts_with("compare it")
        || question.starts_with("show those")
        || question.starts_with("show the transactions");
    let periods = dates::extract(
        &text,
        &request.month,
        today()?,
        !options.is_empty() || refine || AMOUNT.is_match(&text),
    )?;
    let mut primary = None;
    let has_dates = periods.is_some();
    if let Some(parsed) = periods {
        text = parsed.rest;
        primary = parsed.primary;
        options.baseline = parsed.baseline;
    }
    options.amount = take_amount(&mut text, &request.currency)?;
    if !has_dates && options.is_empty() && !refine {
        return Ok(None);
    }
    let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut subject = cleaned.trim_matches([' ', ',', '?', '.', '!']);
    if options.baseline.is_some() {
        subject = subject
            .trim_start_matches("please ")
            .trim_start_matches("compare")
            .trim();
    }
    if subject
        .split_whitespace()
        .any(|w| matches!(w, "and" | "or" | "except" | "excluding" | "without"))
    {
        return Err(INVALID);
    }
    let mut result = if recall {
        let name = subject
            .trim_start_matches("go ")
            .trim_start_matches("back")
            .trim_start_matches(" to ")
            .trim();
        Plan {
            action: Action::List,
            followup: true,
            recall: Some(name.into()),
            ..Plan::default()
        }
    } else if refine
        || subject.is_empty()
        || matches!(
            subject,
            "break down" | "breakdown" | "group" | "show me" | "show"
        )
    {
        let next = ["what about", "how about", "same for", "only", "just"]
            .iter()
            .find_map(|prefix| subject.strip_prefix(prefix))
            .unwrap_or("")
            .trim();
        if subject.contains("transaction") || subject.contains("show those") {
            options.group = Some(Group::Transactions);
        }
        let followup = request.context.is_some() || (refine && next.is_empty());
        let (action, next) = match next {
            "income" | "inflow" => (Action::Inflow, ""),
            "spending" | "expenses" | "outflow" => (Action::Spending, ""),
            "cash flow" | "cashflow" => (Action::Summary, ""),
            _ if followup => (Action::List, next),
            _ => (Action::Spending, next),
        };
        let category = planner::category(next);
        Plan {
            action,
            followup,
            narrow: question.starts_with("only ") || question.starts_with("just "),
            category,
            merchant: if category.is_none() {
                next.into()
            } else {
                String::new()
            },
            ..Plan::default()
        }
    } else {
        let mut parsed = subject_plan(subject);
        if subject.starts_with("show transactions") || subject.starts_with("list transactions") {
            options.group = Some(Group::Transactions);
        }
        let uncertain = !parsed.followup
            && parsed.merchant.is_empty()
            && parsed.category.is_none()
            && !planner::SIMPLE_TOTAL.is_match(subject)
            && options.group != Some(Group::Transactions);
        if !parsed.supports_range() || uncertain {
            // A selected model can interpret unfamiliar phrasing. Retain
            // locally resolved filters and allow only read-only query calls.
            if request.provider != "local"
                && (parsed.supports_range() || parsed.action == Action::Help)
            {
                return Ok(Some(Plan {
                    action: Action::Query,
                    range: primary,
                    options,
                    ..Plan::default()
                }));
            }
            return Err(INVALID);
        }
        if parsed.action == Action::List && subject.starts_with("how much") {
            parsed.action = Action::Spending;
        }
        parsed
    };
    if refine
        && let Some(dates) = &primary
        && dates == &Dates::month(&dates.start[..7])?
        && planner::PERIOD.is_match(&question)
    {
        result.period = dates.start[..7].into();
    } else {
        result.range = primary;
    }
    result.options = options;
    Ok(Some(result))
}
