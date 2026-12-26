use super::Draft;
use crate::style;
use eframe::egui::{self, CentralPanel, Label, ScrollArea, TextEdit, Ui};
use open_cfo_core::{Category, Entry, Result, ai};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

pub(super) enum Action {
    Stay,
    Discard,
    Accept(Box<Draft>),
}

#[derive(Default)]
pub(super) struct Review {
    approved: bool,
    pending: Option<Receiver<Result<Vec<Entry>>>>,
    error: Option<String>,
    proposal: Option<Box<Draft>>,
}

impl Review {
    fn start(&mut self, ctx: egui::Context, text: String, key: String) {
        self.approved = false;
        self.error = None;
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("openai-import".into())
            .spawn(move || {
                let _ = tx.send(ai::analyze(&text, &key));
                ctx.request_repaint();
            }) {
            Ok(_) => self.pending = Some(rx),
            Err(_) => self.error = Some("Could not start analysis. Continue offline.".into()),
        }
    }

    fn poll(&mut self, original: &Draft) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.error = Some("Analysis stopped unexpectedly.".into())
            }
            Ok(Err(error)) => self.error = Some(error.to_string()),
            Ok(Ok(rows)) => {
                let mut statement = original.statement.clone();
                statement.entries = rows;
                self.proposal = Some(Box::new(Draft::new(statement, vec![
                    "OpenAI draft. Verify dates, signs, missing rows and transfers against the PDF.".into(),
                ])));
            }
        }
        self.pending = None;
    }

    pub(super) fn show(&mut self, ui: &mut Ui, original: &mut Draft, key: &mut String) -> Action {
        self.poll(original);
        let mut action = Action::Stay;
        CentralPanel::no_frame().frame(style::page()).show(ui, |ui| {
            ui.push_id(("ai", &original.statement.id), |ui| {
                if let Some(draft) = &mut self.proposal {
                    let rows = &draft.statement.entries;
                    let other = rows.iter().filter(|e| e.category == Category::Other).count();
                    ui.horizontal(|ui| {
                        ui.heading(format!("OpenAI draft · {} rows vs. {} before",
                            rows.len(), original.statement.entries.len()));
                        if other > 0 {
                            ui.colored_label(style::WARNING, format!("Review Other ({other})"))
                                .on_hover_text("Includes uncertain or unclassified transactions.");
                        }
                    });
                    let height = (ui.available_height() - 60.0).max(80.0);
                    ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
                        ui.set_min_height(height);
                        draft.editor(ui, None);
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.weak("Using this draft replaces your current edits for this PDF.");
                        style::right(ui, |ui| {
                            if ui.add(style::primary("Use this draft")).clicked() {
                                action = Action::Accept(self.proposal.take().unwrap());
                            } else if ui.button("Keep original draft").clicked() {
                                action = Action::Discard;
                            }
                        });
                    });
                    return;
                }
                ui.heading("Review what you send");
                ui.add(Label::new(&original.statement.filename).truncate());
                if self.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Extracting and categorizing with OpenAI…");
                    });
                    return;
                }
                ui.label("GPT-6.2 Sol extracts transactions from the text below. OpenAI Decisions (GPT-6 Luna) categorizes the descriptions. The PDF stays on this device. OpenAI API charges apply.");
                ui.weak("Masking can miss names and account details. Remove anything private before sending.");
                let height = (ui.available_height() - 164.0).max(80.0);
                ScrollArea::vertical().max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                    if ui.add(TextEdit::multiline(&mut original.preview)
                        .desired_width(f32::INFINITY).font(egui::TextStyle::Monospace)).changed() {
                        self.approved = false;
                    }
                });
                ui.horizontal(|ui| {
                    let mut edit = TextEdit::singleline(key).password(true).hint_text("OpenAI API key")
                        .desired_width(320.0).show(ui);
                    // Don't retain prior keys in the widget's shared undo history.
                    edit.state.clear_undoer();
                    edit.state.store(ui.ctx(), edit.response.id);
                    ui.weak("Kept only for this import batch.");
                });
                ui.checkbox(&mut self.approved, "I reviewed this text and approve sending it to OpenAI.");
                if let Some(error) = &self.error {
                    ui.colored_label(style::ERROR, error);
                }
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        action = Action::Discard;
                    }
                    let ready = self.approved && !key.trim().is_empty() && !original.preview.trim().is_empty();
                    style::right(ui, |ui| {
                        if ui.add_enabled(ready, style::primary("Send to OpenAI")).clicked() {
                            self.start(ui.ctx().clone(), original.preview.clone(), key.clone());
                        }
                    });
                });
            });
        });
        action
    }
}

#[test]
fn proposed_rows_are_isolated_until_accepted() {
    let statement =
        open_cfo_core::parse("2026-01-04 Cafe -10.00", "test.pdf", "local-id").statement;
    let mut original = Draft::new(statement.clone(), vec![]);
    let (tx, rx) = mpsc::channel();
    let mut review = Review {
        pending: Some(rx),
        ..Default::default()
    };
    let rows = vec![Entry::new("2026-01-05".into(), "Books".into(), -456)];
    tx.send(Ok(rows.clone())).unwrap();
    review.poll(&original);
    let proposal = review.proposal.as_ref().unwrap();
    assert_eq!(proposal.statement.entries, rows);
    assert_eq!(proposal.amounts, ["-4.56"]);
    assert_eq!(proposal.statement.id, statement.id);
    assert_eq!(original.statement, statement);
    let ctx = egui::Context::default();
    style::configure(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(920.0, 540.0));
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            assert!(matches!(
                review.show(ui, &mut original, &mut String::new()),
                Action::Stay
            ));
            assert!(
                screen.expand(1.0).contains_rect(ui.min_rect()),
                "{:?}",
                ui.min_rect()
            );
        });
        output.textures_delta.clear();
        review = Review {
            error: Some("OpenAI request failed. Continue offline.".into()),
            ..Default::default()
        };
    }
}
