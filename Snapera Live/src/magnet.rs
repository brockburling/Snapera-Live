//! Magnetizing: things find their places by themselves.
//!
//! - Props onto props: a prop that "snaps" (mice and keyboards do unless
//!   told otherwise) and is set down close above another prop drops onto
//!   its surface and attaches to it. Moved well away, it lets go again.
//! - Hands onto props: a hand rests by itself on the prop that's its to
//!   rest on (the right on a mouse, the left on a keyboard: see
//!   `Settings::hands_on`). Where on the prop is worked out from the prop's
//!   shape, and the fingers are closed onto its surface. The rig puts the
//!   arm there (`rig::pose_bones`), and lets the hand go while hand
//!   tracking sees your own hand well away.
//!
//! What a prop is (a mouse, a keyboard, a desk) is told from its name, or
//! chosen.

use std::collections::HashMap;

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy_vrm::BoneName;

use crate::avatar::Avatar;
use crate::grip::{self, Preset};
use crate::handrig::Side;
use crate::persist::AppSettings;
use crate::props::{Prop, PropAttachRequest};
use crate::rig::{HumanBone, arm_bones};
use crate::settings::{AttachTarget, Curls, PropKind, PropMode, can_attach_to_prop};

/// A prop's size, in its own space: the box around its body (without what
/// lies low beside it, such as a cable on the desk), and how low it goes.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PropBox {
    center: Vec3,
    half: Vec3,
    /// Its lowest point (what it stands on), cables and all.
    bottom: f32,
    /// How many meshes it was measured from (more arrive as a file loads).
    meshes: usize,
}

impl PropBox {
    /// How many meshes it was measured from.
    pub(crate) fn meshes(&self) -> usize {
        self.meshes
    }
}

/// How high up a prop (its own height, from its lowest point) its body
/// starts: anything only lower down (a cable lying on the desk, a stand's
/// foot) doesn't count toward where its body is.
pub(crate) const BODY_FROM: f32 = 0.35;

/// The box around a prop's body, from its points (its own space): those
/// above `BODY_FROM` of its height. Also its lowest point.
pub(crate) fn body_box(points: &[Vec3]) -> Option<(Vec3, Vec3, f32)> {
    let (low, high) = points.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
    if points.is_empty() || low > high {
        return None;
    }
    let from = low + (high - low) * BODY_FROM;
    let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for p in points.iter().filter(|p| p.y >= from) {
        min = min.min(*p);
        max = max.max(*p);
    }
    // (The body goes down to the bottom: it stands on it.)
    min.y = low;
    Some(((min + max) / 2.0, (max - min) / 2.0, low))
}

/// Where a hand rests on its prop, for the rig.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandPlace {
    pub prop: u64,
    /// The avatar it's worked out for.
    pub root: Entity,
    /// The wrist, in the avatar's own space (its root's units).
    pub wrist: Vec3,
    /// How the hand is turned from its rest pose, in that space.
    pub turn: Quat,
    /// The fingers on the prop.
    pub curls: Curls,
    /// The prop slides with the hand when tracking moves it.
    pub slides: bool,
    /// How high what the prop stands on is (the desk's top), in the same
    /// space: the arm stays above it.
    pub surface: f32,
}

/// How long (seconds) a prop under a hand stays still before the fingers
/// are fitted to it again.
const REFIT_AFTER: f64 = 0.3;

/// Where each hand rests (`[left, right]`), if it has a prop to rest on.
#[derive(Resource, Default)]
pub struct HandPlaces(pub [Option<HandPlace>; 2]);

/// Measures props as their meshes arrive.
fn measure_props(
    mut commands: Commands,
    props: Query<(Entity, &GlobalTransform, Option<&PropBox>), With<Prop>>,
    children: Query<&Children>,
    meshes_of: Query<(&Mesh3d, &GlobalTransform)>,
    meshes: Res<Assets<Mesh>>,
) {
    for (prop, place, measured) in &props {
        // (Its own meshes: not those of props sitting on it.)
        let parts: Vec<_> = grip::parts(prop, &children, &|e| props.contains(e))
            .into_iter()
            .filter_map(|e| meshes_of.get(e).ok())
            .collect();
        if measured.is_some_and(|m| m.meshes == parts.len()) || parts.is_empty() {
            continue;
        }
        let to_prop = place.affine().inverse();
        let mut points = Vec::new();
        let mut loaded = 0;
        for (mesh, mesh_place) in &parts {
            let Some(VertexAttributeValues::Float32x3(positions)) =
                meshes.get(&mesh.0).and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            else {
                continue;
            };
            loaded += 1;
            let to_box = to_prop * mesh_place.affine();
            points.extend(positions.iter().map(|p| to_box.transform_point3(Vec3::from_array(*p))));
        }
        if loaded == parts.len()
            && let Some((center, half, bottom)) = body_box(&points)
        {
            commands.entity(prop).insert(PropBox {
                center,
                half,
                bottom,
                meshes: parts.len(),
            });
        }
    }
}

/// A box as the scene (or another space) has it: its middle, and its three
/// half-edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub center: Vec3,
    pub edges: [Vec3; 3],
}

impl Placed {
    fn of(shape: &PropBox, to: impl Fn(Vec3) -> Vec3, turn: impl Fn(Vec3) -> Vec3) -> Self {
        Self {
            center: to(shape.center),
            edges: [Vec3::X * shape.half.x, Vec3::Y * shape.half.y, Vec3::Z * shape.half.z].map(turn),
        }
    }

    /// How far it reaches up and down from its middle.
    fn rise(&self) -> f32 {
        self.edges.iter().map(|e| e.y.abs()).sum()
    }

    /// Its two edges that lie flattest, made level: the longer first.
    fn level_edges(&self) -> [Vec3; 2] {
        let mut edges = self.edges;
        edges.sort_by(|a, b| {
            let steep = |e: &Vec3| e.y.abs() / e.length().max(1e-9);
            steep(a).total_cmp(&steep(b))
        });
        let flat = |e: Vec3| Vec3::new(e.x, 0.0, e.z).normalize_or_zero() * e.length();
        let (a, b) = (flat(edges[0]), flat(edges[1]));
        if a.length() >= b.length() { [a, b] } else { [b, a] }
    }
}

// ---- Props onto props ----

/// How long a prop has to be left alone before it snaps.
const SETTLE: f64 = 0.35;

/// How near its underside has to be to a surface to snap onto it: a share
/// of its own width, within limits (scene units, about metres).
fn snap_distance(width: f32) -> f32 {
    (width * 0.5).clamp(0.03, 0.15)
}

/// Where a ray straight down from `from`, `far` long, first meets the
/// triangles: how far down.
pub(crate) fn drop_onto(triangles: &[[Vec3; 3]], from: Vec3, far: f32) -> Option<f32> {
    let down = Vec3::NEG_Y * far;
    triangles
        .iter()
        .filter_map(|&[t0, t1, t2]| {
            let (e1, e2) = (t1 - t0, t2 - t0);
            let h = down.cross(e2);
            let det = e1.dot(h);
            if det.abs() < 1e-12 {
                return None;
            }
            let s = from - t0;
            let u = s.dot(h) / det;
            let q = s.cross(e1);
            let v = down.dot(q) / det;
            let t = e2.dot(q) / det;
            ((0.0..=1.0).contains(&u) && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&t)).then_some(t * far)
        })
        .min_by(f32::total_cmp)
}

/// What a prop was like when last looked at, and since when.
#[derive(Default)]
struct Watched {
    key: [f32; 7],
    since: f64,
    waiting: bool,
}

/// Props that snap, set down close above another prop, drop onto it and
/// attach to it; taken well away from what they're on, they let go.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn snap_props(
    time: Res<Time<Real>>,
    mut settings: ResMut<AppSettings>,
    mut attach: ResMut<PropAttachRequest>,
    props: Query<(Entity, &Prop, &GlobalTransform, Option<&PropBox>, Option<&ChildOf>)>,
    places: Query<&GlobalTransform>,
    children: Query<&Children>,
    meshes_of: Query<(&Mesh3d, &GlobalTransform)>,
    meshes: Res<Assets<Mesh>>,
    mut watched: Local<HashMap<u64, Watched>>,
    mut tested: Local<bool>,
) {
    let now = time.elapsed_secs_f64();
    let mut due = Vec::new();
    for p in &settings.props {
        let key = [p.position[0], p.position[1], p.position[2], p.rotation[0], p.rotation[1], p.rotation[2], p.scale];
        match watched.get_mut(&p.id) {
            // (As it comes into the scene, it's taken as it is.)
            None => drop(watched.insert(p.id, Watched { key, since: now, waiting: false })),
            Some(w) if w.key != key => *w = Watched { key, since: now, waiting: true },
            Some(w) if w.waiting && now - w.since >= SETTLE => {
                w.waiting = false;
                due.push(p.id);
            }
            _ => {}
        }
    }
    watched.retain(|id, _| settings.props.iter().any(|p| p.id == *id));
    // Developer check: `SNAPERA_TEST_SNAP=1` treats every prop as just set
    // down, a few seconds in.
    if !*tested && now > 8.0 {
        *tested = true;
        if std::env::var_os("SNAPERA_TEST_SNAP").is_some() {
            due.extend(settings.props.iter().map(|p| p.id));
        }
    }
    if settings.scene.locked {
        return;
    }
    for id in due {
        let Some(p) = settings.props.iter().find(|p| p.id == id).filter(|p| p.sticks() && p.visible) else {
            continue;
        };
        let Some((_, _, place, Some(shape), parent)) = props.iter().find(|(_, prop, ..)| prop.id() == id) else {
            continue;
        };
        let placed = Placed::of(shape, |v| place.transform_point(v), |v| place.affine().transform_vector3(v));
        // Under the middle of its body, at its lowest point.
        let under = place.transform_point(Vec3::new(shape.center.x, shape.bottom, shape.center.z));
        let near = snap_distance(placed.level_edges()[0].length() * 2.0);
        // The nearest surface under it, of anything it may sit on. What
        // it's on already may be a little further (it lets go less easily
        // than it takes hold).
        let on_now = (p.mode == PropMode::OnProp).then_some(p.on_prop);
        let mut best: Option<(f32, u64)> = None;
        for (entity, other, ..) in &props {
            let to = other.id();
            let fits = settings.props.iter().any(|o| o.id == to && o.visible && o.mode != PropMode::Attached);
            if to == id || !fits || !can_attach_to_prop(&settings.props, id, to) {
                continue;
            }
            let far = if on_now == Some(to) { near * 2.0 } else { near };
            let triangles = grip::surface(entity, under, far * 1.5, &children, &|e| props.contains(e), &meshes_of, &meshes);
            if let Some(down) = drop_onto(&triangles, under + Vec3::Y * far, far * 2.0) {
                let drop = down - far;
                if best.is_none_or(|(least, _)| drop.abs() < least.abs()) {
                    best = Some((drop, to));
                }
            }
        }
        let Some(index) = settings.props.iter().position(|p| p.id == id) else {
            continue;
        };
        debug!("snap {id}: under {under} near {near} on {on_now:?} best {best:?}");
        match best {
            Some((drop, to)) => {
                if drop.abs() > 1e-4 {
                    // Down (or up) onto it, as what it's on now sees that.
                    let by = Vec3::NEG_Y * drop;
                    let by = match parent.and_then(|p| places.get(p.parent()).ok()) {
                        Some(on) => on.affine().inverse().transform_vector3(by),
                        None => by,
                    };
                    let p = &mut settings.props[index];
                    p.position = (Vec3::from_array(p.position) + by).to_array();
                    if let Some(w) = watched.get_mut(&id) {
                        w.key[..3].copy_from_slice(&p.position);
                    }
                }
                if on_now != Some(to) {
                    attach.0.push((id, AttachTarget::Prop(to)));
                }
            }
            // Nothing under it any more: back to standing in the scene.
            None if on_now.is_some() => attach.0.push((id, AttachTarget::Scene)),
            None => {}
        }
    }
}

// ---- Hands onto props ----

/// Where a hand goes on a prop: the wrist and the way the fingers point
/// (level), from the prop's box, in the avatar's own space. `length` is the
/// hand's, `chest` where the avatar's upper body is. `alone`: the only hand
/// on it (on a keyboard, that's over the keys games use: WASD on the left).
pub(crate) fn hand_spot(kind: PropKind, shape: &Placed, side: Side, length: f32, chest: Vec3, alone: bool) -> (Vec3, Vec3) {
    let [long, short] = shape.level_edges();
    // Fingers along a mouse, across a keyboard; on anything else, away
    // from the body.
    let away = Vec3::new(shape.center.x - chest.x, 0.0, shape.center.z - chest.z);
    let (mut along, mut across) = match kind {
        PropKind::Keyboard => (short, long),
        PropKind::Mouse => (long, short),
        _ if long.normalize_or_zero().dot(away).abs() >= short.normalize_or_zero().dot(away).abs() => (long, short),
        _ => (short, long),
    };
    if along.dot(away) < 0.0 {
        along = -along;
    }
    // (`across` toward the avatar's left, which is +X.)
    if across.x < 0.0 {
        across = -across;
    }
    let fingers = along.normalize_or(Vec3::Z);
    let top = shape.center.y + shape.rise();
    let wrist = match kind {
        // Each hand over its half, wrists a little raised before the near
        // edge. One hand alone goes further out on its side: the left over
        // WASD.
        PropKind::Keyboard => {
            let out = if alone { 0.6 } else { 0.45 };
            let flat = shape.center + across * (out * side.sign()) - along - fingers * (0.1 * length);
            Vec3::new(flat.x, top + 0.15 * length, flat.z)
        }
        // The palm over the back of it.
        _ => {
            let flat = shape.center - along - fingers * (0.05 * length);
            Vec3::new(flat.x, top - 0.7 * shape.rise() + 0.12 * length, flat.z)
        }
    };
    (wrist, fingers)
}

/// Where a prop was put (its settings, under what it's on), whatever has
/// moved it since.
pub(crate) fn settled_place(p: &crate::settings::PropSettings, parent: Option<&GlobalTransform>) -> GlobalTransform {
    let own = crate::props::prop_transform(p);
    match parent {
        Some(parent) => parent.mul_transform(own),
        None => GlobalTransform::from(own),
    }
}

/// Works out where each hand rests on its prop, and its fingers there.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn place_hands(
    settings: Res<AppSettings>,
    mut places: ResMut<HandPlaces>,
    props: Query<(Entity, &Prop, &GlobalTransform, &PropBox, Option<&ChildOf>)>,
    all_props: Query<(), With<Prop>>,
    parents: Query<&GlobalTransform>,
    bones: Query<&HumanBone>,
    avatars: Query<(&Avatar, &GlobalTransform)>,
    children: Query<&Children>,
    meshes_of: Query<(&Mesh3d, &GlobalTransform)>,
    meshes: Res<Assets<Mesh>>,
    mut fitted: Local<HashMap<(u64, usize), ([i32; 10], Curls)>>,
    mut moving: Local<HashMap<(u64, usize), ([i32; 10], f64)>>,
    time: Res<Time<Real>>,
) {
    let now_secs = time.elapsed_secs_f64();
    let resting = settings.hands_on();
    let sliding = settings.slides_with();
    let mut out = [None, None];
    for (index, side) in [Side::Left, Side::Right].into_iter().enumerate() {
        let Some(id) = resting[index] else { continue };
        let Some(p) = settings.props.iter().find(|p| p.id == id) else {
            continue;
        };
        let Some((entity, _, now, shape, parent)) = props.iter().find(|(_, prop, ..)| prop.id() == id) else {
            continue;
        };
        // Where the prop was put, not where a hand has slid it to: the rig
        // adds the slide to both the prop and the hand, so a spot measured
        // from the slid prop would move the hand twice as far.
        let place = &settled_place(p, parent.and_then(|c| parents.get(c.parent()).ok()));
        // How far it has slid, to measure its surface where it was put.
        let slid = now.translation() - place.translation();
        let (arm, _) = arm_bones(side);
        let bone = |name: BoneName| bones.iter().find(|b| b.name == name);
        let Some(hand) = bone(arm[2]) else { continue };
        let Ok((avatar, avatar_place)) = avatars.get(hand.root) else {
            continue;
        };
        // Between the scene and the avatar's own space.
        let (facing, to_root) = (avatar.facing, avatar_place.affine().inverse());
        let to_avatar = |v: Vec3| facing * to_root.transform_point3(v);
        let turn_to_avatar = |v: Vec3| facing * to_root.transform_vector3(v);
        let to_scene = |v: Vec3| avatar_place.transform_point(facing.inverse() * v);
        let rest = |name: BoneName| bone(name).map(|b| facing * b.rest_matrix.w_axis.truncate());
        let hand_rest = facing * hand.rest_matrix.w_axis.truncate();
        let fingers = grip::fingers_at_rest(side, |name| rest(name).map(|at| at - hand_rest));
        let length = grip::hand_length(&fingers);
        if length <= 0.0 {
            continue;
        }
        let chest = rest(BoneName::Spine).or(rest(BoneName::Hips)).unwrap_or(Vec3::ZERO);
        let placed = Placed::of(
            shape,
            |v| to_avatar(place.transform_point(v)),
            |v| turn_to_avatar(place.affine().transform_vector3(v)),
        );
        let alone = resting[1 - index] != Some(id);
        let (wrist, pointing) = hand_spot(p.kind(), &placed, side, length, chest, alone);
        let turn = Quat::from_rotation_arc(Vec3::X * side.sign(), pointing);

        // The fingers: as given by hand, else closed onto the prop. (That
        // only changes when the prop or the avatar is turned or resized.)
        let given = match side {
            Side::Left => p.grips.left,
            Side::Right => p.grips.right,
        };
        let curls = given.unwrap_or_else(|| {
            let (_, prop_turn, _) = place.to_scale_rotation_translation();
            let (_, avatar_turn, _) = avatar_place.to_scale_rotation_translation();
            let fine = |v: f32| (v * 2000.0).round() as i32;
            let key = [
                fine(prop_turn.x),
                fine(prop_turn.y),
                fine(prop_turn.z),
                fine(prop_turn.w),
                fine(place.scale().x),
                fine(avatar_turn.x),
                fine(avatar_turn.y),
                fine(avatar_turn.z),
                fine(avatar_turn.w),
                fine(avatar_place.scale().x),
            ];
            // While the prop is being turned or resized, the fingers keep
            // their last fit; they close onto it again once it has been
            // still for a moment (fitting can take a while on a detailed
            // prop).
            let still = match moving.get(&(id, index)) {
                Some((k, since)) if *k == key => now_secs - since >= REFIT_AFTER,
                _ => {
                    moving.insert((id, index), (key, now_secs));
                    false
                }
            };
            match fitted.get(&(id, index)) {
                Some((was, curls)) if *was == key || !still => *curls,
                _ => {
                    let put = |v: Vec3| to_scene(wrist + turn * v);
                    let at = to_scene(wrist);
                    let scene_length = put(Vec3::X * length).distance(at);
                    let triangles: Vec<[Vec3; 3]> =
                        grip::surface(entity, at + slid, scene_length * 2.0, &children, &|e| all_props.contains(e), &meshes_of, &meshes)
                            .into_iter()
                            .map(|t| t.map(|v| v - slid))
                            .collect();
                    let shape = if p.kind() == PropKind::Keyboard { Preset::Keyboard } else { Preset::Mouse };
                    let (curls, _) = grip::fit_hand(&fingers, side, put, &triangles, scene_length, shape.curls());
                    fitted.insert((id, index), (key, curls));
                    curls
                }
            }
        });
        out[index] = Some(HandPlace {
            prop: id,
            root: hand.root,
            wrist,
            turn,
            curls,
            slides: sliding[index] == Some(id),
            surface: to_avatar(place.transform_point(Vec3::new(shape.center.x, shape.bottom, shape.center.z))).y,
        });
    }
    if places.0 != out {
        places.0 = out;
    }
}

// ---- New props at a sensible size ----

/// About how big a thing called this is, at its largest (metres), when its
/// name says what it is.
pub(crate) fn typical_size(name: &str) -> Option<f32> {
    // (File names write spaces as _ or -.)
    let name = name.to_lowercase().replace(['_', '-'], " ");
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    // (Most particular first: a "mouse pad" is no mouse, a "desk lamp" no
    // desk.)
    Some(if has(&["mouse pad", "mousepad", "mouse mat", "desk mat", "deskmat"]) {
        0.8
    } else if has(&["mouse"]) {
        0.12
    } else if has(&["keyboard", "keeb"]) {
        0.44
    } else if has(&["lamp"]) {
        0.45
    } else if has(&["headphone", "headset", "microphone", "mic "]) || name.ends_with("mic") {
        0.2
    } else if has(&["monitor", "screen", "display"]) {
        0.6
    } else if has(&["mug", "cup"]) {
        0.11
    } else if has(&["can ", "soda"]) || name.ends_with("can") {
        0.12
    } else if has(&["bottle"]) {
        0.25
    } else if has(&["controller", "gamepad"]) {
        0.16
    } else if has(&["phone"]) {
        0.15
    } else if has(&["speaker"]) {
        0.25
    } else if has(&["plant"]) {
        0.5
    } else if has(&["fridge"]) {
        0.6
    } else if has(&["chair"]) {
        1.1
    } else if has(&["desk", "table", "workbench"]) {
        1.4
    } else {
        return None;
    })
}

/// How many scene units a real metre is, judged from things of known size
/// already in the scene (`seen`: each one's size there and its usual size),
/// else from the avatar's head height above its feet, else 1.
pub(crate) fn scene_scale(seen: &[(f32, f32)], head_above_feet: Option<f32>) -> f32 {
    let mut each: Vec<f32> = seen.iter().filter(|(_, real)| *real > 0.0).map(|(here, real)| here / real).filter(|f| f.is_finite() && *f > 0.0).collect();
    if !each.is_empty() {
        each.sort_by(f32::total_cmp);
        return each[each.len() / 2];
    }
    // (A grown-up's head is about 1.45 m above their feet.)
    head_above_feet.filter(|h| *h > 0.0).map_or(1.0, |h| h / 1.45)
}

/// The size to give a new prop: `size` is its largest measure at its size
/// now (`scale`), `real` its usual size if known, `metre` the scene's.
/// Something of unknown size is only changed when it's far out (like a file
/// made in centimetres, a hundred times too big): then to about 40 cm.
pub(crate) fn fitting_scale(scale: f32, size: f32, real: Option<f32>, metre: f32) -> Option<f32> {
    if size <= 0.0 || metre <= 0.0 {
        return None;
    }
    let per_unit = scale / size;
    let wanted = match real {
        Some(real) => real * metre,
        None => {
            let metres = size / metre;
            if (0.03..=2.5).contains(&metres) {
                return None;
            }
            0.4 * metre
        }
    };
    let new = (wanted * per_unit).clamp(crate::settings::PROP_SCALE.0, crate::settings::PROP_SCALE.1);
    ((new / scale - 1.0).abs() > 0.02).then_some(new)
}

/// New props waiting to be measured, to be sized then: id and its size when
/// added (if that's changed meanwhile, it's left as it is).
#[derive(Default)]
struct NewProps {
    known: Option<Vec<u64>>,
    /// The avatar those props belonged to.
    avatar: String,
    waiting: Vec<(u64, f32)>,
}

/// The props just added by hand, from the props before and after a change
/// (and whether the avatar stayed the same): one new prop beside the ones
/// there. Not a whole scene coming in (switching avatars, loading a scene),
/// even into an empty one: those props already have their sizes.
fn added_by_hand(known: &[u64], now: &[u64], same_avatar: bool) -> Option<u64> {
    let mut new = now.iter().filter(|id| !known.contains(id));
    let first = *new.next()?;
    (same_avatar && new.next().is_none() && known.iter().all(|id| now.contains(id))).then_some(first)
}

/// Sizes a prop just added (from the library or a file) to fit the scene:
/// as big as such a thing is next to what's there already. A second one of
/// the same file takes the size of the first.
#[allow(clippy::type_complexity)]
fn fit_new_props(
    mut settings: ResMut<AppSettings>,
    props: Query<(&Prop, &GlobalTransform, &PropBox)>,
    bones: Query<(&HumanBone, &GlobalTransform)>,
    mut new: Local<NewProps>,
) {
    let ids: Vec<u64> = settings.props.iter().map(|p| p.id).collect();
    let same_avatar = new.avatar == settings.avatar.file;
    if !same_avatar {
        new.avatar.clone_from(&settings.avatar.file);
    }
    if new.known.as_ref() != Some(&ids) || !same_avatar {
        if let Some(known) = new.known.take()
            && let Some(id) = added_by_hand(&known, &ids, same_avatar)
            && let Some(p) = settings.props.iter().find(|p| p.id == id)
        {
            let twin = settings.props.iter().find(|o| known.contains(&o.id) && o.file == p.file).map(|o| o.scale);
            match twin {
                // (A copy already has its size.)
                Some(scale) if p.scale != scale && p.scale == 1.0 => {
                    if let Some(p) = settings.props.iter_mut().find(|p| p.id == id) {
                        p.scale = scale;
                    }
                }
                Some(_) => {}
                None => new.waiting.push((id, p.scale)),
            }
        }
        new.waiting.retain(|(id, _)| ids.contains(id) && same_avatar);
        new.known = Some(ids);
    }
    if new.waiting.is_empty() {
        return;
    }
    let waiting = new.waiting.clone();
    let measured = |id: u64| props.iter().find(|(p, ..)| p.id() == id);
    // What a metre is in this scene, from what's there already.
    let seen: Vec<(f32, f32)> = settings
        .props
        .iter()
        .filter(|p| p.visible && !waiting.iter().any(|(id, _)| *id == p.id))
        .filter_map(|p| {
            let real = typical_size(&p.name).or_else(|| typical_size(&p.file))?;
            let (_, place, shape) = measured(p.id)?;
            Some((2.0 * (shape.half * place.scale()).max_element(), real))
        })
        .collect();
    let bone_y = |name: BoneName| bones.iter().find(|(b, _)| b.name == name).map(|(_, g)| g.translation().y);
    let feet = bone_y(BoneName::LeftFoot).or(bone_y(BoneName::RightFoot));
    let head = bone_y(BoneName::Head);
    let head_above_feet = match (head, feet, bone_y(BoneName::Hips)) {
        (Some(head), Some(feet), _) => Some(head - feet),
        // (No feet: hips are about 0.6 m below the head.)
        (Some(head), None, Some(hips)) => Some((head - hips) * 1.45 / 0.62),
        _ => None,
    };
    let metre = scene_scale(&seen, head_above_feet);
    for (id, was) in waiting {
        let Some((_, place, shape)) = measured(id) else { continue };
        new.waiting.retain(|(w, _)| *w != id);
        let Some(p) = settings.props.iter_mut().find(|p| p.id == id) else { continue };
        if p.scale != was {
            continue;
        }
        let size = 2.0 * (shape.half * place.scale()).max_element();
        let real = typical_size(&p.name).or_else(|| typical_size(&p.file));
        if let Some(scale) = fitting_scale(p.scale, size, real, metre) {
            info!("Sized \"{}\" to fit the scene: {scale:.4}× (was {:.4}×)", p.name, p.scale);
            p.scale = scale;
        }
    }
}

pub struct MagnetPlugin;

impl Plugin for MagnetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HandPlaces>()
            .add_systems(Update, snap_props)
            .add_systems(PostUpdate, (measure_props, fit_new_props, place_hands).chain().after(TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slab(center: Vec3, half: Vec3) -> Placed {
        Placed {
            center,
            edges: [Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z],
        }
    }

    #[test]
    fn a_prop_drops_onto_what_is_under_it() {
        // A tabletop at 0.7, and a shelf under it at 0.3.
        let flat = |y: f32| {
            let c = |x: f32, z: f32| Vec3::new(x, y, z);
            vec![[c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0)], [c(-1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)]]
        };
        let mut desk = flat(0.7);
        desk.extend(flat(0.3));
        // From a little above the top: that far down, onto the top (not
        // the shelf).
        let down = drop_onto(&desk, Vec3::new(0.2, 0.75, 0.1), 0.2).unwrap();
        assert!((down - 0.05).abs() < 1e-5, "{down}");
        // Too high above it, or beside it: nothing.
        assert_eq!(drop_onto(&desk, Vec3::new(0.2, 1.0, 0.1), 0.2), None);
        assert_eq!(drop_onto(&desk, Vec3::new(2.0, 0.75, 0.1), 0.2), None);
        assert!((snap_distance(0.1) - 0.05).abs() < 1e-6 && snap_distance(0.01) == 0.03 && snap_distance(2.0) == 0.15);
    }

    #[test]
    fn a_box_knows_its_level_edges() {
        // A keyboard lying flat, turned a quarter and tipped a little.
        let turned = Quat::from_rotation_y(0.5) * Quat::from_rotation_x(0.05);
        let shape = Placed {
            center: Vec3::new(0.0, 1.0, 0.3),
            edges: [Vec3::X * 0.2, Vec3::Y * 0.01, Vec3::Z * 0.07].map(|e| turned * e),
        };
        let [long, short] = shape.level_edges();
        assert!((long.length() - 0.2).abs() < 1e-5 && (short.length() - 0.07).abs() < 1e-5);
        assert!(long.y == 0.0 && short.y == 0.0);
        assert!(shape.rise() > 0.01 && shape.rise() < 0.02);
    }

    #[test]
    fn hands_go_where_hands_go() {
        let chest = Vec3::new(0.0, 1.1, 0.0);
        let length = 0.18;
        // A mouse in front and to the avatar's right (its right is -X),
        // longer front to back.
        let mouse = slab(Vec3::new(-0.25, 0.8, 0.35), Vec3::new(0.03, 0.02, 0.06));
        let (wrist, fingers) = hand_spot(PropKind::Mouse, &mouse, Side::Right, length, chest, true);
        // Fingers point away from the body, along the mouse; the wrist is
        // behind it, about as high as its top.
        assert!(fingers.z > 0.99, "{fingers}");
        assert!(wrist.z < 0.35 - 0.06 && wrist.z > 0.35 - 0.06 - 0.05, "{wrist}");
        assert!((wrist.x + 0.25).abs() < 1e-5 && (wrist.y - 0.82).abs() < 0.03);
        // Turned the other way round, the fingers still point away.
        let mut back = mouse;
        back.edges = back.edges.map(|e| -e);
        assert_eq!(hand_spot(PropKind::Mouse, &back, Side::Right, length, chest, true), (wrist, fingers));

        // A keyboard in front, wider than deep: fingers across it, the
        // left hand over the avatar's left half and the right over the
        // other, both before the near edge and above the keys.
        let keys = slab(Vec3::new(0.05, 0.8, 0.4), Vec3::new(0.22, 0.01, 0.07));
        let (left, pointing) = hand_spot(PropKind::Keyboard, &keys, Side::Left, length, chest, false);
        let (right, _) = hand_spot(PropKind::Keyboard, &keys, Side::Right, length, chest, false);
        assert!(pointing.z > 0.99, "{pointing}");
        assert!(left.x > 0.05 + 0.05 && right.x < 0.05 - 0.05, "{left} {right}");
        assert!(left.z < 0.33 && left.y > 0.81 && (left.z - right.z).abs() < 1e-5);
        // The left hand alone (the right is on the mouse): over WASD, on
        // the keyboard's left as the avatar sees it (+X), further out.
        let (wasd, _) = hand_spot(PropKind::Keyboard, &keys, Side::Left, length, chest, true);
        assert!(wasd.x > left.x + 0.02 && wasd.x < 0.05 + 0.22, "{wasd}");
        // Something else (a book): fingers along whichever edge points
        // away from the body.
        let book = slab(Vec3::new(0.0, 0.8, 0.4), Vec3::new(0.15, 0.01, 0.1));
        let (_, pointing) = hand_spot(PropKind::Other, &book, Side::Left, length, chest, true);
        assert!(pointing.z > 0.99, "{pointing}");
    }

    #[test]
    fn new_props_come_in_at_a_sensible_size() {
        assert_eq!(typical_size("Logitech G Pro Mouse"), Some(0.12));
        assert_eq!(typical_size("props/big_mouse_pad.glb"), Some(0.8));
        assert_eq!(typical_size("Desk lamp"), Some(0.45));
        assert_eq!(typical_size("Adjustable Desk by jeff"), Some(1.4));
        assert_eq!(typical_size("CRT Monitor"), Some(0.6));
        assert_eq!(typical_size("Some sculpture"), None);
        // The scene's metre: from a desk 0.84 wide (a desk is 1.4 m), and
        // a keyboard 0.26 (0.44 m): 0.6 either way.
        let metre = scene_scale(&[(0.84, 1.4), (0.264, 0.44)], Some(5.0));
        assert!((metre - 0.6).abs() < 1e-4, "{metre}");
        // Nothing known: the avatar's height (head 0.87 above the feet).
        assert!((scene_scale(&[], Some(0.87)) - 0.6).abs() < 1e-4);
        assert_eq!(scene_scale(&[], None), 1.0);
        // A mouse file made in centimetres (12 units long at 1×): to 0.072
        // units long, a mouse's size here.
        let scale = fitting_scale(1.0, 12.0, Some(0.12), 0.6).unwrap();
        assert!((scale * 12.0 - 0.072).abs() < 1e-5, "{scale}");
        // Something unknown of a believable size is left alone; one made
        // in centimetres is brought to about 40 cm.
        assert_eq!(fitting_scale(1.0, 0.3, None, 0.6), None);
        let scale = fitting_scale(1.0, 150.0, None, 0.6).unwrap();
        assert!((scale * 150.0 - 0.24).abs() < 1e-4, "{scale}");
        // Already right: left alone.
        assert_eq!(fitting_scale(1.0, 0.072, Some(0.12), 0.6), None);
    }

    #[test]
    fn a_cable_on_the_desk_is_not_part_of_the_body() {
        // A mouse 6 × 4 × 11 cm, with a cable lying on the desk a metre
        // back from it, beside it.
        let mut points = Vec::new();
        for x in [-0.03, 0.03] {
            for y in [0.0, 0.04] {
                for z in [-0.055, 0.055] {
                    points.push(Vec3::new(x, y, z));
                }
            }
        }
        for i in 0..200 {
            let along = i as f32 / 200.0;
            points.push(Vec3::new(0.3 * along, 0.002, -0.055 - along));
            points.push(Vec3::new(0.3 * along, 0.006, -0.055 - along));
        }
        let (center, half, bottom) = body_box(&points).unwrap();
        assert!(center.distance(Vec3::new(0.0, 0.02, 0.0)) < 1e-5, "{center}");
        assert!(half.distance(Vec3::new(0.03, 0.02, 0.055)) < 1e-5, "{half}");
        assert_eq!(bottom, 0.0);
        assert_eq!(body_box(&[]), None);
    }

    #[test]
    fn a_hand_is_placed_from_where_its_prop_was_put() {
        use crate::settings::PropSettings;
        // A mouse on a desk that's turned and made smaller.
        let desk = GlobalTransform::from(Transform {
            translation: Vec3::new(0.3, 0.7, 0.5),
            rotation: Quat::from_rotation_y(2.0),
            scale: Vec3::splat(0.6),
        });
        let mouse = PropSettings {
            position: [0.1, 0.08, -0.2],
            rotation: [0.0, 30.0, 0.0],
            ..Default::default()
        };
        let put = settled_place(&mouse, Some(&desk));
        // Where the scene has it before any sliding.
        let shown = desk.mul_transform(crate::props::prop_transform(&mouse));
        assert!(put.translation().distance(shown.translation()) < 1e-6);
        // Slid (its shown transform moved, its settings not): still where
        // it was put, so the hand's spot isn't moved a second time.
        assert_eq!(settled_place(&mouse, Some(&desk)), put);
        assert!(settled_place(&mouse, None).translation().distance(Vec3::from_array(mouse.position)) < 1e-6);
    }

    #[test]
    fn only_a_prop_added_by_hand_is_sized() {
        assert_eq!(added_by_hand(&[1, 2], &[1, 2, 3], true), Some(3));
        assert_eq!(added_by_hand(&[], &[3], true), Some(3), "the first prop in an empty scene");
        // A whole scene coming in, even into an empty one.
        assert_eq!(added_by_hand(&[], &[1, 2, 3], true), None);
        assert_eq!(added_by_hand(&[1], &[2, 3], true), None);
        // Switching avatars, even to one with a single prop.
        assert_eq!(added_by_hand(&[], &[3], false), None);
        assert_eq!(added_by_hand(&[1, 2], &[1, 2], true), None);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((measure_props, snap_props, fit_new_props, place_hands));
    }
}
