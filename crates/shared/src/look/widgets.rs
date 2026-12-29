//! Compact controls for the control panel. Plain egui, no Bevy.

use egui::{
    Align, Color32, CornerRadius, Layout, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, WidgetText,
};

use super::icons::{self, Icon};
use super::theme::{Look, bold, radius, with_alpha};
use super::Rgb;

/// A card's title: an optional icon, the title, and an optional line under
/// it that says what the card is for.
pub struct Head<'a> {
    pub icon: Option<Icon>,
    pub title: &'a str,
    pub line: Option<&'a str>,
}

/// How long the controls take to react to the mouse, in seconds.
const HOVER_TIME: f32 = 0.12;

/// Width of the label column in rows.
pub fn label_width(l: &Look) -> f32 {
    (l.text_size * 9.4).round()
}

/// A glass card with a title and optional right-aligned header content.
pub fn card<R>(
    ui: &mut Ui,
    l: &Look,
    title: &str,
    header_right: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    card_with(ui, l, Head { icon: None, title, line: None }, header_right, body)
}

/// A glass card with an icon and a line under its title. Under the mouse its
/// shadow deepens, as if it came up a little.
pub fn card_with<R>(
    ui: &mut Ui,
    l: &Look,
    head: Head,
    header_right: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    let contact = ui.painter().add(Shape::Noop);
    let mut prepared = super::theme::card(l).begin(ui);
    let inner = {
        let ui = &mut prepared.content_ui;
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            if let Some(icon) = head.icon {
                let side = (l.text_size * 2.0).round();
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                ui.painter().rect_filled(rect, radius(7.0), with_alpha(l.accent, 0.14));
                icons::paint(ui.painter(), icon, rect.center(), side * 0.55, l.accent);
                ui.add_space(4.0);
            }
            // (The words wrap in what the buttons on the right leave. How
            // wide those are is known from the frame before.)
            let id = ui.id().with(("card-head", head.title));
            let taken = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
            let room = (ui.available_width() - taken).max(l.text_size * 8.0);
            ui.vertical(|ui| {
                ui.set_max_width(room);
                ui.label(RichText::new(head.title).font(bold(l.text_size * 1.15)).color(l.text));
                if let Some(line) = head.line {
                    ui.add(
                        egui::Label::new(RichText::new(line).size(l.text_size * 0.92).color(l.text_dim)).wrap(),
                    );
                }
            });
            let used = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let right = ui.max_rect().right();
                    header_right(ui);
                    right - ui.cursor().right()
                })
                .inner
                .max(0.0);
            let needs = if used > 1.0 { used + 8.0 } else { 0.0 };
            if (needs - taken).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(id, needs));
                ui.ctx().request_repaint();
            }
        });
        ui.add_space(6.0 * l.density);
        body(ui)
    };
    let rect = prepared.content_ui.min_rect().expand(12.0 * l.density);
    let hovered = ui.rect_contains_pointer(rect);
    let lift = ui
        .ctx()
        .animate_bool_with_time(prepared.content_ui.id().with("lift"), hovered, HOVER_TIME * l.motion);
    prepared.frame.shadow = super::theme::card_shadow(l, lift);
    let response = prepared.end(ui);
    let r = radius(l.panel_radius);
    ui.painter().set(contact, super::theme::contact_shadow(l).as_shape(response.rect, r));
    super::theme::paint_rim(ui.painter(), response.rect, l);
    ui.add_space(10.0 * l.density);
    inner
}

/// A page's title and one line saying what the page is for.
pub fn page_head(ui: &mut Ui, l: &Look, title: &str, line: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(title).font(bold(l.text_size * 1.75)).color(l.text));
    ui.add(egui::Label::new(RichText::new(line).color(l.text_dim)).wrap());
    ui.add_space(10.0 * l.density);
}

/// Label on the left, content on the right.
pub fn row<R>(ui: &mut Ui, l: &Look, label: &str, content: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let h = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(
            Vec2::new(label_width(l), h),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(label_width(l));
                ui.label(RichText::new(label).color(l.text_dim));
            },
        );
        // Text beside a control wraps in the room that's left (a row lays
        // things out side by side, where text would otherwise run on and
        // push the card wider than the panel).
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        content(ui)
    })
    .inner
}

/// `row`, with an "i" after its name that explains it.
pub fn row_tip<R>(ui: &mut Ui, l: &Look, label: &str, about: &str, content: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let h = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(Vec2::new(label_width(l), h), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(label_width(l));
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new(label).color(l.text_dim)).on_hover_text(about);
            tip(ui, l, about);
        });
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        content(ui)
    })
    .inner
}

/// `slider_row`, with an "i" after its name that explains it.
#[allow(clippy::too_many_arguments)]
pub fn slider_tip(
    ui: &mut Ui,
    l: &Look,
    label: &str,
    about: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    decimals: usize,
) -> Response {
    row_tip(ui, l, label, about, |ui| slider(ui, l, value, range, suffix, decimals))
}

/// A short line of help, in small text.
pub fn note(ui: &mut Ui, l: &Look, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(l.text_size * 0.9).color(l.text_faint)).wrap());
}

/// Pill-shaped on/off switch.
pub fn toggle(ui: &mut Ui, l: &Look, on: &mut bool) -> Response {
    let h = (l.text_size * 1.45).round();
    let size = Vec2::new(h * 1.75, h);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(response.id, *on);
        let track = lerp_color(l.control_hover, l.accent, t);
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same((h / 2.0) as u8), track);
        let knob_r = h / 2.0 - 2.5;
        let x = egui::lerp(rect.left() + h / 2.0..=rect.right() - h / 2.0, t);
        let knob = egui::pos2(x, rect.center().y);
        painter.circle_filled(
            knob + Vec2::new(0.0, 1.0),
            knob_r,
            with_alpha(Color32::BLACK, 0.18),
        );
        painter.circle_filled(knob, knob_r, Color32::WHITE);
    }
    response
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
        f(a.a(), b.a()),
    )
}

/// A row of options in one pill; the chosen one is a raised tile that slides
/// to the new choice.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    l: &Look,
    value: &mut T,
    options: &[(T, &str)],
) -> Response {
    choices(ui, l, value, options, false)
}

/// Tabs across the whole width: like `segmented`, for the parts of a page.
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, l: &Look, value: &mut T, options: &[(T, &str)]) -> Response {
    let response = choices(ui, l, value, options, true);
    ui.add_space(8.0 * l.density);
    response
}

fn choices<T: PartialEq + Copy>(
    ui: &mut Ui,
    l: &Look,
    value: &mut T,
    options: &[(T, &str)],
    fill_width: bool,
) -> Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let pad = 10.0 * l.density;
    let h = ui.spacing().interact_size.y + if fill_width { 4.0 } else { 0.0 };
    let inset = 3.0;
    let mut widths: Vec<f32> = options
        .iter()
        .map(|(_, text)| {
            ui.fonts_mut(|f| f.layout_no_wrap((*text).to_owned(), font.clone(), l.text).size().x) + pad * 2.0
        })
        .collect();
    if fill_width && !widths.is_empty() {
        // The room shared out evenly, unless a name needs more than its share.
        let room = (ui.available_width() - inset * 2.0).max(0.0);
        let even = room / widths.len() as f32;
        if widths.iter().all(|w| *w <= even) {
            widths.iter_mut().for_each(|w| *w = even);
        } else {
            let sum: f32 = widths.iter().sum();
            if sum < room {
                widths.iter_mut().for_each(|w| *w *= room / sum);
            }
        }
    }
    let total = widths.iter().sum::<f32>() + inset * 2.0;
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(total, h), Sense::hover());
    let outer_r = l.control_radius.min(h / 2.0);
    let inner_r = radius((outer_r - inset).max(0.0));
    ui.painter().rect_filled(rect, radius(outer_r), l.control);

    let mut lefts = Vec::with_capacity(widths.len());
    let mut x = rect.left() + inset;
    for w in &widths {
        lefts.push(x);
        x += w;
    }
    // The raised tile, sliding from the last choice to this one.
    let chosen = options.iter().position(|(o, _)| *o == *value);
    if let Some(at) = chosen {
        // (Remembered by what's in the row, not only by where it is: another
        // page's row in the same place has its own, and maybe more tabs.)
        let names: Vec<&str> = options.iter().map(|(_, text)| *text).collect();
        let last = widths.len() - 1;
        let t = ui.ctx().animate_value_with_time(response.id.with(("at", names)), at as f32, 0.15 * l.motion).clamp(0.0, last as f32);
        let (a, b) = (t.floor() as usize, (t.ceil() as usize).min(last));
        let f = t - t.floor();
        let left = egui::lerp(lefts[a]..=lefts[b], f);
        let width = egui::lerp(widths[a]..=widths[b], f);
        let tile = Rect::from_min_size(egui::pos2(left, rect.top() + inset), Vec2::new(width, h - inset * 2.0));
        let shadow = egui::Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: with_alpha(Color32::BLACK, if l.dark { 0.35 } else { 0.12 }),
        };
        ui.painter().add(shadow.as_shape(tile, inner_r));
        ui.painter().rect_filled(tile, inner_r, l.raised);
    }
    for (((option, text), w), left) in options.iter().zip(&widths).zip(&lefts) {
        let r = Rect::from_min_size(egui::pos2(*left, rect.top() + inset), Vec2::new(*w, h - inset * 2.0));
        let item = ui.interact(r, response.id.with(text), Sense::click());
        let selected = *value == *option;
        if item.clicked() && !selected {
            *value = *option;
            response.mark_changed();
        }
        if !selected && item.hovered() {
            ui.painter().rect_filled(r, inner_r, l.control_hover);
        }
        let color = if selected { l.text } else { l.text_dim };
        let font = if selected { bold(font.size) } else { font.clone() };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *text, font, color);
    }
    response
}

/// A slider that fills the row, with a compact editable value on the right.
pub fn slider(
    ui: &mut Ui,
    l: &Look,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    decimals: usize,
) -> Response {
    let value_w = (l.text_size * 5.6).round();
    let slider_w = (ui.available_width() - value_w - ui.spacing().item_spacing.x).max(40.0);
    ui.spacing_mut().slider_width = slider_w;
    let speed = (range.end() - range.start()) / 300.0;
    let mut response = rail(ui, l, value, range.clone(), slider_w);
    let drag = ui.add_sized(
        Vec2::new(value_w, ui.spacing().interact_size.y),
        egui::DragValue::new(value)
            .range(range)
            .speed(speed)
            .fixed_decimals(decimals)
            .custom_formatter(move |v, _| number(v, decimals))
            .suffix(suffix),
    );
    if drag.changed() {
        response.mark_changed();
    }
    response
}

/// A number to show, with so many decimals. Never "-0": what rounds to
/// nothing is just 0.
pub fn number(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    match text.strip_prefix('-') {
        Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_owned(),
        _ => text,
    }
}

/// One line to type in, as tall as a button, with a faint hint while empty.
pub fn field(ui: &mut Ui, l: &Look, text: &mut String, width: f32, hint: &str) -> Response {
    let h = ui.spacing().interact_size.y;
    let line = ui.fonts_mut(|f| f.row_height(&egui::FontId::proportional(l.text_size)));
    let edit = TextEdit::singleline(text)
        // (With a color of its own: the look's own text color goes over the
        // hint's otherwise, and a hint reads as something typed.)
        .hint_text(RichText::new(hint).color(l.text_faint))
        .margin(egui::Margin::symmetric(10, ((h - line) / 2.0).max(2.0) as i8))
        .desired_width((width - 20.0).max(20.0));
    ui.add(edit)
}

/// One of several to pick from: a ring, filled in for the one in use.
pub fn pick(ui: &mut Ui, l: &Look, on: bool, text: RichText) -> Response {
    let galley = WidgetText::from(text).into_galley(ui, None, (ui.available_width() - 28.0).max(20.0), egui::TextStyle::Body);
    let size = Vec2::new(galley.size().x + 28.0, galley.size().y.max(ui.spacing().interact_size.y * 0.85));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let c = egui::pos2(rect.left() + 9.0, rect.center().y);
    let color = if on { l.accent } else if response.hovered() { l.text } else { l.text_dim };
    painter.circle_stroke(c, 7.5, Stroke::new(1.6_f32, color));
    if on {
        painter.circle_filled(c, 4.0, l.accent);
    }
    let at = egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, l.text);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The slider itself: thin rail, accent fill, solid white knob.
fn rail(
    ui: &mut Ui,
    l: &Look,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
) -> Response {
    let h = ui.spacing().interact_size.y;
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(width, h), Sense::click_and_drag());
    let (min, max) = (*range.start(), *range.end());
    let knob_r = (l.text_size * 0.58).round();
    let left = rect.left() + knob_r;
    let right = (rect.right() - knob_r).max(left + 1.0);
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let t = ((pos.x - left) / (right - left)).clamp(0.0, 1.0);
        let new = min + t * (max - min);
        if new != *value {
            *value = new;
            response.mark_changed();
        }
    }
    if ui.is_rect_visible(rect) {
        let t = if max > min {
            ((*value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let x = egui::lerp(left..=right, t);
        let cy = rect.center().y;
        let painter = ui.painter();
        let track = Rect::from_min_max(egui::pos2(left, cy - 2.0), egui::pos2(right, cy + 2.0));
        painter.rect_filled(track, CornerRadius::same(2), l.control_hover);
        // Ranges that cross zero fill from zero, so the sign reads at a glance.
        let origin = if min < 0.0 && max > 0.0 {
            egui::lerp(left..=right, -min / (max - min))
        } else {
            left
        };
        let fill = Rect::from_min_max(
            egui::pos2(origin.min(x), track.min.y),
            egui::pos2(origin.max(x), track.max.y),
        );
        painter.rect_filled(fill, CornerRadius::same(2), l.accent);
        let active = response.hovered() || response.dragged();
        if active {
            painter.circle_filled(egui::pos2(x, cy), knob_r + 4.0, with_alpha(l.accent, 0.22));
        }
        painter.circle_filled(
            egui::pos2(x, cy + 1.0),
            knob_r,
            with_alpha(Color32::BLACK, 0.25),
        );
        painter.circle_filled(egui::pos2(x, cy), knob_r, Color32::WHITE);
        painter.circle_filled(egui::pos2(x, cy), knob_r * 0.32, l.accent);
    }
    response
}

/// Label + a slider that moves through powers of ten evenly (a size from
/// 0.001× to 100×, say: each step is the same share of the size, so small
/// sizes get as fine a control as large ones), with the value to type in.
pub fn log_slider_row(
    ui: &mut Ui,
    l: &Look,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> Response {
    let (min, max) = (range.start().max(f32::MIN_POSITIVE), range.end().max(f32::MIN_POSITIVE));
    row(ui, l, label, |ui| {
        let value_w = (l.text_size * 5.6).round();
        let slider_w = (ui.available_width() - value_w - ui.spacing().item_spacing.x).max(40.0);
        let mut along = value.clamp(min, max).log10();
        let mut response = rail(ui, l, &mut along, min.log10()..=max.log10(), slider_w);
        if response.changed() {
            // (Kept to three figures, so the number shown stays readable.)
            *value = round_figures(10f32.powf(along), 3).clamp(min, max);
        }
        let shown = *value;
        let drag = ui.add_sized(
            Vec2::new(value_w, ui.spacing().interact_size.y),
            egui::DragValue::new(value)
                .range(min..=max)
                .speed(f64::from(shown) * 0.005)
                .custom_formatter(|v, _| format_figures(v, 3))
                .suffix(suffix),
        );
        if drag.changed() {
            response.mark_changed();
        }
        response
    })
}

/// `v` kept to `figures` significant figures.
pub fn round_figures(v: f32, figures: i32) -> f32 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let scale = 10f32.powi(figures - 1 - v.abs().log10().floor() as i32);
    (v * scale).round() / scale
}

/// `v` written with `figures` significant figures, without trailing zeros.
fn format_figures(v: f64, figures: i32) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("{v}");
    }
    let decimals = (figures - 1 - v.abs().log10().floor() as i32).max(0) as usize;
    let text = format!("{v:.decimals$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text }
}

/// Label + slider row.
pub fn slider_row(
    ui: &mut Ui,
    l: &Look,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    decimals: usize,
) -> Response {
    row(ui, l, label, |ui| {
        slider(ui, l, value, range, suffix, decimals)
    })
}

/// Three compact number fields, for X/Y/Z values.
pub fn vec3_row(
    ui: &mut Ui,
    l: &Look,
    label: &str,
    value: &mut [f32; 3],
    speed: f32,
    suffix: &str,
    decimals: usize,
) -> bool {
    row(ui, l, label, |ui| {
        let gap = ui.spacing().item_spacing.x;
        let w = ((ui.available_width() - gap * 2.0) / 3.0).max(40.0);
        let mut changed = false;
        for (axis, v) in ["X", "Y", "Z"].iter().zip(value.iter_mut()) {
            let r = ui.add_sized(
                Vec2::new(w, ui.spacing().interact_size.y),
                egui::DragValue::new(v)
                    .speed(speed)
                    .fixed_decimals(decimals)
                    .custom_formatter(move |v, _| number(v, decimals))
                    .prefix(format!("{axis}  "))
                    .suffix(suffix),
            );
            changed |= r.changed();
        }
        changed
    })
}

/// Color swatch with picker, hex field, and optional R/G/B sliders.
pub fn color_row(
    ui: &mut Ui,
    l: &Look,
    label: &str,
    color: &mut Rgb,
    hex: &mut String,
    with_sliders: bool,
) -> bool {
    let mut changed = false;
    row(ui, l, label, |ui| {
        let r = egui::color_picker::color_edit_button_srgb(ui, color);
        changed |= r.changed();
        let current = format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]);
        let edit = ui.add(
            TextEdit::singleline(hex)
                .desired_width(l.text_size * 6.0)
                .font(egui::TextStyle::Monospace)
                .hint_text(RichText::new(current.clone()).color(l.text_faint)),
        );
        if edit.changed()
            && let Some(parsed) = parse_hex(hex)
        {
            *color = parsed;
            changed = true;
        }
        if !edit.has_focus() && *hex != current {
            *hex = current;
        }
    });
    if with_sliders {
        for (i, name) in ["Red", "Green", "Blue"].into_iter().enumerate() {
            let mut v = f32::from(color[i]);
            if slider_row(ui, l, name, &mut v, 0.0..=255.0, "", 0).changed() {
                color[i] = v.round().clamp(0.0, 255.0) as u8;
                changed = true;
            }
        }
    }
    changed
}

pub fn parse_hex(text: &str) -> Option<Rgb> {
    let t = text.trim().trim_start_matches('#');
    let expanded: String = match t.len() {
        3 => t.chars().flat_map(|c| [c, c]).collect(),
        6 => t.to_owned(),
        _ => return None,
    };
    let v = u32::from_str_radix(&expanded, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Small round color button, used for presets.
pub fn swatch(ui: &mut Ui, l: &Look, color: Rgb, selected: bool, tip: &str) -> Response {
    let d = (l.text_size * 1.5).round();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(d), Sense::click());
    let c = super::theme::rgb(color);
    let painter = ui.painter();
    painter.circle_filled(rect.center(), d / 2.0 - 1.0, c);
    painter.circle_stroke(rect.center(), d / 2.0 - 1.0, Stroke::new(1.0_f32, l.edge));
    if selected || response.hovered() {
        painter.circle_stroke(
            rect.center(),
            d / 2.0 + 1.5,
            Stroke::new(1.5_f32, if selected { l.text } else { l.text_dim }),
        );
    }
    response.on_hover_text(tip)
}

/// Accent-filled button, for the one main thing to do in a card.
pub fn primary_button(ui: &mut Ui, l: &Look, text: &str) -> Response {
    let lighter = super::theme::over(with_alpha(Color32::WHITE, 0.10), l.accent);
    painted_button(ui, l, RichText::new(text).color(l.on_accent).font(bold(l.text_size)), l.accent, lighter, None)
}

/// Red-tinted button, for removing and deleting.
pub fn danger_button(ui: &mut Ui, l: &Look, text: &str) -> Response {
    painted_button(
        ui,
        l,
        RichText::new(text).color(l.danger).font(bold(l.text_size)),
        with_alpha(l.danger, 0.10),
        with_alpha(l.danger, 0.18),
        Some(with_alpha(l.danger, 0.35)),
    )
}

/// A button whose fill brightens and whose shadow deepens under the mouse.
fn painted_button(
    ui: &mut Ui,
    l: &Look,
    text: RichText,
    fill: Color32,
    hover_fill: Color32,
    edge: Option<Color32>,
) -> Response {
    let behind = ui.painter().add(Shape::Noop);
    let response = ui.add(
        egui::Button::new(text)
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(radius(l.control_radius)),
    );
    let t = ui.ctx().animate_bool_with_time(response.id.with("hover"), response.hovered(), HOVER_TIME * l.motion);
    let pressed = response.is_pointer_button_down_on();
    let r = radius(l.control_radius);
    let lift = if pressed { 0.0 } else { t };
    let shadow = egui::Shadow {
        offset: [0, (1.0 + 3.0 * lift).round() as i8],
        blur: (2.0 + 8.0 * lift).round() as u8,
        spread: 0,
        color: with_alpha(Color32::BLACK, if l.dark { 0.30 + 0.10 * lift } else { 0.10 + 0.06 * lift }),
    };
    let fill = lerp_color(fill, hover_fill, t);
    let mut shapes = vec![shadow.as_shape(response.rect, r).into(), Shape::rect_filled(response.rect, r, fill)];
    if let Some(edge) = edge {
        shapes.push(Shape::rect_stroke(response.rect, r, Stroke::new(1.0_f32, edge), StrokeKind::Inside));
    }
    ui.painter().set(behind, Shape::Vec(shapes));
    response
}

/// A small "i" that shows a longer explanation under the mouse.
pub fn tip(ui: &mut Ui, l: &Look, text: &str) -> Response {
    let d = (l.text_size * 1.25).round();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(d), Sense::hover());
    let color = if response.hovered() { l.accent } else { l.text_faint };
    icons::paint(ui.painter(), Icon::Info, rect.center(), d * 0.95, color);
    response.on_hover_text(text)
}

/// The kind of a `message`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Something to do before it works (amber).
    Warn,
    /// Something went wrong (red).
    Problem,
}

/// A tinted box with one plain sentence and, optionally, a button that fixes
/// it. True when the button was clicked.
pub fn message(ui: &mut Ui, l: &Look, tone: Tone, text: &str, fix: Option<&str>) -> bool {
    let color = match tone {
        Tone::Warn => l.warn,
        Tone::Problem => l.danger,
    };
    let mut clicked = false;
    egui::Frame::NONE
        .fill(with_alpha(color, 0.10))
        .stroke(Stroke::new(1.0_f32, with_alpha(color, 0.35)))
        .corner_radius(radius(l.control_radius))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).color(l.text)).wrap());
            if let Some(fix) = fix {
                ui.add_space(4.0);
                clicked = match tone {
                    Tone::Warn => primary_button(ui, l, fix),
                    Tone::Problem => button(ui, l, fix),
                }
                .clicked();
            }
        });
    ui.add_space(6.0 * l.density);
    clicked
}

/// "More …" settings, folded away until clicked: a title, a short note on
/// what's inside, and the body. The body's result while it's open.
pub fn fold<R>(
    ui: &mut Ui,
    l: &Look,
    id_salt: impl std::hash::Hash,
    title: &str,
    detail: &str,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = ui.make_persistent_id(id_salt);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let h = ui.spacing().interact_size.y + 4.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    if response.clicked() {
        state.toggle(ui);
        state.store(ui.ctx());
    }
    let open = state.openness(ui.ctx());
    let painter = ui.painter();
    let r = radius(l.control_radius);
    painter.rect_filled(rect, r, if response.hovered() { l.control_hover } else { l.control });
    let chevron = rect.left_center() + Vec2::new(16.0, 0.0);
    // The chevron turns from pointing right to pointing down as it opens.
    let size = l.text_size * 0.9;
    let turn = egui::emath::Rot2::from_angle(open * std::f32::consts::FRAC_PI_2);
    let pts = [Vec2::new(-0.3, -0.6), Vec2::new(0.3, 0.0), Vec2::new(-0.3, 0.6)]
        .map(|v| chevron + turn * (v * size / 2.0));
    painter.add(Shape::line(pts.to_vec(), Stroke::new(1.8_f32, l.text_dim)));
    painter.text(
        rect.left_center() + Vec2::new(32.0, 0.0),
        egui::Align2::LEFT_CENTER,
        title,
        bold(l.text_size),
        l.text,
    );
    painter.text(
        rect.right_center() - Vec2::new(12.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        detail,
        egui::FontId::proportional(l.text_size * 0.9),
        l.text_faint,
    );
    let shown = state.show_body_unindented(ui, |ui| {
        ui.add_space(6.0);
        body(ui)
    });
    shown.map(|inner| inner.inner)
}

/// Quiet button.
pub fn button(ui: &mut Ui, l: &Look, text: impl Into<WidgetText>) -> Response {
    ui.add(egui::Button::new(text).corner_radius(radius(l.control_radius)))
}

/// Status chip: a colored dot and a short text.
pub fn chip(ui: &mut Ui, l: &Look, dot: Color32, text: &str) {
    chip_sized(ui, l, dot, text, &[]);
}

/// A chip at least as wide as the widest of `sizes` (sample texts), so a
/// changing number inside it doesn't shift the layout around it.
pub fn chip_sized(ui: &mut Ui, l: &Look, dot: Color32, text: &str, sizes: &[&str]) {
    let font = egui::FontId::proportional(l.text_size * 0.86);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), l.text_dim));
    let text_w = sizes.iter().fold(galley.size().x, |w, sample| {
        let g = ui.fonts_mut(|f| f.layout_no_wrap((*sample).to_owned(), font.clone(), l.text_dim));
        w.max(g.size().x)
    });
    let h = (l.text_size * 1.75).round();
    let dot_r = 3.5;
    let w = (text_w + dot_r * 2.0 + 24.0).ceil();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same((h / 2.0) as u8),
        l.glass_strong,
        Stroke::new(1.0_f32, l.edge),
        StrokeKind::Inside,
    );
    let dot_c = egui::pos2(rect.left() + 10.0 + dot_r, rect.center().y);
    painter.circle_filled(dot_c, dot_r, dot);
    painter.galley(
        egui::pos2(
            dot_c.x + dot_r + 7.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        l.text_dim,
    );
}

/// A list item that can be selected, with a secondary line of text.
pub fn list_item(ui: &mut Ui, l: &Look, title: &str, detail: &str, selected: bool) -> Response {
    list_item_room(ui, l, title, detail, selected, 12.0)
}

/// `list_item` with `room` points kept free on its right for buttons: longer
/// text is cut short with "…" and shown whole under the mouse.
pub fn list_item_room(ui: &mut Ui, l: &Look, title: &str, detail: &str, selected: bool, room: f32) -> Response {
    let h = (l.text_size * 3.0 * l.density.max(0.8)).round();
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let painter = ui.painter();
    let r = radius(l.control_radius);
    if selected {
        painter.rect_filled(rect, r, with_alpha(l.accent, 0.16));
        painter.rect_stroke(
            rect,
            r,
            Stroke::new(1.0_f32, with_alpha(l.accent, 0.55)),
            StrokeKind::Inside,
        );
    } else if response.hovered() {
        painter.rect_filled(rect, r, l.control);
    }
    let x = rect.left() + 12.0;
    let mut cut = false;
    for (text, font, color, down) in [
        (title, bold(l.text_size), l.text, 0.32),
        (detail, egui::FontId::proportional(l.text_size * 0.86), l.text_faint, 0.70),
    ] {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - room - x).max(20.0));
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        cut |= galley.elided;
        ui.painter().galley(egui::pos2(x, rect.top() + h * down - galley.size().y / 2.0), galley, color);
    }
    if cut { response.on_hover_text(format!("{title}\n{detail}")) } else { response }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colors() {
        assert_eq!(parse_hex("#00FF00"), Some([0, 255, 0]));
        assert_eq!(parse_hex("f80"), Some([255, 136, 0]));
        assert_eq!(parse_hex("12345"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;

    #[test]
    fn sizes_are_kept_to_three_figures() {
        assert_eq!(round_figures(0.0123456, 3), 0.0123);
        assert_eq!(round_figures(45.678, 3), 45.7);
        assert_eq!(format_figures(0.0123, 3), "0.0123");
        assert_eq!(format_figures(1.5, 3), "1.5");
        assert_eq!(format_figures(120.0, 3), "120");
        assert_eq!(format_figures(2.0, 3), "2");
    }
}
