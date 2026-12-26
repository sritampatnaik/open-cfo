use crate::style::{self, BLUE, GREEN, LANE, ORANGE, money, month_label};
use eframe::egui::{
    self, CentralPanel, Color32, ComboBox, Frame, Label, RichText, ScrollArea, TextEdit, Ui,
};
use open_cfo_core::{Category, Entry, MonthSummary, Statement, currencies, months};
use std::collections::{BTreeSet, HashMap};

pub enum Action {
    None,
    Import,
    Export(usize),
    Edit(usize),
    Categorize(usize, usize, Category),
}

#[derive(Default, Copy, Clone, PartialEq)]
enum Page {
    #[default]
    Overview,
    Transactions,
    Statements,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Transactions => "Transactions",
            Self::Statements => "Statements",
        }
    }
}

#[derive(Default)]
pub struct Dashboard {
    page: Page,
    month: String,
    currency: String,
    category: Option<Category>,
    search: String,
}

impl Dashboard {
    fn navigate(&mut self, page: Page, category: Option<Category>) {
        self.page = page;
        self.category = category;
        self.search.clear();
    }

    pub fn focus(&mut self, statement: &Statement) {
        self.month = statement.month().to_owned();
        self.currency.clone_from(&statement.currency);
        self.navigate(self.page, None);
    }

    pub fn select(&mut self, statements: &[Statement]) {
        let available = months(statements);
        if !available.contains(&self.month) {
            self.month = available.into_iter().next().unwrap_or_default();
        }
        let codes = currencies(statements, &self.month);
        if !codes.contains(&self.currency) {
            self.currency = codes.into_iter().next().unwrap_or_default();
        }
        self.navigate(self.page, None);
    }

    fn sidebar(&mut self, ui: &mut Ui, statements: &[Statement]) {
        let search = ui
            .horizontal(|ui| {
                let hint = if cfg!(target_os = "macos") {
                    "Search    ⌘K"
                } else {
                    "Search    Ctrl+K"
                };
                let response = ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text(hint)
                        .desired_width((ui.available_width() - 40.0).max(80.0)),
                );
                if !self.search.is_empty() && ui.button("×").on_hover_text("Clear search").clicked()
                {
                    self.search.clear();
                }
                response
            })
            .inner;
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
            search.request_focus();
        }
        if search.changed() && self.page == Page::Overview {
            self.page = Page::Transactions;
        }
        ui.add_space(7.0);
        for (page, icon) in [
            (Page::Overview, "▦"),
            (Page::Transactions, "⇅"),
            (Page::Statements, "▤"),
        ] {
            if style::nav(ui, &format!("{icon}   {}", page.title()), self.page == page) {
                self.navigate(page, None);
            }
        }
        ui.add_space(12.0);
        ScrollArea::vertical()
            .max_height((ui.available_height() - 36.0).max(0.0))
            .show(ui, |ui| {
                ui.weak("Months");
                for month in months(statements) {
                    if style::nav(ui, &month_label(&month), self.month == month) {
                        self.month = month;
                        self.select(statements);
                    }
                }
                let categories: BTreeSet<_> = statements
                    .iter()
                    .filter(|s| s.currency == self.currency)
                    .flat_map(|s| &s.entries)
                    .filter(|e| e.month() == self.month)
                    .map(|e| e.category)
                    .collect();
                if !categories.is_empty() {
                    ui.add_space(12.0);
                    ui.weak("Categories");
                }
                for category in categories {
                    if style::category_nav(ui, category, self.category == Some(category)) {
                        self.navigate(Page::Transactions, Some(category));
                    }
                }
            });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.weak("On this device");
        });
    }

    pub fn show(&mut self, ui: &mut Ui, statements: &[Statement]) -> Action {
        let mut action = if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O))
        {
            Action::Import
        } else {
            Action::None
        };
        style::sidebar(ui, |ui| self.sidebar(ui, statements));
        let query = self.search.trim().to_lowercase();
        let sources: Vec<_> = statements
            .iter()
            .enumerate()
            .filter(|(_, s)| s.currency == self.currency && s.covers(&self.month))
            .filter(|(_, s)| {
                self.page != Page::Statements
                    || query.is_empty()
                    || [&s.bank, &s.filename, &s.start, &s.end, &s.kind.to_string()]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&query))
            })
            .collect();
        let summary = MonthSummary::new(statements, &self.month, &self.currency);
        let owners: HashMap<_, _> = sources
            .iter()
            .flat_map(|&(index, statement)| {
                statement
                    .entries
                    .iter()
                    .enumerate()
                    .map(move |(row, entry)| (entry.id, (index, row, statement.bank.as_str())))
            })
            .collect();
        let rows: Vec<_> = summary
            .entries
            .iter()
            .filter_map(|entry| {
                let &(index, row, bank) = owners.get(&entry.id)?;
                Some(Row {
                    entry,
                    index,
                    row,
                    bank,
                })
            })
            .filter(|r| {
                let e = r.entry;
                self.category.is_none_or(|c| e.category == c)
                    && (query.is_empty()
                        || [
                            e.detail.as_str(),
                            &e.date,
                            r.bank,
                            &e.category.to_string(),
                            &style::decimal(e.cents.into()),
                        ]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&query)))
            })
            .collect();
        CentralPanel::no_frame()
            .frame(style::page())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    logo(ui);
                    ui.strong("Open CFO");
                    if !self.month.is_empty() {
                        ui.weak(format!("›   {}", month_label(&self.month)));
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong(self.page.title());
                    style::count(
                        ui,
                        if self.page == Page::Statements {
                            sources.len()
                        } else {
                            rows.len()
                        },
                    );
                    if let Some(category) = self.category
                        && ui.button(format!("{category}  ×")).clicked()
                    {
                        self.category = None;
                    }
                    style::right(ui, |ui| {
                        if ui
                            .add(egui::Button::new("Import PDFs…").corner_radius(15))
                            .clicked()
                        {
                            action = Action::Import;
                        }
                        let codes = currencies(statements, &self.month);
                        if codes.len() > 1 {
                            ComboBox::from_id_salt("currency")
                                .selected_text(&self.currency)
                                .width(75.0)
                                .show_ui(ui, |ui| {
                                    for code in codes {
                                        if ui
                                            .selectable_value(
                                                &mut self.currency,
                                                code.clone(),
                                                code,
                                            )
                                            .changed()
                                        {
                                            self.navigate(self.page, None);
                                        }
                                    }
                                });
                        } else {
                            ui.weak(&self.currency);
                        }
                    });
                });
                ui.separator();
                if statements.is_empty() {
                    ui.add_space(ui.available_height() * 0.28);
                    ui.vertical_centered(|ui| {
                        ui.heading("Import your first statement");
                        ui.label(
                            "Choose one or more PDFs, then review the extracted transactions.",
                        );
                        ui.weak("Your statements stay on this device.");
                        ui.add_space(6.0);
                        if ui.add(style::primary("Choose PDFs…")).clicked() {
                            action = Action::Import;
                        }
                    });
                    return;
                }
                match self.page {
                    Page::Overview => self.overview(ui, &summary, &rows, &mut action),
                    Page::Transactions => {
                        if rows.is_empty() {
                            ui.weak("No matching transactions.");
                        }
                        ScrollArea::vertical().show_rows(ui, 44.0, rows.len(), |ui, range| {
                            for item in &rows[range] {
                                item.transaction(ui, &self.currency, &mut action);
                            }
                        });
                    }
                    Page::Statements => statement_list(ui, &sources, &mut action),
                }
            });
        action
    }

    fn overview(
        &mut self,
        ui: &mut Ui,
        summary: &MonthSummary,
        rows: &[Row<'_>],
        action: &mut Action,
    ) {
        ui.columns(3, |columns| {
            for (index, title, value, color) in [
                (0, "Inflow", summary.inflow, GREEN),
                (1, "Outflow", summary.outflow, ORANGE),
            ] {
                let items: Vec<_> = rows
                    .iter()
                    .filter(|r| {
                        r.entry.category != Category::Transfer
                            && (r.entry.cents > 0) == (index == 0)
                    })
                    .collect();
                lane(
                    &mut columns[index],
                    title,
                    color,
                    &money(value, &self.currency),
                    Some(items.len()),
                    |ui| {
                        if items.is_empty() {
                            ui.weak("No transactions");
                        }
                        let height = 20.0
                            + 2.0 * (ui.spacing().interact_size.y + ui.spacing().item_spacing.y)
                            + ui.text_style_height(&egui::TextStyle::Body);
                        ScrollArea::vertical().id_salt(title).show_rows(
                            ui,
                            height,
                            items.len(),
                            |ui, range| {
                                for item in &items[range] {
                                    if item.overview_card(ui, &self.currency, action) {
                                        self.navigate(
                                            Page::Transactions,
                                            Some(item.entry.category),
                                        );
                                    }
                                }
                            },
                        );
                    },
                );
            }
            lane(
                &mut columns[2],
                "Net cash flow",
                BLUE,
                &money(summary.inflow - summary.outflow, &self.currency),
                None,
                |ui| {
                    ui.weak("Excludes transfers");
                    ui.separator();
                    ui.strong("Spending by category");
                    let mut spending: Vec<_> = summary.spending.iter().collect();
                    spending.sort_by_key(|(_, amount)| std::cmp::Reverse(**amount));
                    if spending.is_empty() {
                        ui.weak("No spending");
                    }
                    ScrollArea::vertical().show(ui, |ui| {
                        for (&category, &amount) in spending {
                            let color = style::color(category);
                            let card = style::card().show(ui, |ui| {
                                ui.style_mut().interaction.selectable_labels = false;
                                ui.horizontal(|ui| {
                                    style::dot(ui, color);
                                    ui.label(category.to_string());
                                    style::right(ui, |ui| {
                                        ui.label(money(amount, &self.currency));
                                    });
                                });
                                let share = amount as f32 / summary.outflow as f32;
                                ui.add(
                                    egui::ProgressBar::new(share)
                                        .fill(color)
                                        .desired_height(5.0),
                                );
                            });
                            if card
                                .response
                                .interact(egui::Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.navigate(Page::Transactions, Some(category));
                            }
                        }
                        if ui.button("→  All transactions").clicked() {
                            self.navigate(Page::Transactions, None);
                        }
                    });
                },
            );
        });
    }
}

fn lane(
    ui: &mut Ui,
    title: &str,
    color: Color32,
    total: &str,
    count: Option<usize>,
    body: impl FnOnce(&mut Ui),
) {
    Frame::NONE
        .fill(LANE)
        .inner_margin(9)
        .corner_radius(12)
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.horizontal(|ui| {
                style::dot(ui, color);
                ui.strong(title);
                if let Some(count) = count {
                    ui.weak(count.to_string());
                }
            });
            ui.label(RichText::new(total).strong().size(17.0));
            body(ui);
        });
}

struct Row<'a> {
    entry: &'a Entry,
    bank: &'a str,
    index: usize,
    row: usize,
}

impl Row<'_> {
    fn overview_card(&self, ui: &mut Ui, currency: &str, action: &mut Action) -> bool {
        let entry = self.entry;
        style::card()
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.weak(&entry.date);
                    style::right(ui, |ui| {
                        ui.strong(money(entry.cents.into(), currency));
                    });
                });
                if ui
                    .add(
                        Label::new(&entry.detail)
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text("Edit statement")
                    .clicked()
                {
                    *action = Action::Edit(self.index);
                }
                ui.horizontal(|ui| {
                    style::dot(ui, style::color(entry.category));
                    let clicked = ui.small_button(entry.category.to_string()).clicked();
                    ui.add(Label::new(RichText::new(self.bank).weak()).truncate());
                    clicked
                })
                .inner
            })
            .inner
    }

    fn transaction(&self, ui: &mut Ui, currency: &str, action: &mut Action) {
        let entry = self.entry;
        ui.push_id(entry.id, |ui| {
            style::card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.weak(&entry.date);
                    let width = (ui.available_width() - 335.0).max(85.0);
                    if ui
                        .add_sized(
                            [width, 24.0],
                            egui::Button::new(&entry.detail)
                                .right_text(())
                                .frame(false)
                                .truncate(),
                        )
                        .on_hover_text(format!("{} · Edit statement", self.bank))
                        .clicked()
                    {
                        *action = Action::Edit(self.index);
                    }
                    style::right(ui, |ui| {
                        ui.strong(money(entry.cents.into(), currency));
                        let mut category = entry.category;
                        style::category_picker(ui, &mut category);
                        if category != entry.category {
                            *action = Action::Categorize(self.index, self.row, category);
                        }
                    });
                });
            });
        });
    }
}

fn statement_list(ui: &mut Ui, sources: &[(usize, &Statement)], action: &mut Action) {
    ScrollArea::vertical().show(ui, |ui| {
        for &(index, s) in sources {
            style::card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_ui(
                        egui::vec2((ui.available_width() - 240.0).max(100.0), 24.0),
                        |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(format!("{}   ·   {}", s.bank, s.kind)).strong(),
                                )
                                .truncate(),
                            );
                        },
                    );
                    style::right(ui, |ui| {
                        if ui.button("Edit statement").clicked() {
                            *action = Action::Edit(index);
                        }
                        if ui.button("Save PDF as…").clicked() {
                            *action = Action::Export(index);
                        }
                    });
                });
                ui.weak(format!(
                    "{} – {}    ·    {} transactions    ·    {}",
                    s.start,
                    s.end,
                    s.entries.len(),
                    s.filename
                ));
            });
        }
        if sources.is_empty() {
            ui.weak("No matching statements.");
        }
    });
}

fn logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(23.0, 23.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 6, BLUE);
    for i in 0..3 {
        let size = egui::vec2(3.0, 6.0 + i as f32 * 3.0);
        let start = rect.left_bottom() + egui::vec2(5.0 + i as f32 * 5.0, -5.0 - size.y);
        ui.painter()
            .rect_filled(egui::Rect::from_min_size(start, size), 1, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{Decision, Review};

    #[test]
    fn render_all_pages_and_statement_editor_without_a_display() {
        let statement = open_cfo_core::parse(
            "DBS Savings Account Statement SGD\n01/01/2026 to 31/01/2026\n03 Jan Cafe -25.10",
            "sample.pdf",
            "synthetic",
        )
        .statement;
        let statements = [statement];
        let mut board = Dashboard::default();
        board.select(&statements);
        assert_eq!(board.month, "2026-01");
        assert_eq!(board.currency, "SGD");
        let ctx = egui::Context::default();
        style::configure(&ctx);
        for page in [Page::Overview, Page::Transactions, Page::Statements] {
            board.navigate(page, None);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                assert!(matches!(board.show(ui, &statements), Action::None));
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        }
        let mut review = Review::edit(0, &statements[0]);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            assert!(matches!(review.show(ui, &statements), Decision::None));
        });
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }
}
