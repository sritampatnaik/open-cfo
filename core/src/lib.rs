//! Local finance logic shared by the SwiftUI and portable desktop clients.
pub mod ai;
pub mod broker;
pub mod chat;
mod ledger;
mod parser;
pub mod reports;
mod store;
pub mod worth;

#[cfg(feature = "pdf")]
mod pdf;

#[cfg(target_os = "macos")]
mod swift;

pub use ledger::*;
pub use parser::{
    MonthHint, currency_options, detect_month, detect_month_with_settings, month_bounds, parse,
    parse_for_import, parse_for_month,
};
#[cfg(feature = "pdf")]
pub use pdf::{
    parse_pdf, parse_pdf_for_import, parse_pdf_for_month, preview_pdf, preview_pdf_with_settings,
};
pub use store::Store;

use sha2::{Digest, Sha256};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("This statement is already saved.")]
    Duplicate,
    #[error("The saved statement could not be found.")]
    Missing,
    #[error("Could not access local data: {0}")]
    Io(#[from] std::io::Error),
    #[error("Could not access the ledger: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("Could not read the ledger data: {0}")]
    Json(#[from] serde_json::Error),
}

pub fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}
