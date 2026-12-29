//! Words that don't belong in the interface any more: names of things that
//! were renamed, and features that aren't there.

#[test]
fn no_retired_words() {
    let files = [
        ("bodymap.rs", include_str!("bodymap.rs")),
        ("browse.rs", include_str!("browse.rs")),
        ("faceshapes.rs", include_str!("faceshapes.rs")),
        ("frame.rs", include_str!("frame.rs")),
        ("mod.rs", include_str!("mod.rs")),
        ("panel.rs", include_str!("panel.rs")),
        ("preview.rs", include_str!("preview.rs")),
        ("wizard.rs", include_str!("wizard.rs")),
        ("pages/avatar.rs", include_str!("pages/avatar.rs")),
        ("pages/body.rs", include_str!("pages/body.rs")),
        ("pages/cutouts.rs", include_str!("pages/cutouts.rs")),
        ("pages/home.rs", include_str!("pages/home.rs")),
        ("pages/output.rs", include_str!("pages/output.rs")),
        ("pages/scene.rs", include_str!("pages/scene.rs")),
        ("pages/settings.rs", include_str!("pages/settings.rs")),
        ("pages/triggers.rs", include_str!("pages/triggers.rs")),
    ];
    let retired = [
        "in Create",
        "coming soon",
        "Raw camera",
        "Forget sign-in",
        "\"Disconnect\"",
        "Look again",
        "Avatar & pose",
        "Camera & output",
        "in Browse",
        "under Tracking",
        "Props section",
        "Scene lock",
        "fits the hands to your desk",
        "Use it\"",
        "Install it\"",
        "Hands on it",
        "its page",
    ];
    for (file, text) in files {
        for (n, line) in text.lines().enumerate() {
            // Only what's on screen: text in quotes, not comments.
            if line.trim_start().starts_with("//") || !line.contains('"') {
                continue;
            }
            for word in retired {
                assert!(!line.contains(word), "{file}:{}: {word:?} in {}", n + 1, line.trim());
            }
        }
    }
}
