//! The settings as a Bevy resource: saved automatically shortly after a
//! change, and passed on to the capture and tracking threads.

use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::capture::{CaptureConfig, CaptureControl};
use crate::rig::Tracking;
use crate::settings::{self, Settings};

/// Wait this long after the last change before writing the file.
const SAVE_DELAY: Duration = Duration::from_millis(800);

#[derive(Resource, Deref, DerefMut)]
pub struct AppSettings(pub Settings);

pub struct PersistPlugin;

impl Plugin for PersistPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (one_mouth_source, one_output, sync_threads, autosave).chain())
            .add_systems(Last, save_on_exit);
    }
}

#[derive(Default)]
struct Pending(Option<Instant>);

fn autosave(settings: Res<AppSettings>, mut pending: Local<Pending>) {
    if settings.is_changed() && !settings.is_added() {
        pending.0 = Some(Instant::now());
    }
    if pending.0.is_some_and(|since| since.elapsed() >= SAVE_DELAY) {
        pending.0 = None;
        if let Err(err) = settings::save(&settings) {
            warn!("Could not save settings: {err}");
        }
    }
}

fn save_on_exit(mut exits: MessageReader<AppExit>, settings: Res<AppSettings>) {
    if exits.read().next().is_some()
        && let Err(err) = settings::save(&settings)
    {
        warn!("Could not save settings: {err}");
    }
}

/// Lip sync and face cutouts take turns (see `settings::one_mouth_source`).
fn one_mouth_source(mut settings: ResMut<AppSettings>, mut was: Local<(bool, bool)>) {
    let now = (settings.voice.enabled, settings.cutouts.enabled);
    if now == *was {
        return;
    }
    let settled = settings::one_mouth_source(*was, now);
    if settled != now {
        settings.voice.enabled = settled.0;
        settings.cutouts.enabled = settled.1;
    }
    *was = settled;
}

/// Spout and the virtual camera take turns, and Spout's background is
/// see-through (see `OutputSettings::one_output`).
fn one_output(mut settings: ResMut<AppSettings>, mut was: Local<Option<(bool, bool)>>) {
    let now = (settings.output.virtual_camera, settings.output.spout);
    // (As Snapera starts, things are taken as they are.)
    let before = was.unwrap_or(now);
    let leftover = settings.output.upscaler_before_spout.is_some();
    if now != before || (now.0 && now.1) || settings.output.transparent != now.1 || leftover {
        let mut settled = settings.output;
        settled.one_output(before);
        if settled != settings.output {
            settings.output = settled;
        }
    }
    *was = Some((settings.output.virtual_camera, settings.output.spout));
}

fn sync_threads(
    settings: Res<AppSettings>,
    capture: Res<CaptureControl>,
    tracking: Res<Tracking>,
    mut last_priority: Local<Option<bool>>,
) {
    if !settings.is_changed() {
        return;
    }
    capture.set_config(CaptureConfig::from(&settings.camera));
    if tracking.0.is_enabled() != settings.tracking.enabled {
        tracking.0.set_enabled(settings.tracking.enabled);
    }
    tracking.0.set_max_fps(settings.tracking.max_fps);
    let processor = std::thread::available_parallelism().map_or(1, usize::from);
    tracking.0.set_threads(crate::settings::tracking_threads(settings.tracking.threads, processor));
    tracking.0.set_hands(settings.tracking.hands, settings.tracking.hands_swap);
    tracking.0.set_cutouts(settings.cutouts.enabled);
    // (Eye cutouts show the real eyes: where they look isn't needed.)
    tracking.0.set_gaze(settings.tracking.gaze && !settings.cutouts.covers().0);
    if *last_priority != Some(settings.output.low_priority) {
        crate::perf::set_low_priority(settings.output.low_priority);
        *last_priority = Some(settings.output.low_priority);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((one_mouth_source, one_output, sync_threads, autosave, save_on_exit));
    }
}
