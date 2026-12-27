#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod brokerages;
mod chat;
mod dashboard;
mod import;
mod overview;
mod portfolio;
mod reports;
mod review;
mod settings;
mod style;

use dashboard::{Action, Dashboard};
use eframe::egui::{self, CentralPanel, Frame, Ui};
use import::{MonthQueue, QueueAction};
use open_cfo_core::{Statement, Store};
use review::{Decision, Review};
use std::fs;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([920.0, 540.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Open CFO",
        options,
        Box::new(|cc| {
            style::configure(&cc.egui_ctx);
            Ok(Box::new(App(Workspace::open())))
        }),
    )
}

struct App(open_cfo_core::Result<Workspace>);

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        CentralPanel::no_frame()
            .frame(Frame::NONE.fill(style::PAPER))
            .show(ui, |ui| match &mut self.0 {
                Ok(workspace) => workspace.ui(ui, frame),
                Err(error) => {
                    let message = error.to_string();
                    style::page().show(ui, |ui| {
                        ui.heading("Could not open your local library");
                        ui.label(message);
                        if ui.add(style::primary("Retry")).clicked() {
                            self.0 = Workspace::open();
                        }
                    });
                }
            });
    }
}

struct Workspace {
    store: Store,
    statements: Vec<Statement>,
    dashboard: Dashboard,
    months: Option<MonthQueue>,
    review: Option<Review>,
    settings: Option<settings::Settings>,
    error: Option<String>,
}

impl Workspace {
    fn open() -> open_cfo_core::Result<Self> {
        let store = Store::local()?;
        let statements = store.all()?;
        let mut dashboard = Dashboard::default();
        dashboard.select(&statements);
        Ok(Self {
            store,
            statements,
            dashboard,
            months: None,
            review: None,
            settings: None,
            error: None,
        })
    }

    fn ui(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        if let Some(error) = &self.error {
            let dismissed = ui
                .horizontal(|ui| {
                    let clicked = ui.button("Dismiss").clicked();
                    ui.colored_label(style::ERROR, error);
                    clicked
                })
                .inner;
            if dismissed {
                self.error = None;
            }
        }
        if let Some(settings) = &mut self.settings {
            if settings.show(ui, &self.store) {
                self.settings = None;
                self.dashboard.settings_closed();
            }
            return;
        }
        let result = if let Some(months) = &mut self.months {
            match months.show(ui) {
                QueueAction::Cancel => {
                    self.months = None;
                    Ok(())
                }
                QueueAction::Next => {
                    months
                        .next(&self.statements, ui.ctx().clone())
                        .map(|review| {
                            self.review = Some(review);
                            self.months = None;
                        })
                }
                QueueAction::None => Ok(()),
            }
        } else if let Some(review) = &mut self.review {
            match review.show(ui, &self.statements) {
                Decision::Cancel => {
                    if review.has_saved() {
                        self.dashboard.select(&self.statements);
                    }
                    self.review = None;
                    Ok(())
                }
                Decision::Save => {
                    if let Some(index) = review.save(&self.store, &mut self.statements) {
                        self.dashboard.focus(&self.statements, index);
                        self.review = None;
                    }
                    Ok(())
                }
                Decision::Remove(index) => {
                    self.store.remove(&self.statements[index].id).map(|()| {
                        self.statements.remove(index);
                        self.dashboard.select(&self.statements);
                        self.review = None;
                    })
                }
                Decision::None => Ok(()),
            }
        } else {
            let action = self.dashboard.show(ui, &self.statements, &self.store);
            self.perform(action, frame, ui.ctx())
        };
        if let Err(error) = result {
            self.error = Some(error.to_string());
        }
    }

    fn perform(
        &mut self,
        action: Action,
        frame: &eframe::Frame,
        ctx: &egui::Context,
    ) -> open_cfo_core::Result<()> {
        let dialog = || {
            rfd::FileDialog::new()
                .set_parent(frame)
                .add_filter("PDF", &["pdf"])
        };
        match action {
            Action::ToggleChat => self.dashboard.chat.toggle(&self.store)?,
            Action::ApplyChat(proposal) => {
                let result = self.store.apply_chat(&proposal);
                let applied = result.is_ok();
                self.dashboard.chat.applied(result);
                if applied {
                    self.statements = self.store.all()?;
                    self.dashboard.refresh(&self.statements);
                }
            }
            Action::Settings => {
                self.settings = Some(settings::Settings::new(
                    self.store.openai_mode()?,
                    self.store.ai_settings()?,
                ))
            }
            Action::Import => {
                if let Some(paths) = dialog().set_title("Import bank statements").pick_files()
                    && !paths.is_empty()
                {
                    let settings = self.store.ai_settings()?;
                    let automatic = settings.enabled(self.store.openai_mode()?);
                    self.months = Some(MonthQueue::scan(
                        paths,
                        &self.statements,
                        settings,
                        automatic,
                        ctx.clone(),
                    )?);
                }
            }
            Action::Edit(index, row) => {
                self.review = Some(Review::edit(index, &self.statements[index], row))
            }
            Action::Export(index) => {
                let statement = &self.statements[index];
                if let Some(path) = dialog()
                    .set_title("Save original PDF as…")
                    .set_file_name(&statement.filename)
                    .save_file()
                {
                    fs::write(path, self.store.document(&statement.id)?)?;
                }
            }
            Action::Categorize(index, row, category) => {
                let mut revised = self.statements[index].clone();
                revised.entries[row].category = category;
                self.store.update(&revised)?;
                self.statements[index] = revised;
                self.dashboard.chat.clear();
                self.dashboard.refresh(&self.statements);
            }
            Action::None => {}
        }
        Ok(())
    }
}

#[cfg(test)]
fn assert_minimum_ui(ctx: &egui::Context, labels: &[&str], mut show: impl FnMut(&mut Ui)) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(920.0, 540.0));
    let input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        show(ui);
        assert!(screen.expand(1.0).contains_rect(ui.min_rect()));
    });
    output.textures_delta.clear();
    for label in labels {
        let visible = output.shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == *label),
        );
        assert!(visible, "Missing {label}");
    }
}
