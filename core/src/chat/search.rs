//! Sparse TF-IDF and curated concept matches over the selected statements.
//! Nothing to install, upload, re-index after edits, or erase on PDF removal.
use super::{Filter, Reply, Store, money};
use crate::Result;
use concepts::CONCEPTS;
use std::collections::BTreeMap;

mod concepts;
#[cfg(test)]
mod tests;

const MAX_PASSAGES: usize = 8_000;
const MAX_PDFS: usize = 12;

// Share token boundaries between literal phrases, aliases and exclusions.
// E.g. "GO-JEK" and "GO*JEK" are equivalent, but "grab" isn't in "grabfood".
fn normalize(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn phrase(text: &str, words: &str) -> bool {
    text.match_indices(words).any(|(start, _)| {
        let end = start + words.len();
        (start == 0 || text[..start].ends_with(' '))
            && (end == text.len() || text[end..].starts_with(' '))
    })
}

pub(super) struct Concept {
    // Only these explicit, generic names may select a concept for totals.
    names: &'static [&'static str],
    related: &'static [&'static str],
    exclude: &'static [&'static str],
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Relevance {
    Related,
    Synonym,
    Keywords,
    Phrase,
    Verbatim,
}

impl Concept {
    pub(super) fn matches(&self, text: &str) -> bool {
        self.evidence(&normalize(text)).is_some()
    }

    // Only compute the dimension activated by the query. Don't count repeated
    // merchant names as stronger evidence than an actual name for the concept.
    fn evidence(&self, text: &str) -> Option<Relevance> {
        let any = |terms: &[&str]| terms.iter().any(|term| phrase(text, term));
        if any(self.exclude) {
            None
        } else if any(self.names) {
            Some(Relevance::Synonym)
        } else {
            any(self.related).then_some(Relevance::Related)
        }
    }
}

pub(super) fn concept(query: &str) -> Option<&'static Concept> {
    let query = normalize(query);
    CONCEPTS.iter().find(|c| c.names.contains(&query.as_str()))
}

// Search can show labelled related passages for specific terms too, e.g.
// "annual fee" → service fees. Never use that broader lookup for arithmetic.
fn search_concept(query: &str) -> Option<&'static Concept> {
    let lookup = |q: &str| concept(q).or_else(|| CONCEPTS.iter().find(|c| c.related.contains(&q)));
    lookup(query).or_else(|| {
        let (subject, suffix) = query.rsplit_once(' ')?;
        match suffix {
            "charges" | "payments" | "transactions" | "spending" | "expenses" | "fees" => {
                lookup(subject)
            }
            _ => None,
        }
    })
}

fn vector(normalized: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for term in normalized.split_whitespace() {
        *counts.entry(term.to_owned()).or_default() += 1;
    }
    counts
}

struct Passage {
    source: String,
    text: String,
    normalized: String,
    terms: BTreeMap<String, usize>,
}

impl Passage {
    fn new(source: String, text: String) -> Self {
        let normalized = normalize(&text);
        let terms = vector(&normalized);
        Self {
            source,
            text,
            normalized,
            terms,
        }
    }
}

fn rank(passages: Vec<Passage>, query: &str) -> Vec<String> {
    let verbatim = query.to_lowercase();
    let query = normalize(query);
    let query_terms = vector(&query);
    let expansion = search_concept(&query);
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
    // Require all keywords or positive concept evidence. A lone "sharing",
    // "delivery" or "fee" must not fill the five slots for a longer query.
    let mut hits = Vec::new();
    for passage in &passages {
        let (priority, related) = if phrase(&passage.normalized, &query) {
            if passage.text.to_lowercase().contains(&verbatim) {
                (Relevance::Verbatim, None)
            } else {
                (Relevance::Phrase, None)
            }
        } else if query_terms.keys().all(|t| passage.terms.contains_key(t)) {
            (Relevance::Keywords, None)
        } else if let Some(c) = expansion
            && let Some(strength) = c.evidence(&passage.normalized)
        {
            (strength, Some(c.names[0]))
        } else {
            continue;
        };
        // Query magnitude is constant across candidates, so omit it.
        let mut dot = 0.0;
        let mut norm = 0.0;
        for (term, count) in &passage.terms {
            let v = weight(term, *count);
            norm += v * v;
            if let Some(q) = query_terms.get(term) {
                dot += weight(term, *q) * v;
            }
        }
        hits.push((priority, dot / norm.sqrt().max(1.0), passage, related));
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)));
    hits.into_iter()
        .take(5)
        .map(|(_, _, p, related)| match related {
            Some(name) => format!("{} · Related: {name}\n{}", p.source, p.text),
            None => format!("{}\n{}", p.source, p.text),
        })
        .collect()
}

pub(super) fn statements(store: &Store, filter: &Filter) -> Result<Reply> {
    let query = filter.merchant.trim();
    if query.chars().count() > 80 || !query.chars().any(char::is_alphanumeric) {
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
            let passage = Passage::new(
                format!("{} · {kind}", s.filename),
                text.chars().take(320).collect(),
            );
            if !passage.terms.is_empty() {
                passages.push(passage);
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
    let lines = rank(passages, query);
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
