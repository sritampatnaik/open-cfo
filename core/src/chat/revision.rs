use super::{Filter, Plan, Reply, money};
use crate::{Category, Error, Result, Statement, Store, ai, digest};
use serde::{Deserialize, Serialize};

const STALE: Error =
    Error::Invalid("The data changed after this preview. Ask again to review the latest changes.");
const MAX_EDITS: usize = 50;

/// Created locally, not by the planner. Rebuild from the store on Apply so
/// unreviewed rows are never included, even if another window made edits.
#[derive(Deserialize, Serialize)]
enum Proposal {
    Categories {
        filter: Filter,
        target: Category,
        fingerprint: String,
    },
    Rule {
        rule: ai::Rule,
        fingerprint: String,
    },
}

fn check_rule(settings: &ai::Settings, rule: &ai::Rule) -> Result<ai::Settings> {
    let mut next = settings.clone();
    next.rules.push(rule.clone());
    next.normalized()
}

pub(super) fn rule(store: &Store, plan: &Plan) -> Result<Reply> {
    let Some(category) = plan.target else {
        return Ok(Reply::say(
            "Name the new category, e.g. “Always categorize GRAB as Transport”.",
        ));
    };
    let rule = ai::Rule {
        contains: plan.merchant.trim().into(),
        category,
    };
    let settings = store.ai_settings()?;
    if rule.contains.is_empty() || plan.followup {
        return Ok(Reply::say(
            "Specify the exact description text for a future rule, e.g. “Always categorize GRAB as Transport”.",
        ));
    }
    check_rule(&settings, &rule)?;
    let mut reply = Reply::say("Add a rule for future imports? Saved transactions won’t change.");
    reply.lines.push(format!(
        "Description contains “{}” → {category}",
        rule.contains
    ));
    reply.lines.push(format!(
        "Priority {} · first match wins. AI categorization can receive matching rules.",
        settings.rules.len() + 1
    ));
    let preview = Proposal::Rule {
        rule,
        fingerprint: digest(&serde_json::to_vec(&settings.rules)?),
    };
    reply.proposal = Some(serde_json::to_string(&preview)?);
    Ok(reply)
}

struct Changes {
    statements: Vec<Statement>,
    lines: Vec<String>,
    fingerprint: String,
    affects_cash_flow: bool,
}

fn changes(store: &Store, filter: &Filter, target: Category) -> Result<Changes> {
    if filter.range.is_some() || !filter.options.is_empty() {
        return Err(Error::Invalid("Choose one month for a category change."));
    }
    if filter.merchant.is_empty() && filter.category.is_none() {
        return Err(Error::Invalid(
            "Specify a merchant or category to change, e.g. “Categorize GRAB as Travel”.",
        ));
    }
    let mut statements = Vec::new();
    let mut lines = Vec::new();
    let mut reviewed = Vec::new();
    let mut affects_cash_flow = target == Category::Transfer;
    for mut statement in store
        .all()?
        .into_iter()
        .filter(|s| s.currency == filter.currency)
    {
        let count = lines.len();
        for row in statement
            .entries
            .iter_mut()
            .filter(|e| filter.matches(e) && e.category != target)
        {
            if lines.len() >= MAX_EDITS {
                return Err(Error::Invalid(
                    "More than 50 edits. Narrow the description and try again.",
                ));
            }
            serde_json::to_writer(
                &mut reviewed,
                &(
                    &statement.id,
                    &statement.bank,
                    &statement.currency,
                    &row,
                    target,
                ),
            )?;
            lines.push(format!(
                "{} · {} · {}\n{}   {} → {}",
                row.date,
                statement.bank,
                row.detail,
                money(row.cents),
                row.category,
                target
            ));
            affects_cash_flow |= row.category == Category::Transfer;
            row.category = target;
        }
        if lines.len() > count {
            statements.push(statement);
        }
    }
    Ok(Changes {
        statements,
        lines,
        fingerprint: digest(&reviewed),
        affects_cash_flow,
    })
}

pub(super) fn categorize(store: &Store, filter: Filter, target: Option<Category>) -> Result<Reply> {
    let Some(target) = target else {
        return Ok(Reply::say(
            "Choose a category from the app, e.g. “Categorize GRAB as Travel”.",
        ));
    };
    let changes = changes(store, &filter, target)?;
    let n = changes.lines.len();
    if n == 0 {
        return Ok(Reply::say(format!(
            "{}\nNo matching transactions need a change to {target}.",
            filter.description()
        )));
    }
    let mut reply = Reply::say(format!(
        "{}\nChange {n} transaction{} to {target}?",
        filter.description(),
        if n == 1 { "" } else { "s" }
    ));
    if changes.affects_cash_flow {
        reply
            .text
            .push_str("\nTransfers don’t count toward cash flow.");
    }
    reply.lines = changes.lines;
    reply.proposal = Some(serde_json::to_string(&Proposal::Categories {
        filter,
        target,
        fingerprint: changes.fingerprint,
    })?);
    Ok(reply)
}

impl Store {
    /// Re-read, validate and commit as one SQLite transaction. The only write
    /// targets are category fields and a single appended category rule.
    pub fn apply_chat(&self, proposal: &str) -> Result<String> {
        let proposal = serde_json::from_str(proposal).map_err(|_| STALE)?;
        let transaction = self.0.unchecked_transaction()?;
        let message = match proposal {
            Proposal::Categories {
                filter,
                target,
                fingerprint,
            } => {
                let updated = changes(self, &filter, target)?;
                if updated.fingerprint != fingerprint || updated.lines.is_empty() {
                    return Err(STALE);
                }
                for statement in updated.statements {
                    self.update(&statement)?;
                }
                let count = updated.lines.len();
                format!(
                    "Changed {count} transaction{} to {target}.",
                    if count == 1 { "" } else { "s" }
                )
            }
            Proposal::Rule { rule, fingerprint } => {
                let settings = self.ai_settings()?;
                if digest(&serde_json::to_vec(&settings.rules)?) != fingerprint {
                    return Err(STALE);
                }
                self.save_ai_settings(&check_rule(&settings, &rule)?)?;
                format!(
                    "Saved “{}” → {} for future imports.",
                    rule.contains, rule.category
                )
            }
        };
        transaction.commit()?;
        Ok(message)
    }
}
