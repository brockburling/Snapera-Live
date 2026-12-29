//! Small line icons for menus and card titles, drawn with egui's painter (no
//! image files), so they take the theme's colors and stay sharp at any size.

use std::f32::consts::PI;

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    Avatar,
    Scene,
    Find,
    Face,
    Cutouts,
    Output,
    Triggers,
    Settings,
    Webcam,
    Voice,
    Hands,
    Phone,
    Eye,
    Light,
    Camera,
    Lock,
    Check,
    Info,
    Chevron,
}

impl Icon {
    pub const ALL: [Icon; 20] = [
        Icon::Home,
        Icon::Avatar,
        Icon::Scene,
        Icon::Find,
        Icon::Face,
        Icon::Cutouts,
        Icon::Output,
        Icon::Triggers,
        Icon::Settings,
        Icon::Webcam,
        Icon::Voice,
        Icon::Hands,
        Icon::Phone,
        Icon::Eye,
        Icon::Light,
        Icon::Camera,
        Icon::Lock,
        Icon::Check,
        Icon::Info,
        Icon::Chevron,
    ];
}

fn arc(center: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = 16;
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            center + vec2(a.cos() * r, a.sin() * r)
        })
        .collect()
}

/// Draws `icon` centered on `c`, `size` points across, in `color`.
pub fn paint(painter: &Painter, icon: Icon, c: Pos2, size: f32, color: Color32) {
    let s = size / 2.0;
    let stroke = Stroke::new((size / 11.0).clamp(1.2, 2.2), color);
    let p = |x: f32, y: f32| c + vec2(x * s, y * s);
    let line = |points: Vec<Pos2>| painter.add(Shape::line(points, stroke));
    let rect = |a: Pos2, b: Pos2, r: u8| {
        painter.rect_stroke(Rect::from_min_max(a, b), egui::CornerRadius::same(r), stroke, StrokeKind::Middle)
    };
    match icon {
        Icon::Home => {
            line(vec![p(-0.85, -0.05), p(0.0, -0.85), p(0.85, -0.05)]);
            line(vec![p(-0.6, -0.25), p(-0.6, 0.85), p(0.6, 0.85), p(0.6, -0.25)]);
            line(vec![p(-0.2, 0.85), p(-0.2, 0.3), p(0.2, 0.3), p(0.2, 0.85)]);
        }
        Icon::Avatar => {
            painter.circle_stroke(p(0.0, -0.35), s * 0.38, stroke);
            line(arc(p(0.0, 0.95), s * 0.8, PI, 2.0 * PI));
        }
        Icon::Scene => {
            let top = [p(0.0, -0.85), p(0.8, -0.4), p(0.0, 0.05), p(-0.8, -0.4)];
            painter.add(Shape::closed_line(top.to_vec(), stroke));
            painter.line_segment([p(-0.8, -0.4), p(-0.8, 0.45)], stroke);
            painter.line_segment([p(0.8, -0.4), p(0.8, 0.45)], stroke);
            painter.line_segment([p(0.0, 0.05), p(0.0, 0.9)], stroke);
            painter.line_segment([p(-0.8, 0.45), p(0.0, 0.9)], stroke);
            painter.line_segment([p(0.8, 0.45), p(0.0, 0.9)], stroke);
        }
        Icon::Find => {
            painter.circle_stroke(p(-0.15, -0.15), s * 0.55, stroke);
            painter.line_segment([p(0.25, 0.25), p(0.85, 0.85)], stroke);
        }
        Icon::Face => {
            painter.circle_stroke(c, s * 0.9, stroke);
            painter.circle_filled(p(-0.32, -0.2), s * 0.11, color);
            painter.circle_filled(p(0.32, -0.2), s * 0.11, color);
            line(arc(p(0.0, 0.05), s * 0.42, 0.2 * PI, 0.8 * PI));
        }
        Icon::Cutouts => {
            rect(p(-0.9, -0.55), p(0.9, 0.55), (s * 0.5) as u8);
            painter.circle_stroke(p(-0.38, 0.0), s * 0.16, stroke);
            painter.circle_stroke(p(0.38, 0.0), s * 0.16, stroke);
        }
        Icon::Output | Icon::Webcam => {
            rect(p(-0.95, -0.55), p(0.35, 0.55), 2);
            line(vec![p(0.35, -0.15), p(0.95, -0.5), p(0.95, 0.5), p(0.35, 0.15)]);
        }
        Icon::Triggers => {
            line(vec![p(0.35, -1.0), p(-0.5, 0.15), p(0.1, 0.15), p(-0.35, 1.0), p(0.55, -0.2), p(-0.05, -0.2), p(0.35, -1.0)]);
        }
        Icon::Settings => {
            painter.circle_stroke(c, s * 0.32, stroke);
            for i in 0..8 {
                let a = i as f32 / 8.0 * 2.0 * PI;
                let (x, y) = (a.cos(), a.sin());
                painter.line_segment([p(x * 0.55, y * 0.55), p(x * 0.9, y * 0.9)], stroke);
            }
        }
        Icon::Voice => {
            for (i, h) in [0.3, 0.7, 1.0, 0.6, 0.35].into_iter().enumerate() {
                let x = -0.8 + i as f32 * 0.4;
                painter.line_segment([p(x, -h * 0.85), p(x, h * 0.85)], stroke);
            }
        }
        Icon::Hands => {
            line(vec![p(-0.55, 0.9), p(-0.55, -0.1)]);
            for (i, top) in [-0.55, -0.85, -0.75, -0.5].into_iter().enumerate() {
                let x = -0.45 + i as f32 * 0.3;
                painter.line_segment([p(x, -0.05), p(x, top)], stroke);
            }
            line(vec![p(-0.55, -0.1), p(-0.85, -0.35)]);
            line(arc(p(0.0, 0.25), s * 0.55, 0.0, PI));
        }
        Icon::Phone => {
            rect(p(-0.5, -0.95), p(0.5, 0.95), 3);
            painter.line_segment([p(-0.15, 0.7), p(0.15, 0.7)], stroke);
        }
        Icon::Eye => {
            line(arc(p(0.0, 0.9), s * 1.25, -0.78 * PI, -0.22 * PI));
            line(arc(p(0.0, -0.9), s * 1.25, 0.22 * PI, 0.78 * PI));
            painter.circle_filled(c, s * 0.26, color);
        }
        Icon::Light => {
            painter.circle_stroke(c, s * 0.38, stroke);
            for i in 0..8 {
                let a = i as f32 / 8.0 * 2.0 * PI;
                let (x, y) = (a.cos(), a.sin());
                painter.line_segment([p(x * 0.62, y * 0.62), p(x * 0.92, y * 0.92)], stroke);
            }
        }
        Icon::Camera => {
            rect(p(-0.95, -0.5), p(0.95, 0.7), 3);
            line(vec![p(-0.35, -0.5), p(-0.2, -0.8), p(0.2, -0.8), p(0.35, -0.5)]);
            painter.circle_stroke(p(0.0, 0.1), s * 0.33, stroke);
        }
        Icon::Lock => {
            rect(p(-0.7, -0.05), p(0.7, 0.9), 2);
            line(arc(p(0.0, -0.3), s * 0.42, PI, 2.0 * PI));
            painter.line_segment([p(-0.42, -0.3), p(-0.42, -0.05)], stroke);
            painter.line_segment([p(0.42, -0.3), p(0.42, -0.05)], stroke);
        }
        Icon::Check => {
            line(vec![p(-0.75, 0.05), p(-0.25, 0.55), p(0.8, -0.55)]);
        }
        Icon::Info => {
            painter.circle_stroke(c, s * 0.9, stroke);
            painter.circle_filled(p(0.0, -0.45), s * 0.1, color);
            painter.line_segment([p(0.0, -0.15), p(0.0, 0.5)], stroke);
        }
        Icon::Chevron => {
            line(vec![p(-0.3, -0.6), p(0.3, 0.0), p(-0.3, 0.6)]);
        }
    }
}
