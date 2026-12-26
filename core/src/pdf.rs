use crate::{Error, ParseResult, Result, digest, parse};
use pdf_extract::{Document, PlainTextOutput, output_doc};

const INVALID: Error = Error::Invalid("Unable to read this PDF.");

/// Portable text path. The Mac client can also feed PDFKit/Vision output
/// directly to `parse`, keeping all interpretation and classification shared.
pub fn parse_pdf(data: &[u8], filename: &str) -> Result<ParseResult> {
    if data.len() > 100_000_000 {
        return Err(Error::Invalid("Choose a PDF up to 100 MB."));
    }
    // Some malformed font/resource tables can make the decoder panic. Reject
    // that document without losing the rest of a batch.
    let text = std::panic::catch_unwind(|| extract(data)).map_err(|_| INVALID)??;
    let mut result = parse(&text, filename, &digest(data));
    if text.trim().is_empty() {
        result.warnings.insert(
            0,
            "No text layer. Use a searchable PDF or enter the rows manually.".into(),
        );
    }
    Ok(result)
}

fn extract(data: &[u8]) -> Result<String> {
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
    output_doc(&document, &mut PlainTextOutput::new(&mut text)).map_err(|_| INVALID)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdf_extract::{Stream, dictionary};

    #[test]
    fn import_searchable_statement() {
        let mut doc = Document::new();
        let pages = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let contents = doc.add_object(Stream::new(
            dictionary! {},
            b"BT /F1 12 Tf 40 750 Td
            (DBS Savings Account Statement SGD) Tj 0 -22 Td
            (Period: 01/01/2026 to 31/01/2026) Tj 0 -22 Td
            (01/01/2026 Salary +1500.00) Tj 0 -22 Td
            (03/01/2026 Cafe -25.10) Tj ET"
                .to_vec(),
        ));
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
