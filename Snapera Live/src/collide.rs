//! Collision, the second try (0.46). What's worn on the avatar (headphones,
//! a hat) and the avatar's own head, hair and chest don't go into props as
//! it leans and turns its head; arms swing their elbows around props, and
//! a hand the camera moves is kept out of them.
//!
//! The first try (0.31, taken out in 0.32) checked against triangles,
//! which answer in jumps, so stops shook; and it measured every frame. Now
//! each prop is measured once, away from the frame, into a distance map: a
//! grid giving, anywhere around the prop, how far its surface is (less than
//! nothing inside it). Read between the grid's points, that changes
//! smoothly, so a stop found on it stays put.

use std::collections::HashMap;

use bevy::math::Affine3A;
use std::sync::{Arc, Mutex};

use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy_vrm::BoneName;

use crate::grip;
use crate::handrig::Side;
use crate::magnet::PropBox;
use crate::persist::AppSettings;
use crate::props::Prop;
use crate::rig::HumanBone;
use crate::settings::{PropMode, PropSettings};

// ---- Distance maps ----

/// About how many grid steps across a prop's longest side.
const STEPS: f32 = 56.0;
/// The most grid points a map may have.
const MOST_POINTS: usize = 400_000;
/// Grid steps of room around the prop.
const PAD: i32 = 3;

/// How far from a prop's surface each point of a grid around it is, in the
/// prop's own space and units: less than nothing inside it.
pub(crate) struct Sdf {
    origin: Vec3,
    cell: f32,
    dims: IVec3,
    values: Vec<f32>,
}

impl Sdf {
    /// Measures triangles (in the prop's own space). `None` for nothing to
    /// measure.
    pub(crate) fn build(triangles: &[[Vec3; 3]]) -> Option<Self> {
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for t in triangles {
            for v in t {
                low = low.min(*v);
                high = high.max(*v);
            }
        }
        let size = high - low;
        if !size.is_finite() || size.max_element() <= 0.0 {
            return None;
        }
        let mut cell = size.max_element() / STEPS;
        let dims_for = |cell: f32| (size / cell).ceil().as_ivec3() + 2 * PAD + 1;
        while {
            let d = dims_for(cell);
            (d.x as usize) * (d.y as usize) * (d.z as usize) > MOST_POINTS
        } {
            cell *= 1.15;
        }
        let dims = dims_for(cell);
        let origin = low - Vec3::splat(PAD as f32 * cell);
        let count = (dims.x * dims.y * dims.z) as usize;
        let mut values = vec![f32::INFINITY; count];
        let index = |p: IVec3| (p.x + dims.x * (p.y + dims.y * p.z)) as usize;
        let at = |p: IVec3| origin + p.as_vec3() * cell;

        // Near the surface: the true distance to the nearest triangle.
        for t in triangles {
            let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            let a = (((lo - origin) / cell).floor().as_ivec3() - 2).max(IVec3::ZERO);
            let b = (((hi - origin) / cell).ceil().as_ivec3() + 2).min(dims - 1);
            for z in a.z..=b.z {
                for y in a.y..=b.y {
                    for x in a.x..=b.x {
                        let p = IVec3::new(x, y, z);
                        let here = at(p);
                        let d = grip::nearest_on_triangle(here, *t).distance(here);
                        let v = &mut values[index(p)];
                        if d < *v {
                            *v = d;
                        }
                    }
                }
            }
        }
        // Further out: carried on from the neighbours, there and back.
        let steps: Vec<(IVec3, f32)> = (-1..=1)
            .flat_map(|z| (-1..=1).flat_map(move |y| (-1..=1).map(move |x| IVec3::new(x, y, z))))
            .filter(|d| *d != IVec3::ZERO)
            .map(|d| (d, d.as_vec3().length() * cell))
            .collect();
        let (forward, back): (Vec<_>, Vec<_>) =
            steps.iter().partition(|(d, _)| (d.z, d.y, d.x) < (0, 0, 0));
        for (order, from) in [(true, &forward), (false, &back), (true, &forward), (false, &back)] {
            let mut sweep = |x: i32, y: i32, z: i32| {
                let p = IVec3::new(x, y, z);
                let mut best = values[index(p)];
                for (d, len) in from.iter() {
                    let q = p + *d;
                    if q.cmpge(IVec3::ZERO).all() && q.cmplt(dims).all() {
                        best = best.min(values[index(q)] + len);
                    }
                }
                values[index(p)] = best;
            };
            if order {
                for z in 0..dims.z {
                    for y in 0..dims.y {
                        for x in 0..dims.x {
                            sweep(x, y, z);
                        }
                    }
                }
            } else {
                for z in (0..dims.z).rev() {
                    for y in (0..dims.y).rev() {
                        for x in (0..dims.x).rev() {
                            sweep(x, y, z);
                        }
                    }
                }
            }
        }
        // Inside: what can't be reached from the edge of the grid without
        // passing the surface. (A model that isn't closed is all outside,
        // a shell: still kept out of by its surface.)
        let wall = cell * 0.9;
        let mut outside = vec![false; count];
        let mut todo = Vec::new();
        for z in 0..dims.z {
            for y in 0..dims.y {
                for x in 0..dims.x {
                    let edge = x == 0 || y == 0 || z == 0 || x == dims.x - 1 || y == dims.y - 1 || z == dims.z - 1;
                    let p = IVec3::new(x, y, z);
                    if edge && values[index(p)] > wall {
                        outside[index(p)] = true;
                        todo.push(p);
                    }
                }
            }
        }
        while let Some(p) = todo.pop() {
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                let q = p + d;
                if q.cmpge(IVec3::ZERO).all() && q.cmplt(dims).all() {
                    let i = index(q);
                    if !outside[i] && values[i] > wall {
                        outside[i] = true;
                        todo.push(q);
                    }
                }
            }
        }
        for (i, v) in values.iter_mut().enumerate() {
            if !outside[i] && *v > wall {
                *v = -*v;
            }
        }
        Some(Self { origin, cell, dims, values })
    }

    /// How far `p` (in the prop's space) is from the surface: read between
    /// the grid points, so it changes smoothly. Beyond the grid, the
    /// distance to its edge is added.
    pub(crate) fn distance(&self, p: Vec3) -> f32 {
        let g = (p - self.origin) / self.cell;
        let top = (self.dims - 1).as_vec3();
        let inside = g.clamp(Vec3::ZERO, top);
        let beyond = (g - inside).length() * self.cell;
        let base = inside.floor().min(top - 1.0).max(Vec3::ZERO);
        let f = inside - base;
        let b = base.as_ivec3();
        let v = |x: i32, y: i32, z: i32| {
            let q = (b + IVec3::new(x, y, z)).min(self.dims - 1);
            self.values[(q.x + self.dims.x * (q.y + self.dims.y * q.z)) as usize]
        };
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let x00 = lerp(v(0, 0, 0), v(1, 0, 0), f.x);
        let x10 = lerp(v(0, 1, 0), v(1, 1, 0), f.x);
        let x01 = lerp(v(0, 0, 1), v(1, 0, 1), f.x);
        let x11 = lerp(v(0, 1, 1), v(1, 1, 1), f.x);
        lerp(lerp(x00, x10, f.y), lerp(x01, x11, f.y), f.z) + beyond
    }

    /// Which way is out (away from the surface), at `p`.
    pub(crate) fn outward(&self, p: Vec3) -> Vec3 {
        let h = self.cell * 0.5;
        let d = |o: Vec3| self.distance(p + o) - self.distance(p - o);
        Vec3::new(d(Vec3::X * h), d(Vec3::Y * h), d(Vec3::Z * h)).normalize_or_zero()
    }

    /// The middle of the grid and how far its corners are from it.
    fn reach(&self) -> (Vec3, f32) {
        let half = (self.dims - 1).as_vec3() * self.cell * 0.5;
        (self.origin + half, half.length())
    }
}

/// A prop's distance map, once measured, and from how many meshes.
#[derive(Component)]
pub(crate) struct PropSdf {
    sdf: Arc<Sdf>,
    meshes: usize,
}

/// A prop being measured on its own thread.
#[derive(Component)]
struct Measuring(Arc<Mutex<Option<Option<Sdf>>>>, usize);

/// A prop's own triangles, in its own space.
fn prop_triangles(
    prop: Entity,
    place: &GlobalTransform,
    children: &Query<&Children>,
    is_prop: &dyn Fn(Entity) -> bool,
    meshes_of: &Query<(&Mesh3d, &GlobalTransform)>,
    meshes: &Assets<Mesh>,
) -> Vec<[Vec3; 3]> {
    let to_prop = place.affine().inverse();
    let mut out = Vec::new();
    for entity in grip::parts(prop, children, is_prop) {
        let Ok((mesh, mesh_place)) = meshes_of.get(entity) else { continue };
        let Some(mesh) = meshes.get(&mesh.0) else { continue };
        let Some(VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            continue;
        };
        let to = to_prop * mesh_place.affine();
        let at = |i: usize| positions.get(i).map(|p| to.transform_point3(Vec3::from_array(*p)));
        let mut add = |i: [usize; 3]| {
            if let (Some(a), Some(b), Some(c)) = (at(i[0]), at(i[1]), at(i[2])) {
                out.push([a, b, c]);
            }
        };
        match mesh.indices() {
            Some(Indices::U16(i)) => i.chunks_exact(3).for_each(|t| add([t[0] as usize, t[1] as usize, t[2] as usize])),
            Some(Indices::U32(i)) => i.chunks_exact(3).for_each(|t| add([t[0] as usize, t[1] as usize, t[2] as usize])),
            None => (0..positions.len() / 3).for_each(|t| add([t * 3, t * 3 + 1, t * 3 + 2])),
        }
    }
    out
}

/// Measures props into distance maps as their meshes arrive, each on a
/// thread of its own, so a detailed one doesn't hold up the frame.
#[allow(clippy::type_complexity)]
fn measure_props(
    mut commands: Commands,
    props: Query<(Entity, &GlobalTransform, &PropBox, Option<&PropSdf>, Option<&Measuring>), With<Prop>>,
    is_prop: Query<(), With<Prop>>,
    children: Query<&Children>,
    meshes_of: Query<(&Mesh3d, &GlobalTransform)>,
    meshes: Res<Assets<Mesh>>,
) {
    for (entity, place, shape, done, measuring) in &props {
        if let Some(Measuring(slot, count)) = measuring {
            let Ok(mut slot) = slot.try_lock() else { continue };
            if let Some(sdf) = slot.take() {
                let mut e = commands.entity(entity);
                e.remove::<Measuring>();
                if let Some(sdf) = sdf {
                    e.insert(PropSdf { sdf: Arc::new(sdf), meshes: *count });
                }
            }
            continue;
        }
        if done.is_some_and(|d| d.meshes == shape.meshes()) {
            continue;
        }
        let triangles = prop_triangles(entity, place, &children, &|e| is_prop.contains(e), &meshes_of, &meshes);
        let slot = Arc::new(Mutex::new(None));
        let fill = slot.clone();
        let started = std::thread::Builder::new()
            .name("prop-shape".into())
            .spawn(move || {
                let sdf = Sdf::build(&triangles);
                if let Ok(mut fill) = fill.lock() {
                    *fill = Some(sdf);
                }
            })
            .is_ok();
        if started {
            commands.entity(entity).insert(Measuring(slot, shape.meshes()));
        }
    }
}

// ---- The props things are kept out of ----

/// A prop in the scene, as collision has it.
pub(crate) struct Solid {
    pub id: u64,
    to_local: Affine3A,
    /// Its size in the scene (its distances are in its own units).
    scale: f32,
    /// Where it is, and how far it reaches from there (in the scene).
    center: Vec3,
    radius: f32,
    sdf: Arc<Sdf>,
}

impl Solid {
    /// How far a point in the scene is from it (less than nothing inside).
    pub(crate) fn distance(&self, p: Vec3) -> f32 {
        let far = p.distance(self.center) - self.radius;
        if far > 0.05 {
            return far;
        }
        self.sdf.distance(self.to_local.transform_point3(p)) * self.scale
    }

    /// Which way is out of it, at a point in the scene.
    pub(crate) fn outward(&self, p: Vec3) -> Vec3 {
        let local = self.sdf.outward(self.to_local.transform_point3(p));
        self.to_local.inverse().transform_vector3(local).normalize_or_zero()
    }
}

/// The props in the scene that things are kept out of: shown, measured, and
/// not worn by the avatar (nor sitting on something it wears).
#[derive(Resource, Default)]
pub(crate) struct Solids(pub Vec<Solid>);

/// Whether a prop goes along with the avatar: worn, or on something worn.
pub(crate) fn worn(props: &[PropSettings], id: u64) -> bool {
    let mut at = id;
    for _ in 0..16 {
        let Some(p) = props.iter().find(|p| p.id == at) else { return false };
        match p.mode {
            PropMode::Attached => return true,
            PropMode::Static => return false,
            PropMode::OnProp => at = p.on_prop,
        }
    }
    false
}

fn gather_solids(
    settings: Res<AppSettings>,
    mut solids: ResMut<Solids>,
    props: Query<(&Prop, &GlobalTransform, &InheritedVisibility, &PropSdf)>,
) {
    solids.0.clear();
    for (prop, place, shown, map) in &props {
        let id = prop.id();
        if !shown.get() || worn(&settings.props, id) {
            continue;
        }
        let (middle, reach) = map.sdf.reach();
        let scale = place.scale().max_element();
        solids.0.push(Solid {
            id,
            to_local: place.affine().inverse(),
            scale,
            center: place.transform_point(middle),
            radius: reach * scale,
            sdf: map.sdf.clone(),
        });
    }
}

// ---- The avatar's body and what it wears ----

/// The bones whose points are kept out of props as the body leans and the
/// head turns: the body above the hips, and the head.
pub(crate) const TORSO: [BoneName; 5] =
    [BoneName::Spine, BoneName::Chest, BoneName::UpperChest, BoneName::Neck, BoneName::Head];

/// Points on the avatar's body and on what it wears, by bone, as they are
/// at rest in the avatar's own space (turned by its facing).
#[derive(Resource, Default)]
pub(crate) struct BodyPoints {
    pub root: Option<Entity>,
    pub points: Vec<(BoneName, Vec3)>,
    /// How many of them (the first ones) are the avatar's own; the rest are
    /// on what it wears.
    pub own: usize,
    /// What they were measured from (to measure again on a change).
    made_from: u64,
}

/// The avatar's own body (its torso and head, at rest in its facing space)
/// as a distance map, so its arms can be kept out of it. Measured on a
/// thread of its own when the avatar loads.
#[derive(Resource, Default)]
pub(crate) struct BodyShape {
    pub sdf: Option<Arc<Sdf>>,
    measuring: Option<Arc<Mutex<Option<Option<Sdf>>>>>,
}

/// The most points kept of the body, and of each thing worn.
const BODY_POINTS: usize = 900;
const WORN_POINTS: usize = 400;

/// Thins points out to about `most`, evenly over the space they cover.
pub(crate) fn thin(points: Vec<(BoneName, Vec3)>, most: usize) -> Vec<(BoneName, Vec3)> {
    if points.len() <= most {
        return points;
    }
    let (mut low, mut high) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for (_, p) in &points {
        low = low.min(*p);
        high = high.max(*p);
    }
    // Grids finer and finer until about enough cells have a point.
    let mut steps = 4.0_f32;
    let mut kept = Vec::new();
    while steps < 400.0 {
        let cell = (high - low).max_element().max(1e-6) / steps;
        let mut seen = std::collections::HashSet::new();
        let next: Vec<_> = points
            .iter()
            .filter(|(_, p)| seen.insert(((*p - low) / cell).floor().as_ivec3()))
            .copied()
            .collect();
        if next.len() > most {
            break;
        }
        kept = next;
        steps *= 1.3;
    }
    kept
}

/// Points over a triangle, no further apart than about `spacing`.
fn over_triangle([a, b, c]: [Vec3; 3], spacing: f32) -> Vec<Vec3> {
    let n = ((a.distance(b).max(b.distance(c)).max(c.distance(a)) / spacing).ceil() as usize).clamp(1, 40);
    let mut out = Vec::new();
    for i in 0..=n {
        for j in 0..=n - i {
            let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
            out.push(a + (b - a) * u + (c - a) * v);
        }
    }
    out
}

/// The nearest humanoid bone at or above an entity.
fn bone_of(mut e: Entity, bones: &Query<&HumanBone>, parents: &Query<&ChildOf>) -> Option<(Entity, BoneName)> {
    for _ in 0..64 {
        if let Ok(b) = bones.get(e) {
            return Some((b.root, b.name));
        }
        e = parents.get(e).ok()?.parent();
    }
    None
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn measure_body(
    settings: Res<AppSettings>,
    mut body: ResMut<BodyPoints>,
    avatars: Query<(Entity, &crate::avatar::Avatar)>,
    skinned: Query<(&Mesh3d, &SkinnedMesh)>,
    bones: Query<&HumanBone>,
    parents: Query<&ChildOf>,
    props: Query<(Entity, &Prop, &GlobalTransform, &Transform, Option<&PropBox>)>,
    is_prop: Query<(), With<Prop>>,
    children: Query<&Children>,
    meshes_of: Query<(&Mesh3d, &GlobalTransform)>,
    meshes: Res<Assets<Mesh>>,
    bindposes: Res<Assets<SkinnedMeshInverseBindposes>>,
    mut avatar_points: Local<(Option<Entity>, usize, Vec<(BoneName, Vec3)>)>,
    mut shape: ResMut<BodyShape>,
) {
    let Some((root, avatar)) = avatars.iter().next() else {
        if body.root.is_some() {
            *body = BodyPoints::default();
            *shape = BodyShape::default();
        }
        return;
    };
    // The body's shape, once its thread has measured it.
    if let Some(slot) = shape.measuring.clone()
        && let Ok(mut slot) = slot.try_lock()
        && let Some(sdf) = slot.take()
    {
        shape.sdf = sdf.map(Arc::new);
        shape.measuring = None;
    }
    let rest = |name: BoneName| bones.iter().find(|b| b.root == root && b.name == name);

    // The avatar's own body: its vertices that go mostly with the torso and
    // head bones, at rest. (Measured again as more meshes arrive.)
    let skins: Vec<_> = skinned
        .iter()
        .filter(|(_, s)| s.joints.first().and_then(|j| bone_of(*j, &bones, &parents)).is_some_and(|(r, _)| r == root))
        .collect();
    let loaded = skins.iter().filter(|(m, s)| meshes.contains(&m.0) && bindposes.contains(&s.inverse_bindposes)).count();
    if avatar_points.0 != Some(root) || avatar_points.1 != loaded {
        let mut points = Vec::new();
        let mut triangles: Vec<[Vec3; 3]> = Vec::new();
        for (mesh, skin) in &skins {
            let (Some(mesh), Some(binds)) = (meshes.get(&mesh.0), bindposes.get(&skin.inverse_bindposes)) else {
                continue;
            };
            let (
                Some(VertexAttributeValues::Float32x3(positions)),
                Some(VertexAttributeValues::Uint16x4(joints)),
                Some(VertexAttributeValues::Float32x4(weights)),
            ) = (
                mesh.attribute(Mesh::ATTRIBUTE_POSITION),
                mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX),
                mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT),
            )
            else {
                continue;
            };
            // Each joint: the humanoid bone it goes with. At rest every
            // joint puts the mesh where its bind does, so one humanoid
            // joint's rest place and bind tell where the whole mesh is.
            let per_joint: Vec<Option<BoneName>> =
                skin.joints.iter().map(|j| bone_of(*j, &bones, &parents).map(|(_, n)| n)).collect();
            let Some(to_root) = skin.joints.iter().enumerate().find_map(|(i, j)| {
                let bone = bones.get(*j).ok()?;
                Some(bone.rest_matrix * binds.get(i).copied()?)
            }) else {
                continue;
            };
            for (k, p) in positions.iter().enumerate() {
                let (Some(j), Some(w)) = (joints.get(k), weights.get(k)) else { continue };
                let most = (0..4).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap_or(0);
                let Some(Some(name)) = per_joint.get(j[most] as usize) else { continue };
                if !TORSO.contains(name) {
                    continue;
                }
                points.push((*name, avatar.facing * to_root.transform_point3(Vec3::from_array(*p))));
            }
            // Its triangles too, for the body's shape.
            let of_body = |k: usize| {
                let (j, w) = (joints.get(k)?, weights.get(k)?);
                let most = (0..4).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap_or(0);
                let name = per_joint.get(j[most] as usize)?.as_ref()?;
                TORSO.contains(name).then(|| avatar.facing * to_root.transform_point3(Vec3::from_array(positions[k])))
            };
            let mut add = |t: [usize; 3]| {
                if t.iter().all(|k| *k < positions.len())
                    && let (Some(a), Some(b), Some(c)) = (of_body(t[0]), of_body(t[1]), of_body(t[2]))
                {
                    triangles.push([a, b, c]);
                }
            };
            match mesh.indices() {
                Some(Indices::U16(i)) => i.chunks_exact(3).for_each(|t| add([t[0] as usize, t[1] as usize, t[2] as usize])),
                Some(Indices::U32(i)) => i.chunks_exact(3).for_each(|t| add([t[0] as usize, t[1] as usize, t[2] as usize])),
                None => (0..positions.len() / 3).for_each(|t| add([t * 3, t * 3 + 1, t * 3 + 2])),
            }
        }
        *avatar_points = (Some(root), loaded, thin(points, BODY_POINTS));
        shape.sdf = None;
        let slot = Arc::new(Mutex::new(None));
        let fill = slot.clone();
        let started = std::thread::Builder::new().name("body-shape".into()).spawn(move || {
            let sdf = Sdf::build(&triangles);
            if let Ok(mut fill) = fill.lock() {
                *fill = Some(sdf);
            }
        });
        shape.measuring = started.is_ok().then_some(slot);
    }

    // What it wears on those bones.
    let mut key = avatar_points.2.len() as u64 ^ root.to_bits();
    let mut worn_points = Vec::new();
    for p in &settings.props {
        if p.mode != PropMode::Attached || !p.visible {
            continue;
        }
        let Some(name) = TORSO.iter().copied().find(|b| crate::rig::bone_name(*b) == p.bone) else { continue };
        let Some(bone) = rest(name) else { continue };
        let Some((entity, _, place, local, Some(shape))) = props.iter().find(|(_, prop, ..)| prop.id() == p.id) else {
            continue;
        };
        let local = local.compute_affine();
        key = key.wrapping_mul(31).wrapping_add(p.id ^ (shape.meshes() as u64) << 20);
        for v in local.translation.to_array().into_iter().chain(local.matrix3.to_cols_array()) {
            key = key.wrapping_mul(31).wrapping_add(u64::from(v.to_bits()));
        }
        if body.made_from == key && body.root == Some(root) {
            continue;
        }
        let triangles = prop_triangles(entity, place, &children, &|e| is_prop.contains(e), &meshes_of, &meshes);
        let size = triangles
            .iter()
            .flatten()
            .fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        let spacing = (size.1 - size.0).max_element().max(1e-6) / 24.0;
        let to_rest = Affine3A::from_mat4(bone.rest_matrix) * local;
        let points: Vec<_> = triangles
            .iter()
            .flat_map(|t| over_triangle(*t, spacing))
            .map(|v| (name, avatar.facing * to_rest.transform_point3(v)))
            .collect();
        worn_points.extend(thin(points, WORN_POINTS));
    }
    if body.made_from == key && body.root == Some(root) {
        return;
    }
    let mut all = avatar_points.2.clone();
    let own = all.len();
    all.extend(worn_points);
    *body = BodyPoints { root: Some(root), points: all, own, made_from: key };
}


// ---- Leaning and turning the head ----

/// The body's chain from the hips up, each bone carried by the one before.
pub(crate) const CHAIN: [BoneName; 6] =
    [BoneName::Hips, BoneName::Spine, BoneName::Chest, BoneName::UpperChest, BoneName::Neck, BoneName::Head];

/// How close (in the scene, metres) something may come to a prop's surface.
pub(crate) const MARGIN: f32 = 0.012;

/// The straight pieces each point's way from the pose to the tracked lean is
/// cut into, and how finely a stop on it is then found.
const PATH_PIECES: usize = 40;
const FINE_STEPS: usize = 10;

/// Where each bone of `CHAIN` is and how it's turned, given each one's own
/// turn (in the avatar's facing space) and where it is at rest. Bones the
/// avatar doesn't have are passed over.
pub(crate) fn carry(rest: &[Option<Vec3>; 6], turns: &[Quat; 6]) -> [Option<(Vec3, Quat)>; 6] {
    let mut out = [None; 6];
    let mut last: Option<(Vec3, Vec3, Quat)> = None; // rest, now, turned
    for i in 0..6 {
        let Some(r) = rest[i] else { continue };
        let (at, carried) = match last {
            Some((lr, ln, lt)) => (ln + lt * (r - lr), lt),
            None => (r, Quat::IDENTITY),
        };
        let turned = carried * turns[i];
        out[i] = Some((at, turned));
        last = Some((r, at, turned));
    }
    out
}

/// How much of the tracked lean and head turn the avatar can take (0 to 1)
/// before a point on its body, or on what it wears, would come closer to a
/// prop than `MARGIN`. `turns(s)`: each chain bone's turn with that share of
/// tracking. Points already that close in the pose alone (`s` = 0) may stay
/// so, but not go deeper. The way there is checked in steps, then the stop
/// found finely: it doesn't move while the lean asked for goes further.
pub(crate) fn lean_share(
    points: &[(BoneName, Vec3)],
    rest: &[Option<Vec3>; 6],
    solids: &Solids,
    to_scene: impl Fn(Vec3) -> Vec3,
    turns: impl Fn(f32) -> [Quat; 6],
    seated: &mut Vec<u64>,
) -> f32 {
    if solids.0.is_empty() || points.is_empty() {
        seated.clear();
        return 1.0;
    }
    let slot = |b: BoneName| CHAIN.iter().position(|c| *c == b);
    // Where each point is, in the scene, with share `s` of tracking.
    let placed_at = |s: f32| -> Vec<Vec3> {
        let placed = carry(rest, &turns(s));
        points
            .iter()
            .map(|(bone, p)| {
                let i = slot(*bone).unwrap_or(0);
                placed[i].map_or(*p, |(at, turn)| to_scene(at + turn * (*p - rest[i].unwrap_or(*p))))
            })
            .collect()
    };
    let (from, to) = (&placed_at(0.0), &placed_at(1.0));
    // What the avatar sits in (a chair) or stands in: a prop a good part of
    // it is inside of in its pose. Left out altogether, so it can lean
    // about in it. (Taken up at 4% of its points, let go under 1.5%, so it
    // doesn't flick between the two.)
    for solid in &solids.0 {
        let within = |reach: f32| points.iter().zip(from).filter(|(_, at)| solid.distance(**at) < reach).count() as f32 / points.len() as f32;
        let was = seated.contains(&solid.id);
        let now = if was { within(MARGIN + 0.03) >= 0.015 } else { within(MARGIN) >= 0.04 };
        if now && !was {
            seated.push(solid.id);
        } else if !now && was {
            seated.retain(|id| *id != solid.id);
        }
    }
    seated.retain(|id| solids.0.iter().any(|s| s.id == *id));
    // Nothing near enough to reach, however the body moves: free, and
    // little spent finding out.
    let travel = from.iter().zip(to).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max) * 1.6 + MARGIN;
    let near = solids.0.iter().filter(|s| !seated.contains(&s.id)).any(|solid| from.iter().any(|at| solid.distance(*at) <= travel));
    if !near {
        return 1.0;
    }
    // Each point's way from the pose to the full lean, in short straight
    // pieces.
    let path: Vec<Vec<Vec3>> = (0..=PATH_PIECES).map(|g| placed_at(g as f32 / PATH_PIECES as f32)).collect();
    // How far each point goes, and its longest piece.
    let reach: Vec<(f32, f32)> = (0..points.len())
        .map(|i| {
            let pieces = path.windows(2).map(|w| w[0][i].distance(w[1][i]));
            pieces.fold((0.0, 0.0), |(sum, most): (f32, f32), len| (sum + len, most.max(len)))
        })
        .collect();
    // The point-and-prop pairs to watch, each with how close it may come:
    // the margin, or where it already is in the pose if that's closer (a
    // belly against the desk), and then a little further in, the more the
    // deeper it starts. That changes smoothly with the pose, so the stop
    // doesn't jump about.
    let mut pairs: Vec<(f32, usize, usize, f32)> = Vec::new();
    for (k, solid) in solids.0.iter().enumerate() {
        if seated.contains(&solid.id) {
            continue;
        }
        for (i, at) in from.iter().enumerate() {
            let d = solid.distance(*at);
            if d <= reach[i].0 + MARGIN {
                let give = ((MARGIN - d) * 4.0).clamp(0.0, 0.05);
                pairs.push((d, i, k, d.min(MARGIN) - give - 1e-4));
            }
        }
    }
    // Nearest first: they're the likeliest to stop it early.
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at = |i: usize, s: f32| {
        let x = (s.clamp(0.0, 1.0) * PATH_PIECES as f32).min(PATH_PIECES as f32 - 1e-4);
        let g = x as usize;
        path[g][i].lerp(path[g + 1][i], x - g as f32)
    };
    // Each pair is walked along its way, never further at a time than the
    // room it has left, so nothing thin is stepped over (stepping over a
    // monitor's edge one frame and not the next made the avatar snap back
    // and forth). The earliest stop of them all is the share that fits.
    let mut best = 1.0_f32;
    for (_, i, k, least) in pairs {
        let fastest = reach[i].1 * PATH_PIECES as f32;
        if fastest <= 1e-9 {
            continue;
        }
        let solid = &solids.0[k];
        let (mut s, mut safe) = (0.0_f32, 0.0_f32);
        while s < best {
            let d = solid.distance(at(i, s));
            if d < least {
                // Stopped between `safe` and `s`: found finely.
                let (mut good, mut bad) = (safe, s);
                for _ in 0..FINE_STEPS {
                    let mid = (good + bad) * 0.5;
                    if solid.distance(at(i, mid)) >= least {
                        good = mid;
                    } else {
                        bad = mid;
                    }
                }
                best = best.min(good);
                break;
            }
            safe = s;
            s += ((d - least) / fastest).max(1.0 / 512.0);
        }
    }
    best
}


// ---- Arms ----

/// An arm and what carries it, from the hips out to the finger tips, at
/// rest in the avatar's facing space: each bone with the one it hangs from.
pub(crate) struct Skeleton {
    names: Vec<BoneName>,
    parent: Vec<Option<usize>>,
    rest: Vec<Vec3>,
}

impl Skeleton {
    /// The arm on `side`, as far as the avatar has its bones.
    pub(crate) fn of_arm(side: Side, rest_of: impl Fn(BoneName) -> Option<Vec3>) -> Option<Self> {
        let (arm, fingers) = crate::rig::arm_bones(side);
        let shoulder = match side {
            Side::Left => BoneName::LeftShoulder,
            Side::Right => BoneName::RightShoulder,
        };
        let mut sk = Self { names: Vec::new(), parent: Vec::new(), rest: Vec::new() };
        let add = |sk: &mut Self, name: BoneName, parent: Option<usize>| -> Option<usize> {
            let at = rest_of(name)?;
            sk.names.push(name);
            sk.parent.push(parent);
            sk.rest.push(at);
            Some(sk.names.len() - 1)
        };
        let mut last = None;
        for name in CHAIN.into_iter().take(4).chain([shoulder]).chain(arm) {
            last = add(&mut sk, name, last).or(last);
        }
        sk.find(arm[2])?;
        let hand = last;
        for finger in fingers {
            let mut up = hand;
            for name in finger {
                up = add(&mut sk, name, up).or(up);
            }
        }
        (sk.find(arm[0]).is_some() && sk.find(arm[1]).is_some()).then_some(sk)
    }

    pub(crate) fn find(&self, name: BoneName) -> Option<usize> {
        self.names.iter().position(|n| *n == name)
    }

    /// Where each bone is and how it's turned, for each one's own turn.
    pub(crate) fn carry(&self, turn_of: impl Fn(BoneName) -> Quat) -> Vec<(Vec3, Quat)> {
        let mut out: Vec<(Vec3, Quat)> = Vec::with_capacity(self.names.len());
        for i in 0..self.names.len() {
            let (at, carried) = match self.parent[i] {
                Some(p) => (out[p].0 + out[p].1 * (self.rest[i] - self.rest[p]), out[p].1),
                None => (self.rest[i], Quat::IDENTITY),
            };
            out.push((at, carried * turn_of(self.names[i])));
        }
        out
    }

    /// The finger tips: past each last finger bone, about as far again as
    /// that bone is from the one before.
    fn tips(&self, placed: &[(Vec3, Quat)]) -> Vec<Vec3> {
        (0..self.names.len())
            .filter(|i| !self.parent.contains(&Some(*i)))
            .filter_map(|i| {
                let p = self.parent[i]?;
                Some(placed[i].0 + placed[i].1 * (self.rest[i] - self.rest[p]) * 0.8)
            })
            .collect()
    }
}

/// What's remembered of each arm between frames: how far its elbow is
/// swung round (radians), and which way it went last.
#[derive(Default)]
pub(crate) struct ArmMemory {
    swing: [f32; 2],
    way: [f32; 2],
    /// The props the avatar sits in (see `lean_share`): neither its body
    /// nor its arms are kept out of those.
    pub seated: Vec<u64>,
    /// The share of the lean shown last frame (see `ease_lean`).
    lean: Option<f32>,
}

impl ArmMemory {
    /// The share of the tracked lean to show, from the share that fits
    /// now: given up quickly when a prop is in the way, taken back gently
    /// once clear, so coming off a prop glides instead of snapping and the
    /// stop doesn't shake with the tracking.
    pub(crate) fn ease_lean(&mut self, fits: f32, dt: f32) -> f32 {
        let was = self.lean.unwrap_or(fits);
        let rate = if fits < was { LEAN_STOP } else { LEAN_FREE };
        let now = was + (fits - was) * (1.0 - (-rate * dt).exp());
        self.lean = Some(now);
        now
    }
}

/// How quickly an elbow swings round a prop and back (per second, as a
/// share of what's left), and how much further than needed it goes.
const SWING_OUT: f32 = 45.0;
const SWING_BACK: f32 = 5.0;
const SWING_SPARE: f32 = 0.06;

/// How quickly the lean gives way to a prop, and comes back once clear.
const LEAN_STOP: f32 = 35.0;
const LEAN_FREE: f32 = 5.0;

/// Keeps an arm out of the props: a hand the camera moves (`free`) is
/// pushed out of them, fingers and all; then an elbow that would go through
/// one swings round it, about the line from shoulder to wrist, as little
/// as it takes. `turns`: every bone's own turn, changed here. `to_scene`:
/// the avatar's facing space to the scene. `rests_on`: the prop the hand
/// rests on (not kept out of).
#[allow(clippy::too_many_arguments)]
pub(crate) fn keep_arm_out(
    side: Side,
    sk: &Skeleton,
    turns: &mut HashMap<BoneName, Quat>,
    to_scene: Affine3A,
    solids: &Solids,
    rests_on: Option<u64>,
    skip: &[u64],
    body: Option<&Sdf>,
    free: bool,
    memory: &mut ArmMemory,
    dt: f32,
) {
    let index = side as usize;
    let (arm, _) = crate::rig::arm_bones(side);
    let (Some(u), Some(l), Some(h)) = (sk.find(arm[0]), sk.find(arm[1]), sk.find(arm[2])) else { return };
    let Some(above) = sk.parent[u] else { return };
    let turn = |turns: &HashMap<BoneName, Quat>, n: BoneName| turns.get(&n).copied().unwrap_or(Quat::IDENTITY);
    let from_scene = to_scene.inverse();
    let distance = |p: Vec3| -> Option<(f32, &Solid)> {
        solids.0.iter().filter(|s| Some(s.id) != rests_on && !skip.contains(&s.id)).map(|s| (s.distance(to_scene.transform_point3(p)), s)).min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let mut placed = sk.carry(|n| turn(turns, n));
    let arm_length = to_scene.transform_vector3(placed[l].0 - placed[u].0).length()
        + to_scene.transform_vector3(placed[h].0 - placed[l].0).length();
    if (solids.0.is_empty() && body.is_none()) || arm_length <= 0.0 {
        memory.swing[index] = 0.0;
        return;
    }
    // The hand, out of what it's gone into (a few goes: out of one thing
    // can be into another).
    if free {
        let mut moved = Vec3::ZERO;
        for _ in 0..3 {
            let hand: Vec<Vec3> = (h..sk.names.len()).map(|i| placed[i].0).chain(sk.tips(&placed)).collect();
            let worst = hand
                .iter()
                .filter_map(|p| distance(*p).map(|(d, s)| (MARGIN * 0.5 - d, *p, s)))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((depth, at, solid)) = worst.filter(|w| w.0 > 0.0) else { break };
            let out = from_scene.transform_vector3(solid.outward(to_scene.transform_point3(at)) * depth);
            moved += out;
            if moved.length() > arm_length * 0.3 {
                break;
            }
            let target = placed[above].1.inverse() * (placed[h].0 + out - placed[u].0);
            let (a, b) = (sk.rest[l] - sk.rest[u], sk.rest[h] - sk.rest[l]);
            let (new_upper, new_lower) = crate::rig::hold_wrist(a, b, turn(turns, arm[0]), turn(turns, arm[1]), target);
            // The hand keeps facing the way it did.
            let new_hand = (placed[above].1 * new_upper * new_lower).inverse() * placed[h].1;
            turns.insert(arm[0], new_upper);
            turns.insert(arm[1], new_lower);
            turns.insert(arm[2], new_hand);
            placed = sk.carry(|n| turn(turns, n));
        }
    }

    // The elbow, swung round what the arm would go through.
    // How far inside the avatar's own body a point of the arm is (the body
    // as it is at rest, carried by the bone the shoulder hangs from).
    let chest = (0..u).rev().find(|i| CHAIN.contains(&sk.names[*i]));
    let own_length = (placed[l].0 - placed[u].0).length() + (placed[h].0 - placed[l].0).length();
    let chest_at = chest.map(|c| (sk.rest[c], placed[c].0, placed[c].1.inverse()));
    let in_body = |p: Vec3| -> f32 {
        let (Some(sdf), Some((rest, at, back))) = (body, chest_at) else { return f32::NEG_INFINITY };
        let at_rest = rest + back * (p - at);
        own_length * 0.04 - sdf.distance(at_rest)
    };

    let (shoulder, elbow, wrist) = (placed[u].0, placed[l].0, placed[h].0);
    let Some(axis) = (wrist - shoulder).try_normalize() else { return };
    let thick = arm_length * 0.05 + MARGIN;
    let depth = |angle: f32| -> f32 {
        let e = shoulder + Quat::from_axis_angle(axis, angle) * (elbow - shoulder);
        let upper = (3..=10).map(|k| shoulder.lerp(e, k as f32 / 10.0));
        // (Not right at the wrist: a hand on a desk has its wrist there.)
        let fore = (0..=8).map(|k| e.lerp(wrist, k as f32 / 10.0));
        let props = upper.chain(fore).filter_map(|p| distance(p).map(|(d, _)| thick - d)).fold(f32::NEG_INFINITY, f32::max);
        // Its own body: from the elbow's half of the upper arm on (the
        // shoulder's end is in the body anyway), not right at the wrist.
        let upper = (5..=10).map(|k| shoulder.lerp(e, k as f32 / 10.0));
        let fore = (0..=7).map(|k| e.lerp(wrist, k as f32 / 10.0));
        props.max(upper.chain(fore).map(&in_body).fold(f32::NEG_INFINITY, f32::max))
    };
    let mut aim = 0.0;
    if depth(0.0) > 0.0 {
        // The nearest way round, each way; the way it went last, unless the
        // other is much nearer.
        let step = 10f32.to_radians();
        let first_clear = |way: f32| (1..=17).map(|k| k as f32 * step * way).find(|a| depth(*a) <= 0.0);
        let (plus, minus) = (first_clear(1.0), first_clear(-1.0));
        let pick = match (plus, minus) {
            (Some(p), Some(m)) => {
                let last = memory.way[index];
                if (last >= 0.0 && p <= -m + 3.0 * step) || (last < 0.0 && p + 3.0 * step < -m) { Some(p) } else { Some(m) }
            }
            (p, m) => p.or(m),
        };
        if let Some(found) = pick {
            // Found to within a step: then finely.
            let (mut good, mut bad) = (found, found - step * found.signum());
            for _ in 0..6 {
                let mid = (good + bad) * 0.5;
                if depth(mid) <= 0.0 {
                    good = mid;
                } else {
                    bad = mid;
                }
            }
            aim = good;
            memory.way[index] = good.signum();
        }
    }
    // Quickly round when it needs the room (too slowly, a fast arm gets to
    // the desk before its elbow has swung clear), a little further than
    // needed, and gently back; in between it stays put, so the edge of
    // "needed" shifting a little from frame to frame doesn't shake it.
    let swing = &mut memory.swing[index];
    let wanted = if aim == 0.0 { 0.0 } else { aim + SWING_SPARE * aim.signum() };
    let short = aim != 0.0 && (aim.signum() != swing.signum() || aim.abs() > swing.abs());
    let over = wanted == 0.0 || swing.signum() != wanted.signum() || swing.abs() > wanted.abs() + SWING_SPARE;
    if short {
        *swing += (wanted - *swing) * (1.0 - (-SWING_OUT * dt).exp());
    } else if over {
        *swing += (wanted - *swing) * (1.0 - (-SWING_BACK * dt).exp());
    }
    if swing.abs() < 1e-4 {
        *swing = 0.0;
        return;
    }
    let round = Quat::from_axis_angle(axis, *swing);
    let (world_upper, world_lower) = (placed[u].1, placed[l].1);
    turns.insert(arm[0], placed[above].1.inverse() * round * world_upper);
    // The hand keeps facing the way it did.
    let hand = turn(turns, arm[2]);
    turns.insert(arm[2], world_lower.inverse() * round.inverse() * world_lower * hand);
}

pub struct CollidePlugin;

impl Plugin for CollidePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Solids>()
            .init_resource::<BodyPoints>()
            .init_resource::<BodyShape>()
            .add_systems(Update, (measure_props, gather_solids, measure_body).before(crate::rig::BonesPosed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closed box, as triangles.
    fn cube(center: Vec3, half: Vec3) -> Vec<[Vec3; 3]> {
        let c = |x: f32, y: f32, z: f32| center + half * Vec3::new(x, y, z);
        let quads = [
            [c(-1., -1., -1.), c(1., -1., -1.), c(1., 1., -1.), c(-1., 1., -1.)],
            [c(-1., -1., 1.), c(-1., 1., 1.), c(1., 1., 1.), c(1., -1., 1.)],
            [c(-1., -1., -1.), c(-1., -1., 1.), c(1., -1., 1.), c(1., -1., -1.)],
            [c(-1., 1., -1.), c(1., 1., -1.), c(1., 1., 1.), c(-1., 1., 1.)],
            [c(-1., -1., -1.), c(-1., 1., -1.), c(-1., 1., 1.), c(-1., -1., 1.)],
            [c(1., -1., -1.), c(1., -1., 1.), c(1., 1., 1.), c(1., 1., -1.)],
        ];
        quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect()
    }

    #[test]
    fn a_box_is_measured_inside_and_out() {
        // A desk top: 1.4 × 0.04 × 0.7.
        let sdf = Sdf::build(&cube(Vec3::ZERO, Vec3::new(0.7, 0.02, 0.35))).unwrap();
        let near = |p: Vec3, want: f32| {
            let got = sdf.distance(p);
            assert!((got - want).abs() < 0.02, "at {p}: {got}, not about {want}");
        };
        near(Vec3::new(0.0, 0.10, 0.0), 0.08);
        near(Vec3::new(0.0, -0.30, 0.1), 0.28);
        near(Vec3::new(1.0, 0.0, 0.0), 0.30);
        // Far beyond the grid, still about right.
        near(Vec3::new(0.0, 3.0, 0.0), 2.98);
        // In a part this thin, about touching (less than a grid step).
        assert!(sdf.distance(Vec3::ZERO) < 0.025);
        // In a thick block: less than nothing.
        let block = Sdf::build(&cube(Vec3::ZERO, Vec3::splat(0.2))).unwrap();
        assert!(block.distance(Vec3::ZERO) < -0.15, "{}", block.distance(Vec3::ZERO));
        assert!(block.distance(Vec3::new(0.1, 0.0, 0.05)) < -0.05);
        // Out is up, over it.
        assert!(sdf.outward(Vec3::new(0.1, 0.05, 0.0)).y > 0.9);
    }

    #[test]
    fn distances_change_smoothly() {
        let sdf = Sdf::build(&cube(Vec3::ZERO, Vec3::splat(0.1))).unwrap();
        let mut last = sdf.distance(Vec3::new(-0.3, 0.13, 0.0));
        for i in 1..=600 {
            let d = sdf.distance(Vec3::new(-0.3 + i as f32 * 0.001, 0.13, 0.0));
            // No jumps: a step of 1 mm changes it by about 1 mm at most.
            assert!((d - last).abs() < 0.0015, "jump at step {i}: {last} → {d}");
            last = d;
        }
    }

    #[test]
    fn a_detailed_prop_is_measured_in_time() {
        // A lot of small triangles (a detailed mouse) on its own thread:
        // it mustn't take long anyway.
        let mut triangles = Vec::new();
        for i in 0..40_000 {
            let f = i as f32;
            let at = Vec3::new((f * 0.37).sin() * 0.06, (f * 0.11).cos() * 0.02, (f * 0.23).sin() * 0.035);
            triangles.push([at, at + Vec3::X * 0.002, at + Vec3::Z * 0.002]);
        }
        let start = std::time::Instant::now();
        assert!(Sdf::build(&triangles).is_some());
        assert!(start.elapsed().as_secs_f32() < 3.0, "{:?}", start.elapsed());
    }

    #[test]
    fn worn_follows_what_props_sit_on() {
        let prop = |id: u64, mode: PropMode, on: u64| PropSettings { id, mode, on_prop: on, ..Default::default() };
        let props = vec![prop(1, PropMode::Attached, 0), prop(2, PropMode::OnProp, 1), prop(3, PropMode::Static, 0), prop(4, PropMode::OnProp, 3)];
        assert!(worn(&props, 1) && worn(&props, 2));
        assert!(!worn(&props, 3) && !worn(&props, 4));
    }

    #[test]
    fn thinning_keeps_points_spread() {
        let points: Vec<_> = (0..10_000).map(|i| (BoneName::Head, Vec3::new((i % 100) as f32, (i / 100) as f32, 0.0))).collect();
        let kept = thin(points, 500);
        assert!(kept.len() <= 500 && kept.len() > 200, "{}", kept.len());
        // Still reaching the corners' area.
        assert!(kept.iter().any(|(_, p)| p.x > 90.0 && p.y > 90.0));
    }

    #[test]
    fn the_head_stops_at_a_desk_and_stays_stopped() {
        // A desk top 0.3 in front of a head 0.6 above the hips; leaning
        // forward (about X) brings the head down onto it.
        let desk = Sdf::build(&cube(Vec3::new(0.0, 0.45, 0.55), Vec3::new(0.5, 0.02, 0.25))).unwrap();
        let (center, radius) = desk.reach();
        let solids = Solids(vec![Solid { id: 1, to_local: Affine3A::IDENTITY, scale: 1.0, center, radius, sdf: Arc::new(desk) }]);
        let rest = [Some(Vec3::ZERO), Some(Vec3::Y * 0.1), None, None, None, Some(Vec3::Y * 0.6)];
        let points = vec![(BoneName::Head, Vec3::Y * 0.6), (BoneName::Head, Vec3::new(0.0, 0.7, 0.05))];
        let lean = |asked: f32| {
            move |s: f32| {
                let mut t = [Quat::IDENTITY; 6];
                t[1] = Quat::from_rotation_x(asked * s);
                t
            }
        };
        // Where the head ends up for a lean asked of `asked` radians.
        let shown = |asked: f32| {
            let s = lean_share(&points, &rest, &solids, |v| v, lean(asked), &mut Vec::new());
            asked * s
        };
        // A small lean is free.
        assert!((shown(0.2) - 0.2).abs() < 1e-4);
        // A big one stops short of the desk, at the same spot however far.
        let stop = shown(1.2);
        assert!(stop > 0.3 && stop < 1.0, "{stop}");
        for asked in [1.0, 1.3, 1.5] {
            assert!((shown(asked) - stop).abs() < 0.01, "{asked}: {} vs {stop}", shown(asked));
        }
        // Not through: the head at the stop is above the desk top.
        let head = Quat::from_rotation_x(stop) * (Vec3::Y * 0.5) + Vec3::Y * 0.1;
        assert!(head.y > 0.47, "{head}");
    }

    #[test]
    fn an_elbow_swings_round_a_block_and_stays_out() {
        // A left arm reaching forward and down, the elbow out to the side.
        let rest = |n: BoneName| match n {
            BoneName::Hips => Some(Vec3::ZERO),
            BoneName::Spine => Some(Vec3::Y * 0.1),
            BoneName::LeftUpperArm => Some(Vec3::new(0.2, 0.5, 0.0)),
            BoneName::LeftLowerArm => Some(Vec3::new(0.45, 0.5, 0.0)),
            BoneName::LeftHand => Some(Vec3::new(0.7, 0.5, 0.0)),
            _ => None,
        };
        let sk = Skeleton::of_arm(Side::Left, rest).unwrap();
        let mut turns = HashMap::new();
        // Bent: the forearm forward.
        turns.insert(BoneName::LeftLowerArm, Quat::from_rotation_y(-1.2));
        let placed = sk.carry(|n| turns.get(&n).copied().unwrap_or(Quat::IDENTITY));
        let (u, l, h) = (sk.find(BoneName::LeftUpperArm).unwrap(), sk.find(BoneName::LeftLowerArm).unwrap(), sk.find(BoneName::LeftHand).unwrap());
        let (elbow, wrist) = (placed[l].0, placed[h].0);
        // Nothing near: nothing changes.
        let mut memory = ArmMemory::default();
        let mut free = turns.clone();
        keep_arm_out(Side::Left, &sk, &mut free, Affine3A::IDENTITY, &Solids::default(), None, &[], None, false, &mut memory, 0.016);
        assert_eq!(free, turns);
        // A block on the elbow.
        let block = Sdf::build(&cube(Vec3::ZERO, Vec3::splat(0.05))).unwrap();
        let (center, radius) = block.reach();
        let solids = Solids(vec![Solid {
            id: 1,
            to_local: Affine3A::from_translation(-elbow),
            scale: 1.0,
            center: center + elbow,
            radius,
            sdf: Arc::new(block),
        }]);
        // Clear of it within a few frames (a fast arm mustn't clip), and
        // without jumping there in one.
        let mut quick = ArmMemory::default();
        let mut first = turns.clone();
        keep_arm_out(Side::Left, &sk, &mut first, Affine3A::IDENTITY, &solids, None, &[], None, false, &mut quick, 0.016);
        let one = sk.carry(|n| first.get(&n).copied().unwrap_or(Quat::IDENTITY))[l].0;
        for _ in 0..5 {
            first = turns.clone();
            keep_arm_out(Side::Left, &sk, &mut first, Affine3A::IDENTITY, &solids, None, &[], None, false, &mut quick, 0.016);
        }
        let at_once = sk.carry(|n| first.get(&n).copied().unwrap_or(Quat::IDENTITY));
        assert!(solids.0[0].distance(at_once[l].0) > 0.0, "{}", at_once[l].0);
        assert!(one.distance(elbow) > 0.01 && one.distance(at_once[l].0) > 0.005, "one frame: {one}");
        for _ in 0..120 {
            let mut now = turns.clone();
            keep_arm_out(Side::Left, &sk, &mut now, Affine3A::IDENTITY, &solids, None, &[], None, false, &mut memory, 0.016);
            free = now;
        }
        let after = sk.carry(|n| free.get(&n).copied().unwrap_or(Quat::IDENTITY));
        // The wrist stays where it was; the elbow is out of the block.
        assert!(after[h].0.distance(wrist) < 1e-3, "{} vs {wrist}", after[h].0);
        assert!(after[l].0.distance(elbow) > 0.05, "{}", after[l].0);
        assert!(solids.0[0].distance(after[l].0) > 0.0);
        // And the upper arm still starts at the shoulder.
        assert!(after[u].0.distance(placed[u].0) < 1e-5);
    }

    #[test]
    fn a_chair_the_body_sits_in_doesnt_hold_it_still() {
        // A block around the chest (a chair), and a desk in front.
        let chair = Sdf::build(&cube(Vec3::new(0.0, 0.3, -0.05), Vec3::new(0.2, 0.15, 0.1))).unwrap();
        let desk = Sdf::build(&cube(Vec3::new(0.0, 0.45, 0.55), Vec3::new(0.5, 0.02, 0.25))).unwrap();
        let solid = |id: u64, sdf: Sdf| {
            let (center, radius) = sdf.reach();
            Solid { id, to_local: Affine3A::IDENTITY, scale: 1.0, center, radius, sdf: Arc::new(sdf) }
        };
        let solids = Solids(vec![solid(1, chair), solid(2, desk)]);
        let rest = [Some(Vec3::ZERO), Some(Vec3::Y * 0.1), None, None, None, Some(Vec3::Y * 0.6)];
        // Chest points inside the chair; the head above it, close to it.
        let points = vec![
            (BoneName::Spine, Vec3::new(0.0, 0.3, 0.0)),
            (BoneName::Spine, Vec3::new(0.1, 0.35, -0.05)),
            (BoneName::Head, Vec3::new(0.0, 0.48, -0.05)),
            (BoneName::Head, Vec3::Y * 0.6),
            (BoneName::Head, Vec3::new(0.0, 0.7, 0.05)),
        ];
        let lean = |asked: f32| {
            move |s: f32| {
                let mut t = [Quat::IDENTITY; 6];
                t[1] = Quat::from_rotation_x(asked * s);
                t
            }
        };
        let mut seated = Vec::new();
        // Leaning any way is free in the chair: forward a little, and back
        // (further into it).
        assert_eq!(lean_share(&points, &rest, &solids, |v| v, lean(0.2), &mut seated), 1.0);
        assert_eq!(lean_share(&points, &rest, &solids, |v| v, lean(-0.3), &mut seated), 1.0);
        assert_eq!(seated, vec![1]);
        // A big lean forward still stops the head at the desk.
        let share = lean_share(&points, &rest, &solids, |v| v, lean(1.2), &mut seated);
        assert!(share > 0.25 && share < 0.9, "{share}");
        // And the stop moves smoothly as the pose shifts a little (no
        // jumping between free and held).
        let mut last: Option<f32> = None;
        for i in 0..40 {
            let nudge = Vec3::new(0.0, i as f32 * 0.0005, 0.0);
            let moved: Vec<_> = points.iter().map(|(b, p)| (*b, *p + nudge)).collect();
            let s = lean_share(&moved, &rest, &solids, |v| v, lean(1.2), &mut seated);
            if let Some(l) = last {
                assert!((s - l).abs() < 0.03, "step {i}: {l} → {s}");
            }
            last = Some(s);
        }

    }

    #[test]
    fn an_elbow_swings_out_of_the_avatars_own_body() {
        // A body like a ball about the chest; a left arm whose elbow hangs
        // inside it, the hand in front.
        let rest = |n: BoneName| match n {
            BoneName::Hips => Some(Vec3::ZERO),
            BoneName::Spine => Some(Vec3::Y * 0.1),
            BoneName::LeftUpperArm => Some(Vec3::new(0.2, 0.5, 0.0)),
            BoneName::LeftLowerArm => Some(Vec3::new(0.45, 0.5, 0.0)),
            BoneName::LeftHand => Some(Vec3::new(0.7, 0.5, 0.0)),
            _ => None,
        };
        let sk = Skeleton::of_arm(Side::Left, rest).unwrap();
        let (l, h) = (sk.find(BoneName::LeftLowerArm).unwrap(), sk.find(BoneName::LeftHand).unwrap());
        let mut turns = HashMap::new();
        // The upper arm down and in, the forearm forward: the elbow by the ribs.
        turns.insert(BoneName::LeftUpperArm, Quat::from_rotation_z(-1.9));
        turns.insert(BoneName::LeftLowerArm, Quat::from_rotation_y(-1.4));
        let before = sk.carry(|n| turns.get(&n).copied().unwrap_or(Quat::IDENTITY));
        let body = Sdf::build(&cube(Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.19, 0.25, 0.15))).unwrap();
        assert!(body.distance(before[l].0) < 0.0, "the elbow starts in the body: {}", before[l].0);
        let mut memory = ArmMemory::default();
        let mut now = turns.clone();
        for _ in 0..8 {
            now = turns.clone();
            keep_arm_out(Side::Left, &sk, &mut now, Affine3A::IDENTITY, &Solids::default(), None, &[], Some(&body), false, &mut memory, 0.016);
        }
        let after = sk.carry(|n| now.get(&n).copied().unwrap_or(Quat::IDENTITY));
        assert!(body.distance(after[l].0) > 0.0, "{}", after[l].0);
        assert!(after[h].0.distance(before[h].0) < 1e-3);
    }

    #[test]
    fn the_lean_comes_back_gently() {
        let mut memory = ArmMemory::default();
        assert_eq!(memory.ease_lean(1.0, 0.016), 1.0);
        // A prop in the way: nearly all given up within a few frames.
        let mut shown = 1.0;
        for _ in 0..6 {
            shown = memory.ease_lean(0.3, 0.016);
        }
        assert!(shown < 0.34, "{shown}");
        // Clear again: back over about half a second, not at once.
        let first = memory.ease_lean(1.0, 0.016);
        assert!(first < 0.4, "{first}");
        for _ in 0..40 {
            shown = memory.ease_lean(1.0, 0.016);
        }
        assert!(shown > 0.95, "{shown}");
    }

    #[test]
    fn nothing_thin_is_stepped_over() {
        // A thin panel (a monitor's edge) in the way of a wide head turn:
        // the stop is before it for every turn asked that reaches it, never
        // beyond it, and moves smoothly with the turn asked.
        let panel = Sdf::build(&cube(Vec3::new(0.25, 0.6, 0.0), Vec3::new(0.004, 0.15, 0.4))).unwrap();
        let (center, radius) = panel.reach();
        let solids = Solids(vec![Solid { id: 1, to_local: Affine3A::IDENTITY, scale: 1.0, center, radius, sdf: Arc::new(panel) }]);
        let rest = [Some(Vec3::ZERO), Some(Vec3::Y * 0.1), None, None, None, Some(Vec3::Y * 0.5)];
        // A point out in front of the head (a headphone cup, say).
        let points = vec![(BoneName::Head, Vec3::new(0.0, 0.6, 0.3))];
        let turn = |asked: f32| {
            move |s: f32| {
                let mut t = [Quat::IDENTITY; 6];
                t[5] = Quat::from_rotation_y(asked * s);
                t
            }
        };
        let mut last: Option<f32> = None;
        for step in 0..=60 {
            let asked = 0.6 + step as f32 * 0.03;
            let shown = asked * lean_share(&points, &rest, &solids, |v| v, turn(asked), &mut Vec::new());
            // The point's place for the turn shown: short of the panel.
            let at = Quat::from_rotation_y(shown) * Vec3::new(0.0, 0.1, 0.3);
            assert!(at.x < 0.24, "asked {asked}: through the panel at {at}");
            if let Some(l) = last {
                assert!((shown - l).abs() < 0.035, "asked {asked}: {l} → {shown}");
            }
            last = Some(shown);
        }
        // (It does reach it: the turn is held well short of what's asked.)
        assert!(last.unwrap() < 1.0, "{last:?}");
    }
}
