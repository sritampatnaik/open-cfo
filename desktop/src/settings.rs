use crate::{brokerages::Brokerages, style};
use eframe::egui::{CentralPanel, RichText, TextEdit, Ui};
use open_cfo_core::{
    Store,
    ai::{Change, Mode},
};

pub struct Settings {
    show_brokerages: bool,
    brokerages: Brokerages,
    mode: Mode,
    key: String,
    error: Option<String>,
    confirming: bool,
}

impl Settings {
    pub fn new(mode: Mode) -> Self {
        Self {
            show_brokerages: false,
            brokerages: Brokerages::default(),
            mode,
            key: String::new(),
            error: None,
            confirming: false,
        }
    }

    fn update(&mut self, store: &Store, change: Change) {
        self.confirming = false;
        match store.configure_openai(change) {
            Ok(mode) => {
                self.mode = mode;
                self.key.clear();
                self.error = None;
            }
            Err(error) => {
                self.mode = store.openai_mode().unwrap_or(Mode::Off);
                self.error = Some(error.to_string());
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, store: &Store) -> bool {
        self.brokerages.poll();
        let mut done = false;
        style::sidebar(ui, |ui| {
            ui.add_enabled_ui(!self.brokerages.busy(), |ui| {
                done = style::nav(ui, "←   Back to workspace", false);
                ui.add_space(18.0);
                style::caption(ui, "Settings");
                if style::nav(ui, "OpenAI imports", !self.show_brokerages) {
                    self.brokerages = Brokerages::default();
                    self.show_brokerages = false;
                }
                if style::nav(ui, "Brokerages", self.show_brokerages) {
                    self.key.clear();
                    self.confirming = false;
                    self.show_brokerages = true;
                }
            });
        });
        CentralPanel::no_frame().frame(style::page()).show(ui, |ui| {
            ui.set_max_width(590.0);
            if self.show_brokerages {
                self.brokerages.show(ui, store);
                return;
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("OpenAI imports").size(26.0));
                ui.weak(match self.mode {
                    Mode::Enabled => "Automatic",
                    Mode::Paused => "Paused",
                    Mode::Off => "Off",
                });
            });
            ui.add_space(8.0);
            ui.label("When enabled, selecting PDFs sends only month clues to OpenAI. After you choose Next, the app sends masked text from checked PDFs to OpenAI to extract and categorize transactions.");
            ui.add_space(8.0);
            style::card().show(ui, |ui| {
                let configured = self.mode != Mode::Off;
                ui.horizontal(|ui| {
                    ui.strong("OpenAI API key");
                    ui.hyperlink_to("Get a key", "https://platform.openai.com/api-keys");
                });
                let mut edit = TextEdit::singleline(&mut self.key)
                    .desired_width(f32::INFINITY)
                    .password(true)
                    .hint_text(if configured { "Enter a replacement key" } else { "sk-…" })
                    .show(ui);
                // Don't let the editor's persisted undo history restore a key.
                edit.state.clear_undoer();
                edit.state.store(ui.ctx(), edit.response.id);
                ui.weak("Stored in your system credential manager, not in your ledger.");
                if let Some(error) = &self.error {
                    ui.colored_label(style::ERROR, error);
                }
                if self.confirming {
                    ui.label("Remove the saved key and switch to offline imports?");
                    ui.horizontal(|ui| {
                        if ui.button("Keep key").clicked() {
                            self.confirming = false;
                        }
                        if ui.button("Confirm removal").clicked() {
                            self.update(store, Change::Remove);
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        if configured {
                            if ui.button(RichText::new("Remove key…").color(style::ERROR)).clicked() {
                                self.confirming = true;
                            }
                            let enabled = self.mode == Mode::Enabled;
                            if ui.button(if enabled { "Pause" } else { "Resume" }).clicked() {
                                self.update(store, if enabled { Change::Pause } else { Change::Resume });
                            }
                        }
                        style::right(ui, |ui| {
                            let title = if configured { "Replace & enable" } else { "Save & enable" };
                            if ui.add_enabled(!self.key.trim().is_empty(), style::primary(title)).clicked() {
                                let key = std::mem::take(&mut self.key);
                                self.update(store, Change::Save(key));
                            }
                        });
                    });
                }
            });
            ui.add_space(8.0);
            ui.weak("OpenAI may receive dates, amounts, balances and merchant names. Masking can miss personal details. API charges apply. Original PDFs stay on this device.");
        });
        done && !self.brokerages.busy()
    }
}

#[test]
fn settings_fit_at_minimum_size() {
    use eframe::egui;
    let ctx = egui::Context::default();
    style::configure(&ctx);
    let store = Store::open(":memory:").unwrap();
    for mode in [Mode::Off, Mode::Enabled, Mode::Paused] {
        let mut settings = Settings::new(mode);
        for expected in ["OpenAI API key", "Connect"] {
            crate::assert_minimum_ui(&ctx, &["Brokerages", expected], |ui| {
                assert!(!settings.show(ui, &store));
            });
            settings.show_brokerages = true;
        }
    }
}
