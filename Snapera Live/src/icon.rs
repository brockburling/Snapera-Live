//! Snapera's icon (the mask): on the window and taskbar while running,
//! and in the header. snapera.exe carries it too (build.rs).

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;

/// The app icon, 256 × 256 (made from assets/icon/snapera.svg).
pub const ICON_PNG: &[u8] = include_bytes!("../../assets/icon/snapera-256.png");

pub struct IconPlugin;

impl Plugin for IconPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, set_window_icon);
    }
}

/// The icon as RGBA pixels: (pixels, width, height).
pub fn icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory(ICON_PNG).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw(), w, h))
}

/// Sets the window's icon (on the main thread, as winit needs), and again
/// once the window is shown: it starts hidden behind the splash, and the
/// taskbar could keep the icon it had then (none).
fn set_window_icon(_main_thread: NonSendMarker, mut done: Local<bool>, mut icon: Local<Option<winit::window::Icon>>) {
    if *done {
        return;
    }
    if icon.is_none() {
        let Some(made) = icon_rgba().and_then(|(px, w, h)| winit::window::Icon::from_rgba(px, w, h).ok()) else {
            warn!("Couldn't read Snapera's icon");
            *done = true;
            return;
        };
        *icon = Some(made);
    }
    let Some(icon) = icon.as_ref() else { return };
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let mut shown = false;
        for window in windows.windows.values() {
            window.set_window_icon(Some(icon.clone()));
            #[cfg(windows)]
            {
                use winit::platform::windows::WindowExtWindows;
                window.set_taskbar_icon(Some(icon.clone()));
            }
            shown |= window.is_visible() != Some(false);
        }
        *done = shown;
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_reads() {
        let (px, w, h) = super::icon_rgba().unwrap();
        assert_eq!((w, h), (256, 256));
        assert_eq!(px.len(), 256 * 256 * 4);
        crate::system_check::assert_valid(super::set_window_icon);
    }
}
