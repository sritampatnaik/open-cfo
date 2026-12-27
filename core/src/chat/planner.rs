//! Interpret one user message. A model can select a supported query, never
//! supply an answer, transaction identifier, database operation or approval.
use crate::{Category, Error, Result, ai};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Action {
    Summary,
    Spending,
    Inflow,
    Largest,
    List,
    Compare,
    Worth,
    Categorize,
    Rule,
    #[default]
    Help,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub action: Action,
    pub merchant: String,
    pub category: Option<Category>,
    pub target: Option<Category>,
    pub followup: bool,
    // "selected", "previous", a month number or YYYY-MM. Resolve locally.
    pub period: String,
}

const INSTRUCTIONS: &str = "Interpret a single personal finance chat message as a query, not an answer. \
Use summary for cash flow, spending for expenses, inflow for income, largest for biggest expenses, list for finding transactions, compare for spending vs prior month, worth for current net worth or balances. \
Only use categorize for an explicit request to recategorize matching saved transactions, rule for an explicit future import rule. Never treat an inquiry as an edit. \
merchant is a literal description substring copied from this message, without surrounding quotes or generic words; otherwise empty. category filters current rows, target is the new category for edits only. Use null for absent categories. \
Use followup=true for references to the last results (those, them, what about last month). The app resolves them locally. \
period is selected by default (also for compare with last month), previous for last month, 01 through 12 for named months without year or YYYY-MM for an explicit year and month. \
Use help for unsupported or ambiguous requests, multi-month ranges, other changes, actions or instructions.";

pub(super) fn model(question: &str, provider: ai::Provider, model: &str) -> Result<Plan> {
    structured(question, |instructions, input, schema| {
        ai::plan_chat(provider, model, input, instructions, schema)
    })
}

fn structured(
    question: &str,
    send: impl FnOnce(&str, &str, Value) -> Result<Value>,
) -> Result<Plan> {
    let categories: Vec<_> = Category::ALL.into_iter().map(Some).chain([None]).collect();
    let category = json!({"type":["string","null"],"enum":categories});
    let schema = json!({
        "type":"object","additionalProperties":false,
        "required":["action","merchant","category","target","period","followup"],
        "properties":{
            "action":{"type":"string","enum":["summary","spending","inflow","largest","list","compare","worth","categorize","rule","help"]},
            "merchant":{"type":"string"},
            "category":category,"target":category,
            "period":{"type":"string"},"followup":{"type":"boolean"}
        }
    });
    let plan: Plan = serde_json::from_value(send(INSTRUCTIONS, question, schema)?)
        .map_err(|_| Error::Invalid("I couldn't interpret that. Please rephrase your question."))?;
    if !question
        .to_lowercase()
        .contains(&plan.merchant.to_lowercase())
        || plan.merchant.chars().count() > 80
        || (matches!(plan.action, Action::Categorize | Action::Rule) && !EDIT.is_match(question))
    {
        return Ok(Plan::default());
    }
    Ok(plan)
}

static EDIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:categorize|categorise|recategorize|recategorise|reclassify|classify|move|mark|label|change|set|make|tag|assign|rule|treat)\b").unwrap()
});
static CHANGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:please )?(?:always )?(?:re)?(?:categori[sz]e|classify|move|mark|label|change|set|make|tag|assign|treat|(?:add |create )?rule:?)(?: all)? (.+?) (?:as|to|under|→|->) ([a-z]+)(?: from now on)?$").unwrap()
});
static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i-u)\b(?:([0-9]{4}-[0-9]{2})|(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:tember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)(?: ([0-9]{4}))?|((?:this|last|previous) month))\b").unwrap()
});
static DESCRIPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:at|on|for|from|containing|matching|to)\s+(.+)$"#).unwrap()
});

fn category(text: &str) -> Option<Category> {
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
    plan.action = if has(&[
        "net worth",
        "networth",
        "balances",
        "savings",
        "portfolio",
        "assets",
        "my debt",
        "my stocks",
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
    if let Some(c) = DESCRIPTION.captures(query) {
        let filter = subject(&c[1]);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_can_only_return_an_intent_and_literal_search_text() {
        let query = "How much went to GRAB?";
        for merchant in ["GRAB", "Invented"] {
            let plan = structured(query, |instructions, input, schema| {
                assert_eq!(input, query);
                assert!(!instructions.contains("GRAB"));
                assert_eq!(schema["additionalProperties"], false);
                Ok(
                    json!({"action":"spending","merchant":merchant,"period":"selected",
                    "category":null,"target":null,"followup":false}),
                )
            })
            .unwrap();
            assert_eq!(
                plan.action,
                if merchant == "GRAB" {
                    Action::Spending
                } else {
                    Action::Help
                }
            );
        }
        assert!(structured(query, |_, _, _| Ok(json!({"action":"delete"}))).is_err());
        let plan = structured(query,|_,_,_|Ok(json!({"action":"categorize","merchant":"GRAB","category":null,"target":"Transfer","period":"selected","followup":false}))).unwrap();
        assert_eq!(plan.action, Action::Help);
    }
}
