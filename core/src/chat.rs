//! Ask CFO: local ledger tools with bounded, optional model orchestration.
//! Only the explicit apply operation can write, after rechecking the preview.
use crate::{Category, Entry, Error, MonthSummary, Result, Statement, Store, month_bounds};
use chrono::{Months, NaiveDate};
use planner::{Action, Plan};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod agent;
mod dates;
mod insights;
mod memory;
mod planner;
mod query;
mod range;
mod revision;
mod search;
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
    #[serde(default, rename = "shareSummaries")]
    pub share_summaries: bool,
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

/// Never derive a cloud tool result by stripping fields from a UI reply:
/// it can contain arbitrary private text, context and edit IDs.
struct Finding {
    reply: Reply,
    aggregate: Value,
}

impl From<Reply> for Finding {
    fn from(reply: Reply) -> Self {
        Self {
            reply,
            aggregate: Value::Null,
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

/// A reusable local query, never a transcript or model-provided SQL.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
struct Filter {
    month: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range: Option<range::Dates>,
    #[serde(default, skip_serializing_if = "query::Options::is_empty")]
    options: query::Options,
    currency: String,
    merchant: String,
    category: Option<Category>,
    flow: Flow,
}

impl Filter {
    fn matches(&self, row: &Entry) -> bool {
        self.in_period(row) && self.matches_subject(row)
    }

    fn in_period(&self, row: &Entry) -> bool {
        match &self.range {
            Some(dates) => dates.start <= row.date && row.date <= dates.end,
            None => row.month() == self.month,
        }
    }

    fn matches_subject(&self, row: &Entry) -> bool {
        self.matches_merchant(row) && self.matches_flow(row)
    }

    fn matches_merchant(&self, row: &Entry) -> bool {
        self.merchant.is_empty()
            || row
                .detail
                .to_lowercase()
                .contains(&self.merchant.to_lowercase())
    }

    fn matches_flow(&self, row: &Entry) -> bool {
        self.category.is_none_or(|c| row.category == c)
            && match self.flow {
                Flow::All => true,
                Flow::Expenses => row.cents < 0 && row.category != Category::Transfer,
                Flow::Inflows => row.cents > 0 && row.category != Category::Transfer,
            }
    }

    fn description(&self) -> String {
        let period = match &self.range {
            Some(dates) => format!("{} – {}", dates.start, dates.end),
            None => label(&self.month),
        };
        let mut description = format!("{period} · {}", self.currency);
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
        self.chat_with_progress(request, |_| {})
    }

    fn today(&self) -> Result<NaiveDate> {
        let date: String = self
            .0
            .query_row("SELECT date('now','localtime')", [], |row| row.get(0))?;
        date.parse()
            .map_err(|_| Error::Invalid("Check your device date."))
    }

    /// Only fixed, local labels reach the UI. Never relay model reasoning or
    /// financial details through the progress channel.
    pub fn chat_with_progress(
        &self,
        request: Request,
        mut progress: impl FnMut(&'static str),
    ) -> Result<Reply> {
        let question = request.question.trim();
        if question.is_empty()
            || question.chars().count() > 1000
            || question.chars().any(|c| c.is_control() && c != '\n')
        {
            return Err(Error::Invalid(
                "Enter a question of up to 1,000 characters.",
            ));
        }
        let provider = self.chat_route(&request)?;
        progress("Reading your question…");
        // Resolve explicit dates and contextual refinements on this device.
        // The provider never needs to see prior questions or filters.
        let plan = query::plan(&request, || self.today())?
            .or_else(|| (request.provider == "local").then(|| planner::builtin(question)));
        let mut reply = if let Some(plan) = plan.as_ref().filter(|p| p.action == Action::Query) {
            agent::run(self, &request, provider, Some(plan), &mut progress)?
        } else if let Some(plan) = plan {
            progress(if plan.options.baseline.is_some() {
                "Comparing periods…"
            } else if plan.options.group == Some(query::Group::Transactions) {
                "Finding transactions…"
            } else if plan.options.group.is_some() || plan.range.is_some() {
                "Calculating totals…"
            } else {
                plan.action.progress()
            });
            self.answer(&request, plan)?.reply
        } else {
            agent::run(self, &request, provider, None, &mut progress)?
        };
        memory::remember(&request, &mut reply)?;
        Ok(reply)
    }

    fn chat_route(&self, request: &Request) -> Result<crate::ai::Provider> {
        let settings = self.ai_settings()?;
        let mode = self.openai_mode()?;
        if settings.chat_model(mode) != (request.provider.as_str(), request.model.as_str())
            || settings.shares_summaries(mode) != request.share_summaries
        {
            return Err(Error::Invalid(
                "Chat settings changed. Check the provider and ask again.",
            ));
        }
        Ok(settings.chat_provider())
    }

    fn answer(&self, request: &Request, mut plan: Plan) -> Result<Finding> {
        if let Some(params) = plan.query.take() {
            plan = params.resolve(request, self.today()?)?;
        }
        if plan.action == Action::Help {
            return Ok(Reply {
                text: "I can analyze saved finances, search statements or preview a category change. Try:".into(),
                lines: vec!["Spending by category this year".into(),
                    "Compare spending in January 2026 vs December 2025".into(),
                    "Search statements for ride sharing".into(),
                    "Categorize GRAB as Travel".into(), "Always categorize GRAB as Transport".into()],
                ..Reply::default()
            }.into());
        }
        if matches!(plan.action, Action::Worth | Action::Holdings) {
            return net_worth(self, plan.action);
        }
        if plan.action == Action::Rule {
            return revision::rule(self, &plan).map(Into::into);
        }
        if request.month.is_empty() || request.currency.is_empty() {
            return Ok(Reply::say(
                "Import a statement and select a month first. You can also ask about net worth or add a rule for future imports.",
            ).into());
        }
        month_bounds(&request.month)?;
        crate::worth::code(&request.currency)?;
        let mut filter = Filter {
            month: request.month.clone(),
            currency: request.currency.clone(),
            ..Filter::default()
        };
        if plan.followup {
            let last = memory::recall(request, plan.recall.as_deref())?;
            if last.currency != request.currency {
                return Ok(Reply::say(
                    "The currency changed. Ask again with a merchant or category.",
                )
                .into());
            }
            filter = last;
            if plan.options.baseline.is_none()
                && request.question.to_lowercase().contains("this month")
            {
                filter.range = None;
                filter.month.clone_from(&request.month);
            }
            if !plan.narrow && (!plan.merchant.is_empty() || plan.category.is_some()) {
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
        let new_period = plan.range.is_some() || !matches!(plan.period.as_str(), "" | "selected");
        filter.options.refine(&plan.options, new_period);
        if new_period {
            filter.range = plan.range.take();
        }
        filter.month = match plan.period.as_str() {
            "selected" | "" => filter.month,
            "previous" => previous(&filter.month)?,
            period if period.len() == 2 => format!("{}-{period}", &request.month[..4]),
            period => period.into(),
        };
        month_bounds(&filter.month)?;
        if (filter.range.is_some() || !filter.options.is_empty())
            && (!plan.supports_range() || filter.category == Some(Category::Transfer))
        {
            return Ok(Reply::say("Choose one month for this task. Date ranges are for spending, income or cash flow.").into());
        }
        if plan.action == Action::Categorize {
            return revision::categorize(self, filter, plan.target).map(Into::into);
        }
        if plan.action == Action::Search {
            return search::statements(self, &filter).map(Into::into);
        }
        if filter.category == Some(Category::Transfer) {
            plan.action = Action::List;
            filter.flow = Flow::All;
        }
        filter.flow = match plan.action {
            Action::Summary => Flow::All,
            Action::Inflow => Flow::Inflows,
            Action::Spending
            | Action::Largest
            | Action::Compare
            | Action::Duplicates
            | Action::Unusual => Flow::Expenses,
            _ => filter.flow,
        };
        if plan.supports_range()
            && filter.options.group.is_none()
            && filter.range.is_none()
            && search::concept(&filter.merchant).is_some()
        {
            filter.options.group = Some(query::Group::Transactions);
        }
        let statements = self.all()?;
        if filter.range.is_some() || !filter.options.is_empty() {
            return range::answer(&statements, &filter).map(Into::into);
        }
        let mut summary = MonthSummary::new(&statements, &filter.month, &filter.currency);
        if summary.sources.is_empty() {
            return Ok(Reply::say(format!(
                "No saved statements for {}. Choose a different month or currency.",
                filter.description()
            ))
            .into());
        }
        summary.entries.retain(|e| filter.matches(e));
        let mut finding = match plan.action {
            Action::Compare => compare(&statements, &filter, &summary.entries)?,
            Action::Duplicates => insights::duplicates(&filter, &summary.entries),
            Action::Unusual => insights::unusual(&filter, &summary.entries),
            Action::Summary | Action::Spending
                if filter.category.is_none() && filter.merchant.is_empty() =>
            {
                breakdown(&summary, &filter, plan.action)
            }
            _ => transactions(&mut summary.entries, &filter, plan.action),
        };
        if !summary.entries.is_empty()
            && !matches!(
                plan.action,
                Action::Largest | Action::Duplicates | Action::Unusual
            )
        {
            finding.reply.context = Some(serde_json::to_string(&filter)?);
        }
        Ok(finding)
    }
}

fn breakdown(summary: &MonthSummary, filter: &Filter, action: Action) -> Finding {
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
    let mut aggregate = json!({"month":filter.month,"currency":filter.currency,
        "outflow":money(summary.outflow)});
    if action == Action::Summary {
        aggregate["inflow"] = json!(money(summary.inflow));
        aggregate["net"] = json!(money(summary.inflow - summary.outflow));
    }
    for (category, total) in categories {
        aggregate["spending"][category.to_string()] = json!(money(*total));
        reply.lines.push(format!("{category}   {}", money(*total)));
    }
    reply.lines.push("Transfers excluded.".into());
    Finding { reply, aggregate }
}

fn transactions(entries: &mut [Entry], filter: &Filter, action: Action) -> Finding {
    let count = entries.len();
    if count == 0 {
        return Reply::say(format!("No matches for {}.", filter.description())).into();
    }
    let flow = |positive| {
        entries
            .iter()
            .filter(|e| e.cents.is_positive() == positive && e.category != Category::Transfer)
            .map(|e| i128::from(e.cents.abs()))
            .sum::<i128>()
    };
    let aggregate = json!({"month":filter.month,"currency":filter.currency,
        "count":count, "outflow":money(flow(false)),"inflow":money(flow(true))});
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
    Finding { reply, aggregate }
}

fn compare(statements: &[Statement], filter: &Filter, rows: &[Entry]) -> Result<Finding> {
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
        ))
        .into());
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
    let mut aggregate = json!({"month":filter.month,"currency":filter.currency,
        "spent":money(now),"prior_month":earlier.month,"prior_spent":money(before),"change":money(delta)});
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
            aggregate["category_changes"][category.to_string()] = json!(money(delta));
            reply.lines.push(format!(
                "{category}   {} {}",
                money(delta.abs()),
                if delta > 0 { "more" } else { "less" }
            ));
        }
    }
    Ok(Finding { reply, aggregate })
}

fn net_worth(store: &Store, action: Action) -> Result<Finding> {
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
        )
        .into());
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
    if action == Action::Holdings {
        insights::holdings(&snapshot, &mut reply);
    }
    Ok(Finding {
        reply,
        aggregate: json!({"currency":snapshot.base, "partial":partial,
        "net_worth":money(snapshot.total),"savings":money(snapshot.savings),
        "stocks":money(snapshot.stocks),"brokerages":money(snapshot.broker_total),
        "debts":money(snapshot.debts),"cpf":cpf.and_then(|r| r.value).map(money)}),
    })
}
