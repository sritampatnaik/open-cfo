use crate::import::{Batch, filename, read_pdf};
use crate::style::{self, ERROR};
use eframe::egui::{self, CentralPanel, ComboBox, Label, RichText, ScrollArea, TextEdit, Ui};
use open_cfo_core::{
    AccountKind, Direction, Entry, ParseResult, Statement, StatementFlow, Store, ai::Provider,
    month_bounds, parse_cents,
};
use std::path::PathBuf;

pub enum Decision {
    None,
    Cancel,
    Save,
    Remove(usize),
}

struct Draft {
    statement: Statement,
    month: style::MonthChoice,
    // Keep incomplete keystrokes, e.g. "-" or "9.", separate from the validated amount.
    amounts: Vec<String>,
    flow: StatementFlow,
    details: bool,
    filter: Option<Direction>,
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
            month: style::MonthChoice::new(statement.month()),
            flow: statement.cash_flow(),
            details: false,
            statement,
            amounts,
            filter: None,
            warnings,
            included: true,
            duplicate: None,
            error: None,
        }
    }

    fn validation_error(&self) -> Option<&'static str> {
        self.flow.details_error.or(self.flow.rows_error)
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
    fn pending(&self) -> Option<&Draft> {
        match &self.status {
            Status::Ready(draft) if draft.included => Some(draft),
            _ => None,
        }
    }
}

pub struct Review {
    items: Vec<Item>,
    selected: usize,
    results: Option<Batch<ParseResult>>,
    editing: Option<usize>,
    reveal_row: Option<usize>,
    confirm_remove: bool,
    provider: Option<Provider>,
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
            editing: Some(index),
            reveal_row: row,
            confirm_remove: false,
            provider: None,
        }
    }

    pub fn import(
        paths: Vec<PathBuf>,
        reader: Batch<ParseResult>,
        provider: Option<Provider>,
    ) -> Self {
        let items = paths
            .into_iter()
            .map(|path| Item {
                path,
                status: Status::Waiting,
            })
            .collect();
        Self {
            items,
            selected: 0,
            results: Some(reader),
            editing: None,
            reveal_row: None,
            confirm_remove: false,
            provider,
        }
    }

    fn poll(&mut self, known: &[Statement]) {
        let Some(results) = &mut self.results else {
            return;
        };
        while let Some((i, result)) = results.poll() {
            let status = match result {
                Ok(parsed) => {
                    let mut draft = Draft::new(parsed.statement, parsed.warnings);
                    let previous = self.items[..i]
                        .iter()
                        .filter_map(Item::pending)
                        .map(|d| &d.statement);
                    draft.check_duplicate(known.iter().chain(previous));
                    Status::Ready(Box::new(draft))
                }
                Err(error) => Status::Failed(error.to_string()),
            };
            self.items[i].status = status;
        }
        if results.done() {
            self.results = None;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, known: &[Statement]) -> Decision {
        self.poll(known);
        if self.editing.is_none() {
            style::sidebar(ui, |ui| {
                style::caption(ui, "Import queue");
                let total = self.items.len();
                let read = self.results.as_ref().map_or(total, Batch::processed);
                ui.horizontal(|ui| {
                    ui.weak(format!("{read} of {total} read"));
                    if read < total {
                        ui.spinner();
                    }
                });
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
                            Status::Ready(d) if d.validation_error().is_some() => {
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
                        "Review statement   /   Step 2 of 2"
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
                                if let Some(provider) = self.provider {
                                    ui.weak(format!("Processing transactions with {provider}…"));
                                } else {
                                    ui.weak("Reading PDFs on this device…");
                                }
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

impl Draft {
    fn editor(&mut self, ui: &mut Ui, reveal_row: Option<usize>) {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.spacing_mut().interact_size.y = 28.0;
        let mut added = false;
        ui.horizontal(|ui| {
            for (details, title) in [(false, "Transactions"), (true, "Statement details")] {
                let selected = self.details == details;
                let tab = ui.add(
                    egui::Button::new(
                        RichText::new(title)
                            .color(if selected { style::INK } else { style::MUTED })
                            .strong(),
                    )
                    .frame(false),
                );
                if selected {
                    ui.painter().line_segment(
                        [tab.rect.left_bottom(), tab.rect.right_bottom()],
                        egui::Stroke::new(2.0, style::ACCENT),
                    );
                }
                if tab.clicked() {
                    self.details = details;
                }
            }
            if !self.details {
                style::right(ui, |ui| {
                    if ui.button("+  Add row").clicked() {
                        self.statement
                            .entries
                            .insert(0, Entry::new(self.statement.end.clone(), String::new(), 0));
                        self.amounts.insert(0, String::new());
                        self.filter = None;
                        self.flow = self.statement.cash_flow();
                        added = true;
                    }
                });
            }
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
        if self.details {
            self.detail_fields(ui);
        } else {
            self.transactions(ui, reveal_row, added);
        }
        if let Some(message) = self.validation_error() {
            ui.horizontal(|ui| {
                ui.colored_label(ERROR, message);
                if self.flow.details_error.is_some() {
                    if !self.details && ui.link("Edit details").clicked() {
                        self.details = true;
                    }
                } else if (self.details || self.filter.is_some())
                    && ui.link("Show all rows").clicked()
                {
                    self.filter = None;
                    self.details = false;
                }
            });
        }
    }

    fn detail_fields(&mut self, ui: &mut Ui) {
        let s = &mut self.statement;
        let mut changed = false;
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            changed |= field(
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
                            changed |= ui
                                .selectable_value(&mut s.kind, value, value.to_string())
                                .changed();
                        }
                    });
            });
            ui.vertical(|ui| {
                ui.weak("Currency");
                changed |= style::currency_picker(ui, &mut s.currency);
            });
        });
        ui.horizontal(|ui| {
            ui.weak("Statement month");
            if self.month.show(ui)
                && let Some(month) = self.month.key()
                && let Ok(bounds) = month_bounds(&month)
            {
                (s.start, s.end) = bounds;
                changed = true;
            }
        });
        if changed {
            self.flow = s.cash_flow();
        }
    }

    fn transactions(&mut self, ui: &mut Ui, reveal_row: Option<usize>, mut reset_scroll: bool) {
        let s = &mut self.statement;
        let flow = &self.flow;
        let incoming = egui::Color32::from_rgb(3, 133, 100);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding.x = 6.0;
            let width = ui.available_width() - 3.0 * ui.spacing().item_spacing.x;
            for (direction, title, color, fraction) in [
                (
                    None,
                    format!("All · {}", s.entries.len()),
                    style::ACCENT,
                    0.14,
                ),
                (
                    Some(Direction::Inflow),
                    format!("Inflow · {}", style::money(flow.inflow, &s.currency)),
                    incoming,
                    0.33,
                ),
                (
                    Some(Direction::Outflow),
                    format!("Outflow · {}", style::money(flow.outflow, &s.currency)),
                    ERROR,
                    0.33,
                ),
                (
                    Some(Direction::Transfer),
                    format!("Transfers · {}", flow.transfers),
                    style::MUTED,
                    0.20,
                ),
            ] {
                let selected = self.filter == direction;
                let button = egui::Button::new(RichText::new(&title).color(color))
                    .frame(selected)
                    .corner_radius(16)
                    .fill(if selected {
                        style::SELECTION
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .stroke(egui::Stroke::NONE)
                    .right_text(())
                    .truncate();
                if ui
                    .add_sized([width * fraction, 30.0], button)
                    .on_hover_text(format!(
                        "{title}\nFilter transactions. Totals exclude transfers."
                    ))
                    .clicked()
                {
                    self.filter = if selected { None } else { direction };
                    reset_scroll = true;
                }
            }
        });
        // Keep original indices for the parallel amount buffers and avoid
        // removing a focused edit mid-keystroke when the sign changes.
        let focused = ui.memory(|m| m.focused());
        let amount_id = |entry: &Entry| egui::Id::unique(("review-amount", entry.id));
        let indices: Option<Vec<_>> = self.filter.map(|filter| {
            flow.directions
                .iter()
                .enumerate()
                .filter_map(|(index, &direction)| {
                    (filter == direction
                        || focused.is_some_and(|id| id == amount_id(&s.entries[index])))
                    .then_some(index)
                })
                .collect()
        });
        let row_count = indices.as_ref().map_or(s.entries.len(), Vec::len);
        if row_count == 0 {
            ui.weak(if s.entries.is_empty() {
                "No transactions found. Add a row to record one manually."
            } else {
                "No matching transactions. Choose All to see the whole statement."
            });
        }
        let mut remove = None;
        let mut changed = false;
        // Align both ends of the scroll range to whole rows. Otherwise focusing
        // a transaction near the end can leave a sliver of a row at the top.
        let height = ui.spacing().interact_size.y;
        let gap = ui.spacing().item_spacing.y;
        let stride = height + gap;
        // Keep a full line available for validation and the tab shortcut.
        let visible = ((ui.available_height() - height) / stride).floor().max(1.0);
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let mut rows = ScrollArea::vertical()
            .id_salt("entries")
            .auto_shrink([false, false])
            .min_scrolled_height(height)
            .max_height(visible * stride - gap);
        if reset_scroll {
            rows = rows.vertical_scroll_offset(0.0);
        } else if let Some(i) = reveal_row {
            let last_start = row_count.saturating_sub(visible as usize);
            rows = rows.vertical_scroll_offset(i.min(last_start) as f32 * stride);
        }
        rows.show_rows(ui, height, row_count, |ui, range| {
            for position in range {
                let i = indices
                    .as_ref()
                    .map_or(position, |indices| indices[position]);
                let entry = &mut s.entries[i];
                ui.push_id(entry.id, |ui| {
                    if flow.invalid_rows.binary_search(&i).is_ok() {
                        ui.visuals_mut().extreme_bg_color = egui::Color32::from_rgb(255, 227, 210);
                    }
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 470.0).max(90.0);
                        changed |= ui
                            .add(
                                TextEdit::singleline(&mut entry.date)
                                    .desired_width(96.0)
                                    .hint_text("YYYY-MM-DD"),
                            )
                            .changed();
                        let detail = ui.add(
                            TextEdit::singleline(&mut entry.detail)
                                .desired_width(width)
                                .hint_text("Description"),
                        );
                        changed |= detail.changed();
                        if reveal_row == Some(i) {
                            detail.request_focus();
                        }
                        let category = entry.category;
                        style::category_picker(ui, &mut entry.category);
                        changed |= category != entry.category;
                        let text = &mut self.amounts[i];
                        if ui
                            .add(
                                TextEdit::singleline(text)
                                    .id(amount_id(entry))
                                    .text_color(match flow.directions[i] {
                                        Direction::Inflow => incoming,
                                        Direction::Outflow => ERROR,
                                        _ => style::INK,
                                    })
                                    .desired_width(103.0)
                                    .hint_text("±0.00"),
                            )
                            .changed()
                        {
                            entry.cents = parse_cents(text).unwrap_or_default();
                            changed = true;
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
            changed = true;
        }
        if changed {
            self.flow = s.cash_flow();
            ui.ctx().request_repaint();
        }
    }
}

fn field(ui: &mut Ui, title: &str, text: &mut String, width: f32) -> bool {
    ui.vertical(|ui| {
        ui.weak(title);
        ui.add(TextEdit::singleline(text).desired_width(width))
            .changed()
    })
    .inner
}

#[test]
fn saved_statement_opens_in_month_editor_without_rewriting_its_dates() {
    let mut statement = open_cfo_core::parse("", "saved.pdf", "synthetic").statement;
    statement.start = "2026-01-15".into();
    statement.end = "2026-02-14".into();
    statement.currency = "ZZZ".into();
    statement
        .entries
        .push(Entry::new("2026-01-21".into(), "Cafe".into(), -900));
    let mut review = Review::edit(0, &statement, None);
    let ctx = egui::Context::default();
    style::configure(&ctx);
    crate::assert_minimum_ui(
        &ctx,
        &["Transactions", "Statement details", "2026-01-21"],
        |ui| {
            review.show(ui, &[]);
        },
    );
    let Status::Ready(draft) = &mut review.items[0].status else {
        unreachable!()
    };
    assert!(!draft.details);
    draft.details = true;
    crate::assert_minimum_ui(
        &ctx,
        &[
            "Edit statement",
            "Currency",
            "ZZZ",
            "Statement month",
            "February",
            "2026",
            "Save changes",
        ],
        |ui| {
            assert!(matches!(review.show(ui, &[]), Decision::None));
        },
    );
    assert_eq!(review.items[0].pending().unwrap().statement, statement);
}

#[test]
fn filtered_review_edits_the_original_row_and_keeps_whole_statement_totals() {
    let mut statement = open_cfo_core::parse("", "statement.pdf", "synthetic").statement;
    statement.currency = "SGD".into();
    statement.entries = vec![
        Entry::new("2026-01-01".into(), "Salary".into(), 300000),
        Entry::new("2026-01-02".into(), "Cafe".into(), -900),
        Entry::new("2026-01-03".into(), "Credit Card Payment".into(), -5000),
    ];
    let ctx = egui::Context::default();
    style::configure(&ctx);
    let mut review = Review::edit(0, &statement, None);
    review.editing = None;
    let Status::Ready(draft) = &mut review.items[0].status else {
        unreachable!()
    };
    draft.filter = Some(Direction::Outflow);
    let id = |i: usize| egui::Id::unique(("review-amount", statement.entries[i].id));
    crate::assert_minimum_ui(
        &ctx,
        &[
            "All · 3",
            "Inflow · SGD 3,000.00",
            "Outflow · SGD 9.00",
            "Transfers · 1",
            "Cafe",
            "-9.00",
            "Import 1 PDF",
        ],
        |ui| {
            review.show(ui, &[]);
        },
    );
    assert!(ctx.read_response(id(0)).is_none());
    assert!(ctx.read_response(id(1)).is_some());
    assert!(ctx.read_response(id(2)).is_none());
    ctx.memory_mut(|m| m.request_focus(id(1)));
    let input = egui::RawInput {
        events: vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Event::Text("2.50".into()),
        ],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        review.show(ui, &[]);
    })
    .textures_delta
    .clear();
    let mut expected = statement.clone();
    expected.entries[1].cents = 250;
    assert_eq!(review.items[0].pending().unwrap().statement, expected);
    crate::assert_minimum_ui(
        &ctx,
        &[
            "Inflow · SGD 3,002.50",
            "Outflow · SGD 0.00",
            "Cafe",
            "2.50",
        ],
        |ui| {
            review.show(ui, &[]);
        },
    );
    ctx.memory_mut(|m| m.surrender_focus(id(1)));
    crate::assert_minimum_ui(
        &ctx,
        &[
            "No matching transactions. Choose All to see the whole statement.",
            "Import 1 PDF",
        ],
        |ui| {
            review.show(ui, &[]);
        },
    );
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
