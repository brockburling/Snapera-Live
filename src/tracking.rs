//! Stage 3: face tracking on its own thread.
//!
//! The capture thread hands a half-resolution RGB copy of each webcam frame to
//! [`TrackerShared::offer_frame`]. The tracking thread runs two small MediaPipe
//! models on the CPU through `tract` (pure Rust, so no extra DLLs):
//!
//! 1. A face detector (BlazeFace, 128x128), only when no face is being tracked.
//! 2. A face mesh (468 landmarks, 192x192) on a rotated crop around the face. The
//!    crop for the next frame is taken from this frame's landmarks, so the
//!    detector is skipped while the face stays in view.
//!
//! From the landmarks it estimates head rotation, mouth opening and blinks,
//! smooths them, and publishes a [`TrackState`] for the render thread.
//!
//! This file has no Bevy code, so it can be tested on its own.

use std::error::Error;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use tract_onnx::prelude::*;

static DETECTOR_ONNX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/models/face_detection_short_range.onnx"
));
static LANDMARK_ONNX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/models/face_landmark.onnx"
));

const DET_SIZE: usize = 128;
const LM_SIZE: usize = 192;
const LANDMARKS: usize = 468;
const DET_THRESHOLD: f32 = 0.5;
const PRESENCE_THRESHOLD: f32 = 0.5;
/// How much larger than the face the landmark crop is (MediaPipe uses 1.5).
const ROI_SCALE: f32 = 1.5;
/// Tracked frames averaged for the neutral pose after start-up or a recalibration.
const CALIBRATION_FRAMES: u32 = 20;
const STATS_PERIOD: Duration = Duration::from_secs(5);

const MAX_YAW: f32 = 50.0 * PI / 180.0;
const MAX_PITCH: f32 = 35.0 * PI / 180.0;
const MAX_ROLL: f32 = 35.0 * PI / 180.0;

// Face mesh landmark indices (MediaPipe canonical face model). "Right" and
// "left" are the person's own sides, so the right eye is on the image's left.
const FOREHEAD: usize = 10;
const CHIN: usize = 152;
const UPPER_LIP: usize = 13;
const LOWER_LIP: usize = 14;
const RIGHT_EYE_OUTER: usize = 33;
const RIGHT_EYE_INNER: usize = 133;
const RIGHT_EYE_TOP: usize = 159;
const RIGHT_EYE_BOTTOM: usize = 145;
const LEFT_EYE_OUTER: usize = 263;
const LEFT_EYE_INNER: usize = 362;
const LEFT_EYE_TOP: usize = 386;
const LEFT_EYE_BOTTOM: usize = 374;

// ---------------------------------------------------------------------------
// Shared state between the capture, tracking and render threads
// ---------------------------------------------------------------------------

/// Expression and head pose for the avatar.
///
/// Angles are in radians, relative to the calibrated neutral pose and already
/// mirrored like a selfie. They are rotations in world space for an avatar
/// that faces the camera along +Z: `yaw` about +Y, `pitch` about +X (positive
/// looks down) and `roll` about +Z. `blink_left` and `blink_right` are the
/// avatar's own eyes. Expression values run from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FacePose {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub mouth_open: f32,
    pub blink_left: f32,
    pub blink_right: f32,
}

/// What the render thread reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct TrackState {
    pub pose: FacePose,
    /// True while a face is being tracked.
    pub tracking: bool,
}

/// A downscaled RGB frame for the tracker.
struct SmallFrame {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
    captured: Instant,
}

#[derive(Default)]
struct Inbox {
    frame: Option<SmallFrame>,
    spare: Option<Vec<u8>>,
}

struct Inner {
    inbox: Mutex<Inbox>,
    frame_ready: Condvar,
    output: Mutex<TrackState>,
    /// Tracking is on (T toggles it). When off, the capture thread skips the copy.
    enabled: AtomicBool,
    /// The tracking thread is running and accepting frames.
    running: AtomicBool,
    recalibrate: AtomicBool,
}

/// Handle shared by the capture thread, the tracking thread and the app.
#[derive(Clone)]
pub struct TrackerShared(Arc<Inner>);

impl Default for TrackerShared {
    fn default() -> Self {
        Self(Arc::new(Inner {
            inbox: Mutex::new(Inbox::default()),
            frame_ready: Condvar::new(),
            output: Mutex::new(TrackState::default()),
            enabled: AtomicBool::new(true),
            running: AtomicBool::new(false),
            recalibrate: AtomicBool::new(false),
        }))
    }
}

/// Locks a mutex, ignoring poisoning: the data is plain values and pixels.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl TrackerShared {
    /// Called by the capture thread with each decoded RGBA frame. Copies a
    /// half-size RGB version for the tracker, reusing buffers. Cheap no-op when
    /// tracking is off or the tracker is not running.
    pub fn offer_frame(&self, rgba: &[u8], width: u32, height: u32) {
        if !self.is_enabled() || !self.0.running.load(Ordering::Relaxed) {
            return;
        }
        let (width, height) = (width as usize, height as usize);
        let (small_w, small_h) = (width / 2, height / 2);
        if small_w == 0 || small_h == 0 || rgba.len() < width * height * 4 {
            return;
        }
        let len = small_w * small_h * 3;

        let recycled = lock(&self.0.inbox).spare.take();
        let mut rgb = match recycled {
            Some(buf) if buf.len() == len => buf,
            _ => vec![0u8; len],
        };
        downscale_half_rgba_to_rgb(rgba, width, small_w, small_h, &mut rgb);

        let mut inbox = lock(&self.0.inbox);
        let frame = SmallFrame {
            width: small_w,
            height: small_h,
            rgb,
            captured: Instant::now(),
        };
        if let Some(stale) = inbox.frame.replace(frame) {
            inbox.spare = Some(stale.rgb);
        }
        drop(inbox);
        self.0.frame_ready.notify_one();
    }

    /// Newest tracking result.
    pub fn state(&self) -> TrackState {
        *lock(&self.0.output)
    }

    pub fn is_enabled(&self) -> bool {
        self.0.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.0.enabled.store(enabled, Ordering::Relaxed);
        if !enabled {
            *lock(&self.0.output) = TrackState::default();
        }
    }

    /// Asks the tracker to take the current pose as the new neutral pose.
    pub fn request_recalibration(&self) {
        self.0.recalibrate.store(true, Ordering::Relaxed);
    }

    fn wait_for_frame(&self) -> SmallFrame {
        let mut inbox = lock(&self.0.inbox);
        loop {
            if let Some(frame) = inbox.frame.take() {
                return frame;
            }
            inbox = self
                .0
                .frame_ready
                .wait(inbox)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    fn recycle(&self, rgb: Vec<u8>) {
        lock(&self.0.inbox).spare = Some(rgb);
    }

    fn publish(&self, state: TrackState) {
        *lock(&self.0.output) = state;
    }
}

/// Box-filters RGBA down to half size and drops alpha.
fn downscale_half_rgba_to_rgb(
    rgba: &[u8],
    src_w: usize,
    dst_w: usize,
    dst_h: usize,
    out: &mut [u8],
) {
    let stride = src_w * 4;
    for y in 0..dst_h {
        let row0 = &rgba[2 * y * stride..][..stride];
        let row1 = &rgba[(2 * y + 1) * stride..][..stride];
        let dst = &mut out[y * dst_w * 3..][..dst_w * 3];
        for x in 0..dst_w {
            let s = 8 * x;
            for c in 0..3 {
                let sum = u16::from(row0[s + c])
                    + u16::from(row0[s + 4 + c])
                    + u16::from(row1[s + c])
                    + u16::from(row1[s + 4 + c]);
                // The sum of four bytes divided by four always fits in a byte.
                dst[3 * x + c] = (sum / 4) as u8;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tracking thread
// ---------------------------------------------------------------------------

pub fn spawn_tracking_thread(shared: TrackerShared) {
    let spawned = thread::Builder::new()
        .name("face-tracking".into())
        .spawn(move || {
            let started = Instant::now();
            let mut tracker = match FaceTracker::new() {
                Ok(tracker) => tracker,
                Err(err) => {
                    eprintln!("[tracking] could not load the face models: {err}");
                    return;
                }
            };
            eprintln!(
                "[tracking] face models ready in {} ms; look straight at the camera to calibrate",
                started.elapsed().as_millis()
            );
            shared.0.running.store(true, Ordering::Relaxed);
            tracking_loop(&shared, &mut tracker);
        });
    if let Err(err) = spawned {
        eprintln!("[tracking] could not start the tracking thread: {err}");
    }
}

fn tracking_loop(shared: &TrackerShared, tracker: &mut FaceTracker) {
    let mut frames = 0u32;
    let mut busy = Duration::ZERO;
    let mut period_start = Instant::now();
    let mut was_tracking = false;

    loop {
        let frame = shared.wait_for_frame();
        if !shared.is_enabled() {
            tracker.reset();
            shared.recycle(frame.rgb);
            continue;
        }
        if shared.0.recalibrate.swap(false, Ordering::Relaxed) {
            tracker.start_calibration();
            eprintln!("[tracking] recalibrating; look straight at the camera");
        }

        let work_start = Instant::now();
        let state = match tracker.process(&frame) {
            Ok(state) => state,
            Err(err) => {
                eprintln!("[tracking] {err}");
                tracker.reset();
                TrackState::default()
            }
        };
        busy += work_start.elapsed();
        frames += 1;

        if state.tracking != was_tracking {
            eprintln!(
                "[tracking] {}",
                if state.tracking {
                    "face found"
                } else {
                    "face lost"
                }
            );
            was_tracking = state.tracking;
        }
        shared.publish(state);
        shared.recycle(frame.rgb);

        if period_start.elapsed() >= STATS_PERIOD {
            let secs = period_start.elapsed().as_secs_f32();
            eprintln!(
                "[tracking] {:.1} fps, {:.1} ms per frame",
                frames as f32 / secs,
                busy.as_secs_f32() * 1000.0 / frames.max(1) as f32,
            );
            frames = 0;
            busy = Duration::ZERO;
            period_start = Instant::now();
        }
    }
}

// ---------------------------------------------------------------------------
// Models and geometry
// ---------------------------------------------------------------------------

type Plan = Arc<TypedRunnableModel>;

fn load_model(bytes: &[u8]) -> TractResult<Plan> {
    let mut reader = bytes;
    tract_onnx::onnx()
        .model_for_read(&mut reader)?
        .into_optimized()?
        .into_runnable()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Vec3f {
    x: f32,
    y: f32,
    z: f32,
}

impl Vec3f {
    fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
    fn normalized(self) -> Self {
        let len = self.length().max(1e-6);
        Self::new(self.x / len, self.y / len, self.z / len)
    }
    fn dist2d(self, o: Self) -> f32 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }
}

/// A rotated square region of the frame, in frame pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Roi {
    cx: f32,
    cy: f32,
    size: f32,
    /// Rotation in radians (image coordinates, y down).
    angle: f32,
}

impl Roi {
    /// Maps crop coordinates (0..1 on each axis) to frame pixels.
    fn point(self, u: f32, v: f32) -> (f32, f32) {
        let (sin, cos) = self.angle.sin_cos();
        let dx = (u - 0.5) * self.size;
        let dy = (v - 0.5) * self.size;
        (self.cx + dx * cos - dy * sin, self.cy + dx * sin + dy * cos)
    }

    /// Square region around `points`, rotated so the line from `a` to `b`
    /// is horizontal, enlarged by [`ROI_SCALE`].
    fn around(points: &[Vec3f], a: Vec3f, b: Vec3f) -> Self {
        let angle = (b.y - a.y).atan2(b.x - a.x);
        let (sin, cos) = angle.sin_cos();
        let (mut min_u, mut max_u) = (f32::MAX, f32::MIN);
        let (mut min_v, mut max_v) = (f32::MAX, f32::MIN);
        for p in points {
            // Rotate into the region's frame.
            let u = p.x * cos + p.y * sin;
            let v = -p.x * sin + p.y * cos;
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        let (cu, cv) = ((min_u + max_u) / 2.0, (min_v + max_v) / 2.0);
        Self {
            cx: cu * cos - cv * sin,
            cy: cu * sin + cv * cos,
            size: (max_u - min_u).max(max_v - min_v) * ROI_SCALE,
            angle,
        }
    }
}

/// Bilinear sample of an RGB frame at pixel coordinates; black outside it.
fn sample(frame: &SmallFrame, x: f32, y: f32) -> [f32; 3] {
    let x = x - 0.5;
    let y = y - 0.5;
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let mut out = [0.0f32; 3];
    for (dy, wy) in [(0.0, 1.0 - fy), (1.0, fy)] {
        for (dx, wx) in [(0.0, 1.0 - fx), (1.0, fx)] {
            let px = x0 + dx;
            let py = y0 + dy;
            if px < 0.0 || py < 0.0 || px >= frame.width as f32 || py >= frame.height as f32 {
                continue;
            }
            // In range and non-negative, checked just above.
            let i = (py as usize * frame.width + px as usize) * 3;
            let w = wx * wy;
            for (c, value) in out.iter_mut().enumerate() {
                *value += w * f32::from(frame.rgb[i + c]);
            }
        }
    }
    out
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-80.0, 80.0)).exp())
}

/// BlazeFace short-range anchor centers, in 0..1 input coordinates.
fn blazeface_anchors() -> Vec<(f32, f32)> {
    let mut anchors = Vec::with_capacity(896);
    for (stride, per_cell) in [(8usize, 2usize), (16, 6)] {
        let grid = DET_SIZE / stride;
        for y in 0..grid {
            for x in 0..grid {
                for _ in 0..per_cell {
                    anchors.push((
                        (x as f32 + 0.5) / grid as f32,
                        (y as f32 + 0.5) / grid as f32,
                    ));
                }
            }
        }
    }
    anchors
}

/// Raw measurements from one frame of landmarks, before calibration.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Measure {
    /// Positive when the nose turns toward the image's right edge.
    yaw: f32,
    /// Positive when looking down.
    pitch: f32,
    /// Angle of the eye line in image coordinates (y down).
    roll: f32,
    /// Lip gap divided by face height.
    mouth: f32,
    /// Eye opening divided by eye width, for the person's right and left eye.
    eye_right: f32,
    eye_left: f32,
}

impl Measure {
    fn from_landmarks(p: &[Vec3f]) -> Self {
        // Head axes in camera space (x right, y down, z away from the camera).
        let x_axis = p[LEFT_EYE_OUTER].sub(p[RIGHT_EYE_OUTER]).normalized();
        let down = p[CHIN].sub(p[FOREHEAD]);
        let z_axis = x_axis.cross(down).normalized();
        // The face points toward the camera, opposite to z_axis.
        let front = Vec3f::new(-z_axis.x, -z_axis.y, -z_axis.z);

        let face_height = p[FOREHEAD].dist2d(p[CHIN]).max(1e-3);
        let eye_ratio = |top: usize, bottom: usize, outer: usize, inner: usize| {
            p[top].dist2d(p[bottom]) / p[outer].dist2d(p[inner]).max(1e-3)
        };

        Self {
            yaw: front.x.atan2(-front.z),
            pitch: front.y.clamp(-1.0, 1.0).asin(),
            roll: x_axis.y.atan2(x_axis.x),
            mouth: p[UPPER_LIP].dist2d(p[LOWER_LIP]) / face_height,
            eye_right: eye_ratio(
                RIGHT_EYE_TOP,
                RIGHT_EYE_BOTTOM,
                RIGHT_EYE_OUTER,
                RIGHT_EYE_INNER,
            ),
            eye_left: eye_ratio(
                LEFT_EYE_TOP,
                LEFT_EYE_BOTTOM,
                LEFT_EYE_OUTER,
                LEFT_EYE_INNER,
            ),
        }
    }
}

/// Neutral pose: head straight, mouth closed, eyes open.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Neutral {
    yaw: f32,
    pitch: f32,
    roll: f32,
    mouth: f32,
    eye_right: f32,
    eye_left: f32,
}

impl Default for Neutral {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            mouth: 0.0,
            eye_right: 0.3,
            eye_left: 0.3,
        }
    }
}

fn wrap_angle(a: f32) -> f32 {
    (a + PI).rem_euclid(2.0 * PI) - PI
}

/// Turns a measurement into an avatar pose: subtract the neutral pose, mirror
/// like a selfie, clamp, and map mouth and eyes to 0..1.
fn to_pose(m: &Measure, n: &Neutral) -> FacePose {
    let blink = |eye: f32, open: f32| {
        let ratio = eye / open.max(0.05);
        // Fully open at 75% of the calibrated opening, fully shut at 35%.
        ((0.75 - ratio) / 0.40).clamp(0.0, 1.0)
    };
    FacePose {
        // Mirror: the person's turn toward the image's right becomes a turn
        // toward the viewer's left, a negative rotation about +Y.
        yaw: (-wrap_angle(m.yaw - n.yaw)).clamp(-MAX_YAW, MAX_YAW),
        pitch: wrap_angle(m.pitch - n.pitch).clamp(-MAX_PITCH, MAX_PITCH),
        roll: wrap_angle(m.roll - n.roll).clamp(-MAX_ROLL, MAX_ROLL),
        mouth_open: ((m.mouth - n.mouth - 0.01) / 0.15).clamp(0.0, 1.0),
        // In the mirror, the person's right eye is the avatar's left eye.
        blink_left: blink(m.eye_right, n.eye_right),
        blink_right: blink(m.eye_left, n.eye_left),
    }
}

/// One Euro filter: smooth when still, responsive when moving.
#[derive(Clone, Copy, Debug)]
struct OneEuro {
    min_cutoff: f32,
    beta: f32,
    value: Option<f32>,
    derivative: f32,
}

impl OneEuro {
    const fn new(min_cutoff: f32, beta: f32) -> Self {
        Self {
            min_cutoff,
            beta,
            value: None,
            derivative: 0.0,
        }
    }

    fn alpha(cutoff: f32, dt: f32) -> f32 {
        let tau = 1.0 / (2.0 * PI * cutoff);
        1.0 / (1.0 + tau / dt)
    }

    fn filter(&mut self, x: f32, dt: f32) -> f32 {
        let Some(prev) = self.value else {
            self.value = Some(x);
            return x;
        };
        let dt = dt.max(1e-3);
        let dx = (x - prev) / dt;
        self.derivative += Self::alpha(1.0, dt) * (dx - self.derivative);
        let cutoff = self.min_cutoff + self.beta * self.derivative.abs();
        let out = prev + Self::alpha(cutoff, dt) * (x - prev);
        self.value = Some(out);
        out
    }

    fn reset(&mut self) {
        self.value = None;
        self.derivative = 0.0;
    }
}

struct PoseFilter {
    channels: [OneEuro; 6],
    last: Option<Instant>,
}

impl PoseFilter {
    fn new() -> Self {
        let angle = OneEuro::new(1.0, 0.8);
        let face = OneEuro::new(3.0, 1.0);
        Self {
            channels: [angle, angle, angle, face, face, face],
            last: None,
        }
    }

    fn apply(&mut self, pose: FacePose, at: Instant) -> FacePose {
        let dt = self.last.map_or(1.0 / 30.0, |last| {
            at.saturating_duration_since(last).as_secs_f32()
        });
        self.last = Some(at);
        let raw = [
            pose.yaw,
            pose.pitch,
            pose.roll,
            pose.mouth_open,
            pose.blink_left,
            pose.blink_right,
        ];
        let mut out = [0.0f32; 6];
        for ((o, x), f) in out.iter_mut().zip(raw).zip(&mut self.channels) {
            *o = f.filter(x, dt);
        }
        FacePose {
            yaw: out[0],
            pitch: out[1],
            roll: out[2],
            mouth_open: out[3].clamp(0.0, 1.0),
            blink_left: out[4].clamp(0.0, 1.0),
            blink_right: out[5].clamp(0.0, 1.0),
        }
    }

    fn reset(&mut self) {
        for channel in &mut self.channels {
            channel.reset();
        }
        self.last = None;
    }
}

struct Calibration {
    sum: Measure,
    count: u32,
}

struct FaceTracker {
    detector: Plan,
    landmarker: Plan,
    anchors: Vec<(f32, f32)>,
    det_input: Vec<f32>,
    lm_input: Vec<f32>,
    landmarks: Vec<Vec3f>,
    roi: Option<Roi>,
    neutral: Neutral,
    calibration: Option<Calibration>,
    filter: PoseFilter,
}

impl FaceTracker {
    fn new() -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            detector: load_model(DETECTOR_ONNX)?,
            landmarker: load_model(LANDMARK_ONNX)?,
            anchors: blazeface_anchors(),
            det_input: vec![0.0; DET_SIZE * DET_SIZE * 3],
            lm_input: vec![0.0; LM_SIZE * LM_SIZE * 3],
            landmarks: Vec::with_capacity(LANDMARKS),
            roi: None,
            neutral: Neutral::default(),
            calibration: Some(Calibration {
                sum: Measure::default(),
                count: 0,
            }),
            filter: PoseFilter::new(),
        })
    }

    fn reset(&mut self) {
        self.roi = None;
        self.filter.reset();
    }

    fn start_calibration(&mut self) {
        self.calibration = Some(Calibration {
            sum: Measure::default(),
            count: 0,
        });
    }

    fn process(&mut self, frame: &SmallFrame) -> TractResult<TrackState> {
        let roi = match self.roi {
            Some(roi) => roi,
            None => match self.detect(frame)? {
                Some(roi) => roi,
                None => {
                    self.filter.reset();
                    return Ok(TrackState::default());
                }
            },
        };

        if !self.landmarks(frame, &roi)? {
            // Lost the face. Try the detector straight away on this frame.
            self.roi = None;
            let found = self.detect(frame)?;
            let tracked = match found {
                Some(roi) => self.landmarks(frame, &roi)?,
                None => false,
            };
            if !tracked {
                self.filter.reset();
                return Ok(TrackState::default());
            }
        }

        let p = &self.landmarks;
        self.roi = Some(Roi::around(p, p[RIGHT_EYE_OUTER], p[LEFT_EYE_OUTER]));

        let measure = Measure::from_landmarks(&self.landmarks);
        self.calibrate(&measure);
        let pose = to_pose(&measure, &self.neutral);
        Ok(TrackState {
            pose: self.filter.apply(pose, frame.captured),
            tracking: true,
        })
    }

    fn calibrate(&mut self, m: &Measure) {
        let Some(cal) = self.calibration.as_mut() else {
            return;
        };
        cal.sum.yaw += m.yaw;
        cal.sum.pitch += m.pitch;
        cal.sum.roll += m.roll;
        cal.sum.mouth += m.mouth;
        cal.sum.eye_right += m.eye_right;
        cal.sum.eye_left += m.eye_left;
        cal.count += 1;
        if cal.count < CALIBRATION_FRAMES {
            return;
        }
        let n = cal.count as f32;
        self.neutral = Neutral {
            yaw: cal.sum.yaw / n,
            pitch: cal.sum.pitch / n,
            roll: cal.sum.roll / n,
            mouth: cal.sum.mouth / n,
            eye_right: (cal.sum.eye_right / n).max(0.12),
            eye_left: (cal.sum.eye_left / n).max(0.12),
        };
        self.calibration = None;
        eprintln!("[tracking] calibrated (press C in the window to recalibrate)");
    }

    /// Looks for a face, first in the whole frame, then in square tiles across
    /// it (left, middle, right), which makes small, distant faces bigger for the
    /// 128x128 detector. Returns the crop region for the landmark model.
    fn detect(&mut self, frame: &SmallFrame) -> TractResult<Option<Roi>> {
        let (w, h) = (frame.width as f32, frame.height as f32);
        let side = w.max(h);
        if let Some(roi) = self.detect_in(frame, (w - side) / 2.0, (h - side) / 2.0, side)? {
            return Ok(Some(roi));
        }
        let tile = w.min(h);
        if side - tile < 1.0 {
            return Ok(None);
        }
        let (step_x, step_y) = if w > h {
            ((w - tile) / 2.0, 0.0)
        } else {
            (0.0, (h - tile) / 2.0)
        };
        for k in 0..3 {
            let k = k as f32;
            if let Some(roi) = self.detect_in(frame, k * step_x, k * step_y, tile)? {
                return Ok(Some(roi));
            }
        }
        Ok(None)
    }

    /// Runs the detector on the square with top-left corner (`x0`, `y0`) and
    /// side `side`, in frame pixels. Parts outside the frame are black.
    fn detect_in(
        &mut self,
        frame: &SmallFrame,
        x0: f32,
        y0: f32,
        side: f32,
    ) -> TractResult<Option<Roi>> {
        let scale = side / DET_SIZE as f32;
        for y in 0..DET_SIZE {
            for x in 0..DET_SIZE {
                let fx = x0 + (x as f32 + 0.5) * scale;
                let fy = y0 + (y as f32 + 0.5) * scale;
                let rgb = sample(frame, fx, fy);
                let i = (y * DET_SIZE + x) * 3;
                for (dst, value) in self.det_input[i..i + 3].iter_mut().zip(rgb) {
                    *dst = value / 127.5 - 1.0;
                }
            }
        }

        let input = Tensor::from_shape(&[1, DET_SIZE, DET_SIZE, 3], &self.det_input)?;
        let outputs = self.detector.run(tvec!(input.into_tvalue()))?;
        let boxes = outputs[0].to_plain_array_view::<f32>()?;
        let scores = outputs[1].to_plain_array_view::<f32>()?;
        let boxes: Vec<f32> = boxes.iter().copied().collect();
        let scores: Vec<f32> = scores.iter().copied().collect();
        if scores.len() != self.anchors.len() || boxes.len() != self.anchors.len() * 16 {
            return Err(TractError::msg(format!(
                "unexpected detector output sizes {} and {}",
                boxes.len(),
                scores.len()
            )));
        }

        let best = scores
            .iter()
            .enumerate()
            .map(|(i, &s)| (i, sigmoid(s)))
            .filter(|&(_, s)| s >= DET_THRESHOLD)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((i, _)) = best else {
            return Ok(None);
        };

        let r = &boxes[i * 16..i * 16 + 16];
        let (ax, ay) = self.anchors[i];
        let to_frame = |rx: f32, ry: f32| {
            (
                x0 + (rx / DET_SIZE as f32 + ax) * side,
                y0 + (ry / DET_SIZE as f32 + ay) * side,
            )
        };
        let (cx, cy) = to_frame(r[0], r[1]);
        let w = r[2] / DET_SIZE as f32 * side;
        let h = r[3] / DET_SIZE as f32 * side;
        // Keypoints 0 and 1 are the person's right and left eye.
        let (rx, ry) = to_frame(r[4], r[5]);
        let (lx, ly) = to_frame(r[6], r[7]);

        Ok(Some(Roi {
            cx,
            cy,
            size: w.max(h) * ROI_SCALE,
            angle: (ly - ry).atan2(lx - rx),
        }))
    }

    /// Runs the face mesh on the region. Fills `self.landmarks` in frame
    /// coordinates and returns whether a face is present.
    fn landmarks(&mut self, frame: &SmallFrame, roi: &Roi) -> TractResult<bool> {
        if !(roi.size.is_finite() && roi.size > 8.0) {
            return Ok(false);
        }
        for y in 0..LM_SIZE {
            for x in 0..LM_SIZE {
                let (fx, fy) = roi.point(
                    (x as f32 + 0.5) / LM_SIZE as f32,
                    (y as f32 + 0.5) / LM_SIZE as f32,
                );
                let rgb = sample(frame, fx, fy);
                let i = (y * LM_SIZE + x) * 3;
                for (dst, value) in self.lm_input[i..i + 3].iter_mut().zip(rgb) {
                    *dst = value / 255.0;
                }
            }
        }

        let input = Tensor::from_shape(&[1, LM_SIZE, LM_SIZE, 3], &self.lm_input)?;
        let outputs = self.landmarker.run(tvec!(input.into_tvalue()))?;
        let points = outputs[0].to_plain_array_view::<f32>()?;
        let presence = outputs[1].to_plain_array_view::<f32>()?;
        let presence = presence.iter().next().copied().map_or(0.0, sigmoid);
        if presence < PRESENCE_THRESHOLD {
            return Ok(false);
        }
        if points.len() != LANDMARKS * 3 {
            return Err(TractError::msg(format!(
                "unexpected landmark output size {}",
                points.len()
            )));
        }

        // Landmarks are in 192x192 crop pixels; depth uses the same scale as x.
        let crop_to_frame = roi.size / LM_SIZE as f32;
        self.landmarks.clear();
        let mut values = points.iter().copied();
        while let (Some(x), Some(y), Some(z)) = (values.next(), values.next(), values.next()) {
            let (fx, fy) = roi.point(x / LM_SIZE as f32, y / LM_SIZE as f32);
            self.landmarks.push(Vec3f::new(fx, fy, z * crop_to_frame));
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure_with(yaw: f32, pitch: f32, roll: f32) -> Measure {
        Measure {
            yaw,
            pitch,
            roll,
            mouth: 0.0,
            eye_right: 0.3,
            eye_left: 0.3,
        }
    }

    #[test]
    fn anchor_count_matches_model() {
        assert_eq!(blazeface_anchors().len(), 896);
    }

    #[test]
    fn neutral_measure_gives_neutral_pose() {
        let pose = to_pose(&measure_with(0.0, 0.0, 0.0), &Neutral::default());
        assert!(pose.yaw.abs() < 1e-6 && pose.pitch.abs() < 1e-6 && pose.roll.abs() < 1e-6);
        assert!(pose.mouth_open < 1e-6);
        assert!(pose.blink_left < 1e-6 && pose.blink_right < 1e-6);
    }

    #[test]
    fn yaw_is_mirrored_and_clamped() {
        let pose = to_pose(&measure_with(0.3, 0.0, 0.0), &Neutral::default());
        assert!((pose.yaw + 0.3).abs() < 1e-6);
        let pose = to_pose(&measure_with(3.0, 0.0, 0.0), &Neutral::default());
        assert!((pose.yaw + MAX_YAW).abs() < 1e-6);
    }

    #[test]
    fn closed_eye_blinks_the_mirrored_eye() {
        let mut m = measure_with(0.0, 0.0, 0.0);
        m.eye_right = 0.05;
        let pose = to_pose(&m, &Neutral::default());
        assert!((pose.blink_left - 1.0).abs() < 1e-6);
        assert!(pose.blink_right < 1e-6);
    }

    #[test]
    fn roi_round_trips_center() {
        let roi = Roi {
            cx: 100.0,
            cy: 50.0,
            size: 40.0,
            angle: 0.3,
        };
        let (x, y) = roi.point(0.5, 0.5);
        assert!((x - 100.0).abs() < 1e-4 && (y - 50.0).abs() < 1e-4);
    }

    #[test]
    fn roi_around_square_is_centered() {
        let pts = [
            Vec3f::new(10.0, 10.0, 0.0),
            Vec3f::new(30.0, 10.0, 0.0),
            Vec3f::new(10.0, 30.0, 0.0),
            Vec3f::new(30.0, 30.0, 0.0),
        ];
        let roi = Roi::around(&pts, pts[0], pts[1]);
        assert!((roi.cx - 20.0).abs() < 1e-4 && (roi.cy - 20.0).abs() < 1e-4);
        assert!((roi.size - 30.0).abs() < 1e-4);
        assert!(roi.angle.abs() < 1e-6);
    }

    #[test]
    fn downscale_averages_blocks() {
        // 2x2 RGBA image -> 1x1 RGB.
        let rgba = [
            0, 0, 0, 255, 100, 0, 0, 255, //
            0, 200, 0, 255, 100, 200, 40, 255,
        ];
        let mut out = [0u8; 3];
        downscale_half_rgba_to_rgb(&rgba, 2, 1, 1, &mut out);
        assert_eq!(out, [50, 100, 10]);
    }

    #[test]
    fn one_euro_starts_at_first_value() {
        let mut f = OneEuro::new(1.0, 0.5);
        assert!((f.filter(2.0, 0.033) - 2.0).abs() < 1e-6);
        let next = f.filter(4.0, 0.033);
        assert!(next > 2.0 && next < 4.0);
    }

    /// End-to-end check on a real photo, if one is provided:
    /// `SNAPERA_TEST_FACE=path/to/face.rgb24 W H cargo test -- --ignored`.
    #[test]
    #[ignore = "needs a test image"]
    fn tracks_a_test_face() {
        let spec = std::env::var("SNAPERA_TEST_FACE").expect("set SNAPERA_TEST_FACE");
        let mut parts = spec.split_whitespace();
        let path = parts.next().expect("path");
        let width: usize = parts.next().and_then(|s| s.parse().ok()).expect("width");
        let height: usize = parts.next().and_then(|s| s.parse().ok()).expect("height");
        let rgb = std::fs::read(path).expect("read image");
        assert_eq!(rgb.len(), width * height * 3);
        let frame = SmallFrame {
            width,
            height,
            rgb,
            captured: Instant::now(),
        };
        let mut tracker = FaceTracker::new().expect("models load");
        let t0 = Instant::now();
        let first = tracker.process(&frame).expect("process");
        let first_ms = t0.elapsed().as_secs_f32() * 1000.0;
        assert!(first.tracking, "no face found");
        let t1 = Instant::now();
        let runs = 20;
        let mut state = first;
        for _ in 0..runs {
            state = tracker.process(&frame).expect("process");
            assert!(state.tracking, "lost the face while tracking");
        }
        let per_frame = t1.elapsed().as_secs_f32() * 1000.0 / runs as f32;
        let p = &tracker.landmarks;
        println!(
            "first frame {first_ms:.1} ms, tracked {per_frame:.2} ms/frame; nose {:?} eyes {:?} {:?}",
            p[1], p[RIGHT_EYE_OUTER], p[LEFT_EYE_OUTER]
        );
        println!("measure {:?}", Measure::from_landmarks(p));
        println!("pose after calibration {:?}", state.pose);
    }
}
