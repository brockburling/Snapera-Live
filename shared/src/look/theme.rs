//! The control panel's look: "smoked glass".
//!
//! Translucent panels with a hairline edge and a bright top rim sit over a dark
//! (or light) backdrop with soft colored glows, so the glass reads as glass.
//! Every color and size comes from [`ThemeSettings`], so the Style section can
//! change all of it. Plain egui, no Bevy.

use std::sync::Arc;

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, LayerId,
    Margin, Pos2, Rect, Shadow, Stroke, Style, TextStyle, Vec2,
};

use super::{Rgb, ThemeMode, ThemeSettings};

pub const BOLD: &str = "bold";

static MANROPE_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Manrope-Medium.ttf");
static MANROPE_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Manrope-Bold.ttf");

/// Colors and sizes derived from the theme settings, used by the widgets.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub dark: bool,
    pub accent: Color32,
    /// Text or icons drawn on top of the accent color.
    pub on_accent: Color32,
    pub background: Color32,
    pub glass: Color32,
    pub glass_strong: Color32,
    pub edge: Color32,
    pub rim: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub panel_radius: f32,
    pub control_radius: f32,
    pub density: f32,
    pub text_size: f32,
}

pub fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| f32::from(v) / 255.0;
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// Rotates a color's hue, keeping its brightness: used for the second glow.
fn shift_hue(c: Rgb, degrees: f32) -> Rgb {
    let hsva = egui::ecolor::Hsva::from(Color32::from_rgb(c[0], c[1], c[2]));
    let h = (hsva.h + degrees / 360.0).rem_euclid(1.0);
    let out = Color32::from(egui::ecolor::Hsva::new(h, hsva.s, hsva.v, 1.0));
    [out.r(), out.g(), out.b()]
}

pub fn radius(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

pub fn look(theme: &ThemeSettings) -> Look {
    let dark = theme.mode == ThemeMode::Dark;
    let palette = theme.palette();
    let accent = rgb(theme.accent);
    let text = rgb(palette.text);
    let surface = rgb(palette.surface);
    let opacity = theme.glass_opacity.clamp(0.0, 1.0);
    let (glass_alpha, strong_alpha) = if dark {
        (0.02 + opacity * 0.10, 0.05 + opacity * 0.14)
    } else {
        (0.25 + opacity * 0.55, 0.45 + opacity * 0.50)
    };
    Look {
        dark,
        accent,
        on_accent: if luminance(accent) > 0.6 {
            Color32::from_rgb(20, 20, 24)
        } else {
            Color32::WHITE
        },
        background: rgb(palette.background),
        glass: with_alpha(surface, glass_alpha),
        glass_strong: with_alpha(surface, strong_alpha),
        edge: if dark {
            with_alpha(Color32::WHITE, 0.08)
        } else {
            with_alpha(Color32::BLACK, 0.08)
        },
        rim: if dark {
            with_alpha(Color32::WHITE, 0.16)
        } else {
            with_alpha(Color32::WHITE, 0.9)
        },
        text,
        text_dim: with_alpha(text, 0.62),
        text_faint: with_alpha(text, 0.38),
        control: if dark {
            with_alpha(Color32::WHITE, 0.07)
        } else {
            with_alpha(Color32::BLACK, 0.06)
        },
        control_hover: if dark {
            with_alpha(Color32::WHITE, 0.12)
        } else {
            with_alpha(Color32::BLACK, 0.10)
        },
        good: Color32::from_rgb(62, 214, 160),
        warn: Color32::from_rgb(255, 196, 77),
        panel_radius: theme.panel_radius,
        control_radius: theme.control_radius,
        density: theme.density.clamp(0.6, 1.6),
        text_size: theme.text_size.clamp(10.0, 20.0),
    }
}

pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Manrope-Medium".into(),
        Arc::new(FontData::from_static(MANROPE_MEDIUM)),
    );
    fonts.font_data.insert(
        "Manrope-Bold".into(),
        Arc::new(FontData::from_static(MANROPE_BOLD)),
    );
    // Keep egui's own fonts after ours as fallbacks for symbols.
    let fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut regular = vec!["Manrope-Medium".to_owned()];
    regular.extend(fallbacks.iter().cloned());
    let mut bold = vec!["Manrope-Bold".to_owned()];
    bold.extend(fallbacks);
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    ctx.set_fonts(fonts);
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Applies the theme to egui's built-in widgets.
pub fn apply(ctx: &Context, theme: &ThemeSettings) {
    let l = look(theme);
    let mut style = Style::default();
    let size = l.text_size;
    style.text_styles = [
        (TextStyle::Heading, bold(size * 1.35)),
        (TextStyle::Body, FontId::proportional(size)),
        (TextStyle::Button, FontId::proportional(size)),
        (TextStyle::Small, FontId::proportional(size * 0.84)),
        (TextStyle::Monospace, FontId::monospace(size * 0.95)),
    ]
    .into();

    let d = l.density;
    let s = &mut style.spacing;
    s.item_spacing = Vec2::new(8.0 * d, 7.0 * d);
    s.button_padding = Vec2::new(11.0 * d, 4.0 * d);
    s.interact_size = Vec2::new(36.0, (size * 1.9 * d).max(22.0));
    s.slider_rail_height = 4.0;
    s.combo_height = 300.0;
    s.window_margin = Margin::same(10);
    s.menu_margin = Margin::same(6);
    s.icon_width = size * 1.1;
    s.icon_spacing = 6.0;

    let v = &mut style.visuals;
    *v = if l.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let control_r = radius(l.control_radius);
    v.override_text_color = Some(l.text);
    v.weak_text_color = Some(l.text_dim);
    v.hyperlink_color = l.accent;
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = if l.dark {
        Color32::from_rgba_unmultiplied(28, 30, 38, 245)
    } else {
        Color32::from_rgba_unmultiplied(250, 251, 253, 248)
    };
    v.window_stroke = Stroke::new(1.0_f32, l.edge);
    v.window_corner_radius = radius(l.panel_radius);
    v.menu_corner_radius = radius(l.panel_radius.min(12.0));
    v.window_shadow = shadow(l.dark, 24, 0.35);
    v.popup_shadow = shadow(l.dark, 18, 0.3);
    v.extreme_bg_color = l.control;
    v.text_edit_bg_color = Some(l.control);
    v.faint_bg_color = l.control;
    v.code_bg_color = l.control;
    v.selection.bg_fill = with_alpha(l.accent, 0.35);
    v.selection.stroke = Stroke::new(1.0_f32, l.accent);
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.striped = false;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = Color32::TRANSPARENT;
    w.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, l.edge);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, l.text_dim);
    w.noninteractive.corner_radius = control_r;
    for (state, fill) in [
        (&mut w.inactive, l.control),
        (&mut w.hovered, l.control_hover),
        (&mut w.active, with_alpha(l.accent, 0.85)),
        (&mut w.open, l.control_hover),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.corner_radius = control_r;
        state.expansion = 0.0;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0_f32, l.text);
    }
    w.hovered.bg_stroke = Stroke::new(1.0_f32, l.edge);
    w.active.fg_stroke = Stroke::new(1.0_f32, l.on_accent);
    // Slider handle and filled part of the rail use bg_fill of `inactive`
    // through the selection color; keep the handle bright.
    w.inactive.fg_stroke = Stroke::new(1.0_f32, l.text);

    ctx.set_style(style);
}

fn shadow(dark: bool, blur: u8, strength: f32) -> Shadow {
    Shadow {
        offset: [0, 6],
        blur,
        spread: 0,
        color: with_alpha(
            Color32::BLACK,
            if dark { strength } else { strength * 0.35 },
        ),
    }
}

/// A glass card.
pub fn card(l: &Look) -> Frame {
    let pad = (12.0 * l.density).round().clamp(4.0, 30.0) as i8;
    Frame::new()
        .fill(l.glass)
        .stroke(Stroke::new(1.0_f32, l.edge))
        .corner_radius(radius(l.panel_radius))
        .inner_margin(Margin::same(pad))
        .shadow(Shadow {
            offset: [0, 4],
            blur: 18,
            spread: 0,
            color: with_alpha(Color32::BLACK, if l.dark { 0.22 } else { 0.06 }),
        })
}

/// Draws the bright top rim that sells the glass edge.
pub fn paint_rim(painter: &egui::Painter, rect: Rect, l: &Look) {
    let r = l.panel_radius.min(rect.height() / 2.0);
    let y = rect.top() + 0.5;
    let inset = r * 0.9;
    let mut mesh = Mesh::default();
    // A line that fades out toward both ends.
    let left = rect.left() + inset;
    let right = rect.right() - inset;
    if right <= left {
        return;
    }
    let mid = (left + right) / 2.0;
    let points = [
        (left, Color32::TRANSPARENT),
        (mid, l.rim),
        (right, Color32::TRANSPARENT),
    ];
    for (x, color) in points {
        mesh.vertices.push(Vertex {
            pos: Pos2::new(x, y - 0.5),
            uv: WHITE_UV,
            color,
        });
        mesh.vertices.push(Vertex {
            pos: Pos2::new(x, y + 0.5),
            uv: WHITE_UV,
            color,
        });
    }
    for i in 0..2u32 {
        let b = i * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 3, b + 2);
    }
    painter.add(mesh);
}

/// A soft round glow: bright center fading to nothing.
fn glow_mesh(center: Pos2, radius: Vec2, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: WHITE_UV,
        color,
    });
    // Two rings: the color holds a little before fading out.
    let rings = [(0.45, 0.55f32), (1.0, 0.0)];
    let steps = 48u32;
    for (scale, alpha) in rings {
        for i in 0..steps {
            let a = i as f32 / steps as f32 * std::f32::consts::TAU;
            mesh.vertices.push(Vertex {
                pos: center + Vec2::new(a.cos() * radius.x, a.sin() * radius.y) * scale,
                uv: WHITE_UV,
                color: color.gamma_multiply(alpha),
            });
        }
    }
    for i in 0..steps {
        let a = 1 + i;
        let b = 1 + (i + 1) % steps;
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, a + steps, b);
        mesh.add_triangle(b, a + steps, b + steps);
    }
    mesh
}

/// Paints the window backdrop: base color plus colored glows.
pub fn paint_backdrop(ctx: &Context, theme: &ThemeSettings) {
    let l = look(theme);
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(LayerId::background());
    painter.rect_filled(rect, 0.0, l.background);

    let glow = theme.glow.clamp(0.0, 1.0);
    if glow <= 0.0 {
        return;
    }
    let (a1, a2, a3) = if l.dark {
        (0.30, 0.20, 0.10)
    } else {
        (0.30, 0.22, 0.14)
    };
    let second = rgb(shift_hue(theme.accent, 155.0));
    let third = rgb(shift_hue(theme.accent, -50.0));
    let size = rect.size();
    let blobs = [
        (
            rect.left_top() + Vec2::new(size.x * 0.18, size.y * 0.05),
            Vec2::new(size.x * 0.55, size.y * 0.6),
            with_alpha(l.accent, a1 * glow),
        ),
        (
            rect.left_top() + Vec2::new(size.x * 0.95, size.y * 0.9),
            Vec2::new(size.x * 0.6, size.y * 0.7),
            with_alpha(second, a2 * glow),
        ),
        (
            rect.left_top() + Vec2::new(size.x * 0.75, size.y * 0.1),
            Vec2::new(size.x * 0.35, size.y * 0.4),
            with_alpha(third, a3 * glow),
        ),
    ];
    for (center, radius, color) in blobs {
        painter.add(glow_mesh(center, radius, color));
    }
}
