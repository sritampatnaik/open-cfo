//! Local investment snapshots. These PDFs never enter the transaction importer,
//! brokerage OAuth flow, or the optional statement AI pipeline.
use crate::{Error, Result, Store, digest, month_bounds, parse_cents, worth::Snapshot};
use chrono::{DateTime, Datelike, FixedOffset, Months, NaiveDate, Utc};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::time::SystemTime;

mod extract;
pub use extract::parse;
#[cfg(test)]
mod tests;

pub fn logo(id: &str) -> Option<&'static [u8]> {
    match id {
        "endowus" => Some(include_bytes!("../assets/endowus.png")),
        "saxo" => Some(include_bytes!("../assets/saxo.png")),
        _ => None,
    }
}

#[cfg(feature = "pdf")]
pub fn parse_pdf(kind: Kind, bytes: &[u8], filename: &str) -> Result<Report> {
    let text = crate::pdf::read_text(bytes, false)?;
    parse(kind, &text, filename, bytes)
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Endowus,
    Cpf,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Endowus => "endowus",
            Self::Cpf => "cpf",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Balance {
    pub name: String,
    pub funding: String,
    pub amount: String,
    pub included: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub kind: Kind,
    pub month: String,
    pub filename: String,
    pub digest: String,
    pub rows: Vec<Balance>,
    #[serde(skip_deserializing)]
    pub total: i64,
    #[serde(skip_deserializing)]
    pub value: Option<i64>,
    #[serde(skip_deserializing)]
    pub warning: String,
}

const CPF_NAMES: [&str; 3] = ["Ordinary Account", "Special Account", "MediSave Account"];
const MISSING: Error = Error::Invalid("This investment report is no longer available.");

impl Report {
    pub fn cpf(month: &str) -> Self {
        Self {
            kind: Kind::Cpf,
            month: month.into(),
            rows: CPF_NAMES
                .map(|name| Balance {
                    name: name.into(),
                    included: true,
                    ..Balance::default()
                })
                .to_vec(),
            ..Self::default()
        }
    }

    fn checked_total(&self) -> Result<i64> {
        if self.kind == Kind::Cpf
            && (self.rows.len() != 3
                || self.rows.iter().zip(CPF_NAMES).any(|(row, name)| {
                    row.name != name || !row.included || !row.funding.is_empty()
                }))
        {
            return Err(Error::Invalid(
                "Enter Ordinary, Special and MediSave balances.",
            ));
        }
        if self.rows.is_empty() || self.rows.len() > 500 {
            return Err(Error::Invalid("Enter between 1 and 500 balances."));
        }
        let mut total = 0_i64;
        for row in &self.rows {
            if row.name.trim().is_empty()
                || row.name.chars().count() > 160
                || row.name.chars().any(char::is_control)
            {
                return Err(Error::Invalid(
                    "Enter an investment name of 1–160 characters.",
                ));
            }
            if self.kind == Kind::Endowus
                && !matches!(row.funding.as_str(), "Cash" | "CPF" | "SRS" | "Other")
            {
                return Err(Error::Invalid(
                    "Choose Cash, CPF, SRS or Other for each investment.",
                ));
            }
            let cents = parse_cents(&row.amount).filter(|n| *n >= 0)
                .ok_or(Error::Invalid("Enter each SGD balance with up to two decimal places. Use 0 for empty accounts."))?;
            if row.included {
                total = total
                    .checked_add(cents)
                    .ok_or(Error::Invalid("Report total is too large."))?;
            }
        }
        Ok(total)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Reports {
    pub current: String,
    pub expected: String,
    pub status: String,
    pub months: Vec<String>,
    pub missing: Vec<String>,
    pub endowus: Option<Report>,
    pub cpf: Option<Report>,
}

fn today() -> NaiveDate {
    let now: DateTime<Utc> = SystemTime::now().into();
    now.with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap())
        .date_naive()
}

fn key(day: NaiveDate) -> String {
    day.format("%Y-%m").to_string()
}

impl Reports {
    // Endowus SG normally publishes the preceding month's report within the
    // first two weeks. A missing upload isn't evidence the report is available.
    fn tracking(today: NaiveDate, months: Vec<String>) -> Self {
        let previous = today.with_day(1).unwrap() - Months::new(1);
        let expected = key(previous);
        let label = previous.format("%B %Y");
        let publishing = today.day() <= 14;
        let status = if months.contains(&expected) {
            format!("{label} uploaded")
        } else if publishing {
            format!("{label} not uploaded · usually available by mid-month")
        } else {
            format!("Upload the {label} statement")
        };
        let mut missing = Vec::new();
        if let Some(first) = months.last() {
            let mut cursor = previous - Months::new(u32::from(publishing));
            // Track gaps only from the first statement, not before enrollment.
            while cursor.year() >= 1900 && &key(cursor) >= first {
                let month = key(cursor);
                if months.binary_search_by(|m| month.cmp(m)).is_err() {
                    missing.push(month);
                }
                cursor = cursor - Months::new(1);
            }
        }
        Self {
            current: key(today),
            expected,
            months,
            missing,
            status,
            ..Self::default()
        }
    }
}

impl Store {
    pub(crate) fn reports(&self) -> Result<Reports> {
        let mut query = self.0.prepare(
            "SELECT month FROM investment_reports WHERE kind='endowus' ORDER BY month DESC",
        )?;
        let months = query
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let mut reports = Reports::tracking(today(), months);
        if let Some(month) = reports.months.first() {
            reports.endowus = Some(self.report(Kind::Endowus, month)?);
        }
        let cpf: Option<String> = self
            .0
            .query_row(
                "SELECT month FROM investment_reports WHERE kind='cpf'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(month) = cpf {
            reports.cpf = Some(self.report(Kind::Cpf, &month)?);
        }
        Ok(reports)
    }

    pub fn report(&self, kind: Kind, month: &str) -> Result<Report> {
        let (filename, digest, balances): (String, String, Vec<u8>) = self.0.query_row(
            "SELECT filename, COALESCE(digest,''), balances FROM investment_reports WHERE kind=? AND month=?",
            params![kind.key(), month], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))
        ).optional()?.ok_or(MISSING)?;
        let mut report = Report {
            kind,
            month: month.into(),
            filename,
            digest,
            rows: serde_json::from_slice(&balances)?,
            ..Report::default()
        };
        report.total = report.checked_total()?;
        Ok(report)
    }

    pub fn report_pdf(&self, kind: Kind, month: &str) -> Result<Vec<u8>> {
        self.0.query_row(
            "SELECT document FROM investment_reports WHERE kind=? AND month=? AND document IS NOT NULL",
            params![kind.key(), month], |r| r.get(0)
        ).optional()?.ok_or(MISSING)
    }

    pub fn save_report(&self, report: &Report, pdf: &[u8]) -> Result<Snapshot> {
        month_bounds(&report.month)?;
        if report.month > key(today()) {
            return Err(Error::Invalid("Choose a month that isn’t in the future."));
        }
        report.checked_total()?;
        let manual = pdf.is_empty()
            && report.kind == Kind::Cpf
            && report.filename.is_empty()
            && report.digest.is_empty();
        if !manual
            && (pdf.is_empty()
                || pdf.len() > 100_000_000
                || report.filename.is_empty()
                || !pdf.starts_with(b"%PDF-")
                || digest(pdf) != report.digest)
        {
            return Err(Error::Invalid(
                "The report PDF is missing or changed. Open the PDF again.",
            ));
        }
        let tx = self.0.unchecked_transaction()?;
        // CPF is a single editable balance, unlike Endowus monthly history.
        if report.kind == Kind::Cpf {
            tx.execute("DELETE FROM investment_reports WHERE kind='cpf'", [])?;
        }
        if !manual && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM investment_reports WHERE digest=? AND (kind<>? OR month<>?))",
            params![report.digest, report.kind.key(), report.month], |r| r.get::<_,bool>(0)
        )? {
            return Err(Error::Invalid("This PDF is already saved under a different report. Check the month."));
        }
        tx.execute(
            "INSERT INTO investment_reports (kind,month,filename,digest,balances,document)
             VALUES (?,?,?,?,?,?) ON CONFLICT(kind,month) DO UPDATE SET
             filename=excluded.filename,digest=excluded.digest,balances=excluded.balances,document=excluded.document",
            params![report.kind.key(), report.month, report.filename, (!manual).then_some(&report.digest),
                    serde_json::to_vec(&report.rows)?, (!manual).then_some(pdf)],
        )?;
        let snapshot = self.worth()?;
        tx.commit()?;
        Ok(snapshot)
    }

    pub fn remove_report(&self, kind: Kind, month: &str) -> Result<Snapshot> {
        let tx = self.0.unchecked_transaction()?;
        if tx.execute(
            "DELETE FROM investment_reports WHERE kind=? AND month=?",
            params![kind.key(), month],
        )? == 0
        {
            return Err(MISSING);
        }
        let snapshot = self.worth()?;
        tx.commit()?;
        Ok(snapshot)
    }
}
