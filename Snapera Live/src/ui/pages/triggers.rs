//! The Triggers page: triggers and what sets them off (chat, keys, the
//! Stream Deck, other programs).

use crate::settings::Settings;
use crate::triggers::{Platform, Then, Trigger, When, Who};
use crate::twitch::Status as TwitchStatus;
use crate::ui::theme::{Look, radius};
use snapera_shared::look::icons::Icon;
use crate::ui::widgets::{Head, button, card_with, danger_button, fold, list_item_room, note, page_head, row_tip, tabs, chip, primary_button, row, segmented, slider_tip, toggle, field};
use crate::youtube::Status as YouTubeStatus;
use egui::{RichText, Ui, Vec2};
use crate::ui::panel::{Action, PanelInfo, PanelState, Section, SettingsTab, TriggersTab};

/// A trigger's event, in a few words.
pub(crate) fn when_words(when: &When) -> String {
    match when {
        When::ChatCommand { command, who } => {
            let who = match who {
                Who::Everyone => "",
                Who::Subscribers => " from a subscriber",
                Who::Moderators => " from a moderator",
                Who::Broadcaster => " from you",
            };
            format!("\"{}\" in chat{who}", command.trim())
        }
        When::Redeem { reward } => format!("\"{}\" redeemed", reward.trim()),
        When::Follow => "a follow".to_owned(),
        When::Subscribe => "a sub".to_owned(),
        When::GiftSubs { at_least } => format!("{at_least}+ gifted subs"),
        When::Raid { at_least } => format!("a raid of {at_least}+"),
        When::Bits { at_least } => format!("{at_least}+ bits"),
        When::YouTubeCommand { command, who } => {
            let who = match who {
                Who::Everyone => "",
                Who::Subscribers => " from a member",
                Who::Moderators => " from a moderator",
                Who::Broadcaster => " from you",
            };
            format!("\"{}\" in chat{who}", command.trim())
        }
        When::SuperChat { at_least } => format!("a Super Chat of {at_least:.0}+"),
        When::Member => "a new member".to_owned(),
        When::GiftMembers { at_least } => format!("{at_least}+ gifted memberships"),
        When::AnyCommand { command, .. } => format!("\"{}\" in any chat", command.trim()),
        When::KickCommand { command, .. } => format!("\"{}\" in Kick chat", command.trim()),
        When::KickFollow => "a Kick follow".to_owned(),
        When::KickSub => "a Kick sub".to_owned(),
        When::KickGift { at_least } => format!("{at_least}+ gifted Kick subs"),
        When::AnySub => "a new sub or member".to_owned(),
        When::AnyGift { at_least } => format!("{at_least}+ gifted subs or memberships"),
        When::Shortcut { key } => match crate::shortcuts::key_name(key) {
            Some(name) => name,
            None if key.trim().is_empty() => "from outside".to_owned(),
            None => format!("\"{}\" (not a key)", key.trim()),
        },
    }
}

/// What a trigger does, in a few words.
pub(crate) fn then_words(then: &Then) -> String {
    match then {
        Then::Scene { file } if file.is_empty() => "load a scene (none picked)".to_owned(),
        Then::Scene { file } => format!("load scene {}", crate::library::scene_name(file)),
        Then::Pose { file } if file.is_empty() => "take a pose (none picked)".to_owned(),
        Then::Pose { file } => format!("take the pose of {}", crate::library::scene_name(file)),
        Then::Prop { name, show } if name.is_empty() => {
            format!("{} a prop (none picked)", if *show { "show" } else { "hide" })
        }
        Then::Prop { name, show } => format!("{} {name}", if *show { "show" } else { "hide" }),
        Then::Animation { file } if file.is_empty() => "play an animation (none picked)".to_owned(),
        Then::Animation { file } => format!("play {}", file.rsplit('/').next().unwrap_or(file)),
        Then::Part { name, .. } if name.is_empty() => "turn a switch of the avatar (none picked)".to_owned(),
        Then::Part { name, piece, on } => format!("{} {}", match (*piece, *on) { (true, true) => "show", (true, false) => "hide", (false, true) => "turn on", (false, false) => "turn off" }, crate::translate::shown(name)),
        Then::Avatar { file, .. } if file.is_empty() => "switch avatar (none picked)".to_owned(),
        Then::Avatar { file, animation } if animation.is_empty() => format!("switch to {}", crate::settings::avatar_key(file)),
        Then::Avatar { file, animation } => format!("switch to {} and play {}", crate::settings::avatar_key(file), animation.rsplit('/').next().unwrap_or(animation)),
    }
}

/// The amount box of triggers that need at least so many.
pub(crate) fn at_least_row(ui: &mut Ui, l: &Look, label: &str, value: &mut u32, unit: &str) {
    row(ui, l, label, |ui| {
        ui.add(egui::DragValue::new(value).range(1..=1_000_000).speed(1.0).suffix(unit));
    });
}

pub(crate) fn trigger_editor(
    ui: &mut Ui,
    l: &Look,
    trigger: &mut Trigger,
    props: &[String],
    info: &PanelInfo,
    platform: Platform,
    used: &[(String, String)],
) {
    row(ui, l, "Name", |ui| {
        field(ui, l, &mut trigger.name, ui.available_width(), "Name");
    });
    // When
    type Kind = (&'static str, fn() -> When);
    const YOUTUBE: [Kind; 4] = [
        ("A chat command", || When::new_for(Platform::YouTube)),
        ("A Super Chat or Super Sticker", || When::SuperChat { at_least: 1.0 }),
        ("A new member", || When::Member),
        ("Gifted memberships", || When::GiftMembers { at_least: 1 }),
    ];
    const TWITCH: [Kind; 7] = [
        ("A chat command", When::default),
        ("A channel point reward", || When::Redeem { reward: String::new() }),
        ("A follow", || When::Follow),
        ("A sub", || When::Subscribe),
        ("Gifted subs", || When::GiftSubs { at_least: 1 }),
        ("A raid", || When::Raid { at_least: 1 }),
        ("Bits", || When::Bits { at_least: 100 }),
    ];
    // Every platform's, in one list: first what goes for all of them.
    const STREAM: [Kind; 19] = [
        ("Any platform: a chat command", || When::new_for(Platform::All)),
        ("Any platform: a new sub or member", || When::AnySub),
        ("Any platform: gifted subs or memberships", || When::AnyGift { at_least: 1 }),
        ("Twitch: a chat command", TWITCH[0].1),
        ("Twitch: a channel point reward", TWITCH[1].1),
        ("Twitch: a follow", TWITCH[2].1),
        ("Twitch: a sub", TWITCH[3].1),
        ("Twitch: gifted subs", TWITCH[4].1),
        ("Twitch: a raid", TWITCH[5].1),
        ("Twitch: bits", TWITCH[6].1),
        ("YouTube: a chat command", YOUTUBE[0].1),
        ("YouTube: a Super Chat or Super Sticker", YOUTUBE[1].1),
        ("YouTube: a new member", YOUTUBE[2].1),
        ("YouTube: gifted memberships", YOUTUBE[3].1),
        ("Kick: a chat command", || When::new_for(Platform::Kick)),
        ("Kick: a follow", || When::KickFollow),
        ("Kick: a sub", || When::KickSub),
        ("Kick: gifted subs", || When::KickGift { at_least: 1 }),
        ("A key on your keyboard (or another program)", || When::new_for(Platform::Local)),
    ];
    let _ = platform;
    let kinds: &[Kind] = &STREAM;
    let kind = match trigger.when {
        When::Shortcut { .. } => 18,
        When::KickFollow => 15,
        When::KickSub => 16,
        When::KickGift { .. } => 17,
        When::AnyCommand { .. } => 0,
        When::AnySub => 1,
        When::AnyGift { .. } => 2,
        When::KickCommand { .. } => 14,
        When::YouTubeCommand { .. } => 10,
        When::SuperChat { .. } => 11,
        When::Member => 12,
        When::GiftMembers { .. } => 13,
        When::ChatCommand { .. } => 3,
        When::Redeem { .. } => 4,
        When::Follow => 5,
        When::Subscribe => 6,
        When::GiftSubs { .. } => 7,
        When::Raid { .. } => 8,
        When::Bits { .. } => 9,
    };
    row(ui, l, "When", |ui| {
        egui::ComboBox::from_id_salt("trigger_when")
            .width(ui.available_width())
            .selected_text(kinds[kind].0)
            .show_ui(ui, |ui| {
                for (i, (name, make)) in kinds.iter().enumerate() {
                    if ui.selectable_label(i == kind, *name).clicked() && i != kind {
                        trigger.when = make();
                    }
                }
            });
    });
    match &mut trigger.when {
        When::ChatCommand { command, who } => {
            row(ui, l, "Command", |ui| {
                field(ui, l, command, ui.available_width(), "!wave");
            });
            row(ui, l, "From", |ui| {
                segmented(
                    ui,
                    l,
                    who,
                    &[
                        (Who::Everyone, "Anyone"),
                        (Who::Subscribers, "Subs"),
                        (Who::Moderators, "Mods"),
                        (Who::Broadcaster, "Only me"),
                    ],
                );
            });
        }
        When::Redeem { reward } => {
            row(ui, l, "Reward", |ui| {
                field(ui, l, reward, ui.available_width(), "The reward's title, as on Twitch");
            });
        }
        When::GiftSubs { at_least } | When::KickGift { at_least } => at_least_row(ui, l, "At least", at_least, " subs"),
        When::Raid { at_least } => at_least_row(ui, l, "At least", at_least, " viewers"),
        When::Bits { at_least } => at_least_row(ui, l, "At least", at_least, " bits"),
        When::YouTubeCommand { command, who } => {
            row(ui, l, "Command", |ui| {
                field(ui, l, command, ui.available_width(), "!wave");
            });
            row(ui, l, "From", |ui| {
                segmented(
                    ui,
                    l,
                    who,
                    &[
                        (Who::Everyone, "Anyone"),
                        (Who::Subscribers, "Members"),
                        (Who::Moderators, "Mods"),
                        (Who::Broadcaster, "Only me"),
                    ],
                );
            });
        }
        When::SuperChat { at_least } => {
            row(ui, l, "At least", |ui| {
                ui.add(egui::DragValue::new(at_least).range(0.0..=100_000.0).speed(0.5).fixed_decimals(2));
            });
            ui.label(
                RichText::new("The number alone counts: 5 means $5, €5 or ¥5.")
                    .color(l.text_faint)
                    .small(),
            );
        }
        When::GiftMembers { at_least } => at_least_row(ui, l, "At least", at_least, " memberships"),
        When::Follow | When::Subscribe | When::Member | When::AnySub | When::KickFollow | When::KickSub => {}
        When::AnyGift { at_least } => at_least_row(ui, l, "At least", at_least, " gifted"),
        When::AnyCommand { command, who } | When::KickCommand { command, who } => {
            row(ui, l, "Command", |ui| {
                field(ui, l, command, ui.available_width(), "!wave");
            });
            row(ui, l, "From", |ui| {
                segmented(
                    ui,
                    l,
                    who,
                    &[(Who::Everyone, "Anyone"), (Who::Subscribers, "Subs / members"), (Who::Moderators, "Mods"), (Who::Broadcaster, "Only me")],
                );
            });
        }
        When::Shortcut { key } => {
            let record_id = egui::Id::new("record_trigger_key");
            let shown = crate::shortcuts::key_name(key);
            row(ui, l, "Hotkey", |ui| {
                let text = shown.clone().unwrap_or_else(|| "Click to set a hotkey".to_owned());
                let color = if shown.is_some() { l.text } else { l.text_dim };
                let boxed = ui
                    .add(egui::Button::new(RichText::new(text).color(color).strong()).min_size(Vec2::new(l.text_size * 12.0, ui.spacing().interact_size.y)).corner_radius(radius(l.control_radius)))
                    .on_hover_text("Click, then press the key (with Ctrl, Shift or Alt if you like)");
                if boxed.clicked() {
                    ui.data_mut(|d| d.insert_temp(record_id, trigger.id));
                }
                if shown.is_some() && button(ui, l, "Clear").clicked() {
                    key.clear();
                }
            });
            if ui.data(|d| d.get_temp::<u64>(record_id)) == Some(trigger.id) {
                crate::shortcuts::recording_now();
                let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let modal = egui::Modal::new(egui::Id::new("record_trigger_key_modal")).show(ui.ctx(), |ui| {
                    ui.set_width(l.text_size * 24.0);
                    ui.label(RichText::new("Record a hotkey").color(l.text).strong());
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new("Press the key now: a letter, a digit, a number-pad digit or F1 to F24, with Ctrl, Shift or Alt held if you like.").color(l.text_dim),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    if button(ui, l, "Cancel (Esc)").clicked() {
                        close = true;
                    }
                });
                if let Some(pressed) = crate::shortcuts::held_now().filter(|_| !close) {
                    *key = pressed;
                    close = true;
                }
                if close || modal.should_close() {
                    ui.data_mut(|d| d.remove::<u64>(record_id));
                }
            }
            let name = crate::shortcuts::key_name(key);
            if let Some(name) = &name {
                if let Some((_, other)) = used.iter().find(|(k, _)| k == name) {
                    ui.add(egui::Label::new(RichText::new(format!("{name} is also the key for \"{other}\", so both will happen.")).color(l.warn).small()).wrap());
                }
                if let Some(warning) = crate::shortcuts::key_warning(key) {
                    ui.add(egui::Label::new(RichText::new(warning).color(l.warn).small()).wrap());
                }
            }
            let (text, color) = match name {
                None => ("No key yet. Another program can still use this trigger by its name.".to_owned(), l.text_faint),
                Some(name) => (format!("Happens when you press {name}, in any program."), l.good),
            };
            ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
        }
    }

    // Do
    let doing = match trigger.then {
        Then::Scene { .. } => 0,
        Then::Pose { .. } => 1,
        Then::Prop { show: true, .. } => 2,
        Then::Prop { show: false, .. } => 3,
        Then::Animation { .. } => 4,
        Then::Avatar { .. } => 5,
        Then::Part { piece: false, on: true, .. } => 6,
        Then::Part { piece: false, on: false, .. } => 7,
        Then::Part { piece: true, on: true, .. } => 8,
        Then::Part { piece: true, on: false, .. } => 9,
    };
    let names = [
        "Load a scene",
        "Take a scene's pose",
        "Show a prop",
        "Hide a prop",
        "Play an animation",
        "Switch to another avatar",
        "Turn one of the avatar's switches on",
        "Turn one of the avatar's switches off",
        "Show a part of the avatar",
        "Hide a part of the avatar",
    ];
    row(ui, l, "Do", |ui| {
        egui::ComboBox::from_id_salt("trigger_do")
            .width(ui.available_width())
            .selected_text(names[doing])
            .show_ui(ui, |ui| {
                for (i, name) in names.iter().enumerate() {
                    if ui.selectable_label(i == doing, *name).clicked() && i != doing {
                        // What was picked carries over where it can.
                        let (file, prop) = match &trigger.then {
                            Then::Scene { file } | Then::Pose { file } => (file.clone(), String::new()),
                            Then::Prop { name, .. } => (String::new(), name.clone()),
                            Then::Animation { .. } | Then::Avatar { .. } | Then::Part { .. } => (String::new(), String::new()),
                        };
                        let clip = match &trigger.then {
                            Then::Animation { file } => file.clone(),
                            Then::Avatar { animation, .. } => animation.clone(),
                            _ => String::new(),
                        };
                        // (A switch or a piece stays picked between on and
                        // off, and show and hide.)
                        let part = match &trigger.then {
                            Then::Part { name, piece, .. } if *piece == (i >= 8) => name.clone(),
                            _ => String::new(),
                        };
                        trigger.then = match i {
                            6..=9 => Then::Part { name: part, piece: i >= 8, on: i % 2 == 0 },
                            0 => Then::Scene { file },
                            1 => Then::Pose { file },
                            4 => Then::Animation { file: clip },
                            5 => Then::Avatar { file: String::new(), animation: clip },
                            2 => Then::Prop { name: prop, show: true },
                            _ => Then::Prop { name: prop, show: false },
                        };
                    }
                }
            });
    });
    match &mut trigger.then {
        Then::Scene { file } | Then::Pose { file } => {
            row(ui, l, "Scene", |ui| {
                let shown = if file.is_empty() {
                    "Pick a scene".to_owned()
                } else {
                    crate::library::scene_name(file).to_owned()
                };
                egui::ComboBox::from_id_salt("trigger_scene")
                    .width(ui.available_width())
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for entry in info.scene_files {
                            if ui.selectable_label(*file == entry.file, &entry.name).clicked() {
                                file.clone_from(&entry.file);
                            }
                        }
                    });
            });
            if info.scene_files.is_empty() {
                ui.label(
                    RichText::new("This avatar has no saved scenes yet. Save one on the Scene and props page.")
                        .color(l.text_faint)
                        .small(),
                );
            }
        }
        Then::Animation { file } => {
            row(ui, l, "Animation", |ui| {
                let shown = info.clips.iter().find(|(f, _)| f == file).map_or("Pick an animation", |(_, name)| name.as_str()).to_owned();
                egui::ComboBox::from_id_salt("trigger_clip").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                    for (clip, name) in info.clips {
                        if ui.selectable_label(file == clip, name).clicked() {
                            file.clone_from(clip);
                        }
                    }
                });
            });
            if info.clips.is_empty() {
                ui.label(RichText::new("No animations yet. Add one on the Avatar page, under Pose and moves.").color(l.text_faint).small());
            }
        }
        Then::Avatar { file, animation } => {
            row(ui, l, "Avatar", |ui| {
                let shown = if file.is_empty() { "Pick an avatar".to_owned() } else { crate::settings::avatar_key(file) };
                egui::ComboBox::from_id_salt("trigger_avatar").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                    for entry in info.avatars {
                        if ui.selectable_label(*file == entry.file, &entry.name).clicked() {
                            file.clone_from(&entry.file);
                        }
                    }
                });
            });
            row(ui, l, "Then play", |ui| {
                let shown = info.clips.iter().find(|(f, _)| f == animation).map_or("Nothing", |(_, name)| name.as_str()).to_owned();
                egui::ComboBox::from_id_salt("trigger_avatar_clip").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_label(animation.is_empty(), "Nothing").clicked() {
                        animation.clear();
                    }
                    for (clip, name) in info.clips {
                        if ui.selectable_label(animation == clip, name).clicked() {
                            animation.clone_from(clip);
                        }
                    }
                });
            });
            ui.add(
                egui::Label::new(
                    RichText::new("The other avatar has its own triggers. Set Lasts above 0 to switch back by itself.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
        }
        Then::Part { name, piece, .. } => {
            let has = crate::parts::current();
            let list: Vec<&String> = if *piece { has.parts.iter().map(|(n, _)| n).collect() } else { has.toggles.iter().map(|t| &t.name).collect() };
            row(ui, l, if *piece { "Part" } else { "Switch" }, |ui| {
                let shown = if name.is_empty() { if *piece { "Pick a part" } else { "Pick a switch" }.to_owned() } else { crate::translate::shown(name) };
                egui::ComboBox::from_id_salt("trigger_part").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                    for one in &list {
                        if ui.selectable_label(name == *one, crate::translate::shown(one)).clicked() {
                            name.clone_from(one);
                        }
                    }
                });
            });
            let note = if list.is_empty() && !*piece {
                "This avatar has no switches. Avatars from Unity packages often do."
            } else {
                "Works on avatars that have a part or switch with this name."
            };
            ui.add(egui::Label::new(RichText::new(note).color(l.text_faint).small()).wrap());
        }
        Then::Prop { name, .. } => {
            row(ui, l, "Prop", |ui| {
                let shown = if name.is_empty() { "Pick a prop" } else { name.as_str() }.to_owned();
                egui::ComboBox::from_id_salt("trigger_prop")
                    .width(ui.available_width())
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for prop in props {
                            if ui.selectable_label(name == prop, prop).clicked() {
                                name.clone_from(prop);
                            }
                        }
                    });
            });
            ui.label(
                RichText::new("Works in any scene that has a prop with this name.")
                    .color(l.text_faint)
                    .small(),
            );
        }
    }
    slider_tip(ui, l, "Lasts", "How long until everything goes back to how it was. 0 means it stays.", &mut trigger.seconds, 0.0..=120.0, " s", 0);
    slider_tip(ui, l, "Wait between", "The shortest time before this trigger can happen again.", &mut trigger.cooldown, 0.0..=300.0, " s", 0);
}

/// Starts signing in to `site`, on the page that shows the code.
pub(crate) fn begin_sign_in(site: Platform, state: &mut PanelState, actions: &mut Vec<Action>) {
    state.section = Section::Settings;
    state.tabs.settings = SettingsTab::Accounts;
    actions.push(match site {
        Platform::YouTube => Action::YouTubeConnect,
        _ => Action::TwitchConnect,
    });
}

/// Twitch or YouTube in a line: signed in or not, listening or not. The
/// account itself is under Settings, in Accounts.
pub(crate) fn sign_in_row(ui: &mut Ui, l: &Look, site: Platform, settings: &Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    let youtube = site == Platform::YouTube;
    let (name, signed_in) = if youtube {
        ("YouTube", !settings.youtube.refresh_token.is_empty())
    } else {
        ("Twitch", !settings.twitch.refresh_token.is_empty())
    };
    let (dot, text, listening) = if youtube {
        match &info.youtube {
            YouTubeStatus::Connected { channel } => (l.good, format!("Listening to {channel}"), true),
            YouTubeStatus::Waiting { channel } => (l.warn, format!("{channel} isn't live yet"), true),
            YouTubeStatus::Starting => (l.accent, "Connecting…".to_owned(), true),
            YouTubeStatus::Reconnecting => (l.warn, "Connecting again…".to_owned(), true),
            YouTubeStatus::Code { .. } => (l.accent, "Waiting for you to sign in".to_owned(), false),
            YouTubeStatus::Failed(_) => (l.warn, "Couldn't connect".to_owned(), false),
            YouTubeStatus::Off => (l.text_faint, if signed_in { "Not listening" } else { "Not signed in" }.to_owned(), false),
        }
    } else {
        match &info.twitch {
            TwitchStatus::Connected { login, .. } => (l.good, format!("Listening to {login}"), true),
            TwitchStatus::Starting => (l.accent, "Connecting…".to_owned(), true),
            TwitchStatus::Reconnecting => (l.warn, "Connecting again…".to_owned(), true),
            TwitchStatus::Code { .. } => (l.accent, "Waiting for you to sign in".to_owned(), false),
            TwitchStatus::Failed(_) => (l.warn, "Couldn't connect".to_owned(), false),
            TwitchStatus::Off => (l.text_faint, if signed_in { "Not listening" } else { "Not signed in" }.to_owned(), false),
        }
    };
    let signing_in = if youtube { matches!(info.youtube, YouTubeStatus::Code { .. }) } else { matches!(info.twitch, TwitchStatus::Code { .. }) };
    row(ui, l, name, |ui| {
        chip(ui, l, dot, &text);
        if signing_in {
            // (The code to type is on the Accounts tab.)
            if primary_button(ui, l, "Finish signing in").clicked() {
                state.section = Section::Settings;
                state.tabs.settings = SettingsTab::Accounts;
            }
            return;
        }
        if listening {
            if button(ui, l, "Stop listening").clicked() {
                actions.push(if youtube { Action::YouTubeDisconnect } else { Action::TwitchDisconnect });
            }
        } else if signed_in {
            if primary_button(ui, l, "Start listening").clicked() {
                actions.push(if youtube { Action::YouTubeConnect } else { Action::TwitchConnect });
            }
        } else if primary_button(ui, l, "Sign in").clicked() {
            begin_sign_in(site, state, actions);
        }
    });

}

/// Kick: the channel's name, and whether Snapera is listening to its chat.
pub(crate) fn kick_card(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    use crate::kick::Status;
    let head = Head { icon: None, title: "Kick", line: Some("No sign-in needed: Snapera reads your channel's public chat.") };
    card_with(ui, l, head, |_| {}, |ui| {
        let k = &mut settings.kick;
        let (dot, text, listening) = match &info.kick {
            Status::Connected { channel } => (l.good, format!("Listening to {channel}"), true),
            Status::Starting => (l.accent, "Connecting…".to_owned(), true),
            Status::Reconnecting => (l.warn, "Connecting again…".to_owned(), true),
            _ => (l.text_faint, "Not listening".to_owned(), false),
        };
        row(ui, l, "Channel", |ui| {
            let before = k.channel.clone();
            ui.add_enabled_ui(!listening, |ui| field(ui, l, &mut k.channel, ui.available_width(), "your channel's name"));
            if k.channel != before {
                // (Another channel has another chat room.)
                k.chatroom = 0;
            }
        });
        row(ui, l, "Chat", |ui| {
            chip(ui, l, dot, &text);
            if listening {
                if button(ui, l, "Stop listening").clicked() {
                    actions.push(Action::KickDisconnect);
                }
            } else if primary_button(ui, l, "Start listening").clicked() {
                actions.push(Action::KickConnect);
            }
        });
        row_tip(ui, l, "At start", "Starts listening when Snapera opens.", |ui| toggle(ui, l, &mut k.connect_at_start));
        if let Status::Failed(why) = &info.kick {
            ui.add(egui::Label::new(RichText::new(why).color(l.warn).small()).wrap());
            row(ui, l, "Chat room", |ui| {
                ui.add(egui::DragValue::new(&mut k.chatroom).speed(0.0));
                ui.label(RichText::new("The chat room's number, if Kick won't say: open kick.com/api/v2/channels/<name> in a browser and look for \"chatroom\":{\"id\":").color(l.text_faint).small());
            });
        }
    });
}

/// The Triggers page.
pub(crate) fn show(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    page_head(ui, l, "Triggers", "Make things happen from your chat, a key, or a Stream Deck.");
    tabs(ui, l, &mut state.tabs.triggers, TriggersTab::ALL);
    match state.tabs.triggers {
        TriggersTab::Yours => your_triggers(ui, l, settings, state, info, actions),
        TriggersTab::Connections => connections(ui, l, settings, state, info, actions),
    }
}

/// What Snapera listens to: chats, other programs, a Stream Deck.
fn connections(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    let online = settings.online;
    let head = Head { icon: Some(Icon::Voice), title: "Stream chat", line: Some("Where Snapera listens for commands, follows, subs and rewards.") };
    card_with(ui, l, head, |_| {}, |ui| {
        if online.twitch {
            sign_in_row(ui, l, Platform::Twitch, settings, state, info, actions);
        }
        if online.youtube {
            sign_in_row(ui, l, Platform::YouTube, settings, state, info, actions);
        }
        if !(online.twitch || online.youtube) {
            note(ui, l, "Twitch and YouTube are switched off in Settings, under Online features.");
        }
    });
    if online.kick {
        kick_card(ui, l, settings, info, actions);
    }
    let head = Head { icon: Some(Icon::Triggers), title: "Stream Deck", line: Some("Buttons for your scenes, props and triggers.") };
    card_with(ui, l, head, |_| {}, |ui| stream_deck_rows(ui, l, settings, info, actions));
    let head = Head { icon: None, title: "Other programs", line: Some("Let a script, a bookmark or another app on this PC control Snapera.") };
    card_with(ui, l, head, |_| {}, |ui| {
        row_tip(ui, l, "Allow", "Only programs on this PC can do this, never the internet or your network.", |ui| toggle(ui, l, &mut settings.control.api));
        if !settings.control.listening() {
            return;
        }
        if let Some(problem) = info.control_problem {
            ui.label(RichText::new(problem).color(l.warn));
        }
        fold(ui, l, "addresses", "Addresses to open", "For scripts and buttons", |ui| {
            let base = format!("http://127.0.0.1:{}", crate::shortcuts::API_PORT);
            let trigger = state.selected_trigger.and_then(|id| settings.triggers.iter().find(|t| t.id == id)).or(settings.triggers.first());
            let first = trigger.map_or("<name>".to_owned(), |t| t.name.trim().replace(' ', "%20"));
            let second = settings.props.first().map_or_else(|| format!("{base}/scene/<name>"), |p| format!("{base}/prop/{}/hide", p.name.trim().replace(' ', "%20")));
            note(ui, l, "Opening an address does what it says. For example:");
            for link in [format!("{base}/trigger/{first}"), second] {
                ui.horizontal(|ui| {
                    if button(ui, l, "Copy").clicked() {
                        ui.ctx().copy_text(link.clone());
                    }
                    ui.add(egui::Label::new(RichText::new(&link).color(l.text_dim)).truncate());
                });
            }
            note(ui, l, "After the number, write trigger, scene, pose, prop, animation, avatar, switch or piece, then a name. Props, switches and pieces turn on and off by turns; add /show, /hide, /on or /off to choose.");
        });
    });
}

/// This avatar's triggers, the one being changed, and what happened lately.
fn your_triggers(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    let mut add = false;
    let props: Vec<String> = settings.props.iter().map(|p| p.name.clone()).collect();
    let others = settings.avatars_with_triggers();
    let mut import_from: Option<String> = None;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Triggers), title: "Your triggers", line: Some("Each avatar keeps its own.") },
        |ui| {
            add = primary_button(ui, l, "+ Add trigger").clicked();
            {
                egui::ComboBox::from_id_salt("import_triggers").selected_text("Copy from…").width(l.text_size * 9.0).show_ui(ui, |ui| {
                    if others.is_empty() {
                        ui.label(RichText::new("No other avatar has triggers yet.\nThey show here once you've used another avatar.").color(l.text_dim).small());
                    }
                    for (name, count) in &others {
                        if ui.selectable_label(false, format!("{name} ({count})")).on_hover_text("Copies that avatar's triggers to this one").clicked() {
                            import_from = Some(name.clone());
                        }
                    }
                });
            }
        },
        |ui| {
            if settings.triggers.is_empty() {
                note(ui, l, "None yet. A trigger does something for you: a chat command shows a prop, a raid changes the pose, a key switches the scene. Click + Add trigger to make one.");
            }
            for trigger in settings.triggers.iter_mut() {
                let selected = state.selected_trigger == Some(trigger.id);
                ui.horizontal(|ui| {
                    toggle(ui, l, &mut trigger.enabled);
                    let site = match trigger.when.platform() {
                        Platform::Twitch => "Twitch: ",
                        Platform::YouTube => "YouTube: ",
                        Platform::Kick | Platform::All | Platform::Local => "",
                    };
                    let detail = format!("{site}{} → {}", when_words(&trigger.when), then_words(&trigger.then));
                    ui.vertical(|ui| {
                        let item = list_item_room(ui, l, &trigger.name, &detail, selected, 76.0);
                        let h = ui.spacing().interact_size.y;
                        let test = ui
                            .put(
                                egui::Rect::from_min_size(
                                    egui::pos2(item.rect.right() - 64.0, item.rect.center().y - h / 2.0),
                                    Vec2::new(56.0, h),
                                ),
                                egui::Button::new(RichText::new("Test").small()).corner_radius(radius(l.control_radius)),
                            )
                            .on_hover_text("Tries this trigger now, without the stream");
                        if test.clicked() {
                            actions.push(Action::TestTrigger(trigger.id));
                        } else if item.clicked() {
                            state.selected_trigger = if selected { None } else { Some(trigger.id) };
                        }
                    });
                });
            }
        },
    );
    if let Some(from) = import_from {
        settings.import_triggers(&from);
    }
    if add {
        let id = settings.triggers.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        settings.triggers.push(Trigger {
            id,
            when: When::new_for(Platform::All),
            ..Default::default()
        });
        state.selected_trigger = Some(id);
    }

    if let Some(index) = state
        .selected_trigger
        .and_then(|id| settings.triggers.iter().position(|t| t.id == id))
    {
        let mut remove = false;
        let mut copy = false;
        // The other triggers' keys, to say when one is taken.
        let used: Vec<(String, String)> = settings
            .triggers
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .filter_map(|(_, t)| match &t.when {
                When::Shortcut { key } => Some((crate::shortcuts::key_name(key)?, t.name.clone())),
                _ => None,
            })
            .collect();
        let trigger = &mut settings.triggers[index];
        card_with(
            ui,
            l,
            Head { icon: None, title: "Change this trigger", line: Some("When something happens, do something.") },
            |ui| {
                copy = button(ui, l, "Duplicate").on_hover_text("Makes a second trigger just like this one").clicked();
                remove = danger_button(ui, l, "Delete").clicked();
            },
            |ui| trigger_editor(ui, l, trigger, &props, info, Platform::All, &used),
        );
        if copy {
            // Right under the one it's a copy of, and picked, ready to
            // change. (Everything is the same, its key or command too:
            // both go until one is changed.)
            let id = settings.triggers.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            let mut twin = settings.triggers[index].clone();
            twin.id = id;
            twin.name = format!("{} copy", twin.name);
            settings.triggers.insert(index + 1, twin);
            state.selected_trigger = Some(id);
        } else if remove {
            settings.triggers.remove(index);
            state.selected_trigger = None;
        }
    }

    card_with(
        ui,
        l,
        Head { icon: None, title: "What just happened", line: None },
        |_| {},
        |ui| {
            if info.trigger_log.is_empty() {
                ui.label(
                    RichText::new({
                        "Nothing yet. Follows, subs, raids, rewards and used triggers show up here."
                    })
                        .color(l.text_faint)
                        .small(),
                );
            }
            for line in info.trigger_log.iter().take(12) {
                ui.add(egui::Label::new(RichText::new(line).color(l.text_dim).small()).truncate());
            }
        },
    );
}

/// The Stream Deck switch, what's on this PC, and installing the plugin
/// (in Triggers, and in the setup wizard).
pub(crate) fn stream_deck_rows(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    use crate::streamdeck::Install;
    let (found, install) = &info.stream_deck;
    row(ui, l, "Allow", |ui| toggle(ui, l, &mut settings.control.stream_deck));
    let bundled = crate::streamdeck::version();
    let (said, can_install) = match (found.app, &found.plugin) {
        (false, _) => (
            format!("No Stream Deck app found on this PC. The plugin needs Elgato's app, version {} or newer.", crate::streamdeck::NEEDS),
            false,
        ),
        (true, None) => ("The Stream Deck app is on this PC. Install the plugin to use it with Snapera.".to_owned(), true),
        (true, Some(v)) if *v != bundled => (format!("Plugin {v} is installed. Version {bundled} is ready."), true),
        (true, Some(_)) => ("Installed. Look for Snapera Live in the Stream Deck app's list of actions.".to_owned(), false),
    };
    ui.add(egui::Label::new(RichText::new(said).color(l.text_faint).small()).wrap());
    if found.app {
        ui.horizontal(|ui| {
            let label = if found.plugin.is_some() { "Reinstall the plugin" } else { "Install the plugin" };
            let label = if can_install && found.plugin.is_some() { "Update the plugin" } else { label };
            if button(ui, l, label).clicked() {
                actions.push(Action::InstallStreamDeck);
            }
            match install {
                Install::Started if found.plugin.is_none() => {
                    ui.label(RichText::new("Now say yes in the Stream Deck app").color(l.accent).small());
                }
                Install::Failed(why) => {
                    ui.label(RichText::new(why).color(l.warn).small());
                }
                _ => {}
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_in_from_triggers_opens_accounts() {
        for (site, wanted) in [(Platform::Twitch, Action::TwitchConnect), (Platform::YouTube, Action::YouTubeConnect)] {
            let mut state = PanelState::default();
            state.section = Section::Triggers;
            let mut actions = Vec::new();
            begin_sign_in(site, &mut state, &mut actions);
            // The code to type shows there.
            assert_eq!((state.section, state.tabs.settings), (Section::Settings, SettingsTab::Accounts));
            assert_eq!(actions, [wanted]);
        }
    }
}
