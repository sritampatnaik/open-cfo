use crate::{
    import::{Batch, filename, read_pdf},
    style::{self, MonthChoice, money, month_label},
};
use eframe::egui::{self, ComboBox, Label, RichText, ScrollArea, TextEdit, Ui};
use open_cfo_core::{
    Error, Result, Store, parse_cents,
    reports::{self, Balance, Kind, Report, Reports},
    worth::Snapshot,
};

const ENDOWUS_HELP: &str = "https://help.endowus.com/hc/en-sg/articles/50801165492761-Where-can-I-see-my-monthly-statements-SG";
const CPF_HELP: &str = "https://www.cpf.gov.sg/member/ds/statements";

pub fn logo(ui: &mut Ui, id: &str, name: &str) {
    let key = egui::Id::unique(("broker-logo", id));
    let texture = ui.data(|data| data.get_temp::<egui::TextureHandle>(key));
    let texture = if let Some(texture) = texture {
        texture
    } else {
        let Some(image) = reports::logo(id).and_then(|bytes| image::load_from_memory(bytes).ok())
        else {
            ui.heading(name);
            return;
        };
        let rgba = image.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
        let texture = ui
            .ctx()
            .load_texture(id, image, egui::TextureOptions::LINEAR);
        ui.data_mut(|data| data.insert_temp(key, texture.clone()));
        texture
    };
    let size = texture.resolution_vec2();
    let scale = (94.0 / size.x).min(34.0 / size.y);
    ui.add(egui::Image::new((texture.id(), size * scale)).alt_text(name));
}

pub fn endowus_card(
    ui: &mut Ui,
    store: &Store,
    data: &Reports,
    selected: &mut String,
) -> Result<Option<Editor>> {
    let mut editor = None;
    ui.spacing_mut().item_spacing.y = 5.0;
    ui.horizontal(|ui| {
        logo(ui, "endowus", "Endowus");
        ui.weak("Monthly statements");
        style::right(ui, |ui| {
            if ui.add(style::primary("Upload PDF")).clicked() {
                let mut draft = Editor::new(Report {
                    kind: Kind::Endowus,
                    ..Default::default()
                });
                if draft.pick(ui.ctx()) {
                    editor = Some(draft);
                }
            }
        });
    });
    ui.weak("Only the latest month counts toward Net Worth. PDFs stay on this device.");
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to("Find your statements", ENDOWUS_HELP);
        ui.label(&data.status);
    });
    if let Some(latest) = &data.endowus {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("Latest · {}", month_label(&latest.month)));
            ui.strong(money(latest.total.into(), "SGD"));
            if latest.value.is_none() {
                ui.colored_label(style::WARNING, "Set the SGD rate in Net Worth.");
            }
        });
        if !data.months.contains(selected) {
            selected.clone_from(&latest.month);
        }
        ui.horizontal(|ui| -> Result<()> {
            ui.label("History");
            style::count(ui, data.months.len());
            ComboBox::from_id_salt("endowus-history")
                .width(160.0)
                .selected_text(month_label(selected))
                .show_ui(ui, |ui| {
                    for month in &data.months {
                        ui.selectable_value(selected, month.clone(), month_label(month));
                    }
                });
            let view = ui.button("View").clicked();
            let remove = ui
                .button(RichText::new("Remove…").color(style::ERROR))
                .clicked();
            if view || remove {
                let mut draft = Editor::new(store.report(Kind::Endowus, selected)?);
                if remove {
                    draft.confirm = Some(Confirmation::Remove(selected.clone()));
                }
                editor = Some(draft);
            }
            Ok(())
        })
        .inner?;
        if !data.missing.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    style::WARNING,
                    format!("Missing months ({})", data.missing.len()),
                );
                for month in &data.missing {
                    ui.weak(month_label(month));
                }
            });
        }
    }
    Ok(editor)
}

enum Confirmation {
    Replace(String),
    Remove(String),
}

pub struct Editor {
    report: Report,
    month: MonthChoice,
    // A new upload owns the exact bytes reviewed. Existing PDFs stay in the
    // store until the user saves an edit or explicitly exports a copy.
    pdf: Vec<u8>,
    reader: Option<Batch<(Report, Vec<u8>)>>,
    confirm: Option<Confirmation>,
    error: Option<String>,
}

impl Editor {
    fn new(report: Report) -> Self {
        Self {
            month: MonthChoice::new(&report.month),
            report,
            pdf: Vec::new(),
            reader: None,
            confirm: None,
            error: None,
        }
    }

    pub fn cpf(data: &Reports) -> Self {
        Self::new(
            data.cpf
                .clone()
                .unwrap_or_else(|| Report::cpf(&data.current)),
        )
    }

    fn pick(&mut self, ctx: &egui::Context) -> bool {
        let kind = self.report.kind;
        let title = match kind {
            Kind::Endowus => "Choose an Endowus monthly statement",
            Kind::Cpf => "Choose a CPF statement",
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .add_filter("PDF", &["pdf"])
            .pick_file()
        else {
            return false;
        };
        self.error = None;
        // This path never uses the bank-statement preview or OpenAI extractor.
        match Batch::start(vec![path], &[], ctx.clone(), move |path, _, _| {
            let pdf = read_pdf(&path)?;
            let report = reports::parse_pdf(kind, &pdf, &filename(&path))?;
            Ok((report, pdf))
        }) {
            Ok(reader) => self.reader = Some(reader),
            Err(error) => self.error = Some(error.to_string()),
        }
        true
    }

    fn poll(&mut self) {
        if let Some((_, result)) = self.reader.as_mut().and_then(Batch::poll) {
            self.reader = None;
            match result {
                Ok((report, pdf)) => {
                    *self = Self::new(report);
                    self.pdf = pdf;
                }
                Err(error) => self.error = Some(error.to_string()),
            }
        }
    }

    fn saved_month<'a>(&'a self, data: &'a Reports) -> Option<&'a str> {
        match self.report.kind {
            Kind::Cpf => data.cpf.as_ref().map(|report| report.month.as_str()),
            Kind::Endowus if self.pdf.is_empty() && !self.report.digest.is_empty() => {
                Some(&self.report.month)
            }
            Kind::Endowus => None,
        }
    }

    fn save(&mut self, store: &Store, data: &Reports) -> Result<Option<Snapshot>> {
        let month = self
            .month
            .key()
            .ok_or(Error::Invalid("Choose a month and year."))?;
        let replaces = match self.report.kind {
            Kind::Endowus => data.months.iter().find(|saved| **saved == month),
            Kind::Cpf => data.cpf.as_ref().map(|cpf| &cpf.month),
        };
        if let Some(old) = replaces
            && !matches!(&self.confirm, Some(Confirmation::Replace(target)) if target == old)
        {
            self.confirm = Some(Confirmation::Replace(old.clone()));
            return Ok(None);
        }
        let mut report = self.report.clone();
        report.month = month;
        let stored;
        let pdf = if self.pdf.is_empty() && !report.digest.is_empty() {
            stored = store.report_pdf(report.kind, &self.report.month)?;
            &stored
        } else {
            &self.pdf
        };
        store.save_report(&report, pdf).map(Some)
    }

    fn export(&self, store: &Store) -> Result<()> {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save original PDF as…")
            .add_filter("PDF", &["pdf"])
            .set_file_name(&self.report.filename)
            .save_file()
        {
            std::fs::write(
                path,
                store.report_pdf(self.report.kind, &self.report.month)?,
            )?;
        }
        Ok(())
    }

    // The caller owns its worth snapshot; replace it only after a successful write.
    pub fn show(&mut self, ui: &mut Ui, store: &Store, data: &mut Snapshot) -> bool {
        self.poll();
        let cpf = self.report.kind == Kind::Cpf;
        let existing = self.saved_month(&data.reports).is_some();
        let mut close = false;
        ui.horizontal(|ui| {
            let title = if cpf {
                if existing { "Edit CPF" } else { "Add CPF" }
            } else {
                logo(ui, "endowus", "Endowus");
                "Review statement"
            };
            ui.label(RichText::new(title).size(26.0));
            style::right(ui, |ui| close = ui.button("Cancel").clicked());
        });
        ui.separator();
        if close {
            return true;
        }
        if let Some(error) = &self.error {
            ui.colored_label(style::ERROR, error);
        }
        if self.reader.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Reading PDF on this device…");
            });
            return false;
        }
        if !cpf && self.report.digest.is_empty() {
            if ui.button("Choose another PDF").clicked() {
                self.pick(ui.ctx());
            }
            return false;
        }
        let result = if self.confirm.is_some() {
            self.confirmation(ui, store, &data.reports)
        } else {
            let height = (ui.available_height() - 58.0).max(80.0);
            ScrollArea::vertical()
                .id_salt(("report-editor", cpf, &self.report.digest))
                .max_height(height)
                .show(ui, |ui| {
                    style::card().show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        self.form(ui, store, existing);
                    });
                });
            ui.add_space(6.0);
            let save = ui
                .horizontal(|ui| {
                    if let Some(month) = self.saved_month(&data.reports)
                        && ui
                            .button(RichText::new("Remove…").color(style::ERROR))
                            .clicked()
                    {
                        self.confirm = Some(Confirmation::Remove(month.to_owned()));
                    }
                    if let Some(total) = included_total(&self.report.rows) {
                        ui.strong(format!("Included · {}", money(total, "SGD")));
                    }
                    let mut save = false;
                    style::right(ui, |ui| {
                        let ready = self.reader.is_none()
                            && self.month.complete()
                            && !self.report.rows.is_empty();
                        save = ui
                            .add_enabled(
                                ready,
                                style::primary(if cpf { "Save CPF" } else { "Save statement" }),
                            )
                            .clicked();
                    });
                    save
                })
                .inner;
            if !save {
                return false;
            }
            self.save(store, &data.reports)
        };
        match result {
            Ok(Some(snapshot)) => {
                *data = snapshot;
                return true;
            }
            Ok(None) => self.error = None,
            Err(error) => {
                self.confirm = None;
                self.error = Some(error.to_string());
            }
        }
        false
    }

    fn confirmation(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        data: &Reports,
    ) -> Result<Option<Snapshot>> {
        let source = if self.report.kind == Kind::Cpf {
            "CPF"
        } else {
            "Endowus"
        };
        let (month, verb, button) = match &self.confirm {
            Some(Confirmation::Remove(month)) => (month, "Remove", "Confirm removal"),
            Some(Confirmation::Replace(month)) => (month, "Replace", "Confirm replacement"),
            None => return Ok(None),
        };
        ui.heading(format!(
            "{verb} {source} balances for {}?",
            month_label(month)
        ));
        if matches!(self.confirm, Some(Confirmation::Remove(_))) {
            ui.weak("This removes the saved balances and any attached PDF from your library.");
        } else if let Some(new) = self.month.key() {
            ui.weak(format!("The {} balances and their PDF, if attached, will take the place of the saved report.", month_label(&new)));
        }
        let (back, confirmed) = ui
            .horizontal(|ui| {
                let back = ui.button("Go back").clicked();
                (
                    back,
                    ui.button(RichText::new(button).color(style::ERROR))
                        .clicked(),
                )
            })
            .inner;
        if back {
            self.confirm = None;
        } else if confirmed {
            return match &self.confirm {
                Some(Confirmation::Remove(month)) => {
                    store.remove_report(self.report.kind, month).map(Some)
                }
                _ => self.save(store, data),
            };
        }
        Ok(None)
    }

    fn form(&mut self, ui: &mut Ui, store: &Store, existing: bool) {
        let cpf = self.report.kind == Kind::Cpf;
        if cpf {
            ui.label("Enter only uninvested CPF balances. Exclude money already invested through Endowus or counted in other holdings.");
            ui.horizontal(|ui| {
                if ui.button("Autofill from PDF").clicked() {
                    self.pick(ui.ctx());
                }
                ui.weak("Optional · processed locally");
                ui.hyperlink_to("Get CPF statements", CPF_HELP);
            });
        } else {
            ui.label("Include each balance once. Exclude subtotals and investments already counted in manual holdings or CPF.");
        }
        if !self.report.filename.is_empty() {
            ui.add(Label::new(&self.report.filename).truncate())
                .on_hover_text(&self.report.filename);
            if cpf || self.pdf.is_empty() {
                ui.horizontal(|ui| {
                    if self.pdf.is_empty()
                        && ui.button("Save PDF as…").clicked()
                        && let Err(error) = self.export(store)
                    {
                        self.error = Some(error.to_string());
                    }
                    if cpf && ui.button("Detach PDF").clicked() {
                        self.report.digest.clear();
                        self.report.filename.clear();
                        self.pdf = Vec::new();
                    }
                });
            }
        }
        if !self.report.warning.is_empty() {
            ui.colored_label(style::WARNING, &self.report.warning);
        }
        ui.horizontal(|ui| {
            ui.weak(if cpf { "As of" } else { "Statement month" });
            if cpf || !existing {
                self.month.show(ui);
            } else {
                ui.strong(month_label(&self.report.month));
            }
        });
        ui.separator();
        if cpf {
            style::caption(ui, "Account balances · SGD · Enter 0 for empty accounts");
            for row in &mut self.report.rows {
                ui.horizontal(|ui| {
                    ui.label(&row.name);
                    style::right(ui, |ui| {
                        amount(ui, row);
                    });
                });
            }
        } else {
            endowus_rows(ui, &mut self.report.rows);
        }
    }
}

fn included_total(rows: &[Balance]) -> Option<i128> {
    rows.iter()
        .filter(|row| row.included)
        .map(|row| parse_cents(&row.amount).filter(|c| *c >= 0).map(i128::from))
        .sum()
}

fn amount(ui: &mut Ui, row: &mut Balance) {
    ui.add(
        TextEdit::singleline(&mut row.amount)
            .hint_text("0.00")
            .desired_width(120.0),
    );
}

fn endowus_rows(ui: &mut Ui, rows: &mut Vec<Balance>) {
    let mut added = None;
    ui.horizontal(|ui| {
        style::caption(ui, "Portfolio · Funding · Balance (SGD)");
        style::right(ui, |ui| {
            if ui
                .add_enabled(rows.len() < 500, egui::Button::new("+ Add balance"))
                .clicked()
            {
                added = Some(rows.len());
                rows.push(Balance {
                    funding: "Cash".into(),
                    included: true,
                    ..Default::default()
                });
            }
        });
    });
    let mut remove = None;
    for (index, row) in rows.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Checkbox::without_text(&mut row.included))
                    .on_hover_text("Include in Net Worth");
                let name = ui.add(
                    TextEdit::singleline(&mut row.name)
                        .hint_text("Portfolio name")
                        .desired_width(ui.available_width() - 345.0),
                );
                if added == Some(index) {
                    name.request_focus();
                    name.scroll_to_me(None);
                }
                ComboBox::from_id_salt("funding")
                    .width(88.0)
                    .selected_text(&row.funding)
                    .show_ui(ui, |ui| {
                        for funding in ["Cash", "CPF", "SRS", "Other"] {
                            ui.selectable_value(&mut row.funding, funding.to_owned(), funding);
                        }
                    });
                amount(ui, row);
                if ui.button("Remove").clicked() {
                    remove = Some(index);
                }
            });
        });
    }
    if let Some(index) = remove {
        rows.remove(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upload(month: &str, pdf: &[u8]) -> Editor {
        let mut draft = Editor::new(Report {
            kind: Kind::Endowus,
            filename: "Monthly statement.pdf".into(),
            digest: open_cfo_core::digest(pdf),
            month: month.into(),
            rows: vec![Balance {
                name: "Retirement".into(),
                funding: "CPF".into(),
                amount: "1200.25".into(),
                included: true,
            }],
            ..Default::default()
        });
        draft.pdf = pdf.to_owned();
        draft
    }

    fn render(editor: &mut Editor, store: &Store, data: &mut Snapshot, labels: &[&str]) {
        let ctx = egui::Context::default();
        style::configure(&ctx);
        crate::assert_minimum_ui(&ctx, labels, |ui| {
            style::sidebar(ui, |_| {});
            egui::CentralPanel::no_frame()
                .frame(style::page())
                .show(ui, |ui| {
                    ui.set_max_width(590.0);
                    assert!(!editor.show(ui, store, data));
                });
        });
    }

    #[test]
    fn endowus_review_keeps_actions_visible_and_confirms_the_edited_month() {
        let store = Store::open(":memory:").unwrap();
        let mut saved = upload("2023-09", b"%PDF-original");
        let mut data = saved.save(&store, &Reports::default()).unwrap().unwrap();
        let mut draft = upload("2023-08", b"%PDF-new");
        draft.month = MonthChoice::new("2023-09");
        draft.report.filename = "Long filename ".repeat(60);
        draft.report.rows[0].included = false;
        let mut row = draft.report.rows[0].clone();
        row.name = "Portfolio ".repeat(14);
        row.included = true;
        draft.report.rows.extend(vec![row; 40]);
        render(
            &mut draft,
            &store,
            &mut data,
            &[
                "September",
                "2023",
                "+ Add balance",
                "Remove",
                "Included · SGD 48,010.00",
                "Save statement",
                "Cancel",
            ],
        );
        assert!(draft.save(&store, &data.reports).unwrap().is_none());
        assert_eq!(
            store.report_pdf(Kind::Endowus, "2023-09").unwrap(),
            b"%PDF-original"
        );
        render(
            &mut draft,
            &store,
            &mut data,
            &["Confirm replacement", "Go back"],
        );
        data = draft.save(&store, &data.reports).unwrap().unwrap();
        assert_eq!(data.reports.months, ["2023-09"]);
        assert_eq!(data.reports.endowus.as_ref().unwrap().total, 4_801_000);
        assert_eq!(
            store.report_pdf(Kind::Endowus, "2023-09").unwrap(),
            b"%PDF-new"
        );

        let mut view = Editor::new(store.report(Kind::Endowus, "2023-09").unwrap());
        render(&mut view, &store, &mut data, &["Save PDF as…", "Remove…"]);
        view.confirm = Some(Confirmation::Remove("2023-09".into()));
        render(
            &mut view,
            &store,
            &mut data,
            &["Confirm removal", "Go back"],
        );
        assert!(store.report(Kind::Endowus, "2023-09").is_ok());
    }

    #[test]
    fn cpf_defaults_to_current_month_and_retains_the_saved_pdf_when_redated() {
        let store = Store::open(":memory:").unwrap();
        let mut data = store.worth().unwrap();
        let mut draft = Editor::cpf(&data.reports);
        assert_eq!(draft.month.key().as_ref(), Some(&data.reports.current));
        render(
            &mut draft,
            &store,
            &mut data,
            &[
                "Add CPF",
                "Autofill from PDF",
                "Ordinary Account",
                "Special Account",
                "MediSave Account",
                "Save CPF",
                "Cancel",
            ],
        );
        for row in &mut draft.report.rows {
            row.amount = "100".into();
        }
        data = draft.save(&store, &data.reports).unwrap().unwrap();
        assert_eq!(data.reports.cpf.as_ref().unwrap().total, 30_000);
        draft.pdf = b"%PDF-cpf".to_vec();
        draft.report.digest = open_cfo_core::digest(&draft.pdf);
        draft.report.filename = "Balances.pdf".into();
        assert!(draft.save(&store, &data.reports).unwrap().is_none());
        data = draft.save(&store, &data.reports).unwrap().unwrap();
        let mut edit = Editor::cpf(&data.reports);
        edit.month = MonthChoice::new("2023-12");
        edit.report.rows[0].amount = "200".into();
        render(
            &mut edit,
            &store,
            &mut data,
            &["Edit CPF", "Remove…", "Detach PDF", "Save CPF"],
        );
        assert!(edit.save(&store, &data.reports).unwrap().is_none());
        data = edit.save(&store, &data.reports).unwrap().unwrap();
        assert_eq!(data.reports.cpf.unwrap().total, 40_000);
        assert_eq!(store.report_pdf(Kind::Cpf, "2023-12").unwrap(), b"%PDF-cpf");
    }
}
