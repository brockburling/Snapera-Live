//! Developer checks, only when environment variables ask for them (they do
//! nothing otherwise):
//!
//! - `SNAPERA_SECTION=scene` (or avatar, pose, …): start on that section.
//! - `SNAPERA_SHOTS=dir`: after a few seconds, save `window.png` (the whole
//!   window) and `output.png` (what the output and the Snapera Camera show),
//!   then quit.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::output::OutputImage;

pub struct DevShotPlugin;

impl Plugin for DevShotPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var_os("SNAPERA_SHOTS").is_some() {
            app.add_systems(Update, take_shots);
        }
    }
}

fn take_shots(
    mut commands: Commands,
    time: Res<Time>,
    output: Res<OutputImage>,
    mut step: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(dir) = std::env::var_os("SNAPERA_SHOTS").map(std::path::PathBuf::from) else {
        return;
    };
    let t = time.elapsed_secs();
    let wait: f32 = std::env::var("SNAPERA_SHOTS_AFTER")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8.0);
    match *step {
        0 if t > wait => {
            let _ = std::fs::create_dir_all(&dir);
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(dir.join("window.png")));
            commands
                .spawn(Screenshot::image(output.handle.clone()))
                .observe(save_with_alpha(dir.join("output.png")));
            *step = 1;
        }
        1 if t > wait + 3.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

/// The section to start on, from `SNAPERA_SECTION`.
/// A model to show in Browse's preview (an assets path), with
/// `SNAPERA_SECTION=browse`.
pub fn preview_file() -> Option<String> {
    std::env::var("SNAPERA_PREVIEW_FILE").ok()
}

/// For pictures of what's further down a section: `SNAPERA_SCROLL=900`
/// starts it scrolled that far.
pub fn start_scroll() -> Option<f32> {
    std::env::var("SNAPERA_SCROLL").ok()?.parse().ok()
}

pub fn start_section() -> Option<String> {
    std::env::var("SNAPERA_SECTION").ok().map(|s| s.to_ascii_lowercase())
}

/// Saves a captured picture with its alpha (Bevy's own saving drops it).
fn save_with_alpha(path: std::path::PathBuf) -> impl FnMut(On<bevy::render::view::screenshot::ScreenshotCaptured>) {
    move |captured| match captured.image.clone().try_into_dynamic() {
        Ok(picture) => {
            if let Err(e) = picture.to_rgba8().save(&path) {
                warn!("Couldn't save {}: {e}", path.display());
            }
        }
        Err(e) => warn!("Couldn't read the captured picture: {e}"),
    }
}
