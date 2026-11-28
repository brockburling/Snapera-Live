//! Bone picker: a clickable figure instead of a 55-item list.
//!
//! The figure faces you, like the avatar does, so the avatar's left side is on
//! your right (marked L). Picking a hand or finger opens a finger grid; the
//! head shows chips for the eyes and jaw when the avatar has them. Plain egui.

use std::collections::BTreeMap;

use egui::{Color32, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};

use super::theme::{Look, bold, radius, with_alpha};

/// Bones drawn on the figure, with positions in a 0..1 box. Left-side bones
/// are listed; right-side ones are mirrored.
const BODY: [(&str, f32, f32); 14] = [
    ("Head", 0.5, 0.10),
    ("Neck", 0.5, 0.19),
    ("UpperChest", 0.5, 0.27),
    ("Chest", 0.5, 0.35),
    ("Spine", 0.5, 0.43),
    ("Hips", 0.5, 0.52),
    ("LeftShoulder", 0.585, 0.245),
    ("LeftUpperArm", 0.67, 0.275),
    ("LeftLowerArm", 0.765, 0.40),
    ("LeftHand", 0.845, 0.52),
    ("LeftUpperLeg", 0.565, 0.565),
    ("LeftLowerLeg", 0.575, 0.74),
    ("LeftFoot", 0.585, 0.90),
    ("LeftToes", 0.64, 0.95),
];

const LINKS: [(&str, &str); 18] = [
    ("Head", "Neck"),
    ("Neck", "UpperChest"),
    ("UpperChest", "Chest"),
    ("Chest", "Spine"),
    ("Spine", "Hips"),
    ("UpperChest", "LeftShoulder"),
    ("LeftShoulder", "LeftUpperArm"),
    ("LeftUpperArm", "LeftLowerArm"),
    ("LeftLowerArm", "LeftHand"),
    ("UpperChest", "RightShoulder"),
    ("RightShoulder", "RightUpperArm"),
    ("RightUpperArm", "RightLowerArm"),
    ("RightLowerArm", "RightHand"),
    ("Hips", "LeftUpperLeg"),
    ("LeftUpperLeg", "LeftLowerLeg"),
    ("LeftLowerLeg", "LeftFoot"),
    ("Hips", "RightUpperLeg"),
    ("RightUpperLeg", "RightLowerLeg"),
];

const FINGERS: [&str; 5] = ["Thumb", "Index", "Middle", "Ring", "Little"];
const JOINTS: [(&str, &str); 3] = [
    ("Proximal", "Base"),
    ("Intermediate", "Middle"),
    ("Distal", "Tip"),
];

/// All figure joints, including the mirrored right side.
fn joints() -> Vec<(String, f32, f32)> {
    let mut out = Vec::new();
    for (name, x, y) in BODY {
        out.push((name.to_owned(), x, y));
        if let Some(rest) = name.strip_prefix("Left") {
            out.push((format!("Right{rest}"), 1.0 - x, y));
        }
    }
    // Feet of the right leg are linked separately below.
    out
}

/// The same bone on the other side, if it has one.
pub fn mirror_name(name: &str) -> Option<String> {
    if let Some(rest) = name.strip_prefix("Left") {
        Some(format!("Right{rest}"))
    } else {
        name.strip_prefix("Right").map(|rest| format!("Left{rest}"))
    }
}

/// Rotation values mirrored across the avatar's middle (X stays, Y and Z flip).
pub fn mirror_values([x, y, z]: [f32; 3]) -> [f32; 3] {
    [x, -y, -z]
}

/// "Left" or "Right" if `name` is a hand or a finger of that side.
fn hand_side(name: &str) -> Option<&'static str> {
    let side = if name.starts_with("Left") {
        "Left"
    } else if name.starts_with("Right") {
        "Right"
    } else {
        return None;
    };
    let is_hand = name.ends_with("Hand") || FINGERS.iter().any(|f| name.contains(f));
    is_hand.then_some(side)
}

/// Draws the figure. Click a joint to select its bone.
pub fn body_map(
    ui: &mut Ui,
    l: &Look,
    selected: &mut String,
    available: &[String],
    edited: &BTreeMap<String, [f32; 3]>,
) {
    let width = ui.available_width().min(l.text_size * 22.0);
    let height = width * 1.05;
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let rect = Rect::from_center_size(outer.center(), vec2(width, height));
    let at = |x: f32, y: f32| pos2(rect.left() + x * width, rect.top() + y * height);
    let joints = joints();
    let find = |name: &str| {
        joints
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|j| at(j.1, j.2))
    };
    let has = |name: &str| available.iter().any(|b| b == name);
    let painter = ui.painter().clone();

    // Side labels: the figure faces you.
    for (x, text) in [(0.08, "R"), (0.92, "L")] {
        painter.text(
            at(x, 0.04),
            egui::Align2::CENTER_CENTER,
            text,
            bold(l.text_size * 0.9),
            l.text_faint,
        );
    }

    // Head outline and skeleton lines.
    painter.circle_stroke(
        at(0.5, 0.085),
        width * 0.065,
        Stroke::new(1.5_f32, with_alpha(l.text_dim, 0.5)),
    );
    let line = Stroke::new(2.0_f32, with_alpha(l.text_dim, 0.35));
    let mut links: Vec<(String, String)> = LINKS
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect();
    links.push(("RightLowerLeg".into(), "RightFoot".into()));
    links.push(("LeftFoot".into(), "LeftToes".into()));
    links.push(("RightFoot".into(), "RightToes".into()));
    for (a, b) in &links {
        if let (Some(pa), Some(pb)) = (find(a), find(b)) {
            painter.line_segment([pa, pb], line);
        }
    }

    // Joints.
    let r = (l.text_size * 0.45).max(4.5);
    for (name, x, y) in &joints {
        let p = at(*x, *y);
        let present = has(name);
        let hit = Rect::from_center_size(p, Vec2::splat(r * 3.2));
        let id = ui.id().with(("joint", name));
        let response = ui.interact(hit, id, Sense::click());
        let is_selected = selected == name
            || (name.ends_with("Hand")
                && hand_side(selected).is_some_and(|s| name.starts_with(s))
                && !selected.ends_with("Hand"));
        if !present {
            painter.circle_stroke(p, r * 0.8, Stroke::new(1.0_f32, l.text_faint));
            continue;
        }
        if response.clicked() {
            *selected = name.clone();
        }
        let hovered = response.hovered();
        if is_selected {
            painter.circle_filled(p, r + 5.0, with_alpha(l.accent, 0.25));
            painter.circle_filled(p, r + 1.0, l.accent);
        } else {
            let fill = if hovered { l.text } else { l.text_dim };
            painter.circle_filled(p, if hovered { r + 1.0 } else { r }, fill);
        }
        if edited.contains_key(name) {
            painter.circle_stroke(p, r + 3.5, Stroke::new(1.5_f32, l.accent));
        }
        response.on_hover_text(super::panel::pretty_bone(name));
    }
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new("Facing you: the avatar's left is on your right")
                .color(l.text_faint)
                .small(),
        );
    });
}

/// Small pill button for the finger grid and chips.
fn pill(ui: &mut Ui, l: &Look, text: &str, selected: bool, edited: bool, enabled: bool) -> bool {
    let font = egui::FontId::proportional(l.text_size * 0.86);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, l.text));
    let size = vec2(
        galley.size().x + 18.0,
        (l.text_size * 1.75 * l.density.max(0.8)).round(),
    );
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let painter = ui.painter();
    let r = radius(l.control_radius.min(size.y / 2.0));
    let (fill, color) = if selected {
        (l.accent, l.on_accent)
    } else if !enabled {
        (Color32::TRANSPARENT, l.text_faint)
    } else if response.hovered() {
        (l.control_hover, l.text)
    } else {
        (l.control, l.text_dim)
    };
    painter.rect_filled(rect, r, fill);
    if edited && !selected {
        painter.rect_stroke(
            rect,
            r,
            Stroke::new(1.0_f32, with_alpha(l.accent, 0.8)),
            egui::StrokeKind::Inside,
        );
    }
    painter.galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    enabled && response.clicked()
}

/// Finger joints of one hand, shown when a hand or finger is selected.
pub fn finger_grid(
    ui: &mut Ui,
    l: &Look,
    selected: &mut String,
    available: &[String],
    edited: &BTreeMap<String, [f32; 3]>,
) {
    let Some(side) = hand_side(selected) else {
        return;
    };
    let side_name = if side == "Left" { "Left" } else { "Right" };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{side_name} hand"))
                .font(bold(l.text_size * 0.9))
                .color(l.text_dim),
        );
        let hand = format!("{side}Hand");
        let has_hand = available.contains(&hand);
        if pill(
            ui,
            l,
            "Whole hand",
            *selected == hand,
            edited.contains_key(&hand),
            has_hand,
        ) {
            *selected = hand;
        }
    });
    egui::Grid::new(("fingers", side))
        .spacing(vec2(6.0, 5.0))
        .show(ui, |ui| {
            ui.label("");
            for (_, label) in JOINTS {
                ui.label(RichText::new(label).color(l.text_faint).small());
            }
            ui.end_row();
            for finger in FINGERS {
                ui.label(RichText::new(finger).color(l.text_dim));
                for (joint, label) in JOINTS {
                    let name = format!("{side}{finger}{joint}");
                    let present = available.contains(&name);
                    if pill(
                        ui,
                        l,
                        label,
                        *selected == name,
                        edited.contains_key(&name),
                        present,
                    ) {
                        *selected = name;
                    }
                }
                ui.end_row();
            }
        });
}

/// Chips for small head bones (eyes, jaw) when the head area is selected.
pub fn head_chips(
    ui: &mut Ui,
    l: &Look,
    selected: &mut String,
    available: &[String],
    edited: &BTreeMap<String, [f32; 3]>,
) {
    let head_area = ["Head", "Neck", "Jaw", "LeftEye", "RightEye"];
    if !head_area.contains(&selected.as_str()) {
        return;
    }
    let extras: Vec<&str> = ["LeftEye", "RightEye", "Jaw"]
        .into_iter()
        .filter(|b| available.iter().any(|a| a == b))
        .collect();
    if extras.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Face").color(l.text_dim));
        for bone in extras {
            let label = super::panel::pretty_bone(bone);
            if pill(
                ui,
                l,
                &label,
                selected == bone,
                edited.contains_key(bone),
                true,
            ) {
                *selected = bone.to_owned();
            }
        }
    });
}

/// Clickable chips for every edited bone, to jump back to them.
pub fn edited_chips(
    ui: &mut Ui,
    l: &Look,
    selected: &mut String,
    edited: &BTreeMap<String, [f32; 3]>,
) {
    if edited.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Edited").color(l.text_faint).small());
        for bone in edited.keys() {
            let label = super::panel::pretty_bone(bone);
            if pill(ui, l, &label, selected == bone, false, true) {
                *selected = bone.clone();
            }
        }
    });
}

/// Pixel position of a joint inside a figure rect (for tests).
#[cfg(test)]
fn joint_pos(name: &str, rect: Rect) -> Option<egui::Pos2> {
    joints()
        .into_iter()
        .find(|(n, _, _)| n == name)
        .map(|(_, x, y)| {
            pos2(
                rect.left() + x * rect.width(),
                rect.top() + y * rect.height(),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_names_and_values() {
        assert_eq!(
            mirror_name("LeftUpperArm").as_deref(),
            Some("RightUpperArm")
        );
        assert_eq!(
            mirror_name("RightIndexDistal").as_deref(),
            Some("LeftIndexDistal")
        );
        assert_eq!(mirror_name("Head"), None);
        assert_eq!(mirror_values([10.0, 20.0, -30.0]), [10.0, -20.0, 30.0]);
    }

    #[test]
    fn avatar_left_is_drawn_on_the_right() {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(100.0, 100.0));
        let left = joint_pos("LeftHand", rect).expect("left hand");
        let right = joint_pos("RightHand", rect).expect("right hand");
        assert!(left.x > 50.0 && right.x < 50.0);
    }

    #[test]
    fn knows_hands_and_fingers() {
        assert_eq!(hand_side("LeftHand"), Some("Left"));
        assert_eq!(hand_side("RightThumbDistal"), Some("Right"));
        assert_eq!(hand_side("LeftUpperArm"), None);
        assert_eq!(hand_side("Head"), None);
    }
}
