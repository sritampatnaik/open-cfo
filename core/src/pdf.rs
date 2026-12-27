use crate::{
    Error, MonthHint, ParseResult, Result, ai, detect_month_with_settings, digest, parse,
    parse_for_import, parse_for_month,
};
use pdf_extract::{Document, PlainTextOutput, output_doc, output_doc_page};

const INVALID: Error = Error::Invalid("Unable to read this PDF.");

/// Portable text path. The Mac client can also feed PDFKit/Vision output
/// directly to `parse`, keeping all interpretation and classification shared.
pub fn parse_pdf(data: &[u8], filename: &str) -> Result<ParseResult> {
    parse_document(data, |text, id| Ok(parse(text, filename, id)))
}

/// Stage one reads only page one; it neither constructs postings nor prepares
/// the masked transaction text used by the second pass.
pub fn preview_pdf(
    data: &[u8],
    filename: &str,
    automatic: impl FnOnce() -> bool,
) -> Result<MonthHint> {
    preview_pdf_with_settings(data, filename, &ai::Settings::default(), automatic)
}

pub fn preview_pdf_with_settings(
    data: &[u8],
    filename: &str,
    settings: &ai::Settings,
    automatic: impl FnOnce() -> bool,
) -> Result<MonthHint> {
    let header = read_text(data, true)?;
    // Evaluate after local decoding so closing the queue during a slow read
    // doesn't start a new network request.
    Ok(detect_month_with_settings(
        &header,
        filename,
        settings,
        automatic(),
    ))
}

pub fn parse_pdf_for_month(data: &[u8], filename: &str, month: &str) -> Result<ParseResult> {
    parse_document(data, |text, id| parse_for_month(text, filename, id, month))
}

pub fn parse_pdf_for_import(
    data: &[u8],
    filename: &str,
    month: &str,
    currency: &str,
) -> Result<ParseResult> {
    parse_document(data, |text, id| {
        parse_for_import(text, filename, id, month, currency)
    })
}

fn parse_document(
    data: &[u8],
    parse: impl FnOnce(&str, &str) -> Result<ParseResult>,
) -> Result<ParseResult> {
    let text = read_text(data, false)?;
    let mut result = parse(&text, &digest(data))?;
    if text.trim().is_empty() {
        result.warnings.insert(
            0,
            "No text layer. Use a searchable PDF or enter the rows manually.".into(),
        );
    }
    Ok(result)
}

pub(crate) fn read_text(data: &[u8], first_only: bool) -> Result<String> {
    if data.len() > 100_000_000 {
        return Err(Error::Invalid("Choose a PDF up to 100 MB."));
    }
    // Some malformed font/resource tables can make the decoder panic. Reject
    // that document without losing the rest of a batch.
    std::panic::catch_unwind(|| extract(data, first_only)).map_err(|_| INVALID)?
}

fn extract(data: &[u8], first_only: bool) -> Result<String> {
    let document = Document::load_mem(data).map_err(|_| INVALID)?;
    if document.is_encrypted() {
        return Err(Error::Invalid(
            "This PDF is locked. Choose an unlocked copy.",
        ));
    }
    match document.page_iter().take(501).count() {
        0 => return Err(INVALID),
        501 => return Err(Error::Invalid("Choose a PDF up to 500 pages.")),
        _ => {}
    }
    let mut text = String::new();
    let mut output = PlainTextOutput::new(&mut text);
    if first_only {
        output_doc_page(&document, &mut output, 1)
    } else {
        output_doc(&document, &mut output)
    }
    .map_err(|_| INVALID)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdf_extract::{Stream, dictionary};

    fn searchable_pdf(contents: &[u8]) -> Vec<u8> {
        let mut doc = Document::new();
        let pages = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let contents = doc.add_object(Stream::new(dictionary! {}, contents.to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => contents,
            "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } }
        });
        doc.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()]
            }
            .into(),
        );
        let root = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
        doc.trailer.set("Root", root);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn investment_pdfs_use_their_own_local_review_path() {
        use crate::reports::{self, Kind};
        let bytes = searchable_pdf(
            b"BT /F1 12 Tf 40 750 Td
            (Endowus Statement period: 01/11/2025 - 30/11/2025) Tj 0 -22 Td
            (Fund name Funding source Latest value) Tj 0 -22 Td
            (Global Equity CPF SGD 2,000.00) Tj 0 -22 Td
            (Bond Fund SRS SGD 500.00) Tj ET",
        );
        let report = reports::parse_pdf(Kind::Endowus, &bytes, "investments.pdf").unwrap();
        assert_eq!(report.month, "2025-11");
        assert_eq!(report.total, 250000);
        assert_eq!(report.rows.len(), 2);
        let cpf = searchable_pdf(
            b"BT /F1 12 Tf 40 750 Td
            (CPF Balances as of 30 November 2025) Tj 0 -22 Td
            (Ordinary Account 100.00) Tj 0 -22 Td
            (Special Account 300.00) Tj 0 -22 Td
            (MediSave Account 250.00) Tj ET",
        );
        let balances = reports::parse_pdf(Kind::Cpf, &cpf, "cpf.pdf").unwrap();
        assert_eq!(balances.total, 65000);
        let store = crate::Store::open(":memory:").unwrap();
        store.save_report(&report, &bytes).unwrap();
        let state = store.save_report(&balances, &cpf).unwrap();
        assert_eq!(state.total, 315000);
        assert_eq!(store.report_pdf(Kind::Cpf, "2025-11").unwrap(), cpf);
        assert!(store.all().unwrap().is_empty());
        assert!(reports::parse_pdf(Kind::Endowus, b"invalid", "bad.pdf").is_err());
    }

    #[test]
    fn chat_search_ranks_private_pdf_passages_without_saving_an_index() {
        let bytes = searchable_pdf(
            b"BT /F1 12 Tf 40 750 Td
            (DBS Savings Account Statement SGD) Tj 0 -22 Td
            (Period: 01/01/2026 to 31/01/2026) Tj 0 -22 Td
            (01/01/2026 Salary +1500.00) Tj 0 -22 Td
            (Service fee: see website) Tj 0 -22 Td
            (Your annual fee is waived) Tj ET",
        );
        let statement = parse_pdf(&bytes, "private.pdf").unwrap().statement;
        let store = crate::Store::open(":memory:").unwrap();
        store.insert(&statement, &bytes).unwrap();
        let search = || {
            store
                .chat(crate::chat::Request {
                    question: "Search statements for ANNUAL fee".into(),
                    month: "2026-01".into(),
                    currency: "SGD".into(),
                    context: None,
                    model: "local".into(),
                    provider: "local".into(),
                    share_summaries: false,
                })
                .unwrap()
        };
        let reply = search();
        assert!(reply.lines[0].contains("private.pdf · PDF"));
        assert!(reply.lines[0].contains("annual fee is waived"));
        assert!(reply.lines[1].contains("Service fee"));
        assert!(reply.context.is_none());
        store.remove(&statement.id).unwrap();
        assert!(search().lines.is_empty());
    }

    #[test]
    fn import_searchable_statement() {
        let bytes = searchable_pdf(
            b"BT /F1 12 Tf 40 750 Td
            (DBS Savings Account Statement SGD) Tj 0 -22 Td
            (Period: 01/01/2026 to 31/01/2026) Tj 0 -22 Td
            (01/01/2026 Salary +1500.00) Tj 0 -22 Td
            (03/01/2026 Cafe -25.10) Tj ET",
        );
        let preview = preview_pdf(&bytes, "test.pdf", || false).unwrap();
        assert_eq!(preview.month, "2026-01");
        assert_eq!(preview.bank, "DBS");
        assert_eq!(preview.currency, "SGD");
        assert!(!preview.currency_defaulted);
        let edited = parse_pdf_for_import(&bytes, "test.pdf", &preview.month, "USD").unwrap();
        assert_eq!(edited.statement.currency, "USD");
        assert!(
            edited
                .masked_text
                .lines()
                .next()
                .unwrap()
                .contains(" · USD · ")
        );
        assert!(parse_pdf_for_import(&bytes, "test.pdf", &preview.month, "XXX").is_err());
        let confirmed = parse_pdf_for_month(&bytes, "test.pdf", "2026-02").unwrap();
        assert_eq!(confirmed.statement.month(), "2026-02");
        assert_eq!(confirmed.statement.entries[0].date, "2026-01-01");
        let statement = parse_pdf(&bytes, "test.pdf").unwrap().statement;
        assert_eq!(statement.validation_error(), None);
        assert_eq!(
            statement
                .entries
                .iter()
                .map(|row| row.cents)
                .collect::<Vec<_>>(),
            [150000, -2510]
        );
        assert!(parse_pdf(b"invalid", "bad.pdf").is_err());
    }
}
