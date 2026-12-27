use eframe::egui::{
    self, Align, Button, Color32, ComboBox, FontId, Frame, Margin, RichText, Sense, Shape, Stroke,
    TextStyle, Ui, Vec2, vec2,
};
use open_cfo_core::{Category, month_bounds};

pub const PAPER: Color32 = Color32::WHITE;
pub const SIDEBAR: Color32 = Color32::from_rgb(251, 252, 253);
pub const INK: Color32 = Color32::from_rgb(30, 30, 42);
pub const ACCENT: Color32 = Color32::from_rgb(79, 97, 227);
pub const MUTED: Color32 = Color32::from_rgb(96, 97, 111);
pub const SELECTION: Color32 = Color32::from_rgb(238, 239, 244);
const LINE: Color32 = Color32::from_rgb(233, 234, 240);
pub const WARNING: Color32 = Color32::from_rgb(153, 88, 22);
pub const ERROR: Color32 = Color32::from_rgb(181, 54, 83);

pub fn configure(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(18.0));
        for text in [TextStyle::Body, TextStyle::Button] {
            style.text_styles.insert(text, FontId::proportional(14.0));
        }
        style.spacing.item_spacing = vec2(10.0, 8.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.scroll.dormant_handle_opacity = 0.18;
        style.spacing.scroll.floating_width = 4.0;
        style.spacing.scroll.active_handle_opacity = 0.42;
        let v = &mut style.visuals;
        v.override_text_color = Some(INK);
        v.weak_text_color = Some(MUTED);
        v.panel_fill = PAPER;
        v.window_fill = PAPER;
        v.extreme_bg_color = Color32::WHITE;
        v.selection.bg_fill = SELECTION;
        v.selection.stroke = Stroke::new(1.5, ACCENT);
        v.hyperlink_color = ACCENT;
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for (widget, fill, border) in [
            (
                &mut w.inactive,
                Color32::WHITE,
                Color32::from_rgb(214, 215, 225),
            ),
            (&mut w.hovered, SIDEBAR, MUTED),
            (&mut w.active, SELECTION, ACCENT),
            (&mut w.open, SELECTION, ACCENT),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, border);
            widget.fg_stroke = Stroke::new(1.5, INK);
            widget.corner_radius = 7.into();
            widget.expansion = 0.0;
        }
    });
}

pub fn page() -> Frame {
    Frame::NONE
        .fill(PAPER)
        .inner_margin(Margin::symmetric(28, 22))
}

pub fn card() -> Frame {
    Frame::NONE
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0, LINE))
        .inner_margin(18)
        .corner_radius(12)
}

pub fn mark(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let axis = Vec2::angled(40_f32.to_radians());
    for width in [0.92, 0.63, 0.29] {
        let orbit = (0..48)
            .map(|i| {
                let (sin, cos) = (i as f32 * std::f32::consts::TAU / 48.0).sin_cos();
                rect.center() + size * 0.5 * (axis * width * cos + axis.rot90() * 0.92 * sin)
            })
            .collect();
        ui.painter()
            .add(Shape::closed_line(orbit, Stroke::new(size * 0.0525, INK)));
    }
}

pub fn caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(12.0)
            .extra_letter_spacing(0.2)
            .color(MUTED),
    );
}

pub fn sidebar(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    egui::Panel::left("sidebar")
        .exact_size(212.0)
        .resizable(false)
        .show_separator_line(true)
        .frame(
            Frame::NONE
                .fill(SIDEBAR)
                .inner_margin(Margin::symmetric(15, 20)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                mark(ui, 25.0);
                ui.label(
                    RichText::new("Open CFO")
                        .size(18.0)
                        .extra_letter_spacing(-0.3)
                        .strong(),
                );
            });
            ui.add_space(17.0);
            ui.spacing_mut().item_spacing.y = 3.0;
            contents(ui);
        });
}

pub fn nav(ui: &mut Ui, title: &str, active: bool) -> bool {
    let button = Button::selectable(active, title)
        .right_text(())
        .corner_radius(8)
        .min_size(vec2(ui.available_width(), 34.0))
        .truncate();
    ui.add(button).on_hover_text(title).clicked()
}

pub fn category_nav(ui: &mut Ui, category: Category, active: bool) -> bool {
    let button = Button::selectable(active, (category_icon(category), category.to_string()))
        .right_text(())
        .corner_radius(8)
        .min_size(vec2(ui.available_width(), 31.0));
    ui.add(button).clicked()
}

pub fn count(ui: &mut Ui, count: usize) {
    Frame::NONE
        .fill(SELECTION)
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(count.to_string()).color(MUTED));
        });
}

pub fn primary(title: &str) -> Button<'_> {
    Button::new(RichText::new(title).color(Color32::WHITE).strong())
        .fill(ACCENT)
        .stroke(Stroke::NONE)
        .min_size(vec2(115.0, 36.0))
        .corner_radius(18)
}

pub fn right(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    ui.with_layout(egui::Layout::right_to_left(Align::Center), contents);
}

pub fn color(category: Category) -> Color32 {
    match category {
        Category::Housing => Color32::from_rgb(82, 102, 235),
        Category::Groceries => Color32::from_rgb(164, 177, 250),
        Category::Shopping => Color32::from_rgb(66, 72, 112),
        Category::Dining => Color32::from_rgb(132, 128, 207),
        Category::Bills => Color32::from_rgb(190, 212, 243),
        Category::Transport => Color32::from_rgb(100, 132, 184),
        Category::Entertainment => Color32::from_rgb(195, 186, 245),
        Category::Subscriptions => Color32::from_rgb(104, 109, 136),
        Category::Health => Color32::from_rgb(144, 140, 165),
        Category::Travel => Color32::from_rgb(115, 137, 252),
        Category::Income | Category::Transfer | Category::Other => MUTED,
    }
}

// Use the same small line drawings on all platforms, including those without
// emoji fonts. A paint atom reserves its own space beside the accessible label.
pub fn category_icon(category: Category) -> egui::Atom<'static> {
    egui::Atom::paint(Vec2::splat(16.0), move |ui, args| {
        let painter = ui.painter();
        let ink = color(category).lerp_to_gamma(INK, 0.32);
        let stroke = Stroke::new(1.5, ink);
        let point = |x: i8, y: i8| args.rect.min + vec2(x as f32, y as f32);
        let path = |points: &[(i8, i8)]| {
            painter.add(Shape::line(
                points.iter().map(|&(x, y)| point(x, y)).collect(),
                stroke,
            ));
        };
        match category {
            Category::Dining => {
                path(&[(2, 1), (2, 6), (7, 6), (7, 1)]);
                path(&[(4, 1), (4, 15)]);
                path(&[(13, 15), (13, 1), (11, 3), (10, 8), (13, 8)]);
            }
            Category::Groceries => {
                path(&[(1, 2), (3, 2), (5, 10), (13, 10), (15, 5), (4, 5)]);
                for x in [6, 12] {
                    painter.circle_filled(point(x, 13), 1.3, ink);
                }
            }
            Category::Shopping => {
                path(&[(3, 5), (13, 5), (14, 14), (2, 14), (3, 5)]);
                path(&[(6, 7), (6, 3), (7, 2), (9, 2), (10, 3), (10, 7)]);
            }
            Category::Transport => {
                path(&[
                    (2, 7),
                    (4, 3),
                    (12, 3),
                    (14, 7),
                    (14, 12),
                    (2, 12),
                    (2, 7),
                    (14, 7),
                ]);
                for x in [4, 12] {
                    painter.circle_filled(point(x, 10), 1.0, ink);
                    path(&[(x, 12), (x, 14)]);
                }
            }
            Category::Travel => {
                path(&[
                    (1, 8),
                    (7, 6),
                    (8, 1),
                    (9, 6),
                    (15, 8),
                    (15, 9),
                    (9, 9),
                    (9, 12),
                    (11, 14),
                    (5, 14),
                    (7, 12),
                    (7, 9),
                    (1, 9),
                    (1, 8),
                ]);
            }
            Category::Housing => {
                path(&[(1, 7), (8, 1), (15, 7)]);
                path(&[
                    (3, 6),
                    (3, 14),
                    (6, 14),
                    (6, 9),
                    (10, 9),
                    (10, 14),
                    (13, 14),
                    (13, 6),
                ]);
            }
            Category::Bills => {
                path(&[
                    (3, 14),
                    (3, 2),
                    (13, 2),
                    (13, 14),
                    (10, 12),
                    (8, 14),
                    (6, 12),
                    (3, 14),
                ]);
                path(&[(6, 5), (10, 5)]);
                path(&[(6, 8), (9, 8)]);
            }
            Category::Subscriptions => {
                path(&[(2, 7), (2, 4), (14, 4), (11, 1)]);
                path(&[(14, 9), (14, 12), (2, 12), (5, 15)]);
            }
            Category::Health => {
                painter.circle_stroke(point(8, 8), 6.5, stroke);
                path(&[(5, 8), (11, 8)]);
                path(&[(8, 5), (8, 11)]);
            }
            Category::Entertainment => {
                painter.circle_stroke(point(8, 8), 6.5, stroke);
                painter.add(Shape::convex_polygon(
                    vec![point(6, 4), point(12, 8), point(6, 12)],
                    ink,
                    Stroke::NONE,
                ));
            }
            Category::Income => {
                path(&[(8, 1), (8, 10)]);
                path(&[(4, 6), (8, 10), (12, 6)]);
                path(&[(2, 10), (2, 14), (14, 14), (14, 10)]);
            }
            Category::Transfer => {
                path(&[(1, 5), (14, 5), (10, 1)]);
                path(&[(15, 11), (2, 11), (6, 15)]);
            }
            Category::Other => {
                for x in [3, 8, 13] {
                    painter.circle_filled(point(x, 8), 1.5, ink);
                }
            }
        }
    })
}

pub fn category_picker(ui: &mut Ui, category: &mut Category) {
    ComboBox::from_id_salt("category")
        .selected_text((category_icon(*category), category.to_string()))
        .width(164.0)
        .show_ui(ui, |ui| {
            for value in Category::ALL {
                ui.selectable_value(category, value, (category_icon(value), value.to_string()));
            }
        });
}

pub fn currency_picker(ui: &mut Ui, currency: &mut String) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt("statement-currency")
        .selected_text(currency.as_str())
        .width(86.0)
        .show_ui(ui, |ui| {
            // Older statements may have a valid code outside the current list.
            let codes = open_cfo_core::currency_options();
            if !codes.contains(&currency.as_str()) {
                let _ = ui.selectable_label(true, currency.as_str());
            }
            for &code in codes {
                if ui.selectable_label(currency == code, code).clicked() && currency != code {
                    *currency = code.into();
                    changed = true;
                }
            }
        });
    changed
}

pub fn category_chip(ui: &mut Ui, category: &mut Category) {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            state.corner_radius = 16.into();
            state.weak_bg_fill = SELECTION;
            state.bg_fill = SELECTION;
        }
        widgets.inactive.bg_stroke = Stroke::NONE;
        category_picker(ui, category);
    });
}

pub fn decimal(cents: i128) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let value = cents.unsigned_abs();
    format!("{sign}{}.{:02}", value / 100, value % 100)
}

pub fn money(cents: i128, currency: &str) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let value = cents.unsigned_abs();
    let mut whole = (value / 100).to_string();
    let len = whole.len();
    for digits in (3..len).step_by(3) {
        whole.insert(len - digits, ',');
    }
    format!("{sign}{currency} {whole}.{:02}", value % 100)
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub fn month_label(month: &str) -> String {
    if let Some((year, number)) = month.split_once('-')
        && let Ok(index @ 1..=12) = number.parse::<usize>()
    {
        return format!("{} {year}", MONTHS[index - 1]);
    }
    month.to_owned()
}

#[derive(Default, Clone, Copy, PartialEq)]
pub struct MonthChoice {
    month: Option<usize>,
    year: Option<u16>,
}

impl MonthChoice {
    pub fn new(value: &str) -> Self {
        if month_bounds(value).is_ok()
            && let Some((year, month)) = value.split_once('-')
        {
            return Self {
                year: year.parse().ok(),
                month: month.parse().ok(),
            };
        }
        Self::default()
    }

    pub fn complete(self) -> bool {
        self.month.is_some() && self.year.is_some()
    }

    pub fn key(self) -> Option<String> {
        Some(format!("{:04}-{:02}", self.year?, self.month?))
    }

    pub fn show(&mut self, ui: &mut Ui) -> bool {
        let previous = *self;
        ComboBox::from_id_salt("month")
            .selected_text(self.month.map_or("Month", |m| MONTHS[m - 1]))
            .width(130.0)
            .show_ui(ui, |ui| {
                for (index, name) in MONTHS.iter().enumerate() {
                    ui.selectable_value(&mut self.month, Some(index + 1), *name);
                }
            });
        let opening = !ComboBox::is_open(ui.ctx(), ui.make_persistent_id("year"));
        ComboBox::from_id_salt("year")
            .selected_text(
                self.year
                    .map_or_else(|| "Year".to_owned(), |y| y.to_string()),
            )
            .width(84.0)
            .show_ui(ui, |ui| {
                // Center an unassigned picker's scroll position near the present,
                // without silently assigning a year to the document.
                let center = self.year.unwrap_or_else(|| {
                    let elapsed = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
                    1970 + (elapsed.as_secs() / 31_556_952) as u16
                });
                for year in (1900..=2199).rev() {
                    let row = ui.selectable_value(&mut self.year, Some(year), year.to_string());
                    if opening && year == center {
                        row.scroll_to_me_animation(
                            Some(Align::Center),
                            egui::style::ScrollAnimation::none(),
                        );
                    }
                }
            });
        *self != previous
    }
}

#[test]
fn category_pickers_show_the_icon_and_full_label_for_every_category() {
    let ctx = egui::Context::default();
    configure(&ctx);
    for mut category in Category::ALL {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.horizontal(|ui| category_picker(ui, &mut category));
        });
        output.textures_delta.clear();
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, Shape::Text(text) if text.galley.text() == category.to_string())
        }), "{category}");
        assert!(
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, Shape::Path(p) if !p.stroke.is_empty())
                    || matches!(&shape.shape, Shape::Circle(_))
            }),
            "Missing icon for {category}"
        );
    }
}

#[test]
fn displayed_amounts_group_thousands_without_changing_editor_values() {
    assert_eq!(money(-99_999_999_999_999, "SGD"), "-SGD 999,999,999,999.99");
    assert_eq!(money(100_001, "USD"), "USD 1,000.01");
    assert_eq!(money(0, "EUR"), "EUR 0.00");
    assert_eq!(decimal(-100_001), "-1000.01");
}
