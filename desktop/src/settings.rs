use crate::{brokerages::Brokerages, style};
use eframe::egui::{self, CentralPanel, ComboBox, Label, RichText, ScrollArea, TextEdit, Ui};
use open_cfo_core::{
    Category, Store,
    ai::{self, Change, Mode, Provider, Rule, model_options},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    Models,
    Rules,
    Key,
}

pub struct Settings {
    show_brokerages: bool,
    brokerages: Brokerages,
    tab: Tab,
    saved: ai::Settings,
    draft: ai::Settings,
    save_error: Option<String>,
    mode: Mode,
    key: String,
    key_error: Option<String>,
    confirming: bool,
}

impl Settings {
    pub fn new(mode: Mode, saved: ai::Settings) -> Self {
        Self {
            show_brokerages: false,
            brokerages: Brokerages::default(),
            tab: Tab::Models,
            draft: saved.clone(),
            saved,
            save_error: None,
            mode,
            key: String::new(),
            key_error: None,
            confirming: false,
        }
    }

    fn save(&mut self, store: &Store) {
        match store.save_ai_settings(&self.draft) {
            Ok(saved) => {
                self.draft = saved.clone();
                self.saved = saved;
                self.save_error = None;
            }
            Err(error) => self.save_error = Some(error.to_string()),
        }
    }

    fn clear_key_editor(&mut self) {
        self.key.clear();
        self.confirming = false;
        self.key_error = None;
    }

    fn update(&mut self, store: &Store, change: Change) {
        self.clear_key_editor();
        match store.configure_openai(change) {
            Ok(mode) => self.mode = mode,
            Err(error) => {
                self.mode = store.openai_mode().unwrap_or(Mode::Off);
                self.key_error = Some(error.to_string());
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
                if style::nav(ui, "AI Settings", !self.show_brokerages) {
                    self.brokerages = Brokerages::default();
                    self.show_brokerages = false;
                }
                if style::nav(ui, "Brokerages", self.show_brokerages) {
                    self.clear_key_editor();
                    self.show_brokerages = true;
                }
            });
        });
        if done && self.draft != self.saved {
            done = false;
            self.show_brokerages = false;
            self.clear_key_editor();
            if self.tab == Tab::Key {
                self.tab = Tab::Models;
            }
            self.save_error = Some("Save or discard your AI settings before leaving.".into());
        }
        CentralPanel::no_frame()
            .frame(style::page())
            .show(ui, |ui| {
                if self.show_brokerages {
                    ui.set_max_width(590.0);
                    self.brokerages.show(ui, store);
                } else {
                    ui.set_max_width(ui.available_width().min(690.0));
                    self.ai_settings(ui, store);
                }
            });
        done && !self.brokerages.busy()
    }

    fn ai_settings(&mut self, ui: &mut Ui, store: &Store) {
        let active = self.saved.enabled(self.mode);
        ui.horizontal(|ui| {
            ui.label(RichText::new("AI Settings").size(26.0));
            style::right(ui, |ui| {
                let provider = self.saved.provider.to_string();
                let imports = if active { &provider } else { "Built-in" };
                let chat = if self.saved.chat_model(self.mode).0 == "local" {
                    "Built-in"
                } else {
                    &provider
                };
                ui.strong(format!(
                    "Imports: {imports}   ·   Chat: {chat}   ·   Rules: {}",
                    self.saved.rules.len()
                ));
            });
        });
        if active {
            let m = self.saved.models();
            let summary = format!(
                "Month: {}    /    Extraction: {}    /    Category: {}",
                model_label(&m.month),
                model_label(&m.extraction),
                model_label(&m.category)
            );
            ui.add(Label::new(RichText::new(&summary).weak()).truncate())
                .on_hover_text(summary);
        } else {
            ui.weak("Imports run on this device. No statement data is sent to a model.");
        }
        ui.horizontal(|ui| {
            let mode = match self.mode {
                Mode::Enabled => "Enabled",
                Mode::Paused => "Paused",
                Mode::Off => "Off",
            };
            ui.selectable_value(&mut self.tab, Tab::Models, "Provider & models");
            ui.selectable_value(&mut self.tab, Tab::Rules, "Categorization rules");
            ui.selectable_value(&mut self.tab, Tab::Key, format!("OpenAI key · {mode}"));
        });
        if self.tab == Tab::Key {
            ScrollArea::vertical()
                .id_salt(self.tab)
                .show(ui, |ui| self.key_editor(ui, store));
            return;
        }
        self.clear_key_editor();
        if self.saved == self.draft {
            self.save_error = None;
        }
        let footer = if self.save_error.is_some() {
            110.0
        } else {
            54.0
        };
        ScrollArea::vertical()
            .id_salt(self.tab)
            .max_height(ui.available_height() - footer)
            .show(ui, |ui| {
                style::card().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if self.tab == Tab::Models {
                        self.model_editor(ui);
                    } else {
                        rule_editor(ui, &mut self.draft.rules);
                    }
                });
            });
        if let Some(error) = &self.save_error {
            ui.colored_label(style::ERROR, error);
        }
        let dirty = self.draft != self.saved;
        ui.horizontal(|ui| {
            if dirty {
                ui.colored_label(style::WARNING, "Unsaved changes");
            } else {
                ui.weak("Saved settings apply to new imports and chats.");
            }
            style::right(ui, |ui| {
                let title = if self.draft.enabled(self.mode)
                    || self.draft.chat_model(self.mode).0 != "local"
                {
                    format!("Save & use {}", self.draft.provider)
                } else {
                    "Save settings".into()
                };
                if ui.add_enabled(dirty, style::primary(&title)).clicked() {
                    self.save(store);
                }
                if dirty && ui.button("Discard").clicked() {
                    self.draft = self.saved.clone();
                    self.save_error = None;
                }
            });
        });
    }

    fn model_editor(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            field_label(ui, 180.0, RichText::new("LLM provider").strong());
            ui.selectable_value(&mut self.draft.provider, Provider::OpenAI, "OpenAI");
            ui.selectable_value(&mut self.draft.provider, Provider::Ollama, "Ollama");
        });
        let provider = self.draft.provider;
        let options = model_options(provider);
        let models = match provider {
            Provider::OpenAI => &mut self.draft.openai,
            Provider::Ollama => &mut self.draft.ollama,
        };
        for (task, value, choices) in [
            ("Statement month", &mut models.month, options.month),
            (
                "Transaction extraction",
                &mut models.extraction,
                options.extraction,
            ),
            ("Categorization", &mut models.category, options.category),
            ("Chat", &mut models.chat, options.chat),
        ] {
            ui.horizontal(|ui| {
                field_label(ui, 180.0, task);
                let editable = provider == Provider::Ollama;
                let label = if editable {
                    "Presets"
                } else {
                    model_label(value)
                };
                ComboBox::from_id_salt(task)
                    .width(if editable {
                        150.0
                    } else {
                        ui.available_width()
                    })
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for choice in &choices {
                            ui.selectable_value(value, choice.clone(), model_label(choice));
                        }
                    });
                if editable {
                    ui.add(
                        TextEdit::singleline(value)
                            .desired_width(f32::INFINITY)
                            .hint_text("Installed model name"),
                    );
                }
            });
        }
        ui.separator();
        if provider == Provider::Ollama {
            ui.label("Choose a preset or type the name of a model installed in Ollama (127.0.0.1:11434). No key or cloud models. “local” runs the task without a model.");
        } else if self.mode != Mode::Enabled {
            ui.label("OpenAI stays off until you enable it in the OpenAI key tab.");
        }
        disclosure(ui, provider);
    }

    fn key_editor(&mut self, ui: &mut Ui, store: &Store) {
        let configured = self.mode != Mode::Off;
        let can_enable = self.saved.provider == Provider::OpenAI && self.saved == self.draft;
        style::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("OpenAI API key");
                ui.hyperlink_to("Get a key", "https://platform.openai.com/api-keys");
            });
            disclosure(ui, Provider::OpenAI);
            if !can_enable {
                ui.colored_label(
                    style::WARNING,
                    "Save OpenAI as the provider and finish any pending edits before enabling it.",
                );
            }
            ui.add_enabled_ui(can_enable, |ui| {
                let mut edit = TextEdit::singleline(&mut self.key)
                    .desired_width(f32::INFINITY)
                    .password(true)
                    .hint_text(if configured {
                        "Enter a replacement key"
                    } else {
                        "sk-…"
                    })
                    .show(ui);
                // Don't let the editor's persisted undo history restore a key.
                edit.state.clear_undoer();
                edit.state.store(ui.ctx(), edit.response.id);
            });
            ui.weak("Stored in your system credential manager, not in your ledger.");
            if let Some(error) = &self.key_error {
                ui.colored_label(style::ERROR, error);
            }
            if self.confirming {
                ui.label("Remove the saved key and disable OpenAI?");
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
                        if ui
                            .button(RichText::new("Remove key…").color(style::ERROR))
                            .clicked()
                        {
                            self.confirming = true;
                        }
                        let enabled = self.mode == Mode::Enabled;
                        let button = egui::Button::new(if enabled { "Pause" } else { "Resume" });
                        if ui.add_enabled(enabled || can_enable, button).clicked() {
                            self.update(
                                store,
                                if enabled {
                                    Change::Pause
                                } else {
                                    Change::Resume
                                },
                            );
                        }
                    }
                    style::right(ui, |ui| {
                        let title = if configured {
                            "Replace & enable"
                        } else {
                            "Save & enable"
                        };
                        if ui
                            .add_enabled(
                                can_enable && !self.key.trim().is_empty(),
                                style::primary(title),
                            )
                            .clicked()
                        {
                            let key = std::mem::take(&mut self.key);
                            self.update(store, Change::Save(key));
                        }
                    });
                });
            }
        });
    }
}

fn field_label(ui: &mut Ui, width: f32, label: impl Into<egui::WidgetText>) {
    ui.scope(|ui| {
        ui.set_width(width);
        ui.label(label);
    });
}

fn model_label(value: &str) -> &str {
    if value == "local" {
        "Built-in (no AI)"
    } else {
        value
    }
}

fn disclosure(ui: &mut Ui, provider: Provider) {
    ui.weak(format!("Chat is offline by default. Enabling a chat model sends only the question you type to {provider}, never your ledger or chat history."));
    ui.weak(format!("For enabled import tasks, selecting PDFs can send month clues to {provider}. Next can send masked text and matching rules for checked PDFs. Original PDFs stay on this device."));
    if provider == Provider::OpenAI {
        ui.weak("OpenAI may receive dates, amounts, balances and merchant names. Masking can miss personal details. API charges apply.");
    }
}

fn rule_editor(ui: &mut Ui, rules: &mut Vec<Rule>) {
    ui.label("The first match wins, ignoring case. Rules apply to new imports even offline. AI categorization may send matching rules, so leave out sensitive details.");
    if rules.is_empty() {
        ui.weak("Example: Description contains GRAB → Transport");
    }
    let width = ui.available_width() - 365.0;
    if !rules.is_empty() {
        ui.horizontal(|ui| {
            field_label(
                ui,
                width + 8.0,
                RichText::new("Description contains").strong(),
            );
            ui.strong("Category");
        });
    }
    let count = rules.len();
    let mut move_to = None;
    let mut remove = None;
    for (i, rule) in rules.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut rule.contains)
                        .hint_text("e.g. GRAB")
                        .desired_width(width),
                );
                style::category_picker(ui, &mut rule.category);
                if ui
                    .add_enabled(i > 0, egui::Button::new("↑"))
                    .on_hover_text("Move up")
                    .clicked()
                {
                    move_to = Some((i, i - 1));
                }
                if ui
                    .add_enabled(i + 1 < count, egui::Button::new("↓"))
                    .on_hover_text("Move down")
                    .clicked()
                {
                    move_to = Some((i, i + 1));
                }
                if ui.button("×").on_hover_text("Remove rule").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        rules.remove(i);
    } else if let Some((a, b)) = move_to {
        rules.swap(a, b);
    }
    ui.horizontal(|ui| {
        let add = ui.add_enabled(count < 50, egui::Button::new("+  Add rule"));
        if add.clicked() {
            rules.push(Rule {
                contains: String::new(),
                category: Category::Transport,
            });
            add.scroll_to_me(Some(egui::Align::Center));
        }
        ui.weak(format!("{count} / 50"));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_fit_at_minimum_size() {
        let ctx = egui::Context::default();
        style::configure(&ctx);
        let store = Store::open(":memory:").unwrap();
        for mode in [Mode::Off, Mode::Enabled, Mode::Paused] {
            let mut settings = Settings::new(mode, ai::Settings::default());
            for provider in [Provider::OpenAI, Provider::Ollama] {
                settings.draft.provider = provider;
                crate::assert_minimum_ui(
                    &ctx,
                    &[
                        "AI Settings",
                        "Brokerages",
                        "Statement month",
                        "Transaction extraction",
                        "Categorization",
                        "Chat",
                    ],
                    |ui| {
                        assert!(!settings.show(ui, &store));
                    },
                );
            }
            settings.draft = settings.saved.clone();
            settings.tab = Tab::Key;
            let action = match mode {
                Mode::Off => "Save & enable",
                Mode::Enabled => "Pause",
                Mode::Paused => "Resume",
            };
            crate::assert_minimum_ui(&ctx, &["OpenAI API key", action], |ui| {
                assert!(!settings.show(ui, &store));
            });
            settings.show_brokerages = true;
            crate::assert_minimum_ui(&ctx, &["Connect"], |ui| {
                assert!(!settings.show(ui, &store));
            });
        }
    }

    #[test]
    fn chat_only_does_not_enable_ai_imports() {
        let store = Store::open(":memory:").unwrap();
        let mut settings = Settings::new(Mode::Off, store.ai_settings().unwrap());
        settings.draft.provider = Provider::Ollama;
        let models = &mut settings.draft.ollama;
        assert_eq!(models.chat, "local");
        models.month = "local".into();
        models.extraction = "local".into();
        models.category = "local".into();
        models.chat = "qwen3:4b".into();
        settings.save(&store);
        let saved = store.ai_settings().unwrap();
        assert_eq!(saved.chat_model(Mode::Off), ("ollama", "qwen3:4b"));
        assert!(!saved.enabled(Mode::Off));
        let ctx = egui::Context::default();
        style::configure(&ctx);
        crate::assert_minimum_ui(
            &ctx,
            &[
                "Imports: Built-in   ·   Chat: Ollama   ·   Rules: 0",
                "Chat",
            ],
            |ui| {
                assert!(!settings.show(ui, &store));
            },
        );
    }

    #[test]
    fn long_rule_list_keeps_save_visible_and_failed_save_keeps_active_settings() {
        let store = Store::open(":memory:").unwrap();
        let mut settings = Settings::new(Mode::Off, store.ai_settings().unwrap());
        settings.tab = Tab::Rules;
        settings.draft.provider = Provider::Ollama;
        settings.draft.rules = (0..50)
            .map(|i| Rule {
                contains: format!(" GRAB {i} "),
                category: Category::Transport,
            })
            .collect();
        let ctx = egui::Context::default();
        style::configure(&ctx);
        crate::assert_minimum_ui(
            &ctx,
            &[
                "Description contains",
                "Transport",
                "Save & use Ollama",
                "Discard",
            ],
            |ui| {
                assert!(!settings.show(ui, &store));
            },
        );
        assert_eq!(store.ai_settings().unwrap(), settings.saved);
        settings.save(&store);
        assert!(settings.save_error.is_none());
        assert_eq!(settings.saved.rules[0].contains, "GRAB 0");
        assert_eq!(settings.saved, settings.draft);
        assert_eq!(store.openai_mode().unwrap(), Mode::Off);
        settings.draft.rules[1].contains = "grab 0".into();
        settings.save(&store);
        assert!(settings.save_error.is_some());
        assert_ne!(settings.draft, settings.saved);
        assert_eq!(settings.saved, store.ai_settings().unwrap());
    }
}
