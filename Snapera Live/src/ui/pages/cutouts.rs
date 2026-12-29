//! The Face cutouts page.

use crate::settings::Settings;
use crate::ui::theme::{Look, radius};
use snapera_shared::look::icons::Icon;
use crate::ui::widgets::{Head, card, card_with, fold, note, page_head, row, row_tip, slider_tip, segmented, slider_row, toggle, vec3_row};
use egui::{RichText, Sense, Ui, Vec2};
use crate::ui::panel::{Action, PanelInfo, reset_link};
use crate::ui::pages::body::calibrate_row;

/// Manual cutout positions, relative to the head bone.
pub(crate) fn manual_cutouts(ui: &mut Ui, l: &Look, c: &mut crate::settings::CutoutSettings) {
    let mut reset = false;
    card(
        ui,
        l,
        "Eyes",
        |ui| reset = reset_link(ui, l),
        |ui| {
            slider_row(ui, l, "Spacing", &mut c.eye_spacing, 0.0..=0.5, " m", 3);
            slider_row(ui, l, "Height", &mut c.eye_height, -0.5..=1.0, " m", 3);
            slider_row(ui, l, "Forward", &mut c.eye_forward, -0.5..=1.0, " m", 3);
            slider_row(ui, l, "Size", &mut c.eye_size, 0.005..=0.6, " m", 3);
        },
    );
    if reset {
        let d = crate::settings::CutoutSettings::default();
        c.eye_spacing = d.eye_spacing;
        c.eye_height = d.eye_height;
        c.eye_forward = d.eye_forward;
        c.eye_size = d.eye_size;
    }

    let mut reset = false;
    card(
        ui,
        l,
        "Mouth",
        |ui| reset = reset_link(ui, l),
        |ui| {
            slider_row(ui, l, "Height", &mut c.mouth_height, -0.5..=1.0, " m", 3);
            slider_row(ui, l, "Forward", &mut c.mouth_forward, -0.5..=1.0, " m", 3);
            slider_row(ui, l, "Size", &mut c.mouth_size, 0.005..=0.8, " m", 3);
        },
    );
    if reset {
        let d = crate::settings::CutoutSettings::default();
        c.mouth_height = d.mouth_height;
        c.mouth_forward = d.mouth_forward;
        c.mouth_size = d.mouth_size;
    }
}

pub(crate) fn cutouts_section(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    page_head(ui, l, "Face cutouts", "Shows your real eyes and mouth on the avatar, cut out of the webcam's picture.");
    let tracking_on = settings.tracking.enabled && !settings.camera.off;
    let c = &mut settings.cutouts;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Cutouts), title: "What to show", line: None },
        |_| {},
        |ui| {
            row(ui, l, "Face cutouts", |ui| {
                toggle(ui, l, &mut c.enabled);
                let (dot, note) = if !tracking_on {
                    (l.warn, "Needs the webcam and face tracking on")
                } else if !info.tracking {
                    (l.warn, "Waiting for your face")
                } else {
                    (l.good, "Your face is found")
                };
                ui.painter().circle_filled(
                    ui.cursor().min + Vec2::new(4.0, ui.spacing().interact_size.y / 2.0),
                    3.5,
                    dot,
                );
                ui.add_space(12.0);
                ui.label(RichText::new(note).color(l.text_faint).small());
            });
            row(ui, l, "Your eyes", |ui| toggle(ui, l, &mut c.eyes));
            row(ui, l, "Your mouth", |ui| toggle(ui, l, &mut c.mouth));
            row_tip(ui, l, "Hide the avatar's", "Hides the avatar's own eyes and mouth under yours.", |ui| {
                toggle(ui, l, &mut c.hide_avatar_features)
            });
            // Live crops from the camera, so you can see what is cut out.
            if c.enabled {
                row(ui, l, "Your webcam", |ui| {
                    match info.cutout_previews {
                        Some(previews) if info.tracking => {
                            let h = l.text_size * 3.2;
                            for (texture, size) in previews {
                                let w = h * size.x / size.y.max(1.0);
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                                // Checkerboard-ish base so soft edges read.
                                ui.painter().rect_filled(rect, radius(6.0), l.control_hover);
                                ui.put(
                                    rect,
                                    egui::Image::new(egui::load::SizedTexture::new(
                                        texture,
                                        rect.size(),
                                    ))
                                    .corner_radius(radius(6.0)),
                                );
                            }
                        }
                        _ => {
                            ui.label(
                                RichText::new("Appears once your face is found")
                                    .color(l.text_faint)
                                    .small(),
                            );
                        }
                    }
                });
                calibrate_row(
                    ui,
                    l,
                    crate::calibrate::Kind::Face,
                    info,
                    actions,
                    "Look straight at the webcam for a few seconds, and Snapera centers the cutouts on your eyes and mouth",
                );
            }
        },
    );

    card_with(
        ui,
        l,
        Head { icon: None, title: "Where they go on the avatar", line: None },
        |_| {},
        |ui| {
            row(ui, l, "Placed", |ui| {
                segmented(
                    ui,
                    l,
                    &mut c.auto_place,
                    &[(true, "Automatically"), (false, "By hand")],
                );
            });
            if c.auto_place {
                row(ui, l, "Avatar's face", |ui| {
                    ui.label(
                        RichText::new(if info.cutout_status.is_empty() {
                            "Found once face cutouts are on"
                        } else {
                            info.cutout_status
                        })
                            .color(l.text_faint)
                            .small(),
                    );
                });
                fold(ui, l, "cutout-fine", "Fine-tune", "Place and size", |ui| {
                    vec3_row(ui, l, "Move eyes", &mut c.eye_nudge, 0.001, " m", 3);
                    slider_row(ui, l, "Eye size", &mut c.eye_scale, 0.2..=6.0, "×", 2);
                    vec3_row(ui, l, "Move mouth", &mut c.mouth_nudge, 0.001, " m", 3);
                    slider_row(ui, l, "Mouth size", &mut c.mouth_scale, 0.2..=6.0, "×", 2);
                    note(ui, l, "X moves the eyes apart, or the mouth sideways. Y is up, Z is forward.");
                    if reset_link(ui, l) {
                        c.eye_nudge = [0.0; 3];
                        c.eye_scale = 1.0;
                        c.mouth_nudge = [0.0; 3];
                        c.mouth_scale = 1.0;
                    }
                });
            }
        },
    );

    if !c.auto_place {
        manual_cutouts(ui, l, c);
    }

    let mut reset = false;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Face), title: "What's cut out of your webcam", line: Some("\"Line up cutouts\" does this for you. Adjust here if your eyes or mouth sit off center.") },
        |ui| reset = reset_link(ui, l),
        |ui| {
            slider_row(ui, l, "Eyes inward", &mut c.eye_shift[0], -0.3..=0.3, "", 2);
            slider_row(ui, l, "Eyes up", &mut c.eye_shift[1], -0.3..=0.3, "", 2);
            slider_row(ui, l, "Mouth up", &mut c.mouth_shift, -0.4..=0.4, "", 2);
        },
    );
    if reset {
        c.fit = crate::settings::CutoutFit::default();
        c.eye_shift = [0.0; 2];
        c.mouth_shift = 0.0;
    }

    card_with(
        ui,
        l,
        Head { icon: None, title: "Edges", line: None },
        |_| {},
        |ui| {
            slider_row(ui, l, "Softness", &mut c.feather, 0.0..=1.0, "", 2);
            slider_tip(ui, l, "Extra skin", "How much of your face around the eyes and mouth is shown too.", &mut c.zoom, 0.7..=2.0, "×", 2);
        },
    );
}
