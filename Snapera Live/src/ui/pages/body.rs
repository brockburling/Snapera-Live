//! The Face and body page: the webcam, face, voice, hands, and phone and VR
//! tracking.

use crate::settings::{Settings, CameraSettings, MouthShape, PixelFormat, TrackingSettings, VoiceMode, VoiceSettings};
use snapera_shared::look::icons::Icon;
use crate::ui::theme::{Look, radius};
use crate::ui::widgets::{Head, button, card_with, chip, fold, note, page_head, primary_button, row, row_tip, segmented, slider_row, slider_tip, tabs, toggle, field};
use egui::{RichText, Sense, Ui, Vec2};
use crate::ui::panel::{BodyTab, PanelState, Action, MicView, PanelInfo, RESOLUTIONS, meter, preview_image, reset_link, voice_meter};

/// A headset through SteamVR, and trackers through VMC (see
/// `crate::steamvr` and `crate::remote`).
pub(crate) fn vr_cards(ui: &mut Ui, l: &Look, r: &mut crate::remote::RemoteSettings, info: &PanelInfo) {
    let head = Head { icon: None, title: "VR headset", line: Some("Your headset moves the avatar's head, and the controllers its hands.") };
    card_with(ui, l, head, |_| {}, |ui| {
        row(ui, l, "Use my headset", |ui| toggle(ui, l, &mut r.steamvr));
        if r.steamvr {
            if !info.remote_notes.2.is_empty() {
                ui.label(RichText::new(info.remote_notes.2).color(l.accent));
            }
            row_tip(ui, l, "Straight ahead", "Look straight ahead, then click.", |ui| {
                if button(ui, l, "I'm facing forward").clicked() {
                    crate::steamvr::recenter();
                }
            });
        }
        note(ui, l, "Start SteamVR first and put the headset on. Snapera shows nothing inside the headset.");
        fold(ui, l, "headsets", "Which headsets work?", "Any that runs SteamVR", |ui| {
            note(ui, l, "Valve Index, HTC Vive, Meta Quest (with Link, Air Link, Steam Link or Virtual Desktop), Oculus Rift, Windows Mixed Reality, Pico, and Apple Vision Pro with ALVR. Your mouth follows the microphone. For waist and foot trackers, use Other tracking programs.");
        });
    });
    let head = Head { icon: None, title: "Other tracking programs", line: Some("VSeeFace, Warudo, SlimeVR, mocap suits and others that use VMC.") };
    card_with(ui, l, head, |_| {}, |ui| {
        row_tip(ui, l, "Receive", "Another program moves your avatar. In that program, turn on sending with VMC to this computer.", |ui| toggle(ui, l, &mut r.vmc_in));
        if r.vmc_in {
            row_tip(ui, l, "Port", "The same number as in the other program. Most use 39539.", |ui| {
                ui.add(egui::DragValue::new(&mut r.vmc_in_port).range(1024..=65535).speed(0.0));
            });
            if !info.remote_notes.0.is_empty() {
                ui.label(RichText::new(info.remote_notes.0).color(l.accent));
            }
        }
        row_tip(ui, l, "Send", "Snapera sends your avatar's movements to another program.", |ui| toggle(ui, l, &mut r.vmc_out));
        if r.vmc_out {
            row(ui, l, "Send to", |ui| {
                field(ui, l, &mut r.vmc_out_to, l.text_size * 13.0, "127.0.0.1:39540");
            });
        }
    });
}

/// The phone's face in place of the webcam's (see `crate::remote`), and the
/// mirror switch it shares with VR.
pub(crate) fn iphone_card(ui: &mut Ui, l: &Look, r: &mut crate::remote::RemoteSettings, info: &PanelInfo) {
    let head = Head { icon: Some(Icon::Phone), title: "iPhone face tracking", line: Some("Your iPhone or iPad follows your face in place of the webcam.") };
    card_with(ui, l, head, |_| {}, |ui| {
        row(ui, l, "Use my phone", |ui| toggle(ui, l, &mut r.iphone));
        if r.iphone {
            row_tip(ui, l, "Phone's address", "The iFacialMocap app shows this at the top of its screen.", |ui| {
                field(ui, l, &mut r.iphone_address, l.text_size * 13.0, "192.168.1.23");
            });
            if !info.remote_notes.1.is_empty() {
                ui.label(RichText::new(info.remote_notes.1).color(l.accent));
            }
        }
        note(ui, l, "Needs Face ID and the iFacialMocap app, on the same Wi-Fi as this PC. If Windows asks, let Snapera through the firewall. The webcam still follows your hands.");
        row_tip(ui, l, "Swap sides", "For when left and right come out the wrong way round. Also works for VR and other programs.", |ui| toggle(ui, l, &mut r.mirror));
    });
}

/// The Face and body page: the webcam, then a tab each for the face, the
/// voice, the hands and body, and trackers other than the webcam.
pub(crate) fn show(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    page_head(ui, l, "Face and body", "How your avatar follows your face, your voice and your hands.");
    webcam_card(ui, l, &mut settings.camera, info, actions);
    tabs(ui, l, &mut state.tabs.body, BodyTab::ALL);
    match state.tabs.body {
        BodyTab::PhoneVr => {
            iphone_card(ui, l, &mut settings.remote, info);
            vr_cards(ui, l, &mut settings.remote, info);
        }
        tab => tracking_section(ui, l, settings, tab, info, actions),
    }
}

/// The webcam: which one, whether it's on, and what it sees.
pub(crate) fn webcam_card(
    ui: &mut Ui,
    l: &Look,
    camera: &mut CameraSettings,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    const NONE: &str = "None (webcam off)";
    let line = if camera.off {
        "Off, so nothing is tracked.".to_owned()
    } else if info.camera_fps > 0.5 {
        format!("Giving {:.0} pictures a second.", info.camera_fps)
    } else {
        info.camera_status.to_owned()
    };
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Webcam), title: "Webcam", line: Some(&line) },
        |ui| {
            if button(ui, l, "Refresh").on_hover_text("Look for webcams again").clicked() {
                actions.push(Action::RefreshCameras);
            }
        },
        |ui| {
            row(ui, l, "Webcam", |ui| {
                let name = if camera.off {
                    NONE.to_owned()
                } else {
                    info.camera_selected
                        .and_then(|i| info.cameras.get(i))
                        .cloned()
                        .unwrap_or_else(|| "No webcam found".to_owned())
                };
                egui::ComboBox::from_id_salt("camera_device")
                    .width(ui.available_width())
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(camera.off, NONE).clicked() {
                            camera.off = true;
                        }
                        for (i, cam) in info.cameras.iter().enumerate() {
                            let selected = !camera.off && info.camera_selected == Some(i);
                            if ui.selectable_label(selected, cam).clicked() {
                                camera.off = false;
                                camera.device = i as u32;
                                camera.device_name = cam.clone();
                            }
                        }
                    });
            });
            row(ui, l, "See what it sees", |ui| {
                toggle(ui, l, &mut camera.show_preview).on_hover_text(
                    "Shows the webcam's picture here. Off, it's hidden, so it isn't seen if you stream this window.",
                );
                if camera.show_preview {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Mirror").color(l.text_dim));
                    toggle(ui, l, &mut camera.mirror_preview);
                }
            });
            if camera.show_preview {
                preview_image(ui, l, camera.mirror_preview, info);
            }
            fold(ui, l, "webcam-more", "More webcam settings", "Size, speed, format", |ui| {
                row(ui, l, "Resolution", |ui| {
                    let current = RESOLUTIONS
                        .iter()
                        .find(|(w, h, _)| (*w, *h) == (camera.width, camera.height))
                        .map_or_else(|| format!("{} × {}", camera.width, camera.height), |(_, _, n)| (*n).to_owned());
                    egui::ComboBox::from_id_salt("camera_res")
                        .width(ui.available_width())
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for (w, h, name) in RESOLUTIONS {
                                if ui.selectable_label((camera.width, camera.height) == (w, h), name).clicked() {
                                    camera.width = w;
                                    camera.height = h;
                                }
                            }
                        });
                });
                row(ui, l, "Frame rate", |ui| {
                    segmented(ui, l, &mut camera.fps, &[(15, "15"), (24, "24"), (30, "30"), (60, "60")]);
                });
                row(ui, l, "Format", |ui| {
                    let options: Vec<(PixelFormat, &str)> = PixelFormat::ALL.iter().map(|f| (*f, f.label())).collect();
                    segmented(ui, l, &mut camera.format, &options);
                });
                row(ui, l, "Status", |ui| {
                    ui.add(egui::Label::new(RichText::new(info.camera_status).color(l.text_faint)).wrap());
                });
            });
        },
    );
}

pub(crate) fn tracking_section(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    tab: BodyTab,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let cutouts_on = settings.cutouts.enabled;
    let tracking = &mut settings.tracking;
    let voice = &mut settings.voice;
    let mut reset = false;
    match tab {
        BodyTab::Face => {
            let head = Head { icon: Some(Icon::Face), title: "Face tracking", line: Some("Your avatar copies how you move your head and face.") };
            card_with(ui, l, head, |ui| reset = reset_link(ui, l), |ui| {
                row(ui, l, "Follow my face", |ui| {
                    toggle(ui, l, &mut tracking.enabled);
                    if tracking.enabled {
                        let (dot, text) = if info.tracking || info.other_face { (l.good, "Found") } else { (l.warn, "Looking for your face…") };
                        chip(ui, l, dot, text);
                    }
                });
                row_tip(
                    ui,
                    l,
                    "Line up",
                    "Sit the way you usually do and look at your screen with your mouth closed, then click. Do this again whenever the avatar looks off to one side. The C key does the same.",
                    |ui| {
                        if primary_button(ui, l, "Line up my face").clicked() {
                            actions.push(Action::Recalibrate);
                        }
                    },
                );
                slider_tip(ui, l, "Head movement", "How far the avatar's head moves when yours does. 1× is the same as you.", &mut tracking.head_strength, 0.0..=1.5, "×", 2);
                slider_tip(ui, l, "Smoothness", "Higher hides small shakes, but the avatar reacts a little later.", &mut tracking.smoothing, 0.0..=1.0, "", 2);
            });
            let head = Head { icon: Some(Icon::Eye), title: "Eyes and mouth", line: Some("The bars show what Snapera sees you do.") };
            card_with(ui, l, head, |_| {}, |ui| {
                if cutouts_on {
                    ui.add(egui::Label::new(RichText::new("Face cutouts are on, so your real eyes and mouth show instead of the avatar's.").color(l.accent)).wrap());
                }
                row(ui, l, "Blinking", |ui| meter(ui, l, info.blink_level));
                slider_tip(ui, l, "Blink strength", "Raise this if the avatar's eyes don't close all the way when you blink.", &mut tracking.blink_gain, 0.2..=3.0, "×", 2);
                row(ui, l, "Mouth", |ui| meter(ui, l, info.mouth_level));
                slider_tip(ui, l, "Mouth strength", "Raise this if the bar hardly moves when you talk.", &mut tracking.mouth_gain, 0.2..=4.0, "×", 2);
                fold(ui, l, "mouth-more", "More mouth settings", "How the mouth opens", |ui| {
                    slider_tip(ui, l, "Open wider", "For an avatar whose mouth barely opens even when the bar is full.", &mut tracking.mouth_range, 1.0..=3.0, "×", 2);
                    row(ui, l, "Mouth opens", |ui| {
                        segmented(ui, l, &mut tracking.mouth_shape, &[(MouthShape::A, "Wide"), (MouthShape::O, "Round"), (MouthShape::Both, "Both")]);
                    });
                    row_tip(ui, l, "Follow my lips", "A wide mouth makes an \"ee\", a pursed one an \"oo\".", |ui| toggle(ui, l, &mut tracking.mouth_follows_shape));
                });
            });
            let head = Head { icon: None, title: "Expressions", line: Some("Works when your avatar was made with these expressions.") };
            card_with(ui, l, head, |_| {}, |ui| {
                let (brow, smile, gaze) = info.face_levels;
                let [has_brows, has_smile, has_eyes] = info.face_shows;
                let missing = |ui: &mut Ui, has: bool, what: &str| {
                    if !has {
                        note(ui, l, what);
                    }
                };
                row(ui, l, "Eyebrows", |ui| {
                    toggle(ui, l, &mut tracking.brows);
                    // (Middle: at rest.)
                    meter(ui, l, (brow + 1.0) / 2.0);
                });
                missing(ui, has_brows, "This avatar can't move its eyebrows.");
                row(ui, l, "Smile", |ui| {
                    toggle(ui, l, &mut tracking.smile);
                    meter(ui, l, smile);
                });
                missing(ui, has_smile, "This avatar can't smile with just the mouth.");
                row(ui, l, "Where I look", |ui| {
                    toggle(ui, l, &mut tracking.gaze);
                    meter(ui, l, (gaze.0 + 1.0) / 2.0);
                });
                missing(ui, has_eyes, "This avatar's eyes can't turn.");
                row_tip(ui, l, "Small details", "A crooked smile, a frown, wide eyes. From an iPhone also cheeks and tongue.", |ui| toggle(ui, l, &mut tracking.fine));
                fold(ui, l, "face-more", "More expression settings", "Strengths", |ui| {
                    slider_tip(ui, l, "Strength", "How strongly eyebrows, smile and small details show.", &mut tracking.face_gain, 0.2..=3.0, "×", 2);
                    slider_tip(ui, l, "Eye strength", "How far the avatar's eyes turn when yours do.", &mut tracking.gaze_gain, 0.2..=3.0, "×", 2);
                    row(ui, l, "Up and down", |ui| meter(ui, l, (gaze.1 + 1.0) / 2.0));
                });
            });
        }
        BodyTab::Voice => voice_card(ui, l, voice, info, actions),
        BodyTab::HandsBody => {
            let head = Head { icon: Some(Icon::Hands), title: "Hands", line: Some("Hold your hands up to the webcam, and the avatar's arms and fingers follow.") };
            card_with(ui, l, head, |_| {}, |ui| {
                row(ui, l, "Follow my hands", |ui| {
                    toggle(ui, l, &mut tracking.hands);
                    if tracking.hands {
                        let (dot, text) = match info.hands_seen {
                            [true, true] => (l.good, "Both hands found"),
                            [true, false] => (l.good, "Left hand found"),
                            [false, true] => (l.good, "Right hand found"),
                            [false, false] => (l.text_faint, "No hands in view"),
                        };
                        chip(ui, l, dot, text);
                    }
                });
                if tracking.hands {
                    row(ui, l, "Fingers", |ui| toggle(ui, l, &mut tracking.hand_fingers));
                    row_tip(ui, l, "Swap hands", "For when the wrong arm moves.", |ui| toggle(ui, l, &mut tracking.hands_swap));
                    calibrate_row(
                        ui,
                        l,
                        crate::calibrate::Kind::Hands,
                        info,
                        actions,
                        "Hold both hands up beside your face, then reach toward the webcam",
                    );
                    fold(ui, l, "fine-tune-hands", "More hand settings", "Reach and position", |ui| {
                        slider_tip(ui, l, "Reach", "How far the avatar's arms go when you reach out.", &mut tracking.hand_reach, 0.5..=1.6, "×", 2);
                        slider_row(ui, l, "Side to side", &mut tracking.hand_range[0], 0.3..=2.5, "×", 2);
                        slider_row(ui, l, "Up and down", &mut tracking.hand_range[1], 0.3..=2.5, "×", 2);
                        slider_row(ui, l, "To the webcam", &mut tracking.hand_range[2], 0.3..=2.5, "×", 2);
                        note(ui, l, "Move both hands, measured in the avatar's arm lengths:");
                        slider_row(ui, l, "Farther apart", &mut tracking.hand_offset[0], -0.5..=0.5, "", 2);
                        slider_row(ui, l, "Higher", &mut tracking.hand_offset[1], -0.5..=0.5, "", 2);
                        slider_row(ui, l, "Forward", &mut tracking.hand_offset[2], -0.5..=0.5, "", 2);
                        if reset_link(ui, l) {
                            tracking.hand_reach = 1.0;
                            tracking.hand_range = [1.0; 3];
                            tracking.hand_offset = [0.0; 3];
                        }
                    });
                }
            });
            let head = Head { icon: None, title: "Mouse and keyboard", line: Some("How the avatar's hands use the ones on its desk.") };
            card_with(ui, l, head, |_| {}, |ui| {
                row_tip(
                    ui,
                    l,
                    "Copy my mouse",
                    "The avatar's mouse moves when yours does, in games too. Snapera only reads the movement, never clicks or keys.",
                    |ui| toggle(ui, l, &mut tracking.mouse_moves),
                );
                if tracking.mouse_moves {
                    slider_tip(ui, l, "In games", "How far the avatar's mouse moves while a game hides your pointer.", &mut tracking.game_mouse, 0.2..=5.0, "×", 2);
                }
                slider_tip(
                    ui,
                    l,
                    "Snap distance",
                    "How close your tracked hand has to be before the avatar's snaps onto its mouse or keyboard. 0 never snaps while the webcam sees your hand.",
                    &mut tracking.hand_snap,
                    0.0..=0.6,
                    "",
                    2,
                );
            });
            let head = Head { icon: Some(Icon::Avatar), title: "Body", line: Some("The avatar leans and turns along with your head.") };
            card_with(ui, l, head, |_| {}, |ui| {
                row(ui, l, "Move the body", |ui| toggle(ui, l, &mut tracking.body));
                slider_row(ui, l, "How far", &mut tracking.body_gain, 0.2..=3.0, "×", 2);
                row_tip(ui, l, "Hands stay put", "The avatar's hands stay on its mouse and keyboard while the body leans.", |ui| toggle(ui, l, &mut tracking.body_hands_stay));
            });
            let head = Head { icon: None, title: "When you sit still", line: Some("Small movements, so your avatar never looks frozen.") };
            card_with(ui, l, head, |_| {}, |ui| {
                row(ui, l, "Breathing", |ui| toggle(ui, l, &mut tracking.idle_breathing));
                row_tip(ui, l, "When I'm away", "While the webcam doesn't see you, the avatar looks around and blinks by itself.", |ui| toggle(ui, l, &mut tracking.idle_away));
                slider_row(ui, l, "How much", &mut tracking.idle_strength, 0.0..=2.0, "×", 2);
            });
        }
        BodyTab::PhoneVr => {}
    }
    if reset {
        let enabled = tracking.enabled;
        *tracking = TrackingSettings {
            enabled,
            ..TrackingSettings::default()
        };
    }
}

/// Microphone lip sync: the mouth follows your voice.
pub(crate) fn voice_card(ui: &mut Ui, l: &Look, voice: &mut VoiceSettings, info: &PanelInfo, actions: &mut Vec<Action>) {
    const DEFAULT: &str = "Default microphone";
    let mic = &info.mic;
    let mut reset = false;
    card_with(
        ui,
        l,
        Head {
            icon: Some(Icon::Voice),
            title: "Voice",
            line: Some("Your avatar's mouth follows your voice through the microphone."),
        },
        |ui| reset = reset_link(ui, l),
        |ui| {
            row_tip(ui, l, "Follow my voice", "Keeps the mouth moving when the webcam can't see your face well. Turns face cutouts off.", |ui| {
                toggle(ui, l, &mut voice.enabled);
                if voice.enabled {
                    ui.add(egui::Label::new(RichText::new(mic.status).color(l.text_faint)).wrap());
                }
            });
            row(ui, l, "Microphone", |ui| {
                if button(ui, l, "Refresh").clicked() {
                    actions.push(Action::RefreshMicrophones);
                }
                let name = if voice.device.is_empty() { DEFAULT } else { voice.device.as_str() };
                egui::ComboBox::from_id_salt("voice_device")
                    .width(ui.available_width())
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(voice.device.is_empty(), DEFAULT).clicked() {
                            voice.device.clear();
                        }
                        for name in mic.devices {
                            if ui.selectable_label(voice.device == *name, name).clicked() {
                                voice.device.clone_from(name);
                            }
                        }
                    });
            });
            if !voice.enabled {
                note(ui, l, "The sound is only measured on this PC. Nothing is recorded or sent anywhere.");
                return;
            }
            row_tip(ui, l, "Loudness", "The mouth moves once the bar passes the line. Keep the line just above how loud your room is.", |ui| {
                voice_meter(ui, l, mic.db, voice.gate_db, mic.level > 0.0);
            });
            row_tip(ui, l, "Ignore noise", "Stay quiet for two seconds, then click: Snapera sets the line just above your room's noise.", |ui| {
                if button(ui, l, "Measure my room").clicked() {
                    actions.push(Action::VoiceGateFromRoom);
                }
            });
            row(ui, l, "Mouth follows", |ui| {
                let modes = [(VoiceMode::WithCamera, "Both"), (VoiceMode::VoiceOnly, "Voice"), (VoiceMode::FaceLost, "Voice as backup")];
                segmented(ui, l, &mut voice.mode, &modes).on_hover_text(
                    "Both: the webcam and your voice together.\nVoice: your voice alone.\nVoice as backup: only while the webcam can't see your face.",
                );
            });
            slider_tip(ui, l, "Strength", "How far the mouth opens for your voice.", &mut voice.sensitivity, 0.3..=3.0, "×", 2);
            fold(ui, l, "voice-more", "More voice settings", "Mouth shapes", |ui| {
                slider_tip(ui, l, "Noise line", "Sounds quieter than this don't move the mouth.", &mut voice.gate_db, -70.0..=-15.0, " dB", 0);
                row_tip(ui, l, "Vowel shapes", "The mouth takes a different shape for A, I, U, E and O.", |ui| {
                    toggle(ui, l, &mut voice.vowels);
                    if voice.vowels {
                        vowel_bars(ui, l, mic);
                    }
                });
                row_tip(ui, l, "Consonants", "The mouth closes on \"p\" and \"b\", and narrows on \"s\" and \"f\".", |ui| toggle(ui, l, &mut voice.consonants));
                if voice.vowels {
                    let missing = mic.vowel_shapes.iter().filter(|has| !**has).count();
                    match missing {
                        0 => {}
                        5 => note(ui, l, "This avatar has no mouth shapes, so its mouth can't move."),
                        _ => note(ui, l, "This avatar doesn't have every vowel, so Snapera uses the closest one."),
                    }
                }
            });
        },
    );
    if reset {
        *voice = VoiceSettings {
            enabled: voice.enabled,
            device: std::mem::take(&mut voice.device),
            ..VoiceSettings::default()
        };
    }
}

/// Five small bars: how much the voice sounds like each vowel right now.
pub(crate) fn vowel_bars(ui: &mut Ui, l: &Look, mic: &MicView) {
    let h = (l.text_size * 1.3).round();
    let bar = (l.text_size * 0.7).round();
    let gap = (l.text_size * 0.95).round();
    let (rect, _) = ui.allocate_exact_size(Vec2::new((bar + gap) * 5.0, h), Sense::hover());
    let font = egui::FontId::proportional(l.text_size * 0.72);
    for (i, name) in ["A", "I", "U", "E", "O"].into_iter().enumerate() {
        let x = rect.left() + (bar + gap) * i as f32;
        let has = mic.vowel_shapes[i];
        let track = egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(bar, h));
        ui.painter().rect_filled(track, radius(3.0), l.control_hover);
        let amount = (mic.vowels[i] * mic.level.min(1.0) * 1.5).clamp(0.0, 1.0);
        if amount > 0.01 {
            let fill = egui::Rect::from_min_max(
                egui::pos2(x, track.bottom() - h * amount),
                track.right_bottom(),
            );
            ui.painter().rect_filled(fill, radius(3.0), if has { l.accent } else { l.text_faint });
        }
        ui.painter().text(
            egui::pos2(track.right() + 2.0, track.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            font.clone(),
            if has { l.text_dim } else { l.text_faint },
        );
    }
}

/// Calibrate's button, or what to do while it runs, and what came of it.
pub(crate) fn calibrate_row(ui: &mut Ui, l: &Look, kind: crate::calibrate::Kind, info: &PanelInfo, actions: &mut Vec<Action>, about: &str) {
    row(ui, l, "Line up", |ui| match info.calibrating {
        Some((running, text, done)) if running == kind => {
            ui.vertical(|ui| {
                ui.label(RichText::new(text).color(l.accent));
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(220.0), 4.0), Sense::hover());
                ui.painter().rect_filled(rect, radius(2.0), l.control_hover);
                let mut filled = rect;
                filled.set_width(rect.width() * done.clamp(0.0, 1.0));
                ui.painter().rect_filled(filled, radius(2.0), l.accent);
                ui.ctx().request_repaint();
                if button(ui, l, "Stop").clicked() {
                    actions.push(Action::CalibrateStop);
                }
            });
        }
        Some(_) => {
            ui.label(RichText::new("Finish the other lining up first").color(l.text_faint).small());
        }
        None => {
            if button(ui, l, match kind { crate::calibrate::Kind::Hands => "Line up my hands", crate::calibrate::Kind::Face => "Line up cutouts" }).clicked() {
                actions.push(Action::Calibrate(kind));
            }
            let text = match &info.calibrated {
                Some((done, text)) if *done == kind => text.as_str(),
                _ => about,
            };
            ui.label(RichText::new(text).color(l.text_faint).small());
        }
    });
}
