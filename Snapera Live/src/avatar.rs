//! The avatar: which file is loaded and where it stands.
//!
//! The file comes from the settings (`avatar.file`, a path inside `assets`), so
//! picking another avatar in the control panel swaps it. Position, size and
//! turn come from the settings too. Key: R turns the avatar 180 degrees.

use std::f32::consts::PI;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use bevy::app::HierarchyPropagatePlugin;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_vrm::{VrmInstance, VrmPlugins};

use crate::persist::AppSettings;
use crate::props::Prop;

/// Largest glTF JSON chunk we are willing to read when checking the VRM version.
const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;

pub struct AvatarPlugin;

impl Plugin for AvatarPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(VrmPlugins)
            .add_plugins(HierarchyPropagatePlugin::<RenderLayers>::new(PostUpdate))
            .init_resource::<CurrentAvatar>()
            .init_resource::<AvatarFailed>()
            .add_systems(Update, note_failure)
            .add_systems(Update, (flip_key, sync_output, place_avatar).chain())
            .add_systems(Update, (always_draw_skinned, lift_decals));
    }
}

/// Why the avatar's file couldn't be read, if it couldn't (none: it's
/// loading, loaded, or there's no avatar). A failed avatar isn't "loading":
/// waited for, the window stayed hidden for the full half minute at start
/// and the panel said "Loading avatar…" for ever.
#[derive(Resource, Default)]
pub struct AvatarFailed(pub Option<String>);

fn note_failure(avatars: Query<&VrmInstance>, asset_server: Res<AssetServer>, mut failed: ResMut<AvatarFailed>) {
    let why = avatars.iter().find_map(|a| match asset_server.get_load_state(a.0.id()) {
        Some(bevy::asset::LoadState::Failed(error)) => Some(short_reason(&error.to_string())),
        _ => None,
    });
    if failed.0 != why {
        failed.0 = why;
    }
}

/// The reader's own words, without Bevy's "Failed to load asset '…' with
/// asset loader '…':" before them.
fn short_reason(error: &str) -> String {
    error.rsplit_once("': ").map_or(error, |(_, why)| why).trim().to_owned()
}

/// Meshes moved by a skeleton are always drawn. Whether a mesh is in view
/// is judged from where its own node is, but a skinned mesh is drawn where
/// its bones are: a character whose mesh nodes sit under a scaled node
/// (Sketchfab's centimeter characters) was judged to be a speck on the
/// floor, out of view, and never drawn at all.
fn always_draw_skinned(
    mut commands: Commands,
    added: Query<Entity, (Added<bevy::mesh::skinning::SkinnedMesh>, Without<bevy::camera::visibility::NoFrustumCulling>)>,
) {
    for entity in &added {
        commands.entity(entity).insert(bevy::camera::visibility::NoFrustumCulling);
    }
}

// What marks a material as a decal (made by the converters, in the shared
// code), and whether a file's text says VRM 1.0 or 0.x.
pub use snapera_shared::convert::import::{DECAL_MARK, classify_json};

/// Decals are drawn as if a little nearer: they lie a few millimeters off
/// the skin, and the skin under them bends with other bones than they do,
/// so a turned head swallowed its own eyes.
fn lift_decals(
    mut added: Query<(&bevy::gltf::GltfMaterialExtras, &mut MeshMaterial3d<StandardMaterial>), Added<bevy::gltf::GltfMaterialExtras>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (extras, mut material) in &mut added {
        if !extras.value.contains(DECAL_MARK) {
            continue;
        }
        let Some(mut lifted) = materials.get(&material.0).cloned() else { continue };
        // (In steps of the depth picture: about a centimeter for every two
        // meters from the camera.)
        lifted.depth_bias = 40_000.0;
        material.0 = materials.add(lifted);
    }
}

/// Root entity of the loaded avatar. Its children are the VRM scene.
#[derive(Component)]
pub(crate) struct Avatar {
    /// Turn that makes this avatar face the camera (VRM 0.x files face away).
    base_facing: Quat,
    /// `base_facing` plus the user's 180-degree flip. Rotations in the
    /// avatar's own space (head turns, poses) are converted with this.
    pub facing: Quat,
}

/// The avatar file an avatar root was loaded from.
#[derive(Component)]
pub(crate) struct AvatarFile(pub String);

/// The avatar's file and loading state. `generation` goes up on every
/// (re)spawn.
#[derive(Resource, Default)]
pub(crate) struct CurrentAvatar {
    pub file: String,
    pub generation: u64,
    /// Set after the file was saved over (by Snapera Create): load it again
    /// from disk.
    pub reload: bool,
    /// Waiting for a reload to finish before spawning, since when (seconds).
    waiting: Option<(Handle<bevy_vrm::loader::Vrm>, f64)>,
}

fn next_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

type Roots<'w, 's> = Query<'w, 's, (Entity, Option<&'static bevy_vrm::VrmInstanceId>), With<Avatar>>;

/// The library: people's own avatars, props and scenes (see
/// `snapera_shared::paths::library_dir`).
pub(crate) fn library_dir() -> PathBuf {
    snapera_shared::paths::library_dir()
}

/// Full path of a library file (an avatar, a prop, a scene).
pub(crate) fn asset_file_path(file: &str) -> PathBuf {
    library_dir().join(file)
}

fn flip_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut settings: ResMut<AppSettings>,
    typing: Option<Res<crate::ui::Typing>>,
) {
    if typing.is_some_and(|t| t.0) || crate::shortcuts::recording() {
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        settings.avatar.flipped = !settings.avatar.flipped;
    }
}

/// Keeps the avatar on the selected file (reloading it after it was saved
/// over).
#[allow(clippy::too_many_arguments)]
fn sync_output(
    mut commands: Commands,
    settings: Res<AppSettings>,
    mut current: ResMut<CurrentAvatar>,
    roots: Roots,
    attached_props: Query<Entity, (With<Prop>, With<ChildOf>)>,
    asset_server: Res<AssetServer>,
    reloaded: MessageReader<AssetEvent<bevy_vrm::loader::Vrm>>,
    mut scene_spawner: ResMut<SceneSpawner>,
    time: Res<Time>,
) {
    let wanted = settings.avatar.file.clone();
    let mut remove = |commands: &mut Commands| {
        // Detach props first, so they aren't removed with the old avatar.
        for prop in &attached_props {
            commands.entity(prop).remove::<ChildOf>();
        }
        for (entity, instance) in &roots {
            despawn_root(commands, &mut scene_spawner, entity, instance);
        }
    };
    match reload_step(&mut current, &asset_server, reloaded, &time, &wanted) {
        Step::Wait => {}
        Step::Remove => remove(&mut commands),
        Step::Spawn => {
            let file = current.file.clone();
            spawn_avatar(&mut commands, &asset_server, &file);
        }
        Step::Continue => {
            if current.generation > 0 && current.file == wanted && !roots.is_empty() {
                return;
            }
            remove(&mut commands);
            spawn_avatar(&mut commands, &asset_server, &wanted);
            current.file = wanted;
            current.generation = next_generation();
        }
    }
}

enum Step {
    /// A reload is in progress.
    Wait,
    /// A reload starts: take the old avatar away now.
    Remove,
    /// The reload is done: spawn the file again.
    Spawn,
    /// No reload: carry on.
    Continue,
}

/// After the file was saved over: reload it, and spawn once the new version
/// is in (spawning earlier would show the old one, still in memory).
fn reload_step(
    slot: &mut CurrentAvatar,
    asset_server: &AssetServer,
    mut reloaded: MessageReader<AssetEvent<bevy_vrm::loader::Vrm>>,
    time: &Time,
    wanted: &str,
) -> Step {
    if slot.reload {
        slot.reload = false;
        if slot.file.is_empty() {
            return Step::Continue;
        }
        asset_server.reload(slot.file.clone());
        slot.waiting = Some((asset_server.load(slot.file.clone()), time.elapsed_secs_f64()));
        reloaded.clear();
        return Step::Remove;
    }
    let Some((handle, since)) = &slot.waiting else {
        reloaded.clear();
        return Step::Continue;
    };
    let id = handle.id();
    // If Bevy never reports the reload, spawn anyway rather than leave no avatar.
    let timed_out = time.elapsed_secs_f64() - since > 4.0;
    let done = reloaded.read().any(|e| match e {
        AssetEvent::Modified { id: m } | AssetEvent::LoadedWithDependencies { id: m } => *m == id,
        _ => false,
    });
    let failed = matches!(
        asset_server.get_load_state(id),
        Some(bevy::asset::LoadState::Failed(_))
    );
    if !done && !failed && !timed_out && slot.file == wanted {
        return Step::Wait;
    }
    if timed_out {
        warn!("Reloading {} took too long; showing it anyway", slot.file);
    }
    slot.waiting = None;
    slot.generation = next_generation();
    if slot.file == wanted { Step::Spawn } else { Step::Continue }
}

/// Removes an avatar, and its scene from Bevy's scene spawner.
///
/// bevy_vrm spawns each avatar's scene with the scene spawner directly, which
/// keeps a record of it until told otherwise. Left behind, that record makes
/// the spawner update a removed avatar when its file is reloaded, and it
/// panics on the missing parent.
fn despawn_root(
    commands: &mut Commands,
    scene_spawner: &mut SceneSpawner,
    entity: Entity,
    instance: Option<&bevy_vrm::VrmInstanceId>,
) {
    if let Some(instance) = instance {
        scene_spawner.despawn_instance(instance.0);
    }
    commands.entity(entity).despawn();
}

fn spawn_avatar(commands: &mut Commands, asset_server: &AssetServer, file: &str) -> Entity {
    let path = asset_file_path(file);
    if path.exists() {
        info!("Loading avatar {}", path.display());
    } else {
        warn!(
            "Avatar file not found: {}. Add one in the control panel.",
            path.display()
        );
    }
    let base_facing = base_facing(&path);
    commands
        .spawn((
            Avatar {
                base_facing,
                facing: base_facing,
            },
            AvatarFile(file.to_owned()),
            Transform::from_rotation(base_facing),
            Visibility::default(),
            VrmInstance(asset_server.load(file.to_owned())),
        ))
        .id()
}

fn place_avatar(settings: Res<AppSettings>, mut avatars: Query<(&mut Avatar, &mut Transform)>) {
    let a = &settings.avatar;
    for (mut avatar, mut transform) in &mut avatars {
        // Only work when the settings changed or the avatar was just spawned.
        if !settings.is_changed() && !avatar.is_added() {
            continue;
        }
        let flip = if a.flipped {
            Quat::from_rotation_y(PI)
        } else {
            Quat::IDENTITY
        };
        avatar.facing = avatar.base_facing * flip;
        let placed = Transform {
            translation: Vec3::from_array(a.position),
            rotation: Quat::from_rotation_y(a.yaw.to_radians()) * avatar.facing,
            scale: Vec3::splat(a.scale.max(0.01)),
        };
        if *transform != placed {
            *transform = placed;
        }
    }
}

/// VRM 0.x avatars face away from the camera after import; VRM 1.0 ones face it.
fn base_facing(path: &Path) -> Quat {
    match is_vrm1(path) {
        Some(false) => Quat::from_rotation_y(PI),
        Some(true) | None => Quat::IDENTITY,
    }
}

// ---------------------------------------------------------------------------
// VRM version detection (reads only the small JSON header of the .vrm file)
// ---------------------------------------------------------------------------

/// Some(true) for VRM 1.0, Some(false) for VRM 0.x, None if it cannot be told.
pub(crate) fn is_vrm1(path: &Path) -> Option<bool> {
    classify_json(&read_glb_json(path)?)
}

/// Reads the JSON chunk of a .vrm/.glb file without loading the rest.
pub(crate) fn read_glb_json(path: &Path) -> Option<Vec<u8>> {
    if crate::locked::is_locked(path) {
        return read_glb(path).map(|(json, _)| json);
    }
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

/// Reads a whole .vrm/.glb file: its JSON chunk and its binary chunk.
pub(crate) fn read_glb(path: &Path) -> Option<(Vec<u8>, Vec<u8>)> {
    let data = crate::locked::read(path).ok()?;
    split_glb(&data)
}

/// Splits GLB bytes into the JSON chunk and the binary chunk.
fn split_glb(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let header: &[u8; 20] = data.get(0..20)?.try_into().ok()?;
    let json_len = glb_json_length(header)?;
    let json = data.get(20..20 + json_len)?.to_vec();
    // The binary chunk follows: 4-byte length, b"BIN\0", then the data.
    let bin_start = 20 + json_len;
    let bin_len = u32::from_le_bytes(data.get(bin_start..bin_start + 4)?.try_into().ok()?);
    if data.get(bin_start + 4..bin_start + 8)? != b"BIN\0" {
        return None;
    }
    let bin = data
        .get(bin_start + 8..bin_start + 8 + usize::try_from(bin_len).ok()?)?
        .to_vec();
    Some((json, bin))
}

/// Length of the JSON chunk, read from a GLB file's 20-byte header.
fn glb_json_length(header: &[u8; 20]) -> Option<usize> {
    if &header[0..4] != b"glTF" || &header[16..20] != b"JSON" {
        return None;
    }
    let len = u32::from_le_bytes([header[12], header[13], header[14], header[15]]);
    usize::try_from(len).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((flip_key, sync_output, place_avatar, always_draw_skinned));
    }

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
    #[test]
    fn a_failure_is_told_in_the_readers_words() {
        assert_eq!(
            short_reason("Failed to load asset 'avatars/x.vrm' with asset loader 'bevy_vrm::loader::VrmLoader': failed to import glb: failed to parse json: invalid type: null, expected a seq"),
            "failed to import glb: failed to parse json: invalid type: null, expected a seq"
        );
        assert_eq!(short_reason("plain"), "plain");
    }

}
