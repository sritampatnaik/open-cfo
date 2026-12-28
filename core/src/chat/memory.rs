//! Conversation memory lives in the UI's opaque context token. Keep filters,
//! never prompts, results, edit proposals or raw rows, and re-query on recall.
use super::{Filter, Reply, Request};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

const MAX_FILTERS: usize = 8;
const MISSING: Error =
    Error::Invalid("Which transactions do you mean? Name a merchant or category and a period.");

#[derive(Serialize, Deserialize)]
struct Memory {
    month: String,
    currency: String,
    recent: Vec<Filter>,
    // A detour like “what is my net worth?” mustn't let “move those”
    // accidentally reference an earlier set of transactions.
    current: bool,
}

fn load(request: &Request) -> Option<Memory> {
    let text = request.context.as_deref()?;
    if text.len() > 64_000 {
        return None;
    }
    let memory: Memory = serde_json::from_str(text).ok().or_else(|| {
        // Accept the single filter returned by older clients and local tools.
        let last: Filter = serde_json::from_str(text).ok()?;
        Some(Memory {
            month: request.month.clone(),
            currency: last.currency.clone(),
            recent: vec![last],
            current: true,
        })
    })?;
    (memory.month == request.month
        && memory.currency == request.currency
        && memory.recent.len() <= MAX_FILTERS)
        .then_some(memory)
}

pub(super) fn remember(request: &Request, reply: &mut Reply) -> Result<()> {
    if reply.proposal.is_some() {
        return Ok(());
    }
    let mut memory = load(request).unwrap_or_else(|| Memory {
        month: request.month.clone(),
        currency: request.currency.clone(),
        recent: Vec::new(),
        current: false,
    });
    memory.current = reply.context.is_some();
    if let Some(text) = reply.context.take() {
        let filter: Filter = serde_json::from_str(&text)?;
        memory.recent.retain(|f| *f != filter);
        memory.recent.insert(0, filter);
        memory.recent.truncate(MAX_FILTERS);
    }
    if !memory.recent.is_empty() {
        reply.context = Some(serde_json::to_string(&memory)?);
    }
    Ok(())
}

pub(super) fn recall(request: &Request, subject: Option<&str>) -> Result<Filter> {
    let memory = load(request).ok_or(MISSING)?;
    let mut recent = memory.recent.into_iter();
    match subject {
        Some("") => recent.nth(usize::from(memory.current)),
        Some(name) => recent.find(|f| {
            f.merchant.to_lowercase() == name.to_lowercase()
                || f.category
                    .is_some_and(|c| c.to_string().eq_ignore_ascii_case(name))
        }),
        None if memory.current => recent.next(),
        None => None,
    }
    .ok_or(MISSING)
}
