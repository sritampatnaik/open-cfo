//! Local hints only. Never send header text or currency candidates to the month model.
use super::{DATES, amounts, contains_any};
use iso_currency::Currency;
use regex::Regex;
use std::sync::LazyLock;

const COMMON: &[&str] = &[
    "SGD", "USD", "INR", "EUR", "GBP", "AUD", "HKD", "MYR", "JPY", "CNY", "CAD", "NZD", "CHF",
    "THB", "IDR", "PHP", "KRW", "TWD", "AED",
];

/// Current ISO 4217 currencies, excluding funds, metals and reserved codes.
pub fn currency_options() -> &'static [&'static str] {
    static CODES: LazyLock<Vec<&str>> = LazyLock::new(|| {
        // ISO numeric codes have three digits. Keep the remaining choices alphabetical.
        let mut codes: Vec<_> = (0..=999)
            .filter_map(Currency::from_numeric)
            .filter(|c| c.flags().is_empty())
            .map(|c| c.code())
            .collect();
        codes.sort_unstable_by_key(|&code| {
            (
                COMMON
                    .iter()
                    .position(|&c| c == code)
                    .unwrap_or(COMMON.len()),
                code,
            )
        });
        codes
    });
    &CODES
}

pub(super) fn confirmed(value: &str) -> crate::Result<&'static str> {
    let value = value.trim();
    currency_options()
        .iter()
        .copied()
        .find(|code| code.eq_ignore_ascii_case(value))
        .ok_or(crate::Error::Invalid("Choose a valid statement currency."))
}

// Both preview and extraction pass an uppercase header, cut off before postings.
pub(super) fn detect(header: &str, bank: &str) -> Option<&'static str> {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?x)
            \b(?:US|U\.S\.|SG?|HK|AU?|CA|NZ|NT)\$ | [₹€£$] | \bRS\b |
            \b(?:(?:SINGAPORE|U\.?S\.?|UNITED\s+STATES)\s+DOLLARS? |
            INDIAN\s+RUPEES? | [A-Z]{3})\b",
        )
        .unwrap()
    });
    let mut best = 0;
    let mut candidate = None;
    let mut issuer_hint = None;
    for line in header.lines().map(str::trim) {
        if DATES.find(line).is_some_and(|d| d.start() == 0) {
            continue;
        }
        let foreign = contains_any(
            line,
            &[
                "FOREIGN",
                "ORIGINAL",
                "EXCHANGE RATE",
                "FX RATE",
                "TRANSACTION CURRENCY",
            ],
        );
        let summary = contains_any(
            line,
            &[
                "BALANCE",
                "TOTAL DUE",
                "AMOUNT DUE",
                "PAYMENT DUE",
                "CREDIT LIMIT",
            ],
        );
        // A merchant and its foreign amount can wrap onto their own undated line.
        if !summary && !line.contains("CURRENCY") && amounts(line).next().is_some() {
            continue;
        }
        for token in TOKEN.find_iter(line) {
            let prefix = line[..token.start()].trim_end_matches([' ', ':', '-', '(', '=']);
            let specific = [
                "ACCOUNT CURRENCY",
                "BILLING CURRENCY",
                "STATEMENT CURRENCY",
                "BASE CURRENCY",
            ]
            .iter()
            .any(|label| prefix.ends_with(label));
            if foreign && !specific {
                continue;
            }
            let declared = prefix.ends_with("CURRENCY") || prefix.ends_with("AMOUNTS IN");
            let code = match token.as_str() {
                // Shared symbols need a recognizable issuer and never override an explicit code.
                "$" if matches!(bank, "Chase" | "Wells Fargo" | "Bank of America") => {
                    issuer_hint = Some("USD");
                    continue;
                }
                "RS" if matches!(bank, "HDFC" | "ICICI" | "SBI" | "Axis Bank") => {
                    issuer_hint = Some("INR");
                    continue;
                }
                "S$" | "SG$" => "SGD",
                "US$" | "U.S.$" => "USD",
                "₹" => "INR",
                "€" => "EUR",
                "£" => "GBP",
                "HK$" => "HKD",
                "A$" | "AU$" => "AUD",
                "CA$" => "CAD",
                "NZ$" => "NZD",
                "NT$" => "TWD",
                name if name.starts_with("SINGAPORE") => "SGD",
                name if name.starts_with("INDIAN") => "INR",
                name if name.contains("DOLLAR") => "USD",
                // ISO codes include ordinary words such as ALL, TRY and PEN.
                raw if declared
                    || line == raw
                    || COMMON.contains(&raw)
                    || line[..token.start()].ends_with('(') =>
                {
                    let Ok(code) = confirmed(raw) else { continue };
                    code
                }
                _ => continue,
            };
            // Prefer an explicit account label over summary and incidental mentions.
            // Conflicting codes at the highest rank need user confirmation.
            let rank = if specific {
                4
            } else if declared {
                3
            } else if summary
                || contains_any(line, &["ACCOUNT", "STATEMENT", "SAVINGS", "CHECKING"])
            {
                2
            } else {
                1
            };
            if rank > best {
                best = rank;
                candidate = Some(code);
            } else if rank == best && candidate != Some(code) {
                candidate = None;
            }
        }
    }
    if best == 0 { issuer_hint } else { candidate }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{detect_month, parse_for_import};

    #[test]
    fn picker_and_import_accept_the_same_iso_currencies() {
        let codes = crate::currency_options();
        assert_eq!(&codes[..3], ["SGD", "USD", "INR"]);
        assert!(codes.len() > 100);
        for (i, code) in codes.iter().enumerate() {
            assert!(!codes[..i].contains(code));
            assert!(Currency::from_code(code).unwrap().flags().is_empty());
            assert_eq!(confirmed(code).unwrap(), *code);
        }
    }

    #[test]
    fn detects_header_context_before_any_foreign_postings() {
        for (header, expected) in [
            ("DBS Savings Account Statement S$", "SGD"),
            ("Singapore Dollar Account", "SGD"),
            ("DBS Current account US$", "USD"),
            ("All amounts in us dollars", "USD"),
            ("Chase Checking\nOpening Balance $10.00", "USD"),
            ("Chase Checking CAD\nOpening Balance $10.00", "CAD"),
            ("HDFC\nBalance ₹1,000.00", "INR"),
            ("ICICI\nAmount due Rs. 120.00", "INR"),
            ("Credit Card Statement inr", "INR"),
            ("USD Savings\nAccount currency: HKD", "HKD"),
            ("Foreign currency: USD Billing currency: SGD", "SGD"),
            ("Currency: ZAR", "ZAR"),
            ("Account balance (€)", "EUR"),
        ] {
            let text = format!("{header}\nStatement date 30 Apr 2026\n01 Apr Cafe GBP 9.50");
            let hint = detect_month(&text, "private.pdf", false);
            assert_eq!(hint.month, "2026-04");
            assert_eq!(hint.currency, expected, "{header}");
            assert!(!hint.currency_defaulted);
        }
    }

    #[test]
    fn ambiguous_or_missing_headers_default_to_sgd() {
        for text in [
            "",
            "Statement balance $100.00",
            "Balance ¥",
            "Amount due Rs. 120.00",
            "ALL TRANSACTIONS\n01 Apr Cafe USD 9.50",
            "Multi-currency account USD EUR",
            "Foreign currency: USD",
            "01 Apr Cafe\nUS$9.50",
        ] {
            let hint = detect_month(text, "USD_202604.pdf", false);
            assert_eq!(hint.currency, "SGD", "{text}");
            assert_eq!(
                serde_json::to_value(hint).unwrap()["currencyDefaulted"],
                true
            );
        }
    }

    #[test]
    fn confirmed_currency_replaces_the_header_in_the_draft_and_masked_input() {
        let text = "DBS Savings SGD\n01 Apr Cafe -9.50";
        let parse = |currency| parse_for_import(text, "private.pdf", "id", "2026-04", currency);
        let draft = parse(" usd ").unwrap();
        assert_eq!(draft.statement.currency, "USD");
        assert_eq!(draft.statement.entries[0].cents, -950);
        assert!(
            draft
                .masked_text
                .lines()
                .next()
                .unwrap()
                .contains(" · USD · ")
        );
        assert!(!draft.masked_text.contains("SGD"));
        for invalid in ["", "XXX", "XAU", "ZZZ", "USD\nInjected header"] {
            assert!(parse(invalid).is_err(), "{invalid}");
        }
    }
}
