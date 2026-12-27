//! Stage one operates on a short first-page header, never on parsed postings.
use super::{DATES, MONTH, MONTHS, amounts, contains_any, currency, date, issuer};
use crate::{Error, Result, ai, valid_date};
use chrono::{Months, NaiveDate};
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthHint {
    /// Empty means the user must choose a month, not today's month.
    pub month: String,
    pub source: String,
    pub bank: String,
    pub currency: String,
    pub currency_defaulted: bool,
}

pub(super) fn bounds(month: &str) -> Result<(NaiveDate, NaiveDate)> {
    const INVALID: Error = Error::Invalid("Choose a valid statement month.");
    let start = format!("{month}-01");
    if !valid_date(&start) {
        return Err(INVALID);
    }
    let first = NaiveDate::parse_from_str(&start, "%Y-%m-%d").map_err(|_| INVALID)?;
    let last = first
        .checked_add_months(Months::new(1))
        .and_then(|d| d.pred_opt())
        .ok_or(INVALID)?;
    Ok((first, last))
}

pub fn month_bounds(month: &str) -> Result<(String, String)> {
    let (first, last) = bounds(month)?;
    Ok((first.to_string(), last.to_string()))
}

// Only fixed labels and normalized YYYY-MM values may reach the month model.
#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct MonthCue {
    label: &'static str,
    pub months: Vec<String>,
}

fn month_tokens(line: &str, month_first: bool) -> Vec<String> {
    static PAIR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i)\b(?:(?P<y>[12][0-9]{{3}})[ ./-]+(?P<m>{MONTH}|[01]?[0-9])|(?P<month>{MONTH}|[01]?[0-9])[ ./-]+(?P<year>[12][0-9]{{3}}))\b"
        )).unwrap()
    });
    // Consume complete dates first, so an invalid day cannot masquerade as
    // a valid MM/YYYY suffix and US statements use their own day order.
    let normalized = DATES.replace_all(line, |captures: &regex::Captures| {
        date(&captures[0], None, month_first)
            .map_or_else(|| " ".into(), |d| format!(" {} ", d.format("%Y-%m")))
    });
    PAIR.captures_iter(&normalized)
        .filter_map(|captures| {
            let y = captures
                .name("y")
                .or_else(|| captures.name("year"))?
                .as_str();
            let m = captures
                .name("m")
                .or_else(|| captures.name("month"))?
                .as_str();
            let number = MONTHS
                .iter()
                .position(|abbr| m.starts_with(abbr))
                .map(|n| n + 1)
                .or_else(|| m.parse::<usize>().ok())?;
            let candidate = format!("{y}-{number:02}");
            bounds(&candidate).ok().map(|_| candidate)
        })
        .take(4)
        .collect()
}

fn filename_month(filename: &str, month_first: bool) -> Option<String> {
    static COMPACT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b([12][0-9]{3})([01][0-9])([0-3][0-9])?\b").unwrap());
    let name = filename.to_ascii_uppercase().replace('_', " ");
    let name = COMPACT.replace_all(&name, |c: &regex::Captures| {
        if let Some(day) = c.get(3) {
            format!("{}-{}-{}", &c[1], &c[2], day.as_str())
        } else {
            format!("{}-{}", &c[1], &c[2])
        }
    });
    month_tokens(&name, month_first).pop()
}

fn label(line: &str) -> &'static str {
    if contains_any(
        line,
        &[
            "DUE DATE",
            "PAYMENT DUE",
            "PAY BY",
            "BIRTH",
            "DOB",
            "ISSUE DATE",
            "PRINTED",
            "EXPIR",
            "PREVIOUS STATEMENT",
            "LAST STATEMENT",
        ],
    ) {
        "ignore"
    } else if contains_any(line, &["PERIOD", "BILLING CYCLE", "STATEMENT FROM"]) {
        "period"
    } else if contains_any(
        line,
        &[
            "CLOSING DATE",
            "STATEMENT DATE",
            "STATEMENT AS AT",
            "STATEMENT END",
            "AS OF",
        ],
    ) {
        "closing"
    } else if line.contains("STATEMENT") {
        "statement"
    } else {
        "date"
    }
}

fn local_month(cues: &[MonthCue]) -> Option<String> {
    for label in ["period", "closing", "statement", "date"] {
        let mut ends = cues
            .iter()
            .filter(|c| c.label == label)
            .filter_map(|c| c.months.last());
        if let Some(first) = ends.next() {
            return ends.all(|other| other == first).then(|| first.clone());
        }
    }
    None
}

pub fn detect_month(text: &str, filename: &str, automatic: bool) -> MonthHint {
    detect_month_with_settings(text, filename, &ai::Settings::default(), automatic)
}

pub fn detect_month_with_settings(
    text: &str,
    filename: &str,
    settings: &ai::Settings,
    automatic: bool,
) -> MonthHint {
    preview_with_settings(text, filename, settings, automatic, |cues| {
        ai::choose_month(cues, settings)
    })
}

fn preview_with_settings(
    text: &str,
    filename: &str,
    settings: &ai::Settings,
    automatic: bool,
    choose: impl FnOnce(&[MonthCue]) -> Result<String>,
) -> MonthHint {
    let header = text
        .chars()
        .take(8192)
        .collect::<String>()
        .to_ascii_uppercase();
    let lines: Vec<_> = header
        .split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(60)
        .take_while(|line| {
            !(DATES.find(line).is_some_and(|d| d.start() == 0) && amounts(line).next().is_some())
        })
        .collect();
    let header = lines.join("\n");
    let (bank, month_first) = issuer(&header);
    let currency = currency::detect(&header, bank);
    let mut cues = Vec::new();
    let mut previous = "date";
    for line in lines {
        // Credit cards often print the next due date beside the closing date.
        let line = ["PAYMENT DUE", "DUE DATE"]
            .iter()
            .filter_map(|marker| line.find(marker))
            .min()
            .map(|i| &line[..i])
            .filter(|prefix| DATES.is_match(prefix))
            .unwrap_or(line);
        let mut role = label(line);
        let months = month_tokens(line, month_first);
        if months.is_empty() {
            previous = role;
            continue;
        }
        if role == "date" {
            role = previous;
        }
        previous = "date";
        if role == "ignore" {
            continue;
        }
        if months.len() == 2 && role == "date" && (line.contains(" TO ") || line.contains(" - ")) {
            role = "period";
        }
        let cue = MonthCue {
            label: role,
            months,
        };
        if !cues.contains(&cue) {
            cues.push(cue);
        }
        if cues.len() == 8 {
            break;
        }
    }

    let mut hint = MonthHint {
        bank: bank.into(),
        month: String::new(),
        source: "Choose a month".into(),
        currency: currency.unwrap_or("SGD").into(),
        currency_defaulted: currency.is_none(),
    };
    let requested = automatic && !cues.is_empty() && settings.models().month != "local";
    if requested
        && let Ok(month) = choose(&cues)
        && cues.iter().any(|cue| cue.months.contains(&month))
    {
        hint.month = month;
        hint.source = settings.provider.to_string();
        return hint;
    }
    if let Some(month) = local_month(&cues) {
        hint.month = month;
        hint.source = if requested {
            "Local fallback"
        } else {
            "Statement header"
        }
        .into();
    } else if let Some(month) = filename_month(filename, month_first) {
        hint.month = month;
        hint.source = "Filename".into();
    }
    hint
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn preview(
        text: &str,
        filename: &str,
        automatic: bool,
        choose: impl FnOnce(&[MonthCue]) -> Result<String>,
    ) -> MonthHint {
        preview_with_settings(text, filename, &ai::Settings::default(), automatic, choose)
    }

    #[test]
    fn provider_gets_only_month_clues_and_local_selection_skips_it() {
        let text = "DBS Account currency USD\nPeriod April 2026";
        let mut settings = ai::Settings {
            provider: ai::Provider::Ollama,
            ..Default::default()
        };
        let hint = preview_with_settings(text, "private.pdf", &settings, true, |cues| {
            assert_eq!(
                serde_json::to_value(cues).unwrap(),
                json!([{"label":"period","months":["2026-04"]}])
            );
            Ok("2026-04".into())
        });
        assert_eq!(hint.source, "Ollama");
        assert_eq!(hint.currency, "USD");
        settings.ollama.month = "local".into();
        let local = preview_with_settings(text, "private.pdf", &settings, true, |_| panic!());
        assert_eq!(local.source, "Statement header");
        assert_eq!(local.month, hint.month);
        assert_eq!(local.currency, hint.currency);
    }

    #[test]
    fn structured_month_models_receive_only_cues_and_must_choose_a_candidate() {
        let mut settings = ai::Settings::default();
        settings.openai.month = "gpt-6.1-terra".into();
        settings.rules.push(ai::Rule {
            contains: "GRAB".into(),
            category: crate::Category::Transport,
        });
        let text = "DBS USD\nStatement period March 2026 to April 2026\n01 Apr GRAB -3.50";
        for provider in [ai::Provider::OpenAI, ai::Provider::Ollama] {
            settings.provider = provider;
            for month in ["2026-03", "2026-07", "unknown"] {
                let hint = preview_with_settings(text, "private.pdf", &settings, true, |cues| {
                    ai::select_month(cues, &settings, |endpoint, body| {
                        assert_eq!(body["model"], settings.models().month);
                        for private in ["DBS", "USD", "GRAB", "3.50", "private.pdf"] {
                            assert!(!body.to_string().contains(private));
                        }
                        let result = json!({"month":month}).to_string();
                        Ok(match provider {
                            ai::Provider::OpenAI => {
                                assert!(endpoint.ends_with("/responses"));
                                assert_eq!(body["store"], false);
                                json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":result}]}]})
                            }
                            ai::Provider::Ollama => {
                                assert!(endpoint.ends_with("/api/chat"));
                                json!({"done":true,"message":{"role":"assistant","content":result}})
                            }
                        })
                    })
                });
                assert_eq!(hint.currency, "USD");
                if month == "2026-03" {
                    assert_eq!(hint.source, provider.to_string());
                    assert_eq!(hint.month, month);
                } else {
                    assert_eq!(hint.source, "Local fallback");
                    assert_eq!(hint.month, "2026-04");
                }
            }
        }
    }

    #[test]
    fn calendar_bounds_are_strict_and_include_leap_days() {
        for bad in [
            "",
            "2026-00",
            "2026-13",
            "2026-3",
            "2026-01-01",
            "1899-12",
            "2200-01",
        ] {
            assert!(month_bounds(bad).is_err(), "{bad}");
        }
        assert_eq!(
            month_bounds("2024-02").unwrap(),
            ("2024-02-01".into(), "2024-02-29".into())
        );
        assert_eq!(month_bounds("2199-12").unwrap().1, "2199-12-31");
    }

    #[test]
    fn detects_header_dates_without_using_postings_or_payment_deadlines() {
        for (header, expected) in [
            (
                "DBS\nPeriod 15 Dec 2025 to 14 Jan 2026\nPayment due 01/02/2026",
                "2026-01",
            ),
            (
                "OCBC Statement Date: 31 Mar 2026 Payment Due Date: 20 Apr 2026",
                "2026-03",
            ),
            ("Chase\nBilling cycle\n12/15/25 - 01/14/26", "2026-01"),
            ("Statement for SEPTEMBER 2025", "2025-09"),
            ("Statement month: 2026-02", "2026-02"),
            ("DBS\nStatement Date\n02/03/2026", "2026-03"),
            ("DBS\nStatement Date: 31/02/2026", ""),
            (
                "Singapore 202601\nDOB: 01/01/1980\nPayment due\n10/12/2026",
                "",
            ),
            ("01/09/2026 Merchant -22.00\n2026-02", ""),
        ] {
            let hint = preview(header, "test.pdf", false, |_| panic!("offline"));
            assert_eq!(hint.month, expected, "{header}");
        }
    }

    #[test]
    fn filename_is_only_a_local_fallback() {
        for name in ["DBS_Nov_2026.pdf", "private_202611.pdf", "UOB-20261130.pdf"] {
            let hint = preview("", name, true, |_| panic!("no header evidence"));
            assert_eq!(hint.month, "2026-11");
            assert_eq!(hint.source, "Filename");
        }
        assert_eq!(
            detect_month("Period: March 2025", "2026-11.pdf", false).month,
            "2025-03"
        );
    }

    #[test]
    fn month_request_contains_only_normalized_dates_and_fixed_labels() {
        let text = "OCBC\nCardholder: Alice 0123456789\nPeriod 10 Dec 2025 to 09 Jan 2026\n\
                    Payment due 02 Feb 2026\n01 Jan 2026 Merchant -17.45";
        let hint = preview(text, "private.pdf", true, |cues| {
            ai::month_decision(cues, |endpoint, body| {
                assert!(endpoint.ends_with("/decisions"));
                assert_eq!(
                    body["input"],
                    json!([{"role":"user","content":[{"type":"input_json",
                    "data":{"header_dates":[{"label":"period","months":["2025-12","2026-01"]}]}}]}])
                );
                assert_eq!(
                    body["questions"][0]["choices"],
                    json!([{"value":"2025-12"},{"value":"2026-01"},{"value":"unknown"}])
                );
                Ok(
                    json!({"answers":[{"type":"choice","name":"filing_month","confidence":0.96,"choice":"2026-01"}]}),
                )
            })
        });
        assert_eq!(
            (hint.month.as_str(), hint.source.as_str()),
            ("2026-01", "OpenAI")
        );
        for (choice, confidence) in [("2025-12", 0.1), ("2026-07", 0.99), ("unknown", 1.0)] {
            let hint = preview(text, "test.pdf", true, |cues| {
                ai::month_decision(cues, |_, _| {
                    Ok(
                        json!({"answers":[{"type":"choice","name":"filing_month","confidence":confidence,"choice":choice}]}),
                    )
                })
            });
            assert_eq!(hint.month, "2026-01");
            assert_eq!(hint.source, "Local fallback");
        }
        assert_eq!(
            preview(text, "test.pdf", true, |_| Err(Error::Missing)).month,
            "2026-01"
        );
    }

    #[test]
    fn confirmed_month_anchors_yearless_rows_and_extraction_but_not_explicit_dates() {
        let text = "DBS Savings SGD\nStatement Date: 30/11/2025\n\
                    31 Dec Cafe -4.50\n01 Jan Bus -1.20\n02/02/2026 Coffee -4.10";
        let draft = crate::parse_for_month(text, "dbs.pdf", "id", "2026-01").unwrap();
        assert_eq!(draft.statement.month(), "2026-01");
        assert_eq!(
            draft
                .statement
                .entries
                .iter()
                .map(|e| e.date.as_str())
                .collect::<Vec<_>>(),
            ["2025-12-31", "2026-01-01", "2026-02-02"]
        );
        assert!(draft.masked_text.contains("2026-01-01 to 2026-01-31"));
        assert!(!draft.warnings.iter().any(|w| w.contains("period")));
        assert!(crate::parse_for_month(text, "dbs.pdf", "id", "").is_err());
    }
}
