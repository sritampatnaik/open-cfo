use crate::{
    reports::{self, Editor},
    style::{self, money},
};
use eframe::egui::{self, RichText, ScrollArea, TextEdit, Ui};
use open_cfo_core::{
    Store,
    broker::{self, Account, Action, Provider},
    worth::Snapshot,
};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

#[derive(Default)]
pub struct Brokerages {
    snapshot: Option<Snapshot>,
    form: Option<Form>,
    editor: Option<Editor>,
    selected_month: String,
    pending: Option<Pending>,
    error: Option<String>,
}

enum Form {
    Setup { id: &'static str, key: String },
    Disconnect(&'static str),
}

struct Pending {
    status: String,
    login: bool,
    cancelling: bool,
    result: Receiver<Result<Snapshot, String>>,
}

impl Brokerages {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    fn start(&mut self, ctx: egui::Context, name: &str, action: Action) {
        let status = match &action {
            Action::Connect { .. } => format!("Connecting to {name}…"),
            Action::Refresh { .. } => format!("Refreshing {name}…"),
            Action::Disconnect { .. } => format!("Disconnecting {name}…"),
            Action::Include { .. } => "Updating Net Worth…".into(),
        };
        let login = matches!(action, Action::Connect { .. });
        self.error = None;
        let (tx, result) = mpsc::channel();
        match thread::Builder::new()
            .name("brokerage".into())
            .spawn(move || {
                let snapshot = Store::local()
                    .and_then(|store| store.broker(action))
                    .map_err(|error| error.to_string());
                let _ = tx.send(snapshot);
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.pending = Some(Pending {
                    status,
                    login,
                    cancelling: false,
                    result,
                });
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        match pending.result.try_recv() {
            Ok(Ok(snapshot)) => {
                self.snapshot = Some(snapshot);
                self.form = None;
            }
            Ok(Err(error)) => self.error = Some(error),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.error = Some("Brokerage request stopped.".into())
            }
        }
        self.pending = None;
    }

    pub fn show(&mut self, ui: &mut Ui, store: &Store) {
        if let (Some(editor), Some(data)) = (&mut self.editor, &mut self.snapshot) {
            if editor.show(ui, store, data) {
                self.editor = None;
            }
            return;
        }
        ui.label(RichText::new("Brokerages").size(26.0));
        ui.label("Connect read-only accounts or add monthly statements to Net Worth.");
        ui.add_space(8.0);
        if let Some(pending) = &mut self.pending {
            style::card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.strong(&pending.status);
                });
                if pending.login && !pending.cancelling {
                    ui.weak(
                        "Finish signing in with your broker in the browser within two minutes.",
                    );
                    if ui.button("Cancel login").clicked() {
                        pending.cancelling = true;
                        pending.status = "Cancelling login…".into();
                    }
                }
                // A click can arrive before the worker starts listening for the callback.
                if pending.login && pending.cancelling && broker::cancel() {
                    pending.login = false;
                }
            });
            return;
        }
        if self.snapshot.is_none() && self.error.is_none() {
            match store.worth() {
                Ok(snapshot) => self.snapshot = Some(snapshot),
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        let mut request = None;
        ScrollArea::vertical().id_salt("brokerages").show(ui, |ui| {
            if let Some(error) = &self.error {
                ui.colored_label(style::ERROR, error);
                if ui
                    .button(if self.snapshot.is_none() {
                        "Retry"
                    } else {
                        "Dismiss"
                    })
                    .clicked()
                {
                    self.error = None;
                    ui.ctx().request_repaint();
                }
            }
            let Some(data) = &self.snapshot else { return };
            for provider in &data.providers {
                let account = data.brokers.iter().find(|a| a.provider == provider.id);
                ui.push_id(provider.id, |ui| {
                    style::card().show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if let Some(action) = card(
                            ui,
                            provider,
                            account,
                            !data.items.is_empty(),
                            &mut self.form,
                        ) {
                            request = Some((provider.name, action));
                        }
                    });
                });
            }
            if self.form.is_none() {
                style::card().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    match reports::endowus_card(ui, store, &data.reports, &mut self.selected_month)
                    {
                        Ok(editor) => self.editor = editor,
                        Err(error) => self.error = Some(error.to_string()),
                    }
                });
            }
        });
        if let Some((name, action)) = request {
            self.start(ui.ctx().clone(), name, action);
        }
    }
}

fn card(
    ui: &mut Ui,
    provider: &Provider,
    account: Option<&Account>,
    manual: bool,
    form: &mut Option<Form>,
) -> Option<Action> {
    ui.horizontal(|ui| {
        reports::logo(ui, provider.id, provider.name);
        ui.weak(if account.is_some() {
            "Connected"
        } else {
            "Not connected"
        });
        if matches!(form, Some(Form::Setup { id, .. }) if *id == provider.id) {
            style::right(ui, |ui| {
                if ui.button("Cancel").clicked() {
                    *form = None;
                }
            });
        }
    });
    match form {
        Some(Form::Setup { id, key }) if *id == provider.id => {
            return setup(ui, provider, key, account.is_some());
        }
        Some(Form::Disconnect(id)) if *id == provider.id => {
            ui.label(format!(
                "Disconnect {}? This removes the local snapshot and saved credentials. It does not revoke access at the broker.",
                provider.name
            ));
            return ui
                .horizontal(|ui| {
                    if ui.button("Keep connected").clicked() {
                        *form = None;
                    }
                    ui.button(RichText::new("Confirm disconnect").color(style::ERROR))
                        .clicked()
                        .then(|| Action::Disconnect {
                            provider: provider.id.into(),
                        })
                })
                .inner;
        }
        _ => {}
    }
    let mut action = None;
    let mut connect = false;
    if let Some(account) = account {
        ui.strong(format!(
            "{} · All accounts",
            money(account.total.into(), &account.currency)
        ));
        style::caption(ui, &format!("Last refreshed {}", account.updated));
        let mut included = account.included;
        if ui.checkbox(&mut included, "Include in Net Worth").changed() {
            action = Some(Action::Include {
                provider: provider.id.into(),
                included,
            });
        }
        if manual {
            ui.colored_label(style::WARNING, "Check your manual holdings before including this balance to avoid counting the same assets twice.");
        }
        if account.included && account.value.is_none() {
            ui.colored_label(
                style::WARNING,
                format!(
                    "Set the {} rate in Net Worth to count this balance.",
                    account.currency
                ),
            );
        }
        ui.horizontal(|ui| {
            if ui.add(style::primary("Refresh")).clicked() {
                action = Some(Action::Refresh {
                    provider: provider.id.into(),
                });
            }
            connect = ui.button("Reconnect").clicked();
            if ui
                .button(RichText::new("Disconnect…").color(style::ERROR))
                .clicked()
            {
                *form = Some(Form::Disconnect(provider.id));
            }
        });
    } else {
        ui.weak("Sync the broker’s combined balance across all accounts, plus a breakdown of cash and positions.");
        if manual {
            ui.weak("You have manual holdings, so this balance starts excluded from Net Worth.");
        }
        connect = ui.add(style::primary("Connect")).clicked();
    }
    if connect {
        *form = Some(Form::Setup {
            id: provider.id,
            key: String::new(),
        });
    }
    action
}

fn setup(ui: &mut Ui, provider: &Provider, key: &mut String, reconnecting: bool) -> Option<Action> {
    ui.spacing_mut().item_spacing.y = 6.0;
    for (index, step) in provider.steps.iter().enumerate() {
        ui.horizontal_top(|ui| {
            style::count(ui, index + 1);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let title = RichText::new(step.title).strong();
                if let Some(url) = step.url {
                    ui.hyperlink_to(title, url);
                } else {
                    ui.label(title);
                }
                ui.weak(RichText::new(step.detail).size(13.0));
            });
        });
    }
    ui.horizontal(|ui| {
        ui.add_space(30.0);
        ui.monospace(provider.redirect);
        let copied_until = ui.make_persistent_id("redirect-copied");
        let now = ui.input(|input| input.time);
        let copied = ui.data(|data| data.get_temp::<f64>(copied_until).is_some_and(|t| t > now));
        if ui
            .button(if copied { "Copied" } else { "Copy URL" })
            .clicked()
        {
            ui.ctx().copy_text(provider.redirect.into());
            ui.data_mut(|data| data.insert_temp(copied_until, now + 2.0));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(2));
        }
    });
    ui.hyperlink_to(
        format!("Full {} setup instructions", provider.name),
        provider.guide_url,
    );
    ui.separator();
    ui.strong("App Key");
    ui.weak("Enter only the App Key. Never enter a secret or your brokerage password here.");
    let mut edit = TextEdit::singleline(key)
        .password(true)
        .desired_width(f32::INFINITY)
        .hint_text(if reconnecting {
            "Leave blank to reuse your saved App Key"
        } else {
            "App Key"
        })
        .show(ui);
    edit.state.clear_undoer();
    edit.state.store(ui.ctx(), edit.response.id);
    ui.add_enabled(
        reconnecting || !key.trim().is_empty(),
        style::primary("Continue in browser"),
    )
    .clicked()
    .then(|| Action::Connect {
        provider: provider.id.into(),
        app_key: std::mem::take(key).trim().into(),
    })
}

#[cfg(test)]
pub fn sample_snapshot(store: &Store) -> Snapshot {
    let mut data = store.worth().unwrap();
    data.base = "USD".into();
    data.brokers.push(Account {
        provider: "saxo".into(),
        currency: "EUR".into(),
        total: 123456,
        updated: "2026-08-10 12:00 UTC".into(),
        included: false,
        value: None,
        cash: vec![broker::Cash {
            currency: "GBP".into(),
            amount: 1500,
        }],
        positions: vec![broker::Holding {
            name: "Long security name ".repeat(30),
            quantity: "0.125".into(),
            currency: "JPY".into(),
            profit: Some(-4500),
        }],
    });
    data
}

#[test]
fn setup_login_and_connected_cards_fit_at_minimum_size() {
    let store = Store::open(":memory:").unwrap();
    let ctx = egui::Context::default();
    style::configure(&ctx);
    let render = |page: &mut Brokerages, expected: &[&str]| {
        crate::assert_minimum_ui(&ctx, expected, |ui| {
            style::sidebar(ui, |_| {});
            egui::CentralPanel::no_frame()
                .frame(style::page())
                .show(ui, |ui| {
                    ui.set_max_width(590.0);
                    page.show(ui, &store);
                });
        });
    };
    let mut page = Brokerages {
        form: Some(Form::Setup {
            id: "saxo",
            key: String::new(),
        }),
        ..Default::default()
    };
    render(
        &mut page,
        &[
            "Create a Saxo developer account",
            "Request a read-only LIVE app",
            "Choose Authorization Code Grant (PKCE)",
            "Full Saxo setup instructions",
            "http://127.0.0.1/opencfo/callback",
            "App Key",
            "Continue in browser",
        ],
    );
    let (tx, result) = mpsc::channel();
    page.pending = Some(Pending {
        status: "Connecting…".into(),
        login: true,
        cancelling: false,
        result,
    });
    page.poll();
    assert!(page.busy());
    render(&mut page, &["Cancel login"]);
    let mut snapshot = sample_snapshot(&store);
    let mut demo = snapshot.providers[0].clone();
    demo.id = "demo";
    demo.name = "Example brokerage";
    snapshot.providers.push(demo);
    tx.send(Ok(snapshot)).unwrap();
    page.poll();
    assert!(!page.busy());
    render(
        &mut page,
        &[
            "Refresh",
            "Reconnect",
            "Disconnect…",
            "Include in Net Worth",
        ],
    );
    page.form = Some(Form::Disconnect("saxo"));
    render(
        &mut page,
        &[
            "Keep connected",
            "Confirm disconnect",
            "Example brokerage",
            "Connect",
        ],
    );
    let mut page = Brokerages::default();
    render(
        &mut page,
        &[
            "Connect",
            "Monthly statements",
            "Upload PDF",
            "Find your statements",
        ],
    );
    for id in ["saxo", "endowus"] {
        let key = egui::Id::unique(("broker-logo", id));
        let texture = ctx
            .data(|data| data.get_temp::<egui::TextureHandle>(key))
            .unwrap();
        let [width, height] = texture.resolution();
        assert!(width >= 2 * height, "{id} should be a wide wordmark");
    }
    let reports = &mut page.snapshot.as_mut().unwrap().reports;
    reports.months = vec!["2023-09".into(), "2023-07".into()];
    reports.status = "September 2023 uploaded".into();
    reports.missing = vec!["2023-08".into()];
    reports.endowus = Some(open_cfo_core::reports::Report {
        month: "2023-09".into(),
        total: 12_345,
        value: Some(12_345),
        ..Default::default()
    });
    render(
        &mut page,
        &[
            "SGD 123.45",
            "History",
            "September 2023",
            "View",
            "Remove…",
            "Missing months (1)",
            "August 2023",
        ],
    );
    assert_eq!(page.selected_month, "2023-09");
}
