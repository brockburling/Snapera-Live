//! Snapera: face-tracked avatar app.
//!
//! Stage 1: webcam capture and preview (`capture`, `preview`).
//! Stage 2: VRM avatar in a 3D scene (`avatar`).
//! Stage 3: face tracking (`tracking`) drives the avatar (`rig`).

mod avatar;
mod capture;
mod preview;
mod rig;
mod tracking;

use std::time::Duration;

use bevy::diagnostic::{FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::winit::{UpdateMode, WinitSettings};

fn main() {
    let shared = capture::SharedSlot::default();
    let tracker = tracking::TrackerShared::default();
    tracking::spawn_tracking_thread(tracker.clone());
    capture::spawn_capture_thread(shared.clone(), tracker.clone());

    // Keep updating at about TARGET_FPS even when the window is not focused, so the
    // avatar keeps moving while a game has focus.
    let mode = UpdateMode::reactive_low_power(Duration::from_secs_f64(
        1.0 / f64::from(capture::TARGET_FPS),
    ));

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Snapera".into(),
                resolution: (capture::REQUEST_WIDTH, capture::REQUEST_HEIGHT).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            FrameTimeDiagnosticsPlugin::default(),
            LogDiagnosticsPlugin::default(),
        ))
        .insert_resource(WinitSettings {
            focused_mode: mode,
            unfocused_mode: mode,
        })
        .insert_resource(shared)
        .insert_resource(rig::Tracking(tracker))
        .add_plugins((avatar::AvatarPlugin, preview::PreviewPlugin, rig::RigPlugin))
        .run();
}
