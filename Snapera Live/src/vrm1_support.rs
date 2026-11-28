//! Makes VRM 1.0 avatars work like VRM 0.x ones.
//!
//! bevy_vrm only reads VRM 0.x: a VRM 1.0 avatar loads as a plain glTF model.
//! Once it has spawned, this module adds what's missing, from the file's own
//! data:
//!
//! - humanoid bones (`BoneName`), so tracking, poses and the rig work;
//! - spring bones (`VRMC_springBone`), so hair and clothes sway;
//! - MToon materials (`VRMC_materials_mtoon`) in place of the standard ones,
//!   so toon shading, shade colors and outlines show.
//!
//! VRM 1.0 thumb bones are named differently; they map to bevy_vrm's
//! (0.x) names: metacarpal → proximal, proximal → intermediate.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::asset::AssetPath;
use bevy::prelude::*;
use bevy_vrm::BoneName;
use bevy_vrm::mtoon::{MtoonMaterial, VrmOutlineMode as OutlineMode};
use bevy_vrm::spring_bones::{SpringBone, SpringBoneLogicState, SpringBones};
use serde_json::Value;

use crate::avatar::{Avatar, AvatarFile};
use crate::edits::{AvatarSummary, GlbDoc};
use crate::rig::HumanBone;

pub struct Vrm1Plugin;

impl Plugin for Vrm1Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FileCache>()
            .add_systems(Update, ((set_up_bones_and_materials, set_up_springs).chain(), world_outlines_on_screen));
    }
}

/// bevy_vrm's name for a VRM 1.0 humanoid bone.
/// The thickest an outline is drawn, as a share of the picture's height.
const OUTLINE_MOST: f32 = 0.01;

/// An outline sized in the world (centimeters, VRM 0.x's unit) as a share
/// of the picture's height, seen by the output camera from `distance`
/// meters with a vertical field of view of `fov` radians.
pub(crate) fn outline_on_screen(centimeters: f32, distance: f32, fov: f32) -> f32 {
    let seen = 2.0 * distance.max(0.1) * (fov.clamp(0.05, 3.0) / 2.0).tan();
    (centimeters * 0.01 / seen).clamp(0.0, OUTLINE_MOST)
}

/// Outlines sized in the world are drawn as screen outlines of the same
/// look instead. The outline shader sizes world outlines by the distance to
/// the nearest camera, and Snapera has cameras right at the avatar (the
/// interface's, the upscaling steps'): that distance is about nothing, the
/// outline grows without end and fills the picture with its color.
fn world_outlines_on_screen(
    mut events: MessageReader<AssetEvent<MtoonMaterial>>,
    mut materials: ResMut<Assets<MtoonMaterial>>,
    settings: Res<crate::persist::AppSettings>,
) {
    let o = &settings.output;
    for event in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = *event else {
            continue;
        };
        let world = materials.get(id).is_some_and(|m| m.outline_mode == OutlineMode::World);
        if world && let Some(m) = materials.get_mut(id) {
            m.outline_mode = OutlineMode::Screen;
            m.outline_width = outline_on_screen(m.outline_width, o.camera_distance, o.camera_fov.to_radians());
        }
    }
}

fn bone_name(vrm1: &str) -> Option<BoneName> {
    let name = match vrm1 {
        "leftThumbMetacarpal" => "leftThumbProximal",
        "leftThumbProximal" => "leftThumbIntermediate",
        "rightThumbMetacarpal" => "rightThumbProximal",
        "rightThumbProximal" => "rightThumbIntermediate",
        other => other,
    };
    serde_json::from_value(Value::String(name.to_owned())).ok()
}

fn index(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok())
}

fn f(v: &Value, default: f32) -> f32 {
    v.as_f64().map_or(default, |x| x as f32)
}

fn linear(v: &Value, default: [f32; 3]) -> Color {
    let c = match v.as_array() {
        Some(a) if a.len() >= 3 => [f(&a[0], 0.0), f(&a[1], 0.0), f(&a[2], 0.0)],
        _ => default,
    };
    Color::LinearRgba(LinearRgba::new(c[0], c[1], c[2], 1.0))
}

/// On an avatar root once its bones and materials are set up (or it isn't a
/// VRM 1.0 avatar).
#[derive(Component)]
pub(crate) struct Vrm1Ready;

/// On an avatar root once its spring bones are set up.
#[derive(Component)]
struct SpringsReady;

/// Parsed avatar data: the file's summary and JSON.
type Parsed = Option<Arc<(AvatarSummary, Value)>>;

/// Each avatar file's summary and JSON, read once per version of the file
/// (Save writes a new one).
#[derive(Resource, Default)]
struct FileCache(HashMap<String, (Option<std::time::SystemTime>, Parsed)>);

impl FileCache {
    fn get(&mut self, file: &str) -> Parsed {
        let path = crate::avatar::asset_file_path(file);
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some((when, parsed)) = self.0.get(file)
            && *when == modified
        {
            return parsed.clone();
        }
        let parsed = crate::locked::read(&path)
            .ok()
            .and_then(|bytes| GlbDoc::parse(&bytes).ok())
            .map(|doc| Arc::new((doc.summary(), doc.json)));
        self.0.insert(file.to_owned(), (modified, parsed.clone()));
        parsed
    }
}

/// Entities under `root` (it included), and the named ones by name.
fn descendants(root: Entity, children: &Query<&Children>, names: &Query<&Name>) -> (Vec<Entity>, HashMap<String, Entity>) {
    let mut all = vec![root];
    let mut named = HashMap::new();
    let mut i = 0;
    while i < all.len() {
        let e = all[i];
        if let Ok(name) = names.get(e) {
            named.insert(name.as_str().to_owned(), e);
        }
        if let Ok(kids) = children.get(e) {
            all.extend(kids.iter());
        }
        i += 1;
    }
    (all, named)
}

/// Bones and materials, for each VRM 1.0 avatar once its nodes exist.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn set_up_bones_and_materials(
    mut commands: Commands,
    mut cache: ResMut<FileCache>,
    asset_server: Res<AssetServer>,
    standard: Res<Assets<StandardMaterial>>,
    mut mtoon: ResMut<Assets<MtoonMaterial>>,
    roots: Query<(Entity, &AvatarFile), (With<Avatar>, Without<Vrm1Ready>)>,
    names: Query<&Name>,
    children: Query<&Children>,
    users: Query<&MeshMaterial3d<StandardMaterial>>,
    no_visibility: Query<(), Without<InheritedVisibility>>,
) {
    for (root, file) in &roots {
        let Some(data) = cache.get(&file.0) else {
            commands.entity(root).insert(Vrm1Ready);
            continue;
        };
        let (summary, json) = (&data.0, &data.1);
        if !summary.vrm1 {
            commands.entity(root).insert(Vrm1Ready);
            continue;
        }
        let (all, nodes) = descendants(root, &children, &names);
        // Wait until the scene has spawned (the head bone's node exists).
        let Some((_, head_node)) = summary.humanoid.iter().find(|(b, _)| b == "head") else {
            commands.entity(root).insert(Vrm1Ready);
            continue;
        };
        if !summary
            .node_names
            .get(*head_node)
            .is_some_and(|n| nodes.contains_key(n))
        {
            continue;
        }

        // Nodes without visibility (bones, in files loaded as plain glTF)
        // break visibility for meshes under them, such as a face on the head.
        for entity in nodes.values() {
            if no_visibility.contains(*entity) {
                commands.entity(*entity).insert(Visibility::default());
            }
        }

        // Humanoid bones.
        let mut tagged = 0;
        for (bone, node) in &summary.humanoid {
            let (Some(name), Some(entity)) = (
                bone_name(bone),
                summary.node_names.get(*node).and_then(|n| nodes.get(n)),
            ) else {
                continue;
            };
            commands.entity(*entity).insert(name);
            tagged += 1;
        }

        // MToon materials, one per glTF material, shared by its meshes.
        let source = file.0.clone();
        let mut made: HashMap<usize, Handle<MtoonMaterial>> = HashMap::new();
        let mut replaced = 0;
        for &entity in &all {
            let Ok(user) = users.get(entity) else {
                continue;
            };
            let Some(slot) = user
                .0
                .path()
                .and_then(|p| p.label())
                .and_then(|l| l.strip_prefix("Material"))
                .map(|r| r.chars().take_while(char::is_ascii_digit).collect::<String>())
                .and_then(|d| d.parse::<usize>().ok())
            else {
                continue;
            };
            let ext = &json["materials"][slot]["extensions"]["VRMC_materials_mtoon"];
            if !ext.is_object() {
                continue;
            }
            let Some(base) = standard.get(&user.0) else {
                continue;
            };
            let handle = made
                .entry(slot)
                .or_insert_with(|| mtoon.add(mtoon_from(base, ext, json, &source, &asset_server)))
                .clone();
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert((MeshMaterial3d(handle), bevy_vrm::mtoon::OutlineSync));
            replaced += 1;
        }
        info!("VRM 1.0 avatar: {tagged} humanoid bones, {replaced} MToon meshes");
        commands.entity(root).insert(Vrm1Ready);
    }
}

/// An MToon material from a standard one plus the `VRMC_materials_mtoon`
/// extension.
fn mtoon_from(
    base: &StandardMaterial,
    ext: &Value,
    json: &Value,
    file: &str,
    asset_server: &AssetServer,
) -> MtoonMaterial {
    let texture = |info: &Value| -> Option<Handle<Image>> {
        let t = index(&info["index"])?;
        // Images exist once per texture index, labeled by the glTF loader.
        let _ = json["textures"].get(t)?;
        let path = AssetPath::from(file.to_owned()).with_label(format!("Texture{t}"));
        asset_server.get_handle(path)
    };
    let mut m = MtoonMaterial {
        base_color: base.base_color,
        base_color_texture: base.base_color_texture.clone(),
        emissive_factor: Color::LinearRgba(base.emissive),
        emissive_texture: base.emissive_texture.clone(),
        normal_map_texture: base.normal_map_texture.clone(),
        alpha_mode: base.alpha_mode,
        double_sided: base.double_sided,
        shade_factor: linear(&ext["shadeColorFactor"], [0.0; 3]),
        shading_shift_factor: f(&ext["shadingShiftFactor"], 0.0),
        shading_toony_factor: f(&ext["shadingToonyFactor"], 0.9),
        gi_equalization_factor: f(&ext["giEqualizationFactor"], 0.9),
        parametric_rim_color: linear(&ext["parametricRimColorFactor"], [0.0; 3]),
        parametric_rim_fresnel_power: f(&ext["parametricRimFresnelPowerFactor"], 5.0),
        parametric_rim_lift_factor: f(&ext["parametricRimLiftFactor"], 0.0),
        rim_lighting_mix_factor: f(&ext["rimLightingMixFactor"], 1.0),
        outline_color: linear(&ext["outlineColorFactor"], [0.0; 3]),
        ..default()
    };
    if let Some(a) = ext["matcapFactor"].as_array()
        && a.len() >= 3
    {
        m.matcap_factor = Vec3::new(f(&a[0], 1.0), f(&a[1], 1.0), f(&a[2], 1.0));
    }
    m.shade_multiply_texture = texture(&ext["shadeMultiplyTexture"]);
    m.matcap_texture = texture(&ext["matcapTexture"]);
    m.rim_multiply_texture = texture(&ext["rimMultiplyTexture"]);
    // Outline width: 1.0 stores meters; this shader uses 0.x's centimeters.
    let width = f(&ext["outlineWidthFactor"], 0.0) * 100.0;
    match ext["outlineWidthMode"].as_str() {
        Some("worldCoordinates") => {
            m.outline_mode = OutlineMode::World;
            m.outline_width = width;
        }
        Some("screenCoordinates") => {
            // (A share of the screen's height, as the shader takes it.)
            m.outline_mode = OutlineMode::Screen;
            m.outline_width = f(&ext["outlineWidthFactor"], 0.0);
        }
        _ => {
            m.outline_mode = OutlineMode::None;
            m.outline_width = 0.0;
        }
    }
    m
}

/// Spring bones, once the rig has found an avatar's bones (so the scene's
/// world transforms are in place).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn set_up_springs(
    mut commands: Commands,
    mut cache: ResMut<FileCache>,
    roots: Query<(Entity, &AvatarFile), (With<Avatar>, With<Vrm1Ready>, Without<SpringsReady>)>,
    bones: Query<&HumanBone>,
    names: Query<&Name>,
    children: Query<&Children>,
    transforms: Query<(&Transform, &GlobalTransform)>,
) {
    for (root, file) in &roots {
        let Some(data) = cache.get(&file.0) else {
            commands.entity(root).insert(SpringsReady);
            continue;
        };
        let (summary, json) = (&data.0, &data.1);
        if !summary.vrm1 {
            commands.entity(root).insert(SpringsReady);
            continue;
        }
        if !bones.iter().any(|b| b.root == root && b.name == BoneName::Head) {
            continue;
        }
        commands.entity(root).insert(SpringsReady);
        let springs = json["extensions"]["VRMC_springBone"]["springs"].as_array();
        let Some(springs) = springs else {
            continue;
        };
        let (_, nodes) = descendants(root, &children, &names);
        set_up_springs_of(&mut commands, root, springs, summary, &nodes, &children, &transforms);
    }
}

fn set_up_springs_of(
    commands: &mut Commands,
    root: Entity,
    springs: &[Value],
    summary: &AvatarSummary,
    nodes: &HashMap<String, Entity>,
    children: &Query<&Children>,
    transforms: &Query<(&Transform, &GlobalTransform)>,
) {
    let mut list = Vec::new();
    for spring in springs {
        let joints = spring["joints"].as_array().map_or(&[][..], Vec::as_slice);
        let Some(first) = joints.first() else {
            continue;
        };
        let gd = &first["gravityDir"];
        let mut bones = Vec::new();
        let mut bone_names = Vec::new();
        // The last joint is the tail: it isn't simulated itself.
        for j in &joints[..joints.len().saturating_sub(1)] {
            let Some(name) = index(&j["node"]).and_then(|n| summary.node_names.get(n)) else {
                continue;
            };
            let Some(&entity) = nodes.get(name) else {
                continue;
            };
            bones.push(entity);
            bone_names.push(name.clone());
        }
        if bones.is_empty() {
            continue;
        }
        list.push(SpringBone {
            bones,
            bone_names,
            center: 0.0,
            drag_force: f(&first["dragForce"], 0.5),
            gravity_dir: Vec3::new(f(&gd[0], 0.0), f(&gd[1], -1.0), f(&gd[2], 0.0)),
            gravity_power: f(&first["gravityPower"], 0.0),
            hit_radius: f(&first["hitRadius"], 0.0),
            stiffness: f(&first["stiffness"], 1.0),
        });
    }
    // The simulation state each joint starts from (as bevy_vrm sets it up
    // for 0.x avatars).
    let mut states = 0;
    for spring in &list {
        for &bone in &spring.bones {
            let Some(next) = children.get(bone).ok().and_then(|c| c.iter().next()) else {
                continue;
            };
            let (Ok((local, global)), Ok((next_local, _))) = (transforms.get(bone), transforms.get(next))
            else {
                continue;
            };
            let axis = next_local.translation.normalize_or_zero();
            let length = next_local.translation.length();
            let tail = global.translation() + global.rotation() * axis * length;
            commands.entity(bone).insert(SpringBoneLogicState {
                prev_tail: tail,
                current_tail: tail,
                bone_axis: axis,
                bone_length: length,
                initial_local_matrix: local.to_matrix(),
                initial_local_rotation: local.rotation,
            });
            states += 1;
        }
    }
    if !list.is_empty() {
        info!("VRM 1.0 avatar: {} spring chains, {states} joints", list.len());
        commands.entity(root).insert(SpringBones(list));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_outline_stays_thin_on_screen() {
        // Miku's: 0.289 cm, seen from 1.9 m through 29°: a few pixels.
        let share = outline_on_screen(0.289, 1.9, 29f32.to_radians());
        assert!(share > 0.002 && share < 0.005, "{share}");
        // Never more than a hundredth of the picture, however near.
        assert_eq!(outline_on_screen(50.0, 0.0, 0.5), OUTLINE_MOST);
        assert_eq!(outline_on_screen(0.0, 1.9, 0.5), 0.0);
    }

    #[test]
    fn maps_vrm1_bone_names() {
        assert_eq!(bone_name("head"), Some(BoneName::Head));
        assert_eq!(bone_name("leftThumbMetacarpal"), Some(BoneName::LeftThumbProximal));
        assert_eq!(bone_name("rightThumbProximal"), Some(BoneName::RightThumbIntermediate));
        assert_eq!(bone_name("leftThumbDistal"), Some(BoneName::LeftThumbDistal));
        assert_eq!(bone_name("notABone"), None);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((set_up_bones_and_materials, set_up_springs));
    }
}
