use eframe::egui::{self, Align, Button, Color32, ComboBox, Frame, RichText, Ui, vec2};
use open_cfo_core::Category;

pub const NAVY: Color32 = Color32::from_rgb(53, 64, 99);
pub const BLUE: Color32 = Color32::from_rgb(10, 120, 240);
pub const GREEN: Color32 = Color32::from_rgb(20, 155, 95);
pub const ORANGE: Color32 = Color32::from_rgb(240, 128, 35);
pub const ERROR: Color32 = Color32::from_rgb(170, 45, 35);
pub const LANE: Color32 = Color32::from_rgb(213, 215, 224);
const PAPER: Color32 = Color32::from_rgb(251, 251, 253);

pub fn configure(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = vec2(9.0, 7.0);
        style.spacing.interact_size.y = 24.0;
        style.spacing.button_padding = vec2(9.0, 4.0);
        style.visuals.override_text_color = Some(Color32::from_rgb(32, 35, 46));
        style.visuals.weak_text_color = Some(Color32::from_rgb(85, 91, 108));
        style.visuals.widgets.inactive.weak_bg_fill = PAPER;
        style.visuals.selection.bg_fill = Color32::from_rgb(191, 218, 255);
    });
}

pub fn page() -> Frame {
    Frame::NONE
        .fill(Color32::from_rgb(230, 231, 238))
        .inner_margin(15)
        .corner_radius(14)
}

pub fn card() -> Frame {
    Frame::NONE.fill(PAPER).inner_margin(10).corner_radius(10)
}

pub fn sidebar(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    egui::Panel::left("sidebar")
        .exact_size(214.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::NONE.fill(NAVY).inner_margin(10))
        .show(ui, |ui| {
            *ui.visuals_mut() = egui::Visuals::dark();
            ui.visuals_mut().override_text_color = Some(Color32::WHITE);
            ui.visuals_mut().weak_text_color = Some(Color32::from_rgb(194, 204, 230));
            ui.visuals_mut().selection.bg_fill = Color32::from_rgb(33, 44, 75);
            ui.visuals_mut().extreme_bg_color = Color32::from_rgb(43, 53, 85);
            ui.spacing_mut().item_spacing.y = 3.0;
            contents(ui);
        });
}

pub fn nav(ui: &mut Ui, title: &str, active: bool) -> bool {
    let button = Button::selectable(active, title)
        .right_text(())
        .corner_radius(8)
        .min_size(vec2(ui.available_width(), 28.0))
        .truncate();
    ui.add(button).on_hover_text(title).clicked()
}

pub fn category_nav(ui: &mut Ui, category: Category, active: bool) -> bool {
    let button = Button::selectable(active, format!("      {category}"))
        .right_text(())
        .corner_radius(8)
        .min_size(vec2(ui.available_width(), 28.0));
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
        .fill(Color32::from_rgb(205, 222, 249))
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(count.to_string())
                    .color(Color32::from_rgb(0, 84, 177))
                    .strong(),
            );
        });
}

pub fn primary(title: &str) -> Button<'_> {
    Button::new(RichText::new(title).color(Color32::WHITE).strong())
        .fill(BLUE)
        .corner_radius(14)
}

pub fn right(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    ui.with_layout(egui::Layout::right_to_left(Align::Center), contents);
}

pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

pub fn color(category: Category) -> Color32 {
    match category {
        Category::Shopping => BLUE,
        Category::Income => GREEN,
        Category::Dining => ORANGE,
        Category::Groceries => Color32::from_rgb(68, 166, 64),
        Category::Transport => Color32::from_rgb(34, 148, 180),
        Category::Travel => Color32::from_rgb(101, 84, 195),
        Category::Housing => Color32::from_rgb(147, 101, 74),
        Category::Bills => Color32::from_rgb(219, 85, 82),
        Category::Subscriptions => Color32::from_rgb(185, 87, 178),
        Category::Health => Color32::from_rgb(227, 79, 134),
        Category::Entertainment => Color32::from_rgb(212, 158, 36),
        Category::Transfer | Category::Other => Color32::GRAY,
    }
}

pub fn category_picker(ui: &mut Ui, category: &mut Category) {
    ComboBox::from_id_salt("category")
        .selected_text(category.to_string())
        .width(125.0)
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
    format!("{sign}{currency} {}.{:02}", value / 100, value % 100)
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
