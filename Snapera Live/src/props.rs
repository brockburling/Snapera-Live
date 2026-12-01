//! Props: extra 3D objects such as desks, keyboards, drinks or hats.
//!
//! Each prop in the settings becomes one entity. A static prop stays at its
//! position in the scene; an attached prop is parented to one of the avatar's
//! bones, so it follows the avatar. `.glb`/`.gltf` files load through Bevy's
//! glTF loader and `.vrm` files through bevy_vrm.

use std::collections::HashMap;

use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy_vrm::VrmInstance;

use crate::persist::AppSettings;
use crate::rig::AvatarBones;
use crate::settings::{AttachTarget, PropMode, PropSettings, can_attach_to_prop};

pub struct PropsPlugin;

impl Plugin for PropsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PropHoverRequest>()
            .init_resource::<PropHover>()
            .init_resource::<PropGizmoRequest>()
            .init_resource::<PropGizmo>()
            .init_resource::<PropAttachRequest>()
            .init_resource::<PropSlides>()
            .init_resource::<SceneLoading>()
            .add_systems(
                Update,
                (apply_attach, sync_props, slide_props, finish_gltf_props, watch_loading, hover_prop, prop_gizmo)
                    .chain()
                    // (After the rig has said how far a hand slid a prop,
                    // so the prop and the hand move in the same frame.)
                    .after(crate::rig::BonesPosed),
            );
    }
}

/// A scene coming in all at once (at start, switching avatars or loading a
/// scene): the avatar and its props are kept out of sight until every prop
/// has loaded (textures too), so viewers never see the avatar reaching for
/// a desk that isn't there yet. A single prop added just appears.
#[derive(Resource, Default)]
pub struct SceneLoading {
    /// When the wait began, while waiting.
    since: Option<std::time::Instant>,
    /// Props still loading, of how many in the scene (for the panel).
    pub waiting: usize,
    pub total: usize,
    /// How many of the every-5-seconds reports were logged.
    told: u32,
}

impl SceneLoading {
    /// Whether the scene is being held back.
    pub fn holding(&self) -> bool {
        self.since.is_some()
    }

    fn start(&mut self) {
        if self.since.is_none() {
            self.since = Some(std::time::Instant::now());
        }
    }
}

/// The longest a scene is held back for (seconds): a prop that never
/// finishes doesn't keep the avatar away.
const HOLD_AT_MOST: f32 = 20.0;

/// The file a prop is loaded from, kept (so Bevy still knows whether it
/// loaded, or failed, once its scene has been made from it).
#[derive(Component)]
struct PropSource(UntypedHandle);

/// A prop entity, linked to its settings by id.
#[derive(Component)]
pub struct Prop {
    id: u64,
    file: String,
}

impl Prop {
    /// The id of its settings.
    pub fn id(&self) -> u64 {
        self.id
    }
}

/// Where the mouse is over the output preview (0 to 1 across and down), to
/// find the prop under it. Set by the interface each frame it hovers.
#[derive(Resource, Default)]
pub struct PropHoverRequest(pub Option<Vec2>);

/// The prop under the mouse in the output preview, and how to move it.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct PropHover {
    pub id: Option<u64>,
    /// How far the prop's position setting changes for one meter of
    /// movement to the right and up on screen (its parent's axes: the scene
    /// for static props, the bone for attached ones).
    pub right: [f32; 3],
    pub up: [f32; 3],
    /// Distance from the output camera, in meters (for meters per pixel).
    pub depth: f32,
}

/// The output camera that draws the scene (not the overlay one).
type MainOutputCamera = (
    With<crate::output::OutputCamera>,
    Without<crate::output::OverlayCamera>,
);

/// Finds the prop under the mouse in the output preview.
#[allow(clippy::too_many_arguments)]
fn hover_prop(
    mut request: ResMut<PropHoverRequest>,
    mut hover: ResMut<PropHover>,
    cameras: Query<(&Camera, &GlobalTransform), MainOutputCamera>,
    mut ray_cast: bevy::picking::mesh_picking::ray_cast::MeshRayCast,
    props: Query<&Prop>,
    parents: Query<&ChildOf>,
    globals: Query<&GlobalTransform>,
) {
    use bevy::picking::mesh_picking::ray_cast::{MeshRayCastSettings, RayCastVisibility};
    let Some(uv) = request.0.take() else {
        if hover.id.is_some() {
            *hover = PropHover::default();
        }
        return;
    };
    let Ok((camera, camera_transform)) = cameras.single() else {
        return;
    };
    // In the camera's own pixels (fewer than the output's in a performance mode).
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    let point = uv * size;
    let Ok(ray) = camera.viewport_to_world(camera_transform, point) else {
        return;
    };
    // The prop entity a mesh belongs to.
    let owner = |e: Entity| -> Option<Entity> {
        let mut e = e;
        for _ in 0..64 {
            if props.contains(e) {
                return Some(e);
            }
            e = parents.get(e).ok()?.parent();
        }
        None
    };
    let only_props = |e: Entity| owner(e).is_some();
    let settings = MeshRayCastSettings::default()
        .with_visibility(RayCastVisibility::Visible)
        .with_filter(&only_props);
    let found = ray_cast
        .cast_ray(ray, &settings)
        .first()
        .and_then(|(e, _)| owner(*e));
    let new = match found.and_then(|e| props.get(e).ok().map(|p| (e, p.id))) {
        Some((entity, id)) => {
            // World directions in the prop's parent space.
            let to_local = parents
                .get(entity)
                .ok()
                .and_then(|p| globals.get(p.parent()).ok())
                .map_or(Mat3::IDENTITY, |g| Mat3::from(g.affine().matrix3).inverse());
            let world = globals.get(entity).map_or(Vec3::ZERO, |g| g.translation());
            let eye = camera_transform.translation();
            let forward = camera_transform.forward();
            PropHover {
                id: Some(id),
                right: (to_local * camera_transform.right().as_vec3()).to_array(),
                up: (to_local * camera_transform.up().as_vec3()).to_array(),
                depth: (world - eye).dot(forward.as_vec3()).max(0.05),
            }
        }
        None => PropHover::default(),
    };
    if *hover != new {
        *hover = new;
    }
}

// ---------------------------------------------------------------------------
// Attaching, and the handles in the preview
// ---------------------------------------------------------------------------

/// Props sliding with the hand on them (see `PropGrips::slides`), filled by
/// the rig each frame: the prop's id, the avatar whose hand it is, and how
/// far the hand has taken it from its place, in the avatar's own space.
#[derive(Resource, Default)]
pub struct PropSlides(pub Vec<(u64, Entity, Vec3)>);

/// Props to attach to something else, keeping them where they are on
/// screen. Filled by the interface.
#[derive(Resource, Default)]
pub struct PropAttachRequest(pub Vec<(u64, AttachTarget)>);

/// Which prop the interface shows handles for, and whether it's picking
/// what to attach it to.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct PropGizmoRequest {
    pub selected: Option<u64>,
    pub attaching: bool,
}

/// Somewhere a prop can be attached, as a spot in the output preview.
#[derive(Clone, Debug, PartialEq)]
pub struct AttachSpot {
    pub target: AttachTarget,
    pub name: String,
    /// 0 to 1 across and down the output.
    pub at: [f32; 2],
}

/// Where the selected prop's handles are in the output preview. Positions
/// are 0 to 1 across and down the output.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct PropGizmo {
    pub id: Option<u64>,
    pub origin: [f32; 2],
    /// The arrow tips, for the three axes of the prop's position setting.
    pub tips: [[f32; 2]; 3],
    /// How far the prop moves in the preview when its position setting
    /// grows by one along each axis.
    pub per_unit: [[f32; 2]; 3],
    /// The circles to turn it around each axis.
    pub rings: [Vec<[f32; 2]>; 3],
    /// Whether each axis points toward the camera (+) or away (-).
    pub toward: [f32; 3],
    /// What it can be attached to (while picking).
    pub spots: Vec<AttachSpot>,
}

/// Body parts offered as spots in the preview.
const ATTACH_BONES: [&str; 11] = [
    "Head",
    "Chest",
    "Hips",
    "LeftHand",
    "RightHand",
    "LeftLowerArm",
    "RightLowerArm",
    "LeftUpperArm",
    "RightUpperArm",
    "LeftFoot",
    "RightFoot",
];

/// Turns a prop about one axis of its position setting.
pub fn rotate_prop(p: &mut PropSettings, axis: usize, radians: f32) {
    let around = [Vec3::X, Vec3::Y, Vec3::Z][axis.min(2)];
    let turned = Quat::from_axis_angle(around, radians) * prop_transform(p).rotation;
    p.rotation = euler_degrees(turned);
}

/// A rotation as the settings keep it: degrees about X, Y and Z.
fn euler_degrees(q: Quat) -> [f32; 3] {
    let (y, x, z) = q.to_euler(EulerRot::YXZ);
    [x.to_degrees(), y.to_degrees(), z.to_degrees()]
}

/// Where a prop's settings should put it under a new parent so it stays
/// where it is: position, rotation (degrees) and size.
fn placed_under(parent: &GlobalTransform, prop: &GlobalTransform) -> ([f32; 3], [f32; 3], f32) {
    let local = parent.affine().inverse() * prop.affine();
    let (scale, rotation, translation) = local.to_scale_rotation_translation();
    (
        translation.to_array(),
        euler_degrees(rotation),
        (scale.x.abs() * scale.y.abs() * scale.z.abs()).cbrt(),
    )
}

/// Attaches props to what the interface asked for, without moving them.
fn apply_attach(
    mut requests: ResMut<PropAttachRequest>,
    mut settings: ResMut<AppSettings>,
    bones: Res<AvatarBones>,
    props: Query<(Entity, &Prop)>,
    globals: Query<&GlobalTransform>,
) {
    if requests.0.is_empty() {
        return;
    }
    let entity_of = |id: u64| props.iter().find(|(_, p)| p.id == id).map(|(e, _)| e);
    for (id, target) in std::mem::take(&mut requests.0) {
        let parent = match &target {
            AttachTarget::Scene => Some(GlobalTransform::IDENTITY),
            AttachTarget::Bone(bone) => bones.by_name.get(bone).and_then(|e| globals.get(*e).ok()).copied(),
            AttachTarget::Prop(to) => {
                if !can_attach_to_prop(&settings.props, id, *to) {
                    continue;
                }
                entity_of(*to).and_then(|e| globals.get(e).ok()).copied()
            }
        };
        let here = entity_of(id).and_then(|e| globals.get(e).ok()).copied();
        let Some(prop) = settings.props.iter_mut().find(|p| p.id == id) else {
            continue;
        };
        // Stay put when both are on screen; otherwise keep the numbers.
        if let (Some(parent), Some(here)) = (parent, here) {
            let (position, rotation, scale) = placed_under(&parent, &here);
            if position.iter().chain(&rotation).all(|v| v.is_finite()) && scale.is_finite() {
                prop.position = position;
                prop.rotation = rotation;
                prop.scale = scale.clamp(crate::settings::PROP_SCALE.0, crate::settings::PROP_SCALE.1);
            }
        }
        prop.attach(&target);
    }
}

/// Works out where the selected prop's handles go in the preview.
#[allow(clippy::too_many_arguments)]
fn prop_gizmo(
    request: Res<PropGizmoRequest>,
    mut gizmo: ResMut<PropGizmo>,
    settings: Res<AppSettings>,
    bones: Res<AvatarBones>,
    cameras: Query<(&Camera, &GlobalTransform), MainOutputCamera>,
    props: Query<(Entity, &Prop, Option<&ChildOf>)>,
    globals: Query<&GlobalTransform>,
) {
    let new = (|| {
        let id = request.selected?;
        let (camera, view) = cameras.single().ok()?;
        let size = camera.logical_viewport_size()?;
        let (entity, _, parent) = props.iter().find(|(_, p, _)| p.id == id)?;
        let visible = settings.props.iter().any(|p| p.id == id && p.visible);
        if !visible {
            return None;
        }
        let project = |p: Vec3| -> Option<[f32; 2]> {
            let at = camera.world_to_viewport(view, p).ok()? / size;
            Some([at.x, at.y])
        };
        let center = globals.get(entity).ok()?.translation();
        let origin = project(center)?;
        // The axes of the position setting: the parent's own.
        let basis = parent
            .and_then(|p| globals.get(p.parent()).ok())
            .map_or(Mat3::IDENTITY, |g| Mat3::from(g.affine().matrix3));
        // Handles a steady size on screen, whatever the distance.
        let up = project(center + view.up().as_vec3())?;
        let per_meter = (up[1] - origin[1]).abs().max(1e-4);
        let length = 0.16 / per_meter;
        let eye = (view.translation() - center).normalize_or_zero();
        let mut out = PropGizmo {
            id: Some(id),
            origin,
            ..default()
        };
        for i in 0..3 {
            let column = basis.col(i);
            let axis = column.normalize_or_zero();
            let tip = project(center + axis * length)?;
            out.tips[i] = tip;
            let per = column.length() / length;
            out.per_unit[i] = [(tip[0] - origin[0]) * per, (tip[1] - origin[1]) * per];
            out.toward[i] = axis.dot(eye);
            let (a, b) = axis.any_orthonormal_pair();
            out.rings[i] = (0..=48)
                .filter_map(|k| {
                    let t = k as f32 / 48.0 * std::f32::consts::TAU;
                    project(center + (a * t.cos() + b * t.sin()) * length * 0.78)
                })
                .collect();
        }
        // Kept in view: with the prop at or past the edge of the picture,
        // its handles stay just inside it (and still move the prop).
        let reach = [0.19 * size.y / size.x.max(1.0), 0.19];
        let kept = [origin[0].clamp(reach[0], 1.0 - reach[0]), origin[1].clamp(reach[1], 1.0 - reach[1])];
        let shift = [kept[0] - origin[0], kept[1] - origin[1]];
        if shift != [0.0, 0.0] {
            let moved = |p: &mut [f32; 2]| *p = [p[0] + shift[0], p[1] + shift[1]];
            moved(&mut out.origin);
            out.tips.iter_mut().for_each(moved);
            out.rings.iter_mut().flatten().for_each(moved);
        }
        if request.attaching {
            for bone in ATTACH_BONES {
                if let Some(at) = bones.by_name.get(bone).and_then(|e| globals.get(*e).ok()).and_then(|g| project(g.translation())) {
                    out.spots.push(AttachSpot {
                        target: AttachTarget::Bone(bone.to_owned()),
                        name: bone.to_owned(),
                        at,
                    });
                }
            }
            for p in settings.props.iter().filter(|p| p.visible && can_attach_to_prop(&settings.props, id, p.id)) {
                let at = props
                    .iter()
                    .find(|(_, other, _)| other.id == p.id)
                    .and_then(|(e, ..)| globals.get(e).ok())
                    .and_then(|g| project(g.translation()));
                if let Some(at) = at {
                    out.spots.push(AttachSpot {
                        target: AttachTarget::Prop(p.id),
                        name: p.name.clone(),
                        at,
                    });
                }
            }
        }
        Some(out)
    })()
    .unwrap_or_default();
    if *gizmo != new {
        *gizmo = new;
    }
}

/// A glTF prop whose file is still loading.
#[derive(Component)]
struct PendingGltf(Handle<Gltf>);

fn is_vrm(file: &str) -> bool {
    file.to_lowercase().ends_with(".vrm")
}

pub(crate) fn prop_transform(p: &PropSettings) -> Transform {
    let [x, y, z] = p.rotation;
    Transform {
        translation: Vec3::from_array(p.position),
        rotation: Quat::from_euler(
            EulerRot::YXZ,
            y.to_radians(),
            x.to_radians(),
            z.to_radians(),
        ),
        scale: Vec3::splat(p.scale.max(crate::settings::PROP_SCALE.0)),
    }
}

fn spawn_prop(commands: &mut Commands, asset_server: &AssetServer, p: &PropSettings) -> Entity {
    let mut entity = commands.spawn((
        Prop {
            id: p.id,
            file: p.file.clone(),
        },
        Name::new(format!("Prop: {}", p.name)),
        prop_transform(p),
        Visibility::Hidden,
    ));
    if is_vrm(&p.file) {
        let handle = asset_server.load(p.file.clone());
        entity.insert((PropSource(handle.clone().untyped()), VrmInstance(handle)));
    } else {
        // Load as Bevy's own glTF type, so Bevy's loader is used.
        let handle = asset_server.load::<Gltf>(p.file.clone());
        entity.insert((PropSource(handle.clone().untyped()), PendingGltf(handle)));
    }
    entity.id()
}

/// Keeps prop entities in line with the settings.
#[allow(clippy::too_many_arguments)]
fn sync_props(
    mut commands: Commands,
    settings: Res<AppSettings>,
    bones: Res<AvatarBones>,
    asset_server: Res<AssetServer>,
    mut loading: ResMut<SceneLoading>,
    mut started: Local<bool>,
    mut avatar_was: Local<String>,
    mut props: Query<(
        Entity,
        &Prop,
        &mut Transform,
        &mut Visibility,
        Option<&ChildOf>,
    )>,
) {
    let wanted: HashMap<u64, &PropSettings> = settings.props.iter().map(|p| (p.id, p)).collect();
    let mut existing: HashMap<u64, Entity> = HashMap::new();
    // Props that other props can sit on.
    let by_id: HashMap<u64, Entity> = props
        .iter()
        .filter(|(_, prop, ..)| wanted.get(&prop.id).is_some_and(|p| p.file == prop.file))
        .map(|(entity, prop, ..)| (prop.id, entity))
        .collect();

    for (entity, prop, mut transform, mut visibility, parent) in &mut props {
        let Some(p) = wanted.get(&prop.id) else {
            commands.entity(entity).despawn();
            continue;
        };
        if p.file != prop.file {
            // Different file: replace the entity.
            commands.entity(entity).despawn();
            continue;
        }
        existing.insert(prop.id, entity);

        let placed = prop_transform(p);
        if *transform != placed {
            *transform = placed;
        }

        // Parent: none for static props, the chosen bone or prop for
        // attached ones.
        let target_parent = match p.mode {
            PropMode::Static => None,
            PropMode::Attached => bones.by_name.get(&p.bone).copied(),
            PropMode::OnProp => by_id
                .get(&p.on_prop)
                .copied()
                .filter(|_| can_attach_to_prop(&settings.props, p.id, p.on_prop)),
        };
        let current_parent = parent.map(ChildOf::parent);
        if current_parent != target_parent {
            match target_parent {
                Some(bone) => {
                    commands.entity(entity).insert(ChildOf(bone));
                }
                None => {
                    commands.entity(entity).remove::<ChildOf>();
                }
            }
        }

        // Hide attached props until what they're on exists, and all of
        // them while a whole scene is coming in.
        let show = p.visible && (p.mode == PropMode::Static || target_parent.is_some()) && !loading.holding();
        let vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != vis {
            *visibility = vis;
        }
    }

    let mut spawned = 0;
    for p in &settings.props {
        if !existing.contains_key(&p.id) && !p.file.is_empty() {
            spawn_prop(&mut commands, &asset_server, p);
            spawned += usize::from(p.visible);
        }
    }
    // A whole scene coming in: at start, with another avatar, or several
    // props at once (a scene loaded).
    let new_avatar = *avatar_was != settings.avatar.file;
    if new_avatar {
        avatar_was.clone_from(&settings.avatar.file);
    }
    if spawned > 0 && (!*started || new_avatar || spawned > 1) {
        loading.start();
    }
    *started = true;
}

/// Counts the props still loading and lets the scene be seen once they've
/// all loaded (or after `HOLD_AT_MOST`). Keeps the avatar out of sight
/// meanwhile.
#[allow(clippy::type_complexity)]
fn watch_loading(
    settings: Res<AppSettings>,
    asset_server: Res<AssetServer>,
    mut loading: ResMut<SceneLoading>,
    props: Query<(&Prop, Option<&PropSource>, Has<PendingGltf>, Has<crate::magnet::PropBox>)>,
    mut avatars: Query<&mut Visibility, (With<crate::avatar::Avatar>, Without<Prop>)>,
) {
    let wanted: Vec<&PropSettings> = settings.props.iter().filter(|p| p.visible && !p.file.is_empty()).collect();
    // Ready: its scene made from the file (a glTF's textures are read with
    // it) and its meshes in the world. A file that failed to load counts as
    // done.
    let ready = |p: &PropSettings| {
        props.iter().any(|(prop, source, pending, measured)| {
            let failed = source.is_some_and(|s| asset_server.load_state(s.0.id()).is_failed());
            prop.id == p.id && (failed || (!pending && measured))
        })
    };
    let waiting = wanted.iter().filter(|p| !ready(p)).count();
    // While holding, say every few seconds what's still loading and how far
    // it got (to find what makes a scene slow).
    if let Some(since) = loading.since {
        let secs = since.elapsed().as_secs_f32();
        let step = (secs / 5.0) as u32;
        if step > loading.told {
            loading.told = step;
            for p in wanted.iter().filter(|p| !ready(p)) {
                let at = props.iter().find(|(prop, ..)| prop.id == p.id);
                let how = match at {
                    None => "not started".to_owned(),
                    Some((_, source, pending, measured)) => format!(
                        "file {:?}, scene {}, meshes {}",
                        source.map(|s| asset_server.load_state(s.0.id())),
                        if pending { "waiting" } else { "made" },
                        if measured { "in place" } else { "not yet" }
                    ),
                };
                info!("Still loading after {secs:.0} s: \"{}\" ({how})", p.name);
            }
        }
    }
    if (loading.waiting, loading.total) != (waiting, wanted.len()) {
        loading.waiting = waiting;
        loading.total = wanted.len();
    }
    if let Some(since) = loading.since {
        let waited = since.elapsed().as_secs_f32();
        if waiting == 0 || waited > HOLD_AT_MOST {
            if waiting == 0 {
                info!("Scene loaded in {waited:.1} s ({} props)", wanted.len());
            } else {
                warn!("Showing the scene after {waited:.0} s with {waiting} props still loading");
            }
            loading.since = None;
            loading.told = 0;
        }
    }
    let vis = if loading.holding() { Visibility::Hidden } else { Visibility::Inherited };
    for mut v in &mut avatars {
        if *v != vis {
            *v = vis;
        }
    }
}

/// Moves props that slide with a hand from their place by as much as the
/// hand has gone (the settings keep their place: this is only shown).
fn slide_props(
    settings: Res<AppSettings>,
    slides: Res<PropSlides>,
    avatars: Query<(&crate::avatar::Avatar, &GlobalTransform)>,
    places: Query<&GlobalTransform>,
    mut props: Query<(&Prop, &mut Transform, Option<&ChildOf>)>,
) {
    if slides.0.is_empty() {
        return;
    }
    for (prop, mut transform, parent) in &mut props {
        let Some((_, avatar, by)) = slides.0.iter().find(|(id, ..)| *id == prop.id) else {
            continue;
        };
        let (Some(p), Ok((avatar, avatar_place))) = (settings.props.iter().find(|p| p.id == prop.id), avatars.get(*avatar)) else {
            continue;
        };
        // In the scene, level (a hand a little higher or lower doesn't
        // lift it or push it into the desk), then as what it's on sees it.
        let mut in_scene = avatar_place.affine().transform_vector3(avatar.facing.inverse() * *by);
        in_scene.y = 0.0;
        let local = match parent.and_then(|p| places.get(p.parent()).ok()) {
            Some(on) => on.affine().inverse().transform_vector3(in_scene),
            None => in_scene,
        };
        let placed = prop_transform(p).translation + local;
        if transform.translation.distance_squared(placed) > 1e-10 {
            transform.translation = placed;
        }
    }
}

/// Adds the scene once a glTF prop has loaded.
fn finish_gltf_props(
    mut commands: Commands,
    pending: Query<(Entity, &PendingGltf)>,
    gltfs: Res<Assets<Gltf>>,
    asset_server: Res<AssetServer>,
) {
    for (entity, PendingGltf(handle)) in &pending {
        if let Some(gltf) = gltfs.get(handle) {
            let scene = gltf
                .default_scene
                .clone()
                .or_else(|| gltf.scenes.first().cloned());
            let mut e = commands.entity(entity);
            e.remove::<PendingGltf>();
            match scene {
                Some(scene) => {
                    e.insert(SceneRoot(scene));
                }
                None => warn!("Prop file has no scene to show"),
            }
        } else if asset_server.load_state(handle).is_failed() {
            warn!("Could not load a prop file; check that it is a valid .glb or .gltf");
            commands.entity(entity).remove::<PendingGltf>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_is_held_until_its_props_have_loaded() {
        let mut l = SceneLoading::default();
        assert!(!l.holding());
        l.start();
        let since = l.since;
        l.start();
        assert!(l.holding() && l.since == since, "starting again keeps the first time");
    }

    #[test]
    fn turning_a_prop_goes_around_the_axis_asked_for() {
        let mut p = PropSettings {
            rotation: [0.0; 3],
            ..Default::default()
        };
        rotate_prop(&mut p, 1, 30f32.to_radians());
        assert!((p.rotation[1] - 30.0).abs() < 1e-3, "{:?}", p.rotation);
        rotate_prop(&mut p, 1, 30f32.to_radians());
        assert!((p.rotation[1] - 60.0).abs() < 1e-3, "{:?}", p.rotation);
        // About X after turning: still the parent's X, not the prop's own.
        let before = prop_transform(&p).rotation;
        rotate_prop(&mut p, 0, 0.5);
        let want = Quat::from_axis_angle(Vec3::X, 0.5) * before;
        assert!(prop_transform(&p).rotation.angle_between(want) < 1e-4);
    }

    #[test]
    fn a_prop_stays_put_under_a_new_parent() {
        let parent = GlobalTransform::from(
            Transform::from_xyz(0.3, 1.2, -0.4)
                .with_rotation(Quat::from_euler(EulerRot::YXZ, 0.7, -0.2, 0.4))
                .with_scale(Vec3::splat(0.5)),
        );
        let prop = GlobalTransform::from(
            Transform::from_xyz(-0.1, 0.9, 0.2)
                .with_rotation(Quat::from_rotation_y(1.1))
                .with_scale(Vec3::splat(0.8)),
        );
        let (position, rotation, scale) = placed_under(&parent, &prop);
        let local = prop_transform(&PropSettings {
            position,
            rotation,
            scale,
            ..Default::default()
        });
        let back = parent.mul_transform(local);
        assert!(back.translation().distance(prop.translation()) < 1e-4);
        assert!(back.rotation().angle_between(prop.rotation()) < 1e-3);
        assert!((back.scale().x - 0.8).abs() < 1e-4);
        assert!((scale - 1.6).abs() < 1e-4);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid(slide_props);
        crate::system_check::assert_valid((apply_attach, sync_props, finish_gltf_props, watch_loading, hover_prop, prop_gizmo));
    }
}
