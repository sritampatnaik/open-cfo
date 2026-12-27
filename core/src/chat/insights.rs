use super::{Entry, Filter, Finding, Reply, money};
use crate::worth::{Kind, Snapshot};
use serde_json::json;
use std::collections::BTreeMap;

pub(super) fn duplicates(filter: &Filter, rows: &[Entry]) -> Finding {
    let mut groups = BTreeMap::new();
    for row in rows {
        let name = row
            .detail
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        *groups.entry((&row.date, name, row.cents)).or_insert(0usize) += 1;
    }
    groups.retain(|_, n| *n > 1);
    let mut reply = Reply::say(format!(
        "{}\nPossible duplicate groups: {}. Same date, description and charge. Repeats can be legitimate; nothing was removed.",
        filter.description(),
        groups.len()
    ));
    for ((date, name, cents), count) in groups.iter().rev().take(10) {
        reply
            .lines
            .push(format!("{date} · {name}\n{count} × {}", money(-cents)));
    }
    if groups.len() > 10 {
        reply
            .lines
            .push("Showing the 10 most recent groups.".into());
    }
    Finding {
        reply,
        aggregate: json!({"month":filter.month,"currency":filter.currency,
        "possible_duplicate_groups":groups.len()}),
    }
}

pub(super) fn unusual(filter: &Filter, rows: &[Entry]) -> Finding {
    if rows.len() < 5 {
        return Reply::say(format!(
            "{}\nI need at least five expenses to check for unusual amounts.",
            filter.description()
        ))
        .into();
    }
    let mut ranked: Vec<_> = rows.iter().collect();
    ranked.sort_by_key(|e| e.cents);
    let mid = ranked.len() / 2;
    // Keep the doubled median in cents for even-sized samples.
    let twice_median = -ranked[mid].cents - ranked[(ranked.len() - 1) / 2].cents;
    ranked.retain(|e| -2 * e.cents >= 3 * twice_median);
    let mut reply = Reply::say(format!(
        "{}\n{} charges at least three times the median expense for this selection. These aren’t necessarily errors.",
        filter.description(),
        ranked.len()
    ));
    for e in ranked.iter().take(10) {
        reply.lines.push(format!(
            "{} · {}\n{}   {}",
            e.date,
            e.detail,
            e.category,
            money(-e.cents)
        ));
    }
    if ranked.len() > 10 {
        reply.lines.push("Showing the 10 largest charges.".into());
    }
    Finding {
        reply,
        aggregate: json!({"month":filter.month,"currency":filter.currency,
        "expenses":rows.len(),"at_least_three_times_median":ranked.len()}),
    }
}

pub(super) fn holdings(snapshot: &Snapshot, reply: &mut Reply) {
    let start = reply.lines.len();
    for (item, value) in snapshot.items.iter().zip(&snapshot.values) {
        if item.kind == Kind::Stock {
            let price = value
                .map(|v| format!("{} {}", snapshot.base, money(v)))
                .unwrap_or_else(|| "Missing price or FX".into());
            reply
                .lines
                .push(format!("{} · {} shares · {price}", item.name, item.shares));
        }
    }
    for broker in snapshot.brokers.iter().filter(|b| b.included) {
        for holding in &broker.positions {
            reply.lines.push(format!(
                "{} · {} · {} units",
                broker.provider, holding.name, holding.quantity
            ));
        }
    }
    for (source, report) in [
        ("Endowus", &snapshot.reports.endowus),
        ("CPF", &snapshot.reports.cpf),
    ] {
        if let Some(report) = report {
            for row in report.rows.iter().filter(|r| r.included) {
                reply.lines.push(format!(
                    "{source} · {} · {}\nSGD {}",
                    report.month, row.name, row.amount
                ));
            }
        }
    }
    let count = reply.lines.len() - start;
    if count == 0 {
        reply.lines.push("No included holdings saved.".into());
    } else if count > 20 {
        reply.lines.truncate(start + 20);
        reply.lines.push(format!("Showing 20 of {count} holdings."));
    }
}
