//! Hands that hold props: a prop can say how each hand's fingers lie on it
//! (around a mouse, flat on a keyboard, closed around a handle). While the
//! prop is shown, those fingers take that shape, whatever the pose or hand
//! tracking would have them do.
//!
//! A grip is three bends per finger (0 straight, 1 fully closed), picked
//! from a few ready-made ones, set by hand, or fitted: "Fit fingers" closes
//! each finger, joint by joint from the knuckle out, until it touches the
//! prop's surface.

use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;

use crate::avatar::Avatar;
use crate::handrig::{self, Side};
use crate::persist::AppSettings;
use crate::props::Prop;
use crate::rig::{HumanBone, arm_bones};
use bevy_vrm::BoneName;
use crate::settings::Curls;

/// The bend of a joint at 1 (radians): a closed fist.
pub const FULL_BEND: f32 = 1.6;

/// The ready-made grips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Flat,
    Keyboard,
    Mouse,
    Cup,
    Handle,
    Pinch,
}

impl Preset {
    pub const ALL: [Preset; 6] = [Preset::Flat, Preset::Keyboard, Preset::Mouse, Preset::Cup, Preset::Handle, Preset::Pinch];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Flat => "Flat",
            Preset::Keyboard => "Keyboard",
            Preset::Mouse => "Mouse",
            Preset::Cup => "Cup",
            Preset::Handle => "Handle",
            Preset::Pinch => "Pinch",
        }
    }

    /// Thumb, index, middle, ring, little: each from the knuckle out.
    pub fn curls(self) -> Curls {
        let all = |thumb: [f32; 3], finger: [f32; 3]| [thumb, finger, finger, finger, finger];
        match self {
            Preset::Flat => [[0.0; 3]; 5],
            Preset::Keyboard => all([0.05, 0.1, 0.1], [0.15, 0.3, 0.25]),
            Preset::Mouse => [
                [0.1, 0.15, 0.15],
                [0.25, 0.3, 0.2],
                [0.25, 0.3, 0.2],
                [0.3, 0.35, 0.25],
                [0.35, 0.35, 0.25],
            ],
            Preset::Cup => all([0.15, 0.3, 0.3], [0.45, 0.55, 0.4]),
            Preset::Handle => all([0.3, 0.5, 0.5], [0.85, 0.9, 0.7]),
            Preset::Pinch => [
                [0.3, 0.4, 0.3],
                [0.5, 0.6, 0.4],
                [0.2, 0.25, 0.2],
                [0.2, 0.25, 0.2],
                [0.2, 0.25, 0.2],
            ],
        }
    }

    /// The ready-made grip these bends are, if they're one untouched.
    pub fn of(curls: &Curls) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.curls() == *curls)
    }
}

/// The turns a grip gives one hand's finger bones (as hand tracking gives
/// them: each in the space carried by the bone before it).
pub fn turns(curls: &Curls, side: Side, out: &mut Vec<(BoneName, Quat)>) {
    let (_, fingers) = arm_bones(side);
    for (finger, bones) in fingers.into_iter().enumerate() {
        for (joint, bone) in bones.into_iter().enumerate() {
            let bend = curls[finger][joint].clamp(0.0, 1.0) * FULL_BEND;
            out.push((bone, handrig::finger_turn(finger, bend, side)));
        }
    }
}

// ---- Fitting fingers to a prop ----

/// One finger at rest, from the hand: where its first joint is, and the
/// three bones from there to the fingertip (the avatar's own space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finger {
    pub base: Vec3,
    pub bones: [Vec3; 3],
}

impl Finger {
    /// The three joints and the tip, bent this much.
    fn points(&self, finger: usize, curls: [f32; 3], side: Side) -> [Vec3; 4] {
        let mut out = [self.base; 4];
        let mut turn = Quat::IDENTITY;
        for joint in 0..3 {
            turn *= handrig::finger_turn(finger, curls[joint].clamp(0.0, 1.0) * FULL_BEND, side);
            out[joint + 1] = out[joint] + turn * self.bones[joint];
        }
        out
    }
}

/// The point of a triangle nearest to `p`.
pub(crate) fn nearest_on_triangle(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// Whether the stretch from `a` to `b` passes through the triangle.
fn crosses([t0, t1, t2]: [Vec3; 3], a: Vec3, b: Vec3) -> bool {
    let (e1, e2, d) = (t1 - t0, t2 - t0, b - a);
    let h = d.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-12 {
        return false;
    }
    let s = a - t0;
    let u = s.dot(h) / det;
    let q = s.cross(e1);
    let v = d.dot(q) / det;
    let t = e2.dot(q) / det;
    (0.0..=1.0).contains(&u) && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&t)
}

/// A prop's triangles sorted into a grid of small cells, so a finger bone
/// is only checked against the triangles near it. (A detailed prop, a mouse
/// of 170,000 triangles, took seconds to fit when every check went through
/// all of them.)
pub(crate) struct Surface<'a> {
    triangles: &'a [[Vec3; 3]],
    cell: f32,
    cells: std::collections::HashMap<IVec3, Vec<u32>>,
    /// Triangles too big for the grid (a floor, a desk top): always checked.
    big: Vec<u32>,
}

/// The most cells one triangle (or one check) may cover before it's
/// handled whole instead.
const MOST_CELLS: i64 = 512;

impl<'a> Surface<'a> {
    /// `cell`: about how far a check reaches (a finger's thickness).
    pub(crate) fn new(triangles: &'a [[Vec3; 3]], cell: f32) -> Self {
        let cell = cell.max(1e-4);
        let mut cells: std::collections::HashMap<IVec3, Vec<u32>> = std::collections::HashMap::new();
        let mut big = Vec::new();
        for (i, t) in triangles.iter().enumerate() {
            let (low, high) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            match Self::range(low, high, cell) {
                Some((a, b)) => {
                    for x in a.x..=b.x {
                        for y in a.y..=b.y {
                            for z in a.z..=b.z {
                                cells.entry(IVec3::new(x, y, z)).or_default().push(i as u32);
                            }
                        }
                    }
                }
                None => big.push(i as u32),
            }
        }
        Self { triangles, cell, cells, big }
    }

    /// The cells from `low` to `high`, unless that's too many (or not finite).
    fn range(low: Vec3, high: Vec3, cell: f32) -> Option<(IVec3, IVec3)> {
        let (a, b) = ((low / cell).floor(), (high / cell).floor());
        if !(a.is_finite() && b.is_finite()) || a.abs().max_element() > 1e8 || b.abs().max_element() > 1e8 {
            return None;
        }
        let size = (b - a).as_i64vec3() + 1;
        (size.x * size.y * size.z <= MOST_CELLS).then(|| (a.as_ivec3(), b.as_ivec3()))
    }

    /// Whether a finger bone from `a` to `b`, `thick` around, touches any
    /// of the triangles.
    fn touches(&self, a: Vec3, b: Vec3, thick: f32) -> bool {
        let hits = |&triangle: &[Vec3; 3]| {
            crosses(triangle, a, b)
                || (0..=4).any(|i| {
                    let p = a.lerp(b, i as f32 / 4.0);
                    nearest_on_triangle(p, triangle).distance_squared(p) < thick * thick
                })
        };
        let near = |i: &u32| hits(&self.triangles[*i as usize]);
        if self.big.iter().any(near) {
            return true;
        }
        match Self::range(a.min(b) - thick, a.max(b) + thick, self.cell) {
            Some((low, high)) => (low.x..=high.x).any(|x| {
                (low.y..=high.y).any(|y| {
                    (low.z..=high.z).any(|z| self.cells.get(&IVec3::new(x, y, z)).is_some_and(|c| c.iter().any(near)))
                })
            }),
            // (A check reaching over very many cells: all of them.)
            None => self.triangles.iter().any(hits),
        }
    }
}

/// How finely a joint closes while fitting.
const STEP: f32 = 0.02;

/// Closes one finger onto the triangles: each joint, from the knuckle out,
/// bends until the finger from that joint on touches. A joint that never
/// touches keeps `otherwise`. Also says whether the finger touched at all.
/// (`place` puts the finger's points where the triangles are.)
#[cfg(test)]
pub fn fit_finger(
    finger: usize,
    rest: &Finger,
    side: Side,
    place: impl Fn(Vec3) -> Vec3,
    triangles: &[[Vec3; 3]],
    thick: f32,
    otherwise: [f32; 3],
) -> ([f32; 3], bool) {
    fit_finger_on(finger, rest, side, place, &Surface::new(triangles, thick * 2.0), thick, otherwise)
}

/// `fit_finger`, on triangles already sorted into a grid.
fn fit_finger_on(
    finger: usize,
    rest: &Finger,
    side: Side,
    place: impl Fn(Vec3) -> Vec3,
    surface: &Surface,
    thick: f32,
    otherwise: [f32; 3],
) -> ([f32; 3], bool) {
    let touching = |curls: [f32; 3], from: usize| {
        let points = rest.points(finger, curls, side).map(&place);
        (from..3).any(|bone| surface.touches(points[bone], points[bone + 1], thick))
    };
    let mut curls = [0.0; 3];
    let mut touched = false;
    for joint in 0..3 {
        let mut found = None;
        let mut bend = 0.0;
        while bend <= 1.0 + 1e-4 {
            curls[joint] = bend;
            if touching(curls, joint) {
                found = Some(bend);
                break;
            }
            bend += STEP;
        }
        match found {
            Some(bend) => {
                curls[joint] = bend;
                touched = true;
            }
            // (Nothing there to close on: as it was, not a fist.)
            None => curls[joint] = otherwise[joint],
        }
    }
    (curls, touched)
}

/// A hand's fingers at rest, measured from the hand, in the avatar's own
/// space (`rest_of` gives a bone's place there, from the hand).
pub(crate) fn fingers_at_rest(side: Side, rest_of: impl Fn(BoneName) -> Option<Vec3>) -> [Option<Finger>; 5] {
    let (_, finger_bones) = arm_bones(side);
    let mut fingers = [None; 5];
    for (finger, names) in finger_bones.into_iter().enumerate() {
        let (Some(a), Some(b), Some(c)) = (rest_of(names[0]), rest_of(names[1]), rest_of(names[2])) else {
            continue;
        };
        // (The last bone's end isn't in the file: about as long again.)
        fingers[finger] = Some(Finger {
            base: a,
            bones: [b - a, c - b, (c - b) * 0.8],
        });
    }
    fingers
}

/// How long a hand is, wrist to the furthest fingertip.
pub(crate) fn hand_length(fingers: &[Option<Finger>; 5]) -> f32 {
    fingers
        .iter()
        .flatten()
        .map(|f| (f.base + f.bones[0] + f.bones[1] + f.bones[2]).length())
        .fold(0.0, f32::max)
}

/// Closes a whole hand onto the triangles (see `fit_finger`); `length` is
/// the hand's, where the triangles are. Also says how many fingers touch.
pub(crate) fn fit_hand(
    fingers: &[Option<Finger>; 5],
    side: Side,
    place: impl Fn(Vec3) -> Vec3 + Copy,
    triangles: &[[Vec3; 3]],
    length: f32,
    was: Curls,
) -> (Curls, usize) {
    let mut curls = was;
    let mut touching = 0;
    let surface = Surface::new(triangles, length * 0.09);
    for (finger, rest) in fingers.iter().enumerate() {
        let Some(rest) = rest else { continue };
        // (The thumb is thicker.)
        let thick = length * if finger == 0 { 0.06 } else { 0.045 };
        let (fitted, touched) = fit_finger_on(finger, rest, side, place, &surface, thick, was[finger]);
        curls[finger] = fitted;
        touching += usize::from(touched);
    }
    (curls, touching)
}

/// "Fit fingers", asked for by the interface, and how the last one went.
#[derive(Resource, Default)]
pub struct GripFit {
    /// The prop (by id) and the hand to fit.
    pub request: Option<(u64, Side)>,
    /// What came of the last one, to show under the button.
    pub result: Option<(u64, Side, String)>,
}

/// Everything a prop is made of: itself and what's under it, but not other
/// props that sit on it (`is_prop` tells those).
pub(crate) fn parts(prop: Entity, children: &Query<&Children>, is_prop: &dyn Fn(Entity) -> bool) -> Vec<Entity> {
    let mut out = vec![prop];
    let mut next = 0;
    while let Some(&entity) = out.get(next) {
        next += 1;
        if let Ok(under) = children.get(entity) {
            out.extend(under.iter().filter(|e| !is_prop(*e)));
        }
    }
    out
}

/// A prop's surface as triangles, where the scene has it now. Only those
/// within `reach` of `near` (the others can't be touched anyway), and only
/// its own: not those of other props on it.
pub(crate) fn surface(
    prop: Entity,
    near: Vec3,
    reach: f32,
    children: &Query<&Children>,
    is_prop: &dyn Fn(Entity) -> bool,
    meshes_of: &Query<(&Mesh3d, &GlobalTransform)>,
    meshes: &Assets<Mesh>,
) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    for entity in parts(prop, children, is_prop) {
        let Ok((mesh, place)) = meshes_of.get(entity) else {
            continue;
        };
        let Some(mesh) = meshes.get(&mesh.0) else {
            continue;
        };
        let Some(VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            continue;
        };
        let at = |i: usize| positions.get(i).map(|p| place.transform_point(Vec3::from_array(*p)));
        let mut add = |i: [usize; 3]| {
            if let (Some(a), Some(b), Some(c)) = (at(i[0]), at(i[1]), at(i[2])) {
                let (low, high) = (a.min(b).min(c), a.max(b).max(c));
                if near.clamp(low, high).distance(near) <= reach {
                    out.push([a, b, c]);
                }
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

/// Developer check: `SNAPERA_TEST_FIT=left` (or `right`) fits that hand to
/// the first prop a few seconds in, as the button would.
fn test_fit(time: Res<Time>, settings: Res<AppSettings>, mut fit: ResMut<GripFit>, mut done: Local<bool>) {
    if *done || time.elapsed_secs() < 10.0 {
        return;
    }
    *done = true;
    let side = match std::env::var("SNAPERA_TEST_FIT").as_deref() {
        Ok("left") => Side::Left,
        Ok("right") => Side::Right,
        _ => return,
    };
    if let Some(prop) = settings.props.first() {
        fit.request = Some((prop.id, side));
    }
}

#[allow(clippy::too_many_arguments)]
fn fit_fingers(
    mut fit: ResMut<GripFit>,
    mut settings: ResMut<AppSettings>,
    props: Query<(Entity, &Prop)>,
    children: Query<&Children>,
    meshes_of: Query<(&Mesh3d, &GlobalTransform)>,
    meshes: Res<Assets<Mesh>>,
    bones: Query<(&HumanBone, &GlobalTransform)>,
    avatars: Query<&Avatar>,
) {
    let Some((id, side)) = fit.request.take() else {
        return;
    };
    let mut say = |text: &str| fit.result = Some((id, side, text.to_owned()));
    let Some(index) = settings.props.iter().position(|p| p.id == id) else {
        return;
    };
    let Some((prop, _)) = props.iter().find(|(_, p)| p.id() == id) else {
        return say("The prop isn't in the scene yet.");
    };
    let (arm, _) = arm_bones(side);
    let bone = |name: BoneName| bones.iter().find(|(b, _)| b.name == name);
    let Some((hand, hand_place)) = bone(arm[2]) else {
        return say("The avatar has no hand bone on that side.");
    };
    let facing = avatars.get(hand.root).map_or(Quat::IDENTITY, |a| a.facing);
    // From the avatar's own space at rest (measured from the hand) to where
    // the hand is in the scene now.
    let hand_rest = hand.rest_matrix.w_axis.truncate();
    let to_hand = hand.rest_in_root.inverse() * facing.inverse();
    let scale = hand.scale_in_root.max(1e-5);
    let place = |v: Vec3| hand_place.transform_point(to_hand * v / scale);
    let fingers = fingers_at_rest(side, |name| bone(name).map(|(b, _)| facing * (b.rest_matrix.w_axis.truncate() - hand_rest)));
    if fingers.iter().all(Option::is_none) {
        return say("The avatar has no finger bones on that hand.");
    }
    // How big the hand is in the scene: nothing further than two hands
    // away matters.
    let length = place(Vec3::X * hand_length(&fingers)).distance(hand_place.translation());
    let triangles = surface(prop, hand_place.translation(), length * 2.0, &children, &|e| props.contains(e), &meshes_of, &meshes);
    if triangles.is_empty() {
        return say("The prop is out of the hand's reach: move it under the fingers first.");
    }
    let was = match side {
        Side::Left => settings.props[index].grips.left,
        Side::Right => settings.props[index].grips.right,
    }
    .unwrap_or(Preset::Flat.curls());
    let (curls, touching) = fit_hand(&fingers, side, place, &triangles, length, was);
    let grips = &mut settings.props[index].grips;
    match side {
        Side::Left => grips.left = Some(curls),
        Side::Right => grips.right = Some(curls),
    }
    info!("Fit fingers ({side:?}): {curls:?}");
    say(&match touching {
        0 => "No finger reached the prop: move it under the fingers, then fit again.".to_owned(),
        1 => "1 finger rests on it. Fingers that didn't reach it are as they were.".to_owned(),
        5 => "All five fingers rest on it.".to_owned(),
        n => format!("{n} fingers rest on it. Fingers that didn't reach it are as they were."),
    });
}

pub struct GripPlugin;

impl Plugin for GripPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GripFit>()
            .add_systems(Update, test_fit)
            .add_systems(PostUpdate, fit_fingers.after(TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finger pointing along +X from the hand (a left hand's, at rest).
    fn finger() -> Finger {
        Finger {
            base: Vec3::new(0.09, 0.0, 0.0),
            bones: [Vec3::X * 0.04, Vec3::X * 0.025, Vec3::X * 0.02],
        }
    }

    /// A big square, flat, at this height.
    fn floor(y: f32) -> Vec<[Vec3; 3]> {
        let c = |x: f32, z: f32| Vec3::new(x, y, z);
        vec![[c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0)], [c(-1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)]]
    }

    #[test]
    fn ready_made_grips_are_told_apart() {
        for preset in Preset::ALL {
            assert_eq!(Preset::of(&preset.curls()), Some(preset));
            assert!(preset.curls().iter().flatten().all(|c| (0.0..=1.0).contains(c)));
        }
        let mut own = Preset::Mouse.curls();
        own[1][0] = 0.6;
        assert_eq!(Preset::of(&own), None);
        // A handle closes the fingers further than a mouse does.
        assert!(Preset::Handle.curls()[2][0] > Preset::Mouse.curls()[2][0]);
    }

    #[test]
    fn a_grip_turns_every_finger_bone_of_its_hand() {
        let mut out = Vec::new();
        turns(&Preset::Handle.curls(), Side::Left, &mut out);
        assert_eq!(out.len(), 15);
        assert!(out.iter().all(|(bone, _)| format!("{bone:?}").starts_with("Left")));
        // The index finger closes toward the palm (down, for a hand held
        // palm down).
        let (_, turn) = out.iter().find(|(bone, _)| *bone == BoneName::LeftIndexProximal).unwrap();
        assert!((*turn * Vec3::X).y < -0.5);
        // Flat: nothing turns.
        out.clear();
        turns(&Preset::Flat.curls(), Side::Right, &mut out);
        assert!(out.iter().all(|(_, turn)| turn.angle_between(Quat::IDENTITY) < 1e-5));
    }

    #[test]
    fn finds_the_nearest_point_of_a_triangle() {
        let t = [Vec3::ZERO, Vec3::X, Vec3::Z];
        // Above the inside, off a corner, and off an edge.
        assert!((nearest_on_triangle(Vec3::new(0.2, 1.0, 0.2), t) - Vec3::new(0.2, 0.0, 0.2)).length() < 1e-6);
        assert!((nearest_on_triangle(Vec3::new(-1.0, 0.5, -1.0), t) - Vec3::ZERO).length() < 1e-6);
        assert!((nearest_on_triangle(Vec3::new(0.5, 0.0, -2.0), t) - Vec3::new(0.5, 0.0, 0.0)).length() < 1e-6);
        assert!(crosses(t, Vec3::new(0.2, 1.0, 0.2), Vec3::new(0.2, -1.0, 0.2)));
        assert!(!crosses(t, Vec3::new(0.2, 1.0, 0.2), Vec3::new(0.2, 0.5, 0.2)));
        assert!(!crosses(t, Vec3::new(2.0, 1.0, 2.0), Vec3::new(2.0, -1.0, 2.0)));
    }

    #[test]
    fn fingers_close_until_they_touch() {
        let rest = finger();
        let thick = 0.008;
        let same = |v: Vec3| v;
        // A surface a little under the hand: the finger comes down onto it
        // and stops there, well short of a fist.
        let (curls, touched) = fit_finger(1, &rest, Side::Left, same, &floor(-0.03), thick, [0.5; 3]);
        assert!(touched);
        assert!(curls[0] > 0.05 && curls[0] < 0.7, "{curls:?}");
        let tip = rest.points(1, curls, Side::Left);
        // Nothing of it is under the surface, and some of it is on it.
        assert!(tip.iter().all(|p| p.y > -0.03 - 1e-3), "{tip:?}");
        assert!(tip.iter().any(|p| p.y < -0.03 + thick + 0.01), "{tip:?}");
        // A surface further down takes more bending.
        let (deeper, _) = fit_finger(1, &rest, Side::Left, same, &floor(-0.05), thick, [0.5; 3]);
        assert!(deeper[0] > curls[0], "{deeper:?} {curls:?}");
        // Nothing within reach: the finger stays as it was.
        let (kept, touched) = fit_finger(1, &rest, Side::Left, same, &floor(-0.5), thick, [0.3, 0.4, 0.5]);
        assert!(!touched);
        assert_eq!(kept, [0.3, 0.4, 0.5]);
        // Already lying on it: it stays straight.
        let (lying, touched) = fit_finger(1, &rest, Side::Left, same, &floor(-0.004), thick, [0.5; 3]);
        assert!(touched);
        assert_eq!(lying, [0.0; 3]);
        // The right hand's finger (pointing the other way) does the same.
        let right = Finger {
            base: -rest.base,
            bones: rest.bones.map(|b| -b),
        };
        let (mirrored, _) = fit_finger(1, &right, Side::Right, same, &floor(-0.03), thick, [0.5; 3]);
        assert_eq!(mirrored, curls);
    }

    #[test]
    fn a_finger_wraps_around_something_round() {
        // A bar under the first bone of the finger: the knuckle closes onto
        // it, then the outer joints carry on around it.
        let rest = finger();
        let mut bar = Vec::new();
        let (cx, cy, r) = (0.11, -0.03, 0.012);
        for i in 0..16 {
            let at = |k: i32, z: f32| {
                let a = k as f32 / 16.0 * std::f32::consts::TAU;
                Vec3::new(cx + r * a.cos(), cy + r * a.sin(), z)
            };
            bar.push([at(i, -0.1), at(i + 1, -0.1), at(i + 1, 0.1)]);
            bar.push([at(i, -0.1), at(i + 1, 0.1), at(i, 0.1)]);
        }
        let (curls, touched) = fit_finger(1, &rest, Side::Left, |v| v, &bar, 0.008, [0.0; 3]);
        assert!(touched);
        assert!(curls[0] > 0.05, "{curls:?}");
        assert!(curls[1] > 0.2 || curls[2] > 0.2, "{curls:?}");
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((fit_fingers, test_fit));
    }

    /// Small triangles scattered through a box, the way a detailed prop has
    /// them (`n` of them, about `size` across each).
    fn scattered(n: usize, size: f32) -> Vec<[Vec3; 3]> {
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        (0..n)
            .map(|_| {
                let at = Vec3::new(next() * 0.15 + 0.05, next() * 0.04 - 0.05, next() * 0.07 - 0.035);
                [at, at + Vec3::new(size, 0.0, next() * size), at + Vec3::new(0.0, next() * size, size)]
            })
            .collect()
    }

    #[test]
    fn the_grid_agrees_with_checking_every_triangle() {
        let triangles = scattered(3000, 0.004);
        let surface = Surface::new(&triangles, 0.016);
        let brute = |a: Vec3, b: Vec3, thick: f32| {
            triangles.iter().any(|&t| {
                crosses(t, a, b)
                    || (0..=4).any(|i| {
                        let p = a.lerp(b, i as f32 / 4.0);
                        nearest_on_triangle(p, t).distance_squared(p) < thick * thick
                    })
            })
        };
        let mut checked = [0, 0];
        for i in 0..400 {
            let f = i as f32;
            let a = Vec3::new(0.12 + (f * 0.37).sin() * 0.08, (f * 0.11).cos() * 0.06 - 0.01, (f * 0.23).sin() * 0.05);
            let b = a + Vec3::new((f * 0.7).cos(), (f * 0.3).sin(), (f * 0.5).cos()) * 0.03;
            let thick = 0.002 + (i % 5) as f32 * 0.002;
            let want = brute(a, b, thick);
            assert_eq!(surface.touches(a, b, thick), want, "check {i}");
            checked[usize::from(want)] += 1;
        }
        // (Both answers came up plenty.)
        assert!(checked[0] > 40 && checked[1] > 40, "{checked:?}");
    }

    #[test]
    fn a_detailed_prop_fits_quickly() {
        // A mouse of 170,000 triangles, like the one that froze the app for
        // seconds on every turn.
        let triangles = scattered(170_000, 0.001);
        let rest = finger();
        let fingers = [Some(rest), Some(rest), Some(rest), Some(rest), Some(rest)];
        let start = std::time::Instant::now();
        let (_, touching) = fit_hand(&fingers, Side::Left, |v| v, &triangles, 0.18, [[0.3; 3]; 5]);
        let took = start.elapsed();
        assert!(touching > 0);
        assert!(took.as_secs_f32() < 1.0, "took {took:?}");
    }
}
