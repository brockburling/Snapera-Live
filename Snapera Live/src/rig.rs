//! Moves the avatar's bones and face.
//!
//! Every humanoid bone gets a rotation made of three parts, all expressed in
//! the avatar's own space (it faces the camera along +Z):
//! - the quick pose sliders (arms down, elbows, lean...),
//! - the bone editor's per-bone values,
//! - for the neck and head, the tracked head turn.
//!
//! The face uses the VRM "A"/"aa" expression for the mouth and "Blink" (or
//! "Blink_L"/"Blink_R") for the eyes, read from the avatar file's JSON and
//! applied as glTF morph target weights, because bevy_vrm does not expose VRM
//! expressions.
//!
//! Keys: C recalibrates the neutral pose, T turns face tracking on and off.

use std::collections::BTreeMap;

use bevy::mesh::morph::MorphWeights;
use bevy::prelude::*;
use bevy_vrm::BoneName;
use std::collections::HashMap;
use serde_json::Value;

use crate::avatar::{self, Avatar, CurrentAvatar};
use crate::persist::AppSettings;
use crate::mic::Mic;
use crate::settings::{MouthShape, PoseSettings, TrackingSettings, VoiceMode, VoiceSettings};
use crate::voice::{self, VOWELS};
use crate::handrig::{self, ArmRest, Side};
use crate::tracking::{FacePose, TrackerShared};

/// Share of the head turn done by the neck; the head bone does the rest.
const NECK_SHARE: f32 = 0.4;
/// How quickly the avatar returns to neutral when the face is lost (per second).
const RETURN_RATE: f32 = 4.0;

/// The face tracker, shared with the capture and tracking threads.
#[derive(Resource, Clone)]
pub struct Tracking(pub TrackerShared);

pub struct RigPlugin;

impl Plugin for RigPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DisplayedPose>()
            .init_resource::<AvatarBones>()
            .init_resource::<FaceLevels>()
            .init_resource::<ShownVoice>()
            .init_resource::<ShownHands>()
            .add_systems(Startup, wake_on_tracking)
            .add_systems(
                Update,
                (
                    tracking_keys,
                    load_expressions,
                    find_bones,
                    (follow_tracking, follow_voice, follow_hands, pose_bones.in_set(BonesPosed), crate::remote::apply_bones.in_set(BonesPosed), crate::animation::apply.in_set(BonesPosed), pose_expressions, crate::faceshapes::preview_shape)
                        .chain(),
                )
                    .chain(),
            )
            .init_resource::<crate::faceshapes::FaceShapes>()
            .init_resource::<crate::faceshapes::ShapePreview>()
            .init_resource::<crate::faceshapes::FaceTest>();
    }
}

/// Draws a new frame as soon as the tracker has a new result, instead of
/// waiting for the next scheduled frame. This cuts up to a frame of delay.
fn wake_on_tracking(
    proxy: Option<Res<bevy::winit::EventLoopProxyWrapper>>,
    tracking: Res<Tracking>,
) {
    let Some(proxy) = proxy else { return };
    let proxy = (**proxy).clone();
    tracking.0.set_waker(move || {
        let _ = proxy.send_event(bevy::winit::WinitUserEvent::WakeUp);
    });
}

/// The pose currently shown, eased toward the newest tracking result.
#[derive(Resource, Default)]
struct DisplayedPose(FacePose);

/// Humanoid bones of the current avatar, by name ("Head", "LeftUpperArm"...).
#[derive(Resource, Default)]
pub struct AvatarBones {
    pub by_name: BTreeMap<String, Entity>,
}

impl AvatarBones {
    pub fn names(&self) -> Vec<String> {
        self.by_name.keys().cloned().collect()
    }
}

/// Where the avatar's bones are posed each frame (and how far hands slid
/// props said): what follows the bones runs after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct BonesPosed;

/// A humanoid bone with its rest pose.
#[derive(Component)]
pub(crate) struct HumanBone {
    pub(crate) name: BoneName,
    /// Rotation relative to the parent bone at rest.
    pub(crate) rest_local: Quat,
    /// Where it sits at rest, from its parent.
    pub(crate) rest_at: Vec3,
    /// Rotation relative to the avatar root at rest.
    pub(crate) rest_in_root: Quat,
    /// Uniform scale relative to the avatar root (some exporters scale bones).
    pub(crate) scale_in_root: f32,
    /// Full rest transform relative to the avatar root.
    pub(crate) rest_matrix: Mat4,
    /// The avatar root it belongs to.
    pub(crate) root: Entity,
}

/// Every humanoid bone, in the order the VRM spec lists them.
#[cfg(test)]
const ALL_BONES: [BoneName; 55] = [
    BoneName::Hips,
    BoneName::Spine,
    BoneName::Chest,
    BoneName::UpperChest,
    BoneName::Neck,
    BoneName::Head,
    BoneName::LeftEye,
    BoneName::RightEye,
    BoneName::Jaw,
    BoneName::LeftShoulder,
    BoneName::LeftUpperArm,
    BoneName::LeftLowerArm,
    BoneName::LeftHand,
    BoneName::RightShoulder,
    BoneName::RightUpperArm,
    BoneName::RightLowerArm,
    BoneName::RightHand,
    BoneName::LeftUpperLeg,
    BoneName::LeftLowerLeg,
    BoneName::LeftFoot,
    BoneName::LeftToes,
    BoneName::RightUpperLeg,
    BoneName::RightLowerLeg,
    BoneName::RightFoot,
    BoneName::RightToes,
    BoneName::LeftThumbProximal,
    BoneName::LeftThumbIntermediate,
    BoneName::LeftThumbDistal,
    BoneName::LeftIndexProximal,
    BoneName::LeftIndexIntermediate,
    BoneName::LeftIndexDistal,
    BoneName::LeftMiddleProximal,
    BoneName::LeftMiddleIntermediate,
    BoneName::LeftMiddleDistal,
    BoneName::LeftRingProximal,
    BoneName::LeftRingIntermediate,
    BoneName::LeftRingDistal,
    BoneName::LeftLittleProximal,
    BoneName::LeftLittleIntermediate,
    BoneName::LeftLittleDistal,
    BoneName::RightThumbProximal,
    BoneName::RightThumbIntermediate,
    BoneName::RightThumbDistal,
    BoneName::RightIndexProximal,
    BoneName::RightIndexIntermediate,
    BoneName::RightIndexDistal,
    BoneName::RightMiddleProximal,
    BoneName::RightMiddleIntermediate,
    BoneName::RightMiddleDistal,
    BoneName::RightRingProximal,
    BoneName::RightRingIntermediate,
    BoneName::RightRingDistal,
    BoneName::RightLittleProximal,
    BoneName::RightLittleIntermediate,
    BoneName::RightLittleDistal,
];

/// "LeftUpperArm" style name of a bone, used in the settings file and the UI.
pub fn bone_name(bone: BoneName) -> String {
    format!("{bone:?}")
}

#[cfg(test)]
fn bone_from_name(name: &str) -> Option<BoneName> {
    ALL_BONES.into_iter().find(|b| bone_name(*b) == name)
}

fn tracking_keys(
    keys: Res<ButtonInput<KeyCode>>,
    tracking: Res<Tracking>,
    mut settings: ResMut<AppSettings>,
    typing: Option<Res<crate::ui::Typing>>,
) {
    // Letters typed into a text box aren't shortcuts.
    if typing.is_some_and(|t| t.0) || crate::shortcuts::recording() {
        return;
    }
    if keys.just_pressed(KeyCode::KeyC) {
        tracking.0.request_recalibration();
    }
    if keys.just_pressed(KeyCode::KeyT) {
        settings.tracking.enabled = !settings.tracking.enabled;
        info!(
            "Face tracking {}",
            if settings.tracking.enabled {
                "on"
            } else {
                "off"
            }
        );
    }
}

/// Records the rest pose of each humanoid bone once the avatar has spawned.
fn find_bones(
    mut commands: Commands,
    new_bones: Query<(Entity, &BoneName), Without<HumanBone>>,
    all_bones: Query<(Entity, &HumanBone)>,
    transforms: Query<(&Transform, Option<&ChildOf>)>,
    avatars: Query<(), With<Avatar>>,
    mut registry: ResMut<AvatarBones>,
) {
    // Forget bones of an avatar that was removed.
    if registry.by_name.values().any(|e| !all_bones.contains(*e)) {
        registry.by_name.retain(|_, e| all_bones.contains(*e));
    }
    for (entity, name) in &new_bones {
        let Ok((transform, _)) = transforms.get(entity) else {
            continue;
        };
        // Wait until the bone is attached under the avatar root.
        let Some((rest_in_root, scale_in_root, rest_matrix, root)) =
            rotation_in_root(entity, &transforms, &avatars)
        else {
            continue;
        };
        commands.entity(entity).insert(HumanBone {
            name: *name,
            rest_local: transform.rotation,
            rest_at: transform.translation,
            rest_in_root,
            scale_in_root,
            rest_matrix,
            root,
        });
        // Props and cutouts follow the bones by name.
        registry.by_name.insert(bone_name(*name), entity);
    }
}

/// Rotation of `entity` relative to the avatar root, from the local transforms
/// of it and its ancestors, and the root. None if it isn't under an avatar yet.
fn rotation_in_root(
    entity: Entity,
    transforms: &Query<(&Transform, Option<&ChildOf>)>,
    avatars: &Query<(), With<Avatar>>,
) -> Option<(Quat, f32, Mat4, Entity)> {
    let mut rotation = Quat::IDENTITY;
    let mut scale = 1.0;
    let mut matrix = Mat4::IDENTITY;
    let mut current = entity;
    loop {
        let (transform, parent) = transforms.get(current).ok()?;
        rotation = transform.rotation * rotation;
        scale *= transform.scale.x;
        matrix = transform.to_matrix() * matrix;
        let parent = parent?.parent();
        if avatars.contains(parent) {
            return Some((rotation, scale, matrix, parent));
        }
        current = parent;
    }
}

/// How often a held test face swings (seconds; see `test_face`).
static SWING: std::sync::Mutex<f32> = std::sync::Mutex::new(0.0);

/// Developer check: a face held a given way without a camera, as in
/// `SNAPERA_TEST_FACE="brow=1,smile=1,gaze_x=-1,yaw=0.3"` (anything left
/// out is at rest), to see what an avatar does with it.
fn test_face() -> Option<FacePose> {
    use std::sync::OnceLock;
    static FACE: OnceLock<Option<FacePose>> = OnceLock::new();
    (*FACE.get_or_init(|| {
        let text = std::env::var("SNAPERA_TEST_FACE").ok()?;
        let mut face = FacePose::default();
        for part in text.split(',') {
            let (name, value) = part.split_once('=')?;
            let value: f32 = value.trim().parse().ok()?;
            match name.trim() {
                "yaw" => face.yaw = value,
                "pitch" => face.pitch = value,
                "roll" => face.roll = value,
                "mouth" => face.mouth_open = value,
                "blink" => (face.blink_left, face.blink_right) = (value, value),
                "brow" => (face.brow_left, face.brow_right) = (value, value),
                "smile" => face.smile = value,
                "wide" => face.mouth_wide = value,
                "gaze_x" => face.gaze_x = value,
                "gaze_y" => face.gaze_y = value,
                "shift" => face.body_shift = value,
                "near" => face.body_near = value,
                "skew" => face.more.smile_skew = value,
                // (Any of the finer face by its name: "mouthFrownLeft=1".)
                fine if crate::face_more::named(fine).is_some_and(|i| crate::face_more::NAMES[i].eq_ignore_ascii_case(fine)) => {
                    face.more.fine[crate::face_more::named(fine)?] = value;
                }
                // (Swings the head's turns to and fro, once in this many
                // seconds: to see what sways.)
                "swing" => *SWING.lock().unwrap_or_else(|p| p.into_inner()) = value,
                _ => return None,
            }
        }
        Some(face)
    }))
    .map(|mut face| {
        let every = *SWING.lock().unwrap_or_else(|p| p.into_inner());
        if every > 0.0 {
            static START: OnceLock<std::time::Instant> = OnceLock::new();
            let turn = (START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32() / every * std::f32::consts::TAU).sin();
            (face.yaw, face.pitch, face.roll) = (face.yaw * turn, face.pitch * turn, face.roll * turn);
        }
        face
    })
}

/// Eases the displayed pose toward the newest tracking result, or back to
/// neutral when no face is tracked.
fn follow_tracking(
    time: Res<Time>,
    tracking: Res<Tracking>,
    settings: Res<AppSettings>,
    remote: Res<crate::remote::Remote>,
    mut shown: ResMut<DisplayedPose>,
) {
    let mut state = tracking.0.state();
    // A face tracked by another program or a phone (see `remote`) comes
    // before the webcam's while it arrives.
    if let Some(face) = remote.face_for(&settings.remote) {
        state.pose = face;
        state.tracking = true;
    }
    // Smoothing 0 follows almost instantly; 1 is slow and soft.
    let follow_rate = 40.0 - 35.0 * settings.tracking.smoothing.clamp(0.0, 1.0);
    let tracked = state.tracking && settings.tracking.enabled;
    let t = &settings.tracking;
    let idle = !tracked && t.idle_away;
    let (target, rate) = if let Some(face) = test_face() {
        (face, follow_rate)
    } else if tracked {
        (state.pose, follow_rate)
    } else if idle {
        // Not frozen while you're away: see `idle`.
        (crate::idle::face(time.elapsed_secs(), t.idle_strength.clamp(0.0, 2.0)), RETURN_RATE)
    } else {
        (FacePose::default(), RETURN_RATE)
    };
    ease(&mut shown.0, target, rate, tracked, time.delta_secs());
    if idle && test_face().is_none() {
        // (A blink is quicker than easing: it's shown as it is.)
        shown.0.blink_left = shown.0.blink_left.max(target.blink_left);
        shown.0.blink_right = shown.0.blink_right.max(target.blink_right);
    }
}

/// One of the avatar's arms as your hand moves it, eased.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShownHand {
    /// How much the tracked hand has taken over from the pose, 0 to 1.
    weight: f32,
    /// The wrist from the shoulder, in arm lengths (see `handrig`).
    target: Vec3,
    /// How the hand is turned from its rest pose.
    palm: Quat,
    /// Finger bends, radians.
    curls: [[f32; 3]; 5],
    /// The forearm's twist as last shown (none: the hand was just seen).
    /// See `handrig::wrist_held_within_limits`.
    twist: Option<f32>,
    /// How long ago the hand was last seen, seconds.
    unseen: f32,
}

impl Default for ShownHand {
    fn default() -> Self {
        Self {
            weight: 0.0,
            target: Vec3::ZERO,
            palm: Quat::IDENTITY,
            curls: [[0.0; 3]; 5],
            twist: None,
            unseen: 0.0,
        }
    }
}

/// The avatar's left and right arms, from hand tracking.
#[derive(Resource, Default)]
pub(crate) struct ShownHands([ShownHand; 2]);

const SIDES: [Side; 2] = [Side::Left, Side::Right];
/// How quickly an arm follows its hand, and how quickly the hand takes over
/// from the pose and gives back to it (per second).
const HAND_FOLLOW_RATE: f32 = 16.0;
/// How much of that rate a hand's distance from the camera follows at.
const HAND_DEPTH_SHARE: f32 = 0.4;
const HAND_TAKE_RATE: f32 = 5.0;
const HAND_RELEASE_RATE: f32 = 2.5;
/// How long an arm stays where it is after its hand is lost, before it
/// goes back to the pose. Tracking drops a hand for a moment now and then
/// (at the edge of the picture, crossing the other hand, a blurred frame);
/// let go at once, the arm started down and was snatched back.
const HAND_HOLD_SECS: f32 = 0.45;
/// The fastest a hand turns (radians per second): two full turns a second.
const HAND_TURN_MOST: f32 = 12.0;

/// Eases the avatar's arms toward your tracked hands. The avatar mirrors
/// you: your right hand moves its left arm.
fn follow_hands(
    time: Res<Time>,
    tracking: Res<Tracking>,
    settings: Res<AppSettings>,
    remote: Res<crate::remote::Remote>,
    mut shown: ResMut<ShownHands>,
    mut watch: Local<HandWatch>,
) {
    let t = &settings.tracking;
    // A headset's controllers are hands too, whatever the webcam's switch.
    let vr_hands = if settings.remote.steamvr { remote.hands() } else { None };
    let on = (t.hands && t.enabled) || vr_hands.is_some();
    if !on && shown.0.iter().all(|h| h.weight == 0.0) && test_hand(0).or(test_hand(1)).is_none() {
        return;
    }
    let mut state = tracking.0.state();
    if let Some(hands) = vr_hands {
        state.hands = hands;
    }
    let dt = time.delta_secs();
    watch.note(&state.hands, time.elapsed_secs());
    for (arm, side) in SIDES.into_iter().enumerate() {
        // The avatar's left arm (0) follows your right hand (1).
        let hand = state.hands[1 - arm].filter(|_| on).or(test_hand(arm));
        ease_hand(&mut shown.0[arm], hand.as_ref(), side, &handrig::HandFit::of(t), dt);
    }
}

/// Notes in the log about what hand tracking hands over, to tell what went
/// on when arms are seen to jump: how many hands there are when that
/// changes, a hand that's suddenly somewhere else, and two hands given as
/// being in nearly the same place (one hand taken for both).
#[derive(Default)]
pub(crate) struct HandWatch {
    last: [Option<[f32; 3]>; 2],
    close_noted: f32,
}

impl HandWatch {
    fn note(&mut self, hands: &[Option<crate::hands::HandPose>; 2], now: f32) {
        let places = hands.map(|h| h.map(|h| [h.offset[0], h.offset[1], h.depth]));
        let seen = |p: &[Option<[f32; 3]>; 2]| [p[0].is_some(), p[1].is_some()];
        if seen(&places) != seen(&self.last) {
            info!("Hands: now seen (your left, your right) {:?}, at {:?}", seen(&places), places);
        }
        for (which, (was, is)) in self.last.iter().zip(&places).enumerate() {
            if let (Some(was), Some(is)) = (was, is) {
                let moved = (was[0] - is[0]).hypot(was[1] - is[1]);
                if moved > 0.8 {
                    info!("Hands: hand {which} jumped {moved:.2} face widths in one frame, {was:?} to {is:?}; the other: {:?}", places[1 - which]);
                }
            }
        }
        if let [Some(a), Some(b)] = places {
            let apart = (a[0] - b[0]).hypot(a[1] - b[1]);
            if apart < 0.9 && now - self.close_noted > 0.5 {
                self.close_noted = now;
                info!("Hands: the two are {apart:.2} face widths apart: {a:?} and {b:?}");
            }
        }
        self.last = places;
    }
}

/// Developer check: a hand held somewhere without a camera, as in
/// `SNAPERA_TEST_HAND="1,2.0,2.5,0.9"`: the avatar's arm (0 left, 1 right),
/// then the hand's place as tracking gives it (across and down from the
/// face in face widths, and its depth).
fn test_hand(arm: usize) -> Option<crate::hands::HandPose> {
    use std::sync::OnceLock;
    static HAND: OnceLock<Option<(usize, crate::hands::HandPose)>> = OnceLock::new();
    let (for_arm, hand) = (*HAND.get_or_init(|| {
        let text = std::env::var("SNAPERA_TEST_HAND").ok()?;
        let parts: Vec<f32> = text.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        let &[arm, x, y, depth] = parts.as_slice() else { return None };
        let hand = crate::hands::HandPose {
            offset: [x, y],
            depth,
            joints: [[0.0; 3]; crate::hands::JOINTS],
        };
        Some((arm as usize, hand))
    }))?;
    (for_arm == arm).then_some(hand)
}

fn ease_hand(shown: &mut ShownHand, hand: Option<&crate::hands::HandPose>, side: Side, fit: &handrig::HandFit, dt: f32) {
    let Some(hand) = hand else {
        shown.unseen += dt;
        if shown.unseen < HAND_HOLD_SECS {
            return;
        }
        shown.weight += (0.0 - shown.weight) * (1.0 - (-HAND_RELEASE_RATE * dt).exp());
        if shown.weight < 1e-3 {
            shown.weight = 0.0;
        }
        return;
    };
    shown.unseen = 0.0;
    let target = handrig::wrist_target(hand, side, fit);
    let palm = handrig::palm_turn(&hand.joints, side).unwrap_or(shown.palm);
    let curls = handrig::curls(&hand.joints, side);
    // Just appeared: start from where it is, not from where it last was.
    let k = if shown.weight < 0.02 { 1.0 } else { 1.0 - (-HAND_FOLLOW_RATE * dt).exp() };
    if shown.weight < 0.02 {
        shown.twist = None;
    }
    // Toward and away from the camera is the least sure part of what a
    // webcam tells (it's judged from how big the hand looks), so it
    // follows more slowly than across and up and down.
    let k_depth = if shown.weight < 0.02 { 1.0 } else { 1.0 - (-HAND_FOLLOW_RATE * HAND_DEPTH_SHARE * dt).exp() };
    shown.target += (target - shown.target) * Vec3::new(k, k, k_depth);
    shown.palm = if shown.weight < 0.02 { palm } else { handrig::turn_toward(shown.palm, palm, k, HAND_TURN_MOST * dt) };
    for (s, c) in shown.curls.iter_mut().flatten().zip(curls.iter().flatten()) {
        *s += (c - *s) * k;
    }
    shown.weight += (1.0 - shown.weight) * (1.0 - (-HAND_TAKE_RATE * dt).exp());
}

/// The bones of one arm, from the shoulder out, and its fingers (thumb
/// first; each: knuckle, middle, last bone).
pub(crate) fn arm_bones(side: Side) -> ([BoneName; 3], [[BoneName; 3]; 5]) {
    use BoneName::*;
    match side {
        Side::Left => (
            [LeftUpperArm, LeftLowerArm, LeftHand],
            [
                [LeftThumbProximal, LeftThumbIntermediate, LeftThumbDistal],
                [LeftIndexProximal, LeftIndexIntermediate, LeftIndexDistal],
                [LeftMiddleProximal, LeftMiddleIntermediate, LeftMiddleDistal],
                [LeftRingProximal, LeftRingIntermediate, LeftRingDistal],
                [LeftLittleProximal, LeftLittleIntermediate, LeftLittleDistal],
            ],
        ),
        Side::Right => (
            [RightUpperArm, RightLowerArm, RightHand],
            [
                [RightThumbProximal, RightThumbIntermediate, RightThumbDistal],
                [RightIndexProximal, RightIndexIntermediate, RightIndexDistal],
                [RightMiddleProximal, RightMiddleIntermediate, RightMiddleDistal],
                [RightRingProximal, RightRingIntermediate, RightRingDistal],
                [RightLittleProximal, RightLittleIntermediate, RightLittleDistal],
            ],
        ),
    }
}

/// The turns hand tracking gives an arm's bones (with how much they count),
/// added to `out`. `at` gives a bone's rest position in the avatar's space;
/// `carried` is the turn of the body above the arm.
#[allow(clippy::too_many_arguments)]
fn hand_turns(
    shown: &mut ShownHand,
    side: Side,
    fit: &handrig::HandFit,
    fingers: bool,
    carried: Quat,
    dt: f32,
    at: impl Fn(BoneName) -> Option<Vec3>,
    out: &mut Vec<(BoneName, Quat, f32)>,
) {
    if shown.weight <= 0.0 {
        return;
    }
    let (arm, finger_bones) = arm_bones(side);
    let (Some(shoulder), Some(elbow), Some(wrist)) = (at(arm[0]), at(arm[1]), at(arm[2])) else {
        return;
    };
    let rest = ArmRest {
        upper: elbow - shoulder,
        lower: wrist - elbow,
    };
    // The wrist is kept out of the head. On a character with a big head and
    // short arms, a hand tracked beside your face is inside the avatar's
    // head (hands are placed by arm lengths, and its arm is shorter than
    // its head is wide); the arm reached up through its face.
    let reach = rest.upper.length() + rest.lower.length();
    // Your hands meet when the avatar's do: inward of the shoulder, the
    // wrist's place is scaled to how near together its shoulders are.
    let target = match (at(BoneName::LeftUpperArm), at(BoneName::RightUpperArm)) {
        (Some(left), Some(right)) if reach > 1e-5 => {
            let half_shoulders = (left - right).length() / 2.0 / reach;
            handrig::toward_middle(shown.target, side, handrig::inward_scale(fit, half_shoulders))
        }
        _ => shown.target,
    };
    // Heights stretched to how high its face is above its shoulders.
    let target = match (at(BoneName::LeftEye), at(BoneName::RightEye)) {
        (Some(left), Some(right)) if reach > 1e-5 => {
            let eyes = ((left + right) / 2.0 - shoulder).y / reach;
            let target = Vec3::new(target.x, target.y * handrig::height_scale(eyes), target.z);
            handrig::out_of_head(target, shoulder, reach, left, right)
        }
        _ => target,
    };
    let (upper, lower) = handrig::solve_arm(&rest, carried.inverse() * target, side);
    // The hand against its forearm, as far as a wrist goes; a twist is
    // mostly the forearm's.
    let against = (carried * upper * lower).inverse() * shown.palm;
    let (twist, hand, angle) = handrig::wrist_held_within_limits(rest.lower, against, side, shown.twist, HAND_TURN_MOST * dt);
    shown.twist = Some(angle);
    let lower = lower * twist;
    out.extend([
        (arm[0], upper, shown.weight),
        (arm[1], lower, shown.weight),
        (arm[2], hand, shown.weight),
    ]);
    if fingers {
        for (finger, bones) in finger_bones.into_iter().enumerate() {
            for (joint, bone) in bones.into_iter().enumerate() {
                let turn = handrig::finger_turn(finger, shown.curls[finger][joint], side);
                out.push((bone, turn, shown.weight));
            }
        }
    }
}

/// The voice as the mouth shows it: eased, and only when it should move the
/// mouth (see `VoiceMode`).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShownVoice {
    /// Mouth opening from the voice, 0 to 1.
    pub(crate) level: f32,
    /// A, I, U, E, O; they add up to 1.
    pub(crate) vowels: [f32; VOWELS],
    /// How much of each consonant the mouth shows (see `voice::CONSONANTS`).
    pub(crate) consonants: [f32; voice::CONSONANTS],
}

impl Default for ShownVoice {
    fn default() -> Self {
        Self {
            level: 0.0,
            vowels: voice::Voice::default().vowels,
            consonants: [0.0; voice::CONSONANTS],
        }
    }
}

/// The mouth opens with a syllable faster than it closes after it.
const VOICE_OPEN_RATE: f32 = 55.0;
const VOICE_CLOSE_RATE: f32 = 16.0;
/// How quickly the mouth changes from one vowel's shape to the next.
const VOWEL_RATE: f32 = 22.0;

/// Eases the shown voice toward what the microphone hears.
fn follow_voice(
    time: Res<Time>,
    mic: Res<Mic>,
    tracking: Res<Tracking>,
    settings: Res<AppSettings>,
    remote: Res<crate::remote::Remote>,
    mut shown: ResMut<ShownVoice>,
) {
    let v = &settings.voice;
    if !v.enabled {
        if *shown != ShownVoice::default() {
            *shown = ShownVoice::default();
        }
        return;
    }
    let heard = mic.voice();
    let face_tracked = settings.tracking.enabled && (tracking.0.state().tracking || remote.face_for(&settings.remote).is_some());
    ease_voice(&mut shown, heard, v.mode, face_tracked, time.delta_secs());
    // Consonants: quick to show, a little slower to go, and only while the
    // voice has the mouth.
    let voice_has_mouth = v.consonants && !(v.mode == VoiceMode::FaceLost && face_tracked);
    let dt = time.delta_secs();
    for (s, h) in shown.consonants.iter_mut().zip(heard.consonants) {
        let target = if voice_has_mouth { h } else { 0.0 };
        let rate = if target > *s { 60.0 } else { 22.0 };
        *s += (target - *s) * (1.0 - (-rate * dt).exp());
        if *s < 1e-3 {
            *s = 0.0;
        }
    }
}

fn ease_voice(shown: &mut ShownVoice, heard: voice::Voice, mode: VoiceMode, face_tracked: bool, dt: f32) {
    let target = match mode {
        VoiceMode::FaceLost if face_tracked => 0.0,
        _ => heard.level,
    };
    let rate = if target > shown.level { VOICE_OPEN_RATE } else { VOICE_CLOSE_RATE };
    shown.level += (target - shown.level) * (1.0 - (-rate * dt).exp());
    if shown.level < 1e-4 {
        shown.level = 0.0;
    }
    if heard.level > 0.0 {
        let k = 1.0 - (-VOWEL_RATE * dt).exp();
        for (s, h) in shown.vowels.iter_mut().zip(heard.vowels) {
            *s += (h - *s) * k;
        }
    }
}

/// The body's lean for a head moved one head-size sideways, and for one
/// that looks twice as big (radians); and the share of the head's turn and
/// tilt the body takes up.
const BODY_LEAN_ACROSS: f32 = 14.0 * std::f32::consts::PI / 180.0;
const BODY_LEAN_NEAR: f32 = 40.0 * std::f32::consts::PI / 180.0;
const BODY_TURN_SHARE: f32 = 0.25;
const BODY_TILT_SHARE: f32 = 0.2;
/// As far as the body goes either way, however far the head does.
const BODY_MOST: f32 = 20.0 * std::f32::consts::PI / 180.0;

/// How the body turns to follow the head: leaning the way it moved, coming
/// forward as it comes nearer, and going a little along with its turn and
/// tilt. (`strength`: the head's own, so a calmed head calms the body.)
pub(crate) fn body_turn(p: &FacePose, gain: f32, strength: f32) -> Quat {
    let most = |angle: f32| angle.clamp(-BODY_MOST, BODY_MOST);
    Quat::from_euler(
        EulerRot::YXZ,
        most(p.yaw * strength * BODY_TURN_SHARE * gain),
        most(p.body_near * BODY_LEAN_NEAR * gain),
        // (Turning about the axis toward the camera tips the top toward the
        // avatar's right, so its left is the other way.)
        most((p.roll * strength * BODY_TILT_SHARE - p.body_shift * BODY_LEAN_ACROSS) * gain),
    )
}

/// A hand that rests on a prop by itself: whether it's there now, and how
/// far it has gone there (0 let go, 1 on it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Resting {
    on: bool,
    amount: f32,
}

impl Default for Resting {
    fn default() -> Self {
        Self { on: true, amount: 1.0 }
    }
}

/// How quickly a hand goes to its prop and leaves it (per second).
const REST_RATE: f32 = 7.0;

/// Whether a hand resting on a prop stays there (or comes back): from how
/// much hand tracking has it (`tracked`, 0 to 1: it rises while the camera
/// sees your hand, and falls once it doesn't) and how far your hand is from
/// the prop (`away`, arm lengths). It snaps to the prop within `range`, and
/// lets go once yours is half as far again away; out of sight, it goes
/// back. In between it stays as it was, so it doesn't flick back and forth.
/// (A hand the camera sees on the keyboard stays on the keyboard.)
pub(crate) fn stays_on(was: bool, tracked: f32, away: f32, range: f32) -> bool {
    if tracked < 0.3 || (tracked > 0.7 && away < range) {
        true
    } else if tracked > 0.7 && away > range * 1.5 {
        false
    } else {
        was
    }
}

/// The turn (about the line from the shoulder to the wrist, so the wrist
/// stays put) that raises the elbow to `floor` if it's under it: as little
/// as that takes, or as high as it goes if it can't get there.
pub(crate) fn elbow_above(shoulder: Vec3, to_elbow: Vec3, wrist: Vec3, floor: f32) -> Quat {
    let elbow = shoulder + to_elbow;
    let Some(axis) = (wrist - shoulder).try_normalize() else {
        return Quat::IDENTITY;
    };
    if elbow.y >= floor {
        return Quat::IDENTITY;
    }
    let along = axis * to_elbow.dot(axis);
    let r = to_elbow - along;
    let c = axis.cross(r);
    // The elbow's height as it turns by θ: base + r.y cos θ + c.y sin θ.
    let base = shoulder.y + along.y;
    let size = r.y.hypot(c.y);
    if size < 1e-6 {
        return Quat::IDENTITY;
    }
    let top = c.y.atan2(r.y);
    let k = (floor - base) / size;
    let angle = if k >= 1.0 {
        top
    } else {
        let spread = k.clamp(-1.0, 1.0).acos();
        let wrap = |a: f32| (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let (one, two) = (wrap(top - spread), wrap(top + spread));
        if one.abs() <= two.abs() { one } else { two }
    };
    Quat::from_axis_angle(axis, angle)
}

/// How much a finger shape counts over your tracked fingers: all of it on a
/// hand resting on its prop; on another, less as the camera sees your hand
/// (`tracked`, 0 to 1).
pub(crate) fn grip_strength(resting: bool, tracked: f32) -> f32 {
    if resting { 1.0 } else { 1.0 - tracked.clamp(0.0, 1.0) }
}

/// A tracked hand's place (from the shoulder, arm lengths), raised to the
/// `floor` if it's lower: a hand let go of its mouse or keyboard follows
/// yours, but not down through the desk they're on.
pub(crate) fn above_floor(target: Vec3, floor: Option<f32>) -> Vec3 {
    match floor {
        Some(floor) if target.y < floor => Vec3::new(target.x, floor, target.z),
        _ => target,
    }
}

/// How far the real mouse pointer's place (-1 to 1 each way) takes the
/// avatar's mouse from its spot: sideways as the pointer goes (the avatar's
/// own right for yours), and away from the body as it goes up the screen.
pub(crate) fn pointer_slide(pointer: Vec2, fingers: Vec3, arm: f32) -> Vec3 {
    let forward = Vec3::new(fingers.x, 0.0, fingers.z).normalize_or_zero();
    let right = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) * forward;
    (right * pointer.x * 0.5 + forward * -pointer.y * 0.35) * SLIDE_REACH * arm
}

/// How far a hand sliding a prop may take it from its place, in arm lengths.
pub(crate) const SLIDE_REACH: f32 = 0.3;

/// How far a hand on a sliding prop goes from where the pose has it, for a
/// tracked hand `to_tracked` away: level (it stays on the desk), by as much
/// as tracking has taken the hand over (`weight`), and no further than
/// `SLIDE_REACH` of the arm's length.
pub(crate) fn slide_by(to_tracked: Vec3, weight: f32, arm: f32) -> Vec3 {
    let level = Vec3::new(to_tracked.x, 0.0, to_tracked.z) * weight.clamp(0.0, 1.0);
    level.clamp_length_max(SLIDE_REACH * arm)
}

/// Turns for the upper and lower arm that put the wrist at `target` (from
/// the shoulder, in the space carried by the bone above the arm), changing
/// the arm as it is (`upper`, `lower`) as little as that takes: the elbow
/// bends or opens in the plane it's in, then the whole arm swings over.
/// `a` and `b` are the upper and lower arm at rest. Out of reach, the arm
/// points at the target, nearly straight.
pub(crate) fn hold_wrist(a: Vec3, b: Vec3, upper: Quat, lower: Quat, target: Vec3) -> (Quat, Quat) {
    let (la, lb) = (a.length().max(1e-5), b.length().max(1e-5));
    let elbow = upper * a;
    let forearm = upper * lower * b;
    // How far the wrist has to be from the shoulder, within what the arm
    // can do.
    let reach = target.length().clamp((la - lb).abs() + 1e-4, (la + lb) * 0.999);
    // The angle between upper arm and forearm that gives that distance.
    let wanted = ((reach * reach - la * la - lb * lb) / (2.0 * la * lb)).clamp(-1.0, 1.0).acos();
    let now = (elbow.dot(forearm) / (la * lb)).clamp(-1.0, 1.0).acos();
    // (A straight arm has no plane of its own: it bends downward.)
    let axis = elbow
        .cross(forearm)
        .try_normalize()
        .or_else(|| elbow.cross(Vec3::NEG_Y).try_normalize())
        .unwrap_or(Vec3::Z);
    let bend = Quat::from_axis_angle(axis, wanted - now);
    let wrist = elbow + bend * forearm;
    let swing = match (wrist.try_normalize(), target.try_normalize()) {
        (Some(from), Some(to)) => Quat::from_rotation_arc(from, to),
        _ => Quat::IDENTITY,
    };
    (swing * upper, upper.inverse() * bend * upper * lower)
}

/// How far eye bones turn at most (degrees: across, down, up) on an avatar
/// that doesn't say. Avatars usually do, and usually about this: turned
/// much further, the iris leaves the eye.
const EYE_RANGE: [f32; 3] = [10.0, 10.0, 10.0];

/// The eye bones' turn for where the eyes look (`x`, `y` from -1 to 1,
/// positive `y` down), within the avatar's `range`.
fn eye_turn(x: f32, y: f32, range: [f32; 3]) -> Quat {
    let [across, down, up] = range;
    let x = x.clamp(-1.0, 1.0) * across;
    let y = y.clamp(-1.0, 1.0);
    let y = y * if y > 0.0 { down } else { up };
    Quat::from_euler(EulerRot::YXZ, x.to_radians(), y.to_radians(), 0.0)
}

/// How far the avatar's file says its eye bones turn: degrees across (the
/// two sides averaged), down and up.
fn eye_range(json: &serde_json::Value) -> [f32; 3] {
    let new = &json["extensions"]["VRMC_vrm"]["lookAt"];
    let old = &json["extensions"]["VRM"]["firstPerson"];
    let read = |new_name: &str, old_name: &str| {
        new[new_name]["outputScale"]
            .as_f64()
            .or(old[old_name]["yRange"].as_f64())
            .map(|d| d as f32)
            .filter(|d| d.is_finite() && *d > 0.0)
    };
    let inner = read("rangeMapHorizontalInner", "lookAtHorizontalInner");
    let outer = read("rangeMapHorizontalOuter", "lookAtHorizontalOuter");
    let across = match (inner, outer) {
        (Some(a), Some(b)) => (a + b) / 2.0,
        (Some(a), None) | (None, Some(a)) => a,
        (None, None) => EYE_RANGE[0],
    };
    let down = read("rangeMapVerticalDown", "lookAtVerticalDown").unwrap_or(EYE_RANGE[1]);
    let up = read("rangeMapVerticalUp", "lookAtVerticalUp").unwrap_or(EYE_RANGE[2]);
    // (A file can say anything; an eye turned past 30° shows only white.)
    [across, down, up].map(|d| d.clamp(1.0, 30.0))
}

/// Moves the shown pose toward `target`.
fn ease(p: &mut FacePose, target: FacePose, rate: f32, tracked: bool, dt: f32) {
    // Adaptive smoothing: small jitter is smoothed, but a real head movement
    // (a big gap between shown and tracked) is followed almost at once, so
    // smoothing doesn't add lag where it would be noticed.
    let gap = (target.yaw - p.yaw)
        .abs()
        .max((target.pitch - p.pitch).abs())
        .max((target.roll - p.roll).abs());
    let head_rate = if tracked { rate + 600.0 * gap } else { rate };
    let k = 1.0 - (-head_rate * dt).exp();
    p.yaw += (target.yaw - p.yaw) * k;
    p.pitch += (target.pitch - p.pitch) * k;
    p.roll += (target.roll - p.roll) * k;
    let k = 1.0 - (-rate * dt).exp();
    // The mouth follows faster than the head, so syllables come through.
    let mouth_k = 1.0 - (-rate.max(30.0) * dt).exp();
    p.mouth_open += (target.mouth_open - p.mouth_open) * mouth_k;
    p.blink_left += (target.blink_left - p.blink_left) * k;
    p.blink_right += (target.blink_right - p.blink_right) * k;
    p.brow_left += (target.brow_left - p.brow_left) * k;
    p.brow_right += (target.brow_right - p.brow_right) * k;
    p.smile += (target.smile - p.smile) * k;
    p.mouth_wide += (target.mouth_wide - p.mouth_wide) * k;
    p.gaze_x += (target.gaze_x - p.gaze_x) * k;
    p.gaze_y += (target.gaze_y - p.gaze_y) * k;
    p.body_shift += (target.body_shift - p.body_shift) * k;
    p.body_near += (target.body_near - p.body_near) * k;
    p.more.ease(&target.more, k);
}

/// The part of `turn` from fraction `from` to fraction `to`.
fn turn_part(turn: Quat, from: f32, to: f32) -> Quat {
    Quat::IDENTITY.slerp(turn, from).inverse() * Quat::IDENTITY.slerp(turn, to)
}

fn deg(x: f32, y: f32, z: f32) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        y.to_radians(),
        x.to_radians(),
        z.to_radians(),
    )
}

/// Rotation from the quick pose sliders for one bone, in the avatar's own
/// space (facing +Z, its left arm along +X in the T-pose).
fn quick_pose(bone: BoneName, p: &PoseSettings) -> Option<Quat> {
    let q = match bone {
        // Lower the arm to the side, then swing it forward.
        BoneName::LeftUpperArm => {
            Quat::from_rotation_x(-p.arms_forward.to_radians())
                * Quat::from_rotation_z(-p.arms_down.to_radians())
        }
        BoneName::RightUpperArm => {
            Quat::from_rotation_x(-p.arms_forward.to_radians())
                * Quat::from_rotation_z(p.arms_down.to_radians())
        }
        // Bend the forearm forward, toward the camera.
        BoneName::LeftLowerArm => Quat::from_rotation_y(-p.elbow_bend.to_radians()),
        BoneName::RightLowerArm => Quat::from_rotation_y(p.elbow_bend.to_radians()),
        BoneName::Spine => {
            Quat::from_rotation_y(p.body_turn.to_radians())
                * Quat::from_rotation_x(p.lean.to_radians())
        }
        _ => return None,
    };
    Some(q)
}

/// What `pose_bones` needs for collision: the props, the avatar's body
/// points, where the avatar is, and what's remembered of its arms.
type Collision<'w, 's> = (
    Res<'w, crate::collide::Solids>,
    Res<'w, crate::collide::BodyPoints>,
    Query<'w, 's, &'static GlobalTransform, With<Avatar>>,
    Local<'s, crate::collide::ArmMemory>,
    Res<'w, crate::collide::BodyShape>,
);

#[allow(clippy::too_many_arguments)]
fn pose_bones(
    shown: Res<DisplayedPose>,
    mut hands: ResMut<ShownHands>,
    settings: Res<AppSettings>,
    avatars: Query<&Avatar>,
    binds: Option<Res<ExpressionBinds>>,
    mut bones: Query<(Entity, &HumanBone, &mut Transform)>,
    mut slides: ResMut<crate::props::PropSlides>,
    places: Res<crate::magnet::HandPlaces>,
    real_mouse: Res<crate::realmouse::RealMouse>,
    time: Res<Time>,
    mut resting: Local<[Resting; 2]>,
    mut pointer: Local<Vec2>,
    mut necks: Local<Vec<Entity>>,
    mut shrunk: Local<HashMap<Entity, Vec3>>,
    collision: Collision,
) {
    if !slides.0.is_empty() {
        slides.0.clear();
    }
    let strength = settings.tracking.head_strength.clamp(0.0, 2.0);
    // (This avatar's head may be held back: one inside a helmet.)
    let head_strength = strength * settings.avatar.head_reach.clamp(0.0, 1.0);
    let turn = |p: &FacePose| {
        Quat::from_euler(
            EulerRot::YXZ,
            p.yaw * head_strength,
            p.pitch * head_strength,
            p.roll * head_strength,
        )
    };
    // The body follows the head, and the head keeps looking where it was
    // tracked to look: what the body already turned is taken off it.
    let body_wanted = if settings.tracking.body {
        body_turn(&shown.0, settings.tracking.body_gain.clamp(0.0, 3.0), strength)
    } else {
        Quat::IDENTITY
    };
    // What tracking adds on top of the pose, for the bones above the arms.
    // And breathing, in the chest (see `idle`).
    let breath = if settings.tracking.idle_breathing {
        crate::idle::breath(time.elapsed_secs(), settings.tracking.idle_strength.clamp(0.0, 2.0))
    } else {
        Quat::IDENTITY
    };
    // The eyes turn where the tracked eyes look, on avatars whose eyes are
    // bones (others do it with face shapes, in `pose_expressions`).
    let eyes = {
        let t = &settings.tracking;
        let by_shapes = binds.as_deref().is_some_and(|b| b.look_by_shapes);
        let covered = settings.cutouts.covers().0;
        let g = if t.gaze && !by_shapes && !covered { t.gaze_gain.clamp(0.0, 3.0) } else { 0.0 };
        let range = binds.as_deref().and_then(|b| b.eye_range).unwrap_or(EYE_RANGE);
        eye_turn(shown.0.gaze_x * g, shown.0.gaze_y * g, range)
    };
    // Avatars that have a neck bone (it takes part of the head turn).
    necks.clear();
    for (_, bone, _) in &bones {
        if bone.name == BoneName::Neck {
            necks.push(bone.root);
        }
    }
    let pose = &settings.pose;
    // A bone's turn from the pose alone. (Those set by hand are looked up
    // by name once a frame: collision asks for them hundreds of times.)
    let by_hand: Vec<(BoneName, Quat)> = bones
        .iter()
        .filter_map(|(_, bone, _)| pose.bones.get(&bone_name(bone.name)).map(|[x, y, z]| (bone.name, deg(*x, *y, *z))))
        .collect();
    let posed = |name: BoneName| {
        let q = quick_pose(name, pose).unwrap_or(Quat::IDENTITY);
        by_hand.iter().find(|(bone, _)| *bone == name).map_or(q, |(_, turn)| *turn * q)
    };
    // Collision: how much of the tracked lean and head turn the avatar can
    // take before its body, or what it wears (headphones), comes too close
    // to a prop. The rest is held back: it stops at the prop.
    let (solids, body_points, avatar_places, mut arm_memory, body_shape) = collision;
    let (solids, body_points, arm_memory) = (&*solids, &*body_points, &mut *arm_memory);
    let share = body_points
        .root
        .and_then(|root| {
            let place = avatar_places.get(root).ok()?;
            let facing = avatars.get(root).ok()?.facing;
            let has_neck = necks.contains(&root);
            let mut rest = [None; 6];
            for (_, b, _) in &bones {
                if b.root == root
                    && let Some(i) = crate::collide::CHAIN.iter().position(|c| *c == b.name)
                {
                    rest[i] = Some(facing * b.rest_matrix.w_axis.truncate());
                }
            }
            let total = turn(&shown.0);
            let turns = |s: f32| {
                let body_s = Quat::IDENTITY.slerp(body_wanted, s);
                let head_s = body_s.inverse() * Quat::IDENTITY.slerp(total, s);
                let (neck, head) = if has_neck {
                    (turn_part(head_s, 0.0, NECK_SHARE), turn_part(head_s, NECK_SHARE, 1.0))
                } else {
                    (Quat::IDENTITY, head_s)
                };
                [
                    posed(BoneName::Hips),
                    body_s * posed(BoneName::Spine),
                    breath * posed(BoneName::Chest),
                    posed(BoneName::UpperChest),
                    neck * posed(BoneName::Neck),
                    head * posed(BoneName::Head),
                ]
            };
            let to_scene = |v: Vec3| place.transform_point(facing.inverse() * v);
            // (Which points: the avatar's own, what it wears, or both.)
            let does = settings.collision;
            let own = body_points.own.min(body_points.points.len());
            let watched = match (does.body, does.worn) {
                (true, true) => &body_points.points[..],
                (true, false) => &body_points.points[..own],
                (false, true) => &body_points.points[own..],
                (false, false) => &[],
            };
            Some(crate::collide::lean_share(watched, &rest, solids, to_scene, turns, &mut arm_memory.seated))
        })
        .unwrap_or(1.0);
    let share = arm_memory.ease_lean(share, time.delta_secs());
    let body = Quat::IDENTITY.slerp(body_wanted, share);
    let tracked_above = |name: BoneName| match name {
        BoneName::Spine => body,
        BoneName::Chest => breath,
        _ => Quat::IDENTITY,
    };
    let head_turn = body.inverse() * Quat::IDENTITY.slerp(turn(&shown.0), share);
    // Hands stay where the pose put them (on a mouse, on a keyboard) while
    // the body leans: the arms give instead. And a tracked hand that's on
    // a prop which slides with it (a mouse on a desk) moves across the
    // desk only, taking the prop along: it doesn't lift off.
    let mut held: Vec<(BoneName, Quat)> = Vec::new();
    let stay = body != Quat::IDENTITY && settings.tracking.body_hands_stay;
    let dt = time.delta_secs();
    // The real mouse pointer, eased (it's read once a frame).
    let aim = real_mouse.0.unwrap_or(Vec2::ZERO);
    let eased = *pointer + (aim - *pointer) * (1.0 - (-20.0 * dt).exp());
    *pointer = eased;
    // Props sliding with a hand that was put on them by hand (a finger
    // shape given, the arm posed), and hands resting on props by
    // themselves (`magnet`).
    let given_slides = settings.slides_with();
    // Fingers on the prop a hand rests on.
    let mut resting_curls: [Option<crate::settings::Curls>; 2] = [None, None];
    // Hands placed here: hand tracking doesn't get these arms.
    let mut placed = [false; 2];
    // How low a tracked hand may go (arm lengths from the shoulder): not
    // under where it rests on its prop, so not through the desk.
    let mut floors: [Option<f32>; 2] = [None, None];
    if stay || places.0.iter().any(Option::is_some) || given_slides.iter().any(Option::is_some) {
        let avatar = bones.iter().next().and_then(|(_, b, _)| avatars.get(b.root).ok().map(|a| (b.root, a.facing)));
        let (root, facing) = avatar.unwrap_or((Entity::PLACEHOLDER, Quat::IDENTITY));
        let at = |name: BoneName| {
            bones
                .iter()
                .find(|(_, b, _)| b.name == name)
                .map(|(_, b, _)| facing * b.rest_matrix.w_axis.truncate())
        };
        for (index, side) in SIDES.into_iter().enumerate() {
            let shown_hand = &hands.0[index];
            let place = places.0[index].filter(|p| p.root == root);
            let slide = given_slides[index].filter(|_| place.is_none() && shown_hand.weight > 0.0);
            if !stay && slide.is_none() && place.is_none() {
                continue;
            }
            let (arm, _) = arm_bones(side);
            let shoulder_bone = match side {
                Side::Left => BoneName::LeftShoulder,
                Side::Right => BoneName::RightShoulder,
            };
            let above = [BoneName::Spine, BoneName::Chest, BoneName::UpperChest, shoulder_bone];
            let (Some(shoulder), Some(elbow), Some(wrist)) = (at(arm[0]), at(arm[1]), at(arm[2])) else {
                continue;
            };
            // From the body's hinge (the spine) up to the shoulder: how the
            // bones above are turned, and where that puts it. Once posed
            // only, once with what tracking adds.
            let reach = |tracked: bool| {
                let mut carried = Quat::IDENTITY;
                let mut from_hinge = Vec3::ZERO;
                let mut last: Option<Vec3> = None;
                for name in above {
                    let Some(place) = at(name) else { continue };
                    from_hinge += carried * (place - last.unwrap_or(place));
                    let added = if tracked { tracked_above(name) } else { Quat::IDENTITY };
                    carried *= added * posed(name);
                    last = Some(place);
                }
                last.map(|last| (carried, from_hinge + carried * (shoulder - last)))
            };
            let (Some((carried, shoulder_was)), Some((carried_now, shoulder_now))) = (reach(false), reach(true)) else {
                continue;
            };
            let (a, b) = (elbow - shoulder, wrist - elbow);
            let (upper, lower, hand) = (posed(arm[0]), posed(arm[1]), posed(arm[2]));
            let arm_length = a.length() + b.length();
            // Where hand tracking has the wrist, if it sees the hand.
            let tracked = (shown_hand.weight > 0.0).then(|| shoulder_now + shown_hand.target * arm_length);
            if let Some(place) = place {
                // The hand rests on its prop. Seen by the camera away from
                // it (further than the snap range), it's let go to follow
                // yours; back near it, or out of sight, it returns. Either
                // way the arm stays above the desk: the pose's arm isn't
                // used for it at all.
                let hinge = above.into_iter().find_map(at).unwrap_or(shoulder);
                let spot = place.wrist - hinge;
                let floor = (spot.y - shoulder_now.y) / arm_length;
                floors[index] = Some(floor);
                // Your hand, as last seen (kept while the camera loses it).
                let yours = shoulder_now + above_floor(shown_hand.target, Some(floor)) * arm_length;
                // A prop that slides goes where the real mouse does.
                let mut by = Vec3::ZERO;
                if place.slides {
                    let fingers = place.turn * (Vec3::X * side.sign());
                    by = pointer_slide(*pointer, fingers, arm_length);
                    slides.0.push((place.prop, root, by));
                }
                // Measured from where the prop is now (a mouse moves with yours).
                let away = (yours - (spot + by)).length() / arm_length;
                let state = &mut resting[index];
                state.on = stays_on(state.on, shown_hand.weight, away, settings.tracking.hand_snap.clamp(0.0, 1.0));
                let aim = if state.on { 1.0 } else { 0.0 };
                state.amount += (aim - state.amount) * (1.0 - (-REST_RATE * dt).exp());
                if state.amount < 1e-3 {
                    state.amount = 0.0;
                }
                placed[index] = true;
                let wrist = yours.lerp(spot + by, state.amount);
                let turn = shown_hand.palm.slerp(place.turn, state.amount);
                let (new_upper, new_lower) = hold_wrist(a, b, upper, lower, carried_now.inverse() * (wrist - shoulder_now));
                // The elbow doesn't go through the desk either.
                let surface = place.surface - hinge.y + 0.03 * arm_length;
                let lift_elbow = elbow_above(shoulder_now, carried_now * new_upper * a, wrist, surface);
                let new_upper = carried_now.inverse() * lift_elbow * carried_now * new_upper;
                let new_hand = (carried_now * new_upper * new_lower).inverse() * turn;
                held.extend([(arm[0], new_upper), (arm[1], new_lower), (arm[2], new_hand)]);
                if state.amount >= 0.5 {
                    resting_curls[index] = Some(place.curls);
                }
                continue;
            }
            // Where the pose has the wrist: where it was before the body
            // leaned if hands stay put, else where the body now carries it.
            let (carried, shoulder_was) = if stay { (carried, shoulder_was) } else { (carried_now, shoulder_now) };
            let mut wrist = shoulder_was + carried * upper * (a + lower * b);
            if let (Some(prop), Some(tracked)) = (slide, tracked) {
                let by = slide_by(tracked - wrist, shown_hand.weight, arm_length);
                wrist += by;
                slides.0.push((prop, root, by));
                placed[index] = true;
            }
            // Seen from where the shoulder is now and the way the body
            // above it is now turned.
            let target = carried_now.inverse() * (wrist - shoulder_now);
            let (new_upper, new_lower) = hold_wrist(a, b, upper, lower, target);
            // The hand keeps facing the way it did.
            let new_hand = (carried_now * new_upper * new_lower).inverse() * carried * upper * lower * hand;
            held.extend([(arm[0], new_upper), (arm[1], new_lower), (arm[2], new_hand)]);
        }
    }
    // Arms, hands and fingers that hand tracking has taken over.
    let mut tracked_turns: Vec<(BoneName, Quat, f32)> = Vec::new();
    if hands.0.iter().any(|h| h.weight > 0.0) {
        let facing = avatars.iter().next().map_or(Quat::IDENTITY, |a| a.facing);
        let at = |name: BoneName| {
            bones
                .iter()
                .find(|(_, b, _)| b.name == name)
                .map(|(_, b, _)| facing * b.rest_matrix.w_axis.truncate())
        };
        let carried = body * quick_pose(BoneName::Spine, pose).unwrap_or(Quat::IDENTITY);
        for (kept_hand, side) in hands.0.iter_mut().zip(SIDES) {
            let mut shown_hand = *kept_hand;
            shown_hand.target = above_floor(shown_hand.target, floors[side as usize]);
            if placed[side as usize] {
                // (A hand on a prop has its arm placed above; its fingers
                // still follow yours while it's let go.)
                let (arm, _) = arm_bones(side);
                let mut fingers = Vec::new();
                hand_turns(&mut shown_hand, side, &handrig::HandFit::of(&settings.tracking), settings.tracking.hand_fingers, carried, dt, at, &mut fingers);
                tracked_turns.extend(fingers.into_iter().filter(|(bone, ..)| !arm.contains(bone)));
            } else {
                hand_turns(&mut shown_hand, side, &handrig::HandFit::of(&settings.tracking), settings.tracking.hand_fingers, carried, dt, at, &mut tracked_turns);
            }
            kept_hand.twist = shown_hand.twist;
        }
    }
    // Fingers lying on a prop (see `grip`): its grip decides, over the pose
    // and over tracked fingers. (The first prop with a grip for a hand has
    // it.)
    let mut gripped: Vec<(BoneName, Quat, f32)> = Vec::new();
    for (index, side) in SIDES.into_iter().enumerate() {
        // A hand that rests on a prop by itself has that prop's fingers
        // while it's there, and its own while it's let go. A finger shape
        // chosen for a prop no hand rests on gives way to your fingers
        // while the camera sees that hand.
        let resting_here = places.0[index].is_some();
        let grip = if resting_here {
            resting_curls[index]
        } else {
            settings.props.iter().filter(|p| p.visible).find_map(|p| match side {
                Side::Left => p.grips.left,
                Side::Right => p.grips.right,
            })
        };
        if let Some(curls) = grip {
            let mut turns = Vec::new();
            crate::grip::turns(&curls, side, &mut turns);
            let strength = grip_strength(resting_here, hands.0[index].weight);
            gripped.extend(turns.into_iter().map(|(bone, turn)| (bone, turn, strength)));
        }
    }
    // Each bone's turn, all told, in the avatar's own space.
    let mut finals: Vec<(Entity, Quat)> = Vec::new();
    for (entity, bone, _) in &bones {
        if avatars.get(bone.root).is_err() {
            continue;
        }
        let has_neck = necks.contains(&bone.root);
        let mut q = match held.iter().find(|(name, _)| *name == bone.name) {
            Some((_, turn)) => *turn,
            None => posed(bone.name),
        };
        if let Some((_, turn, weight)) = tracked_turns.iter().find(|(name, _, _)| *name == bone.name) {
            q = q.slerp(*turn, *weight);
        }
        if let Some((_, turn, strength)) = gripped.iter().find(|(name, ..)| *name == bone.name) {
            q = q.slerp(*turn, *strength);
        }
        let tracked = match bone.name {
            BoneName::Neck => Some(turn_part(head_turn, 0.0, NECK_SHARE)),
            BoneName::Head if has_neck => Some(turn_part(head_turn, NECK_SHARE, 1.0)),
            BoneName::Head => Some(head_turn),
            BoneName::LeftEye | BoneName::RightEye => Some(eyes),
            BoneName::Spine if body != Quat::IDENTITY => Some(body),
            BoneName::Chest if breath != Quat::IDENTITY => Some(breath),
            _ => None,
        };
        if let Some(t) = tracked {
            q = t * q;
        }
        finals.push((entity, q));
    }
    // Arms kept out of props (see `collide`).
    let no_props = crate::collide::Solids::default();
    let arm_solids = if settings.collision.arms { solids } else { &no_props };
    let arm_body = body_shape.sdf.as_deref().filter(|_| settings.collision.arms_body);
    if let Some(root) = body_points.root
        && (!arm_solids.0.is_empty() || arm_body.is_some())
        && let (Ok(place), Ok(avatar)) = (avatar_places.get(root), avatars.get(root))
    {
        let facing = avatar.facing;
        let to_scene = place.affine() * bevy::math::Affine3A::from_quat(facing.inverse());
        let mut turns: HashMap<BoneName, Quat> = finals
            .iter()
            .filter_map(|(e, q)| bones.get(*e).ok().filter(|(_, b, _)| b.root == root).map(|(_, b, _)| (b.name, *q)))
            .collect();
        let rest_of = |name: BoneName| {
            bones.iter().find(|(_, b, _)| b.root == root && b.name == name).map(|(_, b, _)| facing * b.rest_matrix.w_axis.truncate())
        };
        let before = turns.clone();
        // (Not out of the chair it sits in.)
        let sat_in = arm_memory.seated.clone();
        for (index, side) in SIDES.into_iter().enumerate() {
            let Some(arm) = crate::collide::Skeleton::of_arm(side, rest_of) else { continue };
            let rests = places.0[index].filter(|p| p.root == root).map(|p| p.prop);
            // A hand the camera moves, not resting on its prop.
            let free = hands.0[index].weight > 0.0 && (rests.is_none() || resting[index].amount < 0.5);
            crate::collide::keep_arm_out(side, &arm, &mut turns, to_scene, arm_solids, rests, &sat_in, arm_body, free, arm_memory, dt);
        }
        for (entity, q) in &mut finals {
            if let Ok((_, b, _)) = bones.get(*entity)
                && b.root == root
                && let Some(t) = turns.get(&b.name)
                && before.get(&b.name) != Some(t)
            {
                *q = *t;
            }
        }
    }
    for (entity, q) in finals {
        let Ok((_, bone, mut transform)) = bones.get_mut(entity) else { continue };
        let Ok(avatar) = avatars.get(bone.root) else { continue };
        let facing = avatar.facing;
        // From the avatar's own space to its root, then to the bone's space.
        let in_root = facing.inverse() * q * facing;
        let in_bone = bone.rest_in_root.inverse() * in_root * bone.rest_in_root;
        let rotation = bone.rest_local * in_bone;
        if transform.rotation.angle_between(rotation) > 1e-5 {
            transform.rotation = rotation;
        }
        // Limbs the scene hides shrink to nothing.
        let hidden = &settings.scene.hidden_limbs;
        let hide = !hidden.is_empty()
            && crate::settings::LIMBS.iter().any(|(key, _, root)| {
                hidden.iter().any(|h| h == key) && root.eq_ignore_ascii_case(&bone_name(bone.name))
            });
        // The bone's own scale (from the file or proportions) comes back
        // when shown again.
        match (hide, shrunk.get(&entity).copied()) {
            (true, None) => {
                shrunk.insert(entity, transform.scale);
                transform.scale *= 0.001;
            }
            (false, Some(original)) => {
                shrunk.remove(&entity);
                transform.scale = original;
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

/// One morph target driven by an expression.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bind {
    /// Name of the glTF node that has the mesh.
    pub(crate) node: String,
    pub(crate) morph: usize,
    pub(crate) weight: f32,
}

/// The face shapes each driven expression moves: read from the avatar
/// file, with the choices made by hand on top (`faceshapes`).
#[derive(Resource, Debug, PartialEq, Clone)]
pub(crate) struct ExpressionBinds {
    pub(crate) mouth: Vec<Bind>,
    pub(crate) mouth_o: Vec<Bind>,
    /// The other vowel shapes ("ih", "ou", "ee"), for voice lip sync.
    pub(crate) mouth_i: Vec<Bind>,
    pub(crate) mouth_u: Vec<Bind>,
    pub(crate) mouth_e: Vec<Bind>,
    pub(crate) blink: Vec<Bind>,
    pub(crate) blink_left: Vec<Bind>,
    pub(crate) blink_right: Vec<Bind>,
    /// Brows raised and drawn down, and a smile of the mouth alone: face
    /// shapes found by their names (VRoid's and ARKit's), since VRM has no
    /// expressions of its own for them.
    pub(crate) brow_up: Vec<Bind>,
    pub(crate) brow_down: Vec<Bind>,
    pub(crate) smile: Vec<Bind>,
    /// The consonants' mouth shapes (see `voice::CONSONANTS`), on avatars
    /// that have them: VRChat's and Oculus' lip-sync shapes, by name.
    pub(crate) consonants: [Vec<Bind>; voice::CONSONANTS],
    /// The mouth at rest (lip-sync sets' "sil"), shown while nothing is
    /// said.
    pub(crate) silence: Vec<Bind>,
    /// Looking left, right, up and down (the avatar's own sides), for
    /// avatars whose eyes are moved by face shapes.
    pub(crate) look: [Vec<Bind>; 4],
    /// The avatar says its eyes turn by those shapes, not by eye bones.
    pub(crate) look_by_shapes: bool,
    /// How far its eye bones turn at most, where it has them (degrees:
    /// across, down, up).
    pub(crate) eye_range: Option<[f32; 3]>,
    /// Which of the brow and smile shapes are one side's own (ARKit's
    /// "browDownLeft", "mouthSmileRight"): the node, the shape, and
    /// whether it's the avatar's left.
    pub(crate) sided: Vec<(String, usize, bool)>,
    /// The finer face's shapes (see `face_more`), by name.
    pub(crate) fine: [Vec<Bind>; crate::face_more::N],
}

impl Default for ExpressionBinds {
    fn default() -> Self {
        Self {
            mouth: Vec::new(),
            mouth_o: Vec::new(),
            mouth_i: Vec::new(),
            mouth_u: Vec::new(),
            mouth_e: Vec::new(),
            blink: Vec::new(),
            blink_left: Vec::new(),
            blink_right: Vec::new(),
            brow_up: Vec::new(),
            brow_down: Vec::new(),
            smile: Vec::new(),
            consonants: Default::default(),
            silence: Vec::new(),
            look: Default::default(),
            look_by_shapes: false,
            eye_range: None,
            sided: Vec::new(),
            fine: std::array::from_fn(|_| Vec::new()),
        }
    }
}

impl ExpressionBinds {
    fn is_empty(&self) -> bool {
        self.brow_up.is_empty()
            && self.brow_down.is_empty()
            && self.smile.is_empty()
            && self.consonants.iter().all(Vec::is_empty)
            && self.silence.is_empty()
            && self.look.iter().all(Vec::is_empty)
            && self.mouth.is_empty()
            && self.mouth_o.is_empty()
            && self.mouth_i.is_empty()
            && self.mouth_u.is_empty()
            && self.mouth_e.is_empty()
            && self.blink.is_empty()
            && self.blink_left.is_empty()
            && self.blink_right.is_empty()
            && self.fine.iter().all(Vec::is_empty)
    }

    /// Whether a shape is one side's own: the avatar's left (true) or
    /// right.
    fn side_of(&self, bind: &Bind) -> Option<bool> {
        self.sided.iter().find(|(node, morph, _)| *morph == bind.morph && *node == bind.node).map(|(_, _, left)| *left)
    }
}

/// An avatar file's expressions, and every face shape it has.
fn read_binds(file: &str) -> (ExpressionBinds, Vec<crate::faceshapes::ShapeInfo>) {
    let path = avatar::asset_file_path(file);
    avatar::read_glb_json(&path)
        .and_then(|json| serde_json::from_slice::<Value>(&json).ok())
        .map(|json| {
            let binds = parse_expressions(&json);
            let shapes = crate::faceshapes::shapes_in(&json, &binds);
            (binds, shapes)
        })
        .unwrap_or_default()
}

/// Reads the avatar's expressions whenever it changes, and puts the face
/// shapes chosen by hand for it on top (again whenever those change).
fn load_expressions(
    mut commands: Commands,
    current: Res<CurrentAvatar>,
    settings: Res<AppSettings>,
    mut shapes: ResMut<crate::faceshapes::FaceShapes>,
    mut loaded: Local<(u64, Vec<crate::faceshapes::FaceChoice>)>,
) {
    let no_choices = Vec::new();
    let choices = settings.face_maps.get(&current.file).unwrap_or(&no_choices);
    let new_avatar = loaded.0 != current.generation;
    if !new_avatar && loaded.1 == *choices {
        return;
    }
    if new_avatar {
        let (from_file, list) = read_binds(&current.file);
        *shapes = crate::faceshapes::FaceShapes { file: current.file.clone(), shapes: list, from_file };
    }
    *loaded = (current.generation, choices.clone());
    let binds = crate::faceshapes::with_choices(&shapes.from_file, choices);
    if !new_avatar {
        // (Only the choices changed: said once when the avatar loaded.)
        commands.insert_resource(binds);
        return;
    }
    if binds.is_empty() {
        warn!("The avatar has no mouth or blink expressions; only the head will move");
    } else {
        info!(
            "Avatar expressions: mouth {}, blink {}, blink left {}, blink right {}",
            !binds.mouth.is_empty(),
            !binds.blink.is_empty(),
            !binds.blink_left.is_empty(),
            !binds.blink_right.is_empty(),
        );
    }
    commands.insert_resource(binds);
}

/// Reads the mouth and blink expressions from VRM 0.x or VRM 1.0 JSON.
fn parse_expressions(json: &Value) -> ExpressionBinds {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    // bevy_gltf_kun names unnamed nodes "Node{index}".
    let node_name = |i: usize| -> String {
        nodes
            .get(i)
            .and_then(|n| n["name"].as_str())
            .map_or_else(|| format!("Node{i}"), str::to_owned)
    };
    let index = |v: &Value| v.as_u64().and_then(|i| usize::try_from(i).ok());
    let mut out = ExpressionBinds::default();

    // VRM 0.x: blend shape groups bind (mesh, morph index, weight 0..100).
    if let Some(groups) =
        json["extensions"]["VRM"]["blendShapeMaster"]["blendShapeGroups"].as_array()
    {
        for group in groups {
            let preset = group["presetName"].as_str().unwrap_or("").to_lowercase();
            let list = match preset.as_str() {
                "a" => &mut out.mouth,
                "o" => &mut out.mouth_o,
                "i" => &mut out.mouth_i,
                "u" => &mut out.mouth_u,
                "e" => &mut out.mouth_e,
                "blink" => &mut out.blink,
                "blink_l" => &mut out.blink_left,
                "blink_r" => &mut out.blink_right,
                "lookleft" => &mut out.look[LOOK_LEFT],
                "lookright" => &mut out.look[LOOK_RIGHT],
                "lookup" => &mut out.look[LOOK_UP],
                "lookdown" => &mut out.look[LOOK_DOWN],
                _ => continue,
            };
            for bind in group["binds"].as_array().into_iter().flatten() {
                let (Some(mesh), Some(morph)) = (index(&bind["mesh"]), index(&bind["index"]))
                else {
                    continue;
                };
                let weight = bind["weight"].as_f64().unwrap_or(100.0) as f32 / 100.0;
                // A mesh can be used by several nodes; drive all of them.
                for (i, node) in nodes.iter().enumerate() {
                    if index(&node["mesh"]) == Some(mesh) {
                        list.push(Bind {
                            node: node_name(i),
                            morph,
                            weight,
                        });
                    }
                }
            }
        }
    }

    // VRM 1.0: preset expressions bind (node, morph index, weight 0..1).
    if let Some(presets) = json["extensions"]["VRMC_vrm"]["expressions"]["preset"].as_object() {
        for (name, expression) in presets {
            let list = match name.as_str() {
                "aa" => &mut out.mouth,
                "oh" => &mut out.mouth_o,
                "ih" => &mut out.mouth_i,
                "ou" => &mut out.mouth_u,
                "ee" => &mut out.mouth_e,
                "blink" => &mut out.blink,
                "blinkLeft" => &mut out.blink_left,
                "blinkRight" => &mut out.blink_right,
                "lookLeft" => &mut out.look[LOOK_LEFT],
                "lookRight" => &mut out.look[LOOK_RIGHT],
                "lookUp" => &mut out.look[LOOK_UP],
                "lookDown" => &mut out.look[LOOK_DOWN],
                _ => continue,
            };
            for bind in expression["morphTargetBinds"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let (Some(node), Some(morph)) = (index(&bind["node"]), index(&bind["index"]))
                else {
                    continue;
                };
                list.push(Bind {
                    node: node_name(node),
                    morph,
                    weight: bind["weight"].as_f64().unwrap_or(1.0) as f32,
                });
            }
        }
    }
    let look_type = json["extensions"]["VRMC_vrm"]["lookAt"]["type"]
        .as_str()
        .or(json["extensions"]["VRM"]["firstPerson"]["lookAtTypeName"].as_str())
        .unwrap_or("");
    out.look_by_shapes = matches!(look_type.to_lowercase().as_str(), "expression" | "blendshape");
    out.eye_range = (!out.look_by_shapes).then(|| eye_range(json));

    // Brows and a mouth-only smile: face shapes known by name.
    for (mesh_index, mesh) in json["meshes"].as_array().into_iter().flatten().enumerate() {
        let names = mesh["extras"]["targetNames"]
            .as_array()
            .or(mesh["primitives"][0]["extras"]["targetNames"].as_array());
        for (morph, name) in names.into_iter().flatten().enumerate() {
            let name = name.as_str().unwrap_or("");
            let shape = named_shape(name);
            // (One side's own brow or smile.)
            let side = matches!(shape, Some(NamedShape::BrowUp | NamedShape::BrowDown | NamedShape::Smile)).then(|| shape_side(name)).flatten();
            let list = match shape {
                None if let Some(which) = crate::face_more::named(name) => &mut out.fine[which],
                Some(NamedShape::BrowUp) => &mut out.brow_up,
                Some(NamedShape::BrowDown) => &mut out.brow_down,
                Some(NamedShape::Smile) => &mut out.smile,
                Some(NamedShape::Consonant(which)) => &mut out.consonants[which],
                Some(NamedShape::Silence) => &mut out.silence,
                None => continue,
            };
            for (i, node) in nodes.iter().enumerate() {
                if index(&node["mesh"]) == Some(mesh_index) {
                    list.push(Bind {
                        node: node_name(i),
                        morph,
                        weight: 1.0,
                    });
                    if let Some(left) = side {
                        out.sided.push((node_name(i), morph, left));
                    }
                }
            }
        }
    }
    out
}

/// Which side a brow or smile shape is for, by the end of its name
/// ("browDownLeft"): the avatar's left (true), its right, or both.
fn shape_side(name: &str) -> Option<bool> {
    let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    if name.ends_with("left") {
        Some(true)
    } else if name.ends_with("right") {
        Some(false)
    } else {
        None
    }
}

const LOOK_LEFT: usize = 0;
const LOOK_RIGHT: usize = 1;
const LOOK_UP: usize = 2;
const LOOK_DOWN: usize = 3;

#[derive(Debug, PartialEq, Eq)]
enum NamedShape {
    BrowUp,
    BrowDown,
    Smile,
    /// A consonant's mouth shape (see `voice::CONSONANTS`).
    Consonant(usize),
    /// The mouth at rest, saying nothing.
    Silence,
}

/// The consonant a lip-sync shape is for, by the end of its name:
/// VRChat's ("vrc.v_ss") and Oculus' ("viseme_SS").
fn consonant_shape(name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    let end = ["vrc.v_", "vrc_v_", "viseme_"].iter().find_map(|mark| name.rfind(mark).map(|at| &name[at + mark.len()..]))?;
    Some(match end {
        "ss" => voice::SS,
        "ch" => voice::CH,
        "ff" => voice::FF,
        "pp" => voice::PP,
        "kk" => voice::KK,
        "dd" => voice::DD,
        "th" => voice::TH,
        "nn" => voice::NN,
        "rr" => voice::RR,
        _ => return None,
    })
}

/// What a face shape does, going by its name: VRoid Studio's names
/// ("Fcl_BRW_Surprised") and ARKit's ("browInnerUp"), whatever an exporter
/// put in front ("blendShape1.") and however it's capitalized.
fn named_shape(name: &str) -> Option<NamedShape> {
    if let Some(which) = consonant_shape(name) {
        return Some(NamedShape::Consonant(which));
    }
    {
        let name = name.to_lowercase();
        if ["vrc.v_sil", "vrc_v_sil", "viseme_sil"].iter().any(|end| name.ends_with(end)) {
            return Some(NamedShape::Silence);
        }
    }
    let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    // (Exporters put the mesh's or material's name in front: VRoid Studio
    // writes "Face.M_F00_000_00_Fcl_BRW_Angry". The end is what counts.)
    let ends = |endings: &[&str]| endings.iter().any(|e| name.ends_with(e));
    if ends(&["fclbrwsurprised", "browinnerup", "browouterupleft", "browouterupright", "eyebrowup"]) {
        Some(NamedShape::BrowUp)
    } else if ends(&["fclbrwangry", "browdownleft", "browdownright", "eyebrowdown"]) {
        Some(NamedShape::BrowDown)
    } else if ends(&["fclmthfun", "mouthsmileleft", "mouthsmileright"]) {
        Some(NamedShape::Smile)
    } else {
        None
    }
}

/// How open the mouth and eyes are right now (0 to 1), for the live meters.
#[derive(Resource, Default)]
pub struct FaceLevels {
    pub mouth: f32,
    pub blink: f32,
    /// Which vowel shapes the avatar has: A, I, U, E, O.
    pub vowel_shapes: [bool; VOWELS],
    /// Brows (-1 down to 1 up), smile (0 to 1) and where the eyes look
    /// (-1 to 1 across and down), as tracked.
    pub brow: f32,
    pub smile: f32,
    pub gaze: (f32, f32),
    /// What this avatar can show of them: brows, a smile, turning eyes.
    pub shows: [bool; 3],
}

/// How far each mouth shape (A, I, U, E, O) opens, and the mouth's overall
/// level (0 to 1). `camera` is how open the camera sees the mouth.
fn mouth_amounts(
    camera: f32,
    spoken: &ShownVoice,
    t: &TrackingSettings,
    v: &VoiceSettings,
    binds: &ExpressionBinds,
    wide: f32,
) -> ([f32; VOWELS], f32) {
    use voice::{A, E, I, O, U};
    let voice_on = v.enabled;
    let camera = if voice_on && v.mode == VoiceMode::VoiceOnly {
        0.0
    } else {
        (camera * t.mouth_gain).clamp(0.0, 1.0)
    };
    let spoken_level = if voice_on { spoken.level.clamp(0.0, 1.0) } else { 0.0 };
    let level = camera.max(spoken_level);
    // The camera can't tell vowels apart: it uses the chosen shape.
    let mut chosen = [0.0; VOWELS];
    match t.mouth_shape {
        MouthShape::A => chosen[A] = 1.0,
        MouthShape::O => chosen[O] = 1.0,
        MouthShape::Both => (chosen[A], chosen[O]) = (0.7, 0.7),
    }
    // ...but it sees a mouth held wide or pursed, which moves the shape
    // toward "ee" or "oo".
    if t.mouth_follows_shape {
        let (toward, share) = if wide > 0.0 { (I, wide.min(1.0) * 0.7) } else { (U, (-wide).min(1.0) * 0.7) };
        for amount in &mut chosen {
            *amount *= 1.0 - share;
        }
        chosen[toward] += share;
    }
    // Whichever opens the mouth more decides its shape.
    let said = if v.vowels { spoken.vowels } else { chosen };
    let voice_share = if spoken_level >= camera && spoken_level > 0.0 { 1.0 } else { 0.0 };
    let mut amounts = [0.0; VOWELS];
    for i in 0..VOWELS {
        amounts[i] = level * (voice_share * said[i] + (1.0 - voice_share) * chosen[i]);
    }
    // Shapes the avatar doesn't have go to the nearest one it has.
    if binds.mouth_i.is_empty() {
        amounts[A] += amounts[I] * 0.6;
        amounts[I] = 0.0;
    }
    if binds.mouth_e.is_empty() {
        amounts[A] += amounts[E] * 0.8;
        amounts[E] = 0.0;
    }
    if binds.mouth_u.is_empty() {
        amounts[O] += amounts[U];
        amounts[U] = 0.0;
    }
    if binds.mouth_o.is_empty() {
        amounts[A] += amounts[O];
        amounts[O] = 0.0;
    } else if binds.mouth.is_empty() {
        amounts[O] += amounts[A];
        amounts[A] = 0.0;
    }
    // Mouth range lets the shapes go past 100% for avatars with small mouths.
    let range = t.mouth_range.clamp(1.0, 3.0);
    (amounts.map(|a| a * range), level)
}

/// How closed each eye is: (both together, left, right), and their average.
fn blink_amounts(p: &FacePose, t: &TrackingSettings, binds: &ExpressionBinds) -> ([f32; 3], f32) {
    let blink_left = (p.blink_left * t.blink_gain).clamp(0.0, 1.0);
    let blink_right = (p.blink_right * t.blink_gain).clamp(0.0, 1.0);
    let both_eyes = (blink_left + blink_right) / 2.0;
    let separate_eyes = !binds.blink_left.is_empty() && !binds.blink_right.is_empty();
    if separate_eyes {
        ([0.0, blink_left, blink_right], both_eyes)
    } else {
        ([both_eyes, 0.0, 0.0], both_eyes)
    }
}

#[allow(clippy::too_many_arguments)]
fn pose_expressions(
    shown: Res<DisplayedPose>,
    spoken: Res<ShownVoice>,
    settings: Res<AppSettings>,
    binds: Option<Res<ExpressionBinds>>,
    mut levels: ResMut<FaceLevels>,
    mut meshes: Query<(&Name, &mut MorphWeights)>,
    bones: Query<&HumanBone>,
    test: Res<crate::faceshapes::FaceTest>,
    mut values: Local<Vec<f32>>,
) {
    use crate::faceshapes::FaceRole;
    use voice::{A, E, I, O, U};
    let empty = ExpressionBinds::default();
    let binds = binds.as_deref().unwrap_or(&empty);
    let t = &settings.tracking;
    // What the face cutouts show isn't moved on the avatar underneath: the
    // real eyes and mouth are there in its place. Brows go with them (with
    // real eyes, drawn brows moving above them look off).
    let (eyes_covered, mouth_covered) = settings.cutouts.covers();
    let brows_covered = settings.cutouts.enabled;
    let (mut mouth, mut mouth_level) =
        mouth_amounts(shown.0.mouth_open, &spoken, t, &settings.voice, binds, shown.0.mouth_wide);
    let (mut blink, mut blink_level) = blink_amounts(&shown.0, t, binds);
    if mouth_covered {
        (mouth, mouth_level) = ([0.0; VOWELS], 0.0);
    }
    if eyes_covered {
        (blink, blink_level) = ([0.0; 3], 0.0);
    }
    let range = t.mouth_range.clamp(1.0, 3.0);
    levels.mouth = mouth_level;
    levels.blink = blink_level;
    // Brows, smile and gaze, as far as they're wanted.
    let p = &shown.0;
    let gain = t.face_gain.clamp(0.0, 3.0);
    let mut consonants = spoken.consonants;
    let mut test_silence = false;
    let mut brow = if t.brows && !brows_covered { (p.brow_left + p.brow_right) / 2.0 * gain } else { 0.0 };
    let mut smile = if t.smile && !mouth_covered { (p.smile * gain).clamp(0.0, 1.0) } else { 0.0 };
    // Each side's own, for the shapes that are one side's.
    let (mut brow_left, mut brow_right) = if t.brows && !brows_covered { (p.brow_left * gain, p.brow_right * gain) } else { (0.0, 0.0) };
    let (mut smile_left, mut smile_right) = if t.fine { p.more.smiles(smile) } else { (smile, smile) };
    // The finer face, where it's wanted and not under a cutout.
    let mut fine = [0.0f32; crate::face_more::N];
    if t.fine {
        for (which, amount) in fine.iter_mut().enumerate() {
            let covered = match crate::face_more::part(which) {
                crate::face_more::Part::Eyes => eyes_covered,
                crate::face_more::Part::Mouth => mouth_covered,
                crate::face_more::Part::Rest => brows_covered,
            };
            if !covered {
                *amount = (p.more.fine[which] * gain).clamp(0.0, 1.0);
            }
        }
    }
    // The face-shape editor's test: one thing at a time, whatever the
    // camera sees.
    if let Some((role, amount)) = test.0.and_then(crate::faceshapes::test_step) {
        (mouth, blink, brow, smile, consonants) = ([0.0; VOWELS], [0.0; 3], 0.0, 0.0, [0.0; voice::CONSONANTS]);
        fine = [0.0; crate::face_more::N];
        match role {
            FaceRole::Smile => (smile_left, smile_right) = (amount, amount),
            FaceRole::BrowUp => (brow_left, brow_right) = (amount, amount),
            FaceRole::BrowDown => (brow_left, brow_right) = (-amount, -amount),
            _ => (smile_left, smile_right, brow_left, brow_right) = (0.0, 0.0, 0.0, 0.0),
        }
        match role {
            FaceRole::Blink => blink[0] = amount,
            FaceRole::BlinkLeft => blink[1] = amount,
            FaceRole::BlinkRight => blink[2] = amount,
            FaceRole::MouthA => mouth[A] = amount,
            FaceRole::MouthI => mouth[I] = amount,
            FaceRole::MouthU => mouth[U] = amount,
            FaceRole::MouthE => mouth[E] = amount,
            FaceRole::MouthO => mouth[O] = amount,
            FaceRole::Smile => smile = amount,
            FaceRole::BrowUp => brow = amount,
            FaceRole::BrowDown => brow = -amount,
            FaceRole::NotUsed => {}
            FaceRole::Consonant(which) => {
                if let Some(c) = consonants.get_mut(which as usize) {
                    *c = amount;
                }
            }
            FaceRole::Silence => test_silence = amount > 0.5,
        }
    }
    // A consonant takes the mouth from the vowels for its moment: its own
    // shape where the avatar has one; where it hasn't, the mouth closes
    // for a pop and narrows (toward "ee", teeth together) for a hiss.
    if !mouth_covered {
        for (which, &amount) in consonants.iter().enumerate() {
            if amount <= 0.0 {
                continue;
            }
            let has_shape = !binds.consonants[which].is_empty();
            let keep = match which {
                _ if has_shape => 1.0 - amount,
                voice::PP => 1.0 - amount,
                voice::FF | voice::TH => 1.0 - 0.75 * amount,
                voice::NN => 1.0 - 0.7 * amount,
                voice::RR => 1.0 - 0.35 * amount,
                _ => 1.0 - 0.6 * amount,
            };
            for m in &mut mouth {
                *m *= keep;
            }
            if has_shape {
                continue;
            }
            // (An "r" rounds the lips a little; the hisses made with the
            // teeth show them.)
            if which == voice::RR {
                if !binds.mouth_u.is_empty() {
                    mouth[U] = (mouth[U] + 0.25 * amount).min(1.0);
                }
            } else if !matches!(which, voice::PP | voice::FF | voice::TH | voice::NN) && !binds.mouth_i.is_empty() {
                mouth[I] = (mouth[I] + 0.3 * amount).min(1.0);
            }
        }
    } else {
        consonants = [0.0; voice::CONSONANTS];
    }
    let (look_x, look_y) = if t.gaze && !eyes_covered && binds.look_by_shapes {
        let g = t.gaze_gain.clamp(0.0, 3.0);
        ((p.gaze_x * g).clamp(-1.0, 1.0), (p.gaze_y * g).clamp(-1.0, 1.0))
    } else {
        (0.0, 0.0)
    };
    let eyes_turn = bones.iter().any(|b| matches!(b.name, BoneName::LeftEye | BoneName::RightEye));
    levels.brow = if brows_covered { 0.0 } else { (p.brow_left + p.brow_right) / 2.0 };
    levels.smile = if mouth_covered { 0.0 } else { p.smile };
    levels.gaze = if eyes_covered { (0.0, 0.0) } else { (p.gaze_x, p.gaze_y) };
    levels.shows = [
        !binds.brow_up.is_empty() || !binds.brow_down.is_empty(),
        !binds.smile.is_empty(),
        (eyes_turn && !binds.look_by_shapes) || binds.look.iter().any(|l| !l.is_empty()),
    ];
    levels.vowel_shapes = [
        !binds.mouth.is_empty(),
        !binds.mouth_i.is_empty(),
        !binds.mouth_u.is_empty(),
        !binds.mouth_e.is_empty(),
        !binds.mouth_o.is_empty(),
    ];
    if binds.is_empty() {
        return;
    }
    // The mouth at rest, while the voice moves the mouth and says nothing.
    let said = mouth.iter().copied().fold(0.0, f32::max).max(consonants.iter().copied().fold(0.0, f32::max));
    let silence = if test_silence { 1.0 } else if settings.voice.enabled && !mouth_covered { (1.0 - said * 3.0).clamp(0.0, 1.0) } else { 0.0 };
    // Each list of shapes with how far it goes: for a shape of both
    // sides, of the avatar's left, and of its right.
    let even = |amount: f32| [amount; 3];
    let mut driven: Vec<(&Vec<Bind>, [f32; 3])> = Vec::with_capacity(32 + crate::face_more::N);
    driven.extend(
        [
            (&binds.mouth, mouth[A]),
            (&binds.mouth_i, mouth[I]),
            (&binds.mouth_u, mouth[U]),
            (&binds.mouth_e, mouth[E]),
            (&binds.mouth_o, mouth[O]),
            (&binds.blink, blink[0]),
            (&binds.blink_left, blink[1]),
            (&binds.blink_right, blink[2]),
            (&binds.consonants[voice::SS], consonants[voice::SS]),
            (&binds.consonants[voice::CH], consonants[voice::CH]),
            (&binds.consonants[voice::FF], consonants[voice::FF]),
            (&binds.consonants[voice::PP], consonants[voice::PP]),
            (&binds.consonants[voice::KK], consonants[voice::KK]),
            (&binds.consonants[voice::DD], consonants[voice::DD]),
            (&binds.consonants[voice::TH], consonants[voice::TH]),
            (&binds.consonants[voice::NN], consonants[voice::NN]),
            (&binds.consonants[voice::RR], consonants[voice::RR]),
            (&binds.silence, silence),
            // (Turning like the head: positive is toward the avatar's left,
            // and down.)
            (&binds.look[LOOK_LEFT], look_x.max(0.0)),
            (&binds.look[LOOK_RIGHT], (-look_x).max(0.0)),
            (&binds.look[LOOK_UP], (-look_y).max(0.0)),
            (&binds.look[LOOK_DOWN], look_y.max(0.0)),
        ]
        .into_iter()
        .map(|(list, amount)| (list, even(amount))),
    );
    driven.push((&binds.brow_up, [brow, brow_left, brow_right].map(|b| b.clamp(0.0, 1.0))));
    driven.push((&binds.brow_down, [brow, brow_left, brow_right].map(|b| (-b).clamp(0.0, 1.0))));
    driven.push((&binds.smile, [smile, smile_left, smile_right]));
    driven.extend(binds.fine.iter().zip(fine).map(|(list, amount)| (list, even(amount))));
    driven.retain(|(list, _)| !list.is_empty());
    let any_sided = !binds.sided.is_empty();
    for (name, mut weights) in &mut meshes {
        let name = name.as_str();
        if !driven
            .iter()
            .any(|(list, _)| list.iter().any(|b| b.node == name))
        {
            continue;
        }
        // Start from the current weights, zero the ones we drive, then add.
        values.clear();
        values.extend_from_slice(weights.weights());
        for (list, _) in &driven {
            for bind in list.iter().filter(|b| b.node == name) {
                if let Some(v) = values.get_mut(bind.morph) {
                    *v = 0.0;
                }
            }
        }
        for (list, amounts) in &driven {
            for bind in list.iter().filter(|b| b.node == name) {
                let amount = match (amounts[1] != amounts[0] || amounts[2] != amounts[0]) && any_sided {
                    true => match binds.side_of(bind) {
                        Some(true) => amounts[1],
                        Some(false) => amounts[2],
                        None => amounts[0],
                    },
                    false => amounts[0],
                };
                if let Some(v) = values.get_mut(bind.morph) {
                    *v = (*v + bind.weight * amount).clamp(0.0, range);
                }
            }
        }
        // Only write when something changed, so the mesh is not re-uploaded.
        if weights.weights() != values.as_slice() {
            weights.weights_mut().copy_from_slice(&values);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arm_gives_so_its_hand_stays_put() {
        // An arm hanging forward and bent, like one on a desk.
        let (a, b) = (Vec3::new(0.28, 0.0, 0.0), Vec3::new(0.25, 0.0, 0.0));
        let upper = Quat::from_rotation_x(-0.4) * Quat::from_rotation_z(-1.1);
        let lower = Quat::from_rotation_y(-1.2);
        let wrist = upper * (a + lower * b);
        // Nothing moved: nothing changes.
        let (u, l) = hold_wrist(a, b, upper, lower, wrist);
        assert!(u.angle_between(upper) < 1e-4 && l.angle_between(lower) < 1e-4);
        // The shoulder moved (so the wrist is elsewhere, seen from it): the
        // arm reaches there, each part as long as it was.
        // (A few centimeters on an arm half a meter long, as a lean gives.)
        for moved in [Vec3::new(0.06, -0.02, 0.03), Vec3::new(-0.04, 0.02, -0.03), Vec3::new(0.0, 0.05, 0.0)] {
            let target = wrist - moved;
            let (u, l) = hold_wrist(a, b, upper, lower, target);
            let reached = u * (a + l * b);
            assert!(reached.distance(target) < 1e-4, "{reached:?} vs {target:?}");
            // It gave a little, not flipped over.
            let (du, dl) = (u.angle_between(upper), l.angle_between(lower));
            assert!(du < 0.6 && dl < 0.6, "{moved:?}: upper {du}, lower {dl}");
        }
        // Too far: it points there, nearly straight, and nothing breaks.
        let far = Vec3::new(0.0, -2.0, 1.0);
        let (u, l) = hold_wrist(a, b, upper, lower, far);
        let reached = u * (a + l * b);
        assert!(reached.normalize().dot(far.normalize()) > 0.999 && reached.length() < 0.531);
        // A straight arm bends rather than failing.
        let (u, l) = hold_wrist(a, b, Quat::IDENTITY, Quat::IDENTITY, Vec3::new(0.4, 0.0, 0.0));
        assert!((u * (a + l * b)).distance(Vec3::new(0.4, 0.0, 0.0)) < 1e-4);
    }

    #[test]
    fn the_body_follows_the_head() {
        let still = FacePose::default();
        assert!(body_turn(&still, 1.0, 1.0).angle_between(Quat::IDENTITY) < 1e-6);
        // The head moved toward the avatar's left: the top of the body
        // goes that way (+X).
        let moved = FacePose { body_shift: 1.0, ..still };
        let up = body_turn(&moved, 1.0, 1.0) * Vec3::Y;
        assert!(up.x > 0.2 && up.y > 0.9, "{up:?}");
        // Nearer: it leans toward the camera (+Z).
        let near = FacePose { body_near: 0.25, ..still };
        let up = body_turn(&near, 1.0, 1.0) * Vec3::Y;
        assert!(up.z > 0.15 && up.x.abs() < 1e-5, "{up:?}");
        // It takes a share of the head's turn, and never goes too far.
        let turned = FacePose { yaw: 0.8, ..still };
        let (yaw, _, _) = body_turn(&turned, 1.0, 1.0).to_euler(EulerRot::YXZ);
        assert!((yaw - 0.2).abs() < 1e-4, "{yaw}");
        let far = FacePose { body_shift: 2.0, ..still };
        assert!(body_turn(&far, 3.0, 1.0).angle_between(Quat::IDENTITY) <= BODY_MOST + 1e-4);
        // The head on top still ends up where it was tracked to look.
        let p = FacePose { yaw: 0.5, pitch: -0.2, roll: 0.1, body_shift: 0.7, body_near: 0.2, ..still };
        let head = Quat::from_euler(EulerRot::YXZ, p.yaw, p.pitch, p.roll);
        let body = body_turn(&p, 1.0, 1.0);
        assert!((body * (body.inverse() * head)).angle_between(head) < 1e-5);
    }

    #[test]
    fn finds_brow_and_smile_shapes_by_name() {
        assert_eq!(named_shape("Fcl_BRW_Surprised"), Some(NamedShape::BrowUp));
        assert_eq!(named_shape("blendShape3.browInnerUp"), Some(NamedShape::BrowUp));
        assert_eq!(named_shape("Fcl_BRW_Angry"), Some(NamedShape::BrowDown));
        assert_eq!(named_shape("BrowDownLeft"), Some(NamedShape::BrowDown));
        assert_eq!(named_shape("mouthSmile_Right"), Some(NamedShape::Smile));
        assert_eq!(named_shape("Fcl_MTH_Fun"), Some(NamedShape::Smile));
        // As real files have them: VRoid Studio's own export, a VRM 1.0
        // re-export of it, and VirtualCast's Seed-san.
        assert_eq!(named_shape("Face.M_F00_000_00_Fcl_BRW_Surprised"), Some(NamedShape::BrowUp));
        assert_eq!(named_shape("Face_Blendshape.Fcl_BRW_Angry"), Some(NamedShape::BrowDown));
        assert_eq!(named_shape("Face.M_F00_000_00_Fcl_MTH_Fun"), Some(NamedShape::Smile));
        assert_eq!(named_shape("eye_brow_up"), Some(NamedShape::BrowUp));
        assert_eq!(named_shape("eye_brow_down"), Some(NamedShape::BrowDown));
        // (One side only, or another part of the face: not these.)
        assert_eq!(named_shape("eye_brow_up_L"), None);
        assert_eq!(named_shape("Face.M_F00_000_00_Fcl_BRW_Joy"), None);
        // Whole-face expressions and other shapes are left alone.
        assert_eq!(named_shape("Fcl_ALL_Joy"), None);
        assert_eq!(named_shape("blendShape2.vrc_blink"), None);

        let json = serde_json::json!({
            "nodes": [{"name": "Face", "mesh": 0}, {"name": "Body", "mesh": 1}],
            "meshes": [
                {"primitives": [{"extras": {"targetNames": ["Fcl_BRW_Angry", "Fcl_BRW_Surprised", "Fcl_MTH_Fun", "Fcl_EYE_Close"]}}]},
                {"primitives": [{}]},
            ],
            "extensions": {"VRMC_vrm": {
                "lookAt": {"type": "expression"},
                "expressions": {"preset": {
                    "lookLeft": {"morphTargetBinds": [{"node": 0, "index": 3, "weight": 1.0}]},
                }},
            }},
        });
        let binds = parse_expressions(&json);
        let at = |list: &[Bind]| list.iter().map(|b| (b.node.clone(), b.morph)).collect::<Vec<_>>();
        assert_eq!(at(&binds.brow_down), [("Face".to_owned(), 0)]);
        assert_eq!(at(&binds.brow_up), [("Face".to_owned(), 1)]);
        assert_eq!(at(&binds.smile), [("Face".to_owned(), 2)]);
        assert_eq!(at(&binds.look[LOOK_LEFT]), [("Face".to_owned(), 3)]);
        assert!(binds.look_by_shapes && !binds.is_empty());
    }

    /// The whole way from a shown face to the shapes' weights, on an
    /// avatar with ARKit's names.
    #[test]
    fn the_face_moves_each_sides_own_shapes() {
        use bevy::ecs::system::RunSystemOnce;
        let json = serde_json::json!({
            "nodes": [{"name": "Face", "mesh": 0}],
            "meshes": [{"extras": {"targetNames": ["browDownLeft", "browDownRight", "browInnerUp", "mouthSmileLeft", "mouthSmileRight", "mouthFrownLeft", "mouthFrownRight", "cheekPuff"]}, "primitives": [{}]}],
        });
        let shown = |face: FacePose, fine: bool| -> Vec<f32> {
            let mut world = World::new();
            let mut settings = AppSettings(crate::settings::Settings::default());
            settings.0.tracking.fine = fine;
            world.insert_resource(settings);
            world.insert_resource(DisplayedPose(face));
            world.insert_resource(ShownVoice::default());
            world.insert_resource(parse_expressions(&json));
            world.insert_resource(FaceLevels::default());
            world.insert_resource(crate::faceshapes::FaceTest::default());
            let face = world.spawn((Name::new("Face"), MorphWeights::new(vec![0.0; 8], None).unwrap())).id();
            world.run_system_once(pose_expressions).unwrap();
            world.get::<MorphWeights>(face).unwrap().weights().to_vec()
        };
        let near = |a: &[f32], b: [f32; 8]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        // At rest nothing moves.
        assert!(near(&shown(FacePose::default(), true), [0.0; 8]));
        // The left brow down alone, a smile leaning left, the right corner
        // of the mouth down, cheeks puffed.
        let mut face = FacePose { brow_left: -1.0, smile: 0.5, ..FacePose::default() };
        face.more.smile_skew = 0.3;
        face.more.fine[crate::face_more::FROWN_RIGHT] = 0.6;
        face.more.fine[crate::face_more::named("cheekPuff").unwrap()] = 1.0;
        let w = shown(face, true);
        assert!(near(&w, [1.0, 0.0, 0.0, 0.8, 0.2, 0.0, 0.6, 1.0]), "{w:?}");
        // Both brows up: the shape for both sides.
        let w = shown(FacePose { brow_left: 1.0, brow_right: 1.0, ..FacePose::default() }, true);
        assert!(near(&w, [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]), "{w:?}");
        // With the finer face off: brows a side each as tracked, an even
        // smile, nothing else.
        let w = shown(face, false);
        assert!(near(&w, [1.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0, 0.0]), "{w:?}");
    }

    #[test]
    fn sided_and_finer_shapes_are_found_by_name() {
        let json = serde_json::json!({
            "nodes": [{"name": "Face", "mesh": 0}],
            "meshes": [{"extras": {"targetNames": ["browDownLeft", "browDownRight", "browInnerUp", "mouthSmileLeft", "mouthSmileRight", "mouthFrownLeft", "cheekPuff", "jawOpen"]}, "primitives": [{}]}],
        });
        let binds = parse_expressions(&json);
        let bind = |morph: usize| Bind { node: "Face".to_owned(), morph, weight: 1.0 };
        assert_eq!(binds.brow_down, [bind(0), bind(1)]);
        assert_eq!((binds.side_of(&bind(0)), binds.side_of(&bind(1)), binds.side_of(&bind(2))), (Some(true), Some(false), None));
        assert_eq!((binds.side_of(&bind(3)), binds.side_of(&bind(4))), (Some(true), Some(false)));
        assert_eq!(binds.fine[crate::face_more::FROWN_LEFT], [bind(5)]);
        assert_eq!(binds.fine[crate::face_more::named("cheekPuff").unwrap()], [bind(6)]);
        // (The jaw is the mouth's own business.)
        assert!(binds.fine.iter().flatten().all(|b| b.morph != 7));
        // An avatar with only these still has a face to move.
        let only = serde_json::json!({"nodes": [{"name": "Face", "mesh": 0}], "meshes": [{"extras": {"targetNames": ["tongueOut"]}, "primitives": [{}]}]});
        assert!(!parse_expressions(&only).is_empty());
    }

    #[test]
    fn a_wide_or_pursed_mouth_picks_the_shape() {
        use voice::{A, I, U};
        let all = Bind { node: "Face".into(), morph: 0, weight: 1.0 };
        let binds = ExpressionBinds {
            mouth: vec![all.clone()],
            mouth_i: vec![all.clone()],
            mouth_u: vec![all.clone()],
            mouth_e: vec![all.clone()],
            mouth_o: vec![all],
            ..Default::default()
        };
        let t = TrackingSettings::default();
        let quiet = ShownVoice::default();
        let off = VoiceSettings { enabled: false, ..Default::default() };
        let (plain, _) = mouth_amounts(1.0, &quiet, &t, &off, &binds, 0.0);
        assert!((plain[A] - 1.0).abs() < 1e-5 && plain[I] == 0.0);
        let (wide, _) = mouth_amounts(1.0, &quiet, &t, &off, &binds, 1.0);
        assert!((wide[I] - 0.7).abs() < 1e-5 && (wide[A] - 0.3).abs() < 1e-5, "{wide:?}");
        let (pursed, _) = mouth_amounts(1.0, &quiet, &t, &off, &binds, -0.5);
        assert!((pursed[U] - 0.35).abs() < 1e-5 && (pursed[A] - 0.65).abs() < 1e-5, "{pursed:?}");
        // Switched off, the chosen shape stays.
        let fixed = TrackingSettings { mouth_follows_shape: false, ..t };
        assert_eq!(mouth_amounts(1.0, &quiet, &fixed, &off, &binds, 1.0).0, plain);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((
            tracking_keys,
            load_expressions,
            find_bones,
            follow_tracking,
            follow_voice,
            follow_hands,
            pose_bones,
            pose_expressions,
        ));
    }

    #[test]
    fn a_tracked_hand_takes_the_arm_over_and_gives_it_back() {
        use crate::hands::{HandPose, JOINTS};
        let hand = HandPose { offset: [-2.0, 0.5], depth: 0.8, joints: [[0.0; 3]; JOINTS] };
        let mut shown = ShownHand::default();
        ease_hand(&mut shown, Some(&hand), Side::Left, &handrig::HandFit::NONE, 1.0 / 30.0);
        // Seen for the first time: it starts where the hand is.
        assert_eq!(shown.target, handrig::wrist_target(&hand, Side::Left, &handrig::HandFit::NONE));
        assert!(shown.weight > 0.0 && shown.weight < 0.5);
        for _ in 0..30 {
            ease_hand(&mut shown, Some(&hand), Side::Left, &handrig::HandFit::NONE, 1.0 / 30.0);
        }
        assert!(shown.weight > 0.99);
        // The arm's bones get turns that put the wrist there.
        let at = |name: BoneName| match name {
            BoneName::LeftUpperArm => Some(Vec3::new(0.15, 1.3, 0.0)),
            BoneName::LeftLowerArm => Some(Vec3::new(0.42, 1.3, 0.0)),
            BoneName::LeftHand => Some(Vec3::new(0.67, 1.3, 0.0)),
            _ => None,
        };
        let mut turns = Vec::new();
        hand_turns(&mut shown, Side::Left, &handrig::HandFit::NONE, true, Quat::IDENTITY, 1.0 / 30.0, at, &mut turns);
        assert_eq!(turns.len(), 3 + 15);
        let (upper, lower) = (turns[0].1, turns[1].1);
        let wrist = upper * Vec3::new(0.27, 0.0, 0.0) + upper * lower * Vec3::new(0.25, 0.0, 0.0);
        assert!((wrist / 0.52 - shown.target).length() < 1e-3, "{wrist}");
        // An avatar without arm bones is left alone.
        let mut none = Vec::new();
        hand_turns(&mut shown, Side::Left, &handrig::HandFit::NONE, true, Quat::IDENTITY, 1.0 / 30.0, |_| None, &mut none);
        assert!(none.is_empty());
        // Hand out of sight: the arm stays for a moment (it's often back
        // at once), then goes back to the pose, gradually.
        let held = shown.weight;
        for _ in 0..10 {
            ease_hand(&mut shown, None, Side::Left, &handrig::HandFit::NONE, 1.0 / 30.0);
        }
        assert_eq!(shown.weight, held);
        // (Seen again in that time, it's held from then on again.)
        ease_hand(&mut shown, Some(&hand), Side::Left, &handrig::HandFit::NONE, 1.0 / 30.0);
        for _ in 0..10 {
            ease_hand(&mut shown, None, Side::Left, &handrig::HandFit::NONE, 1.0 / 30.0);
        }
        assert!(shown.weight >= held);
        for _ in 0..5 {
            ease_hand(&mut shown, None, Side::Left, &handrig::HandFit::NONE, 1.0 / 30.0);
        }
        assert!(shown.weight < 0.99 && shown.weight > 0.5);
        for _ in 0..200 {
            ease_hand(&mut shown, None, Side::Left, &handrig::HandFit::NONE, 1.0 / 30.0);
        }
        assert_eq!(shown.weight, 0.0);
    }

    fn bind() -> Vec<Bind> {
        vec![Bind { node: "Face".into(), morph: 0, weight: 1.0 }]
    }

    #[test]
    fn your_fingers_win_over_a_chosen_shape_while_seen() {
        assert_eq!(grip_strength(false, 0.0), 1.0);
        assert_eq!(grip_strength(false, 1.0), 0.0);
        assert!((grip_strength(false, 0.25) - 0.75).abs() < 1e-6);
        // On its mouse or keyboard, the prop's shape holds.
        assert_eq!(grip_strength(true, 0.6), 1.0);
    }

    #[test]
    fn a_hand_let_go_stays_above_the_desk() {
        // The desk's mouse is half an arm under the shoulder.
        let floor = Some(-0.5);
        // Your hand lower than that (as the camera often has it): raised to
        // the desk, where it is across and forward kept.
        assert_eq!(above_floor(Vec3::new(-0.2, -0.9, 0.4), floor), Vec3::new(-0.2, -0.5, 0.4));
        // Higher (lifted, waving): left alone. No prop: left alone.
        assert_eq!(above_floor(Vec3::new(-0.2, 0.1, 0.4), floor), Vec3::new(-0.2, 0.1, 0.4));
        assert_eq!(above_floor(Vec3::new(-0.2, -0.9, 0.4), None), Vec3::new(-0.2, -0.9, 0.4));
    }

    #[test]
    fn a_resting_hand_lets_go_and_comes_back() {
        let range = 0.15;
        // Not seen: on its prop, wherever it was last seen.
        assert!(stays_on(false, 0.0, 0.8, range) && stays_on(true, 0.1, 0.0, range));
        // Seen away from the prop (moved off it, or lifted): let go. Seen at
        // the prop (the camera sees your hand on the keyboard): stays.
        assert!(!stays_on(true, 0.9, 0.3, range));
        assert!(stays_on(true, 0.9, 0.0, range) && stays_on(false, 0.9, 0.1, range));
        // In between it stays as it was, so it doesn't flicker.
        assert!(stays_on(true, 0.5, 0.4, range) && !stays_on(false, 0.5, 0.4, range));
        assert!(stays_on(true, 0.9, 0.18, range) && !stays_on(false, 0.9, 0.18, range));
        // A shorter range lets go sooner.
        assert!(!stays_on(true, 0.9, 0.12, 0.05));
        // Followed through time: moved away, then lost for a frame (it
        // falls a little): still let go.
        let mut on = true;
        for (tracked, away) in [(0.2, 0.3), (0.5, 0.3), (0.8, 0.3), (0.95, 0.3), (0.6, 0.3), (0.9, 0.3)] {
            on = stays_on(on, tracked, away, range);
        }
        assert!(!on);
    }

    #[test]
    fn the_elbow_stays_above_the_desk() {
        // Shoulder at the desk's height, wrist forward on the desk, elbow
        // hanging under it.
        let (shoulder, wrist) = (Vec3::ZERO, Vec3::new(0.0, 0.0, 0.4));
        let to_elbow = Vec3::new(0.05, -0.15, 0.2);
        let turn = elbow_above(shoulder, to_elbow, wrist, 0.0);
        let elbow = shoulder + turn * to_elbow;
        // Raised to the desk (and no further), the wrist where it was, and
        // the upper arm as long.
        assert!(elbow.y.abs() < 1e-4, "{elbow}");
        assert!((turn * (wrist - shoulder) - (wrist - shoulder)).length() < 1e-5);
        assert!((elbow.length() - to_elbow.length()).abs() < 1e-5);
        // Already above: nothing.
        assert_eq!(elbow_above(shoulder, Vec3::new(0.05, 0.1, 0.2), wrist, 0.0), Quat::IDENTITY);
        // Can't get that high: as high as it goes.
        let turn = elbow_above(shoulder, to_elbow, wrist, 1.0);
        let highest = (turn * to_elbow).y;
        assert!(highest > 0.15 && highest <= to_elbow.length() + 1e-5, "{highest}");
    }

    #[test]
    fn the_real_mouse_moves_the_avatars() {
        let arm = 0.5;
        let fingers = Vec3::Z;
        // Pointer in the middle: where it was put.
        assert_eq!(pointer_slide(Vec2::ZERO, fingers, arm), Vec3::ZERO);
        // To the right of the screens: toward the avatar's own right (-X).
        let right = pointer_slide(Vec2::new(1.0, 0.0), fingers, arm);
        assert!(right.x < -0.05 && right.z.abs() < 1e-6 && right.y == 0.0, "{right}");
        // Up the screen: away from the body.
        let up = pointer_slide(Vec2::new(0.0, -1.0), fingers, arm);
        assert!(up.z > 0.03 && up.x.abs() < 1e-6, "{up}");
        // Never further than a tracked hand could take it.
        assert!(pointer_slide(Vec2::new(1.0, 1.0), fingers, arm).length() <= SLIDE_REACH * arm);
    }

    #[test]
    fn a_hand_slides_its_prop_level_and_not_too_far() {
        // A tracked hand up, out and forward of where the pose has it: the
        // hand goes across and forward, not up.
        let by = slide_by(Vec3::new(0.05, 0.3, -0.04), 1.0, 0.5);
        assert_eq!(by, Vec3::new(0.05, 0.0, -0.04));
        // While tracking is still taking the hand over, part of the way.
        assert_eq!(slide_by(Vec3::new(0.05, 0.3, -0.04), 0.5, 0.5), Vec3::new(0.025, 0.0, -0.02));
        assert_eq!(slide_by(Vec3::new(0.05, 0.3, -0.04), 0.0, 0.5), Vec3::ZERO);
        // A hand far away (raised to the face) takes it only so far.
        let far = slide_by(Vec3::new(0.6, 0.5, 0.8), 1.0, 0.5);
        assert!((far.length() - SLIDE_REACH * 0.5).abs() < 1e-5 && far.y == 0.0);
        assert!(far.normalize().dot(Vec3::new(0.6, 0.0, 0.8).normalize()) > 0.999);
    }

    #[test]
    fn eyes_turn_as_far_as_the_avatar_says() {
        // VRoid Studio's own export (VRM 0), then a VRM 1.0 file.
        let old = serde_json::json!({"extensions": {"VRM": {"firstPerson": {
            "lookAtTypeName": "Bone",
            "lookAtHorizontalInner": {"xRange": 90, "yRange": 8},
            "lookAtHorizontalOuter": {"xRange": 90, "yRange": 12},
            "lookAtVerticalDown": {"xRange": 90, "yRange": 10},
            "lookAtVerticalUp": {"xRange": 90, "yRange": 14},
        }}}});
        assert_eq!(parse_expressions(&old).eye_range, Some([10.0, 10.0, 14.0]));
        let new = serde_json::json!({"extensions": {"VRMC_vrm": {"lookAt": {
            "type": "bone",
            "rangeMapHorizontalInner": {"inputMaxValue": 90, "outputScale": 6},
            "rangeMapHorizontalOuter": {"inputMaxValue": 90, "outputScale": 6},
            "rangeMapVerticalDown": {"inputMaxValue": 90, "outputScale": 500},
        }}}});
        assert_eq!(parse_expressions(&new).eye_range, Some([6.0, 30.0, EYE_RANGE[2]]));
        // Eyes moved by face shapes have no such range.
        let shapes = serde_json::json!({"extensions": {"VRMC_vrm": {"lookAt": {"type": "expression"}}}});
        assert_eq!(parse_expressions(&shapes).eye_range, None);

        // Looking down turns the eye about +X, up the other way, each
        // within its own range.
        let (_, down, _) = eye_turn(0.0, 1.0, [10.0, 8.0, 20.0]).to_euler(EulerRot::YXZ);
        let (_, up, _) = eye_turn(0.0, -1.0, [10.0, 8.0, 20.0]).to_euler(EulerRot::YXZ);
        assert!((down.to_degrees() - 8.0).abs() < 0.01 && (up.to_degrees() + 20.0).abs() < 0.01);
        let (across, _, _) = eye_turn(3.0, 0.0, [10.0, 8.0, 20.0]).to_euler(EulerRot::YXZ);
        assert!((across.to_degrees() - 10.0).abs() < 0.01);
    }

    fn all_vowels() -> ExpressionBinds {
        ExpressionBinds {
            mouth: bind(),
            mouth_i: bind(),
            mouth_u: bind(),
            mouth_e: bind(),
            mouth_o: bind(),
            ..ExpressionBinds::default()
        }
    }

    fn saying(vowel: usize, level: f32) -> ShownVoice {
        let mut vowels = [0.0; VOWELS];
        vowels[vowel] = 1.0;
        ShownVoice { level, vowels, ..Default::default() }
    }

    #[test]
    fn voice_and_camera_share_the_mouth() {
        use voice::{A, E, I, O, U};
        let t = TrackingSettings::default();
        let on = VoiceSettings { enabled: true, ..VoiceSettings::default() };
        let binds = all_vowels();

        // Voice off: the camera alone, in the chosen shape, as before.
        let off = VoiceSettings::default();
        let (m, level) = mouth_amounts(0.5, &saying(I, 1.0), &t, &off, &binds, 0.0);
        assert_eq!((m, level), ([0.5, 0.0, 0.0, 0.0, 0.0], 0.5));

        // Face lost (camera 0): the voice moves the mouth, in its vowel.
        let (m, level) = mouth_amounts(0.0, &saying(I, 0.8), &t, &on, &binds, 0.0);
        assert_eq!(level, 0.8);
        assert_eq!(m, [0.0, 0.8, 0.0, 0.0, 0.0]);

        // Both: whichever opens the mouth more.
        let (m, level) = mouth_amounts(0.9, &saying(O, 0.3), &t, &on, &binds, 0.0);
        assert_eq!((m[A], m[O], level), (0.9, 0.0, 0.9));
        let (m, level) = mouth_amounts(0.2, &saying(O, 0.6), &t, &on, &binds, 0.0);
        assert_eq!((m[A], m[O], level), (0.0, 0.6, 0.6));

        // Voice only: the camera's mouth is ignored.
        let only = VoiceSettings { mode: VoiceMode::VoiceOnly, ..on.clone() };
        let (m, level) = mouth_amounts(1.0, &saying(E, 0.0), &t, &only, &binds, 0.0);
        assert_eq!((m, level), ([0.0; VOWELS], 0.0));

        // Vowel shapes off: the voice uses the chosen shape.
        let plain = VoiceSettings { vowels: false, ..on.clone() };
        let (m, _) = mouth_amounts(0.0, &saying(U, 0.5), &t, &plain, &binds, 0.0);
        assert_eq!(m, [0.5, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn missing_vowel_shapes_fall_back() {
        use voice::{A, O};
        let t = TrackingSettings::default();
        let on = VoiceSettings { enabled: true, ..VoiceSettings::default() };
        // An avatar with only A and O.
        let two = ExpressionBinds { mouth: bind(), mouth_o: bind(), ..ExpressionBinds::default() };
        let (m, _) = mouth_amounts(0.0, &saying(voice::U, 1.0), &t, &on, &two, 0.0);
        assert_eq!((m[A], m[O]), (0.0, 1.0));
        let (m, _) = mouth_amounts(0.0, &saying(voice::I, 1.0), &t, &on, &two, 0.0);
        assert!((m[A] - 0.6).abs() < 1e-6 && m[O] == 0.0);
        // Only A: everything opens it.
        let one = ExpressionBinds { mouth: bind(), ..ExpressionBinds::default() };
        for vowel in 0..VOWELS {
            let (m, _) = mouth_amounts(0.0, &saying(vowel, 1.0), &t, &on, &one, 0.0);
            assert!(m[A] > 0.5, "vowel {vowel}");
            assert_eq!(m[1..], [0.0; 4]);
        }
        // Only O (no A).
        let o_only = ExpressionBinds { mouth_o: bind(), ..ExpressionBinds::default() };
        let (m, _) = mouth_amounts(0.7, &ShownVoice::default(), &t, &VoiceSettings::default(), &o_only, 0.0);
        assert_eq!((m[A], m[O]), (0.0, 0.7));
        // Mouth range goes past 100%.
        let wide = TrackingSettings { mouth_range: 2.0, ..t };
        let (m, level) = mouth_amounts(1.0, &ShownVoice::default(), &wide, &VoiceSettings::default(), &one, 0.0);
        assert_eq!((m[A], level), (2.0, 1.0));
    }

    #[test]
    fn the_voice_opens_fast_and_closes_softly() {
        let loud = voice::Voice { level: 1.0, db: -20.0, vowels: [0.0, 0.0, 0.0, 0.0, 1.0], ..Default::default() };
        let quiet = voice::Voice::default();
        let mut shown = ShownVoice::default();
        // Three frames at 60 fps: most of the way open, and turning to "O".
        for _ in 0..3 {
            ease_voice(&mut shown, loud, VoiceMode::WithCamera, true, 1.0 / 60.0);
        }
        assert!(shown.level > 0.9, "{}", shown.level);
        assert!(shown.vowels[voice::O] > 0.6);
        // Three frames of silence: still partly open, and the vowel stays.
        for _ in 0..3 {
            ease_voice(&mut shown, quiet, VoiceMode::WithCamera, true, 1.0 / 60.0);
        }
        assert!(shown.level > 0.3 && shown.level < 0.6, "{}", shown.level);
        assert!(shown.vowels[voice::O] > 0.6);
        for _ in 0..120 {
            ease_voice(&mut shown, quiet, VoiceMode::WithCamera, true, 1.0 / 60.0);
        }
        assert_eq!(shown.level, 0.0);
        // "Only when the face is lost": nothing while the face is tracked.
        ease_voice(&mut shown, loud, VoiceMode::FaceLost, true, 1.0 / 60.0);
        assert_eq!(shown.level, 0.0);
        ease_voice(&mut shown, loud, VoiceMode::FaceLost, false, 1.0 / 60.0);
        assert!(shown.level > 0.0);
    }

    #[test]
    fn reads_the_vowel_shapes() {
        let v0: Value = serde_json::from_str(
            r#"{"nodes": [{"name": "Face", "mesh": 0}],
              "extensions": {"VRM": {"blendShapeMaster": {"blendShapeGroups": [
                {"presetName": "i", "binds": [{"mesh": 0, "index": 1, "weight": 100}]},
                {"presetName": "u", "binds": [{"mesh": 0, "index": 2, "weight": 100}]},
                {"presetName": "e", "binds": [{"mesh": 0, "index": 3, "weight": 100}]}
              ]}}}}"#,
        )
        .expect("valid json");
        let b = parse_expressions(&v0);
        assert_eq!((b.mouth_i[0].morph, b.mouth_u[0].morph, b.mouth_e[0].morph), (1, 2, 3));
        let v1: Value = serde_json::from_str(
            r#"{"nodes": [{"name": "Face"}],
              "extensions": {"VRMC_vrm": {"expressions": {"preset": {
                "ih": {"morphTargetBinds": [{"node": 0, "index": 4, "weight": 1.0}]},
                "ou": {"morphTargetBinds": [{"node": 0, "index": 5, "weight": 1.0}]},
                "ee": {"morphTargetBinds": [{"node": 0, "index": 6, "weight": 1.0}]}
              }}}}}"#,
        )
        .expect("valid json");
        let b = parse_expressions(&v1);
        assert_eq!((b.mouth_i[0].morph, b.mouth_u[0].morph, b.mouth_e[0].morph), (4, 5, 6));
    }

    #[test]
    fn parses_vrm0_expressions() {
        let json: Value = serde_json::from_str(
            r#"{
              "nodes": [{"name": "Body", "mesh": 0}, {"name": "Hair"}, {"mesh": 0}],
              "extensions": {"VRM": {"blendShapeMaster": {"blendShapeGroups": [
                {"presetName": "a", "binds": [{"mesh": 0, "index": 13, "weight": 100}]},
                {"presetName": "blink", "binds": [{"mesh": 0, "index": 14, "weight": 50}]},
                {"presetName": "blink_l", "binds": []},
                {"presetName": "joy", "binds": [{"mesh": 0, "index": 1, "weight": 100}]}
              ]}}}
            }"#,
        )
        .expect("valid json");
        let binds = parse_expressions(&json);
        assert_eq!(
            binds.mouth,
            vec![
                Bind {
                    node: "Body".into(),
                    morph: 13,
                    weight: 1.0
                },
                Bind {
                    node: "Node2".into(),
                    morph: 13,
                    weight: 1.0
                },
            ]
        );
        assert_eq!(binds.blink.len(), 2);
        assert!((binds.blink[0].weight - 0.5).abs() < 1e-6);
        assert!(binds.blink_left.is_empty() && binds.blink_right.is_empty());
    }

    #[test]
    fn parses_vrm1_expressions() {
        let json: Value = serde_json::from_str(
            r#"{
              "nodes": [{"name": "Face"}],
              "extensions": {"VRMC_vrm": {"expressions": {"preset": {
                "aa": {"morphTargetBinds": [{"node": 0, "index": 3, "weight": 1.0}]},
                "blinkLeft": {"morphTargetBinds": [{"node": 0, "index": 5, "weight": 0.8}]},
                "blinkRight": {"morphTargetBinds": [{"node": 0, "index": 6, "weight": 1.0}]}
              }}}}
            }"#,
        )
        .expect("valid json");
        let binds = parse_expressions(&json);
        assert_eq!(binds.mouth[0].morph, 3);
        assert_eq!(binds.blink_left[0].morph, 5);
        assert_eq!(binds.blink_right[0].node, "Face");
        assert!(binds.blink.is_empty());
    }

    #[test]
    fn neck_and_head_parts_compose_to_full_turn() {
        let turn = Quat::from_euler(EulerRot::YXZ, 0.6, -0.3, 0.2);
        let combined = turn_part(turn, 0.0, NECK_SHARE) * turn_part(turn, NECK_SHARE, 1.0);
        assert!(combined.angle_between(turn) < 1e-4);
    }

    #[test]
    fn arms_down_lowers_both_arms() {
        let pose = PoseSettings {
            arms_down: 90.0,
            ..PoseSettings::default()
        };
        // In the T-pose the avatar's left arm points to +X (it faces +Z).
        let left = quick_pose(BoneName::LeftUpperArm, &pose).expect("left arm") * Vec3::X;
        let right = quick_pose(BoneName::RightUpperArm, &pose).expect("right arm") * Vec3::NEG_X;
        assert!(left.distance(Vec3::NEG_Y) < 1e-4, "{left}");
        assert!(right.distance(Vec3::NEG_Y) < 1e-4, "{right}");
    }

    #[test]
    fn elbows_bend_forward() {
        let pose = PoseSettings {
            arms_down: 0.0,
            elbow_bend: 90.0,
            ..PoseSettings::default()
        };
        let left = quick_pose(BoneName::LeftLowerArm, &pose).expect("left") * Vec3::X;
        let right = quick_pose(BoneName::RightLowerArm, &pose).expect("right") * Vec3::NEG_X;
        assert!(left.distance(Vec3::Z) < 1e-4, "{left}");
        assert!(right.distance(Vec3::Z) < 1e-4, "{right}");
    }

    #[test]
    fn lean_tips_the_spine_toward_the_camera() {
        let pose = PoseSettings {
            lean: 20.0,
            ..PoseSettings::default()
        };
        let up = quick_pose(BoneName::Spine, &pose).expect("spine") * Vec3::Y;
        assert!(up.z > 0.3, "{up}");
    }

    #[test]
    fn bone_names_round_trip() {
        for name in ["Head", "LeftUpperArm", "RightHand", "Hips"] {
            let bone = bone_from_name(name).expect("known bone");
            assert_eq!(bone_name(bone), name);
        }
        assert!(bone_from_name("Tail").is_none());
    }
}
