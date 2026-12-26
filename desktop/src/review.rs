use crate::style::{self, ERROR};
use eframe::egui::{self, CentralPanel, ComboBox, Label, RichText, ScrollArea, TextEdit, Ui};
use open_cfo_core::{
    AccountKind, Entry, Error, ParseResult, Statement, Store, digest, parse_cents, parse_pdf,
};
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

mod openai;

pub enum Decision {
    None,
    Cancel,
    Save,
    Remove(usize),
}

struct Draft {
    statement: Statement,
    preview: String,
    // Keep incomplete keystrokes, e.g. "-" or "9.", separate from the validated amount.
    amounts: Vec<String>,
    warnings: Vec<String>,
    included: bool,
    duplicate: Option<String>,
    error: Option<String>,
}

impl Draft {
    fn new(statement: Statement, warnings: Vec<String>) -> Self {
        let amounts = statement
            .entries
            .iter()
            .map(|e| style::decimal(e.cents.into()))
            .collect();
        Self {
            statement,
            preview: String::new(),
            amounts,
            warnings,
            included: true,
            duplicate: None,
            error: None,
        }
    }

    fn check_duplicate<'a>(&mut self, mut known: impl Iterator<Item = &'a Statement>) {
        let matched = known
            .find(|s| self.statement.resembles(s))
            .map(|s| s.filename.clone());
        if matched.is_some() && self.duplicate != matched {
            self.included = false;
        }
        self.duplicate = matched;
    }
}

enum Status {
    Waiting,
    Failed(String),
    Ready(Box<Draft>),
    Saved,
}

struct Item {
    path: PathBuf,
    status: Status,
}

impl Item {
    fn pending(&self) -> Option<&Statement> {
        match &self.status {
            Status::Ready(draft) if draft.included => Some(&draft.statement),
            _ => None,
        }
    }
}

pub struct Review {
    items: Vec<Item>,
    selected: usize,
    results: Option<Receiver<open_cfo_core::Result<ParseResult>>>,
    processed: usize,
    editing: Option<usize>,
    reveal_row: Option<usize>,
    confirm_remove: bool,
    api_key: String,
    ai_review: Option<openai::Review>,
}

impl Review {
    pub fn has_saved(&self) -> bool {
        self.items.iter().any(|i| matches!(i.status, Status::Saved))
    }

    pub fn edit(index: usize, statement: &Statement, row: Option<usize>) -> Self {
        let draft = Draft::new(statement.clone(), Vec::new());
        let item = Item {
            path: PathBuf::from(&statement.filename),
            status: Status::Ready(Box::new(draft)),
        };
        Self {
            items: vec![item],
            selected: 0,
            results: None,
            processed: 1,
            editing: Some(index),
            reveal_row: row,
            confirm_remove: false,
            api_key: String::new(),
            ai_review: None,
        }
    }

    pub fn scan(
        paths: Vec<PathBuf>,
        known: &[Statement],
        ctx: egui::Context,
    ) -> std::io::Result<Self> {
        let mut seen: HashSet<_> = known.iter().map(|s| s.id.clone()).collect();
        let items = paths
            .iter()
            .map(|path| Item {
                path: path.clone(),
                status: Status::Waiting,
            })
            .collect();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("statement-reader".into())
            .spawn(move || {
                for path in paths {
                    let result = read_pdf(&path).and_then(|bytes| {
                        if seen.contains(&digest(&bytes)) {
                            return Err(Error::Invalid(
                                "This PDF is already in your library or batch.",
                            ));
                        }
                        let result = parse_pdf(&bytes, &filename(&path))?;
                        seen.insert(result.statement.id.clone());
                        Ok(result)
                    });
                    if tx.send(result).is_err() {
                        break; // Review was cancelled.
                    }
                    ctx.request_repaint();
                }
            })?;
        Ok(Self {
            items,
            selected: 0,
            results: Some(rx),
            processed: 0,
            editing: None,
            reveal_row: None,
            confirm_remove: false,
            api_key: String::new(),
            ai_review: None,
        })
    }

    fn poll(&mut self, known: &[Statement]) {
        let Some(results) = &self.results else { return };
        while self.processed < self.items.len() {
            let status = match results.try_recv() {
                Ok(Ok(parsed)) => {
                    let mut draft = Draft::new(parsed.statement, parsed.warnings);
                    draft.preview = parsed.preview;
                    let previous = self.items[..self.processed]
                        .iter()
                        .filter_map(Item::pending);
                    draft.check_duplicate(known.iter().chain(previous));
                    Status::Ready(Box::new(draft))
                }
                Ok(Err(error)) => Status::Failed(error.to_string()),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    Status::Failed("The PDF reader stopped unexpectedly.".into())
                }
            };
            self.items[self.processed].status = status;
            self.processed += 1;
        }
        self.results = None;
    }

    pub fn show(&mut self, ui: &mut Ui, known: &[Statement]) -> Decision {
        self.poll(known);
        // While a single statement is under review, neither the selection nor
        // the original draft can change underneath the background request.
        if let Some(review) = &mut self.ai_review {
            let Status::Ready(original) = &mut self.items[self.selected].status else {
                unreachable!("AI review requires an unsaved draft");
            };
            match review.show(ui, original, &mut self.api_key) {
                openai::Action::Stay => {}
                openai::Action::Discard => self.ai_review = None,
                openai::Action::Accept(mut draft) => {
                    self.ai_review = None;
                    draft.included = original.included;
                    draft.preview = std::mem::take(&mut original.preview);
                    let others = self
                        .items
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != self.selected)
                        .filter_map(|(_, item)| item.pending());
                    draft.check_duplicate(known.iter().chain(others));
                    self.items[self.selected].status = Status::Ready(draft);
                }
            }
            return Decision::None;
        }
        if self.editing.is_none() {
            style::sidebar(ui, |ui| {
                style::caption(ui, "Import queue");
                ui.weak(format!("{} of {} read", self.processed, self.items.len()));
                ui.add_space(10.0);
                ScrollArea::vertical().show(ui, |ui| {
                    for (i, item) in self.items.iter_mut().enumerate() {
                        let (status, color) = match &item.status {
                            Status::Waiting => ("Waiting…", style::MUTED),
                            Status::Failed(_) => ("Skipped", style::WARNING),
                            Status::Saved => ("Imported", style::ACCENT),
                            Status::Ready(d) if d.error.is_some() => ("Save failed", ERROR),
                            Status::Ready(d) if d.duplicate.is_some() => {
                                ("Possible duplicate", style::WARNING)
                            }
                            Status::Ready(d) if d.statement.validation_error().is_some() => {
                                ("Needs details", style::WARNING)
                            }
                            Status::Ready(d) if d.included => ("Ready", style::ACCENT),
                            Status::Ready(_) => ("Excluded", style::MUTED),
                        };
                        let selected = self.selected == i;
                        let fill = if selected {
                            ui.visuals().selection.bg_fill
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        egui::Frame::NONE
                            .fill(fill)
                            .corner_radius(8)
                            .inner_margin(6)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_top(|ui| {
                                    if let Status::Ready(draft) = &mut item.status {
                                        ui.visuals_mut().widgets.inactive.bg_stroke =
                                            egui::Stroke::new(1.0, style::MUTED);
                                        ui.checkbox(&mut draft.included, "")
                                            .on_hover_text("Include in import");
                                    }
                                    let name = filename(&item.path);
                                    if ui
                                        .add(
                                            egui::Button::new(&name)
                                                .truncate()
                                                .right_text(())
                                                .frame(false),
                                        )
                                        .on_hover_text(name)
                                        .clicked()
                                    {
                                        self.selected = i;
                                    }
                                });
                                ui.label(RichText::new(status).size(13.0).color(color));
                            });
                        ui.add_space(8.0);
                    }
                });
            });
        }
        let mut decision = Decision::None;
        CentralPanel::no_frame()
            .frame(style::page())
            .show(ui, |ui| {
                let item = &mut self.items[self.selected];
                style::caption(
                    ui,
                    if self.editing.is_some() {
                        "Edit statement"
                    } else {
                        "Review statement"
                    },
                );
                let name = filename(&item.path);
                ui.add(Label::new(RichText::new(&name).heading().size(27.0)).truncate())
                    .on_hover_text(name);
                ui.separator();
                let body_height = (ui.available_height() - 60.0).max(80.0);
                ui.allocate_ui(egui::vec2(ui.available_width(), body_height), |ui| {
                    ui.set_min_height(body_height);
                    match &mut item.status {
                        Status::Waiting => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.weak("Reading PDFs on this device…");
                            });
                        }
                        Status::Failed(error) => {
                            ScrollArea::vertical().show(ui, |ui| {
                                ui.heading("This PDF was skipped");
                                ui.colored_label(ERROR, error.as_str());
                            });
                        }
                        Status::Saved => {
                            ui.heading("Statement imported");
                            ui.weak("Your statement and original PDF are saved on this device.");
                        }
                        Status::Ready(draft) => {
                            let id = egui::IdSalt::new(&draft.statement.id);
                            ui.push_id(id, |ui| draft.editor(ui, self.reveal_row.take()));
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if let Some(index) = self.editing {
                        if self.confirm_remove {
                            ui.colored_label(
                                ERROR,
                                "Remove the statement, transactions and saved PDF?",
                            );
                            if ui.button("Keep").clicked() {
                                self.confirm_remove = false;
                            }
                            if ui.button("Confirm removal").clicked() {
                                decision = Decision::Remove(index);
                            }
                            return;
                        }
                        if ui
                            .button(RichText::new("Remove statement…").color(ERROR))
                            .clicked()
                        {
                            self.confirm_remove = true;
                        }
                    } else if let Status::Ready(draft) = &self.items[self.selected].status {
                        if ui
                            .add_enabled(
                                !draft.preview.is_empty(),
                                egui::Button::new("Review with OpenAI…"),
                            )
                            .on_disabled_hover_text("No usable text or statement too long.")
                            .clicked()
                        {
                            self.ai_review = Some(openai::Review::default());
                        }
                    } else {
                        ui.weak("Only checked PDFs will be imported.");
                    }
                    style::right(ui, |ui| {
                        let mut pending = self.items.iter().filter_map(Item::pending);
                        let count = pending.clone().count();
                        let ready = self.results.is_none()
                            && count > 0
                            && pending.all(|s| s.validation_error().is_none());
                        let title = if self.editing.is_some() {
                            "Save changes".into()
                        } else {
                            format!("Import {count} PDF{}", if count == 1 { "" } else { "s" })
                        };
                        if ui.add_enabled(ready, style::primary(&title)).clicked() {
                            decision = Decision::Save;
                        }
                        if ui
                            .button(if self.has_saved() { "Done" } else { "Cancel" })
                            .clicked()
                        {
                            decision = Decision::Cancel;
                        }
                    });
                });
            });
        decision
    }

    pub fn save(&mut self, store: &Store, statements: &mut Vec<Statement>) -> Option<usize> {
        let mut latest: Option<usize> = None;
        for (i, item) in self.items.iter_mut().enumerate() {
            let Status::Ready(draft) = &mut item.status else {
                continue;
            };
            if !draft.included {
                continue;
            }
            let result = if let Some(index) = self.editing {
                store.update(&draft.statement).map(|()| {
                    statements[index] = draft.statement.clone();
                    index
                })
            } else {
                // Corrections can turn a previously distinct document into a duplicate.
                draft.check_duplicate(statements.iter());
                if !draft.included {
                    self.selected = i;
                    return None;
                }
                read_pdf(&item.path)
                    .and_then(|pdf| store.insert(&draft.statement, &pdf))
                    .map(|()| {
                        statements.push(draft.statement.clone());
                        statements.len() - 1
                    })
            };
            match result {
                Ok(index) => {
                    item.status = Status::Saved;
                    if latest.is_none_or(|l| statements[l].month() < statements[index].month()) {
                        latest = Some(index);
                    }
                }
                Err(error) => {
                    draft.error = Some(error.to_string());
                    self.selected = i;
                    return None;
                }
            }
        }
        latest
    }
}

fn filename(path: &Path) -> String {
    path.file_name().map_or_else(
        || "Statement".into(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn read_pdf(path: &Path) -> open_cfo_core::Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?.take(100_000_001).read_to_end(&mut data)?;
    if data.len() > 100_000_000 {
        return Err(Error::Invalid("Choose a PDF up to 100 MB."));
    }
    Ok(data)
}

impl Draft {
    fn editor(&mut self, ui: &mut Ui, reveal_row: Option<usize>) {
        let s = &mut self.statement;
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.spacing_mut().interact_size.y = 28.0;
        ui.horizontal(|ui| {
            field(
                ui,
                "Bank",
                &mut s.bank,
                (ui.available_width() - 287.0).max(120.0),
            );
            ui.vertical(|ui| {
                ui.weak("Account");
                ComboBox::from_id_salt("account")
                    .selected_text(s.kind.to_string())
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for value in AccountKind::ALL {
                            ui.selectable_value(&mut s.kind, value, value.to_string());
                        }
                    });
            });
            field(ui, "Currency", &mut s.currency, 87.0);
            s.currency.make_ascii_uppercase();
        });
        ui.horizontal(|ui| {
            field(ui, "From", &mut s.start, 125.0);
            field(ui, "Through", &mut s.end, 125.0);
            ui.weak("YYYY-MM-DD");
        });
        if !self.warnings.is_empty() || self.duplicate.is_some() || self.error.is_some() {
            ScrollArea::vertical()
                .id_salt("warnings")
                .max_height(54.0)
                .show(ui, |ui| {
                    if let Some(error) = &self.error {
                        ui.colored_label(ERROR, error);
                    }
                    if let Some(other) = &self.duplicate {
                        ui.colored_label(
                            ERROR,
                            format!("Possible duplicate of {other}. Include only if distinct."),
                        );
                    }
                    for warning in &self.warnings {
                        ui.label(warning);
                    }
                });
        }
        ui.separator();
        let mut added = false;
        ui.horizontal(|ui| {
            ui.heading("Transactions");
            style::count(ui, s.entries.len());
            style::right(ui, |ui| {
                if ui.button("+  Add row").clicked() {
                    s.entries
                        .insert(0, Entry::new(s.end.clone(), String::new(), 0));
                    self.amounts.insert(0, String::new());
                    added = true;
                }
            });
        });
        if s.entries.is_empty() {
            ui.weak("No transactions found. Add a row to record one manually.");
        } else {
            ui.weak("Use negative amounts for outflows. Transfers are excluded from totals.");
        }
        let mut remove = None;
        // Align both ends of the scroll range to whole rows. Otherwise focusing
        // a transaction near the end can leave a sliver of a row at the top.
        let height = ui.spacing().interact_size.y;
        let gap = ui.spacing().item_spacing.y;
        let stride = height + gap;
        let visible = ((ui.available_height() - 26.0 + gap) / stride)
            .floor()
            .max(1.0);
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let mut rows = ScrollArea::vertical()
            .id_salt("entries")
            .auto_shrink([false, false])
            .min_scrolled_height(height)
            .max_height(visible * stride - gap);
        if added {
            rows = rows.vertical_scroll_offset(0.0);
        } else if let Some(i) = reveal_row {
            let last_start = s.entries.len().saturating_sub(visible as usize);
            rows = rows.vertical_scroll_offset(i.min(last_start) as f32 * stride);
        }
        rows.show_rows(ui, height, s.entries.len(), |ui, range| {
            for i in range {
                let entry = &mut s.entries[i];
                ui.push_id(entry.id, |ui| {
                    if !entry.valid() {
                        ui.visuals_mut().extreme_bg_color = egui::Color32::from_rgb(255, 227, 210);
                    }
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 470.0).max(90.0);
                        ui.add(
                            TextEdit::singleline(&mut entry.date)
                                .desired_width(96.0)
                                .hint_text("YYYY-MM-DD"),
                        );
                        let detail = ui.add(
                            TextEdit::singleline(&mut entry.detail)
                                .desired_width(width)
                                .hint_text("Description"),
                        );
                        if reveal_row == Some(i) {
                            detail.request_focus();
                        }
                        style::category_picker(ui, &mut entry.category);
                        let text = &mut self.amounts[i];
                        if ui
                            .add(
                                TextEdit::singleline(text)
                                    .desired_width(103.0)
                                    .hint_text("±0.00"),
                            )
                            .changed()
                        {
                            entry.cents = parse_cents(text).unwrap_or_default();
                        }
                        if ui.button("×").on_hover_text("Remove row").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
        });
        if let Some(i) = remove {
            s.entries.remove(i);
            self.amounts.remove(i);
        }
        if let Some(message) = s.validation_error() {
            ui.colored_label(ERROR, message);
        }
    }
}

fn field(ui: &mut Ui, title: &str, text: &mut String, width: f32) {
    ui.vertical(|ui| {
        ui.weak(title);
        ui.add(TextEdit::singleline(text).desired_width(width));
    });
}

#[test]
fn opening_a_late_transaction_keeps_focus_stable_from_the_first_frame() {
    let mut statement = open_cfo_core::parse("", "statement.pdf", "synthetic").statement;
    for _ in 0..11 {
        statement
            .entries
            .push(Entry::new("2026-06-20".into(), "Merchant".into(), -10));
    }
    let mut review = Review::edit(0, &statement, Some(8));
    let ctx = egui::Context::default();
    style::configure(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1120.0, 688.0));
    let mut first_position = None;
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            review.show(ui, &[]);
        })
        .textures_delta
        .clear();
        let focused = ctx.memory(|memory| memory.focused()).unwrap();
        let rect = ctx.read_response(focused).unwrap().rect;
        assert!(screen.contains_rect(rect));
        assert_eq!(*first_position.get_or_insert(rect.top()), rect.top());
    }
}

#[test]
fn review_keeps_actions_visible_with_warnings_at_minimum_size() {
    let mut statement = open_cfo_core::parse("", "statement.pdf", "synthetic").statement;
    statement.filename = format!("{}.pdf", "Long name ".repeat(30));
    statement.entries.push(Entry::new("".into(), "".into(), 0));
    let mut review = Review::edit(0, &statement, None);
    review.editing = None;
    if let Status::Ready(draft) = &mut review.items[0].status {
        draft.warnings = vec!["Check statement".into(); 20];
        draft.duplicate = Some(statement.filename);
    }
    let ctx = egui::Context::default();
    style::configure(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(920.0, 540.0));
    let input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        assert!(matches!(review.show(ui, &[]), Decision::None));
        assert!(
            screen.expand(1.0).contains_rect(ui.min_rect()),
            "{:?}",
            ui.min_rect()
        );
    });
    output.textures_delta.clear();
}
