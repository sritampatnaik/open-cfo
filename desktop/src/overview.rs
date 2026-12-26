use crate::dashboard::Row;
use crate::style::{self, ACCENT, INK, MUTED, money, month_label};
use eframe::egui::{
    Align2, Button, CursorIcon, FontId, Label, Rect, RichText, ScrollArea, Sense, Shape, Stroke,
    Ui, Vec2, containers::Sides, pos2, vec2,
};
use open_cfo_core::{Category, MonthSummary};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Default)]
pub enum Link {
    #[default]
    None,
    Month(String),
    Transactions(Option<Category>),
    Statements,
    Edit(usize, usize),
}

type History<'a> = Vec<(&'a str, &'a MonthSummary)>;

// Preserve the set of visible months as the user explores a chart.
pub fn history<'a>(
    summaries: &'a BTreeMap<String, BTreeMap<String, MonthSummary>>,
    selected: &str,
    currency: &str,
) -> History<'a> {
    let mut group = Vec::with_capacity(6);
    for (month, totals) in summaries.iter().rev() {
        if let Some(summary) = totals.get(currency) {
            group.push((month.as_str(), summary));
            if group.len() == 6 {
                if group.iter().any(|(month, _)| *month == selected) {
                    break;
                }
                group.clear();
            }
        }
    }
    group.reverse();
    group
}

pub fn show(
    ui: &mut Ui,
    summary: &MonthSummary,
    rows: &[Row<'_>],
    currency: &str,
    history: &History<'_>,
    bars: &mut bool,
) -> Link {
    let mut link = Link::None;
    ScrollArea::vertical().id_salt("overview").show(ui, |ui| {
        if ui.available_width() >= 808.0 {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.columns(2, |columns| {
                cash_flow(&mut columns[0], summary, currency, history, bars, &mut link);
                spending(&mut columns[1], summary, currency, &mut link);
            });
        } else {
            cash_flow(ui, summary, currency, history, bars, &mut link);
            ui.add_space(8.0);
            spending(ui, summary, currency, &mut link);
        }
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
        } else {
            recent(ui, rows, currency, &mut link);
        }
    });
    link
}

fn cash_flow(
    ui: &mut Ui,
    summary: &MonthSummary,
    currency: &str,
    history: &History<'_>,
    bars: &mut bool,
    link: &mut Link,
) {
    style::card().show(ui, |ui| {
        ui.set_min_size(vec2(ui.available_width(), 268.0));
        ui.horizontal(|ui| {
            ui.heading("Net cash flow")
                .on_hover_text("Cash flow excludes transfers");
            if history.len() > 1 {
                style::right(ui, |ui| {
                    for (value, name) in [(true, "Bars"), (false, "Trend")] {
                        let choice = ui.selectable_value(bars, value, name);
                        if choice.clicked() && choice.interact_pointer_pos().is_some() {
                            choice.surrender_focus();
                        }
                    }
                });
            }
        });
        let net = money(summary.inflow - summary.outflow, currency);
        ui.add(Label::new(RichText::new(&net).size(28.0)).truncate())
            .on_hover_text(net);
        ui.columns(2, |columns| {
            for (column, (title, value)) in columns.iter_mut().zip([
                ("↙  Inflow", summary.inflow),
                ("↗  Outflow", summary.outflow),
            ]) {
                column.weak(title);
                let text = money(value, currency);
                column.add(Label::new(&text).truncate()).on_hover_text(text);
            }
        });
        if !history.is_empty() {
            trend(
                ui,
                history,
                summary,
                currency,
                *bars || history.len() == 1,
                link,
            );
        }
    });
}

fn trend(
    ui: &mut Ui,
    history: &History<'_>,
    current: &MonthSummary,
    currency: &str,
    bars: bool,
    link: &mut Link,
) {
    let (bounds, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
    let width = bounds.width() / history.len() as f32;
    let (low, high) = history.iter().fold((0, 0), |(low, high), (_, m)| {
        if bars {
            (0, high.max(m.inflow).max(m.outflow))
        } else {
            let net = m.inflow - m.outflow;
            (low.min(net), high.max(net))
        }
    });
    let y = |v: i128| {
        bounds.bottom() - 26.0 - 84.0 * ((v - low) as f64 / (high - low).max(1) as f64) as f32
    };
    let mut previous = None;
    let spans_years = history.first().unwrap().0.get(..4) != history.last().unwrap().0.get(..4);
    for (i, &(month, totals)) in history.iter().enumerate() {
        let selected = std::ptr::eq(totals, current);
        let x = bounds.left() + width * (i as f32 + 0.5);
        let net = totals.inflow - totals.outflow;
        let painter = ui.painter();
        if bars {
            for (offset, amount, color) in [
                (-16.0, totals.inflow, ACCENT),
                (2.0, totals.outflow, style::color(Category::Groceries)),
            ] {
                let rect =
                    Rect::from_min_max(pos2(x + offset, y(amount)), pos2(x + offset + 14.0, y(0)));
                painter.rect_filled(
                    rect,
                    3,
                    color.gamma_multiply(if selected { 1.0 } else { 0.6 }),
                );
            }
        } else {
            let point = pos2(x, y(net));
            if let Some(last) = previous {
                painter.line_segment([last, point], Stroke::new(1.7, ACCENT));
            }
            painter.circle_filled(point, if selected { 4.0 } else { 2.0 }, ACCENT);
            previous = Some(point);
        }
        let name = month_label(month);
        let mut short: String = name.chars().take(3).collect();
        if spans_years && let Some(year) = month.get(2..4) {
            short.push_str(&format!(" ’{year}"));
        }
        painter.text(
            pos2(x, bounds.bottom()),
            Align2::CENTER_BOTTOM,
            short,
            FontId::proportional(12.0),
            if selected { INK } else { MUTED },
        );
        let column =
            Rect::from_center_size(pos2(x, bounds.center().y), vec2(width, bounds.height()));
        if ui
            .interact(column, ui.scope_id().with(month), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{name}\nNet {}\nInflow {}\nOutflow {}",
                money(net, currency),
                money(totals.inflow, currency),
                money(totals.outflow, currency)
            ))
            .clicked()
        {
            *link = Link::Month(month.into());
        }
    }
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
fn history_stays_in_one_currency_and_preserves_the_selected_group() {
    let mut index = BTreeMap::new();
    for n in 1..=8 {
        let code = if n == 6 { "USD" } else { "SGD" };
        index.insert(
            format!("2026-{n:02}"),
            BTreeMap::from([(code.into(), MonthSummary::default())]),
        );
    }
    let visible = |m| {
        history(&index, m, "SGD")
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        visible("2026-08"),
        [
            "2026-02", "2026-03", "2026-04", "2026-05", "2026-07", "2026-08"
        ]
    );
    assert_eq!(visible("2026-02"), visible("2026-08"));
    assert_eq!(visible("2026-01"), ["2026-01"]);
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
        ui.set_min_size(vec2(ui.available_width(), 268.0));
        ui.heading("Spending by category");
        ui.add_space(7.0);
        if slices.is_empty() {
            ui.weak("No expenses this month. Transfers don’t count as spending.");
        } else {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.horizontal(|ui| {
                donut(ui, &slices, currency, link);
                ui.vertical(|ui| legend(ui, &slices, currency, link));
            });
        }
    });
}

fn donut(ui: &mut Ui, slices: &[Slice], currency: &str, link: &mut Link) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(152.0), Sense::click());
    let center = rect.center();
    let hover = response
        .hover_pos()
        .map(|p| p - center)
        .filter(|v| (57.0..=71.0).contains(&v.length()))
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
        let stroke = Stroke::new(if selected { 18.0 } else { 14.0 }, color);
        if slices.len() == 1 {
            ui.painter().circle_stroke(center, 64.0, stroke);
        } else {
            let angle = (slice.end - slice.start) * TAU;
            let gap = (angle * 0.05).min(0.016);
            let steps = (angle * 50.0).ceil().max(1.0) as usize;
            let arc = (0..=steps)
                .map(|i| {
                    let t = slice.start * TAU + gap + (angle - 2.0 * gap) * i as f32 / steps as f32;
                    center + Vec2::angled(t - FRAC_PI_2) * 64.0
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
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.spacing_mut().interact_size.y = 27.0;
    ui.spacing_mut().button_padding = vec2(3.0, 3.0);
    for slice in slices {
        let value = money(slice.amount, currency);
        let button = Button::new(format!("     {}", slice.category))
            .right_text(value.trim_start_matches(currency).trim())
            .min_size(vec2(ui.available_width(), 27.0))
            .frame_when_inactive(false)
            .truncate();
        let response = ui.add(button);
        ui.painter().circle_filled(
            response.rect.left_center() + vec2(8.0, 0.0),
            4.0,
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
                        Button::new(RichText::new("View all →").color(ACCENT))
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
                    .right_text(RichText::new(&amount).color(INK))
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
