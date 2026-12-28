//! Small, synchronous C boundary. JSON mirrors the existing Codable models;
//! PDF bytes never go through JSON. The Swift actor serializes store access.
use crate::{
    Category, Entry, Error, MonthSummary, Result, Statement, Store, digest, parse, parse_cents,
    reports,
};
use serde::{Deserialize, Serialize};
use std::{ffi::c_void, panic::AssertUnwindSafe, ptr};

#[derive(Deserialize)]
#[serde(tag = "op", content = "data", rename_all = "camelCase")]
enum Request {
    DetectMonth {
        text: String,
        filename: String,
        automatic: bool,
        #[serde(default)]
        settings: crate::ai::Settings,
    },
    Currencies,
    MonthBounds(String),
    Parse {
        text: String,
        filename: String,
        id: String,
        automatic: bool,
        month: Option<String>,
        currency: Option<String>,
        #[serde(default)]
        settings: crate::ai::Settings,
    },
    AiSettings,
    SaveAiSettings(crate::ai::Settings),
    AiModels,
    Chat(crate::chat::Request),
    ApplyChat(String),
    OpenaiMode,
    ConfigureOpenai(crate::ai::Change),
    Suggest(String),
    ParseCents(String),
    Digest,
    Validate(Statement),
    ValidEntry(Entry),
    Resembles([Statement; 2]),
    StatementFlow(Statement),
    Summaries(Vec<Statement>),
    All,
    Insert(Statement),
    Update(Statement),
    Document(String),
    Remove(String),
    Worth,
    ChangeWorth(crate::worth::Change),
    RefreshStock(String),
    BrokerLogo(String),
    ParseReport {
        kind: reports::Kind,
        text: String,
        filename: String,
    },
    SaveReport(reports::Report),
    GetReport {
        kind: reports::Kind,
        month: String,
    },
    ReportPdf {
        kind: reports::Kind,
        month: String,
    },
    RemoveReport {
        kind: reports::Kind,
        month: String,
    },
    Broker(crate::broker::Action),
    CancelBroker,
}

fn json(value: impl Serialize) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&value)?)
}

fn handle(store: Option<&Store>, request: Request, pdf: &[u8]) -> Result<Vec<u8>> {
    let store = || store.ok_or(Error::Invalid("Open the ledger first."));
    match request {
        Request::DetectMonth {
            text,
            filename,
            automatic,
            settings,
        } => json(crate::detect_month_with_settings(
            &text, &filename, &settings, automatic,
        )),
        Request::Currencies => json(crate::currency_options()),
        Request::MonthBounds(month) => json(crate::month_bounds(&month)?),
        Request::Parse {
            text,
            filename,
            id,
            automatic,
            month,
            currency,
            settings,
        } => {
            let draft = match (month, currency) {
                (Some(month), Some(currency)) => {
                    crate::parse_for_import(&text, &filename, &id, &month, &currency)?
                }
                (Some(month), None) => crate::parse_for_month(&text, &filename, &id, &month)?,
                (None, _) => parse(&text, &filename, &id),
            };
            json(draft.with_ai(&settings, automatic))
        }
        Request::AiSettings => json(store()?.ai_settings()?),
        Request::Chat(request) => json(store()?.chat(request)?),
        Request::ApplyChat(proposal) => json(store()?.apply_chat(&proposal)?),
        Request::SaveAiSettings(settings) => json(store()?.save_ai_settings(&settings)?),
        Request::AiModels => json(serde_json::json!({
            "openai": crate::ai::model_options(crate::ai::Provider::OpenAI),
            "ollama": crate::ai::model_options(crate::ai::Provider::Ollama),
        })),
        Request::OpenaiMode => json(store()?.openai_mode()?),
        Request::ConfigureOpenai(change) => json(store()?.configure_openai(change)?),
        Request::Suggest(detail) => json(Category::suggest(&detail)),
        Request::ParseCents(text) => json(parse_cents(&text)),
        Request::Digest => json(digest(pdf)),
        Request::Validate(statement) => json(statement.validation_error()),
        Request::ValidEntry(entry) => json(entry.valid()),
        Request::Resembles([a, b]) => json(a.resembles(&b)),
        Request::StatementFlow(statement) => json(statement.cash_flow()),
        Request::Summaries(statements) => json(MonthSummary::grouped(&statements)),
        Request::All => json(store()?.all()?),
        Request::Insert(statement) => json(store()?.insert(&statement, pdf)?),
        Request::Update(statement) => json(store()?.update(&statement)?),
        Request::Document(id) => store()?.document(&id),
        Request::Remove(id) => json(store()?.remove(&id)?),
        Request::Worth => json(store()?.worth()?),
        Request::BrokerLogo(id) => reports::logo(&id)
            .map(<[u8]>::to_vec)
            .ok_or(Error::Invalid("No logo for this brokerage.")),
        Request::ParseReport {
            kind,
            text,
            filename,
        } => json(reports::parse(kind, &text, &filename, pdf)?),
        Request::SaveReport(report) => json(store()?.save_report(&report, pdf)?),
        Request::GetReport { kind, month } => json(store()?.report(kind, &month)?),
        Request::ReportPdf { kind, month } => store()?.report_pdf(kind, &month),
        Request::RemoveReport { kind, month } => json(store()?.remove_report(kind, &month)?),
        Request::Broker(action) => json(store()?.broker(action)?),
        Request::CancelBroker => json(crate::broker::cancel()),
        Request::ChangeWorth(change) => json(store()?.change_worth(change)?),
        Request::RefreshStock(id) => {
            let store = store()?;
            let state = store.worth()?;
            let stock = state
                .items
                .iter()
                .find(|p| {
                    state.connected
                        && p.id.as_ref() == Some(&id)
                        && p.kind == crate::worth::Kind::Stock
                        && p.currency == "USD"
                })
                .ok_or(Error::Invalid("Connect Finnhub and select a US stock."))?;
            let quote = crate::worth::fetch_quote(&stock.name)?;
            json(store.change_worth(crate::worth::Change::Quote(quote))?)
        }
    }
}

#[repr(C)]
pub struct Reply {
    bytes: *mut u8,
    len: usize,
    failed: bool,
}

fn reply(f: impl FnOnce() -> Result<Vec<u8>>) -> Reply {
    let (bytes, failed) = match std::panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(data)) => (data, false),
        Ok(Err(error)) => (error.to_string().into_bytes(), true),
        Err(_) => (b"Unable to process this ledger request.".to_vec(), true),
    };
    let len = bytes.len();
    Reply {
        bytes: Box::into_raw(bytes.into_boxed_slice()).cast(),
        len,
        failed,
    }
}

// The client borrows bytes only for the duration of one call. Swift Data
// may use a null base address for zero bytes; from_raw_parts may not.
unsafe fn borrowed<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, len) }
    }
}

/// # Safety
/// `out` must be writable and `path` must point to `len` bytes (0 for the local ledger).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cfo_open(path: *const u8, len: usize, out: *mut *mut Store) -> Reply {
    reply(|| {
        let store = if len == 0 {
            Store::local()?
        } else {
            let path = std::str::from_utf8(unsafe { borrowed(path, len) })
                .map_err(|_| Error::Invalid("Invalid ledger path."))?;
            Store::open(path)?
        };
        unsafe { *out = Box::into_raw(Box::new(store)) };
        Ok(Vec::new())
    })
}

/// # Safety
/// Pass a live, exclusively borrowed store (or null) and two readable buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cfo_call(
    store: *const Store,
    request: *const u8,
    len: usize,
    pdf: *const u8,
    pdf_len: usize,
) -> Reply {
    reply(|| {
        let request = serde_json::from_slice(unsafe { borrowed(request, len) })?;
        handle(unsafe { store.as_ref() }, request, unsafe {
            borrowed(pdf, pdf_len)
        })
    })
}

/// # Safety
/// Borrow a live store exclusively and a readable chat request for this call.
/// `progress` must accept `context` until this function returns, must not
/// reenter the store, and may only borrow the UTF-8 bytes during the callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cfo_chat(
    store: *const Store,
    request: *const u8,
    len: usize,
    progress: unsafe extern "C" fn(*const c_void, *const u8, usize),
    context: *const c_void,
) -> Reply {
    reply(|| {
        let store = unsafe { &*store };
        let request = serde_json::from_slice(unsafe { borrowed(request, len) })?;
        json(store.chat_with_progress(request, |step| unsafe {
            progress(context, step.as_ptr(), step.len())
        })?)
    })
}

/// # Safety
/// Call once per returned Reply, with the original pointer and length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cfo_free(reply: Reply) {
    unsafe {
        drop(Box::from_raw(ptr::slice_from_raw_parts_mut(
            reply.bytes,
            reply.len,
        )))
    }
}

/// # Safety
/// Call once for a live handle after its last use.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cfo_close(store: *mut Store) {
    unsafe { drop(Box::from_raw(store)) }
}
