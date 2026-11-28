//! Compact controls for the control panel. Plain egui, no Bevy.

use egui::{
    Align, Color32, CornerRadius, Layout, Rect, Response, RichText, Sense, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, WidgetText,
};

use super::theme::{Look, bold, radius, with_alpha};
use super::Rgb;

/// Width of the label column in rows.
pub fn label_width(l: &Look) -> f32 {
    (l.text_size * 8.6).round()
}

/// A glass card with a title and optional right-aligned header content.
pub fn card<R>(
    ui: &mut Ui,
    l: &Look,
    title: &str,
    header_right: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    let inner = super::theme::card(l).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title.to_uppercase())
                    .font(bold(l.text_size * 0.78))
                    .color(l.text_dim),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), header_right);
        });
        ui.add_space(2.0 * l.density);
        body(ui)
    });
    super::theme::paint_rim(ui.painter(), inner.response.rect, l);
    ui.add_space(10.0 * l.density);
    inner.inner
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

/// A row of options in one pill; the chosen one is filled with the accent.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    l: &Look,
    value: &mut T,
    options: &[(T, &str)],
) -> Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let pad = 10.0 * l.density;
    let h = ui.spacing().interact_size.y;
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, text)| {
            ui.fonts_mut(|f| {
                f.layout_no_wrap((*text).to_owned(), font.clone(), l.text)
                    .size()
                    .x
            }) + pad * 2.0
        })
        .collect();
    let inset = 3.0;
    let total = widths.iter().sum::<f32>() + inset * 2.0;
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(total, h), Sense::hover());
    let outer_r = l.control_radius.min(h / 2.0);
    ui.painter().rect_filled(rect, radius(outer_r), l.control);

    let mut x = rect.left() + inset;
    for ((option, text), w) in options.iter().zip(&widths) {
        let r = Rect::from_min_size(
            egui::pos2(x, rect.top() + inset),
            Vec2::new(*w, h - inset * 2.0),
        );
        let id = response.id.with(text);
        let item = ui.interact(r, id, Sense::click());
        let selected = *value == *option;
        if item.clicked() && !selected {
            *value = *option;
            response.mark_changed();
        }
        let inner_r = radius((outer_r - inset).max(0.0));
        let color = if selected {
            ui.painter().rect_filled(r, inner_r, l.accent);
            l.on_accent
        } else {
            if item.hovered() {
                ui.painter().rect_filled(r, inner_r, l.control_hover);
            }
            l.text_dim
        };
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            *text,
            font.clone(),
            color,
        );
        x += w;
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
            .suffix(suffix),
    );
    if drag.changed() {
        response.mark_changed();
    }
    response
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
                .hint_text(current.clone()),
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

/// Accent-filled button.
pub fn primary_button(ui: &mut Ui, l: &Look, text: &str) -> Response {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .color(l.on_accent)
                .font(bold(l.text_size)),
        )
        .fill(l.accent)
        .corner_radius(radius(l.control_radius)),
    )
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
    painter.circle_filled(dot_c, dot_r + 2.5, with_alpha(dot, 0.25));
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
    painter.text(
        egui::pos2(x, rect.top() + h * 0.32),
        egui::Align2::LEFT_CENTER,
        title,
        bold(l.text_size),
        l.text,
    );
    painter.text(
        egui::pos2(x, rect.top() + h * 0.70),
        egui::Align2::LEFT_CENTER,
        detail,
        egui::FontId::proportional(l.text_size * 0.84),
        l.text_faint,
    );
    response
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
