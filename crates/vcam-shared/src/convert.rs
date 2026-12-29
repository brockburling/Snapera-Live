//! Pixel conversion for the camera: BGRA frames from Snapera, scaled to fit
//! the camera size (black bars if the shapes differ), into NV12 or RGB32.

/// For each output column (or row), the source column (row) it shows,
/// fitting the source inside the output with its aspect ratio kept (nearest
/// pixel). None = outside the picture, a black bar.
fn axis_map(src: u32, dst: u32, scale: f32) -> Vec<Option<usize>> {
    let used = (src as f32 * scale).round();
    let off = (dst as f32 - used) / 2.0;
    (0..dst)
        .map(|i| {
            let f = i as f32 + 0.5 - off;
            (f >= 0.0 && f < used).then(|| ((f / scale) as usize).min(src as usize - 1))
        })
        .collect()
}

/// Column and row maps for fitting a src_w×src_h picture in dst_w×dst_h.
fn fit_maps(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    let (src_w, src_h) = (src_w.max(1), src_h.max(1));
    let scale = (dst_w as f32 / src_w as f32).min(dst_h as f32 / src_h as f32);
    (axis_map(src_w, dst_w, scale), axis_map(src_h, dst_h, scale))
}

/// Bytes an NV12 frame of this size needs.
pub fn nv12_len(w: u32, h: u32) -> usize {
    w as usize * h as usize * 3 / 2
}

/// BGRA (top-down) to RGB32 (BGRX, top-down), scaled to fit.
pub fn to_rgb32(src: &[u8], src_w: u32, src_h: u32, dst: &mut [u8], dst_w: u32, dst_h: u32) {
    let (cols, rows) = fit_maps(src_w, src_h, dst_w, dst_h);
    let w = dst_w as usize;
    let sw = src_w as usize;
    for (y, row) in rows.iter().enumerate() {
        let out = &mut dst[y * w * 4..(y + 1) * w * 4];
        let Some(sy) = row else {
            for px in out.as_chunks_mut::<4>().0 {
                px.copy_from_slice(&[0, 0, 0, 255]);
            }
            continue;
        };
        let line = &src[sy * sw * 4..(sy + 1) * sw * 4];
        for (px, col) in out.as_chunks_mut::<4>().0.iter_mut().zip(&cols) {
            match col {
                Some(sx) => {
                    px[..3].copy_from_slice(&line[sx * 4..sx * 4 + 3]);
                    px[3] = 255;
                }
                None => px.copy_from_slice(&[0, 0, 0, 255]),
            }
        }
    }
}

/// BT.601 limited-range luma from 8-bit RGB.
fn luma_of(r: i32, g: i32, b: i32) -> u8 {
    (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16).clamp(0, 255) as u8
}

/// BT.601 limited-range luma and chroma from 8-bit RGB.
fn yuv(r: i32, g: i32, b: i32) -> (u8, u8, u8) {
    let y = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
    let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
    let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
    (
        y.clamp(0, 255) as u8,
        u.clamp(0, 255) as u8,
        v.clamp(0, 255) as u8,
    )
}

/// BGRA (top-down) to NV12, scaled to fit. `dst_w` and `dst_h` must be even.
pub fn to_nv12(src: &[u8], src_w: u32, src_h: u32, dst: &mut [u8], dst_w: u32, dst_h: u32) {
    let (cols, rows) = fit_maps(src_w, src_h, dst_w, dst_h);
    let (w, h) = (dst_w as usize, dst_h as usize);
    let sw = src_w as usize;
    let (luma, chroma) = dst.split_at_mut(w * h);
    let px = |col: Option<usize>, row: Option<usize>| -> (i32, i32, i32) {
        match (col, row) {
            (Some(sx), Some(sy)) => {
                let i = (sy * sw + sx) * 4;
                (i32::from(src[i + 2]), i32::from(src[i + 1]), i32::from(src[i]))
            }
            _ => (0, 0, 0),
        }
    };
    for y in (0..h).step_by(2) {
        let (r0, r1) = (rows[y], rows[(y + 1).min(h - 1)]);
        for x in (0..w).step_by(2) {
            let (c0, c1) = (cols[x], cols[(x + 1).min(w - 1)]);
            // Luma per pixel; color once per 2×2 block, from the average.
            let (mut sr, mut sg, mut sb) = (0i32, 0i32, 0i32);
            for (dx, dy, col, row) in [(0, 0, c0, r0), (1, 0, c1, r0), (0, 1, c0, r1), (1, 1, c1, r1)] {
                let (r, g, b) = px(col, row);
                luma[(y + dy) * w + x + dx] = luma_of(r, g, b);
                sr += r;
                sg += g;
                sb += b;
            }
            let (_, u, v) = yuv((sr + 2) / 4, (sg + 2) / 4, (sb + 2) / 4);
            let c = (y / 2) * w + x;
            chroma[c] = u;
            chroma[c + 1] = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_and_black_in_nv12() {
        let white = vec![255u8; 2 * 2 * 4];
        let mut out = vec![0u8; nv12_len(2, 2)];
        to_nv12(&white, 2, 2, &mut out, 2, 2);
        assert_eq!(&out[..4], &[235, 235, 235, 235]);
        assert_eq!(&out[4..], &[128, 128]);
        let black: Vec<u8> = [0, 0, 0, 255].repeat(4);
        to_nv12(&black, 2, 2, &mut out, 2, 2);
        assert_eq!(&out[..4], &[16, 16, 16, 16]);
    }

    #[test]
    fn pure_green_is_low_chroma() {
        let green: Vec<u8> = [0, 255, 0, 255].repeat(4);
        let mut out = vec![0u8; nv12_len(2, 2)];
        to_nv12(&green, 2, 2, &mut out, 2, 2);
        assert!(out[0] > 140, "green is bright");
        assert!(out[4] < 64 && out[5] < 64, "U and V low for green");
    }

    #[test]
    fn letterboxes_a_square_into_wide() {
        // 2x2 red source into a 4x2 output: bars of black on both sides.
        let red: Vec<u8> = [0, 0, 255, 255].repeat(4);
        let mut out = vec![0u8; 4 * 2 * 4];
        to_rgb32(&red, 2, 2, &mut out, 4, 2);
        let px = |x: usize| &out[x * 4..x * 4 + 4];
        assert_eq!(px(0), &[0, 0, 0, 255]);
        assert_eq!(px(1), &[0, 0, 255, 255]);
        assert_eq!(px(2), &[0, 0, 255, 255]);
        assert_eq!(px(3), &[0, 0, 0, 255]);
    }

    /// Run with `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing_1080p() {
        let src = vec![128u8; 1920 * 1080 * 4];
        let mut nv12 = vec![0u8; nv12_len(1920, 1080)];
        let mut rgb = vec![0u8; 1920 * 1080 * 4];
        let t = std::time::Instant::now();
        for _ in 0..30 {
            to_nv12(&src, 1920, 1080, &mut nv12, 1920, 1080);
        }
        println!("nv12 1080p: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 30.0);
        let t = std::time::Instant::now();
        for _ in 0..30 {
            to_rgb32(&src, 1280, 720, &mut rgb, 1920, 1080);
        }
        println!("rgb32 720p->1080p: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 30.0);
    }
}
