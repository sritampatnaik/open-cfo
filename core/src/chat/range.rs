//! Explicit date ranges use one local ledger scan, not one model call per month.
use super::{Filter, Flow, Reply, label, money, query::Group, search};
use crate::{Entry, Result, Statement};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Dates {
    pub start: String,
    pub end: String,
}

#[derive(Default)]
struct Totals {
    spent: i128,
    received: i128,
    count: usize,
}

impl Totals {
    fn add(&mut self, row: &Entry) {
        row.add_cash_flow(&mut self.received, &mut self.spent);
        self.count += 1;
    }

    fn value(&self, flow: Flow) -> i128 {
        match flow {
            Flow::Expenses => self.spent,
            Flow::Inflows => self.received,
            Flow::All => self.received - self.spent,
        }
    }

    fn display(&self, flow: Flow) -> String {
        match flow {
            Flow::Expenses => money(self.spent),
            Flow::Inflows => money(self.received),
            Flow::All => format!("In {} · Out {}", money(self.received), money(self.spent)),
        }
    }
}

#[derive(Default)]
struct Report {
    has_data: bool,
    groups: BTreeMap<String, Totals>,
    rows: Vec<(String, String)>,
    total: Totals,
}

impl Report {
    fn add(&mut self, row: &Entry, bank: &str, group: Group, matched: bool) {
        // A month with activity but no match is different from missing data.
        self.has_data = true;
        if group == Group::Month {
            self.groups.entry(row.month().into()).or_default();
        }
        if !matched {
            return;
        }
        self.total.add(row);
        let key = match group {
            Group::Category => row.category.to_string(),
            Group::Month => row.month().into(),
            Group::Bank => bank.to_owned(),
            Group::Merchant => row.detail.trim().to_uppercase(),
            Group::Transactions => {
                // Keep only the newest details; never truncate totals.
                let index = self.rows.partition_point(|(date, _)| date >= &row.date);
                if index < 24 {
                    let line = format!(
                        "{} · {bank} · {}   {}\n{}",
                        row.date,
                        row.detail,
                        money(row.cents),
                        row.category
                    );
                    self.rows.insert(index, (row.date.clone(), line));
                    self.rows.truncate(24);
                }
                return;
            }
        };
        self.groups.entry(key).or_default().add(row);
    }

    fn lines(&self, group: Group, flow: Flow) -> Vec<String> {
        let mut lines = Vec::new();
        let count = if group == Group::Transactions {
            lines.extend(self.rows.iter().map(|(_, line)| line.clone()));
            self.total.count
        } else {
            let mut groups: Vec<_> = self.groups.iter().collect();
            if group != Group::Month {
                groups.sort_by_key(|(_, sums)| std::cmp::Reverse(sums.value(flow).abs()));
            }
            for (name, sums) in groups.into_iter().take(24) {
                let title = if group == Group::Month {
                    label(name)
                } else {
                    name.clone()
                };
                lines.push(format!("{title}   {}", sums.display(flow)));
            }
            self.groups.len()
        };
        if count > lines.len() {
            lines.push(format!(
                "Showing 24 of {count}. Totals include all matches."
            ));
        }
        lines
    }
}

pub(super) fn answer(statements: &[Statement], filter: &Filter) -> Result<Reply> {
    let options = &filter.options;
    let group = options.group.unwrap_or(Group::Month);
    let mut primary = Report::default();
    let mut prior = Report::default();
    let bank = options.bank.to_lowercase();
    let concept = search::concept(&filter.merchant);
    for statement in statements.iter().filter(|s| {
        s.currency == filter.currency && (bank.is_empty() || s.bank.to_lowercase().contains(&bank))
    }) {
        for row in &statement.entries {
            let current = filter.in_period(row);
            let baseline = options
                .baseline
                .as_ref()
                .is_some_and(|d| d.start <= row.date && row.date <= d.end);
            if !current && !baseline {
                continue;
            }
            let matched = row.category != crate::Category::Transfer
                && options
                    .amount
                    .as_ref()
                    .is_none_or(|a| a.includes(row.cents))
                && filter.matches_flow(row)
                && concept
                    .as_ref()
                    .map_or_else(|| filter.matches_merchant(row), |c| c.matches(&row.detail));
            if current {
                primary.add(row, &statement.bank, group, matched);
            }
            if baseline {
                prior.add(row, &statement.bank, group, matched);
            }
        }
    }
    let mut description = filter.description();
    if concept.is_some() {
        description.push_str(" · Related descriptions");
    }
    if !bank.is_empty() {
        description.push_str(&format!(" · Bank: {}", options.bank.to_uppercase()));
    }
    if let Some(amount) = &options.amount {
        description.push_str(&format!(" · {}", amount.label()));
    }
    let mut reply = Reply {
        context: Some(serde_json::to_string(filter)?),
        ..Reply::default()
    };
    let flow = filter.flow;
    let total = &primary.total;
    if !primary.has_data {
        reply.text = format!(
            "{description}\nNo saved transactions for this period, bank and currency. Import statements for these dates."
        );
        return Ok(reply);
    }
    let result = match flow {
        _ if total.count == 0 => "No matching transactions".into(),
        Flow::Expenses => format!("Spent {}", total.display(flow)),
        Flow::Inflows => format!("Received {}", total.display(flow)),
        Flow::All => total.display(flow),
    };
    let count = total.count;
    reply.text = format!(
        "{description}\n{result} · {count} transaction{}",
        if count == 1 { "" } else { "s" }
    );
    reply.lines = primary.lines(group, flow);
    if let Some(dates) = &options.baseline {
        let period = format!("{} – {}", dates.start, dates.end);
        if !prior.has_data {
            reply
                .text
                .push_str(&format!("\nNo saved activity for {period}; can't compare."));
        } else {
            let delta = total.value(flow) - prior.total.value(flow);
            let change = match delta.cmp(&0) {
                std::cmp::Ordering::Less => format!("{} less", money(-delta)),
                std::cmp::Ordering::Greater => format!("{} more", money(delta)),
                std::cmp::Ordering::Equal => "unchanged".into(),
            };
            let metric = if flow == Flow::All {
                "Net cash flow"
            } else {
                "First period"
            };
            reply.text.push_str(&format!(
                "\nvs {period}: {}\n{metric}: {change}.",
                prior.total.display(flow)
            ));
            reply.lines.insert(0, "First period".into());
            reply.lines.push("Comparison period".into());
            reply.lines.extend(prior.lines(group, flow));
        }
    }
    if group == Group::Month {
        reply
            .text
            .push_str("\nOnly months with imported activity are shown.");
    }
    Ok(reply)
}
