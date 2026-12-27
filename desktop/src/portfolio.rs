use crate::{
    reports::{self, Editor},
    style::{self, money, month_label},
};
use eframe::egui::{self, Label, RichText, ScrollArea, TextEdit, Ui, containers::Sides};
use open_cfo_core::worth::{Change, Kind, Position, Quote, Snapshot, fetch_quote};
use open_cfo_core::{
    Store,
    broker::Account,
    parse_cents,
    reports::{Kind as ReportKind, Report},
};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

#[derive(Default)]
pub struct Portfolio {
    snapshot: Option<Snapshot>,
    screen: Screen,
    pending: Option<Pending>,
    error: Option<String>,
    changed: bool,
}

#[derive(Default)]
enum Screen {
    #[default]
    Holdings,
    Cpf(Box<Editor>),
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
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn invalidate(&mut self) {
        // Settings can change brokerage balances. Keep manual drafts and in-flight quotes.
        self.snapshot = None;
        self.error = None;
    }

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
                self.changed = true;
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
        if let (Screen::Cpf(editor), Some(data)) = (&mut self.screen, &mut self.snapshot) {
            if editor.show(ui, store, data) {
                self.screen = Screen::Holdings;
                self.changed = true;
            }
            return;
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
                            let title = if data.reports.cpf.is_some() {
                                "Edit CPF"
                            } else {
                                "Add CPF"
                            };
                            if ui.button(title).clicked() {
                                next = Some(Screen::Cpf(Box::new(Editor::cpf(&data.reports))));
                            }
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
                        if let Some(cpf) = &data.reports.cpf {
                            breakdown(ui, cpf, data, &mut next);
                        }
                        brokerages(ui, data, &mut next);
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
        let partial = data.values.iter().any(Option::is_none)
            || data.brokers.iter().any(|b| b.included && b.value.is_none())
            || [&data.reports.cpf, &data.reports.endowus]
                .into_iter()
                .flatten()
                .any(|r| r.value.is_none());
        style::caption(
            ui,
            if partial {
                "Partial total"
            } else {
                "Total net worth"
            },
        );
        ui.label(RichText::new(money(data.total.into(), &data.base)).size(28.0));
        let cpf = data.reports.cpf.as_ref();
        ui.columns(if cpf.is_some() { 5 } else { 4 }, |columns| {
            let totals = [
                ("Stocks", Some(data.stocks)),
                ("Savings", Some(data.savings)),
                ("Brokerages", Some(data.broker_total)),
                ("Less debts", Some(data.debts)),
            ];
            for (column, (name, cents)) in columns
                .iter_mut()
                .zip(totals.into_iter().chain(cpf.map(|r| ("CPF", r.value))))
            {
                column.weak(name);
                let value = cents.map_or_else(|| "—".into(), |v| money(v.into(), &data.base));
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

fn brokerages(ui: &mut Ui, data: &Snapshot, next: &mut Option<Screen>) {
    if data.brokers.is_empty() && data.reports.endowus.is_none() {
        ui.weak("Connect a brokerage or upload Endowus PDFs in Settings → Brokerages.");
        return;
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.heading("Brokerages");
        ui.weak("Refresh or manage in Settings → Brokerages.");
    });
    if let Some(endowus) = &data.reports.endowus {
        breakdown(ui, endowus, data, next);
    }
    for account in &data.brokers {
        let name = data
            .providers
            .iter()
            .find(|p| p.id == account.provider)
            .map_or(account.provider.as_str(), |p| p.name);
        ui.push_id(&account.provider, |ui| {
            style::card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    reports::logo(ui, &account.provider, name);
                    ui.weak("All accounts");
                    ui.strong(money(account.total.into(), &account.currency));
                    if !account.included {
                        ui.weak("Excluded from Net Worth");
                    } else if let Some(value) = account.value {
                        if account.currency != data.base {
                            ui.label(format!("= {}", money(value.into(), &data.base)));
                        }
                    } else {
                        ui.colored_label(style::WARNING, "Not included");
                    }
                });
                style::caption(ui, &format!("Last refreshed {}", account.updated));
                exchange_rate(ui, data, &account.currency, next);
                // The broker's aggregate already includes these balances and positions.
                egui::CollapsingHeader::new(format!(
                    "Cash ({}) and positions ({})",
                    account.cash.len(),
                    account.positions.len()
                ))
                .id_salt("details")
                .default_open(account.cash.len() + account.positions.len() <= 5)
                .show(ui, |ui| details(ui, account));
            });
        });
    }
}

fn breakdown(ui: &mut Ui, report: &Report, data: &Snapshot, next: &mut Option<Screen>) {
    style::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            match report.kind {
                ReportKind::Endowus => reports::logo(ui, "endowus", "Endowus"),
                ReportKind::Cpf => {
                    ui.heading("CPF");
                }
            }
            ui.weak(month_label(&report.month));
            ui.strong(money(report.total.into(), "SGD"));
            match report.value {
                Some(value) if data.base != "SGD" => {
                    ui.label(format!("= {}", money(value.into(), &data.base)));
                }
                None => {
                    ui.colored_label(style::WARNING, "Not included");
                }
                _ => {}
            }
        });
        exchange_rate(ui, data, "SGD", next);
        ui.separator();
        for row in &report.rows {
            Sides::new().shrink_left().truncate().show(
                ui,
                |ui| {
                    if !row.funding.is_empty() {
                        ui.weak(&row.funding);
                    }
                    ui.add(Label::new(&row.name).truncate())
                        .on_hover_text(&row.name);
                },
                |ui| {
                    if let Some(cents) = parse_cents(&row.amount) {
                        ui.label(money(cents.into(), "SGD"));
                    }
                    if !row.included {
                        ui.weak("Excluded");
                    }
                },
            );
        }
    });
}

fn details(ui: &mut Ui, account: &Account) {
    if !account.cash.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.weak("Cash");
            for cash in &account.cash {
                ui.label(money(cash.amount.into(), &cash.currency));
            }
        });
    }
    if !account.positions.is_empty() {
        ui.columns(3, |cols| {
            for (col, label) in cols.iter_mut().zip(["Position", "Quantity", "P&L"]) {
                style::caption(col, label);
            }
        });
        for position in &account.positions {
            ui.columns(3, |cols| {
                cols[0]
                    .add(Label::new(&position.name).truncate())
                    .on_hover_text(&position.name);
                cols[1]
                    .add(Label::new(&position.quantity).truncate())
                    .on_hover_text(&position.quantity);
                let profit = position
                    .profit
                    .map(|cents| money(cents.into(), &position.currency))
                    .unwrap_or_else(|| "—".into());
                cols[2]
                    .add(Label::new(&profit).truncate())
                    .on_hover_text(profit);
            });
        }
    }
}

fn holdings(ui: &mut Ui, data: &Snapshot, next: &mut Option<Screen>, refresh: &mut Option<String>) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.heading("Manual holdings");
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
    if data.items.is_empty()
        && data.brokers.is_empty()
        && data.reports.endowus.is_none()
        && data.reports.cpf.is_none()
    {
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
            exchange_rate(ui, data, &item.currency, next);
        });
    }
}

fn exchange_rate(ui: &mut Ui, data: &Snapshot, currency: &str, next: &mut Option<Screen>) {
    if currency == data.base {
        return;
    }
    let rate = data.rates.get(currency);
    ui.horizontal(|ui| {
        if let Some(rate) = rate {
            ui.weak(format!("1 {currency} = {rate} {}", data.base));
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
                currency: currency.into(),
                rate: rate.cloned().unwrap_or_default(),
            });
        }
    });
}

impl Screen {
    fn form(&mut self, ui: &mut Ui, data: &Snapshot) -> Option<Change> {
        match self {
            Self::Holdings | Self::Cpf(_) => None,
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
                ui.colored_label(style::WARNING, "Changing currency clears all exchange rates. Enter new rates on your holdings and brokerage balances.");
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
                ui.weak(format!(
                    "This rate applies to all {currency} holdings and brokerage balances."
                ));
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

#[test]
fn brokerage_totals_distinguish_exclusion_from_missing_rates_at_minimum_size() {
    let store = Store::open(":memory:").unwrap();
    let ctx = egui::Context::default();
    style::configure(&ctx);
    let render = |portfolio: &mut Portfolio, expected: &[&str]| {
        crate::assert_minimum_ui(&ctx, expected, |ui| {
            style::sidebar(ui, |_| {});
            egui::CentralPanel::no_frame()
                .frame(style::page())
                .show(ui, |ui| {
                    portfolio.show(ui, &store);
                });
        });
    };
    let mut portfolio = Portfolio {
        snapshot: Some(crate::brokerages::sample_snapshot(&store)),
        ..Default::default()
    };
    render(
        &mut portfolio,
        &[
            "Total net worth",
            "Excluded from Net Worth",
            "EUR 1,234.56",
            "GBP 15.00",
            "0.125",
            "-JPY 45.00",
        ],
    );
    portfolio.snapshot.as_mut().unwrap().brokers[0].included = true;
    render(&mut portfolio, &["Partial total", "Set rate"]);
    let data = portfolio.snapshot.as_mut().unwrap();
    data.rates.insert("EUR".into(), "1.25".into());
    data.brokers[0].value = Some(154320);
    data.broker_total = 154320;
    data.total = 154320;
    render(
        &mut portfolio,
        &["Total net worth", "= USD 1,543.20", "Edit rate"],
    );
    portfolio.invalidate();
    render(
        &mut portfolio,
        &["Add CPF", "Add a stock or savings balance"],
    );
}

#[test]
fn endowus_and_cpf_breakdowns_distinguish_sgd_balances_from_converted_values() {
    let store = Store::open(":memory:").unwrap();
    let ctx = egui::Context::default();
    style::configure(&ctx);
    let render = |expected: &[&str]| {
        let mut portfolio = Portfolio::default();
        crate::assert_minimum_ui(&ctx, expected, |ui| {
            style::sidebar(ui, |_| {});
            egui::CentralPanel::no_frame()
                .frame(style::page())
                .show(ui, |ui| {
                    portfolio.show(ui, &store);
                });
        });
    };
    store.change_worth(Change::Base("USD".into())).unwrap();
    let pdf = b"%PDF-statement";
    let endowus = Report {
        kind: ReportKind::Endowus,
        month: "2023-09".into(),
        digest: open_cfo_core::digest(pdf),
        filename: "Monthly.pdf".into(),
        rows: vec![
            open_cfo_core::reports::Balance {
                name: "Income".into(),
                funding: "SRS".into(),
                amount: "200".into(),
                included: true,
            },
            open_cfo_core::reports::Balance {
                name: "Subtotal".into(),
                funding: "Other".into(),
                amount: "200".into(),
                included: false,
            },
        ],
        ..Default::default()
    };
    store.save_report(&endowus, pdf).unwrap();
    render(&[
        "September 2023",
        "Partial total",
        "Not included",
        "Set rate",
        "Income",
        "SRS",
        "SGD 200.00",
    ]);
    store
        .change_worth(Change::Rate {
            currency: "SGD".into(),
            rate: "0.75".into(),
        })
        .unwrap();
    render(&["Total net worth", "= USD 150.00", "Excluded"]);
    let mut cpf = Report::cpf("2023-10");
    for row in &mut cpf.rows {
        row.amount = "100".into();
    }
    store.save_report(&cpf, &[]).unwrap();
    render(&[
        "Edit CPF",
        "USD 375.00",
        "USD 225.00",
        "USD 150.00",
        "Ordinary Account",
        "Special Account",
        "MediSave Account",
        "SGD 100.00",
    ]);
}
