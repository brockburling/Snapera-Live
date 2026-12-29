//! The Settings page: the app, what may go online, sign-ins and the look.

use crate::settings::{Palette, Settings, ThemeMode, ThemeSettings};
use crate::twitch::Status as TwitchStatus;
use crate::ui::theme::{bold, Look};
use snapera_shared::look::icons::Icon;
use crate::ui::widgets::{Head, button, card_with, fold, note, page_head, row_tip, slider_tip, tabs, chip, color_row, primary_button, row, segmented, slider_row, swatch, toggle};
use crate::youtube::Status as YouTubeStatus;
use egui::{RichText, Ui};
use crate::ui::panel::{ACCENTS, Action, PanelInfo, PanelState, SettingsTab, TWITCH_SIGN_OUT, reset_link};

pub(crate) fn twitch_card(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    let status = &info.twitch;
    let t = &mut settings.twitch;
    card_with(
        ui,
        l,
        Head { icon: None, title: "Twitch", line: Some("For triggers from your chat, channel points, follows, subs, raids and bits.") },
        |ui| {
            let (dot, text) = match status {
                TwitchStatus::Off => (l.text_faint, "Not listening".to_owned()),
                TwitchStatus::Starting => (l.accent, "Connecting…".to_owned()),
                TwitchStatus::Code { .. } => (l.accent, "Waiting for the code".to_owned()),
                TwitchStatus::Connected { login, .. } => (l.good, format!("Listening to {login}")),
                TwitchStatus::Reconnecting => (l.warn, "Connecting again…".to_owned()),
                TwitchStatus::Failed(_) => (l.warn, "Not listening".to_owned()),
            };
            chip(ui, l, dot, &text);
        },
        |ui| {
            match status {
                TwitchStatus::Code { code, url } => {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("One more step: approve Snapera on Twitch, signed in as your channel.")
                            .color(l.accent)
                            .small(),
                    );
                    if primary_button(ui, l, "Open Twitch to approve").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    ui.label(RichText::new("If Twitch asks for a code, type this one:").color(l.text_dim).small());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(code).font(bold(l.text_size * 1.8)).color(l.text));
                        if button(ui, l, "Copy").clicked() {
                            ui.ctx().copy_text(code.clone());
                        }
                    });
                    ui.label(
                        RichText::new("Snapera only asks to read: chat, channel points, follows, subs and bits.")
                            .color(l.text_faint)
                            .small(),
                    );
                    if button(ui, l, "Cancel").clicked() {
                        actions.push(Action::TwitchDisconnect);
                    }
                }
                TwitchStatus::Connected { missing, .. } => {
                    if !missing.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "Twitch doesn't offer this channel: {}. (Channel points, subs and bits \
                                     come with being an affiliate or partner.)",
                                    missing.join(", ")
                                ))
                                .color(l.text_faint)
                                .small(),
                            )
                            .wrap(),
                        );
                    }
                    ui.horizontal(|ui| {
                        if button(ui, l, "Stop listening").clicked() {
                            actions.push(Action::TwitchDisconnect);
                        }
                        if button(ui, l, "Sign out").on_hover_text(TWITCH_SIGN_OUT).clicked() {
                            actions.push(Action::TwitchForget);
                        }
                    });
                }
                TwitchStatus::Starting | TwitchStatus::Reconnecting => {
                    if button(ui, l, "Cancel").clicked() {
                        actions.push(Action::TwitchDisconnect);
                    }
                }
                TwitchStatus::Off | TwitchStatus::Failed(_) => {
                    if let TwitchStatus::Failed(why) = status {
                        ui.add(egui::Label::new(RichText::new(why).color(l.warn).small()).wrap());
                    }
                    if t.refresh_token.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Snapera shows a code, and you approve it on Twitch. Snapera can only read, never post.",
                                )
                                .color(l.text_faint)
                                .small(),
                            )
                            .wrap(),
                        );
                    }
                    ui.horizontal(|ui| {
                        let label = if t.refresh_token.is_empty() { "Sign in to Twitch" } else { "Start listening" };
                        if primary_button(ui, l, label).clicked() {
                            actions.push(Action::TwitchConnect);
                        }
                        if !t.refresh_token.is_empty() && button(ui, l, "Sign out").on_hover_text(TWITCH_SIGN_OUT).clicked() {
                            actions.push(Action::TwitchForget);
                        }
                    });
                }
            }
            row_tip(ui, l, "At start", "Starts listening when Snapera opens, once you\'re signed in.", |ui| toggle(ui, l, &mut t.connect_at_start));
        },
    );
}

pub(crate) fn youtube_card(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    let status = &info.youtube;
    let y = &mut settings.youtube;
    let say = |ui: &mut Ui, text: &str, color: egui::Color32| {
        ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
    };
    card_with(
        ui,
        l,
        Head { icon: None, title: "YouTube", line: Some("For triggers from your live chat, Super Chats and memberships.") },
        |ui| {
            let (dot, text) = match status {
                YouTubeStatus::Off | YouTubeStatus::Failed(_) => (l.text_faint, "Not listening".to_owned()),
                YouTubeStatus::Starting => (l.accent, "Connecting…".to_owned()),
                YouTubeStatus::Code { .. } => (l.accent, "Waiting for the code".to_owned()),
                YouTubeStatus::Waiting { channel } => (l.warn, format!("{channel}: no live chat yet")),
                YouTubeStatus::Connected { channel } => (l.good, format!("Listening to {channel}")),
                YouTubeStatus::Reconnecting => (l.warn, "Connecting again…".to_owned()),
            };
            chip(ui, l, dot, &text);
        },
        |ui| {
            match status {
                YouTubeStatus::Code { code, url } => {
                    ui.add_space(4.0);
                    say(
                        ui,
                        "One more step: open Google's page, type this code, and pick the account of your channel.",
                        l.accent,
                    );
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(code).font(bold(l.text_size * 1.8)).color(l.text));
                        if button(ui, l, "Copy").clicked() {
                            ui.ctx().copy_text(code.clone());
                        }
                    });
                    if primary_button(ui, l, "Copy the code and open Google").clicked() {
                        ui.ctx().copy_text(code.clone());
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    say(
                        ui,
                        "If Google says Snapera isn't verified: Snapera's YouTube sign-in is still being tested, and only works for accounts on the list of testers.",
                        l.text_faint,
                    );
                    if button(ui, l, "Cancel").clicked() {
                        actions.push(Action::YouTubeDisconnect);
                    }
                }
                YouTubeStatus::Waiting { .. } => {
                    say(
                        ui,
                        "Signed in. Snapera starts listening by itself soon after you go live.",
                        l.text_faint,
                    );
                    if button(ui, l, "Stop listening").clicked() {
                        actions.push(Action::YouTubeDisconnect);
                    }
                }
                YouTubeStatus::Connected { .. } => {
                    if button(ui, l, "Stop listening").clicked() {
                        actions.push(Action::YouTubeDisconnect);
                    }
                }
                YouTubeStatus::Starting | YouTubeStatus::Reconnecting => {
                    if button(ui, l, "Cancel").clicked() {
                        actions.push(Action::YouTubeDisconnect);
                    }
                }
                YouTubeStatus::Off | YouTubeStatus::Failed(_) => {
                    if let YouTubeStatus::Failed(why) = status {
                        say(ui, why, l.warn);
                    }
                    if y.refresh_token.is_empty() {
                        say(
                            ui,
                            "Snapera shows a code, and you type it on Google's page. Snapera can only read, never post.",
                            l.text_faint,
                        );
                    }
                    ui.horizontal(|ui| {
                        let label = if y.refresh_token.is_empty() { "Sign in to YouTube" } else { "Start listening" };
                        if primary_button(ui, l, label).clicked() {
                            actions.push(Action::YouTubeConnect);
                        }
                        if !y.refresh_token.is_empty()
                            && button(ui, l, "Sign out")
                                .on_hover_text("Snapera forgets this channel. Signing in again takes a new code.")
                                .clicked()
                        {
                            actions.push(Action::YouTubeForget);
                        }
                    });
                }
            }
            row_tip(ui, l, "At start", "Starts listening when Snapera opens, once you\'re signed in.", |ui| toggle(ui, l, &mut y.connect_at_start));
            if info.youtube_units > 0 {
                say(
                    ui,
                    &format!(
                        "Used about {} of Google's 10,000 daily units since Snapera started (everyone using \
                         Snapera's sign-in shares them).",
                        info.youtube_units
                    ),
                    l.text_faint,
                );
            }
        },
    );
}

/// The three online features, each with its switch, and one to turn them
/// all off. (In Settings and on the first-launch card.)
pub(crate) fn online_choices(ui: &mut Ui, l: &Look, online: &mut crate::settings::OnlineSettings) {
    let choice = |ui: &mut Ui, on: &mut bool, name: &str, what: &str| {
        ui.horizontal(|ui| {
            toggle(ui, l, on);
            ui.vertical(|ui| {
                ui.label(RichText::new(name).color(l.text));
                ui.add(egui::Label::new(RichText::new(what).color(l.text_faint).small()).wrap());
            });
        });
        ui.add_space(4.0);
    };
    choice(ui, &mut online.browse, "Find more", "Search and download free avatars and props (Poly Haven, Poly Pizza, Open Source Avatars, VRoid Hub, Sketchfab, the Smithsonian).");
    choice(ui, &mut online.twitch, "Twitch", "Chat commands, channel points, follows, subs, raids and bits can change your scene, pose and props.");
    choice(ui, &mut online.youtube, "YouTube", "Chat commands, Super Chats and memberships can change your scene, pose and props.");
    choice(ui, &mut online.kick, "Kick", "Chat commands can change your scene, pose and props. No sign-in needed.");
    choice(ui, &mut online.updates, "Check for updates", "Asks GitHub once at start whether there's a newer Snapera Live. Nothing is downloaded by itself.");
    ui.add_space(2.0);
    let mut offline = online.all_off();
    ui.horizontal(|ui| {
        if toggle(ui, l, &mut offline).changed() {
            (online.browse, online.twitch, online.youtube, online.kick, online.updates) = (!offline, !offline, !offline, !offline, !offline);
        }
        ui.vertical(|ui| {
            ui.label(RichText::new("Turn all online features off").color(l.text));
            ui.add(
                egui::Label::new(
                    RichText::new("Snapera Live then never uses the internet. Tracking, your avatar and the output always work offline.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
        });
    });
}

/// The Settings page.
pub(crate) fn show(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    page_head(ui, l, "Settings", "The app itself, your accounts, and how Snapera looks.");
    tabs(ui, l, &mut state.tabs.settings, SettingsTab::ALL);
    match state.tabs.settings {
        SettingsTab::General => {
            app_card(ui, l, settings, state, info, actions);
            let head = Head { icon: None, title: "Window", line: None };
            card_with(ui, l, head, |_| {}, |ui| {
                row_tip(
                    ui,
                    l,
                    "Minimize to tray",
                    "The window goes away and leaves an icon by the clock, maybe behind the small arrow there. Your avatar keeps going. Click the icon to open Snapera again. While your avatar goes out through the OBS window, keep Snapera open instead.",
                    |ui| toggle(ui, l, &mut settings.to_tray),
                );
            });
            let head = Head { icon: Some(Icon::Find), title: "Online features", line: Some("What may use the internet. Everything else works offline.") };
            card_with(ui, l, head, |_| {}, |ui| online_choices(ui, l, &mut settings.online));
        }
        SettingsTab::Accounts => {
            let online = settings.online;
            if online.twitch {
                twitch_card(ui, l, settings, info, actions);
            }
            if online.youtube {
                youtube_card(ui, l, settings, info, actions);
            }
            if online.browse {
                crate::ui::browse::all_accounts_card(ui, l, &mut state.browse, info, actions);
            }
            if !(online.twitch || online.youtube || online.browse) {
                note(ui, l, "Nothing here needs an account: Twitch, YouTube and Find more are switched off under General.");
            }
        }
        SettingsTab::Look => style_section(ui, l, &mut settings.theme, state),
    }
}

/// The app's folders, setup and updates.
fn app_card(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Settings), title: "Snapera Live", line: None },
        |ui| {
            ui.label(RichText::new(format!("Version {}", info.version)).color(l.text_faint).small());
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if button(ui, l, "Open my files").clicked() {
                    actions.push(Action::OpenAssetsFolder);
                }
                if button(ui, l, "Open logs").clicked() {
                    actions.push(Action::OpenLogsFolder);
                }
                if button(ui, l, "Run setup again")
                    .on_hover_text("The steps from the first time you opened Snapera")
                    .clicked()
                {
                    state.wizard = Some(crate::ui::wizard::Page::Welcome);
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                use crate::updates::State;
                let state = crate::updates::state();
                if settings.online.updates {
                    if ui.add_enabled(state != State::Checking, egui::Button::new("Check for updates")).clicked() {
                        actions.push(Action::CheckForUpdates);
                    }
                    match &state {
                        State::NotChecked => {}
                        State::Checking => {
                            ui.label(RichText::new("Checking…").color(l.text_faint).small());
                        }
                        State::UpToDate => {
                            ui.label(RichText::new("You have the latest version.").color(l.good).small());
                        }
                        State::Newer(version, page) => {
                            ui.label(RichText::new(format!("Snapera Live {version} is out.")).color(l.accent).small());
                            if button(ui, l, "Get it").clicked() {
                                actions.push(Action::BrowseOpen(page.clone()));
                            }
                        }
                        State::Failed(why) => {
                            ui.label(RichText::new(format!("Couldn't check: {why}")).color(l.warn).small());
                        }
                    }
                } else {
                    ui.label(RichText::new("Checking for updates is switched off below.").color(l.text_faint).small());
                }
            });
            ui.add(
                egui::Label::new(
                    RichText::new("Your avatars, props and scenes are in Documents\\Snapera. To report a problem, send the file snapera-live.log from the logs.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
        },
    );
}

pub(crate) fn style_section(ui: &mut Ui, l: &Look, theme: &mut ThemeSettings, state: &mut PanelState) {
    let mut reset = false;
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Light), title: "Colors", line: None },
        |ui| reset = reset_link(ui, l),
        |ui| {
            row(ui, l, "Theme", |ui| {
                segmented(
                    ui,
                    l,
                    &mut theme.mode,
                    &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")],
                );
            });
            row(ui, l, "Highlight", |ui| {
                for (color, name) in ACCENTS {
                    if swatch(ui, l, color, theme.accent == color, name).clicked() {
                        theme.accent = color;
                    }
                }
            });
            color_row(
                ui,
                l,
                "Your own",
                &mut theme.accent,
                state.hex("accent"),
                false,
            );
        },
    );
    if reset {
        let mode = theme.mode;
        *theme = ThemeSettings {
            mode,
            ..ThemeSettings::default()
        };
    }

    let head = Head { icon: None, title: "Shape and motion", line: None };
    card_with(ui, l, head, |_| {}, |ui| {
        row_tip(ui, l, "Less motion", "No fades or sliding in the controls.", |ui| toggle(ui, l, &mut theme.less_motion));
        slider_row(ui, l, "Text size", &mut theme.text_size, 11.0..=18.0, " pt", 0);
        slider_row(ui, l, "Spacing", &mut theme.density, 0.7..=1.4, "×", 2);
        fold(ui, l, "look-more", "More look settings", "Corners, panels, colors", |ui| {
            slider_row(ui, l, "Panel corners", &mut theme.panel_radius, 0.0..=28.0, "", 0);
            slider_row(ui, l, "Button corners", &mut theme.control_radius, 0.0..=20.0, "", 0);
            slider_row(ui, l, "Panel strength", &mut theme.glass_opacity, 0.0..=1.0, "", 2);
            slider_tip(ui, l, "Glow", "The soft color behind the panels.", &mut theme.glow, 0.0..=1.0, "", 2);
            let mode = theme.mode;
            let palette = theme.palette_mut();
            color_row(ui, l, "Background", &mut palette.background, state.hex("bg"), false);
            color_row(ui, l, "Panels", &mut palette.surface, state.hex("surface"), false);
            color_row(ui, l, "Text", &mut palette.text, state.hex("text"), false);
            if button(ui, l, "Reset these colors").clicked() {
                *palette = match mode {
                    ThemeMode::Dark => Palette::DARK,
                    ThemeMode::Light => Palette::LIGHT,
                };
            }
        });
    });

    card_with(
        ui,
        l,
        Head { icon: None, title: "Size of the controls", line: None },
        |_| {},
        |ui| {
            row_tip(ui, l, "Fit the window", "The controls grow and shrink with the window.", |ui| toggle(ui, l, &mut theme.scale_with_window));
            // Apply when the slider is let go: the interface resizes under
            // the pointer otherwise.
            let mut value = state.pending_scale.unwrap_or(theme.ui_scale);
            let response = slider_row(ui, l, "Size", &mut value, 0.5..=2.5, "×", 2);
            if response.dragged() {
                state.pending_scale = Some(value);
            } else if response.changed() || state.pending_scale.is_some() {
                theme.ui_scale = value;
                state.pending_scale = None;
            }
            ui.label(
                RichText::new(
                    "Ctrl with the mouse wheel does the same. Ctrl and 0 goes back to normal.",
                )
                .color(l.text_faint)
                .small(),
            );
        },
    );
}
