//! From tracked hands (`hands`) to the avatar's arms, hands and fingers.
//! Plain math, used by `rig`.
//!
//! Everything here is in the avatar's own space: X to its left, Y up, Z
//! forward (toward the camera). The avatar mirrors you, like the head does:
//! your right hand moves the arm on the right of the screen, which is the
//! avatar's left. Turning the camera's picture into that space is the same
//! as flipping all three of its axes (x right, y down, z away).

use bevy::math::{Mat3, Quat, Vec3};

use crate::hands::{HandPose, INDEX_MCP, JOINTS, MIDDLE_MCP, PINKY_MCP, WRIST};

/// A real face's width as a part of a real arm's length (shoulder to
/// wrist): 15 cm of 55 cm. Hands are measured in face widths, arms reach
/// in arm lengths, so the avatar's reach matches yours whatever its size.
const FACE_PER_ARM: f32 = 0.15 / 0.55;
/// Your shoulder from the middle of your face, in face widths: out to the
/// side, and down.
const SHOULDER_OUT: f32 = 1.15;
const SHOULDER_DOWN: f32 = 1.5;
/// How far your face is from the camera, in arm lengths (about 60 cm).
const FACE_DISTANCE: f32 = 0.6 / 0.55;

/// Which of the avatar's arms: its left is +1 (toward +X), its right -1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn sign(self) -> f32 {
        match self {
            Side::Left => 1.0,
            Side::Right => -1.0,
        }
    }
}

fn to_avatar(p: [f32; 3]) -> Vec3 {
    Vec3::new(-p[0], -p[1], -p[2])
}

/// How tracked hands are fitted to the avatar: overall reach, how far each
/// way (sideways, up and down, toward the camera), and a shift (arm lengths:
/// outward, up, forward). From the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandFit {
    pub reach: f32,
    pub range: [f32; 3],
    pub offset: [f32; 3],
}

impl HandFit {
    #[cfg(test)]
    pub const NONE: HandFit = HandFit { reach: 1.0, range: [1.0; 3], offset: [0.0; 3] };

    pub fn of(t: &crate::settings::TrackingSettings) -> Self {
        Self { reach: t.hand_reach, range: t.hand_range, offset: t.hand_offset }
    }
}

/// Where your wrist is, as the avatar's arm would have it with nothing
/// fitted: from its shoulder, in arm lengths (from fixed body proportions).
pub fn raw_wrist(hand: &HandPose, side: Side) -> Vec3 {
    let x = (-hand.offset[0] - side.sign() * SHOULDER_OUT) * FACE_PER_ARM;
    let y = (-hand.offset[1] + SHOULDER_DOWN) * FACE_PER_ARM;
    // Nearer the camera than the face: forward. The shoulders sit a little
    // behind the face.
    let z = FACE_DISTANCE * (1.0 - hand.depth) + 0.15;
    Vec3::new(x, y, z)
}

/// Where the avatar's wrist should be, from its shoulder, in arm lengths.
pub fn wrist_target(hand: &HandPose, side: Side, fit: &HandFit) -> Vec3 {
    let raw = raw_wrist(hand, side);
    let range = Vec3::from_array(fit.range).clamp(Vec3::splat(0.2), Vec3::splat(4.0));
    // (Outward is the arm's own side.)
    let offset = Vec3::from_array(fit.offset) * Vec3::new(side.sign(), 1.0, 1.0);
    let at = raw * range + offset;
    Vec3::new(at.x, at.y, at.z.clamp(-0.1, 0.95)) * fit.reach.clamp(0.3, 2.0)
}

/// How much to shrink (or stretch) the part of a wrist's place that's
/// inward of its shoulder, so that your hands meet when the avatar's do.
/// A wrist is placed in arm lengths from the shoulder, and the avatar's
/// shoulders may be nearer together, by its arms, than yours (or a hand
/// fit may have moved everything inward): then its hands met, and
/// crossed, while yours were still well apart. `half_shoulders`: half the
/// way between the avatar's shoulders, in its arm lengths.
pub fn inward_scale(fit: &HandFit, half_shoulders: f32) -> f32 {
    // Where the middle of your body is, inward of your shoulder, as
    // `wrist_target` has it.
    let range = fit.range[0].clamp(0.2, 4.0);
    let yours = (SHOULDER_OUT * FACE_PER_ARM * range - fit.offset[0]) * fit.reach.clamp(0.3, 2.0);
    if yours < 0.05 || half_shoulders < 0.01 {
        return 1.0;
    }
    (half_shoulders / yours).clamp(0.25, 4.0)
}

/// A wrist's place with what's inward of the shoulder scaled (see
/// `inward_scale`). Outward of the shoulder it's left as it is.
pub fn toward_middle(target: Vec3, side: Side, scale: f32) -> Vec3 {
    let outward = target.x * side.sign();
    if outward < 0.0 { Vec3::new(target.x * scale, target.y, target.z) } else { target }
}

/// Where a calibration pose puts the avatar's wrist (arm lengths from the
/// shoulder; x outward): hands up beside the face with the elbows down,
/// and reaching straight toward the camera.
/// (Beside the face is about a quarter of an arm above the shoulder on a
/// person: it was 0.05, at the shoulder, and every calibrated hand sat
/// a quarter of an arm too low.)
pub const BESIDE_FACE: Vec3 = Vec3::new(0.0, 0.25, 0.25);
pub const REACHING: Vec3 = Vec3::new(0.0, 0.0, 0.9);

/// A hand fit from where your wrists were (`raw_wrist`, x made outward)
/// in the two calibration poses: shifted so the first lands on
/// `BESIDE_FACE`, and stretched toward the camera so the second lands on
/// `REACHING` (when they're far enough apart to tell). Sideways and up and
/// down keep the range they had.
pub fn fit_from(beside: Vec3, reaching: Option<Vec3>, range: [f32; 3]) -> HandFit {
    let mut range = range;
    if let Some(reaching) = reaching {
        let moved = reaching.z - beside.z;
        if moved > 0.05 {
            range[2] = ((REACHING.z - BESIDE_FACE.z) / moved).clamp(0.3, 3.0);
        }
    }
    let offset = BESIDE_FACE - beside * Vec3::from_array(range);
    HandFit { reach: 1.0, range, offset: offset.to_array() }
}

/// How far a person's eyes are above their shoulders, in arm lengths, as
/// hands are placed for (see `raw_wrist`).
const EYES_ABOVE_SHOULDER: f32 = 0.38;

/// How much to stretch hands' heights for an avatar whose eyes are this far
/// above its shoulders (in its arm lengths): a big head on short arms has
/// its face higher above its shoulders for its arms, and a hand held by
/// your face should be by its face, not by its chin.
pub fn height_scale(eyes_above_shoulder: f32) -> f32 {
    if !eyes_above_shoulder.is_finite() || eyes_above_shoulder <= 0.05 {
        return 1.0;
    }
    (eyes_above_shoulder / EYES_ABOVE_SHOULDER).clamp(0.75, 1.6)
}

/// A wrist's place (from the shoulder, in arm lengths) moved out of the
/// avatar's head if it's inside: the head is taken for a ball behind the
/// eyes, as wide as a face with eyes that far apart. `shoulder`, the eyes:
/// where they are at rest, in the avatar's space; `reach`: the arm's
/// length there.
pub fn out_of_head(target: Vec3, shoulder: Vec3, reach: f32, left_eye: Vec3, right_eye: Vec3) -> Vec3 {
    // (A face is about 2.4 times as wide as its eyes are apart.)
    let width = (left_eye - right_eye).length() * 2.4;
    let radius = width * 0.6;
    // (The eyes are at the front of it: forward is +Z.)
    let center = (left_eye + right_eye) / 2.0 - Vec3::Z * width * 0.3;
    let wrist = shoulder + target * reach;
    let away = wrist - center;
    if radius <= 1e-4 || away.length() >= radius {
        return target;
    }
    // Out the way it's already off-center; dead center, forward.
    let out = center + away.try_normalize().unwrap_or(Vec3::Z) * radius;
    (out - shoulder) / reach
}

/// The arm at rest, from the avatar's own bones (any unit; only directions
/// and proportions matter).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmRest {
    /// Shoulder to elbow, and elbow to wrist.
    pub upper: Vec3,
    pub lower: Vec3,
}

/// Turns for the upper and lower arm that put the wrist at `target` (from
/// the shoulder, in arm lengths), elbow down and a little out. Each turn is
/// in the space carried along by the bone above it.
pub fn solve_arm(rest: &ArmRest, target: Vec3, side: Side) -> (Quat, Quat) {
    let (a, b) = (rest.upper.length().max(1e-5), rest.lower.length().max(1e-5));
    let total = a + b;
    let mut t = target * total;
    // Within reach, and never folded onto the shoulder.
    let c = t.length().clamp(0.25 * total, 0.985 * total);
    t = t.normalize_or(Vec3::new(side.sign(), -1.0, 0.3).normalize()) * c;
    let dir = t / c;
    // The triangle shoulder, elbow, wrist: the angle at the shoulder.
    let cos = ((a * a + c * c - b * b) / (2.0 * a * c)).clamp(-1.0, 1.0);
    let sin = (1.0 - cos * cos).sqrt();
    // Which way the elbow goes: down, outward, a little back.
    let pole = Vec3::new(side.sign() * 0.6, -1.0, -0.4);
    let bend = (pole - dir * pole.dot(dir)).normalize_or(Vec3::NEG_Y);
    let elbow = (dir * cos + bend * sin) * a;
    let upper_dir = elbow / a;
    let lower_dir = (t - elbow).normalize_or(dir);
    let upper = Quat::from_rotation_arc(rest.upper.normalize_or(Vec3::X * side.sign()), upper_dir);
    let lower = Quat::from_rotation_arc(
        rest.lower.normalize_or(Vec3::X * side.sign()),
        upper.inverse() * lower_dir,
    );
    (upper, lower)
}

/// The hand's frame from three directions: along the fingers, the back of
/// the hand, and across.
fn frame(fingers: Vec3, across: Vec3) -> Option<Mat3> {
    let f = fingers.try_normalize()?;
    let n = f.cross(across).try_normalize()?;
    Some(Mat3::from_cols(f, n, n.cross(f)))
}

/// How the hand is turned from its rest pose (arms out, palms down), in the
/// avatar's space.
pub fn palm_turn(joints: &[[f32; 3]; JOINTS], side: Side) -> Option<Quat> {
    let j = |i: usize| to_avatar(joints[i]);
    let now = frame(j(MIDDLE_MCP) - j(WRIST), j(PINKY_MCP) - j(INDEX_MCP))?;
    // At rest the fingers point out to the side, the first finger forward.
    let rest = frame(Vec3::X * side.sign(), Vec3::NEG_Z)?;
    Some(Quat::from_mat3(&(now * rest.transpose())).normalize())
}

/// How far a wrist bends (any way but twisting), and how far a forearm
/// twists from its rest (palm down): a little further over, and all the
/// way round to palm up (radians).
const WRIST_BEND_MOST: f32 = 1.3;
const TWIST_OVER_MOST: f32 = 1.75;
const TWIST_UP_MOST: f32 = std::f32::consts::PI;
/// How much of a twist the forearm takes (the rest shows at the wrist), as
/// a real forearm does: the hand doesn't spin on the end of a still arm.
const FOREARM_TWIST_SHARE: f32 = 0.8;

/// A hand's turn against its forearm (`hand`, with the forearm along
/// `forearm` at rest), kept to what a wrist can do: `(twist, hand)`, the
/// part of the twist for the forearm to take (about its own length, so the
/// wrist stays where it is) and what's left for the hand. A hand tracked
/// further round than a wrist goes (a bad guess of its depth, or the
/// avatar's arm not lying as yours does) stops at the limit.
#[cfg(test)]
pub fn wrist_within_limits(forearm: Vec3, hand: Quat, side: Side) -> (Quat, Quat) {
    let (twist, hand, _) = wrist_held_within_limits(forearm, hand, side, None, 0.0);
    (twist, hand)
}

/// The same, going on from the twist the arm had a moment ago (`last`, as
/// this gave it; none: a hand just seen), and also giving the twist it has
/// now. A hand tracked past where a wrist goes is between the two limits,
/// and the nearer one changes as it wobbles or as the arm moves under it:
/// taken afresh each time, the forearm spun most of the way round and
/// back. So past the limits the arm stays at the limit it's nearer now,
/// and its twist changes by no more than `most` at a time: a hand that
/// really is turned right over is followed, quickly, not at a jump.
pub fn wrist_held_within_limits(forearm: Vec3, hand: Quat, side: Side, last: Option<f32>, most: f32) -> (Quat, Quat, f32) {
    let Some(d) = forearm.try_normalize() else {
        return (Quat::IDENTITY, hand, last.unwrap_or(0.0));
    };
    let hand = if hand.w < 0.0 { -hand } else { hand };
    // The twist about the forearm, then the bend: hand = twist * bend.
    let along = Vec3::new(hand.x, hand.y, hand.z).dot(d);
    let twist_angle = 2.0 * along.atan2(hand.w);
    let twist = Quat::from_axis_angle(d, twist_angle);
    let bend = (twist.inverse() * hand).normalize();
    // Palm up is a turn against the arm's side (see the tests).
    let up = -side.sign() * twist_angle;
    let wrapped = if up > TWIST_UP_MOST {
        up - std::f32::consts::TAU
    } else if up < -std::f32::consts::PI {
        up + std::f32::consts::TAU
    } else {
        up
    };
    let limited = if wrapped >= -TWIST_OVER_MOST {
        wrapped
    } else {
        let nearer_over = match last {
            Some(last) => last < (TWIST_UP_MOST - TWIST_OVER_MOST) / 2.0,
            None => -TWIST_OVER_MOST - wrapped < wrapped + std::f32::consts::TAU - TWIST_UP_MOST,
        };
        if nearer_over { -TWIST_OVER_MOST } else { TWIST_UP_MOST }
    };
    let limited = match last {
        Some(last) => last + (limited - last).clamp(-most, most),
        None => limited,
    };
    let twist_angle = -side.sign() * limited;
    let (bend_axis, bend_angle) = {
        let b = if bend.w < 0.0 { -bend } else { bend };
        b.to_axis_angle()
    };
    let bend = Quat::from_axis_angle(bend_axis, bend_angle.min(WRIST_BEND_MOST));
    let for_forearm = Quat::from_axis_angle(d, twist_angle * FOREARM_TWIST_SHARE);
    let for_hand = Quat::from_axis_angle(d, twist_angle * (1.0 - FOREARM_TWIST_SHARE)) * bend;
    (for_forearm, for_hand, limited)
}

/// `from` turned toward `to`, by no more than `most` (radians): a hand
/// tracked the wrong way round for a frame or two only twitches.
pub fn turn_toward(from: Quat, to: Quat, share: f32, most: f32) -> Quat {
    let angle = from.angle_between(to);
    if angle < 1e-5 {
        return to;
    }
    from.slerp(to, share.min(most / angle))
}

/// How far each joint of each finger is bent, in radians: `[thumb, first,
/// middle, ring, little]`, each `[at the knuckle, middle joint, last joint]`.
/// `side` is the avatar's arm the hand moves.
pub fn curls(joints: &[[f32; 3]; JOINTS], side: Side) -> [[f32; 3]; 5] {
    let j = |i: usize| to_avatar(joints[i]);
    let bend = |a: usize, b: usize, c: usize| -> f32 {
        let (u, v) = ((j(b) - j(a)).normalize_or_zero(), (j(c) - j(b)).normalize_or_zero());
        u.dot(v).clamp(-1.0, 1.0).acos()
    };
    // At the knuckle only the bend toward the palm counts, not how far the
    // fingers are spread.
    let palm = frame(j(MIDDLE_MCP) - j(WRIST), j(PINKY_MCP) - j(INDEX_MCP));
    let knuckle = |base: usize| -> f32 {
        let Some(palm) = palm else {
            return 0.0;
        };
        let v = j(base + 1) - j(base);
        let toward_palm = -side.sign() * palm.y_axis;
        v.dot(toward_palm).atan2(v.dot(palm.x_axis)).max(0.0)
    };
    let mut out = [[0.0; 3]; 5];
    for (finger, curl) in out.iter_mut().enumerate() {
        let base = 1 + finger * 4;
        *curl = if finger == 0 {
            // The thumb's first bone barely bends at the wrist.
            [0.0, bend(base, base + 1, base + 2), bend(base + 1, base + 2, base + 3)]
        } else {
            [knuckle(base), bend(base, base + 1, base + 2), bend(base + 1, base + 2, base + 3)]
        };
    }
    out
}

/// The turn for one finger bone, bent by `angle`, in the space carried by
/// the hand: fingers close toward the palm, the thumb across it.
pub fn finger_turn(finger: usize, angle: f32, side: Side) -> Quat {
    let angle = angle.clamp(0.0, 1.9);
    if finger == 0 {
        Quat::from_rotation_y(side.sign() * angle * 0.8)
    } else {
        Quat::from_rotation_z(-side.sign() * angle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rest(side: Side) -> ArmRest {
        ArmRest {
            upper: Vec3::X * side.sign() * 0.27,
            lower: Vec3::X * side.sign() * 0.25,
        }
    }

    /// Where the wrist ends up with these turns, in arm lengths.
    fn wrist(rest: &ArmRest, upper: Quat, lower: Quat) -> Vec3 {
        (upper * rest.upper + upper * lower * rest.lower) / (rest.upper.length() + rest.lower.length())
    }

    #[test]
    fn a_wrist_inside_the_head_is_moved_out_of_it() {
        // A big head on short arms: eyes 10 cm apart, arms 30 cm.
        let (shoulder, reach) = (Vec3::new(0.08, 0.73, 0.0), 0.3);
        let (left, right) = (Vec3::new(0.05, 0.87, 0.04), Vec3::new(-0.05, 0.87, 0.04));
        let center = Vec3::new(0.0, 0.87, 0.04 - 0.072);
        // In the middle of the face: out to the ball's edge.
        let inside = (Vec3::new(0.02, 0.88, 0.0) - shoulder) / reach;
        let moved = out_of_head(inside, shoulder, reach, left, right);
        assert!(((shoulder + moved * reach) - center).length() > 0.143);
        // Well away from the head: left alone.
        let outside = Vec3::new(0.6, -0.5, 0.3);
        assert_eq!(out_of_head(outside, shoulder, reach, left, right), outside);
    }

    #[test]
    fn the_arm_reaches_the_target() {
        for side in [Side::Left, Side::Right] {
            let r = rest(side);
            for target in [
                Vec3::new(side.sign() * 0.3, 0.4, 0.5),
                Vec3::new(side.sign() * 0.6, -0.2, 0.3),
                Vec3::new(-side.sign() * 0.2, 0.5, 0.6),
                Vec3::new(side.sign() * 0.1, -0.7, 0.2),
            ] {
                let (upper, lower) = solve_arm(&r, target, side);
                let got = wrist(&r, upper, lower);
                assert!((got - target).length() < 1e-3, "{side:?} {target}: {got}");
                // The elbow is below the line from shoulder to wrist.
                let elbow = upper * r.upper;
                let along = target.normalize() * elbow.dot(target.normalize());
                assert!((elbow - along).y < 0.0, "{side:?} {target}: elbow {elbow}");
            }
            // Out of reach: the arm stretches toward it, nearly straight.
            let (upper, lower) = solve_arm(&r, Vec3::new(side.sign() * 2.0, 2.0, 0.0), side);
            let got = wrist(&r, upper, lower);
            assert!((got.length() - 0.985).abs() < 1e-3);
            assert!(got.normalize().dot(Vec3::new(side.sign(), 1.0, 0.0).normalize()) > 0.999);
        }
    }

    /// A flat hand as the camera gives it (x right, y down, z away), for
    /// the avatar's `side`, held like the avatar's rest pose: fingers out
    /// to the side, palm down.
    fn rest_hand(side: Side) -> [[f32; 3]; JOINTS] {
        // In the avatar's space, then flipped into the camera's.
        let s = side.sign();
        let mut avatar = [Vec3::ZERO; JOINTS];
        for finger in 0..5 {
            // First finger forward (+Z), little finger back.
            let z = 0.02 * (2.0 - finger as f32);
            for joint in 0..4 {
                let along = if finger == 0 { 0.02 + 0.025 * joint as f32 } else { 0.09 + 0.03 * joint as f32 };
                avatar[1 + finger * 4 + joint] = Vec3::new(s * along, 0.0, if finger == 0 { 0.05 } else { z });
            }
        }
        avatar.map(|p| [-p.x, -p.y, -p.z])
    }

    #[test]
    fn a_hand_held_like_the_rest_pose_is_not_turned() {
        for side in [Side::Left, Side::Right] {
            let q = palm_turn(&rest_hand(side), side).unwrap();
            assert!(q.angle_between(Quat::IDENTITY) < 1e-3, "{side:?}: {q}");
        }
        // Raised with the fingers up: the fingers' direction (out to the
        // side at rest) now points up.
        let side = Side::Left;
        let up = rest_hand(side).map(|p| {
            // Turn a quarter around Z in the avatar's space: X to Y.
            let a = Vec3::new(-p[0], -p[1], -p[2]);
            let turned = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2) * a;
            [-turned.x, -turned.y, -turned.z]
        });
        let q = palm_turn(&up, side).unwrap();
        assert!((q * Vec3::X - Vec3::Y).length() < 1e-3);
    }

    #[test]
    fn straight_fingers_are_not_bent_and_a_fist_is() {
        for side in [Side::Left, Side::Right] {
            // Spread fingers aren't bent fingers.
            let flat = curls(&rest_hand(side), side);
            assert!(flat[1..].iter().flatten().all(|a| a.abs() < 1e-3), "{side:?}: {flat:?}");
            // A finger bent down at the knuckle (toward the palm, which
            // faces down at rest).
            let mut hand = rest_hand(side);
            for joint in 6..9 {
                let along = 0.03 * (joint - 5) as f32;
                // In the camera's space, down is +y.
                hand[joint] = [hand[5][0], hand[5][1] + along, hand[5][2]];
            }
            let bent = curls(&hand, side);
            assert!((bent[1][0] - std::f32::consts::FRAC_PI_2).abs() < 0.05, "{side:?}: {bent:?}");
            assert!(bent[1][1].abs() < 0.05 && bent[2][0].abs() < 1e-3);
        }
        // Bend the first finger's last two bones straight down.
        let mut hand = rest_hand(Side::Left);
        let knuckle = hand[6];
        hand[7] = [knuckle[0], knuckle[1] + 0.03, knuckle[2]];
        hand[8] = [knuckle[0] + 0.03, knuckle[1] + 0.03, knuckle[2]];
        let bent = curls(&hand, Side::Left);
        assert!((bent[1][1] - std::f32::consts::FRAC_PI_2).abs() < 0.05, "{bent:?}");
        assert!((bent[1][2] - std::f32::consts::FRAC_PI_2).abs() < 0.05, "{bent:?}");
        assert!(bent[2][1].abs() < 1e-3);
        // Fingers close downward from the rest pose, on both hands.
        for side in [Side::Left, Side::Right] {
            let tip = finger_turn(1, 1.0, side) * (Vec3::X * side.sign());
            assert!(tip.y < -0.8, "{side:?}: {tip}");
        }
    }

    #[test]
    fn the_avatar_mirrors_the_hand() {
        // Your hand beside your face, at face height, level with it, on the
        // left of the picture (your right): the avatar's left arm, up and out.
        let hand = HandPose { offset: [-2.0, 0.0], depth: 1.0, joints: [[0.0; 3]; JOINTS] };
        let t = wrist_target(&hand, Side::Left, &HandFit::NONE);
        assert!(t.x > 0.2 && t.y > 0.35 && t.z > 0.0, "{t}");
        // Nearer the camera: further forward.
        let near = wrist_target(&HandPose { depth: 0.6, ..hand }, Side::Left, &HandFit::NONE);
        assert!(near.z > t.z + 0.3);
        // Lower in the picture: lower.
        let low = wrist_target(&HandPose { offset: [-2.0, 2.5], ..hand }, Side::Left, &HandFit::NONE);
        assert!(low.y < 0.0);
    }

    #[test]
    fn a_wrist_only_turns_as_far_as_a_wrist_does() {
        for side in [Side::Left, Side::Right] {
            let d = Vec3::X * side.sign();
            let whole = |(forearm, hand): (Quat, Quat)| forearm * hand;
            // Palm turned up a quarter: thumb (forward at rest) goes up.
            // All of it is given, most of it by the forearm.
            let up = Quat::from_axis_angle(d, -side.sign() * 1.5);
            assert!((up * Vec3::Z).y > 0.9);
            let (forearm, hand) = wrist_within_limits(d, up, side);
            assert!(whole((forearm, hand)).angle_between(up) < 1e-4);
            assert!((forearm.angle_between(Quat::IDENTITY) - 1.2).abs() < 1e-4);
            // The forearm's part is about its own length: the wrist stays.
            assert!((forearm * d).distance(d) < 1e-5);
            // All the way to palm up is fine; the other way stops early.
            let palm_up = Quat::from_axis_angle(d, -side.sign() * 3.1);
            assert!(whole(wrist_within_limits(d, palm_up, side)).angle_between(palm_up) < 1e-3);
            let over = Quat::from_axis_angle(d, side.sign() * 2.4);
            let got = whole(wrist_within_limits(d, over, side));
            assert!((got.angle_between(Quat::IDENTITY) - TWIST_OVER_MOST).abs() < 1e-3);
            // Just past palm up stays palm up (it doesn't jump to the other end).
            let past = Quat::from_axis_angle(d, -side.sign() * 3.3);
            let got = whole(wrist_within_limits(d, past, side));
            assert!(got.angle_between(Quat::from_axis_angle(d, -side.sign() * TWIST_UP_MOST)) < 1e-3);
            // Bent back double: only as far as a wrist bends.
            let bent = Quat::from_axis_angle(Vec3::Z, 2.5);
            let (forearm, hand) = wrist_within_limits(d, bent, side);
            assert!(forearm.angle_between(Quat::IDENTITY) < 1e-4);
            assert!((hand.angle_between(Quat::IDENTITY) - WRIST_BEND_MOST).abs() < 1e-4);
            // A small turn is left as it is.
            let small = Quat::from_euler(bevy::math::EulerRot::XYZ, 0.3, 0.2, -0.4);
            assert!(whole(wrist_within_limits(d, small, side)).angle_between(small) < 1e-4);
        }
    }

    #[test]
    fn a_hand_turns_no_faster_than_a_hand_can() {
        let (from, to) = (Quat::IDENTITY, Quat::from_rotation_x(3.0));
        // A flip for one frame: a twitch, not a third of the way round.
        assert!((turn_toward(from, to, 0.25, 0.2).angle_between(from) - 0.2).abs() < 1e-4);
        // A small move follows as before.
        let near = Quat::from_rotation_x(0.4);
        assert!((turn_toward(from, near, 0.25, 0.2).angle_between(from) - 0.1).abs() < 1e-4);
        assert_eq!(turn_toward(from, from, 0.25, 0.2), from);
    }

    #[test]
    fn calibration_puts_the_poses_where_they_belong() {
        for side in [Side::Left, Side::Right] {
            let pose = |offset: [f32; 2], depth: f32| HandPose { offset, depth, joints: [[0.0; 3]; JOINTS] };
            // Your hands beside your face, then reaching (nearer the camera).
            let beside = pose([-side.sign() * 1.6, 0.2], 1.0);
            let reaching = pose([-side.sign() * 1.4, 1.2], 0.55);
            let outward = |h: &HandPose| raw_wrist(h, side) * Vec3::new(side.sign(), 1.0, 1.0);
            let fit = fit_from(outward(&beside), Some(outward(&reaching)), [1.0; 3]);
            let at = |h: &HandPose| wrist_target(h, side, &fit) * Vec3::new(side.sign(), 1.0, 1.0);
            assert!(at(&beside).distance(BESIDE_FACE) < 1e-4, "{}", at(&beside));
            assert!((at(&reaching).z - REACHING.z).abs() < 1e-4, "{}", at(&reaching));
            // Too little told apart: the forward range is kept.
            let still = fit_from(outward(&beside), Some(outward(&beside)), [1.0, 1.2, 0.8]);
            assert_eq!(still.range, [1.0, 1.2, 0.8]);
        }
    }
    /// A hand held still in its turn while the wrist moves doesn't make
    /// the arm's bones jump round. (It did: a hand past what a wrist can
    /// do went from one limit of the forearm's twist to the other.)
    #[test]
    fn arm_does_not_spin_as_the_wrist_moves() {
        let most = 12.0 / 60.0;
        let mut worst = (0.0f32, String::new());
        for side in [Side::Left, Side::Right] {
            let rest = rest(side);
            // Palms as hands are usually held to a camera, and a few more.
            let palms = [
                ("up, palm out", Vec3::Y, Vec3::X * side.sign()),
                ("up, palm in", Vec3::Y, Vec3::NEG_X * side.sign()),
                ("up, edge on", Vec3::Y, Vec3::Z),
                ("inward, palm out", Vec3::NEG_X * side.sign(), Vec3::Y),
                ("forward, palm down", Vec3::Z, Vec3::X * side.sign()),
                ("rest", Vec3::X * side.sign(), Vec3::NEG_Z),
            ];
            let rest_frame = frame(Vec3::X * side.sign(), Vec3::NEG_Z).unwrap();
            for (name, fingers, across_hand) in palms {
                let palm = Quat::from_mat3(&(frame(fingers, across_hand).unwrap() * rest_frame.transpose())).normalize();
                for line in 0..=20 {
                    // Lines across, and up and down, in front of the body.
                    let fixed = -0.6 + line as f32 * 0.06;
                    for across in [true, false] {
                        let mut last: Option<([Quat; 3], f32)> = None;
                        for step in 0..=300 {
                            let moving = -0.8 + step as f32 * (1.6 / 300.0);
                            let target = if across { Vec3::new(moving, fixed, 0.35) } else { Vec3::new(fixed, moving, 0.35) };
                            let (upper, lower) = solve_arm(&rest, target, side);
                            let against = (upper * lower).inverse() * palm;
                            let (twist, hand, angle) = wrist_held_within_limits(rest.lower, against, side, last.map(|l| l.1), most);
                            let now = [upper, upper * lower * twist, upper * lower * twist * hand];
                            if let Some((last, _)) = last {
                                for (bone, (a, b)) in last.iter().zip(&now).enumerate() {
                                    let jump = a.angle_between(*b);
                                    if jump > worst.0 {
                                        worst = (jump, format!("{side:?} {name} bone {bone} at {target}"));
                                    }
                                }
                            }
                            last = Some((now, angle));
                        }
                    }
                }
            }
        }
        assert!(worst.0 < 0.35, "a jump of {} rad: {}", worst.0, worst.1);
        // A hand wobbling about the middle of what a wrist can't do stays
        // at one limit.
        let d = Vec3::X;
        let middle = -(TWIST_UP_MOST + (std::f32::consts::TAU - TWIST_UP_MOST - TWIST_OVER_MOST) / 2.0);
        let mut last = None;
        let mut seen = Vec::new();
        for i in 0..40 {
            let wobble = if i % 2 == 0 { 0.1 } else { -0.1 };
            let (_, _, angle) = wrist_held_within_limits(d, Quat::from_axis_angle(d, middle + wobble), Side::Left, last, most);
            seen.push(angle);
            last = Some(angle);
        }
        assert!(seen.iter().all(|a| (a - seen[0]).abs() < 1e-4), "{seen:?}");
    }

    /// Hands held together in front of you are together on the avatar,
    /// whatever its shoulders and whatever was fitted.
    #[test]
    fn hands_meet_when_yours_do() {
        let fits = [HandFit::NONE, HandFit { reach: 1.0, range: [1.0, 1.0, 2.0], offset: [-0.24, -0.31, -0.37] }, HandFit { reach: 1.3, range: [1.4, 1.0, 1.0], offset: [0.1, 0.0, 0.0] }];
        for fit in fits {
            for half_shoulders in [0.2, 0.256, 0.31, 0.5] {
                let scale = inward_scale(&fit, half_shoulders);
                for side in [Side::Left, Side::Right] {
                    // A hand at the middle of the picture (under the face).
                    let hand = HandPose { offset: [0.0, 1.2], depth: 0.7, joints: [[0.0; 3]; crate::hands::JOINTS] };
                    let at = toward_middle(wrist_target(&hand, side, &fit), side, scale);
                    // From the shoulder, it's at the avatar's middle.
                    assert!((at.x * side.sign() + half_shoulders).abs() < 1e-4, "{fit:?} {half_shoulders} {at}");
                    // Out past the shoulder nothing changes.
                    let out = HandPose { offset: [-4.0 * side.sign(), 1.2], ..hand };
                    let was = wrist_target(&out, side, &fit);
                    assert!(was.x * side.sign() > 0.0);
                    assert_eq!(toward_middle(was, side, scale), was);
                }
            }
        }
        // A body like yours, nothing fitted: nothing changes.
        assert!((inward_scale(&HandFit::NONE, SHOULDER_OUT * FACE_PER_ARM) - 1.0).abs() < 1e-5);
    }

    /// A hand calibrated beside your face is beside the avatar's face,
    /// between its shoulder and its eyes, for a person-like avatar and a
    /// big-headed one.
    #[test]
    fn a_hand_beside_your_face_is_beside_its_face() {
        // Eyes above the shoulder, in arm lengths: a person-like avatar,
        // and one with a big head on short arms.
        for eyes in [0.36, 0.47, 0.6] {
            let at = BESIDE_FACE.y * height_scale(eyes);
            assert!(at > 0.45 * eyes && at < 0.9 * eyes, "eyes {eyes}: {at}");
        }
        assert!((height_scale(EYES_ABOVE_SHOULDER) - 1.0).abs() < 1e-6);
        assert_eq!(height_scale(f32::NAN), 1.0);
        assert_eq!(height_scale(5.0), 1.6);
    }

}
