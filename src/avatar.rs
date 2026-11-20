//! Stage 2: load a VRM avatar into a simple 3D scene.
//!
//! Put the avatar at `assets/avatar.vrm` in the project folder, or set the
//! SNAPERA_AVATAR environment variable to another file name inside `assets/`.
//!
//! Keys: R flips the avatar 180 degrees, G toggles a green-screen background.
//! Stage 3 face tracking is applied to the avatar in `rig.rs`.

use std::f32::consts::PI;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use bevy::asset::io::file::FileAssetReader;
use bevy::prelude::*;
use bevy_vrm::mtoon::MtoonSun;
use bevy_vrm::{VrmInstance, VrmPlugins};

const DEFAULT_AVATAR: &str = "avatar.vrm";
const BACKGROUND_NEUTRAL: Color = Color::srgb(0.12, 0.12, 0.14);
const GREEN_SCREEN: Color = Color::srgb(0.0, 1.0, 0.0);
/// Largest glTF JSON chunk we are willing to read when checking the VRM version.
const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;

pub struct AvatarPlugin;

impl Plugin for AvatarPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(VrmPlugins)
            .insert_resource(ClearColor(BACKGROUND_NEUTRAL))
            .add_systems(Startup, setup_scene)
            .add_systems(Update, (flip_avatar, toggle_green_screen));
    }
}

/// Root entity of the loaded avatar. Its children are the VRM scene.
#[derive(Component)]
pub(crate) struct Avatar;

fn setup_scene(mut commands: Commands, asset_server: Res<AssetServer>) {
    // Head-and-shoulders framing for a roughly human-sized avatar.
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 1.35, 1.7).looking_at(Vec3::new(0.0, 1.3, 0.0), Vec3::Y),
    ));

    // Shadows are off on purpose: they cost GPU time and a streamed avatar rarely needs them.
    commands.spawn((
        DirectionalLight {
            illuminance: 10_000.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_rotation(Quat::from_rotation_x(-PI / 3.0)),
        MtoonSun,
    ));

    let name = avatar_file_name();
    let path = avatar_path();
    if path.exists() {
        info!("Loading avatar {}", path.display());
    } else {
        warn!(
            "No avatar found. Put a .vrm file at {} or set SNAPERA_AVATAR.",
            path.display()
        );
    }
    info!(
        "Keys: R flips the avatar, G green screen, P webcam preview, \
         C recalibrate face, T face tracking on/off"
    );

    commands.spawn((
        Avatar,
        Transform::from_rotation(initial_rotation(&path)),
        VrmInstance(asset_server.load(name)),
    ));
}

fn avatar_file_name() -> String {
    std::env::var("SNAPERA_AVATAR").unwrap_or_else(|_| DEFAULT_AVATAR.to_owned())
}

/// Full path of the avatar file on disk.
pub(crate) fn avatar_path() -> PathBuf {
    FileAssetReader::get_base_path()
        .join("assets")
        .join(avatar_file_name())
}

/// VRM 0.x avatars face away from the camera after import; VRM 1.0 ones face it.
fn initial_rotation(path: &Path) -> Quat {
    match is_vrm1(path) {
        Some(false) => Quat::from_rotation_y(PI),
        Some(true) | None => Quat::IDENTITY,
    }
}

fn flip_avatar(keys: Res<ButtonInput<KeyCode>>, mut avatars: Query<&mut Transform, With<Avatar>>) {
    if keys.just_pressed(KeyCode::KeyR) {
        for mut transform in &mut avatars {
            transform.rotate_y(PI);
        }
    }
}

fn toggle_green_screen(keys: Res<ButtonInput<KeyCode>>, mut clear_color: ResMut<ClearColor>) {
    if keys.just_pressed(KeyCode::KeyG) {
        clear_color.0 = if clear_color.0 == GREEN_SCREEN {
            BACKGROUND_NEUTRAL
        } else {
            GREEN_SCREEN
        };
    }
}

// ---------------------------------------------------------------------------
// VRM version detection (reads only the small JSON header of the .vrm file)
// ---------------------------------------------------------------------------

/// Some(true) for VRM 1.0, Some(false) for VRM 0.x, None if it cannot be told.
fn is_vrm1(path: &Path) -> Option<bool> {
    classify_json(&read_glb_json(path)?)
}

/// Reads the JSON chunk of a .vrm/.glb file without loading the rest.
pub(crate) fn read_glb_json(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 20];
    file.read_exact(&mut header).ok()?;

    let json_len = glb_json_length(&header)?;
    if json_len > MAX_JSON_BYTES {
        return None;
    }
    let mut json = vec![0u8; json_len];
    file.read_exact(&mut json).ok()?;
    Some(json)
}

/// Length of the JSON chunk, read from a GLB file's 20-byte header.
fn glb_json_length(header: &[u8; 20]) -> Option<usize> {
    if &header[0..4] != b"glTF" || &header[16..20] != b"JSON" {
        return None;
    }
    let len = u32::from_le_bytes([header[12], header[13], header[14], header[15]]);
    usize::try_from(len).ok()
}

fn classify_json(json: &[u8]) -> Option<bool> {
    if contains(json, b"\"VRMC_vrm\"") {
        Some(true)
    } else if contains(json, b"\"VRM\"") {
        Some(false)
    } else {
        None
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_vrm1() {
        assert_eq!(
            classify_json(br#"{"extensions":{"VRMC_vrm":{}}}"#),
            Some(true)
        );
    }

    #[test]
    fn detects_vrm0() {
        assert_eq!(classify_json(br#"{"extensions":{"VRM":{}}}"#), Some(false));
    }

    #[test]
    fn unknown_when_no_vrm_extension() {
        assert_eq!(classify_json(br#"{"asset":{"version":"2.0"}}"#), None);
    }

    #[test]
    fn reads_glb_json_length() {
        let mut header = [0u8; 20];
        header[0..4].copy_from_slice(b"glTF");
        header[12..16].copy_from_slice(&5u32.to_le_bytes());
        header[16..20].copy_from_slice(b"JSON");
        assert_eq!(glb_json_length(&header), Some(5));

        header[16..20].copy_from_slice(b"BIN\0");
        assert_eq!(glb_json_length(&header), None);
    }
}
