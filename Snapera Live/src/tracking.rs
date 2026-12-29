//! Stage 3: face tracking on its own thread.
//!
//! The capture thread writes each webcam frame at half size, as RGB, for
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
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use tract_linalg::multithread::{Executor, multithread_tract_scope};
use tract_onnx::prelude::*;

static DETECTOR_ONNX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../assets/models/face_detection_short_range.onnx"
));
static LANDMARK_ONNX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../assets/models/face_landmark.onnx"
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
const STATS_PERIOD: Duration = Duration::from_secs(1);
/// Print the statistics to the console every this many periods.
const PRINT_EVERY: u32 = 10;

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
const MOUTH_RIGHT: usize = 61;
const MOUTH_LEFT: usize = 291;
const LIP_TOP: usize = 0;
const LIP_BOTTOM: usize = 17;
// The top of each brow, around its middle.
const RIGHT_BROW: [usize; 3] = [63, 105, 66];
const LEFT_BROW: [usize; 3] = [293, 334, 296];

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
    /// The avatar's own brows: -1 (drawn down) to 1 (raised), 0 at rest.
    pub brow_left: f32,
    pub brow_right: f32,
    /// 0 to 1.
    pub smile: f32,
    /// How wide the mouth is held: -1 (pursed) to 1 (stretched), 0 at rest.
    pub mouth_wide: f32,
    /// Where the eyes look, away from straight ahead: -1 to 1, turning like
    /// `yaw` and `pitch` (positive `gaze_y` looks down).
    pub gaze_x: f32,
    pub gaze_y: f32,
    /// How far the head has moved sideways from where it rests, in head
    /// sizes: positive is toward the avatar's left (mirrored, like `yaw`).
    pub body_shift: f32,
    /// How much nearer the head is than where it rests (it looks that much
    /// bigger: 0.2 is a fifth), negative when farther.
    pub body_near: f32,
    /// The finer parts of the face (see `face_more`).
    pub more: crate::face_more::More,
}

/// A rotated rectangle in the full-resolution camera frame, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Region {
    pub cx: f32,
    pub cy: f32,
    pub width: f32,
    pub height: f32,
    /// Rotation in radians (image coordinates, y down).
    pub angle: f32,
}

/// Where the eyes and mouth are in the camera frame, for the face cutouts.
/// "Right" and "left" are the person's own sides.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceRegions {
    pub eye_right: Region,
    pub eye_left: Region,
    pub mouth: Region,
}

/// Width-to-height ratio of the eye and mouth cutouts.
pub const CUTOUT_ASPECT: f32 = 1.6;

/// What the render thread reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct TrackState {
    pub pose: FacePose,
    /// True while a face is being tracked.
    pub tracking: bool,
    /// Eye and mouth regions while a face is tracked.
    pub regions: Option<FaceRegions>,
    /// The camera frame (`Frame::seq`) this result was measured on.
    pub frame: u64,
    /// The person's left and right hands, while hand tracking is on and
    /// they're in view.
    pub hands: [Option<crate::hands::HandPose>; 2],
}

/// A downscaled RGB frame for the tracker.
pub(crate) struct SmallFrame {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) rgb: Vec<u8>,
    captured: Instant,
    /// `Frame::seq` of the camera frame it was made from.
    seq: u64,
}

#[cfg(test)]
impl SmallFrame {
    pub(crate) fn for_test(width: usize, height: usize, rgb: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgb,
            captured: Instant::now(),
            seq: 0,
        }
    }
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
    /// Hand tracking is on, and whether left and right are exchanged.
    hands: AtomicBool,
    hands_swap: AtomicBool,
    /// Face cutouts are on: find and steady the eye and mouth boxes.
    cutouts: AtomicBool,
    /// Where the eyes look is wanted (it's read from the picture, which
    /// takes a little work of its own).
    gaze: AtomicBool,
    /// How many processor threads the models may use (1: just this one).
    threads: AtomicU32,
    /// The tracking thread is running and accepting frames.
    running: AtomicBool,
    recalibrate: AtomicBool,
    /// Frames per second and milliseconds per frame, updated every second.
    stats: Mutex<(f32, f32)>,
    /// Shortest time between tracked frames, in microseconds (0 = no limit).
    min_interval_us: AtomicU64,
    last_offer: Mutex<Option<Instant>>,
    /// Wakes the app to draw a new frame as soon as a result is ready, so the
    /// avatar doesn't wait for the next scheduled frame.
    waker: Mutex<Option<Waker>>,
}

type Waker = Box<dyn Fn() + Send + Sync>;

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
            hands: AtomicBool::new(false),
            hands_swap: AtomicBool::new(false),
            cutouts: AtomicBool::new(false),
            gaze: AtomicBool::new(true),
            threads: AtomicU32::new(1),
            running: AtomicBool::new(false),
            recalibrate: AtomicBool::new(false),
            stats: Mutex::new((0.0, 0.0)),
            min_interval_us: AtomicU64::new(0),
            last_offer: Mutex::new(None),
            waker: Mutex::new(None),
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
    /// Whether a frame would be tracked now: tracking is on and running, and
    /// it's time for the next one (see `set_max_fps`).
    pub fn wants_frame(&self) -> bool {
        if !self.is_enabled() || !self.0.running.load(Ordering::Relaxed) {
            return false;
        }
        let min = Duration::from_micros(self.0.min_interval_us.load(Ordering::Relaxed));
        !lock(&self.0.last_offer).is_some_and(|t| t.elapsed() < min)
    }

    /// Hands the tracker a frame `width` by `height` pixels: `fill` writes it
    /// at half that size, as RGB, into the bytes it's given (reused from one
    /// frame to the next), and says whether it could. Ask `wants_frame` first.
    /// Returns what `fill` said.
    pub fn offer_frame(&self, width: u32, height: u32, seq: u64, fill: impl FnOnce(&mut [u8]) -> bool) -> bool {
        let (small_w, small_h) = (width as usize / 2, height as usize / 2);
        if small_w == 0 || small_h == 0 {
            return false;
        }
        *lock(&self.0.last_offer) = Some(Instant::now());
        let len = small_w * small_h * 3;
        let recycled = lock(&self.0.inbox).spare.take();
        let mut rgb = match recycled {
            Some(buf) if buf.len() == len => buf,
            _ => vec![0u8; len],
        };
        let filled = fill(&mut rgb);

        let mut inbox = lock(&self.0.inbox);
        if !filled {
            inbox.spare = Some(rgb);
            return false;
        }
        let frame = SmallFrame {
            width: small_w,
            height: small_h,
            rgb,
            captured: Instant::now(),
            seq,
        };
        if let Some(stale) = inbox.frame.replace(frame) {
            inbox.spare = Some(stale.rgb);
        }
        drop(inbox);
        self.0.frame_ready.notify_one();
        true
    }

    /// Newest tracking result.
    pub fn state(&self) -> TrackState {
        *lock(&self.0.output)
    }

    pub fn is_enabled(&self) -> bool {
        self.0.enabled.load(Ordering::Relaxed)
    }

    /// Turns hand tracking on or off (`swap`: for cameras that mirror).
    pub fn set_hands(&self, on: bool, swap: bool) {
        self.0.hands.store(on, Ordering::Relaxed);
        self.0.hands_swap.store(swap, Ordering::Relaxed);
    }

    /// Whether the eye and mouth boxes are wanted (only the face cutouts
    /// use them; finding and steadying them is work on every frame).
    pub fn set_threads(&self, threads: u32) {
        self.0.threads.store(threads.clamp(1, 8), Ordering::Relaxed);
    }

    pub fn set_gaze(&self, on: bool) {
        self.0.gaze.store(on, Ordering::Relaxed);
    }

    pub fn set_cutouts(&self, on: bool) {
        self.0.cutouts.store(on, Ordering::Relaxed);
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.0.enabled.store(enabled, Ordering::Relaxed);
        if !enabled {
            *lock(&self.0.output) = TrackState::default();
        }
    }

    /// Limits how many frames per second are tracked (0 = no limit).
    pub fn set_max_fps(&self, fps: u32) {
        // A little under the frame interval, so 30 fps cameras aren't
        // throttled to 15 by timing jitter.
        let us = if fps == 0 {
            0
        } else {
            900_000 / u64::from(fps)
        };
        self.0.min_interval_us.store(us, Ordering::Relaxed);
    }

    /// Tracking frames per second and milliseconds per frame.
    pub fn stats(&self) -> (f32, f32) {
        *lock(&self.0.stats)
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
        let wake = state.tracking;
        *lock(&self.0.output) = state;
        if wake && let Some(waker) = lock(&self.0.waker).as_ref() {
            waker();
        }
    }

    /// Sets what to call when a new tracking result is ready.
    pub fn set_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        *lock(&self.0.waker) = Some(Box::new(waker));
    }
}

/// Shrinks an RGBA picture `src_w` pixels across to half its size, as RGB.
pub fn half_from_rgba(rgba: &[u8], src_w: usize, out: &mut [u8]) {
    let (dst_w, stride) = (src_w / 2, src_w * 4);
    let dst_h = out.len() / (dst_w * 3).max(1);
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
                    crate::log_line!("[tracking] could not load the face models: {err}");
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
        crate::log_line!("[tracking] could not start the tracking thread: {err}");
    }
}

/// What runs the models: this thread alone, or a pool of that many.
fn executor_for(threads: u32) -> Executor {
    if threads <= 1 {
        Executor::SingleThread
    } else {
        Executor::multithread_with_name(threads as usize, "snapera-models")
    }
}

fn tracking_loop(shared: &TrackerShared, tracker: &mut FaceTracker) {
    let mut frames = 0u32;
    let mut busy = Duration::ZERO;
    let mut period_start = Instant::now();
    let mut was_tracking = false;
    let mut periods = 0u32;
    // Hand tracking: its models load the first time it's switched on.
    let mut hands: Option<crate::hands::HandTracker> = None;
    let mut face: Option<crate::hands::FaceBox> = None;
    // The models' helpers: more processor threads than this one, if asked.
    let mut helpers: (u32, Executor) = (1, Executor::SingleThread);

    loop {
        let frame = shared.wait_for_frame();
        if !shared.is_enabled() {
            *lock(&shared.0.stats) = (0.0, 0.0);
            tracker.reset();
            shared.recycle(frame.rgb);
            continue;
        }
        if shared.0.recalibrate.swap(false, Ordering::Relaxed) {
            tracker.start_calibration();
            crate::log_line!("[tracking] recalibrating; look straight at the camera");
        }

        let threads = shared.0.threads.load(Ordering::Relaxed);
        if threads != helpers.0 {
            helpers = (threads, executor_for(threads));
            crate::log_line!("[tracking] the models use {threads} processor thread(s)");
        }
        let work_start = Instant::now();
        tracker.set_cutouts(shared.0.cutouts.load(Ordering::Relaxed));
        tracker.gaze = shared.0.gaze.load(Ordering::Relaxed);
        let processed = multithread_tract_scope(helpers.1.clone(), || tracker.process(&frame));
        let mut state = match processed {
            Ok(state) => state,
            Err(err) => {
                crate::log_line!("[tracking] {err}");
                tracker.reset();
                TrackState::default()
            }
        };
        if shared.0.hands.load(Ordering::Relaxed) {
            if state.tracking {
                face = tracker.face_box();
            }
            // Before any face was seen: as if it were in the middle.
            let face_box = face.unwrap_or(crate::hands::FaceBox {
                cx: frame.width as f32 / 2.0,
                cy: frame.height as f32 * 0.4,
                width: frame.width as f32 * 0.2,
            });
            if hands.is_none() {
                match crate::hands::HandTracker::new() {
                    Ok(h) => {
                        crate::log_line!("[tracking] hand models ready");
                        hands = Some(h);
                    }
                    Err(err) => {
                        crate::log_line!("[tracking] hand models: {err}");
                        shared.0.hands.store(false, Ordering::Relaxed);
                    }
                }
            }
            if let Some(h) = hands.as_mut() {
                let swap = shared.0.hands_swap.load(Ordering::Relaxed);
                match multithread_tract_scope(helpers.1.clone(), || h.process(&frame, face_box, swap)) {
                    Ok(found) => state.hands = found,
                    Err(err) => {
                        crate::log_line!("[tracking] hands: {err}");
                        h.reset();
                    }
                }
            }
        } else if let Some(h) = hands.as_mut() {
            h.reset();
        }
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
            let fps = frames as f32 / secs;
            let ms = busy.as_secs_f32() * 1000.0 / frames.max(1) as f32;
            *lock(&shared.0.stats) = (fps, ms);
            periods += 1;
            if periods.is_multiple_of(PRINT_EVERY) {
                crate::log_line!("[tracking] {fps:.1} fps, {ms:.1} ms per frame");
            }
            frames = 0;
            busy = Duration::ZERO;
            period_start = Instant::now();
        }
    }
}

// ---------------------------------------------------------------------------
// Models and geometry
// ---------------------------------------------------------------------------

pub(crate) type Plan = Arc<TypedRunnableModel>;

pub(crate) fn load_model(bytes: &[u8]) -> TractResult<Plan> {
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
pub(crate) struct Roi {
    pub(crate) cx: f32,
    pub(crate) cy: f32,
    pub(crate) size: f32,
    /// Rotation in radians (image coordinates, y down).
    pub(crate) angle: f32,
}

impl Roi {
    /// The square with its top left corner at `x0`, `y0`, not turned.
    pub(crate) fn square(x0: f32, y0: f32, side: f32) -> Self {
        Self { cx: x0 + side / 2.0, cy: y0 + side / 2.0, size: side, angle: 0.0 }
    }

    /// Maps crop coordinates (0..1 on each axis) to frame pixels.
    pub(crate) fn point(self, u: f32, v: f32) -> (f32, f32) {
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

/// Fills `out` (`size` x `size` RGB, 0 to 1) with the region of the frame,
/// sampled smoothly: the same picture `Roi::point` and `sample` give pixel
/// by pixel, worked out a row at a time, with the usual case (all four
/// pixels around a spot inside the frame) read straight from the frame.
pub(crate) fn crop(frame: &SmallFrame, roi: &Roi, size: usize, out: &mut [f32]) {
    let (sin, cos) = roi.angle.sin_cos();
    let (width, height) = (frame.width, frame.height);
    let (most_x, most_y) = (width as f32 - 1.0, height as f32 - 1.0);
    let rgb = &frame.rgb;
    for (y, row) in out.chunks_exact_mut(size * 3).take(size).enumerate() {
        let dy = ((y as f32 + 0.5) / size as f32 - 0.5) * roi.size;
        for (x, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let dx = ((x as f32 + 0.5) / size as f32 - 0.5) * roi.size;
            let fx = roi.cx + dx * cos - dy * sin;
            let fy = roi.cy + dx * sin + dy * cos;
            // (Pixel middles sit at half coordinates.)
            let (sx, sy) = (fx - 0.5, fy - 0.5);
            if sx >= 0.0 && sy >= 0.0 && sx < most_x && sy < most_y {
                let (x0, y0) = (sx as usize, sy as usize);
                let (tx, ty) = (sx - x0 as f32, sy - y0 as f32);
                let top = (y0 * width + x0) * 3;
                let bottom = top + width * 3;
                let (w00, w10, w01, w11) = ((1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty);
                for c in 0..3 {
                    let value = w00 * f32::from(rgb[top + c])
                        + w10 * f32::from(rgb[top + 3 + c])
                        + w01 * f32::from(rgb[bottom + c])
                        + w11 * f32::from(rgb[bottom + 3 + c]);
                    pixel[c] = value / 255.0;
                }
            } else {
                // At or past the frame's edge: the careful way.
                for (dst, value) in pixel.iter_mut().zip(sample(frame, fx, fy)) {
                    *dst = value / 255.0;
                }
            }
        }
    }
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
    /// Each brow's height above its eye, divided by face height.
    brow_right: f32,
    brow_left: f32,
    /// Mouth width divided by the distance between the eyes' outer corners.
    mouth_width: f32,
    /// How far the mouth's corners sit above its middle, divided by face
    /// height (negative: below).
    mouth_lift: f32,
    /// The same for each corner alone: the person's right and left.
    lift_right: f32,
    lift_left: f32,
    /// How far the mouth's middle is from the face's middle line, toward
    /// the image's right, divided by the distance between the eyes' outer
    /// corners.
    mouth_shift: f32,
    /// Where the pupils sit in the eyes, both eyes averaged: across (toward
    /// the image's right is positive) and down, in eye half-widths. Measured
    /// from the picture (`pupils`), not the landmarks.
    gaze_x: f32,
    gaze_y: f32,
    /// Where the head is across the picture (pixels), and how big (forehead
    /// to chin, depth counted, so turning it doesn't shrink it).
    head_x: f32,
    head_size: f32,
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
        // Across the face and down it, in the picture.
        let across = {
            let (dx, dy) = (p[LEFT_EYE_OUTER].x - p[RIGHT_EYE_OUTER].x, p[LEFT_EYE_OUTER].y - p[RIGHT_EYE_OUTER].y);
            let len = dx.hypot(dy).max(1e-3);
            (dx / len, dy / len)
        };
        let down_2d = (-across.1, across.0);
        let along_down = |from: (f32, f32), to: (f32, f32)| (to.0 - from.0) * down_2d.0 + (to.1 - from.1) * down_2d.1;
        let brow = |brow: &[usize], outer: usize, inner: usize| {
            let eye = mean(p, &[outer, inner]);
            along_down(mean(p, brow), eye) / face_height
        };
        let eye_span = p[RIGHT_EYE_OUTER].dist2d(p[LEFT_EYE_OUTER]).max(1e-3);
        let corners = mean(p, &[MOUTH_RIGHT, MOUTH_LEFT]);
        let lips = mean(p, &[UPPER_LIP, LOWER_LIP]);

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
            brow_right: brow(&RIGHT_BROW, RIGHT_EYE_OUTER, RIGHT_EYE_INNER),
            brow_left: brow(&LEFT_BROW, LEFT_EYE_OUTER, LEFT_EYE_INNER),
            mouth_width: p[MOUTH_RIGHT].dist2d(p[MOUTH_LEFT]) / eye_span,
            mouth_lift: along_down(corners, lips) / face_height,
            lift_right: along_down((p[MOUTH_RIGHT].x, p[MOUTH_RIGHT].y), lips) / face_height,
            lift_left: along_down((p[MOUTH_LEFT].x, p[MOUTH_LEFT].y), lips) / face_height,
            mouth_shift: {
                let eyes = mean(p, &[RIGHT_EYE_OUTER, LEFT_EYE_OUTER]);
                ((corners.0 - eyes.0) * across.0 + (corners.1 - eyes.1) * across.1) / eye_span
            },
            gaze_x: 0.0,
            gaze_y: 0.0,
            head_x: mean(p, &[RIGHT_EYE_OUTER, LEFT_EYE_OUTER, CHIN]).0,
            head_size: p[FOREHEAD].sub(p[CHIN]).length().max(1e-3),
        }
    }
}

/// Where the pupils sit in the eyes: (across, down) in eye half-widths, the
/// two eyes averaged, or None when the eyes are too closed or too small in
/// the picture to tell.
///
/// The face mesh has no pupils, so this looks at the picture: inside each
/// eye's opening the iris is the dark part, and where the dark sits is where
/// the eye looks.
fn pupils(frame: &SmallFrame, p: &[Vec3f]) -> Option<(f32, f32)> {
    let mut sum = (0.0f32, 0.0f32);
    for (outer, inner, top, bottom, flip) in [
        // (The right eye's outer corner is on the image's left.)
        (RIGHT_EYE_OUTER, RIGHT_EYE_INNER, RIGHT_EYE_TOP, RIGHT_EYE_BOTTOM, 1.0),
        (LEFT_EYE_OUTER, LEFT_EYE_INNER, LEFT_EYE_TOP, LEFT_EYE_BOTTOM, -1.0),
    ] {
        let (a, b) = (p[outer], p[inner]);
        let half = a.dist2d(b) / 2.0;
        let opening = p[top].dist2d(p[bottom]);
        // Too small to see a pupil in, or mostly shut.
        if half < 4.0 || opening < half * 0.3 {
            return None;
        }
        let center = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        // Along the eye toward the image's right, and down across it.
        let along = ((b.x - a.x) / (2.0 * half) * flip, (b.y - a.y) / (2.0 * half) * flip);
        let across = (-along.1, along.0);
        const COLUMNS: usize = 15;
        const ROWS: usize = 5;
        let mut values = [[0.0f32; COLUMNS]; ROWS];
        let mut brightest = 0.0f32;
        for (r, row) in values.iter_mut().enumerate() {
            for (c, value) in row.iter_mut().enumerate() {
                // (Short of the corners, where lashes and shadow are dark too.)
                let s = (c as f32 / (COLUMNS - 1) as f32 * 2.0 - 1.0) * 0.8;
                let t = (r as f32 / (ROWS - 1) as f32 - 0.5) * 0.7 * opening / half;
                let x = center.0 + (along.0 * s + across.0 * t) * half;
                let y = center.1 + (along.1 * s + across.1 * t) * half;
                let [red, green, blue] = sample(frame, x, y);
                *value = 0.3 * red + 0.6 * green + 0.1 * blue;
                brightest = brightest.max(*value);
            }
        }
        // The dark part's middle, the darkest counting most.
        let (mut weight, mut at_s, mut at_t) = (0.0f32, 0.0f32, 0.0f32);
        for (r, row) in values.iter().enumerate() {
            for (c, value) in row.iter().enumerate() {
                let dark = (brightest - value).max(0.0);
                let w = dark * dark;
                weight += w;
                at_s += w * (c as f32 / (COLUMNS - 1) as f32 * 2.0 - 1.0) * 0.8;
                at_t += w * (r as f32 / (ROWS - 1) as f32 - 0.5) * 0.7 * opening / half;
            }
        }
        // (An evenly lit patch says nothing.)
        if weight < 1.0 || brightest < 20.0 {
            return None;
        }
        sum.0 += at_s / weight;
        sum.1 += at_t / weight;
    }
    Some((sum.0 / 2.0, sum.1 / 2.0))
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
    brow_right: f32,
    brow_left: f32,
    mouth_width: f32,
    mouth_lift: f32,
    lift_right: f32,
    lift_left: f32,
    mouth_shift: f32,
    gaze_x: f32,
    gaze_y: f32,
    /// None until the face has been measured at rest: there's no telling
    /// where in the picture a head rests, or how big.
    head: Option<(f32, f32)>,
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
            // (Typical faces, until this one has been measured at rest.)
            brow_right: 0.11,
            brow_left: 0.11,
            mouth_width: 0.55,
            mouth_lift: 0.0,
            lift_right: 0.0,
            lift_left: 0.0,
            mouth_shift: 0.0,
            gaze_x: 0.0,
            gaze_y: 0.0,
            head: None,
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
    // Brows go up by about a quarter of their resting height above the eye,
    // and down by less.
    let brow = |height: f32, rest: f32| {
        let change = height / rest.max(0.02) - 1.0;
        if change > 0.0 { (change / 0.25).min(1.0) } else { (change / 0.15).max(-1.0) }
    };
    let wide = m.mouth_width / n.mouth_width.max(0.1) - 1.0;
    // The finer face. (In the mirror, the person's right is the avatar's
    // left.)
    let mut more = crate::face_more::More::default();
    {
        use crate::face_more::{FROWN_LEFT, FROWN_RIGHT, MOUTH_LEFT, MOUTH_RIGHT, WIDE_LEFT, WIDE_RIGHT};
        let (right, left) = (m.lift_right - n.lift_right, m.lift_left - n.lift_left);
        // A corner drawn down, past what a still face wobbles by.
        let frown = |lift: f32| ((-lift - 0.006) / 0.02).clamp(0.0, 1.0);
        more.fine[FROWN_LEFT] = frown(right);
        more.fine[FROWN_RIGHT] = frown(left);
        // One corner lifted more than the other: a crooked smile.
        let skew = (right - left) / 0.025 / 2.0;
        more.smile_skew = (skew - skew.clamp(-0.15, 0.15)).clamp(-1.0, 1.0);
        // The mouth pulled to a side. (A turned head moves it in the
        // picture too: less is made of it the further the head is turned.)
        let turned = (1.0 - wrap_angle(m.yaw - n.yaw).abs() / 0.4).clamp(0.0, 1.0);
        let shift = m.mouth_shift - n.mouth_shift;
        more.fine[MOUTH_LEFT] = ((-shift - 0.02) / 0.06).clamp(0.0, 1.0) * turned;
        more.fine[MOUTH_RIGHT] = ((shift - 0.02) / 0.06).clamp(0.0, 1.0) * turned;
        // Eyes opened wider than they rest.
        let wide_eye = |eye: f32, open: f32| ((eye / open.max(0.05) - 1.12) / 0.25).clamp(0.0, 1.0);
        more.fine[WIDE_LEFT] = wide_eye(m.eye_right, n.eye_right);
        more.fine[WIDE_RIGHT] = wide_eye(m.eye_left, n.eye_left);
    }
    FacePose {
        // Mirror: the person's turn toward the image's right becomes a turn
        // toward the viewer's left, a negative rotation about +Y.
        yaw: (-wrap_angle(m.yaw - n.yaw)).clamp(-MAX_YAW, MAX_YAW),
        pitch: wrap_angle(m.pitch - n.pitch).clamp(-MAX_PITCH, MAX_PITCH),
        roll: wrap_angle(m.roll - n.roll).clamp(-MAX_ROLL, MAX_ROLL),
        // Fully open when the lip gap is 10% of the face height above neutral.
        mouth_open: ((m.mouth - n.mouth - 0.005) / 0.10).clamp(0.0, 1.0),
        // In the mirror, the person's right eye is the avatar's left eye.
        blink_left: blink(m.eye_right, n.eye_right),
        blink_right: blink(m.eye_left, n.eye_left),
        brow_left: brow(m.brow_right, n.brow_right),
        brow_right: brow(m.brow_left, n.brow_left),
        // A smile stretches the mouth and lifts its corners.
        smile: (0.7 * (wide / 0.20).max(0.0) + 0.5 * ((m.mouth_lift - n.mouth_lift) / 0.025).max(0.0)).clamp(0.0, 1.0),
        mouth_wide: if wide > 0.0 { (wide / 0.20).min(1.0) } else { (wide / 0.15).max(-1.0) },
        // Mirrored like the head's turn. The pupils move about a third of
        // the eye's half-width either way, less up and down.
        gaze_x: (-(m.gaze_x - n.gaze_x) / 0.35).clamp(-1.0, 1.0),
        gaze_y: ((m.gaze_y - n.gaze_y) / 0.2).clamp(-1.0, 1.0),
        // (Toward the image's left is the avatar's left, in the mirror.)
        body_shift: n.head.map_or(0.0, |(x, size)| (-(m.head_x - x) / size.max(1.0)).clamp(-2.0, 2.0)),
        body_near: n.head.map_or(0.0, |(_, size)| (m.head_size / size.max(1.0) - 1.0).clamp(-0.6, 0.6)),
        more,
    }
}

fn mean(points: &[Vec3f], indices: &[usize]) -> (f32, f32) {
    let n = indices.len() as f32;
    let (x, y) = indices
        .iter()
        .fold((0.0, 0.0), |(x, y), &i| (x + points[i].x, y + points[i].y));
    (x / n, y / n)
}

/// Eye and mouth regions from the landmarks, scaled by `scale` (to go from the
/// tracker's frame to the camera frame). Regions are tilted with the face and
/// keep the cutout aspect ratio, so the cutout textures don't stretch.
fn face_regions(p: &[Vec3f], scale: f32) -> FaceRegions {
    let angle = (p[LEFT_EYE_OUTER].y - p[RIGHT_EYE_OUTER].y)
        .atan2(p[LEFT_EYE_OUTER].x - p[RIGHT_EYE_OUTER].x);
    let region = |(cx, cy): (f32, f32), width: f32| Region {
        cx: cx * scale,
        cy: cy * scale,
        width: width * scale,
        height: width * scale / CUTOUT_ASPECT,
        angle,
    };
    let eye = |outer: usize, inner: usize, top: usize, bottom: usize| {
        let width = p[outer].dist2d(p[inner]) * 1.7;
        region(mean(p, &[outer, inner, top, bottom]), width)
    };
    // The mouth region grows when the mouth opens, so the opening fits.
    let mouth_width = p[MOUTH_RIGHT].dist2d(p[MOUTH_LEFT]) * 1.45;
    let mouth_height = p[LIP_TOP].dist2d(p[LIP_BOTTOM]) * 1.3;
    let mouth = region(
        mean(p, &[MOUTH_RIGHT, MOUTH_LEFT, LIP_TOP, LIP_BOTTOM]),
        mouth_width.max(mouth_height * CUTOUT_ASPECT),
    );
    FaceRegions {
        eye_right: eye(
            RIGHT_EYE_OUTER,
            RIGHT_EYE_INNER,
            RIGHT_EYE_TOP,
            RIGHT_EYE_BOTTOM,
        ),
        eye_left: eye(
            LEFT_EYE_OUTER,
            LEFT_EYE_INNER,
            LEFT_EYE_TOP,
            LEFT_EYE_BOTTOM,
        ),
        mouth,
    }
}

/// One Euro filter: smooth when still, responsive when moving.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OneEuro {
    min_cutoff: f32,
    beta: f32,
    value: Option<f32>,
    derivative: f32,
}

impl OneEuro {
    pub(crate) const fn new(min_cutoff: f32, beta: f32) -> Self {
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

    pub(crate) fn filter(&mut self, x: f32, dt: f32) -> f32 {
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

    pub(crate) fn reset(&mut self) {
        self.value = None;
        self.derivative = 0.0;
    }
}

struct PoseFilter {
    channels: [OneEuro; 21],
    last: Option<Instant>,
}

impl PoseFilter {
    fn new() -> Self {
        let angle = OneEuro::new(1.0, 0.8);
        // The mouth and eyes move fast while talking and blinking.
        let face = OneEuro::new(4.0, 2.0);
        // Brows, smile and gaze are steadier things, and noisier to measure.
        let slow = OneEuro::new(1.5, 1.0);
        // The body is heavy: it follows without the head's quickness.
        let body = OneEuro::new(0.8, 0.4);
        Self {
            channels: [angle, angle, angle, face, face, face, slow, slow, slow, slow, slow, slow, body, body, slow, slow, slow, slow, slow, slow, slow],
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
            pose.brow_left,
            pose.brow_right,
            pose.smile,
            pose.mouth_wide,
            pose.gaze_x,
            pose.gaze_y,
            pose.body_shift,
            pose.body_near,
            // (What the camera works out of the finer face: the first six,
            // and the smile's lean.)
            pose.more.smile_skew,
            pose.more.fine[0],
            pose.more.fine[1],
            pose.more.fine[2],
            pose.more.fine[3],
            pose.more.fine[4],
            pose.more.fine[5],
        ];
        let mut out = [0.0f32; 21];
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
            brow_left: out[6].clamp(-1.0, 1.0),
            brow_right: out[7].clamp(-1.0, 1.0),
            smile: out[8].clamp(0.0, 1.0),
            mouth_wide: out[9].clamp(-1.0, 1.0),
            gaze_x: out[10].clamp(-1.0, 1.0),
            gaze_y: out[11].clamp(-1.0, 1.0),
            body_shift: out[12],
            body_near: out[13],
            more: {
                let mut more = pose.more;
                more.smile_skew = out[14].clamp(-1.0, 1.0);
                for (slot, value) in more.fine.iter_mut().zip(&out[15..21]) {
                    *slot = value.clamp(0.0, 1.0);
                }
                more
            },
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
    /// Steadies the cutout boxes (see `stabilize`).
    stabilizer: crate::stabilize::Stabilizer,
    /// The cutout boxes are wanted.
    cutouts: bool,
    /// Where the eyes look is wanted.
    gaze: bool,
    last_frame: Option<Instant>,
    /// Where the pupils were last seen (kept through blinks).
    last_pupils: Option<(f32, f32)>,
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
            stabilizer: crate::stabilize::Stabilizer::new(),
            cutouts: true,
            gaze: true,
            last_frame: None,
            last_pupils: None,
        })
    }

    /// Switches the cutout boxes on or off. Off, they aren't worked out at
    /// all; the steadying starts fresh when they come back.
    pub(crate) fn set_cutouts(&mut self, on: bool) {
        if self.cutouts != on {
            self.cutouts = on;
            self.stabilizer.reset();
        }
    }

    fn reset(&mut self) {
        self.roi = None;
        self.filter.reset();
        self.stabilizer.reset();
    }

    fn start_calibration(&mut self) {
        self.calibration = Some(Calibration {
            sum: Measure::default(),
            count: 0,
        });
    }

    /// Where the face is in the tracker's frame (cheek to cheek), while tracked.
    fn face_box(&self) -> Option<crate::hands::FaceBox> {
        const RIGHT_CHEEK: usize = 234;
        const LEFT_CHEEK: usize = 454;
        let (a, b) = (self.landmarks.get(RIGHT_CHEEK)?, self.landmarks.get(LEFT_CHEEK)?);
        Some(crate::hands::FaceBox {
            cx: (a.x + b.x) / 2.0,
            cy: (a.y + b.y) / 2.0,
            width: a.dist2d(*b).max(1.0),
        })
    }

    fn process(&mut self, frame: &SmallFrame) -> TractResult<TrackState> {
        let roi = match self.roi {
            Some(roi) => roi,
            None => match self.detect(frame)? {
                Some(roi) => roi,
                None => {
                    self.filter.reset();
                    self.stabilizer.reset();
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
                self.stabilizer.reset();
                return Ok(TrackState::default());
            }
        }

        let p = &self.landmarks;
        self.roi = Some(Roi::around(p, p[RIGHT_EYE_OUTER], p[LEFT_EYE_OUTER]));

        let mut measure = Measure::from_landmarks(&self.landmarks);
        // Through a blink the eyes keep looking where they did. (Not looked
        // for at all when nothing will show it.)
        if !self.gaze {
            self.last_pupils = None;
        } else if let Some(seen) = pupils(frame, &self.landmarks) {
            self.last_pupils = Some(seen);
        }
        (measure.gaze_x, measure.gaze_y) = self.last_pupils.unwrap_or((self.neutral.gaze_x, self.neutral.gaze_y));
        self.calibrate(&measure);
        let pose = to_pose(&measure, &self.neutral);
        let dt = self.last_frame.map_or(1.0 / 30.0, |last| {
            frame
                .captured
                .saturating_duration_since(last)
                .as_secs_f32()
                .clamp(1e-3, 0.5)
        });
        self.last_frame = Some(frame.captured);
        // Only for the face cutouts: where the eyes and mouth are in the
        // picture, steadied against it.
        let regions = self.cutouts.then(|| {
            // The tracker works on a half-size frame; regions are for the full one.
            let regions = face_regions(&self.landmarks, 2.0);
            let picture = crate::stabilize::Picture {
                rgb: &frame.rgb,
                width: frame.width,
                height: frame.height,
                scale: 0.5,
            };
            self.stabilizer.apply(regions, &picture, dt)
        });
        Ok(TrackState {
            pose: self.filter.apply(pose, frame.captured),
            tracking: true,
            regions,
            frame: frame.seq,
            hands: [None; 2],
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
        cal.sum.brow_right += m.brow_right;
        cal.sum.brow_left += m.brow_left;
        cal.sum.mouth_width += m.mouth_width;
        cal.sum.mouth_lift += m.mouth_lift;
        cal.sum.lift_right += m.lift_right;
        cal.sum.lift_left += m.lift_left;
        cal.sum.mouth_shift += m.mouth_shift;
        cal.sum.gaze_x += m.gaze_x;
        cal.sum.gaze_y += m.gaze_y;
        cal.sum.head_x += m.head_x;
        cal.sum.head_size += m.head_size;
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
            brow_right: (cal.sum.brow_right / n).max(0.02),
            brow_left: (cal.sum.brow_left / n).max(0.02),
            mouth_width: (cal.sum.mouth_width / n).max(0.1),
            mouth_lift: cal.sum.mouth_lift / n,
            lift_right: cal.sum.lift_right / n,
            lift_left: cal.sum.lift_left / n,
            mouth_shift: cal.sum.mouth_shift / n,
            gaze_x: cal.sum.gaze_x / n,
            gaze_y: cal.sum.gaze_y / n,
            head: Some((cal.sum.head_x / n, cal.sum.head_size / n)),
        };
        self.calibration = None;
        crate::log_line!("[tracking] calibrated (press C in the window to recalibrate)");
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
        crop(frame, &Roi::square(x0, y0, side), DET_SIZE, &mut self.det_input);
        // (This model wants -1 to 1.)
        for value in &mut self.det_input {
            *value = *value * 2.0 - 1.0;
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
        crop(frame, roi, LM_SIZE, &mut self.lm_input);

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

    #[test]
    fn frames_are_taken_at_half_size_and_no_faster_than_asked() {
        let tracker = TrackerShared::default();
        // (Not running yet: nothing is wanted.)
        assert!(!tracker.wants_frame());
        tracker.0.running.store(true, Ordering::Relaxed);
        tracker.set_max_fps(1);
        assert!(tracker.wants_frame());
        tracker.offer_frame(8, 4, 7, |rgb| {
            assert_eq!(rgb.len(), 4 * 2 * 3);
            rgb.fill(9);
            true
        });
        let frame = tracker.wait_for_frame();
        assert_eq!((frame.width, frame.height, frame.seq), (4, 2, 7));
        assert!(frame.rgb.iter().all(|b| *b == 9));
        // One a second: not again yet.
        assert!(!tracker.wants_frame());
        tracker.set_max_fps(0);
        assert!(tracker.wants_frame());
        tracker.set_enabled(false);
        assert!(!tracker.wants_frame());
    }

    fn measure_with(yaw: f32, pitch: f32, roll: f32) -> Measure {
        Measure {
            yaw,
            pitch,
            roll,
            mouth: 0.0,
            eye_right: 0.3,
            eye_left: 0.3,
            brow_right: 0.11,
            brow_left: 0.11,
            mouth_width: 0.55,
            ..Default::default()
        }
    }

    #[test]
    fn the_finer_face_comes_from_the_change_since_rest() {
        use crate::face_more::{FROWN_LEFT, FROWN_RIGHT, MOUTH_LEFT, MOUTH_RIGHT, WIDE_LEFT, WIDE_RIGHT};
        let rest = Neutral::default();
        let still = to_pose(&measure_with(0.0, 0.0, 0.0), &rest);
        assert_eq!(still.more, crate::face_more::More::default());
        // Both corners drawn down: a frown on both sides, no smile.
        let mut m = measure_with(0.0, 0.0, 0.0);
        (m.lift_right, m.lift_left, m.mouth_lift) = (-0.026, -0.026, -0.026);
        let pose = to_pose(&m, &rest);
        assert!(pose.more.fine[FROWN_LEFT] > 0.99 && pose.more.fine[FROWN_RIGHT] > 0.99 && pose.smile == 0.0, "{pose:?}");
        // The person's right corner lifted alone: the avatar's left smiles more.
        let mut m = measure_with(0.0, 0.0, 0.0);
        (m.lift_right, m.mouth_lift) = (0.02, 0.01);
        let pose = to_pose(&m, &rest);
        assert!(pose.more.smile_skew > 0.2 && pose.more.fine[FROWN_LEFT] == 0.0 && pose.more.fine[FROWN_RIGHT] == 0.0, "{pose:?}");
        // (A hair's difference between the corners is nothing.)
        let mut m = measure_with(0.0, 0.0, 0.0);
        m.lift_right = 0.003;
        assert_eq!(to_pose(&m, &rest).more.smile_skew, 0.0);
        // The mouth toward the image's left is toward the avatar's left;
        // with the head turned well away, nothing is made of it.
        let mut m = measure_with(0.0, 0.0, 0.0);
        m.mouth_shift = -0.08;
        let pose = to_pose(&m, &rest);
        assert!(pose.more.fine[MOUTH_LEFT] > 0.99 && pose.more.fine[MOUTH_RIGHT] == 0.0, "{pose:?}");
        m.yaw = 0.5;
        assert_eq!(to_pose(&m, &rest).more.fine[MOUTH_LEFT], 0.0);
        // The person's right eye opened well past its rest: the avatar's left.
        let mut m = measure_with(0.0, 0.0, 0.0);
        m.eye_right = 0.3 * 1.4;
        let pose = to_pose(&m, &rest);
        assert!(pose.more.fine[WIDE_LEFT] > 0.99 && pose.more.fine[WIDE_RIGHT] == 0.0 && pose.blink_left == 0.0, "{pose:?}");
        // The filter carries them through.
        let mut filter = PoseFilter::new();
        let at = Instant::now();
        let mut out = pose;
        for k in 0..60 {
            out = filter.apply(pose, at + std::time::Duration::from_millis(33 * k));
        }
        assert!((out.more.fine[WIDE_LEFT] - pose.more.fine[WIDE_LEFT]).abs() < 0.05, "{out:?}");
    }

    #[test]
    fn brows_smile_and_gaze_come_from_the_change_since_rest() {
        let rest = Neutral::default();
        let still = to_pose(&measure_with(0.0, 0.0, 0.0), &rest);
        assert_eq!((still.brow_left, still.brow_right, still.smile, still.mouth_wide), (0.0, 0.0, 0.0, 0.0));
        assert_eq!((still.gaze_x, still.gaze_y), (0.0, 0.0));
        // The person's right brow up a quarter: the avatar's left, fully.
        let mut m = measure_with(0.0, 0.0, 0.0);
        m.brow_right = 0.11 * 1.25;
        m.brow_left = 0.11 * 0.925;
        let pose = to_pose(&m, &rest);
        assert!((pose.brow_left - 1.0).abs() < 1e-4 && (pose.brow_right + 0.5).abs() < 1e-3, "{pose:?}");
        // A wide mouth with lifted corners is a smile; a pursed one isn't.
        let mut m = measure_with(0.0, 0.0, 0.0);
        m.mouth_width = 0.55 * 1.2;
        m.mouth_lift = 0.02;
        let pose = to_pose(&m, &rest);
        assert!(pose.smile > 0.99 && (pose.mouth_wide - 1.0).abs() < 1e-4, "{pose:?}");
        m.mouth_width = 0.55 * 0.85;
        m.mouth_lift = 0.0;
        let pose = to_pose(&m, &rest);
        assert!(pose.smile == 0.0 && (pose.mouth_wide + 1.0).abs() < 1e-4, "{pose:?}");
        // The head a quarter of its size toward the image's left, and a
        // tenth bigger: the body shifts to the avatar's left and comes
        // nearer. Before the face was measured at rest, neither is known.
        let mut m = measure_with(0.0, 0.0, 0.0);
        (m.head_x, m.head_size) = (275.0, 110.0);
        let pose = to_pose(&m, &rest);
        assert_eq!((pose.body_shift, pose.body_near), (0.0, 0.0));
        let measured = Neutral { head: Some((300.0, 100.0)), ..rest };
        let pose = to_pose(&m, &measured);
        assert!((pose.body_shift - 0.25).abs() < 1e-4 && (pose.body_near - 0.1).abs() < 1e-4, "{pose:?}");
        // Pupils toward the image's right: mirrored, like the head's turn.
        let mut m = measure_with(0.0, 0.0, 0.0);
        m.gaze_x = 0.175;
        m.gaze_y = 0.1;
        let pose = to_pose(&m, &rest);
        assert!((pose.gaze_x + 0.5).abs() < 1e-4 && (pose.gaze_y - 0.5).abs() < 1e-4, "{pose:?}");
    }

    /// A drawn pair of eyes: light patches with a dark disc each.
    fn eyes_picture(pupil_shift: (f32, f32)) -> (SmallFrame, Vec<Vec3f>) {
        let (width, height) = (160usize, 80usize);
        let mut rgb = vec![150u8; width * height * 3];
        let mut p = vec![Vec3f::new(0.0, 0.0, 0.0); LANDMARKS];
        for (outer, inner, top, bottom, cx) in [
            (RIGHT_EYE_OUTER, RIGHT_EYE_INNER, RIGHT_EYE_TOP, RIGHT_EYE_BOTTOM, 45.0f32),
            (LEFT_EYE_OUTER, LEFT_EYE_INNER, LEFT_EYE_TOP, LEFT_EYE_BOTTOM, 115.0),
        ] {
            let (cy, half, open) = (40.0f32, 15.0f32, 7.0f32);
            let right_eye = outer == RIGHT_EYE_OUTER;
            p[outer] = Vec3f::new(if right_eye { cx - half } else { cx + half }, cy, 0.0);
            p[inner] = Vec3f::new(if right_eye { cx + half } else { cx - half }, cy, 0.0);
            p[top] = Vec3f::new(cx, cy - open, 0.0);
            p[bottom] = Vec3f::new(cx, cy + open, 0.0);
            for y in 0..height {
                for x in 0..width {
                    let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                    let i = (y * width + x) * 3;
                    // The white of the eye, then the iris on it.
                    if (dx / half).powi(2) + (dy / open).powi(2) < 1.0 {
                        rgb[i..i + 3].fill(230);
                    }
                    if (dx - pupil_shift.0 * half).hypot(dy - pupil_shift.1 * half) < 5.0 {
                        rgb[i..i + 3].fill(30);
                    }
                }
            }
        }
        (SmallFrame::for_test(width, height, rgb), p)
    }

    #[test]
    fn finds_where_the_pupils_sit() {
        let (frame, p) = eyes_picture((0.0, 0.0));
        let (x, y) = pupils(&frame, &p).expect("eyes are open");
        assert!(x.abs() < 0.03 && y.abs() < 0.03, "{x} {y}");
        // Toward the image's right, and down.
        let (frame, p) = eyes_picture((0.3, 0.0));
        let (x, y) = pupils(&frame, &p).expect("eyes are open");
        assert!((x - 0.3).abs() < 0.06 && y.abs() < 0.03, "{x} {y}");
        let (frame, p) = eyes_picture((-0.2, 0.1));
        let (x, y) = pupils(&frame, &p).expect("eyes are open");
        assert!((x + 0.2).abs() < 0.06 && y > 0.04, "{x} {y}");
        // Shut eyes say nothing.
        let (frame, mut p) = eyes_picture((0.0, 0.0));
        p[RIGHT_EYE_TOP].y = p[RIGHT_EYE_BOTTOM].y - 1.0;
        assert_eq!(pupils(&frame, &p), None);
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
        half_from_rgba(&rgba, 2, &mut out);
        assert_eq!(out, [50, 100, 10]);
    }

    #[test]
    fn one_euro_starts_at_first_value() {
        let mut f = OneEuro::new(1.0, 0.5);
        assert!((f.filter(2.0, 0.033) - 2.0).abs() < 1e-6);
        let next = f.filter(4.0, 0.033);
        assert!(next > 2.0 && next < 4.0);
    }

    /// Replays a recorded clip through the tracker and writes, per frame,
    /// the cutout boxes and pose as CSV (for measuring shake):
    /// `SNAPERA_CLIP="frames.rgb24 W H FPS out.csv" cargo test replays_a_clip -- --ignored`.
    /// Frames are raw RGB at the tracker's size (half the camera's).
    #[test]
    #[ignore = "needs a recorded clip"]
    fn replays_a_clip() {
        use std::io::{BufWriter, Read, Write};
        let spec = std::env::var("SNAPERA_CLIP").expect("set SNAPERA_CLIP");
        let parts: Vec<&str> = spec.split_whitespace().collect();
        let (path, width, height, fps, out) = (
            parts[0],
            parts[1].parse::<usize>().unwrap(),
            parts[2].parse::<usize>().unwrap(),
            parts[3].parse::<f64>().unwrap(),
            parts[4],
        );
        let mut input = std::io::BufReader::new(std::fs::File::open(path).expect("clip"));
        let mut csv = BufWriter::new(std::fs::File::create(out).expect("out"));
        writeln!(csv, "frame,tracking,er_cx,er_cy,er_w,er_a,el_cx,el_cy,el_w,el_a,m_cx,m_cy,m_w,m_h,m_a,yaw,pitch,roll,mouth,blink_l,blink_r").unwrap();
        let mut tracker = FaceTracker::new().expect("models load");
        let start = Instant::now();
        let mut buf = vec![0u8; width * height * 3];
        let mut i = 0usize;
        while input.read_exact(&mut buf).is_ok() {
            let frame = SmallFrame {
                width,
                height,
                rgb: buf.clone(),
                captured: start + Duration::from_secs_f64(i as f64 / fps),
                seq: i as u64,
            };
            let st = tracker.process(&frame).expect("process");
            let r = st.regions.unwrap_or_default();
            let p = st.pose;
            writeln!(
                csv,
                "{i},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                u8::from(st.tracking),
                r.eye_right.cx,
                r.eye_right.cy,
                r.eye_right.width,
                r.eye_right.angle,
                r.eye_left.cx,
                r.eye_left.cy,
                r.eye_left.width,
                r.eye_left.angle,
                r.mouth.cx,
                r.mouth.cy,
                r.mouth.width,
                r.mouth.height,
                r.mouth.angle,
                p.yaw,
                p.pitch,
                p.roll,
                p.mouth_open,
                p.blink_left,
                p.blink_right
            )
            .unwrap();
            i += 1;
        }
        eprintln!("replayed {i} frames");
    }

    #[test]
    fn the_quick_crop_gives_the_same_picture() {
        let (width, height) = (97usize, 61usize);
        let rgb: Vec<u8> = (0..width * height * 3).map(|i| (i * 7919 % 251) as u8).collect();
        let frame = SmallFrame::for_test(width, height, rgb);
        // Inside the frame, turned, and hanging over its edges.
        for roi in [
            Roi { cx: 48.0, cy: 30.0, size: 40.0, angle: 0.0 },
            Roi { cx: 50.3, cy: 28.7, size: 33.3, angle: 0.4 },
            Roi { cx: 10.0, cy: 55.0, size: 80.0, angle: -1.1 },
        ] {
            let size = 24;
            let mut quick = vec![0.0f32; size * size * 3];
            crop(&frame, &roi, size, &mut quick);
            for y in 0..size {
                for x in 0..size {
                    let (fx, fy) = roi.point((x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
                    let slow = sample(&frame, fx, fy);
                    for c in 0..3 {
                        let got = quick[(y * size + x) * 3 + c];
                        assert!((got - slow[c] / 255.0).abs() < 2e-4, "{roi:?} at {x},{y}: {got} vs {}", slow[c] / 255.0);
                    }
                }
            }
        }
    }

    /// Where a tracked frame's time goes (any picture does: the models take
    /// as long whatever they look at): `cargo test times_the_parts -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn times_the_parts() {
        let (width, height) = (640usize, 360usize);
        let rgb: Vec<u8> = (0..width * height * 3).map(|i| (i * 7919 % 251) as u8).collect();
        let frame = SmallFrame::for_test(width, height, rgb);
        let mut tracker = FaceTracker::new().expect("models load");
        let roi = Roi { cx: 320.0, cy: 180.0, size: 200.0, angle: 0.1 };
        let time = |what: &str, runs: u32, mut run: Box<dyn FnMut() + '_>| {
            run();
            let start = Instant::now();
            for _ in 0..runs {
                run();
            }
            println!("{what}: {:.2} ms", start.elapsed().as_secs_f32() * 1000.0 / runs as f32);
        };
        time("crop + face mesh", 30, Box::new(|| drop(tracker.landmarks(&frame, &roi))));
        let mut input = vec![0.0f32; LM_SIZE * LM_SIZE * 3];
        for threads in [2usize, 4] {
            let pool = Executor::multithread_with_name(threads, "test-face");
            time(
                &format!("crop + face mesh, {threads} threads"),
                30,
                Box::new(|| {
                    multithread_tract_scope(pool.clone(), || drop(tracker.landmarks(&frame, &roi)))
                }),
            );
        }
        time("crop alone", 30, Box::new(|| crop(&frame, &roi, LM_SIZE, &mut input)));
        time("crop, pixel by pixel", 30, Box::new(|| {
            for y in 0..LM_SIZE {
                for x in 0..LM_SIZE {
                    let (fx, fy) = roi.point((x as f32 + 0.5) / LM_SIZE as f32, (y as f32 + 0.5) / LM_SIZE as f32);
                    let rgb = sample(&frame, fx, fy);
                    let i = (y * LM_SIZE + x) * 3;
                    input[i..i + 3].copy_from_slice(&rgb);
                }
            }
        }));
        time("face detector", 10, Box::new(|| drop(tracker.detect(&frame))));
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
            seq: 0,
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
        println!("regions {:?}", face_regions(p, 1.0));
        println!("pose after calibration {:?}", state.pose);
    }
}
