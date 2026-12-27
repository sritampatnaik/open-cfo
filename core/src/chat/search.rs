//! Sparse TF-IDF vectors over the selected statements, computed on device.
//! Nothing to install, upload, re-index after edits, or erase on PDF removal.
use super::{Filter, Reply, Store, money};
use crate::Result;
use std::collections::BTreeMap;

const MAX_PASSAGES: usize = 8_000;
const MAX_PDFS: usize = 12;

fn vector(text: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for term in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
    {
        *counts.entry(term.to_lowercase()).or_default() += 1;
    }
    counts
}

struct Passage {
    source: String,
    text: String,
    terms: BTreeMap<String, usize>,
}

fn rank(passages: Vec<Passage>, query: &str) -> Vec<String> {
    let query_terms = vector(query);
    let mut df = BTreeMap::new();
    for passage in &passages {
        for term in passage.terms.keys() {
            *df.entry(term.as_str()).or_insert(0) += 1;
        }
    }
    let weight = |term: &str, count: usize| {
        let freq = df.get(term).copied().unwrap_or(0);
        (1.0 + (count as f64).ln()) * (1.0 + ((passages.len() + 1) as f64 / (freq + 1) as f64).ln())
    };
    // Query magnitude is constant across candidates, so omit it. A verbatim
    // phrase wins over an incidental match on a common word such as "fee".
    let mut hits = Vec::new();
    for passage in &passages {
        let mut dot = 0.0;
        let mut norm = 0.0;
        for (term, count) in &passage.terms {
            let v = weight(term, *count);
            norm += v * v;
            if let Some(q) = query_terms.get(term) {
                dot += weight(term, *q) * v;
            }
        }
        let exact = passage.text.to_lowercase().contains(query);
        if dot > 0.0 || exact {
            hits.push((exact, dot / norm.sqrt().max(1.0), passage));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)));
    hits.into_iter()
        .take(5)
        .map(|(_, _, p)| format!("{}\n{}", p.source, p.text))
        .collect()
}

pub(super) fn statements(store: &Store, filter: &Filter) -> Result<Reply> {
    let query = filter.merchant.trim().to_lowercase();
    if query.chars().count() > 80 || vector(&query).is_empty() {
        return Ok(Reply::say(
            "Try “Search statements for annual fee” with up to 80 characters of search text.",
        ));
    }
    let mut passages = Vec::new();
    let mut skipped = 0;
    let mut limited = false;
    for (index, s) in store
        .all()?
        .iter()
        .filter(|s| s.currency == filter.currency && s.covers(&filter.month))
        .enumerate()
    {
        if passages.len() == MAX_PASSAGES || index >= MAX_PDFS {
            limited = true;
            break;
        }
        let mut add = |kind: &str, text: &str| {
            if passages.len() == MAX_PASSAGES {
                limited = true;
                return false;
            }
            let text: String = text.chars().take(320).collect();
            let terms = vector(&text);
            if !terms.is_empty() {
                passages.push(Passage {
                    source: format!("{} · {kind}", s.filename),
                    text,
                    terms,
                });
            }
            true
        };
        for row in s.entries.iter().filter(|e| e.month() == filter.month) {
            if !add(
                "Ledger",
                &format!(
                    "{} · {} · {} · {}",
                    row.date,
                    row.detail,
                    row.category,
                    money(row.cents)
                ),
            ) {
                break;
            }
        }
        #[cfg(feature = "pdf")]
        {
            let data = store.document(&s.id)?;
            let text = crate::pdf::read_text(&data, false).unwrap_or_default();
            if text.trim().is_empty() {
                skipped += 1;
            }
            for line in text.lines() {
                let mut chunk = String::new();
                for word in line.split_whitespace() {
                    if chunk.len() + word.len() > 300 && !chunk.is_empty() {
                        if !add("PDF", &chunk) {
                            break;
                        }
                        chunk.clear();
                    }
                    if !chunk.is_empty() {
                        chunk.push(' ');
                    }
                    chunk.push_str(word);
                }
                if !chunk.is_empty() && !add("PDF", &chunk) {
                    break;
                }
            }
        }
        #[cfg(not(feature = "pdf"))]
        {
            skipped += 1;
        }
    }
    let lines = rank(passages, &query);
    let mut reply = Reply::say(format!(
        "{}\n{}",
        filter.description(),
        if lines.is_empty() {
            "No matching statement text found."
        } else {
            "Closest passages from matching statements. PDF excerpts can include other dates; verify against the originals."
        }
    ));
    reply.lines = lines;
    if skipped > 0 {
        reply.lines.push(format!(
            "{skipped} PDFs had no readable text. Saved transactions were still searched."
        ));
    }
    if limited {
        reply
            .lines
            .push("Partial search: reached the statement or passage limit.".into());
    }
    Ok(reply)
}
