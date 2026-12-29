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
use bevy_vrm::spring_bones::{SpringBone, SpringBones};
use serde_json::Value;

use crate::avatar::{Avatar, AvatarFile};
use crate::edits::{AvatarSummary, GlbDoc};
use crate::rig::HumanBone;

pub struct Vrm1Plugin;

impl Plugin for Vrm1Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FileCache>()
            .add_systems(Update, ((set_up_bones_and_materials, set_up_springs).chain(), world_outlines_on_screen, tune_sway, sway_springs, tune_shade, swap_materials));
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

/// A toon material's shade as it was made, at this strength and edge (the
/// avatar's Shading sliders: 1 is as made). Weaker fades the shade's color
/// toward none; stronger darkens it. A softer edge widens the fade from
/// light to shade; a harder one narrows it to a line.
pub(crate) fn shade_at(made: (LinearRgba, f32), strength: f32, edge: f32) -> (LinearRgba, f32) {
    let (color, toony) = made;
    let channel = |v: f32| if strength <= 1.0 { 1.0 + (v - 1.0) * strength } else { v * (1.0 - 0.6 * (strength - 1.0)) };
    let color = LinearRgba::new(channel(color.red), channel(color.green), channel(color.blue), color.alpha);
    let toony = if edge <= 1.0 { toony * edge } else { toony + (1.0 - toony) * (edge - 1.0) };
    (color, toony.clamp(0.0, 0.97))
}

/// On a piece of a mesh whose material one of the avatar's switches has
/// changed (see `parts`): which of the file's materials it has or waits
/// for, the one it had as made, and the new one while it's still being
/// read.
#[derive(Component)]
struct SwitchedMaterial {
    index: usize,
    on: bool,
    plain: Option<Handle<StandardMaterial>>,
    toon: Option<Handle<MtoonMaterial>>,
}

/// Puts on the materials the avatar's switches want (a fur on, eyes that
/// glow), and the ones it came with back when a switch is turned back.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn swap_materials(
    mut commands: Commands,
    mut cache: ResMut<FileCache>,
    asset_server: Res<AssetServer>,
    roots: Query<(Entity, &AvatarFile), (With<Avatar>, With<Vrm1Ready>)>,
    children: Query<&Children>,
    names: Query<&Name>,
    with_mesh: Query<(), With<Mesh3d>>,
    toon_used: Query<&MeshMaterial3d<MtoonMaterial>>,
    plain_used: Query<&MeshMaterial3d<StandardMaterial>>,
    switched: Query<&SwitchedMaterial>,
    mut plain_made: ResMut<Assets<StandardMaterial>>,
    mut mtoon: ResMut<Assets<MtoonMaterial>>,
    mut wait: Local<f32>,
    time: Res<Time>,
) {
    *wait -= time.delta_secs();
    if *wait > 0.0 {
        return;
    }
    *wait = 0.2;
    let wanted = crate::parts::wanted_materials();
    for (root, file) in &roots {
        if wanted.0 != file.0 || (wanted.1.is_empty() && switched.is_empty()) {
            continue;
        }
        let mut todo = vec![root];
        while let Some(entity) = todo.pop() {
            let kids: Vec<Entity> = children.get(entity).map(|c| c.iter().collect()).unwrap_or_default();
            todo.extend(kids.iter().copied());
            let Ok(name) = names.get(entity) else { continue };
            for (slot, piece) in kids.iter().copied().filter(|k| with_mesh.contains(*k)).enumerate() {
                let want = wanted.1.get(&(name.as_str().to_owned(), slot)).copied();
                let has = switched.get(piece).ok();
                match (want, has) {
                    (None, None) => {}
                    // Turned back: the one it came with.
                    (None, Some(was)) => {
                        let mut piece = commands.entity(piece);
                        piece.remove::<(MeshMaterial3d<StandardMaterial>, MeshMaterial3d<MtoonMaterial>, SwitchedMaterial)>();
                        match (&was.toon, &was.plain) {
                            (Some(toon), _) => {
                                piece.insert(MeshMaterial3d(toon.clone()));
                            }
                            (None, Some(plain)) => {
                                piece.insert(MeshMaterial3d(plain.clone()));
                            }
                            (None, None) => {}
                        }
                    }
                    (Some(index), Some(is)) if is.index == index && is.on => {}
                    (Some(index), has) => {
                        // What it came with, kept from the first change.
                        let (plain, toon) = match has {
                            Some(was) => (was.plain.clone(), was.toon.clone()),
                            None => (plain_used.get(piece).ok().map(|m| m.0.clone()), toon_used.get(piece).ok().map(|m| m.0.clone())),
                        };
                        let Some(data) = cache.get(&file.0) else { continue };
                        let json = &data.1;
                        let said = &json["materials"][index];
                        if !said.is_object() {
                            continue;
                        }
                        // The file's material, made here from what the file
                        // says of it: the loader only makes the ones a mesh
                        // wears. (Its pictures it has; they're asked for by
                        // their places in the file.)
                        let picture = |info: &Value| -> Option<Handle<Image>> {
                            let texture = self::index(&info["index"])?;
                            json["textures"].get(texture)?;
                            Some(asset_server.load(AssetPath::from(file.0.clone()).with_label(format!("Texture{texture}"))))
                        };
                        let pbr = &said["pbrMetallicRoughness"];
                        let factor = |v: &Value, at: usize, or: f32| v[at].as_f64().map_or(or, |f| f as f32);
                        let color = &pbr["baseColorFactor"];
                        let glow = &said["emissiveFactor"];
                        let base = StandardMaterial {
                            base_color: Color::LinearRgba(LinearRgba::new(factor(color, 0, 1.0), factor(color, 1, 1.0), factor(color, 2, 1.0), factor(color, 3, 1.0))),
                            base_color_texture: picture(&pbr["baseColorTexture"]),
                            emissive: LinearRgba::new(factor(glow, 0, 0.0), factor(glow, 1, 0.0), factor(glow, 2, 0.0), 1.0),
                            emissive_texture: picture(&said["emissiveTexture"]),
                            alpha_mode: match said["alphaMode"].as_str() {
                                Some("BLEND") => AlphaMode::Blend,
                                Some("MASK") => AlphaMode::Mask(said["alphaCutoff"].as_f64().map_or(0.5, |c| c as f32)),
                                _ => AlphaMode::Opaque,
                            },
                            double_sided: said["doubleSided"].as_bool().unwrap_or(false),
                            cull_mode: if said["doubleSided"].as_bool().unwrap_or(false) { None } else { Some(bevy::render::render_resource::Face::Back) },
                            perceptual_roughness: pbr["roughnessFactor"].as_f64().map_or(1.0, |r| r as f32),
                            metallic: pbr["metallicFactor"].as_f64().map_or(0.0, |m| m as f32),
                            ..default()
                        };
                        let ext = &said["extensions"]["VRMC_materials_mtoon"];
                        let mut put = commands.entity(piece);
                        put.remove::<(MeshMaterial3d<StandardMaterial>, MeshMaterial3d<MtoonMaterial>)>();
                        if ext.is_object() {
                            let mut made = mtoon_from(&base, ext, json, &file.0, &asset_server);
                            // (Its shade is its own picture, darkened.)
                            if made.shade_multiply_texture.is_none() && ext["shadeMultiplyTexture"].is_object() {
                                made.shade_multiply_texture = picture(&ext["shadeMultiplyTexture"]);
                            }
                            put.insert((MeshMaterial3d(mtoon.add(made)), bevy_vrm::mtoon::OutlineSync));
                        } else {
                            put.insert(MeshMaterial3d(plain_made.add(base)));
                        }
                        info!("A switch put material {index} of the file ({}) on piece {slot} of {}", said["name"].as_str().unwrap_or("unnamed"), name.as_str());
                        put.insert(SwitchedMaterial { index, on: true, plain, toon });
                    }
                }
            }
        }
    }
}

/// A plain material that's toon-shaded while the Shading sliders are
/// moved: the plain one, to go back to.
#[derive(Component)]
struct WasPlain(Handle<StandardMaterial>);

/// The shade a plain material is given as its own "as made" when the
/// sliders make it a toon one: a soft, slightly cool shade.
const PLAIN_SHADE: (LinearRgba, f32) = (LinearRgba::new(0.5, 0.5, 0.56, 1.0), 0.6);

/// The avatar's Shading sliders (`AvatarSettings::shade`, `shade_edge`)
/// on its toon materials. A material that isn't a toon one is lit by the
/// scene's lights as it is while both sliders are at 1; moved, it's shown
/// as a toon one (its color and pictures kept) so that the sliders work
/// on every avatar, and it's the plain one again back at 1.
#[allow(clippy::too_many_arguments)]
fn tune_shade(
    mut commands: Commands,
    settings: Res<crate::persist::AppSettings>,
    avatars: Query<Entity, With<Avatar>>,
    children: Query<&Children>,
    used: Query<&MeshMaterial3d<MtoonMaterial>>,
    plain_used: Query<&MeshMaterial3d<StandardMaterial>>,
    were_plain: Query<&WasPlain>,
    plain_materials: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<MtoonMaterial>>,
    mut as_made: Local<HashMap<AssetId<MtoonMaterial>, (LinearRgba, f32)>>,
    mut last: Local<(f32, f32, usize)>,
    mut wait: Local<f32>,
    time: Res<Time>,
) {
    let (strength, edge) = (settings.0.avatar.shade.clamp(0.0, 2.0), settings.0.avatar.shade_edge.clamp(0.0, 2.0));
    let changed = (strength - last.0).abs() > 1e-4 || (edge - last.1).abs() > 1e-4;
    // (New materials are looked for a few times a second: an avatar's
    // arrive a little after it does.)
    *wait -= time.delta_secs();
    if !changed && *wait > 0.0 {
        return;
    }
    *wait = 0.3;
    let plain = (strength - 1.0).abs() < 1e-4 && (edge - 1.0).abs() < 1e-4;
    let mut ids = Vec::new();
    let mut fresh = false;
    let mut todo: Vec<Entity> = avatars.iter().collect();
    while let Some(entity) = todo.pop() {
        if let Ok(kids) = children.get(entity) {
            todo.extend(kids.iter());
        }
        if let Ok(material) = used.get(entity) {
            match were_plain.get(entity) {
                // Back at 1 and 1: the plain material again.
                Ok(was) if plain => {
                    as_made.remove(&material.id());
                    commands.entity(entity).remove::<(MeshMaterial3d<MtoonMaterial>, WasPlain)>().insert(MeshMaterial3d(was.0.clone()));
                }
                _ => ids.push(material.id()),
            }
        } else if !plain
            && let Ok(handle) = plain_used.get(entity)
            && let Some(base) = plain_materials.get(handle.id())
            // (Not the ones lifted off the skin they lie on, eyes and such
            // drawn as stickers: a toon material can't be lifted.)
            && base.depth_bias == 0.0
        {
            let toon = materials.add(MtoonMaterial {
                base_color: base.base_color,
                base_color_texture: base.base_color_texture.clone(),
                emissive_factor: Color::LinearRgba(base.emissive),
                emissive_texture: base.emissive_texture.clone(),
                normal_map_texture: base.normal_map_texture.clone(),
                alpha_mode: base.alpha_mode,
                double_sided: base.double_sided,
                shade_factor: Color::LinearRgba(PLAIN_SHADE.0),
                shade_multiply_texture: base.base_color_texture.clone(),
                shading_shift_factor: 0.0,
                shading_toony_factor: PLAIN_SHADE.1,
                gi_equalization_factor: 0.9,
                ..default()
            });
            as_made.insert(toon.id(), PLAIN_SHADE);
            ids.push(toon.id());
            fresh = true;
            commands.entity(entity).remove::<MeshMaterial3d<StandardMaterial>>().insert((MeshMaterial3d(toon), WasPlain(handle.0.clone())));
        }
    }
    for id in &ids {
        if !as_made.contains_key(id)
            && let Some(material) = materials.get(*id)
        {
            as_made.insert(*id, (material.shade_factor.to_linear(), material.shading_toony_factor));
            fresh = true;
        }
    }
    if as_made.len() > 4096 {
        as_made.retain(|id, _| ids.contains(id));
    }
    // (As made at 1 and 1: nothing to touch until a slider moves.)
    if !(changed || fresh && !plain) {
        return;
    }
    *last = (strength, edge, ids.len());
    for id in ids {
        let Some(made) = as_made.get(&id).copied() else { continue };
        let (color, toony) = shade_at(made, strength, edge);
        if let Some(material) = materials.get_mut(id) {
            material.shade_factor = Color::LinearRgba(color);
            material.shading_toony_factor = toony;
        }
    }
}

/// A shape a swaying part is kept out of: a ball, or a capsule from `at`
/// to `end`, in the space of the bone it's on.
#[derive(Clone, Copy)]
struct SwayCollider {
    on: Entity,
    at: Vec3,
    end: Option<Vec3>,
    radius: f32,
}

/// An avatar's springs' colliders, in the order of its `SpringBones`.
#[derive(Component)]
struct SwayColliders(Vec<Vec<SwayCollider>>);

/// Where a tip ends up when it's pushed out of a ball or capsule (ends
/// `a` and `b`, the same for a ball) it has got into: on its surface,
/// `reach` from the middle line. Unmoved if it's outside.
fn pushed_out(tip: Vec3, a: Vec3, b: Vec3, reach: f32) -> Vec3 {
    let along = b - a;
    let t = if along.length_squared() > 1e-10 { ((tip - a).dot(along) / along.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    let nearest = a + along * t;
    let away = tip - nearest;
    if away.length_squared() >= reach * reach {
        return tip;
    }
    nearest + away.try_normalize().unwrap_or(Vec3::Y) * reach
}

/// Where a swaying bone's tip is and was, and how the bone was made: as
/// bevy_vrm's own state for VRM 0.x avatars, kept apart so that its
/// springs leave these bones to `sway_springs`.
#[derive(Component)]
struct SwayState {
    prev_tail: Vec3,
    current_tail: Vec3,
    bone_axis: Vec3,
    bone_length: f32,
    initial_local_matrix: Mat4,
    initial_local_rotation: Quat,
}

/// The springs of VRM 1.0 avatars and of characters made into avatars
/// here. bevy_vrm's springs pull a bone back toward its parent's own
/// direction, which is right only for a bone made with no turn of its own
/// (as every bone of a VRM 0.x avatar is). These bones have turns: a tail
/// made hanging down was pulled straight up along the spine. Here a bone
/// is pulled back to where it was made.
fn sway_springs(
    mut transforms: Query<(&mut GlobalTransform, &mut Transform)>,
    mut states: Query<&mut SwayState>,
    parents: Query<&ChildOf>,
    avatars: Query<(&SpringBones, Option<&SwayColliders>)>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    for (springs, colliders) in &avatars {
        for (number, spring) in springs.0.iter().enumerate() {
            // Where this spring's colliders are now.
            let shapes: Vec<(Vec3, Vec3, f32)> = colliders
                .and_then(|c| c.0.get(number))
                .into_iter()
                .flatten()
                .filter_map(|c| {
                    let (global, _) = transforms.get(c.on).ok()?;
                    let size = global.to_scale_rotation_translation().0.abs().max_element();
                    let a = global.transform_point(c.at);
                    Some((a, c.end.map_or(a, |e| global.transform_point(e)), c.radius * size + spring.hit_radius))
                })
                .collect();
            for &bone in &spring.bones {
                let Ok(mut state) = states.get_mut(bone) else { continue };
                let Ok(parent) = parents.get(bone).map(ChildOf::parent) else { continue };
                let (Ok((global, _)), Ok((parent_global, _))) = (transforms.get(bone), transforms.get(parent)) else { continue };
                let (at, parent_global) = (global.translation(), *parent_global);
                let parent_turn = parent_global.to_scale_rotation_translation().1;
                let inertia = (state.current_tail - state.prev_tail) * (1.0 - spring.drag_force);
                let stiffness = dt * (parent_turn * state.initial_local_rotation * state.bone_axis) * spring.stiffness;
                let external = dt * spring.gravity_dir * spring.gravity_power;
                let reach = state.current_tail + inertia + stiffness + external - at;
                let Some(reach) = reach.try_normalize() else { continue };
                let mut next_tail = at + reach * state.bone_length;
                for (a, b, radius) in &shapes {
                    let out = pushed_out(next_tail, *a, *b, *radius);
                    if out != next_tail {
                        // (Out of the shape, and still the bone's length away.)
                        next_tail = at + (out - at).try_normalize().unwrap_or(reach) * state.bone_length;
                    }
                }
                state.prev_tail = state.current_tail;
                state.current_tail = next_tail;
                let Some(to) = (parent_global.to_matrix() * state.initial_local_matrix).inverse().transform_point3(next_tail).try_normalize() else { continue };
                let Ok((mut global, mut local)) = transforms.get_mut(bone) else { continue };
                local.rotation = state.initial_local_rotation * Quat::from_rotation_arc(state.bone_axis, to);
                *global = parent_global.mul_transform(*local);
            }
        }
    }
}

/// An avatar's springs as it was made: stiffness, drag and gravity each.
#[derive(Component)]
struct SwayAsMade(Vec<[f32; 3]>);

/// The avatar's Sway setting (`AvatarSettings::sway`) on its springs:
/// looser or stiffer than made, or held still.
fn tune_sway(
    mut commands: Commands,
    settings: Res<crate::persist::AppSettings>,
    mut avatars: Query<(Entity, &mut SpringBones, Option<&SwayAsMade>)>,
    mut last: Local<f32>,
) {
    let sway = settings.0.avatar.sway.clamp(0.0, 2.0);
    for (entity, mut springs, made) in &mut avatars {
        let as_made: Vec<[f32; 3]> = match made {
            Some(_) if (sway - *last).abs() < 1e-4 => continue,
            Some(made) => made.0.clone(),
            None => {
                let made: Vec<[f32; 3]> = springs.0.iter().map(|s| [s.stiffness, s.drag_force, s.gravity_power]).collect();
                commands.entity(entity).insert(SwayAsMade(made.clone()));
                made
            }
        };
        for (spring, [stiffness, drag, gravity]) in springs.0.iter_mut().zip(as_made) {
            if sway < 0.01 {
                // Held still: pulled straight back, with nothing carried on.
                (spring.stiffness, spring.drag_force, spring.gravity_power) = (stiffness.max(4.0), 1.0, 0.0);
            } else {
                (spring.stiffness, spring.drag_force, spring.gravity_power) = (stiffness / sway.powf(1.5), (drag / sway.max(1.0)).clamp(0.0, 1.0), gravity * sway.min(1.5));
            }
        }
    }
    *last = sway;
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
        set_up_springs_of(&mut commands, root, &json["extensions"]["VRMC_springBone"], springs, summary, &nodes, &children, &transforms);
    }
}

#[allow(clippy::too_many_arguments)]
fn set_up_springs_of(
    commands: &mut Commands,
    root: Entity,
    ext: &Value,
    springs: &[Value],
    summary: &AvatarSummary,
    nodes: &HashMap<String, Entity>,
    children: &Query<&Children>,
    transforms: &Query<(&Transform, &GlobalTransform)>,
) {
    let mut list = Vec::new();
    // The shapes each spring is kept out of, in the springs' order.
    let mut kept_out: Vec<Vec<SwayCollider>> = Vec::new();
    let collider = |number: usize| -> Option<SwayCollider> {
        let c = &ext["colliders"][number];
        let on = *nodes.get(index(&c["node"]).and_then(|n| summary.node_names.get(n))?)?;
        let point = |v: &Value| Vec3::new(f(&v[0], 0.0), f(&v[1], 0.0), f(&v[2], 0.0));
        let (shape, capsule) = if c["shape"]["capsule"].is_object() { (&c["shape"]["capsule"], true) } else { (&c["shape"]["sphere"], false) };
        let radius = f(&shape["radius"], 0.0);
        (radius > 0.0).then(|| SwayCollider { on, at: point(&shape["offset"]), end: capsule.then(|| point(&shape["tail"])), radius })
    };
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
        kept_out.push(
            spring["colliderGroups"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(index)
                .flat_map(|g| ext["colliderGroups"][g]["colliders"].as_array().into_iter().flatten().filter_map(index))
                .filter_map(&collider)
                .collect(),
        );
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
            commands.entity(bone).insert(SwayState {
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
        commands.entity(root).insert((SpringBones(list), SwayColliders(kept_out)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_is_pushed_out_of_a_ball_and_a_capsule() {
        // Inside a ball: out to its surface. Outside: left alone.
        let out = pushed_out(Vec3::new(0.05, 0.0, 0.0), Vec3::ZERO, Vec3::ZERO, 0.2);
        assert!((out - Vec3::new(0.2, 0.0, 0.0)).length() < 1e-5);
        assert_eq!(pushed_out(Vec3::new(0.5, 0.0, 0.0), Vec3::ZERO, Vec3::ZERO, 0.2), Vec3::new(0.5, 0.0, 0.0));
        // Beside a capsule's middle: straight out from its line.
        let out = pushed_out(Vec3::new(0.05, 0.5, 0.0), Vec3::ZERO, Vec3::Y, 0.2);
        assert!((out - Vec3::new(0.2, 0.5, 0.0)).length() < 1e-5);
    }

    #[test]
    fn shading_sliders_leave_as_made_at_one() {
        let made = (LinearRgba::new(0.5, 0.6, 0.7, 1.0), 0.6);
        assert_eq!(shade_at(made, 1.0, 1.0), made);
        // Flat: no shade color at all. Deep: darker. Soft and hard edges.
        assert_eq!(shade_at(made, 0.0, 1.0).0, LinearRgba::new(1.0, 1.0, 1.0, 1.0));
        assert!(shade_at(made, 2.0, 1.0).0.red < 0.25);
        assert_eq!(shade_at(made, 1.0, 0.0).1, 0.0);
        assert!(shade_at(made, 1.0, 2.0).1 > 0.95);
    }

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
