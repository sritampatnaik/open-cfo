use crate::chat::Chat;
use crate::overview;
use crate::portfolio::Portfolio;
use crate::style::{self, money, month_label};
use eframe::egui::{
    self, CentralPanel, ComboBox, Label, RichText, ScrollArea, TextEdit, Ui, containers::Sides,
};
use open_cfo_core::{Category, Entry, MonthSummary, Statement, Store, currencies, months};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub enum Action {
    None,
    ToggleChat,
    ApplyChat(String),
    Settings,
    Import,
    Export(usize),
    Edit(usize, Option<usize>),
    Categorize(usize, usize, Category),
}

#[derive(Default, Copy, Clone, PartialEq)]
enum Page {
    #[default]
    Overview,
    NetWorth,
    Transactions,
    Statements,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::NetWorth => "Net Worth",
            Self::Transactions => "Transactions",
            Self::Statements => "Statements",
        }
    }
}

#[derive(Default)]
pub struct Dashboard {
    pub chat: Chat,
    page: Page,
    portfolio: Portfolio,
    month: String,
    currency: String,
    category: Option<Category>,
    search: String,
    summaries: BTreeMap<String, BTreeMap<String, MonthSummary>>,
    bars: bool,
}

impl Dashboard {
    pub fn settings_closed(&mut self) {
        self.chat = Chat::default();
        self.portfolio.invalidate();
    }

    fn navigate(&mut self, page: Page, category: Option<Category>) {
        self.page = page;
        self.category = category;
        self.search.clear();
    }

    pub fn focus(&mut self, statements: &[Statement], index: usize) {
        let statement = &statements[index];
        self.month = statement.month().to_owned();
        self.currency.clone_from(&statement.currency);
        self.select(statements);
    }

    pub fn select(&mut self, statements: &[Statement]) {
        self.refresh(statements);
        self.select_month(statements);
    }

    pub fn refresh(&mut self, statements: &[Statement]) {
        self.summaries = MonthSummary::grouped(statements);
    }

    fn select_month(&mut self, statements: &[Statement]) {
        self.chat.clear();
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

    fn sidebar(&mut self, ui: &mut Ui, statements: &[Statement], action: &mut Action) {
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
        if !self.chat.overlay(ui)
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K))
        {
            search.request_focus();
        }
        if search.changed() && matches!(self.page, Page::Overview | Page::NetWorth) {
            self.page = Page::Transactions;
        }
        ui.add_space(15.0);
        for (page, icon) in [
            (Page::Overview, "◴"),
            (Page::NetWorth, "↗"),
            (Page::Transactions, "⇅"),
            (Page::Statements, "▤"),
        ] {
            if style::nav(ui, &format!("{icon}   {}", page.title()), self.page == page) {
                self.navigate(page, None);
            }
        }
        ui.add_space(19.0);
        ScrollArea::vertical()
            .max_height((ui.available_height() - 79.0).max(0.0))
            .show(ui, |ui| {
                if self.page == Page::NetWorth {
                    return;
                }
                let available = months(statements);
                if !available.is_empty() {
                    style::caption(ui, "Months");
                    ui.add_space(4.0);
                }
                for month in available {
                    if style::nav(ui, &month_label(&month), self.month == month) {
                        self.month = month;
                        self.select_month(statements);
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
                    ui.add_space(18.0);
                    style::caption(ui, "Categories");
                    ui.add_space(4.0);
                }
                for category in categories {
                    if style::category_nav(ui, category, self.category == Some(category)) {
                        self.navigate(Page::Transactions, Some(category));
                    }
                }
            });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            if style::nav(ui, "⚙   Settings", false) {
                *action = Action::Settings;
            }
            if style::nav(ui, "✦   Ask CFO", self.chat.open) {
                *action = Action::ToggleChat;
            }
        });
    }

    pub fn show(&mut self, ui: &mut Ui, statements: &[Statement], store: &Store) -> Action {
        self.portfolio.poll(store);
        if self.portfolio.take_changed() {
            self.chat.clear();
        }
        // Net Worth has local-only report imports. Don't open the optional
        // AI-backed bank importer while reviewing investment balances.
        let mut action = if self.page != Page::NetWorth
            && !self.chat.overlay(ui)
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O))
        {
            Action::Import
        } else {
            Action::None
        };
        let proposal = self.chat.show(ui, &self.month, &self.currency);
        style::sidebar(ui, |ui| self.sidebar(ui, statements, &mut action));
        CentralPanel::no_frame()
            .frame(style::page())
            .show(ui, |ui| {
                if self.page == Page::NetWorth {
                    self.portfolio.show(ui, store);
                    return;
                }
                self.portfolio.leave();
                if statements.is_empty() {
                    ui.add_space(ui.available_height() * 0.22);
                    ui.vertical_centered(|ui| {
                        style::mark(ui, 56.0);
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Import your first statement")
                                .heading()
                                .size(32.0),
                        );
                        ui.label("Choose one or more bank or credit card PDFs.");
                        ui.weak("Confirm months and currencies, then review transactions before saving on this device.");
                        ui.add_space(12.0);
                        if ui.add(style::primary("+  Import PDFs")).clicked() {
                            action = Action::Import;
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(month_label(&self.month))
                            .size(28.0)
                            .extra_letter_spacing(-0.6),
                    );
                    style::right(ui, |ui| {
                        if ui.add(style::primary("+  Import PDFs")).clicked() {
                            action = Action::Import;
                        }
                        ui.spacing_mut().interact_size.y = 36.0;
                        let codes = currencies(statements, &self.month);
                        if codes.len() == 1 {
                            ui.weak(&self.currency);
                            return;
                        }
                        ComboBox::from_id_salt("currency")
                            .selected_text(&self.currency)
                            .width(82.0)
                            .show_ui(ui, |ui| {
                                for code in codes {
                                    if ui
                                        .selectable_value(&mut self.currency, code.clone(), code)
                                        .changed()
                                    {
                                        self.chat.clear();
                                        self.navigate(self.page, None);
                                    }
                                }
                            });
                    });
                });
                ui.add_space(5.0);
                ui.separator();
                ui.add_space(5.0);
                self.content(ui, statements, &mut action);
            });
        proposal.map_or(action, Action::ApplyChat)
    }

    fn content(&mut self, ui: &mut Ui, statements: &[Statement], action: &mut Action) {
        let query = self.search.trim().to_lowercase();
        let sources = statements
            .iter()
            .enumerate()
            .filter(|(_, s)| s.currency == self.currency && s.covers(&self.month));
        if self.page == Page::Statements {
            let matches: Vec<_> = sources
                .filter(|(_, s)| {
                    query.is_empty()
                        || [
                            s.bank.as_str(),
                            &s.filename,
                            s.month(),
                            &month_label(s.month()),
                            &s.kind.to_string(),
                        ]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&query))
                })
                .collect();
            self.list_title(ui, matches.len());
            statement_list(ui, &matches, action);
            return;
        }
        let Some(summary) = self
            .summaries
            .get(&self.month)
            .and_then(|values| values.get(&self.currency))
        else {
            return;
        };
        let owners: HashMap<_, _> = sources
            .flat_map(|(index, statement)| {
                statement
                    .entries
                    .iter()
                    .enumerate()
                    .map(move |(row, entry)| (entry.id, (index, row, statement.bank.as_str())))
            })
            .collect();
        let rows = summary.entries.iter().filter_map(|entry| {
            let &(index, row, bank) = owners.get(&entry.id)?;
            Some(Row {
                entry: &statements[index].entries[row],
                index,
                row,
                bank,
            })
        });
        if self.page == Page::Overview {
            let recent: Vec<_> = rows.take(6).collect();
            let history = overview::history(&self.summaries, &self.month, &self.currency);
            match overview::show(
                ui,
                summary,
                &recent,
                &self.currency,
                &history,
                &mut self.bars,
            ) {
                overview::Link::Month(month) => {
                    self.month = month;
                    self.select_month(statements);
                }
                overview::Link::Transactions(category) => {
                    self.navigate(Page::Transactions, category)
                }
                overview::Link::Edit(index, row) => *action = Action::Edit(index, Some(row)),
                overview::Link::Statements => self.navigate(Page::Statements, None),
                overview::Link::None => {}
            }
            return;
        }
        let rows: Vec<_> = rows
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
                            &money(e.cents.into(), &self.currency),
                        ]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&query)))
            })
            .collect();
        self.list_title(ui, rows.len());
        if rows.is_empty() {
            ui.weak("No matching transactions.");
        }
        ScrollArea::vertical()
            .id_salt(("transactions", &self.month, &self.currency, self.category))
            .show_rows(ui, 46.0, rows.len(), |ui, range| {
                for item in &rows[range] {
                    item.transaction(ui, &self.currency, action);
                }
            });
    }

    fn list_title(&mut self, ui: &mut Ui, count: usize) {
        ui.horizontal(|ui| {
            ui.heading(self.page.title());
            style::count(ui, count);
            if let Some(category) = self.category
                && ui
                    .button((style::category_icon(category), format!("{category}  ×")))
                    .clicked()
            {
                self.category = None;
            }
        });
        ui.add_space(5.0);
    }
}

pub struct Row<'a> {
    pub entry: &'a Entry,
    pub bank: &'a str,
    pub index: usize,
    pub row: usize,
}

impl Row<'_> {
    fn transaction(&self, ui: &mut Ui, currency: &str, action: &mut Action) {
        let entry = self.entry;
        let mut category = entry.category;
        ui.push_id(entry.id, |ui| {
            let wide = ui.available_width() >= 755.0;
            let top = ui.cursor().top();
            ui.painter().hline(
                ui.available_rect_before_wrap().x_range(),
                top,
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
            let (edit, ()) = Sides::new().height(46.0).shrink_left().truncate().show(
                ui,
                |ui| {
                    ui.weak(&entry.date);
                    ui.add(
                        egui::Button::new(&entry.detail)
                            .right_text(())
                            .frame(false)
                            .truncate(),
                    )
                    .on_hover_text(format!("{} · {} · Edit statement", entry.detail, self.bank))
                    .clicked()
                },
                |ui| {
                    let amount = money(entry.cents.into(), currency);
                    ui.add_sized(
                        [186.0, 30.0],
                        Label::new(amount).truncate().halign(egui::Align::Max),
                    );
                    style::category_chip(ui, &mut category);
                    if wide {
                        ui.add_sized(
                            [84.0, 30.0],
                            Label::new(RichText::new(self.bank).weak()).truncate(),
                        )
                        .on_hover_text(self.bank);
                    }
                },
            );
            if edit {
                *action = Action::Edit(self.index, Some(self.row));
            } else if category != entry.category {
                *action = Action::Categorize(self.index, self.row, category);
            }
        });
    }
}

fn statement_list(ui: &mut Ui, sources: &[(usize, &Statement)], action: &mut Action) {
    ScrollArea::vertical().id_salt("statements").show(ui, |ui| {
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
                            *action = Action::Edit(index, None);
                        }
                        if ui.button("Save PDF as…").clicked() {
                            *action = Action::Export(index);
                        }
                    });
                });
                ui.weak(format!(
                    "{}    ·    {} transactions    ·    {}",
                    month_label(s.month()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{Decision, Review};
    use open_cfo_core::worth::{Change, Kind, Position};

    #[test]
    fn ask_cfo_is_reachable_without_statements_at_minimum_window_size() {
        let store = Store::open(":memory:").unwrap();
        let ctx = egui::Context::default();
        style::configure(&ctx);
        let mut board = Dashboard::default();
        crate::assert_minimum_ui(&ctx, &["✦   Ask CFO", "⚙   Settings"], |ui| {
            assert!(matches!(board.show(ui, &[], &store), Action::None));
        });
        board.chat.toggle(&store).unwrap();
        // The first frame sizes the drawer.
        crate::assert_minimum_ui(&ctx, &[], |ui| {
            assert!(matches!(board.show(ui, &[], &store), Action::None));
        });
        crate::assert_minimum_ui(&ctx, &["Ask CFO", "What’s my net worth?", "Send"], |ui| {
            assert!(matches!(board.show(ui, &[], &store), Action::None));
        });
    }

    #[test]
    fn net_worth_without_statements_at_minimum_window_size() {
        let store = Store::open(":memory:").unwrap();
        let ctx = egui::Context::default();
        style::configure(&ctx);
        let render = |expected: &str| {
            let mut board = Dashboard::default();
            board.navigate(Page::NetWorth, None);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(920.0, 540.0));
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                assert!(matches!(board.show(ui, &[], &store), Action::None));
                assert!(ui.min_rect().right() <= screen.right() + 1.0);
            });
            output.textures_delta.clear();
            assert!(output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == expected)
            }), "Missing {expected}");
        };
        render("Add a stock or savings balance");
        store
            .change_worth(Change::Save(Position {
                kind: Kind::Stock,
                name: "TEST".into(),
                currency: "USD".into(),
                shares: "0.125".into(),
                ..Default::default()
            }))
            .unwrap();
        render("Partial total");
    }

    #[test]
    fn overview_handles_empty_transfer_only_and_large_values_at_desktop_widths() {
        let store = Store::open(":memory:").unwrap();
        let mut board = Dashboard::default();
        let mut statements = Vec::new();
        let ctx = egui::Context::default();
        style::configure(&ctx);
        let mut statement = open_cfo_core::parse(
            "DBS Savings Account Statement SGD\n01/09/2026 to 30/09/2026",
            "sample.pdf",
            "synthetic",
        )
        .statement;
        statement.bank = "Long bank name ".repeat(20);
        statement.end = "2026-09-30".into();
        statement.currency = "SGD".into();
        statement.entries.clear();
        for state in 0..4 {
            if state == 1 {
                statements.push(statement.clone());
            } else if state == 2 {
                statements[0].entries.push(Entry::new(
                    "2026-09-03".into(),
                    "Internal transfer".into(),
                    -100,
                ));
            } else if state == 3 {
                for category in Category::ALL {
                    let mut entry = Entry::new(
                        "2026-09-04".into(),
                        "Long transaction ".repeat(40),
                        -99_999_999_999_999,
                    );
                    entry.category = category;
                    statements[0].entries.push(entry);
                }
            }
            board.select(&statements);
            for width in [920.0, 1120.0, 1540.0] {
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 540.0));
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    assert!(matches!(board.show(ui, &statements, &store), Action::None));
                    assert!(
                        ui.min_rect().right() <= width + 1.0,
                        "{state} at {width}: {:?}",
                        ui.min_rect()
                    );
                });
                output.textures_delta.clear();
                assert!(!output.shapes.is_empty());
            }
        }
    }

    #[test]
    fn render_all_pages_and_statement_editor_without_a_display() {
        let store = Store::open(":memory:").unwrap();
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
        for page in [
            Page::Overview,
            Page::NetWorth,
            Page::Transactions,
            Page::Statements,
        ] {
            board.navigate(page, None);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                assert!(matches!(board.show(ui, &statements, &store), Action::None));
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        }
        let mut review = Review::edit(0, &statements[0], None);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            assert!(matches!(review.show(ui, &statements), Decision::None));
        });
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }
}
