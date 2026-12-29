//! The Home page: a short checklist for getting set up, and what's in use
//! right now.

use egui::{Align, Layout, RichText, Sense, Ui, Vec2};
use snapera_shared::look::icons::{self, Icon};

use crate::settings::{OutputTo, Settings};
use crate::ui::panel::{Action, BodyTab, PanelInfo, PanelState, Section, TriggersTab};
use crate::ui::theme::{Look, bold, radius, with_alpha};
use crate::ui::widgets::{Head, button, card_with, note, page_head, primary_button};

/// Where a step's button leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    Page(Section, usize),
    /// Sets how you sit now as looking straight ahead.
    Calibrate,
}

pub struct Step {
    pub title: &'static str,
    pub line: String,
    pub done: bool,
    pub button: &'static str,
    pub go: Go,
}

/// The name in a library file's path: "avatars/Potato.vrm" is "Potato".
fn file_name(file: &str) -> &str {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn output_name(settings: &Settings) -> &'static str {
    match settings.output.output_to() {
        OutputTo::Camera => "Snapera Camera",
        OutputTo::Window => "OBS window",
        OutputTo::Spout => "Spout",
    }
}

/// The five steps, and which are done.
pub fn steps(settings: &Settings, info: &PanelInfo) -> [Step; 5] {
    // (Not by the file's name: before anything is picked, the settings name
    // one that isn't there.)
    let avatar = info.avatar_loaded && !info.avatar_loading && info.avatar_failed.is_none();
    let webcam = !settings.camera.off && info.camera_fps > 0.5;
    let output = settings.home.output_chosen || info.vcam.installed || settings.output.spout;
    [
        Step {
            title: "Pick your avatar",
            line: if avatar { format!("{} is ready.", file_name(&settings.avatar.file)) } else { "Use your own, or find a free one.".to_owned() },
            done: avatar,
            button: if avatar { "Change" } else { "Pick" },
            go: Go::Page(Section::Avatar, 0),
        },
        Step {
            title: "Turn on your webcam",
            line: if webcam { "Your webcam is on." } else { "Snapera uses it to copy your face. The picture stays on your PC." }.to_owned(),
            done: webcam,
            button: if webcam { "Change" } else { "Set up" },
            go: Go::Page(Section::Body, BodyTab::Face as usize),
        },
        Step {
            title: "Line up your face",
            line: if info.tracking || settings.home.face_calibrated {
                "Sit the way you usually do, look at your screen with your mouth closed, then click the button."
            } else {
                "Snapera has to see your face first."
            }
            .to_owned(),
            done: settings.home.face_calibrated,
            button: if settings.home.face_calibrated { "Do it again" } else { "Line up" },
            go: Go::Calibrate,
        },
        Step {
            title: "Choose where your avatar goes",
            line: if output { format!("It goes to {}.", output_name(settings)) } else { "Discord, Zoom, OBS and more.".to_owned() },
            done: output,
            button: if output { "Change" } else { "Choose" },
            go: Go::Page(Section::Output, 0),
        },
        Step {
            title: "Make things happen (if you like)",
            line: "A key or a chat command can change your pose, scene or props.".to_owned(),
            done: !settings.triggers.is_empty(),
            button: if settings.triggers.is_empty() { "Try it" } else { "Open" },
            go: Go::Page(Section::Triggers, TriggersTab::Yours as usize),
        },
    ]
}

/// Set up enough to go live: every step but the last, which is an extra.
pub fn ready(settings: &Settings, info: &PanelInfo) -> bool {
    steps(settings, info)[..4].iter().all(|s| s.done)
}

/// The Home page. The rect it took.
pub(crate) fn show(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) -> egui::Rect {
    let set_up = settings.home.set_up;
    if set_up {
        page_head(ui, l, "Home", "Everything at a glance.");
    } else {
        page_head(ui, l, "Welcome to Snapera Live", "A few steps and you're ready to go live. You can come back to this page at any time.");
    }
    let steps = steps(settings, info);
    let count = steps[..4].iter().filter(|s| s.done).count();
    let left = if count == 4 { "You're ready to go live.".to_owned() } else { format!("{count} of 4 done") };
    let open = !set_up || state.show_steps;
    let mut go = None;
    let head = Head { icon: Some(if count == 4 { Icon::Check } else { Icon::Home }), title: if count == 4 { "All set" } else { "Get set up" }, line: Some(&left) };
    card_with(
        ui,
        l,
        head,
        |ui| {
            if set_up {
                if button(ui, l, if state.show_steps { "Hide the steps" } else { "Show the steps" }).clicked() {
                    state.show_steps = !state.show_steps;
                }
            } else if button(ui, l, "Skip").on_hover_text("Hides these steps. You can show them again here.").clicked() {
                settings.home.set_up = true;
            }
        },
        |ui| {
            if !open {
                return;
            }
            // How far along, as a bar that fills up.
            let (rail, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
            let along = ui.ctx().animate_value_with_time(ui.id().with("along"), count as f32 / 4.0, 0.4 * l.motion);
            ui.painter().rect_filled(rail, radius(3.0), l.control_hover);
            let mut filled = rail;
            filled.set_width(rail.width() * along);
            ui.painter().rect_filled(filled, radius(3.0), l.accent);
            ui.add_space(6.0);
            let next = steps.iter().position(|s| !s.done);
            for (n, step) in steps.iter().enumerate() {
                if step_row(ui, l, n, step, next == Some(n)) {
                    go = Some(step.go);
                }
            }
        },
    );
    match go {
        Some(Go::Page(section, tab)) => {
            state.section = section;
            state.set_tab(section, tab);
        }
        Some(Go::Calibrate) => actions.push(Action::Recalibrate),
        None => {}
    }

    let scene = if settings.scene.name.is_empty() { "Not saved yet" } else { &settings.scene.name };
    let avatar = if settings.avatar.file.is_empty() { "None" } else { file_name(&settings.avatar.file) };
    let now = [("Avatar", avatar, Section::Avatar), ("Scene", scene, Section::Scene), ("Goes to", output_name(settings), Section::Output)];
    let mut open_page = None;
    card_with(ui, l, Head { icon: None, title: "In use now", line: None }, |_| {}, |ui| {
        let gap = 8.0;
        let w = ((ui.available_width() - gap * 2.0) / 3.0).max(40.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (what, name, page) in now {
                if tile(ui, l, w, what, name) {
                    open_page = Some(page);
                }
            }
        });
    });
    if let Some(page) = open_page {
        state.section = page;
    }
    note(ui, l, "New here? Every page says at the top what it's for, and the small \u{201c}i\u{201d} next to a setting explains it.");
    ui.min_rect()
}

/// One step: a tick or its number, what to do, and its button. True when
/// the button was clicked.
fn step_row(ui: &mut Ui, l: &Look, n: usize, step: &Step, next: bool) -> bool {
    let mut clicked = false;
    let frame = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(10, 8))
        .corner_radius(radius(l.control_radius))
        .fill(if next { with_alpha(l.accent, 0.10) } else { egui::Color32::TRANSPARENT });
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            let d = l.text_size * 1.8;
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(d), Sense::hover());
            if step.done {
                ui.painter().circle_filled(dot.center(), d / 2.0, l.good);
                icons::paint(ui.painter(), Icon::Check, dot.center(), d * 0.5, egui::Color32::from_rgb(8, 48, 34));
            } else {
                let color = if next { l.accent } else { l.text_faint };
                ui.painter().circle_stroke(dot.center(), d / 2.0 - 1.0, egui::Stroke::new(1.5_f32, color));
                ui.painter().text(dot.center(), egui::Align2::CENTER_CENTER, (n + 1).to_string(), bold(l.text_size * 0.9), color);
            }
            ui.add_space(4.0);
            // The button first, from the right: the words get the rest.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                clicked = if next { primary_button(ui, l, step.button) } else { button(ui, l, step.button) }.clicked();
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.add(egui::Label::new(RichText::new(step.title).font(bold(l.text_size)).color(l.text)).wrap());
                    note(ui, l, &step.line);
                });
            });
        });
    });
    clicked
}

/// A small tile that says what's in use, and opens its page.
fn tile(ui: &mut Ui, l: &Look, w: f32, what: &str, name: &str) -> bool {
    let h = l.text_size * 4.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    ui.painter().rect_filled(rect, radius(l.control_radius), if response.hovered() { l.control_hover } else { l.control });
    for (text, font, color, down) in [
        (what, egui::FontId::proportional(l.text_size * 0.88), l.text_faint, 0.32),
        (name, bold(l.text_size), l.text, 0.66),
    ] {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((w - 20.0).max(20.0));
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        ui.painter().galley(egui::pos2(rect.left() + 10.0, rect.top() + h * down - galley.size().y / 2.0), galley, color);
    }
    response.on_hover_text(name).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme;

    fn done(settings: &Settings, info: &PanelInfo) -> Vec<bool> {
        steps(settings, info).iter().map(|s| s.done).collect()
    }

    #[test]
    fn a_fresh_start_has_nothing_done() {
        assert_eq!(done(&Settings::default(), &PanelInfo::default()), [false; 5]);
        assert!(!ready(&Settings::default(), &PanelInfo::default()));
    }

    #[test]
    fn the_steps_tick_off() {
        let mut settings = Settings::default();
        settings.avatar.file = "avatars/a.vrm".into();
        let loading = PanelInfo { avatar_loading: true, ..PanelInfo::default() };
        assert_eq!(done(&settings, &loading), [false; 5]);
        let mut info = PanelInfo { avatar_loaded: true, ..PanelInfo::default() };
        assert_eq!(done(&settings, &info), [true, false, false, false, false]);
        info.camera_fps = 30.0;
        assert_eq!(done(&settings, &info), [true, true, false, false, false]);
        settings.home.face_calibrated = true;
        assert_eq!(done(&settings, &info), [true, true, true, false, false]);
        assert!(!ready(&settings, &info));
        settings.home.output_chosen = true;
        assert_eq!(done(&settings, &info), [true, true, true, true, false]);
        // A trigger is an extra: ready to go live without one.
        assert!(ready(&settings, &info));
        settings.triggers.push(Default::default());
        assert_eq!(done(&settings, &info), [true; 5]);
    }

    #[test]
    fn someone_already_set_up_isnt_asked_again() {
        // From before there was a Home page: the Snapera Camera is installed.
        let mut info = PanelInfo::default();
        info.vcam.installed = true;
        assert!(steps(&Settings::default(), &info)[3].done);
    }

    #[test]
    fn long_names_are_cut_short() {
        let ctx = egui::Context::default();
        let run = |f: &mut dyn FnMut(&egui::Context)| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 900.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| f(ctx));
        };
        run(&mut |ctx| theme::install_fonts(ctx));
        let mut settings = Settings::default();
        settings.avatar.file = format!("avatars/{}.vrm", "とても長い名前".repeat(18));
        settings.scene.name = "Scene".repeat(24);
        let (mut state, mut used) = (PanelState::default(), egui::Rect::NOTHING);
        run(&mut |ctx| {
            theme::apply(ctx, &settings.theme);
            let l = theme::look(&settings.theme);
            egui::CentralPanel::default().show(ctx, |ui| {
                used = show(ui, &l, &mut settings, &mut state, &PanelInfo::default(), &mut Vec::new());
            });
        });
        assert!(used.width() <= 400.0, "Home is {} points wide", used.width());
    }
}
