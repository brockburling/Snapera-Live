//! Hand tracking from the webcam, on the tracking thread (see `tracking`).
//!
//! Two MediaPipe models run on the CPU through `tract`:
//!
//! 1. A palm detector (192x192), only while fewer than two hands are being
//!    followed, and then only every few frames.
//! 2. A hand landmark model (21 joints, 224x224) on a rotated crop around each
//!    hand. The crop for the next frame comes from this frame's joints, so a
//!    hand in view is followed without the detector.
//!
//! What it publishes per hand ([`HandPose`]) is ready for the avatar: where
//! the wrist is compared with the face (in face widths), how far from the
//! camera compared with the face, and the 21 joints in metres.
//!
//! This file has no Bevy code, so it can be tested on its own.

use tract_onnx::prelude::*;

use crate::tracking::{Plan, Roi, SmallFrame, load_model, sample};

static PALM_ONNX: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/models/palm_detection.onnx"));
static HAND_ONNX: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/models/hand_landmark.onnx"));

const PALM_SIZE: usize = 192;
const HAND_SIZE: usize = 224;
pub const JOINTS: usize = 21;
const PALM_THRESHOLD: f32 = 0.6;
const HAND_THRESHOLD: f32 = 0.6;
/// Frames between palm searches while a hand is missing.
const SEARCH_EVERY: u32 = 5;

// Joint numbers (MediaPipe's hand model).
pub const WRIST: usize = 0;
pub const INDEX_MCP: usize = 5;
pub const MIDDLE_MCP: usize = 9;
pub const PINKY_MCP: usize = 17;

/// One tracked hand, as the avatar needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandPose {
    /// The wrist, from the middle of the face, in face widths (x to the
    /// right of the picture, y down).
    pub offset: [f32; 2],
    /// Distance from the camera compared with the face's: 1 is level with
    /// the face, 0.7 is nearer the camera.
    pub depth: f32,
    /// The 21 joints in metres, from the middle of the hand (x to the right
    /// of the picture, y down, z away from the camera).
    pub joints: [[f32; 3]; JOINTS],
}

/// Where the face is in the frame, to measure the hands against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceBox {
    pub cx: f32,
    pub cy: f32,
    /// Cheek to cheek, pixels.
    pub width: f32,
}

/// A hand found in a frame, in frame pixels.
#[derive(Clone, Debug)]
struct Found {
    /// The joints: x, y in frame pixels (z in the same scale, from the wrist).
    image: [[f32; 3]; JOINTS],
    world: [[f32; 3]; JOINTS],
    /// The model's own "right hand" score (often unsure; only shown in tests).
    #[cfg_attr(not(test), allow(dead_code))]
    right_score: f32,
}

pub struct HandTracker {
    palm: Plan,
    hand: Plan,
    palm_input: Vec<f32>,
    hand_input: Vec<f32>,
    /// Up to two hands being followed: where to look next frame.
    rois: [Option<Roi>; 2],
    frames: u32,
}

fn palm_anchors() -> Vec<(f32, f32)> {
    // Two per cell of a 24x24 grid, then six per cell of a 12x12 grid.
    let mut out = Vec::with_capacity(2016);
    for (cells, repeat) in [(24usize, 2usize), (12, 6)] {
        for y in 0..cells {
            for x in 0..cells {
                let center = ((x as f32 + 0.5) / cells as f32, (y as f32 + 0.5) / cells as f32);
                out.extend(std::iter::repeat_n(center, repeat));
            }
        }
    }
    out
}

/// A palm the detector found: its box and seven key points, frame pixels.
#[derive(Clone, Copy, Debug)]
struct Palm {
    score: f32,
    min: (f32, f32),
    max: (f32, f32),
    points: [(f32, f32); 7],
}

impl Palm {
    fn overlap(&self, other: &Palm) -> f32 {
        let w = (self.max.0.min(other.max.0) - self.min.0.max(other.min.0)).max(0.0);
        let h = (self.max.1.min(other.max.1) - self.min.1.max(other.min.1)).max(0.0);
        let area = |p: &Palm| (p.max.0 - p.min.0).max(0.0) * (p.max.1 - p.min.1).max(0.0);
        let inter = w * h;
        inter / (area(self) + area(other) - inter).max(1e-6)
    }
}

/// A square around `points`, turned so the line from `from` to `to` points
/// up in it, moved up by `shift` of its height and enlarged by `scale`.
fn upright_roi(points: &[(f32, f32)], from: (f32, f32), to: (f32, f32), shift: f32, scale: f32) -> Roi {
    let angle = (to.0 - from.0).atan2(-(to.1 - from.1));
    let (sin, cos) = angle.sin_cos();
    let (mut min_u, mut max_u, mut min_v, mut max_v) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for &(x, y) in points {
        let u = x * cos + y * sin;
        let v = -x * sin + y * cos;
        min_u = min_u.min(u);
        max_u = max_u.max(u);
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    let (w, h) = (max_u - min_u, max_v - min_v);
    let (cu, cv) = ((min_u + max_u) / 2.0, (min_v + max_v) / 2.0 + shift * h);
    Roi {
        cx: cu * cos - cv * sin,
        cy: cu * sin + cv * cos,
        size: w.max(h) * scale,
        angle,
    }
}

impl HandTracker {
    pub fn new() -> TractResult<Self> {
        Ok(Self {
            palm: load_model(PALM_ONNX)?,
            hand: load_model(HAND_ONNX)?,
            palm_input: vec![0.0; PALM_SIZE * PALM_SIZE * 3],
            hand_input: vec![0.0; HAND_SIZE * HAND_SIZE * 3],
            rois: [None; 2],
            frames: 0,
        })
    }

    pub fn reset(&mut self) {
        self.rois = [None; 2];
        self.frames = 0;
    }

    /// Finds the hands in a frame: `[the person's left, the person's right]`.
    /// `face` is where their face is (or was last seen). `swap` is for
    /// cameras that mirror the picture: the two are exchanged and each is
    /// flipped back, as if the picture hadn't been mirrored.
    pub fn process(&mut self, frame: &SmallFrame, face: FaceBox, swap: bool) -> TractResult<[Option<HandPose>; 2]> {
        self.frames = self.frames.wrapping_add(1);
        let mut found: [Option<Found>; 2] = [None, None];
        for (slot, hand) in found.iter_mut().enumerate() {
            if let Some(roi) = self.rois[slot] {
                *hand = self.landmarks(frame, &roi)?;
                self.rois[slot] = hand.as_ref().map(next_roi);
            }
        }
        // Two crops that drifted onto the same hand: keep one.
        if let (Some(a), Some(b)) = (self.rois[0], self.rois[1])
            && (a.cx - b.cx).hypot(a.cy - b.cy) < 0.35 * a.size.max(b.size)
        {
            self.rois[1] = None;
            found[1] = None;
        }
        if self.rois.iter().any(Option::is_none) && self.frames % SEARCH_EVERY == 1 {
            for palm in self.detect(frame)? {
                let Some(slot) = self.rois.iter().position(Option::is_none) else {
                    break;
                };
                let roi = upright_roi(&palm.points, palm.points[0], palm.points[2], -0.4, 3.0);
                // Not one that's already followed.
                let taken = self
                    .rois
                    .iter()
                    .flatten()
                    .any(|r| (r.cx - roi.cx).hypot(r.cy - roi.cy) < 0.5 * r.size.max(roi.size));
                if taken {
                    continue;
                }
                if let Some(hand) = self.landmarks(frame, &roi)? {
                    self.rois[slot] = Some(next_roi(&hand));
                    found[slot] = Some(hand);
                }
            }
        }

        // Which is which. The model's own left/right guess is often unsure,
        // so the side of the body decides: a webcam's picture isn't mirrored,
        // so the hand on its left is the person's right (`swap` for cameras
        // that do mirror). With one hand, its side of the face decides.
        let mut out = [None, None];
        let mut hands: Vec<Found> = found.into_iter().flatten().collect();
        hands.sort_by(|a, b| a.image[WRIST][0].total_cmp(&b.image[WRIST][0]));
        for (i, hand) in hands.iter().enumerate() {
            let on_the_left = if hands.len() == 2 { i == 0 } else { hand.image[WRIST][0] < face.cx };
            let persons_right = on_the_left ^ swap;
            let pose = to_pose(hand, face);
            out[usize::from(persons_right)] = Some(if swap { mirrored(pose) } else { pose });
        }
        Ok(out)
    }

    fn detect(&mut self, frame: &SmallFrame) -> TractResult<Vec<Palm>> {
        let (w, h) = (frame.width as f32, frame.height as f32);
        let side = w.max(h);
        let (x0, y0) = ((w - side) / 2.0, (h - side) / 2.0);
        let scale = side / PALM_SIZE as f32;
        for y in 0..PALM_SIZE {
            for x in 0..PALM_SIZE {
                let rgb = sample(frame, x0 + (x as f32 + 0.5) * scale, y0 + (y as f32 + 0.5) * scale);
                let i = (y * PALM_SIZE + x) * 3;
                for (dst, value) in self.palm_input[i..i + 3].iter_mut().zip(rgb) {
                    *dst = value / 255.0;
                }
            }
        }
        let input = Tensor::from_shape(&[1, PALM_SIZE, PALM_SIZE, 3], &self.palm_input)?;
        let outputs = self.palm.run(tvec!(input.into_tvalue()))?;
        let boxes = outputs[0].to_plain_array_view::<f32>()?;
        let scores = outputs[1].to_plain_array_view::<f32>()?;
        let boxes = boxes.as_slice().ok_or_else(|| TractError::msg("palm boxes aren't contiguous"))?;
        let anchors = palm_anchors();
        if boxes.len() != anchors.len() * 18 || scores.len() != anchors.len() {
            return Err(TractError::msg("unexpected palm detector output size"));
        }
        let mut palms = Vec::new();
        for (i, (score, &(ax, ay))) in scores.iter().zip(&anchors).enumerate() {
            let score = 1.0 / (1.0 + (-score.clamp(-80.0, 80.0)).exp());
            if score < PALM_THRESHOLD {
                continue;
            }
            let b = &boxes[i * 18..i * 18 + 18];
            let at = |dx: f32, dy: f32| ((dx / PALM_SIZE as f32 + ax) * side + x0, (dy / PALM_SIZE as f32 + ay) * side + y0);
            let (cx, cy) = at(b[0], b[1]);
            let (bw, bh) = (b[2] * scale, b[3] * scale);
            let mut points = [(0.0, 0.0); 7];
            for (k, p) in points.iter_mut().enumerate() {
                *p = at(b[4 + k * 2], b[5 + k * 2]);
            }
            palms.push(Palm {
                score,
                min: (cx - bw / 2.0, cy - bh / 2.0),
                max: (cx + bw / 2.0, cy + bh / 2.0),
                points,
            });
        }
        // The best of each overlapping group, at most two.
        palms.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut kept: Vec<Palm> = Vec::new();
        for palm in palms {
            if kept.len() < 2 && kept.iter().all(|k| k.overlap(&palm) < 0.3) {
                kept.push(palm);
            }
        }
        Ok(kept)
    }

    fn landmarks(&mut self, frame: &SmallFrame, roi: &Roi) -> TractResult<Option<Found>> {
        if !(roi.size.is_finite() && roi.size > 12.0) {
            return Ok(None);
        }
        for y in 0..HAND_SIZE {
            for x in 0..HAND_SIZE {
                let (fx, fy) = roi.point((x as f32 + 0.5) / HAND_SIZE as f32, (y as f32 + 0.5) / HAND_SIZE as f32);
                let rgb = sample(frame, fx, fy);
                let i = (y * HAND_SIZE + x) * 3;
                for (dst, value) in self.hand_input[i..i + 3].iter_mut().zip(rgb) {
                    *dst = value / 255.0;
                }
            }
        }
        let input = Tensor::from_shape(&[1, HAND_SIZE, HAND_SIZE, 3], &self.hand_input)?;
        let outputs = self.hand.run(tvec!(input.into_tvalue()))?;
        let first = |i: usize| -> TractResult<f32> {
            Ok(outputs[i].to_plain_array_view::<f32>()?.iter().next().copied().unwrap_or(0.0))
        };
        if first(1)? < HAND_THRESHOLD {
            return Ok(None);
        }
        let points = outputs[0].to_plain_array_view::<f32>()?;
        let world = outputs[3].to_plain_array_view::<f32>()?;
        if points.len() != JOINTS * 3 || world.len() != JOINTS * 3 {
            return Err(TractError::msg("unexpected hand landmark output size"));
        }
        let crop_to_frame = roi.size / HAND_SIZE as f32;
        let (sin, cos) = roi.angle.sin_cos();
        let mut found = Found {
            image: [[0.0; 3]; JOINTS],
            world: [[0.0; 3]; JOINTS],
            right_score: first(2)?,
        };
        for (i, (p, w)) in points.iter().copied().collect::<Vec<_>>().chunks(3).zip(world.iter().copied().collect::<Vec<_>>().chunks(3)).enumerate() {
            let (fx, fy) = roi.point(p[0] / HAND_SIZE as f32, p[1] / HAND_SIZE as f32);
            found.image[i] = [fx, fy, p[2] * crop_to_frame];
            // The crop is turned; the joints in metres go back to the picture's axes.
            found.world[i] = [w[0] * cos - w[1] * sin, w[0] * sin + w[1] * cos, w[2]];
        }
        // A hand has some size and sits at least partly in the picture.
        let wrist = found.image[WRIST];
        let inside = wrist[0] > -0.2 * frame.width as f32
            && wrist[0] < 1.2 * frame.width as f32
            && wrist[1] > -0.2 * frame.height as f32
            && wrist[1] < 1.3 * frame.height as f32;
        Ok(inside.then_some(found))
    }
}

/// Where to look for this hand in the next frame (as MediaPipe does: around
/// the palm and the first finger joints, turned so the fingers point up).
fn next_roi(hand: &Found) -> Roi {
    const AROUND: [usize; 12] = [0, 1, 2, 3, 5, 6, 9, 10, 13, 14, 17, 18];
    let p = |i: usize| (hand.image[i][0], hand.image[i][1]);
    let points: Vec<(f32, f32)> = AROUND.iter().map(|&i| p(i)).collect();
    upright_roi(&points, p(WRIST), p(MIDDLE_MCP), -0.1, 2.0)
}

/// A real face is about this wide, cheek to cheek, in metres.
const FACE_WIDTH_M: f32 = 0.15;

fn to_pose(hand: &Found, face: FaceBox) -> HandPose {
    let wrist = hand.image[WRIST];
    let face_width = face.width.max(1.0);
    // Pixels per metre at the hand: how spread out all its joints are in
    // the picture against how spread out they are in metres, seen the same
    // way on (the model's joints in metres are turned as the hand is, so
    // their own x and y are what the picture shows). All 21 joints count,
    // so one badly placed joint barely moves it.
    let middle = |of: &dyn Fn(usize) -> [f32; 2]| {
        let sum = (0..JOINTS).map(of).fold([0.0, 0.0], |a, p| [a[0] + p[0], a[1] + p[1]]);
        [sum[0] / JOINTS as f32, sum[1] / JOINTS as f32]
    };
    let spread = |of: &dyn Fn(usize) -> [f32; 2]| {
        let m = middle(of);
        (0..JOINTS).map(|i| (of(i)[0] - m[0]).powi(2) + (of(i)[1] - m[1]).powi(2)).sum::<f32>()
    };
    let seen = spread(&|i| [hand.image[i][0], hand.image[i][1]]);
    let real = spread(&|i| [hand.world[i][0], hand.world[i][1]]);
    let pixels_per_m = if real > 1e-5 { (seen / real).sqrt() } else { 0.0 };
    let face_pixels_per_m = face_width / FACE_WIDTH_M;
    let depth = if pixels_per_m > 1.0 { (face_pixels_per_m / pixels_per_m).clamp(0.3, 2.0) } else { 1.0 };
    HandPose {
        offset: [(wrist[0] - face.cx) / face_width, (wrist[1] - face.cy) / face_width],
        depth,
        joints: hand.world,
    }
}

/// A hand as it would be seen with the picture flipped left to right. A
/// hand given to the other arm has to be on that arm's side of the face,
/// or the arm reaches across the body for it.
fn mirrored(mut pose: HandPose) -> HandPose {
    pose.offset[0] = -pose.offset[0];
    for joint in &mut pose.joints {
        joint[0] = -joint[0];
    }
    pose
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swapped_hand_is_on_its_new_arms_side() {
        use crate::handrig::{HandFit, Side, wrist_target};
        // A hand out to the picture's left of the face.
        let mut joints = [[0.0; 3]; JOINTS];
        joints[INDEX_MCP] = [0.03, -0.08, 0.01];
        let pose = HandPose { offset: [-2.0, 1.0], depth: 0.9, joints };
        let flipped = mirrored(pose);
        assert_eq!(flipped.offset, [2.0, 1.0]);
        assert_eq!(flipped.joints[INDEX_MCP], [-0.03, -0.08, 0.01]);
        assert_eq!(mirrored(flipped), pose);
        // Given to the other arm, it's as far out from that arm's shoulder
        // as it was from the first one's: not across the body.
        let (was, now) = (wrist_target(&pose, Side::Left, &HandFit::NONE), wrist_target(&flipped, Side::Right, &HandFit::NONE));
        let (other_was, other_now) = (wrist_target(&pose, Side::Right, &HandFit::NONE), wrist_target(&flipped, Side::Left, &HandFit::NONE));
        assert!((was.x + now.x).abs() < 1e-5 && (other_was.x + other_now.x).abs() < 1e-5);
        assert!((was.y - now.y).abs() < 1e-5 && (was.z - now.z).abs() < 1e-5);
        // (Unflipped, the arm it's swapped to has to reach across.)
        let across = wrist_target(&pose, Side::Right, &HandFit::NONE).x.abs().max(wrist_target(&pose, Side::Left, &HandFit::NONE).x.abs());
        assert!(now.x.abs() < across);
    }

    #[test]
    fn anchors_cover_both_grids() {
        let a = palm_anchors();
        assert_eq!(a.len(), 2016);
        assert!((a[0].0 - 0.5 / 24.0).abs() < 1e-6 && a[0] == a[1]);
        assert!((a[2].0 - 1.5 / 24.0).abs() < 1e-6);
        assert!((a[1152].0 - 0.5 / 12.0).abs() < 1e-6);
        assert!((a[2015].1 - 11.5 / 12.0).abs() < 1e-6);
    }

    #[test]
    fn the_crop_turns_with_the_hand() {
        // Fingers up: no turn. The square sits above the middle (shifted).
        let points = [(100.0, 200.0), (90.0, 150.0), (110.0, 150.0)];
        let roi = upright_roi(&points, (100.0, 200.0), (100.0, 150.0), -0.1, 2.0);
        assert!(roi.angle.abs() < 1e-6);
        assert!((roi.cx - 100.0).abs() < 1e-3 && (roi.cy - 170.0).abs() < 1e-3);
        assert!((roi.size - 100.0).abs() < 1e-3);
        // Its top middle is above its center in the picture.
        let (_, top_y) = roi.point(0.5, 0.0);
        assert!(top_y < roi.cy);
        // Fingers pointing right in the picture: the crop's "up" is to the right.
        let roi = upright_roi(&points, (100.0, 200.0), (150.0, 200.0), 0.0, 1.0);
        let (top_x, top_y) = roi.point(0.5, 0.0);
        assert!(top_x > roi.cx + 1.0 && (top_y - roi.cy).abs() < 1e-3);
    }

    fn flat_hand(scale: f32, at: (f32, f32)) -> Found {
        // An open hand facing the camera, 8 cm wide: a bone's picture length
        // is `scale` pixels per metre.
        let mut world = [[0.0; 3]; JOINTS];
        world[WRIST] = [0.0, 0.05, 0.0];
        world[INDEX_MCP] = [-0.03, -0.04, 0.0];
        world[MIDDLE_MCP] = [-0.01, -0.045, 0.0];
        world[PINKY_MCP] = [0.04, -0.03, 0.0];
        let image = world.map(|w| [at.0 + w[0] * scale, at.1 + w[1] * scale, 0.0]);
        Found { image, world, right_score: 0.9 }
    }

    #[test]
    fn measures_the_hand_against_the_face() {
        // A face 150 px wide is 1000 px per metre.
        let face = FaceBox { cx: 320.0, cy: 200.0, width: 150.0 };
        // A hand at the same scale is level with the face.
        let level = to_pose(&flat_hand(1000.0, (470.0, 350.0)), face);
        assert!((level.depth - 1.0).abs() < 0.02, "{}", level.depth);
        // Its wrist is at (470, 400): one face width right, 1.33 down.
        assert!((level.offset[0] - 1.0).abs() < 1e-3 && (level.offset[1] - 200.0 / 150.0).abs() < 1e-3);
        // Twice as big in the picture: half as far from the camera.
        let near = to_pose(&flat_hand(2000.0, (470.0, 350.0)), face);
        assert!((near.depth - 0.5).abs() < 0.02, "{}", near.depth);
    }

    /// Over a folder of frames: `HAND_TEST_FRAMES=dir cargo test hands -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn follows_hands_over_frames() {
        let dir = std::env::var("HAND_TEST_FRAMES").expect("HAND_TEST_FRAMES");
        let mut files: Vec<_> = std::fs::read_dir(dir).expect("dir").flatten().map(|e| e.path()).collect();
        files.sort();
        let mut tracker = HandTracker::new().expect("models");
        let face = FaceBox { cx: 438.0, cy: 195.0, width: 200.0 };
        for (n, path) in files.iter().enumerate() {
            let image = image::open(path).expect("image").to_rgb8();
            let frame = SmallFrame::for_test(image.width() as usize, image.height() as usize, image.into_raw());
            let out = tracker.process(&frame, face, true).expect("process");
            let show = |h: &Option<HandPose>| match h {
                Some(h) => format!("{:6.2} {:6.2} {:5.2}", h.offset[0], h.offset[1], h.depth),
                None => "     -      -     -".to_string(),
            };
            println!("F {n:4} | {} | {}", show(&out[0]), show(&out[1]));
        }
    }

    /// With a real picture: `HAND_TEST_IMAGE=photo.png cargo test hands -- --ignored --nocapture`
    /// prints the joints it finds (frame pixels).
    #[test]
    #[ignore]
    fn finds_hands_in_a_picture() {
        let path = std::env::var("HAND_TEST_IMAGE").expect("HAND_TEST_IMAGE");
        let image = image::open(path).expect("image").to_rgb8();
        let frame = SmallFrame::for_test(image.width() as usize, image.height() as usize, image.into_raw());
        let mut tracker = HandTracker::new().expect("models");
        let palms = tracker.detect(&frame).expect("detect");
        println!("palms {}", palms.len());
        for palm in &palms {
            let roi = upright_roi(&palm.points, palm.points[0], palm.points[2], -0.4, 3.0);
            println!("palm {:.2} roi {:.0} {:.0} {:.0} {:.2}", palm.score, roi.cx, roi.cy, roi.size, roi.angle);
            if let Some(hand) = tracker.landmarks(&frame, &roi).expect("landmarks") {
                let again = tracker.landmarks(&frame, &next_roi(&hand)).expect("landmarks").expect("followed");
                println!("hand right_score {:.2}", again.right_score);
                for p in again.image {
                    println!("joint {:.1} {:.1}", p[0], p[1]);
                }
            }
        }
    }
}
