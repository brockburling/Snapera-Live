//! The Output page: where the output goes, its quality and speed.

use crate::settings::{OutputSettings, OutputTo, RenderScale, Settings, Upscaler};
use snapera_shared::look::icons::Icon;
use crate::ui::theme::{bold, Look};
use crate::ui::widgets::{Head, button, card_with, chip, fold, note, page_head, primary_button, row, row_tip, segmented, slider_row, slider_tip, toggle, pick as pick_one};
use egui::{RichText, Ui};
use crate::ui::panel::{Action, OUTPUT_SIZES, PanelInfo, PanelState, reset_link};

/// "Snapera Camera": a webcam any app can pick, showing the output.
pub(crate) fn virtual_camera_card(
    ui: &mut Ui,
    l: &Look,
    output: &mut OutputSettings,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let v = &info.vcam;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Webcam), title: "Snapera Camera", line: Some("Pick Snapera Camera as your webcam in Discord, Zoom, Teams, OBS or a browser.") },
        |_| {},
        |ui| {
            row(ui, l, "On", |ui| {
                ui.add_enabled_ui(v.supported && v.installed, |ui| {
                    toggle(ui, l, &mut output.virtual_camera);
                });
                let (dot, text) = if !v.supported {
                    (l.text_faint, "Needs Windows 11")
                } else if v.busy {
                    (l.accent, "Working…")
                } else if v.in_use {
                    (l.good, "In use by an app")
                } else if v.running {
                    (l.good, "Ready")
                } else if !v.installed {
                    (l.text_faint, "Not installed")
                } else {
                    (l.text_faint, "Off")
                };
                chip(ui, l, dot, text);
            });
            // The chip already says "Not installed" / "Off".
            let redundant = ["Not installed yet", "Turned off"].contains(&v.message.as_str());
            if !v.message.is_empty() && !redundant {
                ui.label(RichText::new(&v.message).color(l.text_faint).small());
            }
            if let Some(problem) = &v.problem {
                ui.add(egui::Label::new(RichText::new(problem).color(l.warn).small()).wrap());
            }
            if v.supported {
                ui.horizontal(|ui| {
                    if v.installed {
                        if button(ui, l, "Reinstall")
                            .on_hover_text("Repairs Snapera Camera. Windows asks for permission.")
                            .clicked()
                        {
                            actions.push(Action::InstallCamera(true));
                        }
                        if button(ui, l, "Uninstall").clicked() {
                            actions.push(Action::InstallCamera(false));
                        }
                    } else {
                        let r = ui.add_enabled_ui(!v.busy, |ui| {
                            primary_button(ui, l, "Install Snapera Camera")
                        });
                        if r.inner
                            .on_hover_text("One time only. Windows asks for permission.")
                            .clicked()
                        {
                            actions.push(Action::InstallCamera(true));
                        }
                    }
                    if button(ui, l, "Open log").on_hover_text("What Snapera Camera has been doing, to send with a problem report").clicked() {
                        actions.push(Action::OpenCameraLog);
                    }
                });
            }
        },
    );
}

/// The Spout2 plugin for OBS: whether it's there, a link to it, and
/// installing it from here once the user has said yes.
pub(crate) fn obs_plugin_rows(ui: &mut Ui, l: &Look, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    use crate::obs_plugin::{Install, PAGE_URL, VERSION};
    let (installed, install) = &info.obs_plugin;
    let say = |ui: &mut Ui, text: &str, color: egui::Color32| {
        ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
    };
    row(ui, l, "OBS plugin", |ui| {
        let (dot, text) = match (installed, install) {
            (_, Install::Downloading) => (l.accent, "Downloading…"),
            (true, _) => (l.good, "Installed"),
            (false, Install::Started) => (l.accent, "Installer open"),
            (false, _) => (l.text_faint, "Not found"),
        };
        chip(ui, l, dot, text);
        if button(ui, l, "Website").on_hover_text(PAGE_URL).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(PAGE_URL));
        }
        let busy = *install == Install::Downloading;
        let label = if *installed { "Reinstall" } else { "Install" };
        if cfg!(windows)
            && !state.confirm_obs_plugin
            && ui.add_enabled_ui(!busy, |ui| button(ui, l, label)).inner.clicked()
        {
            state.confirm_obs_plugin = true;
        }
    });
    if state.confirm_obs_plugin {
        say(
            ui,
            &format!(
                "Snapera downloads the plugin's own installer (version {VERSION}, 0.4 MB, from GitHub), checks the \
                 file, and opens it. Windows asks for permission. Close OBS first."
            ),
            l.accent,
        );
        ui.horizontal(|ui| {
            if primary_button(ui, l, "Download and install").clicked() {
                actions.push(Action::InstallObsPlugin);
                state.confirm_obs_plugin = false;
            }
            if button(ui, l, "Cancel").clicked() {
                state.confirm_obs_plugin = false;
            }
        });
    }
    match install {
        Install::Started => say(
            ui,
            "The installer is open. When it's done, start OBS and add a Spout2 Capture source.",
            l.text_dim,
        ),
        Install::Failed(why) => say(ui, why, l.warn),
        _ => {}
    }
}

/// The three places the output can go, in a line each, and which one suits
/// this PC.
pub(crate) fn output_to_card(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo) {
    let now = settings.output.output_to();
    let advice = info.output_advice.as_ref();
    let choices: [(OutputTo, &str, &str, &str); 3] = [
        (
            OutputTo::Camera,
            "Snapera Camera",
            "Works like a webcam in Discord, Zoom, Teams, browsers and OBS.",
            "Needs Windows 11 and a one-time install. The background color stays behind your avatar.",
        ),
        (
            OutputTo::Window,
            "OBS window",
            "OBS captures this window. The lightest on your PC.",
            "This window has to stay open showing only your avatar, and OBS removes the background color with a chroma key.",
        ),
        (
            OutputTo::Spout,
            "Spout",
            "Your avatar in OBS with nothing behind it, and clean edges.",
            "OBS needs the free Spout2 plugin, which Snapera can install for you.",
        ),
    ];
    let mut pick = None;
    let head = Head { icon: Some(Icon::Output), title: "Where your avatar goes", line: Some("Pick one. You can switch at any time in the top bar.") };
    card_with(ui, l, head, |_| {}, |ui| {
        for (to, name, good, but) in choices {
            let selected = now == to;
            ui.horizontal(|ui| {
                if pick_one(ui, l, selected, RichText::new(name).font(bold(l.text_size)).color(l.text)).clicked() && !selected {
                    pick = Some(to);
                }
                if let Some((_, why)) = advice.filter(|(best, _)| *best == to) {
                    chip(ui, l, l.good, "Best for streaming on this PC");
                    snapera_shared::look::widgets::tip(ui, l, &format!("{why} A rule of thumb for OBS, from this PC's graphics card and processor."));
                }
            });
            ui.indent(("output-to", name), |ui| {
                note(ui, l, good);
                note(ui, l, but);
            });
            ui.add_space(6.0);
        }
    });
    if let Some(to) = pick {
        settings.output.send_to(to);
        settings.home.output_chosen = true;
        if to == OutputTo::Window {
            state.clean = true;
        }
    }
}

/// Spout2: the output as a texture other apps on this computer can show.
pub(crate) fn spout_card(
    ui: &mut Ui,
    l: &Look,
    output: &mut OutputSettings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    use crate::spout::SpoutStatus;
    let supported = info.spout != SpoutStatus::Unsupported;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Output), title: "Spout", line: Some("Sends your avatar straight to OBS, with nothing behind it.") },
        |_| {},
        |ui| {
            row(ui, l, "On", |ui| {
                ui.add_enabled_ui(supported, |ui| toggle(ui, l, &mut output.spout));
                let (dot, text) = match &info.spout {
                    SpoutStatus::Unsupported => (l.text_faint, "Needs Windows".to_owned()),
                    SpoutStatus::Off => (l.text_faint, "Off".to_owned()),
                    SpoutStatus::Sending { width, height, direct } => (
                        l.good,
                        format!("Sending {width} × {height}{}", if *direct { ", the fast way" } else { "" }),
                    ),
                    SpoutStatus::Failed(_) => (l.warn, "Not sending".to_owned()),
                };
                chip(ui, l, dot, &text);
            });
            if let SpoutStatus::Failed(why) = &info.spout {
                ui.add(egui::Label::new(RichText::new(why).color(l.warn).small()).wrap());
            }
            note(ui, l, &format!(
                "In OBS, add a Spout2 Capture source, pick \"{}\", and set Composite mode to Premultiplied Alpha.",
                crate::spout::SENDER_NAME
            ));
            if let (SpoutStatus::Sending { direct: false, .. }, Some(why)) = (&info.spout, &info.spout_copy_reason) {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Everything works, but takes a little more of the graphics card: {why}."))
                        .color(l.text_dim)
                        .small(),
                    )
                    .wrap(),
                );
            }
            obs_plugin_rows(ui, l, state, info, actions);
        },
    );
}

/// The Output page.
pub(crate) fn show(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    page_head(ui, l, "Output", "Where your avatar goes, and how good it looks there.");
    output_to_card(ui, l, settings, state, info);
    // The chosen way's own settings, and the others' folded away.
    let now = settings.output.output_to();
    let mut way = |ui: &mut Ui, to: OutputTo| match to {
        OutputTo::Camera => virtual_camera_card(ui, l, &mut settings.output, info, actions),
        OutputTo::Spout => spout_card(ui, l, &mut settings.output, state, info, actions),
        OutputTo::Window => obs_window_card(ui, l, state),
    };
    way(ui, now);
    fold(ui, l, "other-ways", "The other ways", "Set them up here", |ui| {
        for to in [OutputTo::Camera, OutputTo::Window, OutputTo::Spout] {
            if to != now {
                way(ui, to);
            }
        }
    });
    ui.add_space(10.0 * l.density);
    quality_card(ui, l, &mut settings.output);
    performance_card(ui, l, settings, state, info);
}

/// How much of the PC Snapera uses.
fn performance_card(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo) {
    let (output, tracking) = (&mut settings.output, &mut settings.tracking);
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Triggers), title: "Speed", line: Some("How much of your PC Snapera uses.") },
        |_| {},
        |ui| {
            row_tip(ui, l, "Games first", "Your game gets the processor before Snapera does.", |ui| toggle(ui, l, &mut output.low_priority));
            row_tip(ui, l, "Detail", "Full draws every pixel. The others draw your avatar smaller and enlarge it, which is easier on the graphics card and a little softer.", |ui| {
                segmented(
                    ui,
                    l,
                    &mut output.render_scale,
                    &[
                        (RenderScale::Native, "Full"),
                        (RenderScale::Quality, "High"),
                        (RenderScale::Balanced, "Medium"),
                        (RenderScale::Performance, "Fast"),
                    ],
                );
            });
            let (rw, rh) = crate::upscale::render_size(output.width, output.height, output.render_scale);
            if output.render_scale != RenderScale::Native {
                row_tip(ui, l, "Enlarge with", "FSR 1 works on every graphics card. FSR 4 / 3.1 is AMD's sharper one. DLSS is NVIDIA's, for GeForce RTX cards.", |ui| {
                    let before = output.upscaler;
                    segmented(
                        ui,
                        l,
                        &mut output.upscaler,
                        &[
                            (Upscaler::Fsr1, "FSR 1"),
                            (Upscaler::FsrSdk, "FSR 4 / 3.1"),
                            (Upscaler::Dlss, "DLSS"),
                        ],
                    );
                    let up = &info.upscale;
                    let (dot, text) = match (&up.sdk_version, up.mode) {
                        (Some(v), crate::upscale::Mode::Sdk) => (l.good, v.clone()),
                        (None, crate::upscale::Mode::Sdk) => (l.accent, "Starting…".to_owned()),
                        (_, crate::upscale::Mode::Dlss) => (
                            l.good,
                            match &info.upscale.dlss_version {
                                Some(version) => format!("{} running", crate::dlss::name_of(version)),
                                None => "DLSS running".to_owned(),
                            },
                        ),
                        _ => (l.good, "FSR 1".to_owned()),
                    };
                    chip(ui, l, dot, &text);
                    // The first time DLSS is chosen with something still
                    // to do, say what; afterwards it's a button away.
                    let needs = info.upscale.dlss;
                    if output.upscaler == Upscaler::Dlss {
                        if before != Upscaler::Dlss && !output.dlss_help_seen && !needs.ready() {
                            output.dlss_help_seen = true;
                            state.dlss_help = true;
                        }
                        if !needs.ready() && button(ui, l, "Setup help").clicked() {
                            state.dlss_help = true;
                        }
                    }
                });
                if let Some(note) = &info.upscale.sdk_note {
                    ui.label(RichText::new(note).color(l.warn).small());
                }
                if info.upscale.mode == crate::upscale::Mode::Dlss {
                    let text = match info.upscale.dlss_version.as_deref() {
                        Some(v) => format!("{} is enlarging the picture (library {v}).", crate::dlss::name_of(v)),
                        None => "DLSS is enlarging the picture.".to_owned(),
                    };
                    note(ui, l, &text);
                } else {
                    slider_row(ui, l, "Sharpness", &mut output.sharpness, 0.0..=1.0, "", 2);
                }
            }
            if output.render_scale != RenderScale::Native {
                note(ui, l, &format!("Drawn at {rw} × {rh}, shown at {} × {}.", output.width, output.height));
            }
            fold(ui, l, "speed-more", "More speed settings", "Tracking and timings", |ui| {
                row(ui, l, "Tracking speed", |ui| {
                    segmented(
                        ui,
                        l,
                        &mut tracking.max_fps,
                        &[(15, "15"), (24, "24"), (30, "30"), (60, "60")],
                    );
                    ui.label(RichText::new("times a second").color(l.text_faint).small());
                });
                row_tip(ui, l, "Processor use", "How much of your processor tracking may use at once. Low leaves the most for your game. Try more if the avatar lags behind you.", |ui| {
                    // (1 is what 0, not chosen, means.)
                    if tracking.threads == 1 {
                        tracking.threads = 0;
                    }
                    segmented(
                        ui,
                        l,
                        &mut tracking.threads,
                        &[(0, "Low"), (2, "Medium"), (4, "High")],
                    );
                });
                row(ui, l, "Right now", |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{:.1} ms a picture · tracking {:.1} ms, {:.0} times a second",
                            info.frame_ms, info.tracking_ms, info.tracking_fps
                        ))
                        .color(l.text_faint)
                        .small(),
                    );
                });
            });
        },
    );
}

/// The size, smoothness and detail of the picture.
fn quality_card(ui: &mut Ui, l: &Look, output: &mut OutputSettings) {
    let mut reset = false;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Eye), title: "Picture quality", line: None },
        |ui| reset = reset_link(ui, l),
        |ui| {
            row(ui, l, "Size", |ui| {
                let current = OUTPUT_SIZES
                    .iter()
                    .find(|(w, h, _)| (*w, *h) == (output.width, output.height))
                    .map_or_else(
                        || format!("{} × {}", output.width, output.height),
                        |(_, _, n)| (*n).to_owned(),
                    );
                egui::ComboBox::from_id_salt("output_size")
                    .width(ui.available_width())
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (w, h, name) in OUTPUT_SIZES {
                            if ui
                                .selectable_label((output.width, output.height) == (w, h), name)
                                .clicked()
                            {
                                output.width = w;
                                output.height = h;
                            }
                        }
                    });
            });
            let mut fps = output.fps_cap as f32;
            if slider_tip(ui, l, "Smoothness", "How many pictures a second. 60 looks smooth, 30 is easier on your PC.", &mut fps, 15.0..=144.0, " fps", 0).changed() {
                output.fps_cap = fps.round() as u32;
            }
            row(ui, l, "Shadows", |ui| toggle(ui, l, &mut output.shadows));
            row_tip(ui, l, "Smooth edges", "Softens jagged edges. Higher uses more of the graphics card.", |ui| {
                segmented(
                    ui,
                    l,
                    &mut output.msaa,
                    &[(1, "Off"), (2, "2×"), (4, "4×"), (8, "8×")],
                );
            });
            fold(ui, l, "quality-more", "More picture settings", "Your own size, V-sync", |ui| {
                row(ui, l, "Your own size", |ui| {
                    ui.add(
                        egui::DragValue::new(&mut output.width)
                            .range(320..=7680)
                            .suffix(" w"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut output.height)
                            .range(240..=4320)
                            .suffix(" h"),
                    );
                });
                row_tip(ui, l, "V-sync", "Matches this window to your monitor, so moving pictures don't tear.", |ui| toggle(ui, l, &mut output.vsync));
            });
        },
    );
    if reset {
        // (The camera, lights and background are the scene's: kept.)
        let look = crate::settings::SceneLook::of(output, "");
        *output = OutputSettings { raw_camera: output.raw_camera, ..OutputSettings::default() };
        look.apply(output, &mut String::new());
    }
}

/// Capturing this window in OBS, step by step.
fn obs_window_card(ui: &mut Ui, l: &Look, state: &mut PanelState) {
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Output), title: "OBS window", line: Some("How to show your avatar in OBS.") },
        |_| {},
        |ui| {
            for (n, step) in [
                "In OBS, add a Window Capture source and pick the Snapera window.",
                "Press F1 here, or the button below, to show only your avatar.",
                "In OBS, right-click the source, open Filters, and add a Chroma Key in your background color.",
            ]
            .iter()
            .enumerate()
            {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{}", n + 1))
                            .font(bold(l.text_size))
                            .color(l.accent),
                    );
                    ui.label(RichText::new(*step).color(l.text_dim));
                });
            }
            if primary_button(ui, l, "Show only my avatar (F1)").clicked() {
                state.clean = true;
            }
        },
    );
}
