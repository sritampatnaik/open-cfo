//! Ask CFO: a single-turn intent planner and a local, scoped ledger query.
//! Only the explicit apply operation can write, after rechecking the preview.
use crate::{Category, Entry, Error, MonthSummary, Result, Statement, Store, month_bounds};
use chrono::{Months, NaiveDate};
use planner::{Action, Plan};
use serde::{Deserialize, Serialize};

mod planner;
mod revision;
#[cfg(test)]
mod tests;

#[derive(Debug, Deserialize)]
pub struct Request {
    pub question: String,
    pub month: String,
    pub currency: String,
    pub context: Option<String>,
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Reply {
    pub text: String,
    pub lines: Vec<String>,
    pub context: Option<String>,
    pub proposal: Option<String>,
}

impl Reply {
    fn say(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
enum Flow {
    #[default]
    All,
    Expenses,
    Inflows,
}

/// Conversation state is just the last local query, not a transcript.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Filter {
    month: String,
    currency: String,
    merchant: String,
    category: Option<Category>,
    flow: Flow,
}

impl Filter {
    fn matches(&self, row: &Entry) -> bool {
        row.month() == self.month
            && self.category.is_none_or(|c| row.category == c)
            && (self.merchant.is_empty()
                || row
                    .detail
                    .to_lowercase()
                    .contains(&self.merchant.to_lowercase()))
            && match self.flow {
                Flow::All => true,
                Flow::Expenses => row.cents < 0 && row.category != Category::Transfer,
                Flow::Inflows => row.cents > 0 && row.category != Category::Transfer,
            }
    }

    fn description(&self) -> String {
        let mut description = format!("{} · {}", label(&self.month), self.currency);
        if !self.merchant.is_empty() {
            description.push_str(&format!(" · “{}”", self.merchant));
        }
        if let Some(c) = self.category {
            description.push_str(&format!(" · {c}"));
        }
        description
    }
}

fn label(month: &str) -> String {
    NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
        .map(|d| d.format("%b %Y").to_string())
        .unwrap_or_default()
}

fn previous(month: &str) -> Result<String> {
    let (start, _) = month_bounds(month)?;
    NaiveDate::parse_from_str(&start, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.checked_sub_months(Months::new(1)))
        .map(|d| d.format("%Y-%m").to_string())
        .ok_or(Error::Invalid("Choose a statement month first."))
}

fn money(cents: impl Into<i128>) -> String {
    let cents = cents.into();
    let digits = (cents.unsigned_abs() / 100).to_string();
    let mut result = if cents < 0 {
        "-".to_string()
    } else {
        String::new()
    };
    for (i, digit) in digits.chars().enumerate() {
        if i != 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(digit);
    }
    format!("{result}.{:02}", cents.unsigned_abs() % 100)
}

impl Store {
    pub fn chat(&self, request: Request) -> Result<Reply> {
        let question = request.question.trim();
        if question.is_empty()
            || question.chars().count() > 1000
            || question.chars().any(|c| c.is_control() && c != '\n')
        {
            return Err(Error::Invalid(
                "Enter a question of up to 1,000 characters.",
            ));
        }
        let settings = self.ai_settings()?;
        let (provider, model) = settings.chat_model(self.openai_mode()?);
        if (provider, model) != (request.provider.as_str(), request.model.as_str()) {
            return Err(Error::Invalid(
                "Chat settings changed. Check the provider and ask again.",
            ));
        }
        let plan = if provider == "local" {
            planner::builtin(question)
        } else {
            planner::model(question, settings.provider, model)?
        };
        self.answer(&request, plan)
    }

    fn answer(&self, request: &Request, mut plan: Plan) -> Result<Reply> {
        if plan.action == Action::Help {
            return Ok(Reply {
                text: "I can explain saved transactions and current net worth, compare spending or preview a category change. Try:".into(),
                lines: vec!["How much did I spend on Dining?".into(), "Show GRAB transactions".into(),
                    "Categorize GRAB as Travel".into(), "Always categorize GRAB as Transport".into()],
                ..Reply::default()
            });
        }
        if plan.action == Action::Worth {
            return net_worth(self);
        }
        if plan.action == Action::Rule {
            return revision::rule(self, &plan);
        }
        if request.month.is_empty() || request.currency.is_empty() {
            return Ok(Reply::say(
                "Import a statement and select a month first. You can also ask about net worth or add a rule for future imports.",
            ));
        }
        month_bounds(&request.month)?;
        let mut filter = Filter {
            month: request.month.clone(),
            currency: request.currency.clone(),
            ..Filter::default()
        };
        if plan.followup
            && let Some(context) = &request.context
        {
            let last: Filter = serde_json::from_str(context)?;
            if last.currency != request.currency {
                return Ok(Reply::say(
                    "The currency changed. Ask again with a merchant or category.",
                ));
            }
            filter = last;
            if !plan.merchant.is_empty() || plan.category.is_some() {
                filter.category = None;
                filter.merchant.clear();
            }
        }
        if !plan.merchant.is_empty() {
            filter.merchant = plan.merchant.trim().to_string();
        }
        if plan.category.is_some() {
            filter.category = plan.category;
        }
        filter.month = match plan.period.as_str() {
            "selected" | "" => filter.month,
            "previous" => previous(&filter.month)?,
            period if period.len() == 2 => format!("{}-{period}", &request.month[..4]),
            period => period.into(),
        };
        month_bounds(&filter.month)?;
        if plan.action == Action::Categorize {
            return revision::categorize(self, filter, plan.target);
        }
        if filter.category == Some(Category::Transfer) {
            plan.action = Action::List;
            filter.flow = Flow::All;
        }
        filter.flow = match plan.action {
            Action::Inflow => Flow::Inflows,
            Action::Spending | Action::Largest | Action::Compare => Flow::Expenses,
            _ => filter.flow,
        };
        let statements = self.all()?;
        let mut summary = MonthSummary::new(&statements, &filter.month, &filter.currency);
        if summary.sources.is_empty() {
            return Ok(Reply::say(format!(
                "No saved statements for {}. Choose a different month or currency.",
                filter.description()
            )));
        }
        summary.entries.retain(|e| filter.matches(e));
        let mut reply = match plan.action {
            Action::Compare => compare(&statements, &filter, &summary.entries)?,
            Action::Summary | Action::Spending
                if filter.category.is_none() && filter.merchant.is_empty() =>
            {
                breakdown(&summary, &filter, plan.action)
            }
            _ => transactions(&mut summary.entries, &filter, plan.action),
        };
        if plan.action != Action::Largest && !summary.entries.is_empty() {
            reply.context = Some(serde_json::to_string(&filter)?);
        }
        Ok(reply)
    }
}

fn breakdown(summary: &MonthSummary, filter: &Filter, action: Action) -> Reply {
    let mut reply = Reply::say(format!(
        "{}\nYou spent {} across {} {}.",
        filter.description(),
        money(summary.outflow),
        summary.spending.len(),
        if summary.spending.len() == 1 {
            "category"
        } else {
            "categories"
        }
    ));
    if action == Action::Summary {
        reply.text = format!(
            "{}\nNet cash flow: {}",
            filter.description(),
            money(summary.inflow - summary.outflow)
        );
        reply
            .lines
            .push(format!("Inflow   {}", money(summary.inflow)));
        reply
            .lines
            .push(format!("Outflow   {}", money(summary.outflow)));
    }
    let mut categories: Vec<_> = summary.spending.iter().collect();
    categories.sort_by_key(|(_, value)| std::cmp::Reverse(**value));
    for (category, total) in categories {
        reply.lines.push(format!("{category}   {}", money(*total)));
    }
    reply.lines.push("Transfers excluded.".into());
    reply
}

fn transactions(entries: &mut [Entry], filter: &Filter, action: Action) -> Reply {
    let count = entries.len();
    if count == 0 {
        return Reply::say(format!("No matches for {}.", filter.description()));
    }
    let flow = |positive| {
        entries
            .iter()
            .filter(|e| e.cents.is_positive() == positive && e.category != Category::Transfer)
            .map(|e| i128::from(e.cents.abs()))
            .sum::<i128>()
    };
    let amounts = match filter.flow {
        Flow::Expenses if action == Action::Largest => "Largest expenses".to_string(),
        Flow::Expenses => format!("Spent {}", money(flow(false))),
        Flow::Inflows => format!("Received {}", money(flow(true))),
        Flow::All if filter.category == Some(Category::Transfer) => {
            "Transfers · excluded from cash flow".into()
        }
        Flow::All => format!(
            "In {} · Out {} (excl. transfers)",
            money(flow(true)),
            money(flow(false))
        ),
    };
    if action == Action::Largest {
        entries.sort_by_key(|e| e.cents);
    }
    let mut reply = Reply::say(format!(
        "{}\n{amounts}\n{} transaction{}",
        filter.description(),
        count,
        if count == 1 { "" } else { "s" }
    ));
    let limit = if action == Action::Largest { 5 } else { 10 };
    reply.lines = entries
        .iter()
        .take(limit)
        .map(|e| {
            format!(
                "{} · {}   {}\n{}",
                &e.date[5..],
                e.detail,
                money(e.cents),
                e.category
            )
        })
        .collect();
    if count > limit {
        reply.lines.push(format!("Showing {limit} of {count}."));
    }
    reply
}

fn compare(statements: &[Statement], filter: &Filter, rows: &[Entry]) -> Result<Reply> {
    let earlier = Filter {
        month: previous(&filter.month)?,
        ..filter.clone()
    };
    let prior = MonthSummary::new(statements, &earlier.month, &earlier.currency);
    if prior.sources.is_empty() {
        return Ok(Reply::say(format!(
            "I need a {} statement for {} to compare spending.",
            earlier.currency,
            label(&earlier.month)
        )));
    }
    let before: i128 = prior
        .entries
        .iter()
        .filter(|e| earlier.matches(e))
        .map(|e| -i128::from(e.cents))
        .sum();
    let now: i128 = rows.iter().map(|e| -i128::from(e.cents)).sum();
    let delta = now - before;
    let change = match delta.cmp(&0) {
        std::cmp::Ordering::Less => format!("You spent {} less.", money(-delta)),
        std::cmp::Ordering::Equal => "Spending was unchanged.".into(),
        std::cmp::Ordering::Greater => format!("You spent {} more.", money(delta)),
    };
    let mut reply = Reply::say(format!("{}\n{change}", filter.description()));
    reply.lines = vec![
        format!("{}   {}", label(&filter.month), money(now)),
        format!("{}   {}", label(&earlier.month), money(before)),
    ];
    if filter.merchant.is_empty() && filter.category.is_none() {
        let mut changes: Vec<_> = Category::ALL
            .into_iter()
            .map(|category| {
                let total: i128 = rows
                    .iter()
                    .filter(|e| e.category == category)
                    .map(|e| -i128::from(e.cents))
                    .sum();
                (
                    category,
                    total - prior.spending.get(&category).copied().unwrap_or_default(),
                )
            })
            .filter(|(_, delta)| *delta != 0)
            .collect();
        changes.sort_by_key(|(_, delta)| std::cmp::Reverse(delta.abs()));
        for (category, delta) in changes.into_iter().take(4) {
            reply.lines.push(format!(
                "{category}   {} {}",
                money(delta.abs()),
                if delta > 0 { "more" } else { "less" }
            ));
        }
    }
    Ok(reply)
}

fn net_worth(store: &Store) -> Result<Reply> {
    let snapshot = store.worth()?;
    let cpf = snapshot.reports.cpf.as_ref();
    let partial = snapshot.values.iter().any(Option::is_none)
        || snapshot
            .brokers
            .iter()
            .any(|b| b.included && b.value.is_none())
        || [cpf, snapshot.reports.endowus.as_ref()]
            .into_iter()
            .flatten()
            .any(|r| r.value.is_none());
    if snapshot.items.is_empty()
        && !snapshot.brokers.iter().any(|b| b.included)
        && cpf.is_none()
        && snapshot.reports.endowus.is_none()
    {
        return Ok(Reply::say(
            "No balances yet. Add savings, investments or debts in Net Worth to see your total.",
        ));
    }
    let mut reply = Reply::say(format!(
        "Current net worth{} · {} {}",
        if partial { " (partial)" } else { "" },
        snapshot.base,
        money(snapshot.total)
    ));
    for (name, amount) in [
        ("Savings", snapshot.savings),
        ("Stocks", snapshot.stocks),
        ("Brokerages", snapshot.broker_total),
        ("CPF", cpf.and_then(|r| r.value).unwrap_or(0)),
        ("Debts", -snapshot.debts),
    ] {
        reply.lines.push(format!("{name}   {}", money(amount)));
    }
    if partial {
        reply
            .lines
            .push("Missing prices or exchange rates are excluded.".into());
    }
    Ok(reply)
}
