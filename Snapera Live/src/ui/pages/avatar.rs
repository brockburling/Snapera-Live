//! The Avatar page: the library, the avatar's parts, its pose and its
//! animations.

use crate::settings::{AvatarSettings, PoseSettings, Settings};
use snapera_shared::look::icons::Icon;
use crate::ui::bodymap;
use crate::ui::theme::{bold, Look, radius};
use crate::ui::widgets::{Head, button, card_with, chip, danger_button, list_item_room, note, page_head, primary_button, row_tip, slider_row, slider_tip, tabs, toggle, field};
use egui::{Align, Layout, RichText, Ui, Vec2};
use crate::ui::panel::{AvatarTab, AVATAR_FORMATS, AVATAR_NOTE, Action, PanelInfo, PanelState, formats_note, reset_link};

/// The Avatar page.
pub(crate) fn show(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    page_head(ui, l, "Avatar", "Pick your avatar, and change how it looks and stands.");
    tabs(ui, l, &mut state.tabs.avatar, AvatarTab::ALL);
    match state.tabs.avatar {
        AvatarTab::Yours => avatar_section(ui, l, &mut settings.avatar, state, info, actions),
        AvatarTab::PartsFace => {
            parts_card(ui, l, &mut settings.avatar);
            crate::ui::faceshapes::face_shapes_card(ui, l, settings, state, info);
        }
        AvatarTab::PoseMoves => {
            pose_section(ui, l, &mut settings.pose, state, info);
            animations_card(ui, l, state, info, actions);
        }
    }
}

/// The library's animations: play one on the avatar, add one.
pub(crate) fn animations_card(ui: &mut Ui, l: &Look, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    let mut add = false;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Triggers), title: "Animations", line: Some("Moves your avatar can play, by hand or from a trigger.") },
        |ui| add = primary_button(ui, l, "+ Add animation").clicked(),
        |ui| {
            if let Some(problem) = info.clip_problem {
                ui.add(egui::Label::new(RichText::new(problem).color(l.warn).small()).wrap());
            }
            if info.clips.is_empty() {
                note(ui, l, "None yet. Add a .vrma file (VRoid Hub and BOOTH have free ones), or a .glb with an animation in it.");
                return;
            }
            row_tip(ui, l, "Repeat", "Plays the animation over and over until you stop it.", |ui| {
                toggle(ui, l, &mut state.loop_clips);
            });
            for (file, name) in info.clips {
                let playing = info.clip_playing.is_some_and(|(f, _)| f == file);
                ui.horizontal(|ui| {
                    if playing {
                        if button(ui, l, "Stop").clicked() {
                            actions.push(Action::StopAnimation);
                        }
                    } else if button(ui, l, "Play").clicked() {
                        actions.push(Action::PlayAnimation(file.clone(), state.loop_clips));
                    }
                    ui.label(RichText::new(name).color(if playing { l.accent } else { l.text }));
                    if let Some((_, progress)) = info.clip_playing.filter(|_| playing) {
                        ui.add(egui::ProgressBar::new(progress).desired_width(l.text_size * 8.0).desired_height(4.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, l, "Delete").clicked() {
                            state.confirm_remove_clip = Some(file.clone());
                        }
                    });
                });
                if state.confirm_remove_clip.as_deref() == Some(file.as_str()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("Delete {name}? The file goes to the Recycle Bin, and triggers that play this animation stop working.")).color(l.warn));
                        if danger_button(ui, l, "Delete").clicked() {
                            actions.push(Action::RemoveAnimation(file.clone()));
                            state.confirm_remove_clip = None;
                        }
                        if button(ui, l, "Cancel").clicked() {
                            state.confirm_remove_clip = None;
                        }
                    });
                }
            }
            note(ui, l, "While an animation plays, it moves your avatar instead of tracking. Tracking takes over again when it ends.");
        },
    );
    if add {
        actions.push(Action::AddAnimation);
    }
}

pub(crate) fn avatar_section(
    ui: &mut Ui,
    l: &Look,
    avatar: &mut AvatarSettings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let mut remove_file = None;
    let mut renamed = None;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Avatar), title: "Your avatars", line: Some("Click one to use it.") },
        |ui| {
            if button(ui, l, "Refresh").on_hover_text("Look for new avatars in the folder").clicked() {
                actions.push(Action::RefreshLibrary);
            }
            if button(ui, l, "Open folder").clicked() {
                actions.push(Action::OpenAssetsFolder);
            }
            if primary_button(ui, l, "+ Add avatar").clicked() {
                actions.push(Action::AddAvatar);
            }
        },
        |ui| {
            if let Some((good, note)) = info.library_notice {
                ui.label(RichText::new(note).color(if *good { l.good } else { l.warn }).small());
            }
            if let Some(m) = &state.link_message {
                ui.label(RichText::new(m).color(l.text_dim).small());
            }
            if info.avatars.is_empty() {
                ui.label(
                    RichText::new("No avatars yet. Add one with + Add avatar, or look for a free one on the Find more page.")
                        .color(l.text_faint),
                );
            }
            for entry in info.avatars {
                // Being renamed: a name box in place of the row.
                if let Some((file, name)) = &mut state.rename_avatar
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
                            renamed = Some((file.clone(), name.trim().to_owned()));
                        }
                        if button(ui, l, "Cancel").clicked() {
                            done = true;
                        }
                    });
                    if done {
                        state.rename_avatar = None;
                    }
                    continue;
                }
                let selected = avatar.file == entry.file;
                // (An avatar from VRoid Hub stays locked inside Snapera.)
                let locked = crate::locked::is_locked(std::path::Path::new(&entry.file));
                let mut detail = if selected { "In use · ".to_owned() } else { String::new() };
                if locked {
                    detail += "From VRoid Hub · ";
                }
                detail += &file_size(entry.size_kb);
                let item = list_item_room(ui, l, &entry.name, &detail, selected, 196.0);
                // Its buttons, inside the row on the right.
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
                let rename = ui
                    .put(
                        button_rect.translate(Vec2::new(-92.0, 0.0)),
                        egui::Button::new(RichText::new("Rename").small()).corner_radius(radius(l.control_radius)),
                    )
                    .on_hover_text("Renames the avatar and its file. Its saved scenes are kept.");
                if rename.clicked() {
                    state.rename_avatar = Some((entry.file.clone(), entry.name.clone()));
                    state.confirm_remove = None;
                } else if remove.clicked() {
                    state.confirm_remove = Some(entry.file.clone());
                } else if item.clicked() && !selected {
                    avatar.file = entry.file.clone();
                }
                if state.confirm_remove.as_deref() == Some(entry.file.as_str()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Delete {}? The file goes to the Recycle Bin.",
                                entry.name
                            ))
                            .color(l.warn),
                        );
                        if danger_button(ui, l, "Delete").clicked() {
                            remove_file = Some(entry.file.clone());
                            state.confirm_remove = None;
                        }
                        if button(ui, l, "Cancel").clicked() {
                            state.confirm_remove = None;
                        }
                    });
                }
            }
            ui.add_space(4.0);
            formats_note(ui, l, "VRM, FBX, MMD, Unity and more", AVATAR_FORMATS, AVATAR_NOTE);
        },
    );

    if let Some(file) = remove_file {
        actions.push(Action::RemoveAvatar(file));
    }
    if let Some((file, name)) = renamed {
        actions.push(Action::RenameAvatar(file, name));
    }

    card_with(
        ui,
        l,
        Head { icon: None, title: "How this avatar moves and looks", line: Some("Kept for each avatar.") },
        |_| {},
        |ui| {
            row_tip(ui, l, "Turn around", "For an avatar that shows you its back.", |ui| toggle(ui, l, &mut avatar.flipped));
            let percent = |ui: &mut Ui, name: &str, about: &str, value: &mut f32, most: f32| {
                let mut shown = *value * 100.0;
                if slider_tip(ui, l, name, about, &mut shown, 0.0..=most, "%", 0).changed() {
                    *value = shown / 100.0;
                }
            };
            percent(ui, "Head turning", "How far the avatar's head turns when yours does. Lower this if the head pokes through a helmet, hood or collar.", &mut avatar.head_reach, 100.0);
            percent(ui, "Hair and cloth", "How much hair, tails and clothes swing as you move. 0% holds them still, 100% is how the avatar was made.", &mut avatar.sway, 200.0);
            percent(ui, "Shadow", "How dark the shaded side of the avatar is, for avatars with cartoon shading. 100% is how the avatar was made.", &mut avatar.shade, 200.0);
            percent(ui, "Shadow edge", "How sharp the line between light and shadow is: 0% is a soft fade, 200% a hard cartoon line.", &mut avatar.shade_edge, 200.0);
        },
    );
}

/// A file's size, in the unit that reads best.
pub(crate) fn file_size(kb: u64) -> String {
    if kb >= 1024 { format!("{:.1} MB", kb as f64 / 1024.0) } else { format!("{kb} KB") }
}

/// The avatar's parts and its own menu's switches (see `parts`).
pub(crate) fn parts_card(ui: &mut Ui, l: &Look, avatar: &mut AvatarSettings) {
    let parts = crate::parts::current();
    if parts.file != avatar.file || (parts.parts.len() < 2 && parts.toggles.is_empty()) {
        return;
    }
    let mut reset = false;
    let touched = !avatar.toggles.is_empty() || !avatar.parts.is_empty();
    card_with(
        ui,
        l,
        Head { icon: None, title: "Clothes and parts", line: Some("Switch a part off to hide it.") },
        |ui| {
            if touched {
                reset = button(ui, l, "Reset").on_hover_text("Puts every part back to how the avatar was made").clicked();
            }
        },
        |ui| {
            if !parts.toggles.is_empty() {
                ui.label(RichText::new("From the avatar's VRChat menu").color(l.text_faint).small());
                let mut group = "";
                for toggle_of in &parts.toggles {
                    if toggle_of.group != group {
                        group = &toggle_of.group;
                        if !group.is_empty() {
                            let shown = group.split(" / ").map(crate::translate::shown).collect::<Vec<_>>().join(" / ");
                            ui.label(RichText::new(shown).color(l.text_dim).small());
                        }
                    }
                    let mut on = avatar.toggles.get(&toggle_of.name).copied().unwrap_or(toggle_of.starts_on);
                    ui.horizontal(|ui| {
                        if toggle(ui, l, &mut on).changed() {
                            avatar.toggles.insert(toggle_of.name.clone(), on);
                        }
                        ui.label(RichText::new(crate::translate::shown(&toggle_of.name)).color(l.text));
                    });
                }
                ui.add_space(6.0);
            }
            // What's shown now: as it came, as the switches leave it, as
            // set by hand.
            let (shown, _) = crate::parts::wanted(&parts, &avatar.toggles, &avatar.parts);
            if !parts.toggles.is_empty() {
                note(ui, l, "Every part");
            }
            for (name, _) in &parts.parts {
                let mut on = shown.get(name).copied().unwrap_or(true);
                ui.horizontal(|ui| {
                    if toggle(ui, l, &mut on).changed() {
                        avatar.parts.insert(name.clone(), on);
                    }
                    ui.label(RichText::new(crate::translate::shown(name)).color(l.text));
                });
            }
        },
    );
    if reset {
        avatar.toggles.clear();
        avatar.parts.clear();
    }
}

pub(crate) fn pose_section(
    ui: &mut Ui,
    l: &Look,
    pose: &mut PoseSettings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    // The pose belongs to the scene, like the avatar's position.
    ui.horizontal_wrapped(|ui| {
        note(ui, l, "The pose is saved with the scene.");
        if info.scene_dirty {
            chip(ui, l, l.warn, "Unsaved changes in the scene");
        }
    });
    ui.add_space(4.0);
    let mut reset = false;
    card_with(
        ui,
        l,
        Head { icon: None, title: "Quick pose", line: Some("How your avatar stands when nothing else moves it.") },
        |ui| reset = reset_link(ui, l),
        |ui| {
            slider_row(ui, l, "Arms down", &mut pose.arms_down, 0.0..=90.0, "°", 0);
            slider_row(
                ui,
                l,
                "Arms forward",
                &mut pose.arms_forward,
                -30.0..=90.0,
                "°",
                0,
            );
            slider_row(
                ui,
                l,
                "Elbow bend",
                &mut pose.elbow_bend,
                0.0..=140.0,
                "°",
                0,
            );
            slider_row(ui, l, "Lean", &mut pose.lean, -30.0..=30.0, "°", 0);
            slider_row(
                ui,
                l,
                "Body turn",
                &mut pose.body_turn,
                -45.0..=45.0,
                "°",
                0,
            );
        },
    );
    if reset {
        let bones = std::mem::take(&mut pose.bones);
        *pose = PoseSettings {
            bones,
            ..PoseSettings::default()
        };
    }

    let has_edits = !pose.bones.is_empty();
    let mut clear = false;

    card_with(
        ui,
        l,
        Head { icon: None, title: "Pose each joint", line: Some("Click a joint, then turn it with the sliders.") },
        |ui| {
            if has_edits {
                clear = reset_link(ui, l);
            }
        },
        |ui| {
            if info.bones.is_empty() {
                ui.label(RichText::new("Waiting for the avatar to load…").color(l.text_faint));
                return;
            }
            if !info.bones.contains(&state.selected_bone) {
                state.selected_bone = info
                    .bones
                    .iter()
                    .find(|b| b.as_str() == "LeftUpperArm")
                    .unwrap_or(&info.bones[0])
                    .clone();
            }
            bodymap::body_map(ui, l, &mut state.selected_bone, info.bones, &pose.bones);
            bodymap::head_chips(ui, l, &mut state.selected_bone, info.bones, &pose.bones);
            bodymap::finger_grid(ui, l, &mut state.selected_bone, info.bones, &pose.bones);
            ui.add_space(4.0);

            let bone = state.selected_bone.clone();
            let mirror = bodymap::mirror_name(&bone).filter(|m| info.bones.contains(m));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(pretty_bone(&bone))
                        .font(bold(l.text_size * 1.1))
                        .color(l.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, l, "Reset this joint").clicked() {
                        pose.bones.remove(&bone);
                        if state.mirror_edits
                            && let Some(m) = &mirror
                        {
                            pose.bones.remove(m);
                        }
                    }
                    if mirror.is_some() {
                        ui.label(RichText::new("Both sides").color(l.text_dim));
                        toggle(ui, l, &mut state.mirror_edits)
                            .on_hover_text("Apply the same change to the other side, mirrored");
                    }
                });
            });
            let mut values = pose.bones.get(&bone).copied().unwrap_or([0.0; 3]);
            let mut changed = false;
            for (i, axis) in ["Tilt", "Turn", "Roll"].into_iter().enumerate() {
                changed |=
                    slider_row(ui, l, axis, &mut values[i], -180.0..=180.0, "°", 0).changed();
            }
            if changed {
                let mut set = |name: &str, v: [f32; 3]| {
                    if v == [0.0; 3] {
                        pose.bones.remove(name);
                    } else {
                        pose.bones.insert(name.to_owned(), v);
                    }
                };
                set(&bone, values);
                if state.mirror_edits
                    && let Some(m) = &mirror
                {
                    set(m, bodymap::mirror_values(values));
                }
            }
            bodymap::edited_chips(ui, l, &mut state.selected_bone, &pose.bones);
        },
    );
    if clear {
        pose.bones.clear();
    }
}

pub fn pretty_bone(name: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for c in name.chars() {
        if c.is_uppercase() || words.is_empty() {
            words.push(String::new());
        }
        let word = words.last_mut().expect("just added");
        word.extend(c.to_lowercase());
    }
    // A finger's joints by where they are, as in the hand picker: "distal"
    // says nothing to most people.
    if let Some(finger @ ("thumb" | "index" | "middle" | "ring" | "little")) = words.get(1).map(String::as_str)
        && let Some(place) = match words.get(2).map(String::as_str) {
            Some("metacarpal" | "proximal") => Some("base"),
            Some("intermediate") => Some("middle"),
            Some("distal") => Some("tip"),
            _ => None,
        }
    {
        let finger = if finger == "thumb" { "thumb".to_owned() } else { format!("{finger} finger") };
        words.truncate(1);
        words.extend([finger, place.to_owned()]);
    }
    let text = words.join(" ");
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
