//! The webcam's picture as cameras send it without squeezing (NV12, YUYV):
//! brightness for every pixel, color for every other one. Made into RGBA for
//! what shows the picture, or straight into the half-size RGB the tracker
//! works on.
//!
//! The camera library can do the first, but it takes 7 ms or so for a full
//! HD picture, a quarter of a processor core at 30 a second. And the second
//! is all that's needed most of the time: a stream shows the avatar, not the
//! webcam. (The colors are the library's to the last digit: the same sums.)
//!
//! Many cameras squeeze their pictures at HD (MJPEG). Those can be opened at
//! half size straight away, in less than half the time of opening them whole.

use nokhwa::utils::FrameFormat;

/// A squeezed picture (MJPEG), `width` by `height`, opened at half its size
/// into `rgb`. False if it's damaged, or not that size after all.
pub fn half_from_mjpeg(data: &[u8], width: usize, height: usize, rgb: &mut [u8]) -> bool {
    let open = || -> std::io::Result<bool> {
        let mut squeezed = mozjpeg::Decompress::new_mem(data)?;
        // (In eighths: left out before the sums are done, not after.)
        squeezed.scale(4);
        let mut picture = squeezed.rgb()?;
        if (picture.width(), picture.height()) != (width / 2, height / 2) || rgb.len() != picture.min_flat_buffer_size() {
            return Ok(false);
        }
        picture.read_scanlines_into::<u8>(rgb)?;
        picture.finish()?;
        Ok(true)
    };
    // (It panics on some damage; a webcam's bad picture is no reason to stop.)
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(open)).is_ok_and(|opened| opened.unwrap_or(false))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// All the brightness, then rows of color pairs, half as many.
    Nv12,
    /// Brightness and color in turns: Y U Y V.
    Yuyv,
}

impl Layout {
    /// How a picture of this format and size is laid out in `len` bytes, if
    /// it's one of these. (Anything else is left to the camera library.)
    pub fn of(format: FrameFormat, len: usize, width: usize, height: usize) -> Option<Self> {
        if width < 2 || height < 2 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return None;
        }
        match format {
            FrameFormat::NV12 if len == width * height * 3 / 2 => Some(Self::Nv12),
            FrameFormat::YUYV if len == width * height * 2 => Some(Self::Yuyv),
            _ => None,
        }
    }
}

/// What a pair of colors adds to red, green and blue (times 256, rounding
/// included).
#[inline(always)]
fn tint(u: u8, v: u8) -> (i32, i32, i32) {
    let (d, e) = (i32::from(u) - 128, i32::from(v) - 128);
    (409 * e + 128, -100 * d - 208 * e + 128, 516 * d + 128)
}

#[inline(always)]
fn byte(sum: i32) -> i32 {
    (sum >> 8).clamp(0, 255)
}

/// A row of RGBA from its brightness (`y`, one for each pixel) and colors
/// (`uv`, a pair for every two pixels).
#[inline(always)]
fn row_rgba(y: &[u8], uv: &[u8], out: &mut [u8]) {
    let (y, uv) = (y.as_chunks::<2>().0, uv.as_chunks::<2>().0);
    for ((to, y), uv) in out.as_chunks_mut::<8>().0.iter_mut().zip(y).zip(uv) {
        let (r, g, b) = tint(uv[0], uv[1]);
        let one = |y: u8| {
            let light = (i32::from(y) - 16) * 298;
            byte(light + r) | byte(light + g) << 8 | byte(light + b) << 16 | (255 << 24)
        };
        let ([a, b, c, d], [e, f, g, h]) = (one(y[0]).to_le_bytes(), one(y[1]).to_le_bytes());
        *to = [a, b, c, d, e, f, g, h];
    }
}

/// The whole picture as RGBA. `out` holds `width * height * 4` bytes.
pub fn to_rgba(layout: Layout, data: &[u8], width: usize, height: usize, out: &mut [u8]) {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        /// The same, for processors that do eight sums at once (all since
        /// about 2015), which makes it three times as quick.
        #[target_feature(enable = "avx2")]
        fn quick(layout: Layout, data: &[u8], width: usize, height: usize, out: &mut [u8]) {
            to_rgba_plain(layout, data, width, height, out);
        }
        // SAFETY: only for processors that can, as just asked.
        return unsafe { quick(layout, data, width, height, out) };
    }
    to_rgba_plain(layout, data, width, height, out);
}

#[inline(always)]
fn to_rgba_plain(layout: Layout, data: &[u8], width: usize, height: usize, out: &mut [u8]) {
    let rows = out.chunks_exact_mut(width * 4).take(height).enumerate();
    match layout {
        Layout::Nv12 => {
            let (light, color) = data.split_at(width * height);
            for (row, line) in rows {
                row_rgba(&light[row * width..][..width], &color[row / 2 * width..][..width], line);
            }
        }
        Layout::Yuyv => {
            // (Taken apart first: brightness in one row, colors in another.)
            let (mut light, mut color) = (vec![0; width], vec![0; width]);
            for (row, line) in rows {
                for ((from, y), uv) in data[row * width * 2..][..width * 2].as_chunks::<2>().0.iter().zip(&mut light).zip(&mut color) {
                    (*y, *uv) = (from[0], from[1]);
                }
                row_rgba(&light, &color, line);
            }
        }
    }
}

/// A row of half-size RGB: `y`, four brightnesses added up for each pixel,
/// and `uv`, a pair of colors for each. `room` is for working in: as long as
/// `y`.
#[inline(always)]
fn row_half(y: &[u16], uv: &[u8], room: &mut [i32], out: &mut [u8]) {
    let uv = uv.as_chunks::<2>().0;
    for ((pixel, y), uv) in room.iter_mut().zip(y).zip(uv) {
        // (Four added up: a quarter of 298 each.)
        let light = (i32::from(*y) - 64) * 298 / 4;
        let (r, g, b) = tint(uv[0], uv[1]);
        *pixel = byte(light + r) | byte(light + g) << 8 | byte(light + b) << 16;
    }
    for (to, pixel) in out.as_chunks_mut::<3>().0.iter_mut().zip(room) {
        let [r, g, b, _] = pixel.to_le_bytes();
        *to = [r, g, b];
    }
}

/// The picture at half its size as RGB: each pixel four of the camera's.
/// `out` holds `width / 2 * (height / 2) * 3` bytes.
pub fn to_half_rgb(layout: Layout, data: &[u8], width: usize, height: usize, out: &mut [u8]) {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        /// The same, for processors that do eight sums at once (all since
        /// about 2015), which makes it three times as quick.
        #[target_feature(enable = "avx2")]
        fn quick(layout: Layout, data: &[u8], width: usize, height: usize, out: &mut [u8]) {
            to_half_rgb_plain(layout, data, width, height, out);
        }
        // SAFETY: only for processors that can, as just asked.
        return unsafe { quick(layout, data, width, height, out) };
    }
    to_half_rgb_plain(layout, data, width, height, out);
}

#[inline(always)]
fn to_half_rgb_plain(layout: Layout, data: &[u8], width: usize, height: usize, out: &mut [u8]) {
    let half = width / 2;
    let mut light = vec![0_u16; half];
    let mut color = vec![0_u8; width];
    let mut room = vec![0_i32; half];
    for (row, line) in out.chunks_exact_mut(half * 3).take(height / 2).enumerate() {
        match layout {
            Layout::Nv12 => {
                let (top, bottom) = data[row * 2 * width..][..width * 2].split_at(width);
                for ((sum, a), b) in light.iter_mut().zip(top.as_chunks::<2>().0).zip(bottom.as_chunks::<2>().0) {
                    *sum = u16::from(a[0]) + u16::from(a[1]) + u16::from(b[0]) + u16::from(b[1]);
                }
                row_half(&light, &data[width * height + row * width..][..width], &mut room, line);
            }
            Layout::Yuyv => {
                let (top, bottom) = data[row * 4 * width..][..width * 4].split_at(width * 2);
                let from = top.as_chunks::<4>().0.iter().zip(bottom.as_chunks::<4>().0);
                for (((a, b), sum), uv) in from.zip(&mut light).zip(color.as_chunks_mut::<2>().0) {
                    *sum = u16::from(a[0]) + u16::from(a[2]) + u16::from(b[0]) + u16::from(b[2]);
                    *uv = [a[1].midpoint(b[1]), a[3].midpoint(b[3])];
                }
                row_half(&light, &color, &mut room, line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture with every kind of pixel in it, the same each time.
    fn noise(len: usize) -> Vec<u8> {
        let mut n = 12345_u32;
        (0..len)
            .map(|_| {
                n = n.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (n >> 16) as u8
            })
            .collect()
    }

    /// The camera library's sums, a pixel at a time.
    fn by_hand(y: u8, u: u8, v: u8) -> [u8; 4] {
        let (c, d, e) = ((i32::from(y) - 16) * 298, i32::from(u) - 128, i32::from(v) - 128);
        let one = |x: i32| (x >> 8).clamp(0, 255) as u8;
        [one(c + 409 * e + 128), one(c - 100 * d - 208 * e + 128), one(c + 516 * d + 128), 255]
    }

    #[test]
    fn full_pictures_have_the_librarys_colors() {
        // (38 across: not a whole number of blocks.)
        let (w, h) = (38, 6);
        let nv12 = noise(w * h * 3 / 2);
        let mut out = vec![0; w * h * 4];
        to_rgba(Layout::Nv12, &nv12, w, h, &mut out);
        for y in 0..h {
            for x in 0..w {
                let c = w * h + y / 2 * w + x / 2 * 2;
                assert_eq!(out[(y * w + x) * 4..][..4], by_hand(nv12[y * w + x], nv12[c], nv12[c + 1]), "NV12 {x},{y}");
            }
        }
        let yuyv = noise(w * h * 2);
        to_rgba(Layout::Yuyv, &yuyv, w, h, &mut out);
        for y in 0..h {
            for x in 0..w {
                let c = y * w * 2 + x / 2 * 4;
                assert_eq!(out[(y * w + x) * 4..][..4], by_hand(yuyv[y * w * 2 + x * 2], yuyv[c + 1], yuyv[c + 3]), "YUYV {x},{y}");
            }
        }
    }

    #[test]
    fn half_pictures_are_the_full_ones_shrunk() {
        let (w, h) = (64, 32);
        // (Soft colors: no pixel is cut off at black or white, which the two
        // ways do at different moments.)
        let soft = |bytes: Vec<u8>| -> Vec<u8> { bytes.into_iter().map(|b| 100 + b / 8).collect() };
        for (layout, data) in [(Layout::Nv12, soft(noise(w * h * 3 / 2))), (Layout::Yuyv, soft(noise(w * h * 2)))] {
            let (mut full, mut half) = (vec![0; w * h * 4], vec![0; w / 2 * (h / 2) * 3]);
            to_rgba(layout, &data, w, h, &mut full);
            to_half_rgb(layout, &data, w, h, &mut half);
            for y in 0..h / 2 {
                for x in 0..w / 2 {
                    for c in 0..3 {
                        let at = |dx: usize, dy: usize| i32::from(full[((y * 2 + dy) * w + x * 2 + dx) * 4 + c]);
                        let mean = (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4;
                        let got = i32::from(half[(y * w / 2 + x) * 3 + c]);
                        assert!((mean - got).abs() <= 2, "{layout:?} {x},{y} {c}: {got}, not {mean}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_processor_gets_the_same_picture() {
        let (w, h) = (70, 10);
        for (layout, data) in [(Layout::Nv12, noise(w * h * 3 / 2)), (Layout::Yuyv, noise(w * h * 2))] {
            let (mut quick, mut plain) = (vec![0; w * h * 4], vec![0; w * h * 4]);
            to_rgba(layout, &data, w, h, &mut quick);
            to_rgba_plain(layout, &data, w, h, &mut plain);
            assert_eq!(quick, plain);
            let (mut quick, mut plain) = (vec![0; w / 2 * (h / 2) * 3], vec![0; w / 2 * (h / 2) * 3]);
            to_half_rgb(layout, &data, w, h, &mut quick);
            to_half_rgb_plain(layout, &data, w, h, &mut plain);
            assert_eq!(quick, plain);
        }
    }

    #[test]
    fn a_squeezed_picture_opens_at_half_size() {
        let (w, h) = (64usize, 48usize);
        let picture = image::RgbImage::from_fn(w as u32, h as u32, |x, y| image::Rgb([(x * 3) as u8, (y * 5) as u8, 120]));
        let mut squeezed = Vec::new();
        picture.write_to(&mut std::io::Cursor::new(&mut squeezed), image::ImageFormat::Jpeg).unwrap();
        let mut half = vec![0u8; w / 2 * (h / 2) * 3];
        assert!(half_from_mjpeg(&squeezed, w, h, &mut half));
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                let want = [(x * 6 + 1) as i32, (y * 10 + 2) as i32, 120];
                for c in 0..3 {
                    let got = i32::from(half[(y * w / 2 + x) * 3 + c]);
                    assert!((got - want[c]).abs() <= 12, "{x},{y} {c}: {got}, not {}", want[c]);
                }
            }
        }
        // Not the size it was said to be, or no picture at all: said so.
        assert!(!half_from_mjpeg(&squeezed, w * 2, h * 2, &mut vec![0; w * h * 3]));
        assert!(!half_from_mjpeg(b"not a picture", w, h, &mut half));
        assert!(!half_from_mjpeg(&[], w, h, &mut half));
        // Cut short: whatever it says, it doesn't stop the program.
        half_from_mjpeg(&squeezed[..squeezed.len() / 2], w, h, &mut half);
    }

    #[test]
    fn only_whole_pictures_are_taken() {
        assert_eq!(Layout::of(FrameFormat::NV12, 1920 * 1080 * 3 / 2, 1920, 1080), Some(Layout::Nv12));
        assert_eq!(Layout::of(FrameFormat::YUYV, 1280 * 720 * 2, 1280, 720), Some(Layout::Yuyv));
        // Rows added at the bottom, an odd size, or squeezed: not these.
        assert_eq!(Layout::of(FrameFormat::NV12, 1920 * 1088 * 3 / 2, 1920, 1080), None);
        assert_eq!(Layout::of(FrameFormat::NV12, 3 * 3 * 3 / 2, 3, 3), None);
        assert_eq!(Layout::of(FrameFormat::MJPEG, 50_000, 1920, 1080), None);
    }
}
