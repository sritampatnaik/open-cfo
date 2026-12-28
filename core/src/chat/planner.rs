//! Translate built-in commands or a validated function call into local actions.
use crate::Category;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Action {
    Query,
    Summary,
    Spending,
    Inflow,
    Largest,
    List,
    Compare,
    Duplicates,
    Unusual,
    Search,
    Worth,
    Holdings,
    Categorize,
    Rule,
    #[default]
    Help,
}

impl Action {
    pub fn progress(self) -> &'static str {
        match self {
            Self::Search => "Searching statements…",
            Self::Worth | Self::Holdings => "Checking balances and holdings…",
            Self::Rule | Self::Categorize => "Preparing a change preview…",
            Self::Duplicates => "Checking for duplicate charges…",
            Self::Unusual => "Checking for unusual charges…",
            Self::Compare => "Comparing spending…",
            Self::List | Self::Largest => "Finding transactions…",
            Self::Help => "Finding examples…",
            _ => "Calculating totals…",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, default)]
pub(super) struct Plan {
    #[serde(skip)]
    pub action: Action,
    pub merchant: String,
    pub category: Option<Category>,
    pub target: Option<Category>,
    pub followup: bool,
    // "selected", "previous", a month number or YYYY-MM. Resolve locally.
    pub period: String,
    // Explicit multi-month requests are resolved on device, not by a model.
    #[serde(skip)]
    pub range: Option<super::range::Dates>,
    #[serde(skip)]
    pub options: super::query::Options,
    #[serde(skip)]
    pub query: Option<super::query::Params>,
    #[serde(skip)]
    pub recall: Option<String>,
    #[serde(skip)]
    pub narrow: bool,
}

impl Plan {
    pub fn supports_range(&self) -> bool {
        matches!(
            self.action,
            Action::Spending | Action::Inflow | Action::Summary | Action::List
        ) && self.category != Some(Category::Transfer)
    }

    pub fn valid_for(&self, question: &str) -> bool {
        self.merchant.chars().count() <= 80
            && question
                .to_lowercase()
                .contains(&self.merchant.to_lowercase())
            && (!matches!(self.action, Action::Categorize | Action::Rule)
                || EDIT.is_match(question))
    }
}

static EDIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:categorize|categorise|recategorize|recategorise|reclassify|classify|move|mark|label|change|set|make|tag|assign|rule|treat)\b").unwrap()
});
static CHANGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:please )?(?:always )?(?:re)?(?:categori[sz]e|classify|move|mark|label|change|set|make|tag|assign|treat|(?:add |create )?rule:?)(?: all)? (.+?) (?:as|to|under|→|->) ([a-z]+)(?: from now on)?$").unwrap()
});
pub(super) static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i-u)\b(?:([0-9]{4}-[0-9]{2})|(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:tember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)(?: ([0-9]{4}))?|((?:this|last|previous) month))\b").unwrap()
});
static DESCRIPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:at|on|for|from|containing|matching|to)\s+(.+)$"#).unwrap()
});
// Share the leading-subject form (“Grab spending”) across monthly queries
// and longer reports. Never silently substitute unfiltered spending.
static LEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:show me|show|break down|what was|what is) )?(?:my )?(?:total )?([\p{L}\p{N}.'’-]+(?: [\p{L}\p{N}.'’-]+){0,2}) (?:spending|expenses|charges|purchases)$").unwrap()
});

/// A keyword like "spending" alone doesn't establish that the question
/// asks for an unfiltered total (e.g. "Grab spending", "excluding Grab").
pub(super) static SIMPLE_TOTAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?:how much (?:did i (?:spend|pay|receive|earn)|have i (?:spent|paid|received|earned)|came in)|",
        r"where did my money go|(?:show (?:me )?|what (?:was|is) )?(?:my )?(?:total )?",
        r"(?:spending|expenses|outflow|inflow|income|cash ?flow|summary|overview))",
        r"(?: (?:on|at|from|for|to) [\p{L}\p{N}.'’-]+)?[?.!]*$"
    ))
    .unwrap()
});

/// On model failure, answer only simple, single-subject reads.
pub(super) fn fallback(question: &str) -> Option<Plan> {
    let question = question.trim();
    if !SIMPLE_TOTAL.is_match(question) {
        return None;
    }
    let plan = builtin(question);
    (matches!(
        plan.action,
        Action::Spending | Action::Inflow | Action::Summary
    ) && !plan.followup)
        .then_some(plan)
}

pub(super) fn category(text: &str) -> Option<Category> {
    Category::ALL
        .into_iter()
        .find(|c| c.to_string().eq_ignore_ascii_case(text))
}

fn subject(text: &str) -> &str {
    text.trim()
        .trim_end_matches(" transactions")
        .trim_end_matches(" purchases")
        .trim_matches(['"', '\'', '“', '”'])
        .trim()
}

/// Support common questions and explicit commands on a fresh, offline install.
/// Unsupported input gets examples, never a fabricated financial answer.
pub(super) fn builtin(question: &str) -> Plan {
    use Action::*;
    let input = question.trim().trim_end_matches(['?', '.', '!']);
    let lower = input.to_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|term| lower.contains(term));
    let compare = has(&[
        "compar",
        "vs ",
        "versus ",
        "more than",
        "less than",
        "difference",
    ]);
    let mut plan = Plan {
        period: "selected".into(),
        ..Plan::default()
    };
    let mut query = input;
    if let Some(c) = PERIOD.captures(input) {
        if PERIOD.find_iter(input).count() > 1 {
            return Plan::default();
        }
        if let Some(iso) = c.get(1) {
            plan.period = iso.as_str().into();
        } else if let Some(name) = c.get(2) {
            let m = [
                "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
            ]
            .iter()
            .position(|abbr| name.as_str()[..3].eq_ignore_ascii_case(abbr))
            .unwrap()
                + 1;
            plan.period = match c.get(3) {
                Some(year) => format!("{}-{m:02}", year.as_str()),
                None => format!("{m:02}"),
            };
        } else if !c[4].eq_ignore_ascii_case("this month") && !compare {
            plan.period = "previous".into();
        }
        let span = c.get(0).unwrap();
        if span.end() == input.len() {
            query = input[..span.start()]
                .trim_end()
                .trim_end_matches(" in")
                .trim_end_matches(" for");
        }
    }
    if let Some(c) = CHANGE.captures(query) {
        let filter = subject(&c[1]);
        plan.action = if lower.contains("always ")
            || lower.contains("rule")
            || lower.ends_with("from now on")
        {
            Rule
        } else {
            Categorize
        };
        plan.target = category(&c[2]);
        plan.followup = matches!(
            filter.to_lowercase().as_str(),
            "those" | "them" | "these" | "that" | "it"
        );
        if !plan.followup {
            if plan.action == Categorize && !c[1].starts_with(['"', '\'']) {
                plan.category = category(filter);
            }
            if plan.category.is_none() {
                plan.merchant = filter.into();
            }
        }
        return plan;
    }
    if EDIT.is_match(input)
        || [
            "delete ",
            "remove ",
            "send ",
            "buy ",
            "sell ",
            "last year",
            "this year",
            "this week",
            "last week",
            "quarter",
        ]
        .iter()
        .any(|s| lower.contains(s))
    {
        return Plan::default();
    }
    plan.followup = has(&[
        "those",
        "them",
        "these",
        "what about",
        "how about",
        "break it down",
    ]) || query.is_empty();
    if let Some(terms) = query.get("search statements for ".len()..)
        && lower.starts_with("search statements for ")
    {
        plan.action = Search;
        plan.merchant = subject(terms).into();
        return plan;
    }
    plan.action = if has(&["duplicate", "double charge"]) {
        Duplicates
    } else if has(&["unusual", "outlier"]) {
        Unusual
    } else if has(&["holdings", "my stocks", "my investments"]) {
        Holdings
    } else if has(&[
        "net worth",
        "networth",
        "balances",
        "savings",
        "portfolio",
        "assets",
        "my debt",
    ]) {
        Worth
    } else if compare {
        Compare
    } else if has(&[
        "biggest",
        "largest",
        "most expensive",
        "top purchase",
        "top transaction",
    ]) {
        Largest
    } else if has(&[
        "cash flow",
        "cashflow",
        "summary",
        "overview",
        "net flow",
        "save this month",
        "did i save",
        "net income",
    ]) {
        Summary
    } else if has(&[
        "inflow",
        "income",
        "earn",
        "came in",
        "did i receive",
        "received",
        "made this month",
    ]) {
        Inflow
    } else if has(&[
        "spent",
        "spend",
        "cost",
        "money go",
        "expense",
        "outflow",
        "paid",
        "did i pay",
        "purchase",
        "breakdown",
        "top categor",
    ]) {
        Spending
    } else if has(&[
        "show",
        "list",
        "find",
        "transactions",
        "transfers",
        "search",
        "how much",
        "how many",
    ]) || plan.followup
    {
        List
    } else {
        Help
    };
    if matches!(plan.action, Spending | List | Help)
        && !plan.followup
        && !SIMPLE_TOTAL.is_match(query)
        && let Some(c) = LEADING.captures(query)
        && !matches!(c[1].to_lowercase().as_str(), "all" | "my" | "total")
    {
        plan.action = Spending;
        plan.category = category(&c[1]);
        if plan.category.is_none() {
            plan.merchant = c[1].into();
        }
    } else if let Some(c) = DESCRIPTION.captures(query) {
        let filter = subject(&c[1]);
        if matches!(plan.action, Duplicates | Unusual)
            && ["duplicate", "double charge", "unusual", "outlier"]
                .iter()
                .any(|keyword| filter.to_lowercase().contains(keyword))
        {
            return plan;
        }
        plan.category = category(filter);
        if plan.category.is_none()
            && !filter.is_empty()
            && !matches!(filter.to_lowercase().as_str(), "those" | "them" | "these")
        {
            plan.merchant = filter.into();
        }
    } else {
        plan.category = lower
            .split(|ch: char| !ch.is_alphanumeric())
            .filter_map(category)
            .find(|c| *c != Category::Income);
        if has(&["transfers"]) {
            plan.category = Some(Category::Transfer);
        }
        for prefix in [
            "show me ",
            "show ",
            "find ",
            "list ",
            "what about ",
            "how about ",
        ] {
            if let Some(rest) = query.get(prefix.len()..)
                && lower.starts_with(prefix)
                && plan.category.is_none()
                && !has(&[
                    "my ",
                    "all ",
                    "those",
                    "these",
                    "them",
                    "categories",
                    "spend",
                    "expense",
                    "income",
                    "cash flow",
                    "largest",
                    "biggest",
                    "duplicate",
                    "unusual",
                    "top ",
                ])
                && !matches!(rest.to_lowercase().as_str(), "transactions" | "purchases")
            {
                plan.merchant = subject(rest).into();
                break;
            }
        }
    }
    plan
}
