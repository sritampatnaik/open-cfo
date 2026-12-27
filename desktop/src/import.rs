use crate::{review::Review, style};
use eframe::egui::{self, CentralPanel, Label, RichText, ScrollArea, Ui, vec2};
use open_cfo_core::{
    Error, Result, Statement,
    ai::{Provider, Settings},
    digest, parse_pdf_for_import, preview_pdf_with_settings,
};
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Weak};
use std::thread;

pub enum QueueAction {
    None,
    Cancel,
    Next,
}

struct Preview {
    digest: String,
    bank: String,
    source: String,
    month: style::MonthChoice,
    currency: String,
    currency_defaulted: bool,
    included: bool,
}

struct Item {
    path: PathBuf,
    preview: Option<Result<Preview>>,
}

struct Confirmed {
    path: PathBuf,
    digest: String,
    month: String,
    currency: String,
}

pub struct MonthQueue {
    items: Vec<Item>,
    reader: Batch<Preview>,
    settings: Settings,
    automatic: bool,
}

impl MonthQueue {
    pub fn scan(
        paths: Vec<PathBuf>,
        known: &[Statement],
        settings: Settings,
        automatic: bool,
        ctx: egui::Context,
    ) -> Result<Self> {
        let items = paths
            .iter()
            .map(|path| Item {
                path: path.clone(),
                preview: None,
            })
            .collect();
        let snapshot = settings.clone();
        let reader = Batch::start(paths, known, ctx, move |path, seen, active| {
            let (bytes, digest) = read_unique(&path, seen, None, active)?;
            let hint = preview_pdf_with_settings(&bytes, &filename(&path), &snapshot, || {
                automatic && active.upgrade().is_some()
            })?;
            Ok(Preview {
                digest,
                bank: hint.bank,
                source: hint.source,
                month: style::MonthChoice::new(&hint.month),
                currency: hint.currency,
                currency_defaulted: hint.currency_defaulted,
                included: true,
            })
        })?;
        Ok(Self {
            items,
            reader,
            settings,
            automatic,
        })
    }

    fn poll(&mut self) {
        while let Some((i, result)) = self.reader.poll() {
            self.items[i].preview = Some(result);
        }
    }

    fn selected(&self) -> impl Iterator<Item = (&Path, &Preview)> {
        self.items.iter().filter_map(|item| match &item.preview {
            Some(Ok(p)) if p.included => Some((item.path.as_path(), p)),
            _ => None,
        })
    }

    fn ready(&self) -> bool {
        self.reader.done()
            && self.selected().next().is_some()
            && self.selected().all(|(_, p)| p.month.complete())
    }

    fn confirmed(&self) -> Result<Vec<Confirmed>> {
        if !self.ready() {
            return Err(Error::Invalid(
                "Choose a month and year for each selected PDF.",
            ));
        }
        self.selected()
            .map(|(path, p)| {
                Ok(Confirmed {
                    path: path.to_owned(),
                    digest: p.digest.clone(),
                    currency: p.currency.clone(),
                    month: p
                        .month
                        .key()
                        .ok_or(Error::Invalid("Missing statement month."))?,
                })
            })
            .collect()
    }

    fn transaction_provider(&self) -> Option<Provider> {
        let models = self.settings.models();
        (self.automatic && (models.extraction != "local" || models.category != "local"))
            .then_some(self.settings.provider)
    }

    fn notice(&self) -> String {
        let models = self.settings.models();
        let month = if self.automatic && models.month != "local" {
            format!("{} may receive month clues.", self.settings.provider)
        } else {
            "Month checked on this device.".into()
        };
        let Some(provider) = self.transaction_provider() else {
            return format!("{month} Next processes checked PDFs on this device without AI.");
        };
        let mut data = if models.extraction == "local" {
            String::from("descriptions from masked text")
        } else {
            String::from("masked text")
        };
        if models.category != "local" && !self.settings.rules.is_empty() {
            data.push_str(" and matching rules");
        }
        format!("{month} Next may send {data} for checked PDFs to {provider}.")
    }

    pub fn next(&self, known: &[Statement], ctx: egui::Context) -> Result<Review> {
        let jobs = self.confirmed()?;
        let paths = jobs.iter().map(|job| job.path.clone()).collect();
        let automatic = self.automatic;
        let settings = self.settings.clone();
        let reader = Batch::start(jobs, known, ctx, move |job, seen, active| {
            // Only these verified bytes may reach either extractor.
            let (bytes, _) = read_unique(&job.path, seen, Some(&job.digest), active)?;
            let result =
                parse_pdf_for_import(&bytes, &filename(&job.path), &job.month, &job.currency)?;
            Ok(result.with_ai(&settings, automatic && active.upgrade().is_some()))
        })?;
        Ok(Review::import(paths, reader, self.transaction_provider()))
    }

    pub fn show(&mut self, ui: &mut Ui) -> QueueAction {
        self.poll();
        let mut action = QueueAction::None;
        CentralPanel::no_frame()
            .frame(style::page())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    style::mark(ui, 24.0);
                    style::caption(ui, "Import statements   /   Step 1 of 2");
                    style::right(ui, |ui| {
                        ui.weak(format!(
                            "{} of {} scanned",
                            self.reader.processed,
                            self.items.len()
                        ));
                        if !self.reader.done() {
                            ui.spinner();
                        }
                    });
                });
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Confirm months and currencies")
                        .size(28.0)
                        .extra_letter_spacing(-0.6),
                );
                ui.weak(self.notice());
                ui.add_space(12.0);
                style::card().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let file_width = ui.available_width() - 610.0;
                    ui.horizontal(|ui| {
                        ui.add_space(ui.spacing().icon_width + ui.spacing().item_spacing.x);
                        column(ui, file_width, 14.0, |ui| style::caption(ui, "PDF file"));
                        column(ui, 150.0, 14.0, |ui| style::caption(ui, "Month source"));
                        column(ui, 224.0, 14.0, |ui| style::caption(ui, "Statement month"));
                        style::caption(ui, "Currency");
                    });
                    ui.separator();
                    let height = (ui.available_height() - 86.0).max(76.0);
                    ui.spacing_mut().scroll.fade.strength = 0.0;
                    ScrollArea::vertical()
                        .id_salt("month-queue")
                        .max_height(height)
                        .show(ui, |ui| {
                            for (i, item) in self.items.iter_mut().enumerate() {
                                if i > 0 {
                                    ui.separator();
                                }
                                ui.push_id(i, |ui| item.row(ui, file_width));
                            }
                        });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let count = self.selected().count();
                    ui.strong(format!("{count} selected"));
                    if self.selected().any(|(_, p)| !p.month.complete()) {
                        ui.colored_label(
                            style::WARNING,
                            "Choose a month and year or uncheck the PDF.",
                        );
                    } else if count == 0 && self.reader.done() {
                        ui.weak("Select a PDF to continue.");
                    }
                    style::right(ui, |ui| {
                        if ui
                            .add_enabled(self.ready(), style::primary("Next"))
                            .clicked()
                        {
                            action = QueueAction::Next;
                        }
                        if ui.button("Cancel").clicked() {
                            action = QueueAction::Cancel;
                        }
                    });
                });
            });
        action
    }
}

fn column(ui: &mut Ui, width: f32, height: f32, content: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(width, height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            content(ui);
        },
    );
}

impl Item {
    fn row(&mut self, ui: &mut Ui, file_width: f32) {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 48.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let mut disabled = false;
                let preview = self.preview.as_mut().and_then(|r| r.as_mut().ok());
                let has_bank = preview.as_ref().is_some_and(|p| !p.bank.is_empty());
                ui.scope(|ui| {
                    ui.visuals_mut().widgets.inactive.bg_stroke =
                        egui::Stroke::new(1.0, style::MUTED);
                    ui.add_enabled(
                        preview.is_some(),
                        egui::Checkbox::without_text(
                            preview.map_or(&mut disabled, |p| &mut p.included),
                        ),
                    )
                    .on_hover_text("Include in transaction review");
                });
                column(ui, file_width, if has_bank { 36.0 } else { 16.0 }, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let name = filename(&self.path);
                    ui.add(Label::new(RichText::new(&name).strong()).truncate())
                        .on_hover_text(self.path.display().to_string());
                    if let Some(Ok(p)) = &self.preview
                        && !p.bank.is_empty()
                    {
                        ui.add(Label::new(RichText::new(&p.bank).weak().size(13.0)).truncate())
                            .on_hover_text(&p.bank);
                    }
                });
                match &mut self.preview {
                    None => {
                        ui.weak("Checking month and currency…");
                    }
                    Some(Err(error)) => {
                        ui.add(
                            Label::new(
                                RichText::new(format!("Skipped · {error}")).color(style::WARNING),
                            )
                            .wrap(),
                        );
                    }
                    Some(Ok(p)) => {
                        column(ui, 150.0, 16.0, |ui| {
                            let source = if p.included { &p.source } else { "Skipped" };
                            ui.add(Label::new(RichText::new(source).weak()).truncate())
                                .on_hover_text(source);
                        });
                        ui.add_enabled_ui(p.included, |ui| {
                            if !p.month.complete() {
                                ui.visuals_mut().widgets.inactive.bg_stroke.color = style::WARNING;
                            }
                            if p.month.show(ui) {
                                p.source = "Manual".into();
                            }
                        });
                        ui.add_enabled_ui(p.included, |ui| {
                            if style::currency_picker(ui, &mut p.currency) {
                                p.currency_defaulted = false;
                            }
                            if p.currency_defaulted {
                                ui.colored_label(style::WARNING, "Default").on_hover_text(
                                    "Currency unclear. Check the SGD default before continuing.",
                                );
                            }
                        });
                    }
                }
            },
        );
    }
}

// One worker per stage, with no file bytes retained between stages. Dropping
// the screen abandons queued work without waiting for an in-flight request.
pub struct Batch<T> {
    results: Receiver<Result<T>>,
    processed: usize,
    total: usize,
    _lifetime: Arc<()>,
}

impl<T: Send + 'static> Batch<T> {
    pub(crate) fn start<J: Send + 'static>(
        jobs: Vec<J>,
        known: &[Statement],
        ctx: egui::Context,
        mut process: impl FnMut(J, &mut HashSet<String>, &Weak<()>) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let total = jobs.len();
        let mut seen = known.iter().map(|s| s.id.clone()).collect();
        let (tx, results) = mpsc::channel();
        let lifetime = Arc::new(());
        let active = Arc::downgrade(&lifetime);
        thread::Builder::new()
            .name("statement-reader".into())
            .spawn(move || {
                for job in jobs {
                    if active.upgrade().is_none()
                        || tx.send(process(job, &mut seen, &active)).is_err()
                    {
                        break;
                    }
                    ctx.request_repaint();
                }
            })?;
        Ok(Self {
            results,
            processed: 0,
            total,
            _lifetime: lifetime,
        })
    }

    pub fn done(&self) -> bool {
        self.processed == self.total
    }

    pub fn processed(&self) -> usize {
        self.processed
    }

    pub fn poll(&mut self) -> Option<(usize, Result<T>)> {
        if self.done() {
            return None;
        }
        let result = match self.results.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                Err(Error::Invalid("The PDF reader stopped unexpectedly."))
            }
        };
        self.processed += 1;
        Some((self.processed - 1, result))
    }
}

fn read_unique(
    path: &Path,
    seen: &mut HashSet<String>,
    expected: Option<&str>,
    active: &Weak<()>,
) -> Result<(Vec<u8>, String)> {
    let bytes = read_pdf(path)?;
    let id = digest(&bytes);
    if expected.is_some_and(|expected| expected != id) {
        return Err(Error::Invalid(
            "This PDF changed after the month check. Import it again.",
        ));
    }
    if !seen.insert(id.clone()) {
        return Err(Error::Invalid(
            "This PDF is already in your library or batch.",
        ));
    }
    if active.upgrade().is_none() {
        return Err(Error::Invalid("Import cancelled."));
    }
    Ok((bytes, id))
}

pub fn filename(path: &Path) -> String {
    path.file_name().map_or_else(
        || "Statement".into(),
        |name| name.to_string_lossy().into_owned(),
    )
}

pub fn read_pdf(path: &Path) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?.take(100_000_001).read_to_end(&mut data)?;
    if data.len() > 100_000_000 {
        return Err(Error::Invalid("Choose a PDF up to 100 MB."));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(batch: &mut MonthQueue, index: usize) -> &mut Preview {
        batch.items[index]
            .preview
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
    }

    fn queue(months: &[&str]) -> MonthQueue {
        let items = months
            .iter()
            .enumerate()
            .map(|(i, month)| Item {
                path: format!("statement-{i}.pdf").into(),
                preview: Some(Ok(Preview {
                    digest: format!("digest-{i}"),
                    bank: "Sample Bank".into(),
                    source: "Statement header".into(),
                    month: style::MonthChoice::new(month),
                    currency: "SGD".into(),
                    currency_defaulted: true,
                    included: true,
                })),
            })
            .collect();
        MonthQueue {
            items,
            reader: Batch {
                results: mpsc::channel().1,
                processed: months.len(),
                total: months.len(),
                _lifetime: Arc::new(()),
            },
            settings: Settings::default(),
            automatic: false,
        }
    }

    #[test]
    fn next_requires_finished_preview_and_only_confirms_checked_valid_months() {
        let mut batch = queue(&["2026-02", "", "2025-11"]);
        assert!(!batch.ready());
        assert!(batch.next(&[], egui::Context::default()).is_err());
        batch.items[2].preview = Some(Err(Error::Invalid("Unreadable PDF")));
        preview(&mut batch, 1).included = false;
        batch.reader.processed -= 1;
        assert!(!batch.ready());
        batch.reader.processed += 1;
        preview(&mut batch, 0).currency = "EUR".into();
        let jobs = batch.confirmed().unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].month, "2026-02");
        assert_eq!(jobs[0].currency, "EUR");
        assert_eq!(jobs[0].digest, "digest-0");
        assert_eq!(jobs[0].path, batch.items[0].path);
        preview(&mut batch, 0).included = false;
        assert!(batch.confirmed().is_err());
    }

    #[test]
    fn single_pdf_still_requires_a_valid_month_and_explicit_next() {
        let mut batch = queue(&["2200-01"]);
        assert!(batch.confirmed().is_err());
        preview(&mut batch, 0).month = style::MonthChoice::new("1900-01");
        let ctx = egui::Context::default();
        style::configure(&ctx);
        crate::assert_minimum_ui(
            &ctx,
            &[
                "January", "1900", "Currency", "SGD", "Default", "Next", "Cancel",
            ],
            |ui| {
                assert!(matches!(batch.show(ui), QueueAction::None));
            },
        );
        assert_eq!(batch.confirmed().unwrap()[0].month, "1900-01");
    }

    #[test]
    fn month_queue_keeps_actions_visible_for_large_batches_and_long_names() {
        let mut batch = queue(&["2199-09"; 40]);
        batch.automatic = true;
        preview(&mut batch, 0).currency = "USD".into();
        preview(&mut batch, 0).currency_defaulted = false;
        batch.items[0].path = format!("{}.pdf", "Long statement ".repeat(40)).into();
        batch.items[1].preview = Some(Err(Error::Invalid("Unreadable PDF")));
        preview(&mut batch, 2).month = style::MonthChoice::default();
        let ctx = egui::Context::default();
        style::configure(&ctx);
        crate::assert_minimum_ui(
            &ctx,
            &[
                "September",
                "2199",
                "Month",
                "Year",
                "USD",
                "SGD",
                "Default",
                "Next",
                "Cancel",
            ],
            |ui| {
                assert!(matches!(batch.show(ui), QueueAction::None));
            },
        );
    }

    #[test]
    fn import_notice_reflects_only_the_active_tasks() {
        let mut batch = queue(&["2026-06"]);
        batch.settings.rules.push(open_cfo_core::ai::Rule {
            contains: "GRAB".into(),
            category: open_cfo_core::Category::Transport,
        });
        batch.settings.provider = Provider::Ollama;
        batch.settings.ollama.month = "local".into();
        batch.settings.ollama.extraction = "local".into();
        batch.settings.ollama.category = "custom".into();
        assert!(!batch.notice().contains("Ollama"));
        batch.automatic = true;
        assert!(
            batch
                .notice()
                .contains("matching rules for checked PDFs to Ollama")
        );
        assert!(!batch.notice().contains("month clues"));
        batch.settings.ollama.month = "custom".into();
        batch.settings.ollama.category = "local".into();
        assert!(batch.notice().contains("Ollama may receive month clues"));
        assert_eq!(batch.transaction_provider(), None);
        batch.settings.ollama.extraction = "custom".into();
        assert!(batch.notice().contains("masked text"));
        assert!(!batch.notice().contains("matching rules"));
    }

    #[test]
    fn both_passes_reject_duplicates_and_second_rejects_changed_files_before_parsing() {
        // Deliberately not a valid PDF: the checks must be independent of parsing.
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/import.rs");
        let active = Arc::new(());
        let weak = Arc::downgrade(&active);
        let mut seen = HashSet::new();
        let (_, id) = read_unique(&path, &mut seen, None, &weak).unwrap();
        assert!(read_unique(&path, &mut seen, None, &weak).is_err());
        assert!(read_unique(&path, &mut seen, Some(&id), &weak).is_err());
        seen.clear();
        assert!(read_unique(&path, &mut seen, Some("changed"), &weak).is_err());
        assert!(read_unique(&path, &mut seen, Some(&id), &weak).is_ok());
        drop(active);
        seen.clear();
        assert!(read_unique(&path, &mut seen, Some(&id), &weak).is_err());
    }
}
