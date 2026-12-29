//! The Scene and props page: scenes, props, the camera, light and
//! background.

use crate::settings::{AttachTarget, AvatarSettings, can_attach_to_prop, PropMode, PropSettings, Settings};
use crate::ui::theme::{bold, Look, radius};
use crate::ui::widgets::{Head, Tone, button, card_with, chip, color_row, danger_button, fold, list_item, list_item_room, log_slider_row, message, note, page_head, primary_button, row, row_tip, slider_row, slider_tip, swatch, tabs, toggle, vec3_row, field};
use snapera_shared::look::icons::Icon;
use egui::{RichText, Ui, Vec2};
use snapera_shared::formats;
use std::collections::HashMap;
use crate::ui::panel::{Action, SceneTab, KEY_COLORS, Locks, NewSceneDraft, PROP_SCALE, PanelInfo, PanelState, formats_note, reset_link};
use crate::ui::pages::avatar::{file_size, pretty_bone};
use crate::ui::preview::locked_note;

/// The Scene and props page.
pub(crate) fn show(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    page_head(ui, l, "Scene and props", "What's around your avatar: props, the camera, the light and the background.");
    tabs(ui, l, &mut state.tabs.scene, SceneTab::ALL);
    match state.tabs.scene {
        SceneTab::Scene => {
            scene_card(ui, l, settings, state, info, actions);
            placement_card(ui, l, &mut settings.avatar);
            body_parts_card(ui, l, settings);
        }
        SceneTab::Props => {
            props_section(ui, l, settings, state, info, actions);
            prop_library_card(ui, l, state, info, actions);
            collision_card(ui, l, &mut settings.collision);
        }
        SceneTab::CameraLight => scene_look_cards(ui, l, settings, state, info, actions),
    }
}

/// The scene's camera, lights and background (kept with the scene).
pub(crate) fn scene_look_cards(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    let camera_locked = settings.scene.camera_locked;
    let background_image = &mut settings.background_image;
    let output = &mut settings.output;
    note(ui, l, "Saved with the scene.");
    ui.add_space(6.0);
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Camera), title: "Camera", line: Some("How close your viewers see your avatar, and from where.") },
        |ui| locked_note(ui, l, camera_locked, Locks::Camera),
        |ui| {
            ui.add_enabled_ui(!camera_locked, |ui| {
            slider_row(
                ui,
                l,
                "Distance",
                &mut output.camera_distance,
                0.3..=6.0,
                " m",
                2,
            );
            slider_row(
                ui,
                l,
                "Height",
                &mut output.camera_height,
                0.0..=2.5,
                " m",
                2,
            );
            slider_row(
                ui,
                l,
                "Zoom out",
                &mut output.camera_fov,
                10.0..=90.0,
                "°",
                0,
            );
            slider_row(ui, l, "Around", &mut output.camera_yaw, -180.0..=180.0, "°", 0);
            slider_row(ui, l, "Up and down", &mut output.camera_pitch, -60.0..=60.0, "°", 0);
            slider_row(ui, l, "Sideways", &mut output.camera_side, -2.0..=2.0, " m", 2);
            });
            note(ui, l, "You can also hold the right mouse button on the picture to turn the camera, and Shift with the wheel to move closer.");
        },
    );
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Light), title: "Light", line: None },
        |_| {},
        |ui| {
            // (100% is how a new scene is lit.)
            let mut main = output.light_intensity / 100.0;
            if slider_tip(ui, l, "Brightness", "The main light, like a lamp or the sun.", &mut main, 0.0..=400.0, "%", 0).changed() {
                output.light_intensity = main * 100.0;
            }
            let mut soft = output.ambient / 4.0;
            if slider_tip(ui, l, "Soft light", "Light from everywhere, which brightens the shadows.", &mut soft, 0.0..=750.0, "%", 0).changed() {
                output.ambient = soft * 4.0;
            }
            slider_row(ui, l, "Light around", &mut output.light_yaw, -180.0..=180.0, "°", 0);
            slider_row(ui, l, "Light height", &mut output.light_pitch, 0.0..=90.0, "°", 0);
            color_row(ui, l, "Light color", &mut output.light_color, state.hex("light"), false);
        },
    );
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Scene), title: "Background", line: Some("What's behind your avatar.") },
        |_| {},
        |ui| {
            row(ui, l, "Ready colors", |ui| {
                for (color, name) in KEY_COLORS {
                    if swatch(ui, l, color, output.background == color, name).clicked() {
                        output.background = color;
                    }
                }
            });
            color_row(
                ui,
                l,
                "Color",
                &mut output.background,
                state.hex("background"),
                true,
            );
            row(ui, l, "Picture", |ui| {
                if button(ui, l, if background_image.is_empty() { "Pick a picture…" } else { "Pick another…" }).clicked() {
                    actions.push(Action::PickBackground);
                }
                if !background_image.is_empty() {
                    if button(ui, l, "Remove").clicked() {
                        background_image.clear();
                    }
                    let name = background_image.rsplit('/').next().unwrap_or("");
                    ui.add(egui::Label::new(RichText::new(name).color(l.text_dim).small()).truncate());
                }
            });
            if info.background_problem.is_some() {
                message(ui, l, Tone::Problem, "The background picture can't be shown: it was moved or deleted, or it isn't a picture.", None);
            } else if !background_image.is_empty() {
                let about = if output.transparent {
                    "Not shown while the output goes to Spout with a see-through background."
                } else {
                    "Fills the whole picture, in place of the color."
                };
                note(ui, l, about);
            }
        },
    );
}

/// The current scene: its name, saving it, and the saved scenes.
pub(crate) fn scene_card(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let mut header = Vec::new();
    let mut new_clicked = false;
    let mut import_clicked = false;
    let replaces_unsaved = info.scene_dirty;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Scene), title: "Scene", line: Some("Your props, where your avatar stands, and its pose.") },
        |ui| {
            if info.scene_dirty {
                chip(ui, l, l.warn, "Unsaved changes");
            }
            if button(ui, l, "Import")
                .on_hover_text("Copy a scene from another avatar")
                .clicked()
            {
                import_clicked = true;
            }
            if button(ui, l, "New scene").clicked() {
                new_clicked = true;
            }
        },
        |ui| {
            let title = if settings.scene.name.is_empty() {
                "Untitled scene".to_owned()
            } else {
                settings.scene.name.clone()
            };
            let count = settings.props.len();
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).color(l.text).strong());
                ui.label(
                    RichText::new(if count == 1 { "1 prop".to_owned() } else { format!("{count} props") })
                        .color(l.text_faint)
                        .small(),
                );
            });
            if let Some(draft) = &mut state.new_scene {
                new_scene_picker(ui, l, draft, replaces_unsaved, &mut header);
                if header.iter().any(|a| matches!(a, Action::NewScene(_))) || state_close(&header) {
                    state.new_scene = None;
                }
                return;
            }
            if let Some(with_pose) = &mut state.import_scene {
                import_scene_list(ui, l, with_pose, replaces_unsaved, info, &mut state.confirm_scene, &mut header);
            }
            if let Some(m) = &state.scene_message {
                ui.label(RichText::new(m).color(l.text_dim).small());
            }
            ui.horizontal(|ui| {
                if state.scene_name.is_empty() {
                    state.scene_name.clone_from(&settings.scene.name);
                }
                let w = (ui.available_width() - 120.0).max(80.0);
                field(ui, l, &mut state.scene_name, w, "Scene name");
                let can = !state.scene_name.trim().is_empty();
                let save = ui.add_enabled_ui(can, |ui| primary_button(ui, l, "Save scene"));
                if save.inner.on_hover_text("Saves over a scene with the same name").clicked() {
                    header.push(Action::SaveScene(state.scene_name.trim().to_owned()));
                }
            });

            if !info.scene_files.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new("Saved scenes").font(bold(l.text_size)).color(l.text_dim));
            }
            for entry in info.scene_files {
                let current = entry.name == settings.scene.name;
                // Being renamed: a name box in place of the row.
                if let Some((file, name)) = &mut state.rename_scene
                    && *file == entry.file
                {
                    let mut done = false;
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 170.0).max(80.0);
                        let edit = field(ui, l, name, w, "New name");
                        if !edit.has_focus() && !edit.lost_focus() {
                            edit.request_focus();
                        }
                        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let can = !name.trim().is_empty();
                        let rename = ui.add_enabled_ui(can, |ui| primary_button(ui, l, "Rename")).inner;
                        if can && (rename.clicked() || enter) {
                            header.push(Action::RenameScene(file.clone(), name.trim().to_owned()));
                        }
                        if button(ui, l, "Cancel").clicked() {
                            done = true;
                        }
                    });
                    if done {
                        state.rename_scene = None;
                    }
                    continue;
                }
                let item = list_item_room(ui, l, &entry.name, if current { "In use" } else { "Click to use" }, current, 196.0);
                let h = ui.spacing().interact_size.y;
                let rect = egui::Rect::from_min_size(
                    egui::pos2(item.rect.right() - 92.0, item.rect.center().y - h / 2.0),
                    Vec2::new(84.0, h),
                );
                let remove = ui.put(
                    rect,
                    egui::Button::new(RichText::new("Delete").small()).corner_radius(radius(l.control_radius)),
                );
                let rename = ui.put(
                    rect.translate(Vec2::new(-92.0, 0.0)),
                    egui::Button::new(RichText::new("Rename").small()).corner_radius(radius(l.control_radius)),
                );
                if rename.clicked() {
                    state.rename_scene = Some((entry.file.clone(), entry.name.clone()));
                    state.confirm_scene = None;
                } else if remove.clicked() {
                    state.confirm_scene = Some(Action::RemoveScene(entry.file.clone()));
                } else if item.clicked() {
                    if replaces_unsaved {
                        state.confirm_scene = Some(Action::LoadScene(entry.file.clone()));
                    } else {
                        header.push(Action::LoadScene(entry.file.clone()));
                    }
                }
            }

            // Confirmations.
            let question = match &state.confirm_scene {
                Some(Action::LoadScene(f)) => Some(format!(
                    "Switch to {}? Your unsaved changes to this scene are lost.",
                    crate::library::scene_name(f)
                )),
                Some(Action::ImportScene { file, .. }) => Some(format!(
                    "Copy {} here? Your unsaved changes to this scene are lost.",
                    crate::library::scene_name(file)
                )),
                Some(Action::RemoveScene(f)) => Some(format!(
                    "Delete the scene {}? The file goes to the Recycle Bin.",
                    crate::library::scene_name(f)
                )),
                _ => None,
            };
            if let Some(q) = question {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(q).color(l.warn));
                    if primary_button(ui, l, "Yes").clicked()
                        && let Some(a) = state.confirm_scene.take()
                    {
                        header.push(a);
                    }
                    if button(ui, l, "Cancel").clicked() {
                        state.confirm_scene = None;
                    }
                });
            }
        },
    );
    if import_clicked {
        state.import_scene = if state.import_scene.is_some() { None } else { Some(true) };
        state.new_scene = None;
        state.confirm_scene = None;
    }
    if new_clicked {
        state.import_scene = None;
        if state.new_scene.is_some() {
            state.new_scene = None;
        } else {
            state.confirm_scene = None;
            header.push(Action::OpenNewScene);
        }
    }
    header.retain(|a| *a != Action::CloseNewScene);
    actions.extend(header);
}

/// True when the picker asked to close without making a scene.
pub(crate) fn state_close(header: &[Action]) -> bool {
    header.contains(&Action::CloseNewScene)
}

/// "Import": scenes of other avatars, to copy into this avatar's.
pub(crate) fn import_scene_list(
    ui: &mut Ui,
    l: &Look,
    with_pose: &mut bool,
    replaces_unsaved: bool,
    info: &PanelInfo,
    confirm: &mut Option<Action>,
    header: &mut Vec<Action>,
) {
    ui.label(RichText::new("Import a scene").color(l.text).strong());
    if info.import_scenes.is_empty() {
        ui.label(
            RichText::new("No other avatar has saved scenes yet. Save a scene with another avatar, then import it here.")
                .color(l.text_dim)
                .small(),
        );
        ui.add_space(6.0);
        return;
    }
    ui.horizontal(|ui| {
        toggle(ui, l, with_pose);
        ui.label(RichText::new("Bring its pose too").color(l.text));
        ui.label(RichText::new("(off: this avatar keeps its pose)").color(l.text_faint).small());
    });
    for scene in info.import_scenes {
        let from = if scene.avatar.is_empty() {
            "Saved before scenes were per avatar · click to import".to_owned()
        } else {
            format!("From {} · click to import", scene.avatar)
        };
        if list_item(ui, l, &scene.name, &from, false).clicked() {
            let action = Action::ImportScene { file: scene.file.clone(), with_pose: *with_pose };
            if replaces_unsaved {
                *confirm = Some(action);
            } else {
                header.push(action);
            }
        }
    }
    ui.label(
        RichText::new("A copy is added to this avatar's scenes and loaded. The other avatar's scene isn't changed.")
            .color(l.text_faint)
            .small(),
    );
    ui.add_space(6.0);
}

/// Limbs hidden in this scene (the avatar file isn't changed).
pub(crate) fn body_parts_card(ui: &mut Ui, l: &Look, settings: &mut Settings) {
    let head = Head { icon: None, title: "Arms and legs", line: Some("Switch one off to hide it in this scene. The avatar itself isn't changed.") };
    card_with(ui, l, head, |_| {}, |ui| {
        egui::Grid::new("scene-limbs").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            for (i, (key, label, _)) in crate::settings::LIMBS.iter().enumerate() {
                let hidden = &mut settings.scene.hidden_limbs;
                let mut shown = !hidden.iter().any(|h| h == key);
                ui.horizontal(|ui| {
                    if toggle(ui, l, &mut shown).changed() {
                        if shown {
                            hidden.retain(|h| h != key);
                        } else {
                            hidden.push((*key).to_owned());
                        }
                    }
                    ui.label(RichText::new(*label).color(if shown { l.text } else { l.text_dim }));
                });
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    });
}

/// "New scene": pick what to bring from other scenes. Nothing ticked makes
/// an empty scene with the avatar back in the middle.
pub(crate) fn new_scene_picker(ui: &mut Ui, l: &Look, draft: &mut NewSceneDraft, replaces_unsaved: bool, header: &mut Vec<Action>) {
    ui.label(RichText::new("New scene").color(l.text).strong());
    ui.label(
        RichText::new(
            "Starts empty, with your avatar back in the middle at normal size, facing the camera, in the \
             pose it has now. Tick what to bring from your other scenes: props (each where it is, shown or \
             hidden as it is), the avatar's position, the pose, hidden body parts. \"Everything\" ticks a \
             whole scene.",
        )
        .color(l.text_faint)
        .small(),
    );
    ui.add_space(4.0);
    if draft.sources.is_empty() {
        ui.label(RichText::new("No saved scenes to import from yet.").color(l.text_dim).small());
    }
    // Only one placement, pose and set of hidden body parts can be used, so
    // ticking one unticks it in the other scenes.
    let (mut avatar_from, mut pose_from, mut hidden_from) = (None, None, None);
    for (i, source) in draft.sources.iter_mut().enumerate() {
        let picked = source.ticked();
        let count = source.props.len();
        let what = match (count, picked) {
            (1, 0) => "1 prop".to_owned(),
            (n, 0) => format!("{n} props"),
            (_, p) => format!("{p} ticked"),
        };
        let detail = format!("{what} · click to {}", if source.open { "hide" } else { "choose" });
        let item = list_item(ui, l, &source.name, &detail, picked > 0);
        if item.clicked() {
            source.open = !source.open;
        }
        if !source.open {
            continue;
        }
        ui.indent(("new-scene-source", i), |ui| {
            ui.horizontal(|ui| {
                if ui
                    .small_button("Everything")
                    .on_hover_text("The whole scene: every prop where it is, shown or hidden as it is, the avatar's position, its pose and its hidden body parts")
                    .clicked()
                {
                    source.take_all(true);
                    (avatar_from, pose_from, hidden_from) = (
                        source.take_avatar.then_some(i).or(avatar_from),
                        source.take_pose.then_some(i).or(pose_from),
                        source.take_hidden.then_some(i).or(hidden_from),
                    );
                }
                if count > 1 && ui.small_button("All props").clicked() {
                    source.take.iter_mut().for_each(|t| *t = true);
                }
                if ui.small_button("None").clicked() {
                    source.take_all(false);
                }
            });
            match source.avatar {
                Some(_) => {
                    if ui
                        .checkbox(&mut source.take_avatar, "Avatar position, size and turn")
                        .changed()
                        && source.take_avatar
                    {
                        avatar_from = Some(i);
                    }
                }
                None => {
                    ui.label(
                        RichText::new("Avatar position: not saved in this scene (save it again to add it)")
                            .color(l.text_faint)
                            .small(),
                    );
                }
            }
            match source.pose {
                Some(_) => {
                    if ui.checkbox(&mut source.take_pose, "Pose").changed() && source.take_pose {
                        pose_from = Some(i);
                    }
                }
                None => {
                    ui.label(
                        RichText::new("Pose: not saved in this scene (save it again to add it)")
                            .color(l.text_faint)
                            .small(),
                    );
                }
            }
            if !source.hidden_limbs.is_empty() {
                let parts: Vec<String> = source.hidden_limbs.iter().map(|b| pretty_bone(b).to_lowercase()).collect();
                if ui
                    .checkbox(&mut source.take_hidden, format!("Hidden body parts ({})", parts.join(", ")))
                    .changed()
                    && source.take_hidden
                {
                    hidden_from = Some(i);
                }
            }
            for (p, take) in source.props.iter().zip(source.take.iter_mut()) {
                let kind = match p.mode {
                    PropMode::Attached => format!("on {}", pretty_bone(&p.bone).to_lowercase()),
                    PropMode::Static => "in the scene".to_owned(),
                    PropMode::OnProp => "on another prop".to_owned(),
                };
                let hidden = if p.visible { "" } else { ", hidden" };
                ui.checkbox(take, format!("{} ({kind}{hidden})", p.name))
                    .on_hover_text("Comes with its position, turn, size, what it's attached to, and whether it shows");
            }
        });
    }
    for (i, s) in draft.sources.iter_mut().enumerate() {
        if avatar_from.is_some_and(|keep| keep != i) {
            s.take_avatar = false;
        }
        if pose_from.is_some_and(|keep| keep != i) {
            s.take_pose = false;
        }
        if hidden_from.is_some_and(|keep| keep != i) {
            s.take_hidden = false;
        }
    }

    ui.add_space(6.0);
    if replaces_unsaved {
        ui.label(RichText::new("The current scene's unsaved changes are lost.").color(l.warn).small());
    }
    ui.horizontal(|ui| {
        let picked = draft.picked();
        let label = if picked.is_empty() {
            "Start empty scene".to_owned()
        } else {
            let n = picked.props.len();
            match n {
                0 => "Start scene".to_owned(),
                1 => "Start scene with 1 prop".to_owned(),
                _ => format!("Start scene with {n} props"),
            }
        };
        if primary_button(ui, l, &label).clicked() {
            header.push(Action::NewScene(picked));
        }
        if button(ui, l, "Cancel").clicked() {
            header.push(Action::CloseNewScene);
        }
    });
}

/// Every prop file: click one to add it to the scene, or remove the file.
pub(crate) fn prop_library_card(
    ui: &mut Ui,
    l: &Look,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let mut remove_file = None;
    let mut header = Vec::new();
    card_with(
        ui,
        l,
        Head { icon: None, title: "All your props", line: Some("Click one to add it to the scene.") },
        |ui| {
            if button(ui, l, "Open folder").clicked() {
                header.push(Action::OpenAssetsFolder);
            }
            if button(ui, l, "Refresh").clicked() {
                header.push(Action::RefreshLibrary);
            }
        },
        |ui| {
            if info.prop_files.is_empty() {
                ui.label(
                    RichText::new("No props yet. Add one with + Add prop, or look for free ones on the Find more page.").color(l.text_faint),
                );
            }
            for entry in info.prop_files {
                let item = list_item_room(ui, l, &entry.name, &file_size(entry.size_kb), false, 104.0).on_hover_text(&entry.file);
                let h = ui.spacing().interact_size.y;
                let button_rect = egui::Rect::from_min_size(
                    egui::pos2(item.rect.right() - 92.0, item.rect.center().y - h / 2.0),
                    Vec2::new(84.0, h),
                );
                let remove = ui.put(
                    button_rect,
                    egui::Button::new(RichText::new("Delete").small())
                        .corner_radius(radius(l.control_radius)),
                );
                if remove.clicked() {
                    state.confirm_remove_prop = Some(entry.file.clone());
                } else if item.clicked() {
                    actions.push(Action::AddPropFromLibrary(entry.file.clone()));
                }
                if state.confirm_remove_prop.as_deref() == Some(entry.file.as_str()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Delete {}? The file goes to the Recycle Bin, and the prop leaves this scene.",
                                entry.name
                            ))
                            .color(l.warn),
                        );
                        if danger_button(ui, l, "Delete").clicked() {
                            remove_file = Some(entry.file.clone());
                            state.confirm_remove_prop = None;
                        }
                        if button(ui, l, "Cancel").clicked() {
                            state.confirm_remove_prop = None;
                        }
                    });
                }
            }
        },
    );
    actions.extend(header);
    if let Some(file) = remove_file {
        actions.push(Action::RemoveProp(file));
    }
}

/// Where the avatar stands in this scene.
pub(crate) fn placement_card(ui: &mut Ui, l: &Look, avatar: &mut AvatarSettings) {
    let mut reset = false;
    let locked = avatar.locked;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Avatar), title: "Where your avatar stands", line: Some("You can also drag the avatar on the picture, and scroll to resize.") },
        |ui| {
            ui.add_enabled_ui(!locked, |ui| reset = reset_link(ui, l));
            ui.add_space(8.0);
            locked_note(ui, l, locked, Locks::Avatar);
        },
        |ui| {
            ui.add_enabled_ui(!avatar.locked, |ui| {
                vec3_row(ui, l, "Position", &mut avatar.position, 0.005, " m", 2);
                slider_row(ui, l, "Size", &mut avatar.scale, 0.2..=3.0, "×", 2);
                slider_row(ui, l, "Turn", &mut avatar.yaw, -180.0..=180.0, "°", 0);
            });
        },
    );
    if reset && !avatar.locked {
        avatar.place(crate::settings::AvatarPlacement::NEUTRAL);
    }
}

/// "LeftUpperArm" -> "Left upper arm".
/// What a prop is attached to, in words.
pub(crate) fn attach_name(to: &AttachTarget, props: &[(u64, String)]) -> String {
    match to {
        AttachTarget::Scene => "Nothing (stays in the scene)".to_owned(),
        AttachTarget::Bone(bone) => format!("Avatar: {}", pretty_bone(bone).to_lowercase()),
        AttachTarget::Prop(id) => match props.iter().find(|(other, _)| other == id) {
            Some((_, name)) => format!("Prop: {name}"),
            None => "A prop that's gone".to_owned(),
        },
    }
}

pub(crate) fn props_section(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let has_props = !settings.props.is_empty();
    let all_shown = settings.props.iter().all(|p| p.visible);
    let mut show_all = None;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Scene), title: "Props in this scene", line: Some("Click one to change it.") },
        |ui| {
            if primary_button(ui, l, "+ Add prop").clicked() {
                actions.push(Action::AddProp);
            }
            if has_props {
                let label = if all_shown { "Hide all" } else { "Show all" };
                if button(ui, l, label).clicked() {
                    show_all = Some(!all_shown);
                }
            }
        },
        |ui| {
            if settings.props.is_empty() {
                ui.label(RichText::new("Nothing here yet. Add a desk, a keyboard, a drink or a hat.").color(l.text_faint));
            }
            let names: HashMap<u64, String> = settings.props.iter().map(|p| (p.id, p.name.clone())).collect();
            for prop in &mut settings.props {
                let selected = state.selected_prop == Some(prop.id);
                let detail = match prop.mode {
                    PropMode::OnProp => format!("On {}", names.get(&prop.on_prop).map_or("a prop that's gone", String::as_str)),
                    PropMode::Static => "In the scene".to_owned(),
                    PropMode::Attached => format!("On the avatar's {}", pretty_bone(&prop.bone).to_lowercase()),
                };
                let title = if prop.visible {
                    prop.name.clone()
                } else {
                    format!("{} (hidden)", prop.name)
                };
                // Show or hide right in the list; it stays in the scene.
                ui.horizontal(|ui| {
                    toggle(ui, l, &mut prop.visible).on_hover_text(if prop.visible {
                        "Click to hide this prop. It stays in the scene."
                    } else {
                        "Click to show this prop"
                    });
                    if list_item(ui, l, &title, &detail, selected).on_hover_text(&prop.file).clicked() {
                        state.selected_prop = Some(prop.id);
                    }
                });
            }
            formats_note(ui, l, "glTF and VRM", formats::PROP_FORMATS, formats::PROP_NOTE);
        },
    );

    if let Some(show) = show_all {
        settings.props.iter_mut().for_each(|p| p.visible = show);
    }
    if state.selected_prop.is_none() {
        state.selected_prop = settings.props.last().map(|p| p.id);
    }
    let Some(index) = settings
        .props
        .iter()
        .position(|p| Some(p.id) == state.selected_prop)
    else {
        return;
    };

    let mut remove = false;
    let mut duplicate = false;
    let mut attach = None;
    let mut pick = false;
    // The other props it could sit on.
    let id = settings.props[index].id;
    let others: Vec<(u64, String)> = settings
        .props
        .iter()
        .filter(|p| can_attach_to_prop(&settings.props, id, p.id))
        .map(|p| (p.id, p.name.clone()))
        .collect();
    let picking = state.attaching == Some(id);
    let prop = &mut settings.props[index];
    let prop_name = prop.name.clone();
    let was_locked = settings.scene.locked;
    let mut fit = None;
    card_with(
        ui,
        l,
        Head { icon: None, title: &prop_name, line: Some("The prop you picked.") },
        |ui| {
            ui.add_enabled_ui(!was_locked, |ui| {
                if button(ui, l, "Remove").on_hover_text("Takes the prop out of this scene. The file stays with your props.").clicked() {
                    remove = true;
                }
                if button(ui, l, "Duplicate").clicked() {
                    duplicate = true;
                }
            });
            ui.add_space(8.0);
            locked_note(ui, l, was_locked, Locks::Scene);
        },
        |ui| prop_editor(ui, l, prop, info, &others, picking, was_locked, &mut attach, &mut pick, &mut fit),
    );
    if let Some(side) = fit {
        actions.push(Action::FitFingers(id, side));
    }
    if let Some(to) = attach {
        actions.push(Action::AttachProp(id, to));
        state.attaching = None;
    }
    if pick {
        state.attaching = if picking { None } else { Some(id) };
    }

    if duplicate {
        let mut copy = settings.props[index].clone();
        copy.id = settings.next_prop_id();
        copy.name = format!("{} copy", copy.name);
        copy.position[0] += 0.1;
        state.selected_prop = Some(copy.id);
        settings.props.push(copy);
    }
    if remove {
        // What sat on it stays where it is, in the scene.
        for p in settings.props.iter().filter(|p| p.mode == PropMode::OnProp && p.on_prop == id) {
            actions.push(Action::AttachProp(p.id, AttachTarget::Scene));
        }
        settings.props.remove(index);
        state.selected_prop = settings.props.last().map(|p| p.id);
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prop_editor(
    ui: &mut Ui,
    l: &Look,
    prop: &mut PropSettings,
    info: &PanelInfo,
    others: &[(u64, String)],
    picking: bool,
    locked: bool,
    attach: &mut Option<AttachTarget>,
    pick: &mut bool,
    fit: &mut Option<crate::handrig::Side>,
) {
    row(ui, l, "Name", |ui| {
        field(ui, l, &mut prop.name, ui.available_width(), "Name");
    });
    row(ui, l, "Show", |ui| toggle(ui, l, &mut prop.visible));
    if locked {
        ui.label(
            RichText::new("The props are locked: unlock them with the Props button on the picture to move, turn, resize or re-attach them.")
                .color(l.accent)
                .small(),
        );
    }
    ui.add_enabled_ui(!locked, |ui| {
        row_tip(ui, l, "Attached to", "The prop stays where it is when you attach it, then moves with what it's attached to. When the avatar faces you, its left hand is on the right of the picture.", |ui| {
            let label = if picking { "Cancel" } else { "Pick on the picture" };
            if button(ui, l, label)
                .on_hover_text("Then click a body part or another prop on the picture")
                .clicked()
            {
                *pick = true;
            }
            let current = prop.attached_to();
            let text = attach_name(&current, others);
            let mut chosen = current.clone();
            egui::ComboBox::from_id_salt("prop_attach")
                .width(ui.available_width())
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, AttachTarget::Scene, attach_name(&AttachTarget::Scene, others));
                    let common = ["LeftHand", "RightHand", "Head", "Neck", "Chest", "Hips"];
                    for bone in common.iter().map(|b| (*b).to_owned()).chain(
                        info.bones
                            .iter()
                            .filter(|b| !common.contains(&b.as_str()))
                            .cloned(),
                    ) {
                        let to = AttachTarget::Bone(bone);
                        let label = attach_name(&to, others);
                        ui.selectable_value(&mut chosen, to, label);
                    }
                    for (id, _) in others {
                        let to = AttachTarget::Prop(*id);
                        let label = attach_name(&to, others);
                        ui.selectable_value(&mut chosen, to, label);
                    }
                });
            if chosen != current {
                *attach = Some(chosen);
            }
        });
        if picking {
            ui.label(RichText::new("Click a body part or another prop on the picture, or choose Scene here for none.").color(l.accent));
        }
        vec3_row(ui, l, "Position", &mut prop.position, 0.005, " m", 3);
        vec3_row(ui, l, "Rotation", &mut prop.rotation, 0.5, "°", 0);
        log_slider_row(ui, l, "Size", &mut prop.scale, PROP_SCALE.0..=PROP_SCALE.1, "×");
        ui.add_space(4.0 * l.density);
        fold(ui, l, "prop-hands", "Hands and snapping", "How hands hold this prop", |ui| {
            magnet_rows(ui, l, prop);
            grip_rows(ui, l, prop, info, fit);
        });
    });
}

/// How each hand's fingers lie on the prop (see `grip`).
pub(crate) fn grip_rows(ui: &mut Ui, l: &Look, prop: &mut PropSettings, info: &PanelInfo, fit: &mut Option<crate::handrig::Side>) {
    use crate::grip::Preset;
    use crate::handrig::Side;
    let id = prop.id;
    for (side, name) in [(Side::Left, "Left fingers"), (Side::Right, "Right fingers")] {
        let grip = match side {
            Side::Left => &mut prop.grips.left,
            Side::Right => &mut prop.grips.right,
        };
        row(ui, l, name, |ui| {
            if button(ui, l, "Fit fingers")
                .on_hover_text("Closes each finger of this hand until it touches the prop")
                .clicked()
            {
                *fit = Some(side);
            }
            let ready = grip.as_ref().map(Preset::of);
            let text = match ready {
                None => "Automatic",
                Some(None) => "Your own",
                Some(Some(preset)) => preset.name(),
            };
            egui::ComboBox::from_id_salt(("prop_grip", name))
                .width(ui.available_width())
                .selected_text(text)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(grip.is_none(), "Automatic").clicked() {
                        *grip = None;
                    }
                    for preset in Preset::ALL {
                        if ui.selectable_label(ready == Some(Some(preset)), preset.name()).clicked() {
                            *grip = Some(preset.curls());
                        }
                    }
                });
        });
        if let Some((_, _, said)) = info.grip_result.as_ref().filter(|(prop, hand, _)| *prop == id && *hand == side) {
            ui.label(RichText::new(said).color(l.text_faint).small());
        }
        let Some(curls) = grip else { continue };
        for (finger, label) in ["Thumb", "Index", "Middle", "Ring", "Little"].into_iter().enumerate() {
            // One slider closes the whole finger; each joint keeps its
            // share (as "Fit fingers" left it).
            let before = curls[finger].iter().sum::<f32>() / 3.0 * 100.0;
            let mut value = before;
            slider_row(ui, l, &format!("    {label}"), &mut value, 0.0..=100.0, "%", 0);
            let by = (value - before) / 100.0;
            if by.abs() > 1e-4 {
                for joint in &mut curls[finger] {
                    *joint = (*joint + by).clamp(0.0, 1.0);
                }
            }
        }
    }
    note(ui, l, "Automatic closes the fingers onto the prop. Pick a shape to choose it yourself.");
}

/// What the prop is, and what finds its place by itself because of that
/// (see `magnet`).
pub(crate) fn magnet_rows(ui: &mut Ui, l: &Look, prop: &mut PropSettings) {
    use crate::settings::{HandsOn, PropKind};
    let name = |kind: PropKind| match kind {
        PropKind::Auto => "Automatic",
        PropKind::Mouse => "A mouse",
        PropKind::Keyboard => "A keyboard",
        PropKind::Desk => "A desk",
        PropKind::Other => "Something else",
    };
    row(ui, l, "Kind of prop", |ui| {
        let text = match prop.kind {
            PropKind::Auto => format!("Automatic ({})", name(prop.kind()).to_lowercase()),
            kind => name(kind).to_owned(),
        };
        egui::ComboBox::from_id_salt("prop_kind")
            .width(ui.available_width())
            .selected_text(text)
            .show_ui(ui, |ui| {
                for kind in [PropKind::Auto, PropKind::Mouse, PropKind::Keyboard, PropKind::Desk, PropKind::Other] {
                    let label = if kind == PropKind::Auto { "Automatic (from its name)" } else { name(kind) };
                    ui.selectable_value(&mut prop.kind, kind, label);
                }
            });
    });
    if prop.mode == PropMode::Attached {
        note(ui, l, "This prop is attached to the avatar, so it moves with that body part and doesn't snap onto other props.");
        return;
    }
    row_tip(ui, l, "Snap to props", "Drag this prop close above another one and it drops onto that one, then moves with it.", |ui| {
        let mut on = prop.sticks();
        if toggle(ui, l, &mut on).changed() {
            prop.sticks = Some(on);
        }
    });
    row_tip(ui, l, "Resting hands", "Which hands rest on this prop while the webcam doesn't see yours. Automatic puts the right hand on a mouse and the left on a keyboard (both, without a mouse).", |ui| {
        let text = |hands: HandsOn| match hands {
            HandsOn::Auto => "Automatic",
            HandsOn::None => "None",
            HandsOn::Left => "The left hand",
            HandsOn::Right => "The right hand",
            HandsOn::Both => "Both hands",
        };
        egui::ComboBox::from_id_salt("prop_hands")
            .width(ui.available_width())
            .selected_text(text(prop.hands))
            .show_ui(ui, |ui| {
                for hands in [HandsOn::Auto, HandsOn::None, HandsOn::Left, HandsOn::Right, HandsOn::Both] {
                    ui.selectable_value(&mut prop.hands, hands, text(hands));
                }
            });
    });
    row_tip(ui, l, "Follow mouse", "With one hand on this prop, it slides around as your real mouse pointer moves.", |ui| {
        let mut on = prop.slides();
        if toggle(ui, l, &mut on).changed() {
            prop.grips.slides = Some(on);
        }
    });
}

/// What is kept from passing through what.
pub(crate) fn collision_card(ui: &mut Ui, l: &Look, c: &mut crate::settings::CollisionSettings) {
    let head = Head { icon: None, title: "Bumping into things", line: Some("What stops at a prop instead of passing through it.") };
    card_with(ui, l, head, |_| {}, |ui| {
        row_tip(ui, l, "Worn props", "Headphones, hats and the like stop at your desk or monitor. Hardly limits your movement.", |ui| toggle(ui, l, &mut c.worn));
        row_tip(ui, l, "Head and body", "The avatar itself stops at props. An avatar right against its desk can move a lot less.", |ui| toggle(ui, l, &mut c.body));
        row_tip(ui, l, "Arms and hands", "Arms go around props. The avatar's hands can end up away from where yours are.", |ui| toggle(ui, l, &mut c.arms));
        row_tip(ui, l, "Arms and body", "Arms stay out of the avatar's own body. Best left off for very round avatars.", |ui| toggle(ui, l, &mut c.arms_body));
    });
}
