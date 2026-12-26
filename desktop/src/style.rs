use eframe::egui::{
    self, Align, Button, Color32, ComboBox, FontFamily, FontId, Frame, Margin, RichText, Sense,
    Shape, Stroke, TextStyle, Ui, Vec2, vec2,
};
use open_cfo_core::Category;

pub const PAPER: Color32 = Color32::from_rgb(251, 250, 247);
const SAGE: Color32 = Color32::from_rgb(239, 241, 235);
pub const INK: Color32 = Color32::from_rgb(25, 47, 40);
pub const FOREST: Color32 = Color32::from_rgb(21, 86, 68);
pub const MUTED: Color32 = Color32::from_rgb(89, 105, 96);
pub const MINT: Color32 = Color32::from_rgb(217, 230, 219);
pub const LINE: Color32 = Color32::from_rgb(223, 228, 221);
pub const RUST: Color32 = Color32::from_rgb(158, 79, 45);
pub const ERROR: Color32 = Color32::from_rgb(170, 45, 35);

// Prefer a local book face for titles. Keep egui's glyph fallbacks and work
// unchanged on minimal Linux installations without these fonts.
fn heading_family(ctx: &egui::Context) -> FontFamily {
    let paths = [
        #[cfg(target_os = "windows")]
        r"C:\Windows\Fonts\georgia.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSerif-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        "/usr/share/fonts/dejavu-serif-fonts/DejaVuSerif.ttf",
        "/System/Library/Fonts/Supplemental/Georgia.ttf",
    ];
    let Some(bytes) = paths.iter().find_map(|path| std::fs::read(path).ok()) else {
        return FontFamily::Proportional;
    };
    let mut fonts = egui::FontDefinitions::default();
    let family = FontFamily::Name("Editorial".into());
    let mut faces = fonts.families[&FontFamily::Proportional].clone();
    fonts
        .font_data
        .insert("Book".into(), egui::FontData::from_owned(bytes).into());
    faces.insert(0, "Book".into());
    fonts.families.insert(family.clone(), faces);
    ctx.set_fonts(fonts);
    family
}

pub fn configure(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    let heading = heading_family(ctx);
    ctx.global_style_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::new(23.0, heading.clone()));
        for text in [TextStyle::Body, TextStyle::Button] {
            style.text_styles.insert(text, FontId::proportional(14.0));
        }
        style.spacing.item_spacing = vec2(10.0, 8.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.button_padding = vec2(10.0, 5.0);
        let v = &mut style.visuals;
        v.override_text_color = Some(INK);
        v.weak_text_color = Some(MUTED);
        v.panel_fill = PAPER;
        v.window_fill = PAPER;
        v.extreme_bg_color = Color32::WHITE;
        v.selection.bg_fill = MINT;
        v.selection.stroke = Stroke::new(1.5, FOREST);
        v.hyperlink_color = FOREST;
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for (widget, fill, border) in [
            (
                &mut w.inactive,
                Color32::WHITE,
                Color32::from_rgb(205, 213, 204),
            ),
            (&mut w.hovered, SAGE, MUTED),
            (&mut w.active, MINT, FOREST),
            (&mut w.open, MINT, FOREST),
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
        .corner_radius(15)
}

pub fn sun(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    for i in 0..12 {
        let dir = Vec2::angled(i as f32 * std::f32::consts::TAU / 12.0);
        let ray = |r: f32, w: f32| rect.center() + size * (dir * r + dir.rot90() * w);
        ui.painter().add(Shape::convex_polygon(
            vec![
                ray(0.23, -0.041),
                ray(0.49, -0.078),
                ray(0.49, 0.078),
                ray(0.23, 0.041),
            ],
            FOREST,
            Stroke::NONE,
        ));
    }
}

pub fn caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.0)
            .extra_letter_spacing(1.3)
            .color(MUTED),
    );
}

pub fn sidebar(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    egui::Panel::left("sidebar")
        .exact_size(212.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(SAGE)
                .inner_margin(Margin::symmetric(15, 20)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                sun(ui, 32.0);
                ui.label(
                    RichText::new("Open CFO")
                        .size(21.0)
                        .extra_letter_spacing(-0.5)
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
    let button = Button::selectable(active, format!("      {category}"))
        .right_text(())
        .corner_radius(8)
        .min_size(vec2(ui.available_width(), 31.0));
    let response = ui.add(button);
    ui.painter().circle_filled(
        response.rect.left_center() + vec2(13.0, 0.0),
        4.0,
        color(category),
    );
    response.clicked()
}

pub fn count(ui: &mut Ui, count: usize) {
    Frame::NONE
        .fill(MINT)
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(count.to_string()).color(FOREST).strong());
        });
}

pub fn primary(title: &str) -> Button<'_> {
    Button::new(RichText::new(title).color(Color32::WHITE).strong())
        .fill(FOREST)
        .stroke(Stroke::NONE)
        .min_size(vec2(115.0, 36.0))
        .corner_radius(9)
}

pub fn right(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    ui.with_layout(egui::Layout::right_to_left(Align::Center), contents);
}

pub fn color(category: Category) -> Color32 {
    match category {
        Category::Shopping => Color32::from_rgb(169, 155, 207),
        Category::Income => FOREST,
        Category::Dining => Color32::from_rgb(222, 133, 93),
        Category::Groceries => Color32::from_rgb(128, 182, 157),
        Category::Transport => Color32::from_rgb(114, 154, 194),
        Category::Travel => Color32::from_rgb(88, 106, 162),
        Category::Housing => Color32::from_rgb(36, 107, 92),
        Category::Bills => Color32::from_rgb(216, 167, 77),
        Category::Subscriptions => Color32::from_rgb(131, 92, 143),
        Category::Health => Color32::from_rgb(207, 128, 149),
        Category::Entertainment => Color32::from_rgb(176, 186, 96),
        Category::Transfer => Color32::from_rgb(66, 142, 158),
        Category::Other => Color32::from_rgb(133, 147, 142),
    }
}

pub fn category_picker(ui: &mut Ui, category: &mut Category) {
    ComboBox::from_id_salt("category")
        .selected_text(category.to_string())
        .width(142.0)
        .show_ui(ui, |ui| {
            for value in Category::ALL {
                ui.selectable_value(category, value, value.to_string());
            }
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

pub fn month_label(month: &str) -> String {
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
    if let Some((year, number)) = month.split_once('-')
        && let Ok(index @ 1..=12) = number.parse::<usize>()
    {
        return format!("{} {year}", MONTHS[index - 1]);
    }
    month.to_owned()
}

#[test]
fn displayed_amounts_group_thousands_without_changing_editor_values() {
    assert_eq!(money(-99_999_999_999_999, "SGD"), "-SGD 999,999,999,999.99");
    assert_eq!(money(100_001, "USD"), "USD 1,000.01");
    assert_eq!(money(0, "EUR"), "EUR 0.00");
    assert_eq!(decimal(-100_001), "-1000.01");
}
