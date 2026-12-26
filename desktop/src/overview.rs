use crate::dashboard::Row;
use crate::style::{self, FOREST, INK, MUTED, RUST, money};
use eframe::egui::{
    Align2, Button, CursorIcon, FontId, Label, RichText, ScrollArea, Sense, Shape, Stroke,
    TextStyle, Ui, Vec2, containers::Sides, vec2,
};
use open_cfo_core::{Category, MonthSummary};
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Default)]
pub enum Link {
    #[default]
    None,
    Transactions(Option<Category>),
    Statements,
    Edit(usize, usize),
}

pub fn show(ui: &mut Ui, summary: &MonthSummary, rows: &[Row<'_>], currency: &str) -> Link {
    let mut link = Link::None;
    ScrollArea::vertical().id_salt("overview").show(ui, |ui| {
        cash_flow(ui, summary, currency);
        ui.add_space(16.0);
        if rows.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.heading("No transactions this month");
                ui.weak("You can review the statement or add a missing transaction.");
                if ui.button("View statements").clicked() {
                    link = Link::Statements;
                }
            });
        } else if ui.available_width() >= 770.0 {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.columns(2, |columns| {
                spending(&mut columns[0], summary, currency, &mut link);
                recent(&mut columns[1], rows, currency, &mut link);
            });
        } else {
            spending(ui, summary, currency, &mut link);
            ui.add_space(8.0);
            recent(ui, rows, currency, &mut link);
        }
    });
    link
}

fn cash_flow(ui: &mut Ui, summary: &MonthSummary, currency: &str) {
    let net = summary.inflow - summary.outflow;
    let display = FontId::new(36.0, TextStyle::Heading.resolve(ui.style()).family);
    ui.columns(3, |columns| {
        for (column, (title, value, mut font, color)) in columns.iter_mut().zip([
            ("Net cash flow", net, display, INK),
            (
                "↙  Inflow",
                summary.inflow,
                FontId::proportional(26.0),
                FOREST,
            ),
            (
                "↗  Outflow",
                summary.outflow,
                FontId::proportional(26.0),
                RUST,
            ),
        ]) {
            column.label(RichText::new(title).color(color));
            let text = money(value, currency);
            let measured = column
                .painter()
                .layout_no_wrap(text.clone(), font.clone(), color)
                .size()
                .x;
            font.size =
                (font.size * (column.available_width() - 4.0) / measured).clamp(13.0, font.size);
            column
                .add(Label::new(RichText::new(&text).font(font).color(color)).truncate())
                .on_hover_text(text);
        }
    });
    ui.label(
        RichText::new("Cash flow excludes transfers")
            .size(13.0)
            .weak(),
    );
}

struct Slice {
    category: Category,
    amount: i128,
    start: f32,
    end: f32,
}

fn slices(summary: &MonthSummary) -> Vec<Slice> {
    if summary.outflow == 0 {
        return Vec::new();
    }
    let mut items: Vec<_> = summary
        .spending
        .iter()
        .filter(|(_, amount)| **amount > 0)
        .collect();
    items.sort_by_key(|(_, amount)| std::cmp::Reverse(**amount));
    let mut cumulative = 0;
    // Keep money in integer cents, converting only the cumulative arc boundaries.
    let fraction = |cents: i128| (cents as f64 / summary.outflow as f64) as f32;
    items
        .into_iter()
        .map(|(&category, &amount)| {
            let start = fraction(cumulative);
            cumulative += amount;
            Slice {
                category,
                amount,
                start,
                end: fraction(cumulative),
            }
        })
        .collect()
}

#[test]
fn chart_uses_actual_expense_proportions_and_has_no_empty_segments() {
    let mut summary = MonthSummary::default();
    assert!(slices(&summary).is_empty());
    summary.outflow = 400;
    summary.spending.insert(Category::Groceries, 300);
    summary.spending.insert(Category::Dining, 100);
    let chart = slices(&summary);
    assert_eq!(chart.len(), 2);
    assert_eq!(chart[0].category, Category::Groceries);
    assert_eq!((chart[0].start, chart[0].end), (0.0, 0.75));
    assert_eq!((chart[1].start, chart[1].end), (0.75, 1.0));
}

fn spending(ui: &mut Ui, summary: &MonthSummary, currency: &str, link: &mut Link) {
    let slices = slices(summary);
    style::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.heading("Spending by category");
        ui.add_space(7.0);
        if slices.is_empty() {
            ui.weak("No expenses this month. Transfers don’t count as spending.");
        } else if ui.available_width() >= 540.0 {
            ui.horizontal_top(|ui| {
                donut(ui, &slices, currency, link);
                ui.add_space(16.0);
                ui.vertical(|ui| legend(ui, &slices, currency, link));
            });
        } else {
            ui.vertical_centered(|ui| donut(ui, &slices, currency, link));
            ui.add_space(6.0);
            legend(ui, &slices, currency, link);
        }
    });
}

fn donut(ui: &mut Ui, slices: &[Slice], currency: &str, link: &mut Link) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(174.0), Sense::click());
    let center = rect.center();
    let hover = response
        .hover_pos()
        .map(|p| p - center)
        .filter(|v| (58.0..=84.0).contains(&v.length()))
        .map(|v| (v.angle() + FRAC_PI_2).rem_euclid(TAU) / TAU);
    let mut label = if slices.len() == 1 {
        "category"
    } else {
        "categories"
    }
    .to_owned();
    let mut value = slices.len().to_string();
    for slice in slices {
        // A subpixel share can round to zero beside a very large expense.
        // Keep it in the legend, but don't tessellate a degenerate line.
        if slice.start == slice.end {
            continue;
        }
        let selected = hover.is_some_and(|t| (slice.start..slice.end).contains(&t));
        let color = style::color(slice.category);
        let stroke = Stroke::new(if selected { 30.0 } else { 26.0 }, color);
        if slices.len() == 1 {
            ui.painter().circle_stroke(center, 71.0, stroke);
        } else {
            let angle = (slice.end - slice.start) * TAU;
            let gap = (angle * 0.05).min(0.016);
            let steps = (angle * 24.0).ceil().max(1.0) as usize;
            let arc = (0..=steps)
                .map(|i| {
                    let t = slice.start * TAU + gap + (angle - 2.0 * gap) * i as f32 / steps as f32;
                    center + Vec2::angled(t - FRAC_PI_2) * 71.0
                })
                .collect();
            ui.painter().add(Shape::line(arc, stroke));
        }
        if selected {
            label = slice.category.to_string();
            value = format!("{:.1}%", 100.0 * (slice.end - slice.start));
            response
                .clone()
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(money(slice.amount, currency));
            if response.clicked() {
                *link = Link::Transactions(Some(slice.category));
            }
        }
    }
    ui.painter().text(
        center - vec2(0.0, 9.0),
        Align2::CENTER_CENTER,
        value,
        FontId::proportional(26.0),
        INK,
    );
    ui.painter().text(
        center + vec2(0.0, 15.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        MUTED,
    );
}

fn legend(ui: &mut Ui, slices: &[Slice], currency: &str, link: &mut Link) {
    ui.spacing_mut().item_spacing.y = 2.0;
    for slice in slices {
        let value = money(slice.amount, currency);
        let button = Button::new(format!("      {}", slice.category))
            .right_text(&value)
            .min_size(vec2(ui.available_width(), 33.0))
            .frame_when_inactive(false)
            .truncate();
        let response = ui.add(button);
        ui.painter().circle_filled(
            response.rect.left_center() + vec2(13.0, 0.0),
            5.0,
            style::color(slice.category),
        );
        if response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{}  ·  {value}", slice.category))
            .clicked()
        {
            *link = Link::Transactions(Some(slice.category));
        }
    }
}

fn recent(ui: &mut Ui, rows: &[Row<'_>], currency: &str, link: &mut Link) {
    style::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
        Sides::new().show(
            ui,
            |ui| {
                ui.heading("Recent transactions");
            },
            |ui| {
                if ui
                    .add(
                        Button::new(RichText::new("View all →").color(FOREST))
                            .frame_when_inactive(false),
                    )
                    .clicked()
                {
                    *link = Link::Transactions(None);
                }
            },
        );
        for row in rows {
            let entry = row.entry;
            ui.separator();
            ui.scope(|ui| {
                ui.spacing_mut().button_padding = vec2(4.0, 2.0);
                ui.spacing_mut().interact_size.y = 22.0;
                ui.spacing_mut().item_spacing.y = 1.0;
                let amount = money(entry.cents.into(), currency);
                let button = Button::new(RichText::new(&entry.detail).size(15.0))
                    .right_text(RichText::new(&amount).color(if entry.cents > 0 {
                        FOREST
                    } else {
                        INK
                    }))
                    .min_size(vec2(ui.available_width(), 25.0))
                    .frame_when_inactive(false)
                    .truncate();
                if ui
                    .add(button)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(format!(
                        "{} · {amount}\n{} · Edit statement",
                        entry.detail, row.bank
                    ))
                    .clicked()
                {
                    *link = Link::Edit(row.index, row.row);
                }
                ui.horizontal(|ui| {
                    let response = ui.add(
                        Button::new(
                            RichText::new(format!("     {}", entry.category))
                                .size(13.0)
                                .weak(),
                        )
                        .frame_when_inactive(false),
                    );
                    ui.painter().circle_filled(
                        response.rect.left_center() + vec2(8.0, 0.0),
                        4.0,
                        style::color(entry.category),
                    );
                    if response.clicked() {
                        *link = Link::Transactions(Some(entry.category));
                    }
                    ui.add(
                        Label::new(
                            RichText::new(format!("·   {}   ·   {}", entry.date, row.bank))
                                .size(13.0)
                                .weak(),
                        )
                        .truncate(),
                    );
                });
            });
        }
    });
}
