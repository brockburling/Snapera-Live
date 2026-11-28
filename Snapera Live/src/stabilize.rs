//! Phone-style stabilization for the face cutouts.
//!
//! The face landmarks wobble by a pixel or two from frame to frame. That's
//! fine for posing the avatar, but a cutout magnifies a small patch of the
//! camera picture, so the same wobble makes the eye or mouth shake inside it.
//!
//! Like a phone's digital stabilization, each cutout is locked to the picture
//! itself: every frame, its patch is lined up with the previous frame's
//! (phase correlation, accurate to a fraction of a pixel) and the cutout
//! moves by exactly that much. The landmarks only pull it gently back, so it
//! can't drift off the eye, and take over at once after a big jump.
//!
//! Cost: three small patch comparisons per tracked frame, well under a
//! millisecond, on the tracking thread.

use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::tracking::{FaceRegions, OneEuro, Region};

/// Patch size, in samples (the cutout's 1.6 : 1 shape).
const PW: usize = 96;
const PH: usize = 60;
/// How strongly the landmarks pull each frame (at 60 fps, about a quarter
/// of a second to settle).
const PULL: f32 = 0.04;
/// Further than this from the landmarks (in box widths), it snaps back.
const SNAP: f32 = 0.35;
/// A frame-to-frame move bigger than this (in box widths) isn't trusted.
const MAX_STEP: f32 = 0.3;
/// Detail kept when lining patches up (cycles per sample; 0.5 is the finest).
const LOWPASS: f32 = 0.12;
/// A match weaker than this (share of a perfect one) isn't trusted.
const MIN_MATCH: f32 = 0.15;

/// A camera frame as the tracker sees it.
pub(crate) struct Picture<'a> {
    pub rgb: &'a [u8],
    pub width: usize,
    pub height: usize,
    /// Frame pixels per region pixel (regions are in full camera pixels).
    pub scale: f32,
}

struct Lock {
    cx: f32,
    cy: f32,
    /// The previous frame's patch spectrum (windowed, normalized later).
    prev: Option<Vec<Complex32>>,
    size: OneEuro,
    angle: OneEuro,
}

impl Lock {
    fn new() -> Self {
        Self {
            cx: 0.0,
            cy: 0.0,
            prev: None,
            size: OneEuro::new(0.5, 0.5),
            angle: OneEuro::new(1.0, 0.8),
        }
    }

    fn reset(&mut self) {
        self.prev = None;
        self.size.reset();
        self.angle.reset();
    }
}

pub(crate) struct Stabilizer {
    locks: [Lock; 3],
    /// The face's size (distance between the eyes), slowly smoothed.
    unit: Option<f32>,
    row: Arc<dyn Fft<f32>>,
    col: Arc<dyn Fft<f32>>,
    row_inv: Arc<dyn Fft<f32>>,
    col_inv: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// Weights that fade out the finest detail when lining patches up:
    /// with it, a half-pixel move can make a false match win.
    lowpass: Vec<f32>,
    patch: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    column: Vec<Complex32>,
}

impl Stabilizer {
    pub fn new() -> Self {
        let mut planner = FftPlanner::new();
        let hann = |i: usize, n: usize| {
            0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / n as f32).cos()
        };
        let window = (0..PH)
            .flat_map(|y| (0..PW).map(move |x| hann(x, PW) * hann(y, PH)))
            .collect();
        let freq = |k: usize, n: usize| {
            let f = k as f32 / n as f32;
            if f >= 0.5 { f - 1.0 } else { f }
        };
        let lowpass = (0..PH)
            .flat_map(|y| {
                (0..PW).map(move |x| {
                    let r2 = freq(x, PW).powi(2) + freq(y, PH).powi(2);
                    (-r2 / (2.0 * LOWPASS * LOWPASS)).exp()
                })
            })
            .collect();
        Self {
            locks: [Lock::new(), Lock::new(), Lock::new()],
            lowpass,
            unit: None,
            row: planner.plan_fft_forward(PW),
            col: planner.plan_fft_forward(PH),
            row_inv: planner.plan_fft_inverse(PW),
            col_inv: planner.plan_fft_inverse(PH),
            window,
            patch: vec![0.0; PW * PH],
            spectrum: vec![Complex32::default(); PW * PH],
            scratch: vec![Complex32::default(); PW * PH],
            column: vec![Complex32::default(); PH],
        }
    }

    pub fn reset(&mut self) {
        for lock in &mut self.locks {
            lock.reset();
        }
        self.unit = None;
    }

    /// The landmark boxes, steadied. `dt`: seconds since the last frame.
    pub fn apply(&mut self, raw: FaceRegions, picture: &Picture, dt: f32) -> FaceRegions {
        let eyes = (raw.eye_left.cx - raw.eye_right.cx).hypot(raw.eye_left.cy - raw.eye_right.cy);
        let unit = match self.unit {
            Some(u) => u + 0.05 * (eyes - u),
            None => eyes,
        }
        .max(1.0);
        self.unit = Some(unit);
        let mut out = raw;
        for (i, (target, slot)) in [
            (raw.eye_right, &mut out.eye_right),
            (raw.eye_left, &mut out.eye_left),
            (raw.mouth, &mut out.mouth),
        ]
        .into_iter()
        .enumerate()
        {
            *slot = self.steady(i, target, picture, unit, dt);
        }
        out
    }

    fn steady(
        &mut self,
        i: usize,
        target: Region,
        picture: &Picture,
        unit: f32,
        dt: f32,
    ) -> Region {
        let lock = &mut self.locks[i];
        let width = lock.size.filter(target.width / unit, dt) * unit;
        let angle = lock.angle.filter(target.angle, dt);
        let aspect = target.width / target.height.max(1e-3);
        let mut region = Region {
            cx: lock.cx,
            cy: lock.cy,
            width,
            height: width / aspect,
            angle,
        };
        let far = (target.cx - lock.cx).hypot(target.cy - lock.cy) > SNAP * width;
        if lock.prev.is_none() || far {
            region.cx = target.cx;
            region.cy = target.cy;
        } else {
            // Where the picture moved since last frame, in patch samples.
            self.sample(picture, &region);
            let s = width / PW as f32;
            if let Some((dx, dy)) = self.offset(i)
                && dx.hypot(dy) * s <= MAX_STEP * width
            {
                let (sin, cos) = angle.sin_cos();
                region.cx += (dx * cos - dy * sin) * s;
                region.cy += (dx * sin + dy * cos) * s;
            }
            region.cx += PULL * (target.cx - region.cx);
            region.cy += PULL * (target.cy - region.cy);
        }
        // Remember this frame's patch, where the cutout now is.
        self.sample(picture, &region);
        self.transform();
        let lock = &mut self.locks[i];
        lock.prev = Some(self.spectrum.clone());
        lock.cx = region.cx;
        lock.cy = region.cy;
        region
    }

    /// Fills `patch` with the region's picture (grey, bilinear).
    fn sample(&mut self, picture: &Picture, region: &Region) {
        let (w, h) = (picture.width, picture.height);
        let (sin, cos) = region.angle.sin_cos();
        for y in 0..PH {
            let v = (y as f32 + 0.5) / PH as f32 - 0.5;
            for x in 0..PW {
                let u = (x as f32 + 0.5) / PW as f32 - 0.5;
                let (dx, dy) = (u * region.width, v * region.height);
                let fx = ((region.cx + dx * cos - dy * sin) * picture.scale - 0.5)
                    .clamp(0.0, (w - 2) as f32);
                let fy = ((region.cy + dx * sin + dy * cos) * picture.scale - 0.5)
                    .clamp(0.0, (h - 2) as f32);
                let (x0, y0) = (fx as usize, fy as usize);
                let (ax, ay) = (fx - x0 as f32, fy - y0 as f32);
                let grey = |px: usize, py: usize| {
                    let o = (py * w + px) * 3;
                    let p = &picture.rgb[o..o + 3];
                    (f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])) / 3.0
                };
                let top = grey(x0, y0) * (1.0 - ax) + grey(x0 + 1, y0) * ax;
                let bottom = grey(x0, y0 + 1) * (1.0 - ax) + grey(x0 + 1, y0 + 1) * ax;
                self.patch[y * PW + x] = top * (1.0 - ay) + bottom * ay;
            }
        }
    }

    /// `spectrum` = 2D FFT of the windowed, mean-removed `patch`.
    fn transform(&mut self) {
        let mean = self.patch.iter().sum::<f32>() / self.patch.len() as f32;
        for (k, (p, w)) in self.patch.iter().zip(&self.window).enumerate() {
            self.spectrum[k] = Complex32::new((p - mean) * w, 0.0);
        }
        fft2(
            &mut self.spectrum,
            &*self.row,
            &*self.col,
            &mut self.column,
            &mut self.scratch,
        );
    }

    /// Phase correlation of the current `patch` with the lock's previous one:
    /// how far the picture moved, in samples (sub-sample accurate).
    fn offset(&mut self, i: usize) -> Option<(f32, f32)> {
        self.transform();
        let prev = self.locks[i].prev.as_ref()?;
        let mut total = 0.0;
        for ((c, p), w) in self.spectrum.iter_mut().zip(prev).zip(&self.lowpass) {
            let r = *c * p.conj();
            *c = r / (r.norm() + 1e-9) * *w;
            total += *w;
        }
        fft2(
            &mut self.spectrum,
            &*self.row_inv,
            &*self.col_inv,
            &mut self.column,
            &mut self.scratch,
        );
        let at = |x: usize, y: usize| self.spectrum[(y % PH) * PW + (x % PW)].re;
        let (mut bx, mut by, mut best) = (0, 0, f32::MIN);
        for y in 0..PH {
            for x in 0..PW {
                if at(x, y) > best {
                    (bx, by, best) = (x, y, at(x, y));
                }
            }
        }
        // The peak is bell-shaped (the low-pass makes it so), so a bell
        // curve through it and its two neighbours finds the exact centre.
        let parabola = |a: f32, b: f32, c: f32| {
            if a > 0.0 && b > 0.0 && c > 0.0 {
                let (la, lb, lc) = (a.ln(), b.ln(), c.ln());
                let d = la - 2.0 * lb + lc;
                if d.abs() > 1e-9 {
                    return (0.5 * (la - lc) / d).clamp(-1.0, 1.0);
                }
            }
            let d = a - 2.0 * b + c;
            if d.abs() < 1e-9 {
                0.0
            } else {
                (0.5 * (a - c) / d).clamp(-1.0, 1.0)
            }
        };
        // How good the match is: 1 for identical patches.
        if best < MIN_MATCH * total / (PW * PH) as f32 {
            return None;
        }
        let ox = parabola(at(bx + PW - 1, by), best, at(bx + 1, by));
        let oy = parabola(at(bx, by + PH - 1), best, at(bx, by + 1));
        let mut dx = bx as f32 + ox;
        let mut dy = by as f32 + oy;
        if dx > PW as f32 / 2.0 {
            dx -= PW as f32;
        }
        if dy > PH as f32 / 2.0 {
            dy -= PH as f32;
        }
        Some((dx, dy))
    }
}

/// In-place 2D FFT of a PW × PH row-major grid.
fn fft2(
    data: &mut [Complex32],
    row: &dyn Fft<f32>,
    col: &dyn Fft<f32>,
    column: &mut [Complex32],
    scratch: &mut [Complex32],
) {
    row.process_with_scratch(data, &mut scratch[..row.get_inplace_scratch_len()]);
    for x in 0..PW {
        for y in 0..PH {
            column[y] = data[y * PW + x];
        }
        col.process_with_scratch(column, &mut scratch[..col.get_inplace_scratch_len()]);
        for y in 0..PH {
            data[y * PW + x] = column[y];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A textured, non-repeating test picture (soft blobs, like skin and
    /// eyes), shifted by (sx, sy) pixels.
    pub(super) fn picture_pub(w: usize, h: usize, sx: f32, sy: f32) -> Vec<u8> {
        picture(w, h, sx, sy)
    }

    fn picture(w: usize, h: usize, sx: f32, sy: f32) -> Vec<u8> {
        let mut seed = 12345u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        let blobs: Vec<(f32, f32, f32, f32)> = (0..220)
            .map(|_| {
                (
                    rnd() * w as f32,
                    rnd() * h as f32,
                    6.0 + rnd() * 14.0,
                    rnd() * 2.0 - 1.0,
                )
            })
            .collect();
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f32 - sx, y as f32 - sy);
                let mut v = 128.0;
                for &(bx, by, r, k) in &blobs {
                    let d2 = (fx - bx).powi(2) + (fy - by).powi(2);
                    if d2 < 9.0 * r * r {
                        v += 70.0 * k * (-d2 / (r * r)).exp();
                    }
                }
                let o = (y * w + x) * 3;
                rgb[o..o + 3].fill(v.clamp(0.0, 255.0) as u8);
            }
        }
        rgb
    }

    fn region(cx: f32, cy: f32) -> Region {
        Region {
            cx,
            cy,
            width: 80.0,
            height: 50.0,
            angle: 0.0,
        }
    }

    #[test]
    fn follows_the_picture_and_ignores_landmark_wobble() {
        let (w, h) = (320, 240);
        let mut st = Stabilizer::new();
        let mut last = None;
        for i in 0..40 {
            // The picture drifts right 0.5 px a frame; the landmarks agree on
            // average but wobble by ±3 px.
            let shift = i as f32 * 0.5;
            let rgb = picture(w, h, shift, 0.0);
            let wobble = if i % 2 == 0 { 3.0 } else { -3.0 };
            let raw = FaceRegions {
                eye_right: region(100.0 + shift + wobble, 120.0),
                eye_left: region(220.0 + shift - wobble, 120.0),
                mouth: region(160.0 + shift, 170.0),
            };
            let pic = Picture {
                rgb: &rgb,
                width: w,
                height: h,
                scale: 1.0,
            };
            let out = st.apply(raw, &pic, 1.0 / 60.0);
            if i >= 10 {
                // Settles on the picture once the first frame's 3 px wobble
                // has been pulled out.
                let expected = 100.0 + shift;
                if i >= 35 {
                    assert!(
                        (out.eye_right.cx - expected).abs() < 1.0,
                        "frame {i}: {} vs {expected}",
                        out.eye_right.cx
                    );
                }
                if let Some(prev) = last {
                    // Moves steadily with the picture: no back-and-forth.
                    let step: f32 = out.eye_right.cx - prev;
                    assert!((step - 0.5).abs() < 0.35, "frame {i}: step {step}");
                }
                last = Some(out.eye_right.cx);
            }
        }
    }

    #[test]
    fn snaps_back_after_a_big_jump() {
        let (w, h) = (320, 240);
        let rgb = picture(w, h, 0.0, 0.0);
        let pic = Picture {
            rgb: &rgb,
            width: w,
            height: h,
            scale: 1.0,
        };
        let mut st = Stabilizer::new();
        let at = |x: f32| FaceRegions {
            eye_right: region(x, 120.0),
            eye_left: region(x + 100.0, 120.0),
            mouth: region(x + 50.0, 170.0),
        };
        st.apply(at(100.0), &pic, 1.0 / 60.0);
        let out = st.apply(at(150.0), &pic, 1.0 / 60.0);
        assert_eq!(out.eye_right.cx, 150.0);
    }
}

#[cfg(test)]
mod offset_tests {
    use super::*;

    #[test]
    fn measures_a_known_shift() {
        let mut st = Stabilizer::new();
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        let base: Vec<f32> = (0..PW * PH).map(|_| rnd() * 255.0).collect();
        st.patch.copy_from_slice(&base);
        st.transform();
        st.locks[0].prev = Some(st.spectrum.clone());
        // Content moved 3 samples right and 1 down.
        for y in 0..PH {
            for x in 0..PW {
                st.patch[y * PW + x] = base[((y + PH - 1) % PH) * PW + (x + PW - 3) % PW];
            }
        }
        let (dx, dy) = st.offset(0).expect("a match");
        eprintln!("measured {dx} {dy}");
        assert!(
            (dx - 3.0).abs() < 0.3 && (dy - 1.0).abs() < 0.3,
            "{dx} {dy}"
        );
    }
}

#[cfg(test)]
mod probe_tests {
    use super::*;
    #[test]
    fn measures_sub_pixel_moves_of_the_picture() {
        let (w, h) = (320usize, 240usize);
        let rgb = super::tests::picture_pub(w, h, 0.0, 0.0);
        let pic = Picture {
            rgb: &rgb,
            width: w,
            height: h,
            scale: 1.0,
        };
        let mut st = Stabilizer::new();
        let r = |cx: f32| Region {
            cx: cx - 57.0,
            cy: 120.0,
            width: 80.0,
            height: 50.0,
            angle: 0.0,
        };
        st.sample(&pic, &r(160.0));
        st.transform();
        st.locks[0].prev = Some(st.spectrum.clone());
        for d in [0.0f32, 0.5, 1.0, 2.0, 5.0] {
            let moved = super::tests::picture_pub(w, h, d, 0.0);
            let pic = Picture {
                rgb: &moved,
                width: w,
                height: h,
                scale: 1.0,
            };
            st.sample(&pic, &r(160.0));
            let (dx, dy) = st.offset(0).expect("a match");
            let (dx, dy) = (dx * 80.0 / 96.0, dy * 50.0 / 60.0);
            assert!(
                (dx - d).abs() < 0.1 && dy.abs() < 0.1,
                "moved {d}: measured {dx}, {dy}"
            );
        }
    }
}

#[cfg(test)]
mod cost_tests {
    use super::*;
    #[test]
    #[ignore = "timing"]
    fn cost_per_frame() {
        let (w, h) = (960usize, 540usize);
        let rgb = super::tests::picture_pub(w, h, 0.0, 0.0);
        let pic = Picture {
            rgb: &rgb,
            width: w,
            height: h,
            scale: 0.5,
        };
        let r = |cx: f32, cy: f32| Region {
            cx,
            cy,
            width: 160.0,
            height: 100.0,
            angle: 0.05,
        };
        let raw = FaceRegions {
            eye_right: r(800.0, 500.0),
            eye_left: r(1100.0, 500.0),
            mouth: r(950.0, 750.0),
        };
        let mut st = Stabilizer::new();
        st.apply(raw, &pic, 1.0 / 60.0);
        let t = std::time::Instant::now();
        for _ in 0..200 {
            st.apply(raw, &pic, 1.0 / 60.0);
        }
        eprintln!(
            "stabilizer: {:.3} ms per frame",
            t.elapsed().as_secs_f64() * 1000.0 / 200.0
        );
    }
}
