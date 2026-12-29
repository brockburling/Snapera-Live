//! The "Face shapes" card of the Avatar section: every shape the avatar
//! has, each with a slider to try it on the avatar and a choice of what it
//! is (see `crate::faceshapes`).

use egui::{RichText, Ui};

use super::panel::{PanelInfo, PanelState};
use super::theme::Look;
use snapera_shared::look::icons::Icon;
use super::widgets::{Head, button, card_with, toggle};
use crate::faceshapes::{FaceChoice, FaceRole, ShapeInfo};
use crate::settings::Settings;

/// What the card remembers between frames.
#[derive(Default)]
pub struct FaceEditorUi {
    pub open: bool,
    search: String,
    /// Only this part's shapes (a mesh's node), or all.
    part: Option<String>,
    only_used: bool,
    hide_empty: bool,
    /// When "Test" was pressed (the panel's clock), and how far it is.
    test_start: Option<f64>,
    pub test: Option<f32>,
    /// (A test's `SNAPERA_FACE_EDITOR` has been looked at.)
    hook_done: bool,
    /// The shape held on the avatar by its slider: (node, shape, amount).
    pub preview: Option<(String, usize, f32)>,
}

/// What a shape is used for: the choice made by hand, else what the file
/// says.
fn role_of(shape: &ShapeInfo, choices: &[FaceChoice]) -> Option<FaceRole> {
    match choices.iter().find(|c| c.node == shape.node && c.morph == shape.morph) {
        Some(choice) => (choice.role != FaceRole::NotUsed).then_some(choice.role),
        None => shape.from_file,
    }
}

/// Which shapes the filters leave: by words of the name, by part, by use.
pub(crate) fn shown<'a>(
    shapes: &'a [ShapeInfo],
    choices: &[FaceChoice],
    search: &str,
    part: Option<&str>,
    only_used: bool,
    hide_empty: bool,
) -> Vec<&'a ShapeInfo> {
    let words: Vec<String> = search.to_lowercase().split_whitespace().map(str::to_owned).collect();
    shapes
        .iter()
        .filter(|s| part.is_none_or(|p| p == s.node))
        .filter(|s| !only_used || role_of(s, choices).is_some())
        .filter(|s| !hide_empty || s.moves)
        .filter(|s| {
            let name = s.name.to_lowercase();
            words.iter().all(|w| name.contains(w.as_str()))
        })
        .collect()
}

pub fn face_shapes_card(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo) {
    let shapes = info.face_shapes;
    let file = info.face_file.to_owned();
    let editor = &mut state.face_editor;
    // (For pictures of the editor in tests: open from the start.)
    if !editor.hook_done {
        editor.hook_done = true;
        editor.open = std::env::var_os("SNAPERA_FACE_EDITOR").is_some();
    }
    // (The header's two clicks, handled after the card: the header and the
    // body are drawn by two closures.)
    let (reset, flip) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
    let (open, by_hand) = (editor.open, settings.face_maps.contains_key(&file));
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Face), title: "Face shapes", line: Some("The avatar's blinks, mouth shapes and expressions.") },
        |ui| {
            if shapes.is_empty() {
                return;
            }
            if open && by_hand && ui.link(RichText::new("Reset").color(l.text_faint).small()).clicked() {
                reset.set(true);
            }
            if button(ui, l, if open { "Done" } else { "Edit face shapes" }).clicked() {
                flip.set(true);
            }
        },
        |ui| {
            if shapes.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new("This avatar can't blink or move its mouth. Only the head and body follow you.")
                            .color(l.text_faint)
                            .small(),
                    )
                    .wrap(),
                );
                return;
            }
            let no_choices = Vec::new();
            let choices = settings.face_maps.get(&file).unwrap_or(&no_choices).clone();
            // In short: what the avatar can do with the shapes as they are.
            let has = |roles: &[FaceRole]| shapes.iter().any(|s| role_of(s, &choices).is_some_and(|r| roles.contains(&r)));
            // The test, while it runs.
            let now = ui.input(|i| i.time);
            editor.test = editor.test_start.map(|start| (now - start) as f32).filter(|_| editor.open);
            let step = editor.test.and_then(crate::faceshapes::test_step);
            if step.is_none() {
                (editor.test, editor.test_start) = (None, None);
            } else {
                ui.ctx().request_repaint();
            }
            let parts = [
                ("Blink", has(&[FaceRole::Blink, FaceRole::BlinkLeft, FaceRole::BlinkRight])),
                ("Mouth", has(&[FaceRole::MouthA, FaceRole::MouthI, FaceRole::MouthU, FaceRole::MouthE, FaceRole::MouthO])),
                ("Smile", has(&[FaceRole::Smile])),
                ("Eyebrows", has(&[FaceRole::BrowUp, FaceRole::BrowDown])),
            ];
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} shapes.", shapes.len())).color(l.text_dim).small());
                for (name, there) in parts {
                    let (mark, color) = if there { ("✔", l.good) } else { ("–", l.text_faint) };
                    ui.label(RichText::new(format!("{mark} {name}")).color(color).small());
                }
            });
            if !editor.open {
                if !parts[0].1 || !parts[1].1 {
                    ui.add(
                        egui::Label::new(
                            RichText::new("Something's missing. Click Edit face shapes to choose which shape is the blink and which is the mouth.")
                                .color(l.text_faint)
                                .small(),
                        )
                        .wrap(),
                    );
                }
                return;
            }

            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new("Drag a slider and watch the avatar's face, then pick on the right what that shape does. Kept for this avatar.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                crate::ui::widgets::field(ui, l, &mut editor.search, l.text_size * 10.0, "Search by name");
                let mut nodes: Vec<&str> = shapes.iter().map(|s| s.node.as_str()).collect();
                nodes.dedup();
                if nodes.len() > 1 {
                    let now = editor.part.clone().unwrap_or_else(|| "All parts".to_owned());
                    egui::ComboBox::from_id_salt("face_part").selected_text(now).width(l.text_size * 8.0).show_ui(ui, |ui| {
                        if ui.selectable_label(editor.part.is_none(), "All parts").clicked() {
                            editor.part = None;
                        }
                        for node in nodes {
                            let count = shapes.iter().filter(|s| s.node == node).count();
                            if ui.selectable_label(editor.part.as_deref() == Some(node), format!("{node} ({count})")).clicked() {
                                editor.part = Some(node.to_owned());
                            }
                        }
                    });
                }
            });
            ui.horizontal(|ui| {
                toggle(ui, l, &mut editor.only_used);
                ui.label(RichText::new("Only the ones in use").color(l.text_dim).small());
                if shapes.iter().any(|s| !s.moves) {
                    ui.add_space(8.0);
                    toggle(ui, l, &mut editor.hide_empty);
                    ui.label(RichText::new("Hide empty ones").color(l.text_dim).small());
                }
            });
            ui.horizontal(|ui| {
                match step {
                    Some((role, _)) => {
                        if button(ui, l, "Stop").clicked() {
                            editor.test_start = None;
                        }
                        ui.label(RichText::new(format!("Showing: {}", role.name())).color(l.accent));
                    }
                    None => {
                        if button(ui, l, "Test").on_hover_text("Runs through the blink, the mouth shapes, the smile and the eyebrows, one after the other").clicked() {
                            editor.test_start = Some(now);
                            editor.preview = None;
                        }
                    }
                }
            });
            if editor.preview.is_some() {
                ui.horizontal(|ui| {
                    if button(ui, l, "Let the face go").on_hover_text("Stops holding the shape you last tried").clicked() {
                        editor.preview = None;
                    }
                });
            }
            ui.add_space(4.0);

            let list = shown(shapes, &choices, &editor.search, editor.part.as_deref(), editor.only_used, editor.hide_empty);
            if list.is_empty() {
                ui.label(RichText::new("No shapes match.").color(l.text_faint).small());
            }
            let all_parts = editor.part.is_none() && shapes.iter().any(|s| s.node != shapes[0].node);
            let mut chosen: Option<(String, usize, Option<FaceRole>)> = None;
            // The list's height: ten rows to start with, never under five,
            // and as tall as it's dragged to by the bar below it (kept for
            // as long as the app runs).
            let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
            let height_id = egui::Id::new("face_shapes_height");
            let mut height: f32 = ui.data(|d| d.get_temp(height_id)).unwrap_or(row * 10.0).max(row * 5.0);
            egui::ScrollArea::vertical().id_salt("face_shapes").max_height(height).min_scrolled_height(height).auto_shrink([false, true]).show(ui, |ui| {
                for shape in list {
                    ui.horizontal(|ui| {
                        // Its slider: held where it's left, on the avatar.
                        let held = editor.preview.as_ref().filter(|(n, m, _)| *n == shape.node && *m == shape.morph).map_or(0.0, |p| p.2);
                        let mut amount = held;
                        ui.spacing_mut().slider_width = l.text_size * 6.0;
                        if ui.add(egui::Slider::new(&mut amount, 0.0..=1.0).show_value(false)).changed() {
                            editor.preview = Some((shape.node.clone(), shape.morph, amount));
                            editor.test_start = None;
                        }
                        // What it is.
                        let by_hand = choices.iter().find(|c| c.node == shape.node && c.morph == shape.morph).map(|c| c.role);
                        let text = match (by_hand, shape.from_file) {
                            (Some(role), _) => role.name().to_owned(),
                            (None, Some(role)) => role.name().to_owned(),
                            (None, None) => "–".to_owned(),
                        };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt(("face_role", &shape.node, shape.morph)).selected_text(text).width(l.text_size * 10.0).show_ui(ui, |ui| {
                                let as_file = match shape.from_file {
                                    Some(role) => format!("As in the file: {}", role.name()),
                                    None => "As in the file: not used".to_owned(),
                                };
                                if ui.selectable_label(by_hand.is_none(), as_file).clicked() {
                                    chosen = Some((shape.node.clone(), shape.morph, None));
                                }
                                ui.separator();
                                for role in FaceRole::ALL {
                                    if ui.selectable_label(by_hand == Some(role), role.name()).clicked() {
                                        chosen = Some((shape.node.clone(), shape.morph, Some(role)));
                                    }
                                }
                            });
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                let color = if shape.named { l.text } else { l.text_dim };
                                ui.label(RichText::new(&shape.name).color(color));
                                if all_parts {
                                    ui.label(RichText::new(&shape.node).color(l.text_faint).small());
                                }
                                if by_hand.is_some() {
                                    ui.label(RichText::new("chosen").color(l.accent).small());
                                }
                            });
                        });
                    });
                }
            });
            let (bar, grip) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 10.0), egui::Sense::drag());
            let grip = grip.on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text("Drag to make the list taller or shorter");
            let color = if grip.hovered() || grip.dragged() { l.accent } else { l.text_faint };
            ui.painter().line_segment([bar.center() - egui::Vec2::new(18.0, 0.0), bar.center() + egui::Vec2::new(18.0, 0.0)], egui::Stroke::new(2.0_f32, color));
            if grip.dragged() {
                height = (height + grip.drag_delta().y).clamp(row * 5.0, row * 60.0);
                ui.data_mut(|d| d.insert_temp(height_id, height));
            }
            if let Some((node, morph, role)) = chosen {
                let list = settings.face_maps.entry(file.clone()).or_default();
                list.retain(|c| !(c.node == node && c.morph == morph));
                if let Some(role) = role {
                    list.push(FaceChoice { node, morph, role });
                }
                if list.is_empty() {
                    settings.face_maps.remove(&file);
                }
            }
        },
    );
    if reset.get() {
        settings.face_maps.remove(&file);
    }
    if flip.get() {
        let editor = &mut state.face_editor;
        editor.open = !editor.open;
        (editor.preview, editor.test_start, editor.test) = (None, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(node: &str, morph: usize, name: &str, from_file: Option<FaceRole>) -> ShapeInfo {
        ShapeInfo { node: node.into(), morph, name: name.into(), named: true, from_file, moves: name != "breathe" }
    }

    #[test]
    fn filters_by_name_part_and_use() {
        let shapes = [
            shape("Face", 0, "eyeBlinkLeft", Some(FaceRole::BlinkLeft)),
            shape("Face", 1, "jawOpen", None),
            shape("Body", 0, "breathe", None),
        ];
        let choices = [FaceChoice { node: "Face".into(), morph: 1, role: FaceRole::MouthA }];
        let names = |list: Vec<&ShapeInfo>| list.into_iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(shown(&shapes, &choices, "", None, false, false)).len(), 3);
        assert_eq!(names(shown(&shapes, &choices, "BLINK", None, false, false)), ["eyeBlinkLeft"]);
        assert_eq!(names(shown(&shapes, &choices, "", Some("Body"), false, false)), ["breathe"]);
        // In use: by the file, or by hand.
        assert_eq!(names(shown(&shapes, &choices, "", None, true, false)), ["eyeBlinkLeft", "jawOpen"]);
        // "Not used" by hand takes one out of use.
        let off = [FaceChoice { node: "Face".into(), morph: 0, role: FaceRole::NotUsed }];
        assert!(shown(&shapes, &off, "", None, true, false).is_empty());
        // Empty ones can be left out.
        assert_eq!(names(shown(&shapes, &choices, "", None, false, true)), ["eyeBlinkLeft", "jawOpen"]);
    }
}
