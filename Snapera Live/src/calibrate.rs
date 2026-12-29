//! Calibration: a few seconds of holding still in a known pose, measured
//! from tracking, to fit the avatar to you.
//!
//! - Hands: both hands up beside your face (elbows down), then both
//!   reaching toward the webcam. Sets where the avatar's hands are and how
//!   far they go toward the camera (`handrig::fit_from`).
//! - Face cutouts: looking straight at the camera. Levels the eye cutouts,
//!   makes them the same size and centres the mouth (`cutouts::fit_from`).

use std::time::Instant;

use bevy::prelude::*;

use crate::handrig::{self, Side};
use crate::persist::AppSettings;
use crate::rig::Tracking;

/// What's being calibrated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hands,
    Face,
}

/// Seconds to get into a pose, then to hold it while it's measured.
const GET_READY: f32 = 3.0;
const HOLD: f32 = 1.5;

/// The least frames a pose needs to have been seen in to count.
const ENOUGH: usize = 8;

/// A calibration under way, or what came of the last one.
#[derive(Resource, Default)]
pub struct Calibration {
    run: Option<Run>,
    /// What came of the last one (for the panel), and for which.
    pub last: Option<(Kind, String)>,
}

struct Run {
    kind: Kind,
    /// 0: the first pose, 1: the second.
    step: usize,
    step_started: Instant,
    /// Last tracking frame taken (each is taken once).
    frame: u64,
    /// Where each arm's wrist was in the first pose, then the second
    /// (`[left arm, right arm]`, x outward).
    hands: [[Vec<Vec3>; 2]; 2],
    face: Vec<[Vec3; 3]>,
}

impl Calibration {
    pub fn start(&mut self, kind: Kind) {
        self.run = Some(Run {
            kind,
            step: 0,
            step_started: Instant::now(),
            frame: 0,
            hands: Default::default(),
            face: Vec::new(),
        });
        self.last = None;
    }

    pub fn stop(&mut self) {
        if let Some(run) = self.run.take() {
            self.last = Some((run.kind, "Stopped".into()));
        }
    }

    /// What to show while one is under way: which, what to do, and how far
    /// along this step is (0 to 1).
    pub fn now(&self) -> Option<(Kind, &'static str, f32)> {
        let run = self.run.as_ref()?;
        let t = run.step_started.elapsed().as_secs_f32();
        let holding = t >= GET_READY;
        let text = match (run.kind, run.step, holding) {
            (Kind::Hands, 0, false) => "Get ready: both hands up beside your face, elbows down",
            (Kind::Hands, 0, true) => "Hold still: hands beside your face",
            (Kind::Hands, _, false) => "Now: reach both hands straight toward the webcam",
            (Kind::Hands, _, true) => "Hold still: hands reaching toward the webcam",
            (Kind::Face, _, false) => "Get ready: look straight at the webcam, eyes open, mouth closed",
            (Kind::Face, _, true) => "Hold still: looking at the webcam",
        };
        Some((run.kind, text, (t / (GET_READY + HOLD)).min(1.0)))
    }
}

fn mean(points: &[Vec3]) -> Option<Vec3> {
    (points.len() >= ENOUGH).then(|| points.iter().sum::<Vec3>() / points.len() as f32)
}

fn run_calibration(mut calibration: ResMut<Calibration>, tracking: Res<Tracking>, mut settings: ResMut<AppSettings>) {
    let Some(run) = calibration.run.as_mut() else {
        return;
    };
    let t = run.step_started.elapsed().as_secs_f32();
    let state = tracking.0.state();
    if t >= GET_READY && state.frame != run.frame {
        run.frame = state.frame;
        match run.kind {
            Kind::Hands => {
                for (arm, side) in [Side::Left, Side::Right].into_iter().enumerate() {
                    // The avatar's left arm (0) follows your right hand (1),
                    // as in `rig::follow_hands`.
                    if let Some(hand) = state.hands[1 - arm] {
                        let raw = handrig::raw_wrist(&hand, side) * Vec3::new(side.sign(), 1.0, 1.0);
                        run.hands[run.step][arm].push(raw);
                    }
                }
            }
            Kind::Face => {
                if let Some(regions) = state.regions {
                    run.face.push(crate::cutouts::face_shape(&regions));
                }
            }
        }
    }
    if t < GET_READY + HOLD {
        return;
    }
    let kind = run.kind;
    let outcome = match kind {
        Kind::Face => {
            let n = run.face.len();
            if n < ENOUGH {
                Err("Snapera couldn't see your face well enough. Face the webcam and try again.")
            } else {
                let sum = run.face.iter().fold([Vec3::ZERO; 3], |a, s| [a[0] + s[0], a[1] + s[1], a[2] + s[2]]);
                let shape = sum.map(|v| v / n as f32);
                settings.cutouts.fit = crate::cutouts::fit_from(shape);
                Ok("Done. The cutouts are lined up with your face.")
            }
        }
        Kind::Hands if run.step == 0 => {
            if run.hands[0].iter().all(|h| h.len() < ENOUGH) {
                Err("Snapera couldn't see your hands. Hold them up to the webcam and try again.")
            } else {
                run.step = 1;
                run.step_started = Instant::now();
                return;
            }
        }
        Kind::Hands => {
            // Both arms together (outward is mirrored), as far as seen.
            let beside: Vec<Vec3> = run.hands[0].iter().flatten().copied().collect();
            let reaching: Vec<Vec3> = run.hands[1].iter().flatten().copied().collect();
            match mean(&beside) {
                None => Err("Snapera couldn't see your hands. Try again."),
                Some(beside) => {
                    let t = &mut settings.tracking;
                    let fit = handrig::fit_from(beside, mean(&reaching), t.hand_range);
                    t.hand_reach = fit.reach;
                    t.hand_range = fit.range;
                    t.hand_offset = fit.offset;
                    Ok(if mean(&reaching).is_some() {
                        "Done. The avatar's hands follow yours."
                    } else {
                        "Done, but Snapera didn't see you reach out, so how far the hands go toward the webcam is unchanged."
                    })
                }
            }
        }
    };
    calibration.run = None;
    calibration.last = Some((kind, outcome.unwrap_or_else(|e| e).to_owned()));
}

pub struct CalibrationPlugin;

impl Plugin for CalibrationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Calibration>().add_systems(Update, run_calibration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid(run_calibration);
    }

    #[test]
    fn says_what_to_do() {
        let mut c = Calibration::default();
        assert!(c.now().is_none());
        c.start(Kind::Hands);
        let (kind, text, done) = c.now().unwrap();
        assert_eq!(kind, Kind::Hands);
        assert!(text.contains("beside your face") && done < 0.1);
        c.stop();
        assert!(c.now().is_none());
        assert_eq!(c.last, Some((Kind::Hands, "Stopped".into())));
    }
}
