//! Idle animations: small movements that keep the avatar alive.
//!
//! - Breathing: the chest rises and falls slowly, always (tracking or not).
//! - While the camera doesn't see your face (or face tracking is off), the
//!   head drifts a little, the eyes glance about now and then, and the
//!   avatar blinks, instead of standing frozen.
//!
//! Everything here is worked out from the time alone (no state), so it's
//! cheap and the same on every frame it's asked about.

use bevy::prelude::*;

use crate::tracking::FacePose;

/// Seconds per breath, and how far the chest tips with it (radians, at
/// strength 1).
const BREATH_SECONDS: f32 = 4.2;
const BREATH_TILT: f32 = 0.026;

/// How far the head drifts while idle (radians, at strength 1): turning,
/// nodding, tilting.
const DRIFT: [f32; 3] = [0.09, 0.05, 0.035];

/// A blink: how long it takes (seconds), and the time between them.
const BLINK_SECONDS: f32 = 0.16;
const BLINK_EVERY: (f32, f32) = (2.5, 6.0);

/// How long the eyes hold one place while idle (seconds), and how far they
/// look away at most (as `FacePose::gaze_x`/`gaze_y`).
const GLANCE_EVERY: (f32, f32) = (1.8, 4.5);
const GLANCE_REACH: [f32; 2] = [0.45, 0.25];

/// A number from 0 to 1 that's always the same for the same `n` and `salt`.
fn noise(n: u32, salt: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA77);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0x00FF_FFFF) as f32 / 0x00FF_FFFF as f32
}

/// Which of a run of events of varying length (`every`) is under way at
/// `t`, and how far into it (seconds). Each event's length is its own.
fn event_at(t: f32, every: (f32, f32), salt: u32) -> (u32, f32) {
    // Every event fits in a slot of the longest length; it happens at the
    // start of its slot, so the gaps vary between the two lengths.
    let slot = every.1;
    let n = (t / slot).floor().max(0.0) as u32;
    let start = n as f32 * slot + noise(n, salt) * (slot - every.0);
    if t >= start {
        (n, t - start)
    } else {
        // Still in the one before.
        let prev = n.saturating_sub(1);
        let prev_start = prev as f32 * slot + noise(prev, salt) * (slot - every.0);
        (prev, (t - prev_start).max(0.0))
    }
}

/// How far the chest is turned by breathing at `t` (about the avatar's
/// own sideways axis; positive tips it back as the breath comes in).
pub fn breath(t: f32, strength: f32) -> Quat {
    let phase = (t / BREATH_SECONDS) * std::f32::consts::TAU;
    // In a little quicker than out.
    let s = phase.sin() + 0.25 * (2.0 * phase).sin();
    Quat::from_rotation_x(-BREATH_TILT * strength * s / 1.2)
}

/// How closed the eyes are for a blink at `t` (0 open, 1 shut).
pub fn blink(t: f32) -> f32 {
    let (_, into) = event_at(t, BLINK_EVERY, 1);
    if into >= BLINK_SECONDS {
        return 0.0;
    }
    // Shut quickly, open a little slower.
    let x = into / BLINK_SECONDS;
    if x < 0.4 { x / 0.4 } else { 1.0 - (x - 0.4) / 0.6 }
}

/// The face the avatar shows while idle at `t`: the head drifting slowly,
/// the eyes glancing about, blinking. Everything else at rest.
pub fn face(t: f32, strength: f32) -> FacePose {
    // Slow drift: a few waves of different lengths, so it never repeats
    // in a way that shows.
    let wave = |a: f32, b: f32, c: f32| (t / a).sin() * 0.6 + (t / b).sin() * 0.3 + (t / c).sin() * 0.1;
    let (n, into) = event_at(t, GLANCE_EVERY, 2);
    // Every third glance or so is straight ahead. The eyes move from one
    // place to the next quickly, as eyes do.
    let place = |n: u32| {
        if noise(n, 3) < 0.35 {
            Vec2::ZERO
        } else {
            Vec2::new((noise(n, 4) * 2.0 - 1.0) * GLANCE_REACH[0], (noise(n, 5) * 2.0 - 1.0) * GLANCE_REACH[1])
        }
    };
    let from = if n == 0 { Vec2::ZERO } else { place(n - 1) };
    let gaze = from.lerp(place(n), (into / 0.12).min(1.0)) * strength.min(1.0);
    let shut = blink(t);
    FacePose {
        yaw: DRIFT[0] * strength * wave(5.3, 2.9, 1.7),
        pitch: DRIFT[1] * strength * wave(6.1, 3.7, 2.3),
        roll: DRIFT[2] * strength * wave(7.9, 4.3, 2.9),
        gaze_x: gaze.x,
        gaze_y: gaze.y,
        blink_left: shut,
        blink_right: shut,
        ..FacePose::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breathing_is_slow_and_small() {
        let most = (0..2000).map(|i| breath(i as f32 * 0.01, 1.0).angle_between(Quat::IDENTITY)).fold(0.0f32, f32::max);
        assert!(most > 0.01 && most < 0.04, "{most}");
        assert_eq!(breath(1.3, 0.0), Quat::IDENTITY);
        // It comes back round.
        assert!(breath(0.7, 1.0).abs_diff_eq(breath(0.7 + BREATH_SECONDS, 1.0), 1e-5));
    }

    #[test]
    fn blinks_now_and_then_and_quickly() {
        let step = 0.01;
        let samples: Vec<f32> = (0..6000).map(|i| blink(i as f32 * step)).collect();
        // Shut fully, but only for a small share of the time.
        assert!(samples.iter().any(|b| *b > 0.95));
        let closed = samples.iter().filter(|b| **b > 0.5).count() as f32 / samples.len() as f32;
        assert!(closed > 0.005 && closed < 0.05, "{closed}");
        // Count the blinks: one every few seconds.
        let blinks = samples.windows(2).filter(|w| w[0] <= 0.5 && w[1] > 0.5).count();
        assert!((8..=25).contains(&blinks), "{blinks} blinks in a minute");
        assert!(samples.iter().all(|b| (0.0..=1.0).contains(b)));
    }

    #[test]
    fn the_idle_face_moves_a_little_and_smoothly() {
        let mut last = face(0.0, 1.0);
        for i in 1..6000 {
            let f = face(i as f32 * 0.01, 1.0);
            assert!(f.yaw.abs() <= DRIFT[0] + 1e-4 && f.pitch.abs() <= DRIFT[1] + 1e-4 && f.roll.abs() <= DRIFT[2] + 1e-4);
            // Nothing jumps (the eyes move quickly, but not in one go).
            assert!((f.yaw - last.yaw).abs() < 0.01 && (f.pitch - last.pitch).abs() < 0.01);
            assert!((f.gaze_x - last.gaze_x).abs() < 0.1 && (f.gaze_y - last.gaze_y).abs() < 0.1, "at {i}");
            assert_eq!(f.mouth_open, 0.0);
            last = f;
        }
        // The eyes look somewhere else every few seconds.
        let looks: Vec<f32> = (0..120).map(|i| face(i as f32 * 0.5, 1.0).gaze_x).collect();
        let glances = looks.windows(2).filter(|w| (w[0] - w[1]).abs() > 0.02).count();
        assert!(glances >= 10, "{glances} glances in a minute");
        // Strength 0: still, except blinking.
        let still = face(12.3, 0.0);
        assert_eq!((still.yaw, still.pitch, still.gaze_x), (0.0, 0.0, 0.0));
    }
}
