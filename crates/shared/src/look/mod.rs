//! The look both apps share: theme settings (saved with each app's
//! settings), the glass panels and fonts (`theme`), the controls
//! (`widgets`) and their line icons (`icons`).

use serde::{Deserialize, Serialize};

pub use crate::Rgb;

pub mod icons;
pub mod theme;
pub mod widgets;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Base colors for one theme mode.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Palette {
    /// Window background behind the glass panels.
    pub background: Rgb,
    /// Tint of the glass panels.
    pub surface: Rgb,
    pub text: Rgb,
}

impl Palette {
    pub const DARK: Self = Self {
        background: [12, 13, 18],
        surface: [255, 255, 255],
        text: [236, 238, 243],
    };
    pub const LIGHT: Self = Self {
        background: [232, 234, 240],
        surface: [255, 255, 255],
        text: [22, 24, 30],
    };
}

impl Default for Palette {
    fn default() -> Self {
        Self::DARK
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct ThemeSettings {
    pub mode: ThemeMode,
    pub accent: Rgb,
    pub dark: Palette,
    pub light: Palette,
    /// Corner radius of panels, in points.
    pub panel_radius: f32,
    /// Corner radius of buttons and fields, in points. Large values give pills.
    pub control_radius: f32,
    /// How see-through the glass panels are (0 = clear, 1 = solid).
    pub glass_opacity: f32,
    /// Strength of the colored glow behind the glass (0 = none).
    pub glow: f32,
    /// Space between controls (0.7 = compact, 1.3 = roomy).
    pub density: f32,
    pub text_size: f32,
    /// Grow and shrink the controls with the window size.
    pub scale_with_window: bool,
    /// Your interface size; window scaling multiplies it.
    pub ui_scale: f32,
    /// Width of the settings column as a share of the window.
    pub panel_fraction: f32,
    /// Show the list of keyboard shortcuts over the preview.
    pub show_shortcuts: bool,
    /// No fades, slides or other animation in the controls.
    pub less_motion: bool,
}

impl ThemeSettings {
    pub const ACCENT: Rgb = [255, 122, 69];

    pub fn palette(&self) -> &Palette {
        match self.mode {
            ThemeMode::Dark => &self.dark,
            ThemeMode::Light => &self.light,
        }
    }

    pub fn palette_mut(&mut self) -> &mut Palette {
        match self.mode {
            ThemeMode::Dark => &mut self.dark,
            ThemeMode::Light => &mut self.light,
        }
    }
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Dark,
            accent: Self::ACCENT,
            dark: Palette::DARK,
            light: Palette::LIGHT,
            panel_radius: 12.0,
            control_radius: 9.0,
            glass_opacity: 0.55,
            glow: 0.6,
            density: 1.0,
            text_size: 13.0,
            scale_with_window: true,
            ui_scale: 1.0,
            panel_fraction: 0.34,
            show_shortcuts: true,
            less_motion: false,
        }
    }
}

/// The look both apps share, from `look.json` (`paths::look_file`). The
/// first time, when there's none yet, it's started as a copy of `theirs`
/// (the app's own look, from before it was shared), which is returned.
pub fn load_shared(theirs: &ThemeSettings) -> ThemeSettings {
    load_shared_from(&crate::paths::look_file(), theirs)
}

/// Saves the look both apps share (only when it changed).
pub fn save_shared(theme: &ThemeSettings) -> std::io::Result<()> {
    save_shared_to(&crate::paths::look_file(), theme)
}

fn load_shared_from(file: &std::path::Path, theirs: &ThemeSettings) -> ThemeSettings {
    match std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()) {
        Some(theme) => theme,
        None => {
            if let Err(err) = save_shared_to(file, theirs) {
                eprintln!("Snapera: couldn't save the shared look to {}: {err}", file.display());
            }
            *theirs
        }
    }
}

fn save_shared_to(file: &std::path::Path, theme: &ThemeSettings) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(theme).map_err(std::io::Error::other)?;
    if std::fs::read_to_string(file).is_ok_and(|now| now == text) {
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, file)
}

#[cfg(test)]
mod shared_tests {
    use super::*;

    #[test]
    fn the_shared_look_starts_from_the_app_and_then_wins() {
        let dir = std::env::temp_dir().join(format!("snapera-look-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("look.json");
        let live = ThemeSettings { glow: 0.77, ..Default::default() };
        // None yet: Live's own look, saved as the shared one.
        assert_eq!(load_shared_from(&file, &live), live);
        assert!(file.is_file());
        // From then on the shared one is used, whatever the app had.
        let other = ThemeSettings::default();
        assert_eq!(load_shared_from(&file, &other).glow, 0.77);
        let mut changed = live;
        changed.panel_radius = 3.0;
        save_shared_to(&file, &changed).unwrap();
        assert_eq!(load_shared_from(&file, &other), changed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
