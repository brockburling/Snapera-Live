//! The frame around the pages: the top bar, the menu, the settings
//! column's handle and the interface zoom.

use crate::settings::{OutputTo, Settings, ThemeSettings};
use crate::ui::theme::{self, bold, Look, radius};
use crate::ui::widgets::{button, primary_button, segmented, toggle};
use egui::{Align, Context, Layout, RichText, Sense, Ui, Vec2};
use crate::ui::panel::{PanelInfo, PanelState, Section, short_version};

/// A zip that was added had several characters in it: asks which.
pub(crate) fn choose_character(ctx: &Context, l: &Look) {
    let Some((from, models)) = crate::library::choosing() else { return };
    let mut chosen: Option<Vec<usize>> = None;
    let modal = egui::Modal::new(egui::Id::new("choose_character_modal")).show(ctx, |ui| {
        ui.set_width(l.text_size * 26.0);
        ui.label(RichText::new("Which character?").color(l.text).strong());
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(format!("{from} has {} characters or versions in it. Pick the one to add, or add them all.", models.len())).color(l.text_dim)).wrap());
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height(l.text_size * 22.0).show(ui, |ui| {
            for (i, (name, bytes)) in models.iter().enumerate() {
                ui.horizontal(|ui| {
                    if primary_button(ui, l, "Add").clicked() {
                        chosen = Some(vec![i]);
                    }
                    ui.label(RichText::new(name).color(l.text));
                    ui.label(RichText::new(format!("{:.1} MB", *bytes as f64 / 1_048_576.0)).color(l.text_faint).small());
                });
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, l, "Add all").clicked() {
                chosen = Some((0..models.len()).collect());
            }
            if button(ui, l, "Cancel").clicked() {
                chosen = Some(Vec::new());
            }
        });
    });
    if chosen.is_none() && modal.should_close() {
        chosen = Some(Vec::new());
    }
    if let Some(chosen) = chosen {
        crate::library::choose(chosen);
    }
}

/// Ctrl + scroll, Ctrl + plus/minus and Ctrl + 0 change your interface size.
/// It is saved, and window-size scaling multiplies it.
pub(crate) fn handle_zoom_keys(ctx: &Context, theme: &mut ThemeSettings) {
    // egui's own keyboard zoom would fight the window scaling; use ours.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let (delta, plus, minus, reset) = ctx.input(|i| {
        let cmd = i.modifiers.command;
        (
            i.zoom_delta(),
            cmd && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals)),
            cmd && i.key_pressed(egui::Key::Minus),
            cmd && i.key_pressed(egui::Key::Num0),
        )
    });
    let mut scale = theme.ui_scale;
    if (delta - 1.0).abs() > f32::EPSILON {
        scale *= delta;
    }
    if plus {
        scale *= 1.1;
    }
    if minus {
        scale /= 1.1;
    }
    if reset {
        scale = 1.0;
    }
    let scale = scale.clamp(0.5, 2.5);
    if (scale - theme.ui_scale).abs() > 1e-4 {
        theme.ui_scale = scale;
    }
}

/// How tracking is doing, as the status button shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Health {
    Good,
    Warn,
    Off,
}

/// What matters most about tracking right now, in a few words: the webcam
/// first, then the face, then the microphone.
pub(crate) fn status(settings: &Settings, info: &PanelInfo) -> (Health, String) {
    // (A face from a phone, VR or another program needs no webcam.)
    let webcam_needed = !info.other_face;
    if webcam_needed && settings.camera.off {
        (Health::Off, "Webcam off".to_owned())
    } else if webcam_needed && info.camera_fps <= 0.5 {
        (Health::Warn, "No webcam".to_owned())
    } else if !settings.tracking.enabled {
        (Health::Off, "Tracking off".to_owned())
    } else if webcam_needed && !info.tracking {
        (Health::Warn, "Can't see your face".to_owned())
    } else if settings.voice.enabled && !info.mic.listening && !info.mic.waiting {
        (Health::Warn, "No microphone".to_owned())
    } else if info.other_face {
        (Health::Good, "Face found".to_owned())
    } else {
        (Health::Good, format!("Face found · {:.0} fps", info.tracking_fps))
    }
}

fn health_color(l: &Look, health: Health) -> egui::Color32 {
    match health {
        Health::Good => l.good,
        Health::Warn => l.warn,
        Health::Off => l.text_faint,
    }
}

/// The bar along the top: the name, the status button, the switches used
/// while live, where the output goes, and hiding the controls. It wraps
/// onto a second line when the window is narrow. The rect it took.
pub(crate) fn top_bar(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) -> egui::Rect {
    let start = ui.cursor().min;
    let width = ui.available_width();
    let mut right_part = 0.0;
    // (As tall as its tallest part from the start: a row that grows later
    // leaves what's already in it higher up.)
    let h = ui.spacing().interact_size.y + 8.0;
    ui.allocate_ui_with_layout(Vec2::new(width, h), Layout::left_to_right(Align::Center), |ui| {
        wordmark(ui, l, info);
        ui.add_space(10.0);
        status_button(ui, l, settings, state, info);
        // The rest goes on this line when it fits, else on the next.
        right_part = ui.available_width();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            hide_button(ui, l, settings, state);
            if wide_enough(l, right_part) {
                ui.add_space(6.0);
                send_to(ui, l, settings, state);
                ui.add_space(6.0);
                quick_switches(ui, l, settings);
            }
        });
    });
    if !wide_enough(l, right_part) {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            quick_switches(ui, l, settings);
            ui.add_space(6.0);
            send_to(ui, l, settings, state);
        });
    }
    let end = ui.min_rect().max;
    egui::Rect::from_min_max(start, egui::pos2(end.x.min(start.x + width), end.y))
}

/// Room for the switches and Send to beside the status: about what they
/// take at this text size.
fn wide_enough(l: &Look, room: f32) -> bool {
    room >= l.text_size * 66.0
}

fn wordmark(ui: &mut Ui, l: &Look, info: &PanelInfo) {
    let h = l.text_size * 1.9;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(h), Sense::hover());
    match info.logo {
        Some(logo) => {
            ui.painter().image(
                logo,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        None => {
            ui.painter().rect_filled(rect.shrink(h * 0.12), radius(h * 0.25), l.accent);
        }
    }
    ui.label(RichText::new("snapera").font(bold(l.text_size * 1.35)).color(l.text));
    ui.add_space(2.0);
    ui.label(RichText::new("live").color(l.text_dim));
    if !info.version.is_empty() {
        ui.label(RichText::new(short_version(info.version)).color(l.text_faint).small());
    }
}

/// The status in a few words; clicked, a box with the webcam, face, voice and
/// output, each with a way to its page.
fn status_button(ui: &mut Ui, l: &Look, settings: &Settings, state: &mut PanelState, info: &PanelInfo) {
    let (health, text) = status(settings, info);
    let font = egui::FontId::proportional(l.text_size);
    let galley = ui.painter().layout_no_wrap(text, font, l.text);
    let h = ui.spacing().interact_size.y;
    let w = galley.size().x + 52.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let painter = ui.painter();
    let r = radius(l.control_radius);
    painter.rect_filled(rect, r, if response.hovered() || state.status_open { l.control_hover } else { l.control });
    let dot = rect.left_center() + Vec2::new(14.0, 0.0);
    painter.circle_filled(dot, 4.0, health_color(l, health));
    painter.galley(egui::pos2(dot.x + 12.0, rect.center().y - galley.size().y / 2.0), galley, l.text);
    snapera_shared::look::icons::paint(
        painter,
        snapera_shared::look::icons::Icon::Chevron,
        rect.right_center() - Vec2::new(14.0, 0.0),
        l.text_size * 0.75,
        l.text_dim,
    );
    let response = response.on_hover_text("Click for the webcam, face, voice and output");
    if response.clicked() {
        state.status_open = !state.status_open;
    }
    if !state.status_open {
        return;
    }
    let area = egui::Area::new(egui::Id::new("status-details"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.left_bottom() + Vec2::new(0.0, 6.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(l.text_size * 22.0);
                let row = |ui: &mut Ui, name: &str, health: Health, value: String, page: Section, state: &mut PanelState| {
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4.0, health_color(l, health));
                        ui.label(RichText::new(name).font(bold(l.text_size)).color(l.text));
                        ui.label(RichText::new(value).color(l.text_dim));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, l, "Open").on_hover_text(format!("Go to {}", page.label())).clicked() {
                                state.section = page;
                                state.status_open = false;
                            }
                        });
                    });
                };
                let webcam = if settings.camera.off {
                    (Health::Off, "Off".to_owned())
                } else if info.camera_fps > 0.5 {
                    (Health::Good, format!("{:.0} fps", info.camera_fps))
                } else {
                    (Health::Warn, "Not giving pictures".to_owned())
                };
                row(ui, "Webcam", webcam.0, webcam.1, Section::Body, state);
                let face = if !settings.tracking.enabled {
                    (Health::Off, "Tracking off".to_owned())
                } else if info.other_face {
                    (Health::Good, "Found".to_owned())
                } else if info.tracking {
                    (Health::Good, format!("Found · {:.0} fps", info.tracking_fps))
                } else {
                    (Health::Warn, "Not found".to_owned())
                };
                row(ui, "Face", face.0, face.1, Section::Body, state);
                let voice = if !settings.voice.enabled {
                    (Health::Off, "Off".to_owned())
                } else if info.mic.listening {
                    (Health::Good, "Listening".to_owned())
                } else if info.mic.waiting {
                    (Health::Good, "Starting".to_owned())
                } else {
                    (Health::Warn, "No microphone".to_owned())
                };
                row(ui, "Voice", voice.0, voice.1, Section::Body, state);
                let to = match settings.output.output_to() {
                    OutputTo::Camera => "Snapera Camera",
                    OutputTo::Window => "OBS window",
                    OutputTo::Spout => "Spout",
                };
                row(ui, "Output", Health::Good, format!("{to} · {:.0} fps", info.output_fps), Section::Output, state);
            });
        });
    // A click anywhere else closes it.
    let clicked_elsewhere = ui.input(|i| i.pointer.any_click())
        && !response.hovered()
        && !area.response.contains_pointer();
    if clicked_elsewhere {
        state.status_open = false;
    }
}

/// Voice, Face cutouts and Webcam: switched while live, so they stay in the
/// top bar.
fn quick_switches(ui: &mut Ui, l: &Look, settings: &mut Settings) {
    egui::Frame::NONE
        .fill(l.control)
        .corner_radius(radius(l.control_radius))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // (Beside the status the bar lays out from the right, so
                // there the order is turned round.)
                let rtl = ui.layout().prefer_right_to_left();
                let switch = |ui: &mut Ui, name: &str, on: &mut bool, tip: &str| {
                    let color = if *on { l.text } else { l.text_dim };
                    if rtl {
                        ui.add_space(8.0);
                        toggle(ui, l, on).on_hover_text(tip);
                        ui.label(RichText::new(name).color(color)).on_hover_text(tip);
                    } else {
                        ui.label(RichText::new(name).color(color)).on_hover_text(tip);
                        toggle(ui, l, on).on_hover_text(tip);
                        ui.add_space(8.0);
                    }
                };
                let voice = (
                    "Voice",
                    "Your mouth follows your voice through the microphone. Off, Snapera doesn't listen to the microphone at all.",
                );
                let cutouts = ("Face cutouts", "Shows your real eyes and mouth on the avatar. Turns voice lip sync off.");
                let webcam = (
                    "Webcam",
                    "Sends your webcam's own picture out in place of the avatar: the Snapera Camera, the OBS window and \
                     Spout all show it. Always off when Snapera starts.",
                );
                if rtl {
                    switch(ui, webcam.0, &mut settings.output.raw_camera, webcam.1);
                    switch(ui, cutouts.0, &mut settings.cutouts.enabled, cutouts.1);
                    switch(ui, voice.0, &mut settings.voice.enabled, voice.1);
                } else {
                    switch(ui, voice.0, &mut settings.voice.enabled, voice.1);
                    switch(ui, cutouts.0, &mut settings.cutouts.enabled, cutouts.1);
                    switch(ui, webcam.0, &mut settings.output.raw_camera, webcam.1);
                }
            });
        });
}

/// Where the output goes: the Snapera Camera, this window (captured in OBS),
/// or Spout.
fn send_to(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState) {
    let to = settings.output.output_to();
    let mut target = to;
    ui.horizontal(|ui| {
        let rtl = ui.layout().prefer_right_to_left();
        if !rtl {
            ui.label(RichText::new("Send to").color(l.text_dim));
        }
        segmented(
            ui,
            l,
            &mut target,
            &[
                (OutputTo::Camera, "Snapera Camera"),
                (OutputTo::Window, "OBS window"),
                (OutputTo::Spout, "Spout"),
            ],
        )
        .on_hover_text(
            "One at a time.\n\
             Snapera Camera: apps pick it like a webcam (Discord, Zoom, OBS).\n\
             OBS window: this window shows only your avatar, for Window Capture in OBS. F1, or the small button that \
             shows when you move the mouse, brings the controls back. The lightest way: no pictures are copied off \
             the graphics card.\n\
             Spout: OBS shows your avatar with a Spout2 Capture source (needs the Spout2 plugin for OBS), with a \
             see-through background.",
        );
        if rtl {
            ui.label(RichText::new("Send to").color(l.text_dim));
        }
    });
    if target != to {
        settings.output.send_to(target);
        settings.home.output_chosen = true;
        // Choosing the OBS window shows it: only the output, with a small
        // button (or F1) to bring the controls back.
        if target == OutputTo::Window {
            state.clean = true;
        }
    }
}

fn hide_button(ui: &mut Ui, l: &Look, settings: &Settings, state: &mut PanelState) {
    let hide = if settings.output.output_to() == OutputTo::Window {
        primary_button(ui, l, "Show only the output (F1)")
    } else {
        button(ui, l, "Hide controls (F1)")
    };
    if hide
        .on_hover_text(
            "Shows only your avatar, filling the window, for capturing in OBS. The Snapera Camera pauses \
             meanwhile. Press F1 to come back.",
        )
        .clicked()
    {
        state.clean = true;
    }
}

/// The menu: the pages in their groups, Settings at the bottom.
pub(crate) fn nav(ui: &mut Ui, l: &Look, state: &mut PanelState) {
    let h = (l.text_size * 2.5 * l.density.max(0.8)).round();
    let (bottom, groups) = Section::GROUPS.split_last().expect("the menu has groups");
    ui.add_space(4.0);
    for (heading, sections) in groups {
        if let Some(heading) = heading {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(*heading).font(bold(l.text_size * 0.85)).color(l.text_dim));
            });
            ui.add_space(2.0);
        }
        for section in *sections {
            nav_item(ui, l, state, *section, h);
        }
    }
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.add_space(4.0);
        for section in bottom.1.iter().rev() {
            nav_item(ui, l, state, *section, h);
        }
    });
}

fn nav_item(ui: &mut Ui, l: &Look, state: &mut PanelState, section: Section, h: f32) {
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if response.clicked() {
        state.section = section;
    }
    let selected = state.section == section;
    let hover = ui.ctx().animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12 * l.motion);
    let painter = ui.painter();
    let r = radius(l.control_radius.max(6.0));
    if selected {
        painter.rect_filled(rect, r, theme::with_alpha(l.accent, 0.12));
    } else if hover > 0.0 {
        painter.rect_filled(rect, r, theme::with_alpha(l.control, hover));
    }
    let icon_size = l.text_size * 1.2;
    snapera_shared::look::icons::paint(
        painter,
        section.icon(),
        egui::pos2(rect.left() + 14.0 + icon_size / 2.0, rect.center().y),
        icon_size,
        if selected { l.accent } else { l.text_dim },
    );
    painter.text(
        egui::pos2(rect.left() + 22.0 + icon_size * 1.2, rect.center().y),
        egui::Align2::LEFT_CENTER,
        section.label(),
        if selected { bold(l.text_size) } else { egui::FontId::proportional(l.text_size) },
        if selected { l.text } else { l.text_dim },
    );
    ui.add_space(2.0);
}


/// The settings column's right edge: drag it to change the column's share
/// of the window (saved in the settings).
pub(crate) fn column_handle(
    ctx: &egui::Context,
    column: egui::Rect,
    window_width: f32,
    min_w: f32,
    max_w: f32,
    theme: &mut ThemeSettings,
) {
    let edge = egui::Rect::from_x_y_ranges(
        column.right() - 4.0..=column.right() + 4.0,
        column.top()..=column.bottom(),
    );
    egui::Area::new(egui::Id::new("settings-column-edge"))
        .order(egui::Order::Foreground)
        .fixed_pos(edge.min)
        .show(ctx, |ui| {
            let r = ui.allocate_rect(egui::Rect::from_min_size(edge.min, edge.size()), Sense::drag());
            if r.hovered() || r.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if r.dragged()
                && let Some(pointer) = r.interact_pointer_pos()
            {
                let w = (pointer.x - column.left()).clamp(min_w, max_w);
                let fraction = (w / window_width.max(1.0)).clamp(0.15, 0.7);
                if (fraction - theme.panel_fraction).abs() > 0.0005 {
                    theme.panel_fraction = fraction;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::HomeSettings;

    #[test]
    fn old_page_names_still_work() {
        assert_eq!(Section::from_name("scene"), Some(Section::Scene));
        assert_eq!(Section::from_name("props"), Some(Section::Scene));
        assert_eq!(Section::from_name("tracking"), Some(Section::Body));
        assert_eq!(Section::from_name("vr"), Some(Section::Body));
        // The webcam moved to Face and body.
        assert_eq!(Section::from_name("camera"), Some(Section::Body));
        assert_eq!(Section::from_name("output"), Some(Section::Output));
        assert_eq!(Section::from_name("browse"), Some(Section::Find));
        assert_eq!(Section::from_name("style"), Some(Section::Settings));
        assert_eq!(Section::from_name("twitch"), Some(Section::Triggers));
        assert_eq!(Section::from_name("home"), Some(Section::Home));
        assert_eq!(Section::from_name("nonsense"), None);
        for (_, sections) in Section::GROUPS {
            for s in sections {
                assert_eq!(Section::from_name(s.name()), Some(*s), "{s:?}");
            }
        }
    }

    #[test]
    fn the_status_line_says_what_matters_first() {
        let mut settings = Settings::default();
        settings.voice.enabled = false;
        let face = || PanelInfo { camera_fps: 30.0, tracking: true, tracking_fps: 59.6, ..PanelInfo::default() };
        assert_eq!(status(&settings, &face()), (Health::Good, "Face found · 60 fps".to_owned()));
        assert_eq!(status(&settings, &PanelInfo { tracking: false, ..face() }), (Health::Warn, "Can't see your face".to_owned()));
        assert_eq!(status(&settings, &PanelInfo { camera_fps: 0.0, ..face() }), (Health::Warn, "No webcam".to_owned()));
        settings.voice.enabled = true;
        assert_eq!(status(&settings, &face()), (Health::Warn, "No microphone".to_owned()));
        // (Waited with for a few seconds after the start: nothing's wrong.)
        let waiting = PanelInfo { mic: crate::ui::panel::MicView { waiting: true, ..Default::default() }, ..face() };
        assert_eq!(status(&settings, &waiting).0, Health::Good);
        // A phone or VR has your face: the webcam isn't needed for it.
        settings.voice.enabled = false;
        let phone = || PanelInfo { camera_fps: 0.0, tracking: false, other_face: true, ..PanelInfo::default() };
        assert_eq!(status(&settings, &phone()), (Health::Good, "Face found".to_owned()));
        settings.camera.off = true;
        assert_eq!(status(&settings, &phone()), (Health::Good, "Face found".to_owned()));
        settings.camera.off = false;
        settings.tracking.enabled = false;
        assert_eq!(status(&settings, &phone()), (Health::Off, "Tracking off".to_owned()));
        assert_eq!(status(&settings, &face()), (Health::Off, "Tracking off".to_owned()));
        settings.camera.off = true;
        assert_eq!(status(&settings, &face()), (Health::Off, "Webcam off".to_owned()));
    }

    #[test]
    fn the_top_bar_fits_a_small_window() {
        // 1280×720 at 150%: 853 points across.
        let ctx = Context::default();
        let run = |ctx: &Context, f: &mut dyn FnMut(&Context)| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(853.0, 480.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| f(ctx));
        };
        run(&ctx, &mut |ctx| crate::ui::theme::install_fonts(ctx));
        let mut settings = Settings::default();
        let mut state = PanelState::default();
        let info = PanelInfo::default();
        let mut used = egui::Rect::NOTHING;
        run(&ctx, &mut |ctx| {
            crate::ui::theme::apply(ctx, &settings.theme);
            let l = crate::ui::theme::look(&settings.theme);
            egui::TopBottomPanel::top("top").show(ctx, |ui| {
                used = top_bar(ui, &l, &mut settings, &mut state, &info);
            });
        });
        assert!(used.right() <= 853.5, "the top bar runs to {}", used.right());
    }

    #[test]
    fn old_settings_without_home_load() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.home, HomeSettings::default());
    }
}
