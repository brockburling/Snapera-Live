//! Tests for the look both apps share (`snapera_shared::look`), run with
//! Live's tests.

use egui::{Color32, Context, Vec2};
use snapera_shared::look::icons::{self, Icon};
use snapera_shared::look::theme::{self, contrast, look, over};
use snapera_shared::look::widgets::{self, Head, Tone};
use snapera_shared::look::{ThemeMode, ThemeSettings};

fn pass(ctx: &Context, f: impl FnMut(&Context)) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1100.0, 760.0))),
        ..Default::default()
    };
    let _ = ctx.run(input, f);
}

#[test]
fn orange_buttons_get_dark_text() {
    let l = look(&ThemeSettings::default());
    assert!(contrast(l.on_accent, Color32::from_rgb(255, 122, 69)) >= 4.5);
}

#[test]
fn text_stays_readable_in_both_themes() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let l = look(&ThemeSettings { mode, ..Default::default() });
        // What text sits on: a card's glass over the window's background.
        let ground = over(l.glass, l.background);
        assert!(contrast(over(l.text, ground), ground) >= 7.0, "{mode:?} text");
        assert!(contrast(over(l.text_dim, ground), ground) >= 4.5, "{mode:?} dim text");
        assert!(contrast(over(l.text_faint, ground), ground) >= 4.5, "{mode:?} help text");
        assert!(contrast(over(l.danger, ground), ground) >= 4.5, "{mode:?} danger");
        let chosen = over(l.raised, ground);
        assert!(contrast(over(l.text, chosen), chosen) >= 4.5, "{mode:?} chosen option");
    }
}

#[test]
fn less_motion_stops_animation() {
    assert_eq!(look(&ThemeSettings::default()).motion, 1.0);
    assert_eq!(look(&ThemeSettings { less_motion: true, ..Default::default() }).motion, 0.0);
}

#[test]
fn old_look_files_still_load() {
    let theme: ThemeSettings = serde_json::from_str(r#"{"mode":"Light","glow":0.3}"#).unwrap();
    assert!(!theme.less_motion);
    assert_eq!(theme.mode, ThemeMode::Light);
}

#[test]
fn every_widget_draws() {
    let ctx = Context::default();
    pass(&ctx, theme::install_fonts);
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let settings = ThemeSettings { mode, ..Default::default() };
        let l = look(&settings);
        let mut tab = 1usize;
        pass(&ctx, |ctx| {
            theme::apply(ctx, &settings);
            egui::CentralPanel::default().show(ctx, |ui| {
                widgets::page_head(ui, &l, "Face and body", "How your avatar follows you.");
                widgets::card_with(
                    ui,
                    &l,
                    Head { icon: Some(Icon::Face), title: "Face tracking", line: Some("Your avatar copies your face.") },
                    |_| {},
                    |ui| {
                        widgets::danger_button(ui, &l, "Remove avatar");
                        widgets::tabs(ui, &l, &mut tab, &[(0, "Face"), (1, "Voice"), (2, "Hands and body")]);
                        widgets::tip(ui, &l, "How far the head turns.");
                        widgets::message(ui, &l, Tone::Warn, "Snapera Camera isn't installed yet.", Some("Install"));
                        widgets::message(ui, &l, Tone::Problem, "The picture was moved.", None);
                        widgets::fold(ui, &l, "more", "More face settings", "6 fine adjustments", |ui| ui.label("x"));
                    },
                );
                let painter = ui.painter();
                for icon in Icon::ALL {
                    icons::paint(painter, icon, egui::pos2(40.0, 40.0), 18.0, l.text);
                }
            });
        });
    }
}

#[test]
fn a_page_with_fewer_tabs_opens_after_one_with_more() {
    let ctx = Context::default();
    pass(&ctx, theme::install_fonts);
    let theme = ThemeSettings::default();
    let l = look(&theme);
    let mut last = 3;
    let mut first = 0;
    for frame in 0..6 {
        pass(&ctx, |ctx| {
            theme::apply(ctx, &theme);
            egui::CentralPanel::default().show(ctx, |ui| {
                if frame < 3 {
                    widgets::tabs(ui, &l, &mut last, &[(0, "a"), (1, "b"), (2, "c"), (3, "d")]);
                } else {
                    widgets::tabs(ui, &l, &mut first, &[(0, "e"), (1, "f")]);
                }
            });
        });
    }
}

#[test]
fn numbers_never_say_minus_zero() {
    use widgets::number;
    assert_eq!(number(-0.001, 0), "0");
    assert_eq!(number(-0.001, 2), "0.00");
    assert_eq!(number(-0.0, 1), "0.0");
    assert_eq!(number(-7.2, 0), "-7");
    assert_eq!(number(-0.25, 2), "-0.25");
    assert_eq!(number(3.0, 1), "3.0");
}

#[test]
fn strong_text_can_be_read() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let theme = ThemeSettings { mode, ..Default::default() };
        let ctx = Context::default();
        theme::apply(&ctx, &theme);
        assert_eq!(ctx.style().visuals.strong_text_color(), look(&theme).text);
    }
}

#[test]
fn a_cards_words_dont_run_under_its_buttons() {
    let ctx = Context::default();
    pass(&ctx, theme::install_fonts);
    let theme = ThemeSettings::default();
    let l = look(&theme);
    let line = "For triggers from your chat, channel points, follows, subs, raids and bits.";
    let mut button = egui::Rect::NOTHING;
    let mut output = None;
    for _ in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(560.0, 400.0))),
            ..Default::default()
        };
        output = Some(ctx.run(input, |ctx| {
            theme::apply(ctx, &theme);
            egui::CentralPanel::default().show(ctx, |ui| {
                let head = Head { icon: None, title: "Twitch", line: Some(line) };
                widgets::card_with(ui, &l, head, |ui| button = widgets::button(ui, &l, "Waiting for the code").rect, |_| {});
            });
        }));
    }
    let shapes = output.expect("ran").shapes;
    let words = shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text().starts_with("For triggers") => Some(t.visual_bounding_rect()),
        _ => None,
    });
    let words = words.expect("the line is drawn");
    assert!(words.right() <= button.left(), "{words:?} runs under {button:?}");
}

#[test]
fn light_cards_are_brighter_than_the_window() {
    let l = look(&ThemeSettings { mode: ThemeMode::Light, ..Default::default() });
    // Under a card: the window, and the card's own two shadows on it.
    let shade = over(theme::contact_shadow(&l).color, over(theme::card_shadow(&l, 1.0).color, l.background));
    let card = over(l.glass, shade);
    assert!(card.r() > l.background.r() + 8, "card {card:?} on {:?}", l.background);
}
