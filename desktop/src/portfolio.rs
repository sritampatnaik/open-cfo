use crate::style::{self, money};
use eframe::egui::{self, Label, RichText, ScrollArea, TextEdit, Ui, containers::Sides};
use open_cfo_core::Store;
use open_cfo_core::worth::{Change, Kind, Position, Quote, Snapshot, fetch_quote};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

#[derive(Default)]
pub struct Portfolio {
    snapshot: Option<Snapshot>,
    screen: Screen,
    pending: Option<Pending>,
    error: Option<String>,
}

#[derive(Default)]
enum Screen {
    #[default]
    Holdings,
    Edit {
        item: Position,
        removing: bool,
    },
    Base(String),
    Rate {
        currency: String,
        rate: String,
    },
    Finnhub(String),
}

struct Pending {
    symbol: String,
    result: Receiver<Result<Quote, String>>,
}

impl Portfolio {
    pub fn leave(&mut self) {
        // Never retain an unsaved API key when switching tabs.
        if matches!(self.screen, Screen::Finnhub(_)) {
            self.screen = Screen::Holdings;
            self.error = None;
        }
    }

    fn apply(&mut self, store: &Store, change: Change) {
        match store.change_worth(change) {
            Ok(snapshot) => {
                self.snapshot = Some(snapshot);
                self.screen = Screen::Holdings;
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn refresh(&mut self, ctx: egui::Context, symbol: String) {
        let (tx, result) = mpsc::channel();
        let ticker = symbol.clone();
        self.error = None;
        match thread::Builder::new()
            .name("stock-quote".into())
            .spawn(move || {
                let quote = fetch_quote(&ticker).map_err(|error| error.to_string());
                let _ = tx.send(quote);
                ctx.request_repaint();
            }) {
            Ok(_) => self.pending = Some(Pending { symbol, result }),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub fn poll(&mut self, store: &Store) {
        let Some(pending) = &self.pending else { return };
        match pending.result.try_recv() {
            Ok(Ok(quote)) => self.apply(store, Change::Quote(quote)),
            Ok(Err(error)) => self.error = Some(error),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => self.error = Some("Quote request stopped.".into()),
        }
        self.pending = None;
    }

    pub fn show(&mut self, ui: &mut Ui, store: &Store) {
        if self.snapshot.is_none() && self.error.is_none() {
            match store.worth() {
                Ok(snapshot) => self.snapshot = Some(snapshot),
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        let mut next = None;
        let mut change = None;
        let mut refresh = None;
        let editing = !matches!(self.screen, Screen::Holdings);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Net Worth")
                    .size(28.0)
                    .extra_letter_spacing(-0.6),
            );
            if let Some(data) = &self.snapshot {
                style::right(ui, |ui| {
                    if editing {
                        if ui.button("Cancel").clicked() {
                            next = Some(Screen::Holdings);
                        }
                    } else {
                        ui.add_enabled_ui(self.pending.is_none(), |ui| {
                            if ui.button("Finnhub quotes").clicked() {
                                next = Some(Screen::Finnhub(String::new()));
                            }
                            if ui.button(format!("Currency: {}", data.base)).clicked() {
                                next = Some(Screen::Base(data.base.clone()));
                            }
                        });
                    }
                });
            }
        });
        ui.separator();
        if let Some(error) = &self.error {
            ui.colored_label(style::ERROR, error);
        }
        let Some(data) = &self.snapshot else {
            if ui.button("Retry").clicked() {
                self.error = None;
                ui.ctx().request_repaint();
            }
            return;
        };
        ScrollArea::vertical()
            .id_salt(("worth", editing))
            .show(ui, |ui| {
                if matches!(self.screen, Screen::Holdings) {
                    summary(ui, data);
                    if let Some(pending) = &self.pending {
                        ui.weak(format!("Refreshing {}…", pending.symbol));
                    }
                    // A pending quote must not overwrite an edit or resurrect a removed stock.
                    ui.add_enabled_ui(self.pending.is_none(), |ui| {
                        holdings(ui, data, &mut next, &mut refresh);
                    });
                } else {
                    style::card().show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        change = self.screen.form(ui, data);
                    });
                }
            });
        if let Some(screen) = next {
            self.screen = screen;
            self.error = None;
        } else if let Some(change) = change {
            self.apply(store, change);
        } else if let Some(symbol) = refresh {
            self.refresh(ui.ctx().clone(), symbol);
        }
    }
}

fn summary(ui: &mut Ui, data: &Snapshot) {
    style::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let partial = data.values.iter().any(Option::is_none);
        style::caption(
            ui,
            if partial {
                "Partial total"
            } else {
                "Total net worth"
            },
        );
        ui.label(RichText::new(money(data.total.into(), &data.base)).size(28.0));
        ui.columns(3, |columns| {
            for (column, (name, cents)) in columns.iter_mut().zip([
                ("Stocks", data.stocks),
                ("Savings", data.savings),
                ("Less debts", data.debts),
            ]) {
                column.weak(name);
                let value = money(cents.into(), &data.base);
                column
                    .add(Label::new(&value).truncate())
                    .on_hover_text(value);
            }
        });
        if partial {
            ui.colored_label(
                style::WARNING,
                "Items missing a price or exchange rate are excluded.",
            );
        }
    });
}

fn holdings(ui: &mut Ui, data: &Snapshot, next: &mut Option<Screen>, refresh: &mut Option<String>) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.heading("Holdings");
        style::count(ui, data.items.len());
        style::right(ui, |ui| {
            for (kind, title) in [
                (Kind::Debt, "+ Debt"),
                (Kind::Savings, "+ Savings"),
                (Kind::Stock, "+ Stock"),
            ] {
                if ui.button(title).clicked() {
                    *next = Some(Screen::Edit {
                        item: Position {
                            kind,
                            currency: if kind == Kind::Stock {
                                "USD".into()
                            } else {
                                data.base.clone()
                            },
                            ..Default::default()
                        },
                        removing: false,
                    });
                }
            }
        });
    });
    if data.items.is_empty() {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.heading("Add a stock or savings balance");
            ui.weak("Track your assets and debts independently of imported statements.");
            ui.weak("Enter prices offline or connect Finnhub for US stock quotes.");
        });
    }
    for (item, value) in data.items.iter().zip(&data.values) {
        ui.push_id(&item.id, |ui| {
            ui.separator();
            Sides::new().shrink_left().truncate().show(
                ui,
                |ui| {
                    ui.add(Label::new(RichText::new(&item.name).strong()).truncate())
                        .on_hover_text(&item.name);
                },
                |ui| {
                    if ui.button("Edit").clicked() {
                        *next = Some(Screen::Edit {
                            item: item.clone(),
                            removing: false,
                        });
                    }
                    if data.connected
                        && item.kind == Kind::Stock
                        && item.currency == "USD"
                        && ui
                            .button("Refresh")
                            .on_hover_text("Request this US ticker from Finnhub")
                            .clicked()
                    {
                        *refresh = Some(item.name.clone());
                    }
                    if let Some(value) = value {
                        ui.label(money((*value).into(), &data.base));
                    } else {
                        ui.colored_label(style::WARNING, "Not included");
                    }
                },
            );
            match item.kind {
                Kind::Stock if item.amount.is_empty() => {
                    ui.colored_label(
                        style::WARNING,
                        format!(
                            "{} shares · Edit to add a {} price",
                            item.shares, item.currency
                        ),
                    );
                }
                Kind::Stock => {
                    ui.weak(format!(
                        "{} shares × {} {}",
                        item.shares, item.currency, item.amount
                    ));
                }
                Kind::Savings | Kind::Debt => {
                    let kind = if item.kind == Kind::Savings {
                        "Savings"
                    } else {
                        "Debt"
                    };
                    ui.weak(format!("{kind} · {} {}", item.currency, item.amount));
                }
            }
            if !item.updated.is_empty() {
                style::caption(ui, &item.updated);
            }
            if item.currency != data.base {
                let rate = data.rates.get(&item.currency);
                ui.horizontal(|ui| {
                    if let Some(rate) = rate {
                        ui.weak(format!("1 {} = {rate} {}", item.currency, data.base));
                    } else {
                        ui.colored_label(style::WARNING, "Missing exchange rate");
                    }
                    if ui
                        .button(if rate.is_some() {
                            "Edit rate"
                        } else {
                            "Set rate"
                        })
                        .clicked()
                    {
                        *next = Some(Screen::Rate {
                            currency: item.currency.clone(),
                            rate: rate.cloned().unwrap_or_default(),
                        });
                    }
                });
            }
        });
    }
}

impl Screen {
    fn form(&mut self, ui: &mut Ui, data: &Snapshot) -> Option<Change> {
        match self {
            Self::Holdings => None,
            Self::Edit { item, removing } => {
                let verb = if item.id.is_some() { "Edit" } else { "Add" };
                ui.heading(format!(
                    "{verb} {}",
                    match item.kind {
                        Kind::Stock => "stock",
                        Kind::Savings => "savings",
                        Kind::Debt => "debt",
                    }
                ));
                if *removing {
                    ui.label(format!("Remove {} from your net worth?", item.name));
                    if ui.button("Confirm removal").clicked() {
                        return item.id.clone().map(Change::Remove);
                    }
                    if ui.button("Keep item").clicked() {
                        *removing = false;
                    }
                    return None;
                }
                let stock = item.kind == Kind::Stock;
                ui.columns(2, |cols| {
                    field(
                        &mut cols[0],
                        if stock { "Ticker" } else { "Name" },
                        &mut item.name,
                    );
                    field(&mut cols[1], "Currency code", &mut item.currency);
                });
                if stock {
                    ui.columns(2, |cols| {
                        field(
                            &mut cols[0],
                            "Shares (up to 6 decimal places)",
                            &mut item.shares,
                        );
                        field(&mut cols[1], "Price per share (optional)", &mut item.amount);
                    });
                    ui.weak(
                        "Enter a manual price or save without one and refresh a US stock later.",
                    );
                } else {
                    field(
                        ui,
                        if item.kind == Kind::Debt {
                            "Amount owed (positive)"
                        } else {
                            "Balance"
                        },
                        &mut item.amount,
                    );
                }
                let currency = item.currency.trim().to_ascii_uppercase();
                if !currency.is_empty()
                    && currency != data.base
                    && !data.rates.contains_key(&currency)
                {
                    ui.weak("Set the exchange rate on the holding after saving.");
                }
                ui.add_space(6.0);
                if ui.add(style::primary("Save item")).clicked() {
                    return Some(Change::Save(item.clone()));
                }
                if item.id.is_some() && ui.button("Remove item").clicked() {
                    *removing = true;
                }
                None
            }
            Self::Base(base) => {
                ui.heading("Reporting currency");
                field(ui, "Currency code", base);
                ui.colored_label(style::WARNING, "Changing currency clears all exchange rates. Enter new rates on your holdings.");
                ui.add_enabled(
                    !base.trim().eq_ignore_ascii_case(&data.base),
                    style::primary("Change currency"),
                )
                .clicked()
                .then(|| Change::Base(base.clone()))
            }
            Self::Rate { currency, rate } => {
                ui.heading("Manual exchange rate");
                field(ui, &format!("1 {currency} in {}", data.base), rate);
                ui.weak(format!("This rate applies to all {currency} holdings."));
                ui.add(style::primary("Save rate"))
                    .clicked()
                    .then(|| Change::Rate {
                        currency: currency.clone(),
                        rate: rate.clone(),
                    })
            }
            Self::Finnhub(key) => {
                ui.heading("Finnhub quotes");
                ui.label("Optional for US stocks priced in USD. Your personal API key is stored in the system credential store.");
                ui.weak("Click Refresh to send just that US ticker to Finnhub, with your key for authentication. No automatic requests, share counts or balances.");
                if data.connected {
                    ui.label("Connected");
                    return ui
                        .button("Disconnect and remove key")
                        .clicked()
                        .then_some(Change::Disconnect);
                }
                ui.hyperlink_to("Get a Finnhub key", "https://finnhub.io/register");
                let mut edit = TextEdit::singleline(key)
                    .password(true)
                    .hint_text("Personal Finnhub API key")
                    .show(ui);
                edit.state.clear_undoer();
                edit.state.store(ui.ctx(), edit.response.id);
                ui.add_enabled(!key.trim().is_empty(), style::primary("Save key"))
                    .clicked()
                    .then(|| Change::Connect(std::mem::take(key)))
            }
        }
    }
}

fn field(ui: &mut Ui, label: &str, value: &mut String) {
    style::caption(ui, label);
    ui.add(TextEdit::singleline(value).desired_width(ui.available_width().min(300.0)));
}
