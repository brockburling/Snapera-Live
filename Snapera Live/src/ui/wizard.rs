//! The setup shown the first time Snapera Live starts (and again from
//! Settings, "Run setup again"): one plain question to a page, for someone
//! who has never used an avatar app. It fills the window in place of the
//! panel until it's finished or skipped.
//!
//! Every page changes the ordinary settings as its choices are made (the
//! same ones the sections change), so there's nothing to apply at the end:
//! "Skip setup" simply keeps whatever is set so far.

use egui::{Align, Context, Layout, RichText, Ui};

use super::panel::{ACCENTS, Action, PanelInfo, PanelState, Section, online_choices, preview_image, voice_meter};
use super::theme::{self, Look, with_alpha};
use super::widgets::{button, primary_button, segmented, swatch, toggle, pick as pick_one};
use crate::settings::{OutputTo, Settings};
use snapera_shared::look::ThemeMode;

/// The setup guide's own version. Everyone goes through each version once:
/// raise it when the guide has changed so much that people who already know
/// Snapera should see it again (as 1.19's new look did).
pub const GUIDE: u32 = 1;

/// Whether to show the guide at start: only to someone who hasn't been
/// through this version of it.
fn wanted(settings: &Settings) -> bool {
    settings.home.setup_seen < GUIDE
}

/// The pages, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Welcome,
    Camera,
    Microphone,
    Output,
    Look,
    Online,
    StreamDeck,
    Avatar,
    Done,
}

impl Page {
    pub const ALL: [Page; 9] = [
        Page::Welcome,
        Page::Camera,
        Page::Microphone,
        Page::Output,
        Page::Look,
        Page::Online,
        Page::StreamDeck,
        Page::Avatar,
        Page::Done,
    ];

    fn title(self) -> &'static str {
        match self {
            Page::Welcome => "Welcome to Snapera Live",
            Page::Camera => "Which webcam should watch you?",
            Page::Microphone => "Should your voice move the mouth?",
            Page::Output => "Where should your avatar show up?",
            Page::Look => "How should Snapera look?",
            Page::Online => "What may use the internet?",
            Page::StreamDeck => "Do you use a Stream Deck?",
            Page::Avatar => "Choose your avatar",
            Page::Done => "You're ready",
        }
    }

    /// The page `by` steps on (clamped to the first and the last).
    pub fn moved(self, by: i32) -> Page {
        let at = Page::ALL.iter().position(|p| *p == self).unwrap_or(0) as i32;
        Page::ALL[(at + by).clamp(0, Page::ALL.len() as i32 - 1) as usize]
    }
}

fn note(ui: &mut Ui, l: &Look, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(l.text_dim)).wrap());
}

fn small(ui: &mut Ui, l: &Look, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(l.text_faint).small()).wrap());
}

/// A choice among a few: a framed card with its name, a line on what it is,
/// and what's good and less good about it. Returns whether it was clicked.
#[allow(clippy::too_many_arguments)]
fn choice(ui: &mut Ui, l: &Look, chosen: bool, name: &str, tag: Option<&str>, what: &str, good: &[&str], less: &[&str]) -> bool {
    let stroke = if chosen { egui::Stroke::new(2.0_f32, l.accent) } else { egui::Stroke::new(1.0_f32, with_alpha(l.text_faint, 0.35)) };
    let fill = if chosen { with_alpha(l.accent, 0.10) } else { with_alpha(l.text_faint, 0.05) };
    let frame = egui::Frame::NONE.fill(fill).stroke(stroke).corner_radius(theme::radius(l.control_radius)).inner_margin(egui::Margin::same(12));
    // (Columns stretch and justify what's in them: plain left-aligned lines here.)
    let inner = ui.with_layout(Layout::top_down(Align::Min), |ui| frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(l.text_size * 19.5);
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).font(theme::bold(l.text_size * 1.15)).color(l.text));
            if chosen {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("Chosen").color(l.accent).small());
                });
            }
        });
        if let Some(tag) = tag {
            ui.label(RichText::new(tag).color(l.accent).small().strong());
        }
        small(ui, l, what);
        ui.add_space(l.text_size * 0.3);
        for line in good {
            ui.add(egui::Label::new(RichText::new(format!("+  {line}")).color(l.good).small()).wrap());
        }
        for line in less {
            ui.add(egui::Label::new(RichText::new(format!("–  {line}")).color(l.warn).small()).wrap());
        }
    })).inner;
    inner.response.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The guide is done with, to the end or skipped.
fn finished(settings: &mut Settings) {
    settings.home.setup_seen = GUIDE;
}

/// Draws the setup over the whole window. Returns `true` while it's shown
/// (the panel isn't drawn then).
pub fn show(ctx: &Context, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) -> bool {
    // The first launch starts it, and the first launch after a version that
    // changed it; "Run setup again" starts it too.
    if state.wizard.is_none() && wanted(settings) {
        state.wizard = Some(Page::Welcome);
    }
    // For pictures of each page in tests: `SNAPERA_WIZARD=3` holds page 3.
    if !state.wizard_test_done
        && let Some(n) = std::env::var("SNAPERA_WIZARD").ok().and_then(|n| n.parse::<usize>().ok())
    {
        state.wizard = Page::ALL.get(n).copied();
        state.wizard_test_done = true;
    }
    let Some(page) = state.wizard else { return false };

    let mut go: Option<Page> = None;
    let mut finish = false;
    egui::CentralPanel::default().frame(egui::Frame::NONE.inner_margin(egui::Margin::same(28))).show(ctx, |ui| {
        // One column in the middle of the window: most of its width (up to
        // a comfortable line length) and all of its height, with the
        // buttons at the bottom and the page's own content between,
        // scrolling when the window is too short for it.
        let full = ui.max_rect();
        // Sized by the window, not by the panel's text size: big enough to
        // read from a chair, and it grows and shrinks as the window does.
        let size = (full.height() / 40.0).min(full.width() / 62.0).clamp(13.0, 30.0);
        let big = Look { text_size: size, ..*l };
        let l = &big;
        let width = (full.width() * 0.92).min(l.text_size * 50.0);
        let column = egui::Rect::from_center_size(full.center(), egui::vec2(width, full.height()));
        let mut column_ui = ui.new_child(egui::UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)));
        let ui = &mut column_ui;
        ui.set_width(width);
        // Everything a size up from the panel's: this is read, not scanned.
        for (style, font) in ui.style_mut().text_styles.iter_mut() {
            font.size = if *style == egui::TextStyle::Small { size * 0.86 } else { size };
        }
        ui.spacing_mut().item_spacing.y = size * 0.45;
        ui.spacing_mut().interact_size.y = size * 1.6;
        ui.spacing_mut().icon_width = size * 1.1;

        let at = Page::ALL.iter().position(|p| *p == page).unwrap_or(0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Setup  ·  step {} of {}", at + 1, Page::ALL.len())).color(l.text_faint));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if page != Page::Done
                    && ui
                        .link(RichText::new("Skip setup").color(l.text_faint))
                        .on_hover_text("Keeps what's chosen so far. You can run setup again from Settings.")
                        .clicked()
                {
                    finish = true;
                }
            });
        });
        // How far along, as a bar.
        let (bar, _) = ui.allocate_exact_size(egui::vec2(width, 4.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 2.0, with_alpha(l.text_faint, 0.25));
        let done_to = bar.left() + bar.width() * (at + 1) as f32 / Page::ALL.len() as f32;
        ui.painter().rect_filled(egui::Rect::from_min_max(bar.min, egui::pos2(done_to, bar.bottom())), 2.0, l.accent);
        ui.add_space(l.text_size * 1.2);
        ui.label(RichText::new(page.title()).font(theme::bold(l.text_size * 1.9)).color(l.text));
        ui.add_space(l.text_size * 0.8);

        let buttons = l.text_size * 4.2;
        let room = (ui.available_height() - buttons).max(120.0);
        egui::ScrollArea::vertical().id_salt(format!("setup {page:?}")).max_height(room).min_scrolled_height(room).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(width);
            match page {
                Page::Welcome => welcome(ui, l, settings.online.asked),
                Page::Camera => camera(ui, l, settings, info, actions),
                Page::Microphone => microphone(ui, l, settings, info, actions),
                Page::Output => output(ui, l, settings, info, actions),
                Page::Look => look(ui, l, settings),
                Page::Online => online(ui, l, settings),
                Page::StreamDeck => stream_deck(ui, l, settings, info, actions),
                Page::Avatar => avatar(ui, l, settings, state, info, actions, &mut finish),
                Page::Done => done(ui, l, settings),
            }
        });

        ui.add_space(l.text_size);
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(l.text_size * 1.4, l.text_size * 0.6);
            if page != Page::Welcome && button(ui, l, "Back").clicked() {
                go = Some(page.moved(-1));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let next = match page {
                    Page::Welcome => "Start",
                    Page::Done => "Open Snapera Live",
                    _ => "Next",
                };
                if primary_button(ui, l, next).clicked() {
                    if page == Page::Done {
                        finish = true;
                    } else {
                        go = Some(page.moved(1));
                    }
                }
            });
        });
    });

    if let Some(to) = go {
        state.wizard = Some(to);
        // (Seen and passed on from: that's a choice, also of what it was.)
        settings.home.output_chosen |= page == Page::Output && to == Page::Output.moved(1);
    }
    if finish {
        finished(settings);
        state.wizard = None;
        if !settings.online.asked {
            settings.online.asked = true;
            if settings.online.updates {
                crate::updates::check();
            }
        }
    }
    true
}

/// The first page. `again` for someone who had Snapera set up before.
fn welcome(ui: &mut Ui, l: &Look, again: bool) {
    if again {
        note(ui, l, "Snapera has a new look, and everything has moved to a clearer place. This is a quick tour of the setup.");
        ui.add_space(10.0);
        note(ui, l, "What you've already set stays as it is, along with your avatars, scenes and triggers. Click Next to keep what's chosen, or change it on the way.");
        ui.add_space(10.0);
        small(ui, l, "You only see this once. To see it again, use Run setup again in Settings.");
        return;
    }
    note(ui, l, "Snapera Live turns you into a 3D avatar. Your webcam watches your face and hands, and the avatar moves the way you do, live, for streams, calls and recordings.");
    ui.add_space(10.0);
    note(ui, l, "This takes about a minute. You'll pick your webcam and microphone, where your avatar should show up, and an avatar to start with.");
    ui.add_space(10.0);
    small(ui, l, "Nothing here is final: everything can be changed later, and you can run this setup again from Settings. The webcam's picture never leaves this PC.");
}

fn camera(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    note(ui, l, "Pick the webcam that faces you. You should see yourself below.");
    ui.add_space(8.0);
    let camera = &mut settings.camera;
    if info.cameras.is_empty() {
        ui.label(RichText::new("No webcam was found. Plug one in, then click Refresh.").color(l.warn));
    }
    for (i, name) in info.cameras.iter().enumerate() {
        let chosen = !camera.off && info.camera_selected == Some(i);
        if pick_one(ui, l, chosen, RichText::new(name).color(l.text)).clicked() {
            camera.off = false;
            camera.device = i as u32;
            camera.device_name = name.clone();
        }
    }
    if pick_one(ui, l, camera.off, RichText::new("No webcam for now").color(l.text_dim)).clicked() {
        camera.off = true;
    }
    ui.add_space(4.0);
    if button(ui, l, "Refresh").on_hover_text("Look for webcams again").clicked() {
        actions.push(Action::RefreshCameras);
    }
    ui.add_space(10.0);
    if camera.off {
        small(ui, l, "Without a webcam the avatar stands still. You can pick one later under Face and body.");
    } else {
        ui.scope(|ui| {
            ui.set_max_width(l.text_size * 26.0);
            preview_image(ui, l, true, info);
        });
        small(ui, l, "Sit so your face and, if you want hand tracking, your hands are in the picture. More light gives steadier tracking.");
    }
}

fn microphone(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    note(ui, l, "The webcam already moves the avatar's mouth. A microphone adds your voice, so the mouth keeps moving when the webcam can't see your face well.");
    ui.add_space(8.0);
    let voice = &mut settings.voice;
    ui.horizontal(|ui| {
        toggle(ui, l, &mut voice.enabled);
        ui.label(RichText::new("Use a microphone for lip sync").color(l.text));
    });
    ui.add_space(6.0);
    if !voice.enabled {
        small(ui, l, "The mouth follows the webcam only. You can turn this on later in the top bar.");
        return;
    }
    if pick_one(ui, l, voice.device.is_empty(), RichText::new("Windows' default microphone").color(l.text)).clicked() {
        voice.device.clear();
    }
    for name in info.mic.devices {
        if pick_one(ui, l, voice.device == *name, RichText::new(name).color(l.text)).clicked() {
            voice.device.clone_from(name);
        }
    }
    ui.add_space(4.0);
    if button(ui, l, "Refresh").clicked() {
        actions.push(Action::RefreshMicrophones);
    }
    ui.add_space(10.0);
    note(ui, l, "Say something. The bar should move when you talk:");
    voice_meter(ui, l, info.mic.db, voice.gate_db, info.mic.level > 0.0);
    small(ui, l, "The sound is only measured on this PC. Nothing is recorded, kept or sent anywhere.");
}

fn output(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    note(ui, l, "This is how other programs (OBS, Discord, Zoom) get your avatar. Pick the one that fits what you do; you can switch at any time at the top of the window.");
    ui.add_space(8.0);
    let now = settings.output.output_to();
    let mut pick = None;
    let camera_less: &[&str] = if info.vcam.supported {
        &["One-time install (Windows asks for permission)", "Colored background, not see-through"]
    } else {
        &["Needs Windows 11: not available on this PC", "Colored background, not see-through"]
    };
    // Side by side when there's room for three, else one under the other.
    let wide = ui.available_width() > l.text_size * 40.0;
    let mut cards = |uis: &mut [Ui]| {
        let n = uis.len();
        if choice(
            &mut uis[0],
            l,
            now == OutputTo::Spout,
            "Spout",
            Some("Recommended for OBS"),
            "Sends the avatar straight to OBS, from one graphics card memory to another.",
            &["Best picture, and the lightest on your PC", "See-through background: no green screen to key out"],
            &["Needs the free Spout plugin in OBS (Snapera shows how)", "For OBS and other Spout programs, not Discord or Zoom"],
        ) {
            pick = Some(OutputTo::Spout);
        }
        if choice(
            &mut uis[1 % n],
            l,
            now == OutputTo::Camera,
            "Snapera Camera",
            Some("For Discord, Zoom, Teams"),
            "Your avatar appears as a webcam named \"Snapera Camera\" that any program can pick.",
            &["Works anywhere a webcam does, calls included", "Nothing to set up in the other program"],
            camera_less,
        ) {
            pick = Some(OutputTo::Camera);
        }
        if choice(
            &mut uis[2 % n],
            l,
            now == OutputTo::Window,
            "OBS window",
            Some("Works everywhere"),
            "Snapera shows the avatar in a plain window, and OBS captures that window.",
            &["Nothing to install", "Works on Windows 10"],
            &["The window has to stay open", "Colored background you key out in OBS"],
        ) {
            pick = Some(OutputTo::Window);
        }
    };
    if wide {
        ui.columns(3, |columns| cards(columns));
    } else {
        cards(std::slice::from_mut(ui));
    }
    if let Some(to) = pick {
        settings.output.send_to(to);
    }
    if settings.output.output_to() == OutputTo::Camera && info.vcam.supported && !info.vcam.installed {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if primary_button(ui, l, "Install Snapera Camera").on_hover_text("One time only. Windows asks for permission.").clicked() {
                actions.push(Action::InstallCamera(true));
            }
            small(ui, l, "You can also do this later under Output.");
        });
        if let Some(problem) = &info.vcam.problem {
            ui.label(RichText::new(problem).color(l.warn));
        }
    }
}

fn look(ui: &mut Ui, l: &Look, settings: &mut Settings) {
    note(ui, l, "Only how Snapera's own window looks. It changes as you click, so try a few.");
    ui.add_space(10.0);
    let theme = &mut settings.theme;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Theme").color(l.text_dim));
        ui.add_space(8.0);
        segmented(ui, l, &mut theme.mode, &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")]);
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Color").color(l.text_dim));
        ui.add_space(8.0);
        for (color, name) in ACCENTS {
            if swatch(ui, l, color, theme.accent == color, name).clicked() {
                theme.accent = color;
            }
        }
    });
    ui.add_space(10.0);
    small(ui, l, "More under Settings: text size, corners, spacing and your own colors.");
}

fn online(ui: &mut Ui, l: &Look, settings: &mut Settings) {
    note(ui, l, "Tracking and your avatar run entirely on this PC. These extras are the only things that use the internet. Switch off any you don't want.");
    ui.add_space(10.0);
    online_choices(ui, l, &mut settings.online);
    ui.add_space(6.0);
    small(ui, l, "There are no accounts, analytics or telemetry either way.");
}

fn stream_deck(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    note(ui, l, "Optional. With Elgato's Stream Deck app, Snapera can have its own buttons there: set off a trigger, load a scene, show or hide a prop, switch avatar.");
    ui.add_space(10.0);
    super::panel::stream_deck_rows(ui, l, settings, info, actions);
    ui.add_space(6.0);
    small(ui, l, "Skip this if you don't have one. You can find this later under Triggers, Connections.");
}

#[allow(clippy::too_many_arguments)]
fn avatar(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>, finish: &mut bool) {
    note(ui, l, "An avatar is the character you appear as. Snapera comes with one so you can start right away, and you can add as many as you like.");
    ui.add_space(10.0);
    let name = std::path::Path::new(&settings.avatar.file).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    // The avatar as it is right now: it already follows the camera.
    if let Some((texture, size)) = info.output.filter(|(_, size)| size.x > 0.0 && size.y > 0.0) {
        let width = (l.text_size * 19.0).min(ui.available_width());
        let shown = egui::vec2(width, width * size.y / size.x);
        ui.add(egui::Image::new(egui::load::SizedTexture::new(texture, shown)).corner_radius(theme::radius(l.control_radius)));
        let moving = if settings.camera.off { "" } else { " Move your head: it's live." };
        small(ui, l, &format!("This is {}.{moving}", if name.is_empty() { "your avatar" } else { name.as_str() }));
    } else if !name.is_empty() {
        ui.label(RichText::new(format!("Starting with: {name}")).color(l.text));
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if button(ui, l, "Add my own file…")
            .on_hover_text("A .vrm avatar, a rigged .glb, .gltf or .fbx character, an MMD model (.pmx), a Unity package, or the .zip it was downloaded in")
            .clicked()
        {
            actions.push(Action::AddAvatar);
        }
        if settings.online.browse
            && button(ui, l, "Find a free one").on_hover_text("Finishes setup and opens the Find more page").clicked()
        {
            state.section = Section::Find;
            *finish = true;
        }
    });
    if let Some((ok, text)) = &info.library_notice {
        ui.add_space(6.0);
        ui.label(RichText::new(text).color(if *ok { l.good } else { l.warn }));
    }
    ui.add_space(6.0);
    small(ui, l, "You can add more at any time: free ones on the Find more page, your own files on the Avatar page.");
    if !settings.online.browse {
        ui.add_space(4.0);
        small(ui, l, "Find more is switched off. Go back to Online features to switch it on.");
    }
}

/// The parts of the main window, as fractions of a picture of it: the bar
/// along the top, the list of sections, the chosen section's controls, and
/// the avatar. Each with its number and what to say about it.
const PARTS: [(&str, &str, [f32; 4]); 4] = [
    ("Top bar", "shows if Snapera sees you, and switches your voice, your webcam and where your avatar goes.", [0.0, 0.0, 1.0, 0.13]),
    ("Menu", "every page. Start with Home: it walks you through the rest.", [0.0, 0.13, 0.13, 1.0]),
    ("Controls", "the settings of the page you opened. The small \"i\" next to a setting explains it.", [0.13, 0.13, 0.42, 1.0]),
    ("Your avatar", "live, the way others will see you. You can drag the avatar and props right on the picture.", [0.42, 0.13, 1.0, 1.0]),
];

/// A small drawing of the main window with its parts numbered.
fn window_drawing(ui: &mut Ui, l: &Look) {
    let width = (l.text_size * 22.0).min(ui.available_width());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, width * 0.46), egui::Sense::hover());
    let painter = ui.painter();
    let round = theme::radius(l.control_radius);
    painter.rect_filled(rect, round, with_alpha(l.text_faint, 0.10));
    let gap = (l.text_size * 0.18).max(1.0);
    for (n, (name, _, [x0, y0, x1, y1])) in PARTS.iter().enumerate() {
        let part = egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * x0, rect.top() + rect.height() * y0),
            egui::pos2(rect.left() + rect.width() * x1, rect.top() + rect.height() * y1),
        )
        .shrink(gap);
        // The avatar's part stands out: it's what the window is for.
        let fill = if n == 3 { with_alpha(l.accent, 0.22) } else { with_alpha(l.text_faint, 0.16) };
        painter.rect_filled(part, round, fill);
        let dot = l.text_size * 0.85;
        let center = if part.width() > part.height() * 3.0 {
            egui::pos2(part.left() + dot * 1.5, part.center().y)
        } else {
            egui::pos2(part.center().x, part.top() + dot * 1.6)
        };
        painter.circle_filled(center, dot, l.accent);
        painter.text(center, egui::Align2::CENTER_CENTER, (n + 1).to_string(), egui::FontId::proportional(l.text_size), l.on_accent);
        // The wide parts have room for their name too.
        if part.width() > l.text_size * 7.0 {
            let at = if part.width() > part.height() * 3.0 {
                (egui::pos2(center.x + dot * 1.6, center.y), egui::Align2::LEFT_CENTER)
            } else {
                (egui::pos2(center.x, center.y + dot * 2.0), egui::Align2::CENTER_CENTER)
            };
            painter.text(at.0, at.1, *name, egui::FontId::proportional(l.text_size * 0.9), l.text_dim);
        }
    }
}

fn done(ui: &mut Ui, l: &Look, settings: &Settings) {
    note(ui, l, "That's everything Snapera needs. This is the window you're about to see:");
    ui.add_space(6.0);
    window_drawing(ui, l);
    ui.add_space(6.0);
    for (n, (name, what, _)) in PARTS.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{}  {name}:", n + 1)).color(l.text).strong());
            ui.label(RichText::new(*what).color(l.text_dim));
        });
    }
    ui.add_space(8.0);
    let next = match settings.output.output_to() {
        OutputTo::Spout => "Next step in OBS: add a \"Spout2 Capture\" source. The Output page shows how to get the plugin.",
        OutputTo::Camera => "Next step in your other program: pick the webcam named \"Snapera Camera\".",
        OutputTo::Window => "Next step in OBS: add a \"Window Capture\" source and pick the Snapera window.",
    };
    note(ui, l, next);
    small(ui, l, "You can come back to this setup any time: Settings, \"Run setup again\".");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_go_forward_and_back_and_stop_at_the_ends() {
        assert_eq!(Page::Welcome.moved(1), Page::Camera);
        assert_eq!(Page::Camera.moved(-1), Page::Welcome);
        assert_eq!(Page::Welcome.moved(-1), Page::Welcome);
        assert_eq!(Page::Done.moved(1), Page::Done);
        assert_eq!(Page::Avatar.moved(1), Page::Done);
        assert_eq!(Page::Online.moved(1), Page::StreamDeck);
    }

    #[test]
    fn the_window_drawing_has_no_gaps_or_overlaps() {
        // The four parts cover the whole picture exactly once.
        let area: f32 = PARTS.iter().map(|(_, _, [x0, y0, x1, y1])| (x1 - x0) * (y1 - y0)).sum();
        assert!((area - 1.0).abs() < 1e-5, "{area}");
    }

    #[test]
    fn everyone_sees_the_new_guide_once() {
        // Someone new.
        let mut settings = Settings::default();
        assert!(wanted(&settings));
        // Someone who set Snapera up before the guide was renewed: their
        // file says nothing about it.
        settings = serde_json::from_str(r#"{"online":{"asked":true},"home":{"set_up":true}}"#).unwrap();
        assert!(wanted(&settings));
        // Been through it, or skipped it: never again, also from the file.
        finished(&mut settings);
        assert!(!wanted(&settings));
        let kept: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(!wanted(&kept));
        assert!(kept.online.asked && kept.home.set_up, "what was set stays");
    }

    #[test]
    fn every_page_has_a_title() {
        for page in Page::ALL {
            assert!(!page.title().is_empty());
        }
    }
}
