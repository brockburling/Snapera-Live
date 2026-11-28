// Upscaling for the performance modes: the avatar is rendered smaller, then
// brought to the output size here in two steps, after AMD's FidelityFX Super
// Resolution 1.0 (FSR 1, MIT license):
//   mode 0, EASU: edge-adaptive upsampling (follows the edges it finds, so
//   they stay sharp instead of blurring or stair-stepping);
//   mode 1, RCAS: contrast-adaptive sharpening of the result.
// Mode 2 only copies (AMD's FSR SDK made the picture; see fsr_sdk.rs).
// Both work on gamma-encoded color, as FSR expects.

struct Upscale {
    // x, y: size of the source image in pixels. z: sharpening strength
    // (1 = full, falling toward 0). w: the mode (0 = EASU, 1 = RCAS).
    params: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> upscale: Upscale;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var source: texture_2d<f32>;
// The output's alpha, where the upscaler doesn't keep one (see `alpha.rs`).
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var kept_alpha: texture_2d<f32>;

fn to_gamma(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

// One source pixel (clamped at the edges), gamma-encoded, with its alpha.
fn tap(p: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(upscale.params.xy);
    let c = textureLoad(source, clamp(p, vec2<i32>(0), size - vec2<i32>(1)), 0);
    return vec4<f32>(to_gamma(c.rgb), c.a);
}

fn luma(c: vec4<f32>) -> f32 {
    return c.b * 0.5 + (c.r * 0.5 + c.g);
}

struct Edge {
    dir: vec2<f32>,
    len: f32,
}

// Adds what one of the four nearest pixels says about the edge: its
// direction and how sharp it is. `w` is that pixel's bilinear weight; a..e
// are the lumas of the cross around it (a above, b left, c itself, d right,
// e below).
fn easu_set(edge: Edge, w: f32, la: f32, lb: f32, lc: f32, ld: f32, le: f32) -> Edge {
    var out = edge;
    let dc = ld - lc;
    let cb = lc - lb;
    let dir_x = ld - lb;
    var len_x = max(abs(dc), abs(cb));
    len_x = clamp(abs(dir_x) / max(len_x, 1.0e-5), 0.0, 1.0);
    len_x = len_x * len_x;
    let ec = le - lc;
    let ca = lc - la;
    let dir_y = le - la;
    var len_y = max(abs(ec), abs(ca));
    len_y = clamp(abs(dir_y) / max(len_y, 1.0e-5), 0.0, 1.0);
    len_y = len_y * len_y;
    out.dir = out.dir + vec2<f32>(dir_x, dir_y) * w;
    out.len = out.len + (len_x + len_y) * w;
    return out;
}

// One of the twelve taps: its weight (a windowed, edge-aligned kernel) at
// offset `off` from the output pixel.
fn easu_weight(off: vec2<f32>, dir: vec2<f32>, len: vec2<f32>, lob: f32, clp: f32) -> f32 {
    var v = vec2<f32>(off.x * dir.x + off.y * dir.y, off.x * (-dir.y) + off.y * dir.x);
    v = v * len;
    let d2 = min(v.x * v.x + v.y * v.y, clp);
    var wb = 2.0 / 5.0 * d2 - 1.0;
    var wa = lob * d2 - 1.0;
    wb = wb * wb;
    wa = wa * wa;
    wb = 25.0 / 16.0 * wb - (25.0 / 16.0 - 1.0);
    return wb * wa;
}

fn easu(uv: vec2<f32>) -> vec4<f32> {
    // The 12 source pixels around the output pixel:
    //      b c
    //    e f g h
    //    i j k l
    //      n o
    let pos = uv * upscale.params.xy - vec2<f32>(0.5);
    let base = floor(pos);
    let pp = pos - base;
    let ip = vec2<i32>(base);
    let b = tap(ip + vec2<i32>(0, -1));
    let c = tap(ip + vec2<i32>(1, -1));
    let e = tap(ip + vec2<i32>(-1, 0));
    let f = tap(ip);
    let g = tap(ip + vec2<i32>(1, 0));
    let h = tap(ip + vec2<i32>(2, 0));
    let i = tap(ip + vec2<i32>(-1, 1));
    let j = tap(ip + vec2<i32>(0, 1));
    let k = tap(ip + vec2<i32>(1, 1));
    let l = tap(ip + vec2<i32>(2, 1));
    let n = tap(ip + vec2<i32>(0, 2));
    let o = tap(ip + vec2<i32>(1, 2));
    let lb = luma(b);
    let lc = luma(c);
    let le = luma(e);
    let lf = luma(f);
    let lg = luma(g);
    let lh = luma(h);
    let li = luma(i);
    let lj = luma(j);
    let lk = luma(k);
    let ll = luma(l);
    let ln = luma(n);
    let lo = luma(o);

    // The edge's direction and sharpness, from the four nearest pixels.
    var edge = Edge(vec2<f32>(0.0), 0.0);
    edge = easu_set(edge, (1.0 - pp.x) * (1.0 - pp.y), lb, le, lf, lg, lj);
    edge = easu_set(edge, pp.x * (1.0 - pp.y), lc, lf, lg, lh, lk);
    edge = easu_set(edge, (1.0 - pp.x) * pp.y, lf, li, lj, lk, ln);
    edge = easu_set(edge, pp.x * pp.y, lg, lj, lk, ll, lo);

    var dir = edge.dir;
    let dir_r = dir.x * dir.x + dir.y * dir.y;
    if dir_r < 1.0 / 32768.0 {
        dir = vec2<f32>(1.0, 0.0);
    } else {
        dir = dir * inverseSqrt(dir_r);
    }
    var len = edge.len * 0.5;
    len = len * len;
    // Stretch the kernel along the edge and narrow it across.
    let stretch = (dir.x * dir.x + dir.y * dir.y) / max(abs(dir.x), abs(dir.y));
    let len2 = vec2<f32>(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    let lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
    let clp = 1.0 / lob;

    var color = vec3<f32>(0.0);
    var weight = 0.0;
    var w = easu_weight(vec2<f32>(0.0, -1.0) - pp, dir, len2, lob, clp);
    color += b.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(1.0, -1.0) - pp, dir, len2, lob, clp);
    color += c.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(-1.0, 1.0) - pp, dir, len2, lob, clp);
    color += i.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(0.0, 1.0) - pp, dir, len2, lob, clp);
    color += j.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(0.0, 0.0) - pp, dir, len2, lob, clp);
    color += f.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(-1.0, 0.0) - pp, dir, len2, lob, clp);
    color += e.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(1.0, 1.0) - pp, dir, len2, lob, clp);
    color += k.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(2.0, 1.0) - pp, dir, len2, lob, clp);
    color += l.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(2.0, 0.0) - pp, dir, len2, lob, clp);
    color += h.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(1.0, 0.0) - pp, dir, len2, lob, clp);
    color += g.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(1.0, 2.0) - pp, dir, len2, lob, clp);
    color += o.rgb * w; weight += w;
    w = easu_weight(vec2<f32>(0.0, 2.0) - pp, dir, len2, lob, clp);
    color += n.rgb * w; weight += w;

    // Never brighter or darker than the four nearest pixels (no ringing).
    let lowest = min(min(f.rgb, g.rgb), min(j.rgb, k.rgb));
    let highest = max(max(f.rgb, g.rgb), max(j.rgb, k.rgb));
    let rgb = min(highest, max(lowest, color / weight));
    let alpha = mix(mix(f.a, g.a, pp.x), mix(j.a, k.a, pp.x), pp.y);
    return vec4<f32>(rgb, alpha);
}

fn rcas(uv: vec2<f32>) -> vec4<f32> {
    //    b
    //  d e f
    //    h
    let ip = vec2<i32>(floor(uv * upscale.params.xy));
    let b = tap(ip + vec2<i32>(0, -1)).rgb;
    let d = tap(ip + vec2<i32>(-1, 0)).rgb;
    let e = tap(ip);
    let f = tap(ip + vec2<i32>(1, 0)).rgb;
    let h = tap(ip + vec2<i32>(0, 1)).rgb;
    let lowest = min(min(b, d), min(f, h));
    let highest = max(max(b, d), max(f, h));
    // The strongest sharpening that can't push a channel past 0 or 1.
    let hit_min = lowest / (4.0 * highest + vec3<f32>(1.0e-5));
    let hit_max = (vec3<f32>(1.0) - highest) / (4.0 * lowest - vec3<f32>(4.0) - vec3<f32>(1.0e-5));
    let lobe_rgb = max(-hit_min, hit_max);
    let limit = 0.25 - 1.0 / 16.0;
    let lobe = max(-limit, min(max(lobe_rgb.r, max(lobe_rgb.g, lobe_rgb.b)), 0.0)) * upscale.params.z;
    let rgb = (lobe * (b + d + h + f) + e.rgb) / (4.0 * lobe + 1.0);
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), e.a);
}

@fragment
fn fragment(@location(2) uv: vec2<f32>) -> @location(0) vec4<f32> {
    var color: vec4<f32>;
    if upscale.params.w < 0.5 {
        color = easu(uv);
    } else if upscale.params.w < 1.5 {
        color = rcas(uv);
    } else {
        // Mode 2: a plain copy (of what AMD's FSR SDK made).
        let size = vec2<i32>(upscale.params.xy);
        let p = clamp(vec2<i32>(floor(uv * upscale.params.xy)), vec2<i32>(0), size - vec2<i32>(1));
        let c = textureLoad(source, p, 0);
        let rgb = clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        if upscale.params.w < 2.5 {
            return vec4<f32>(rgb, 1.0);
        }
        // Mode 3: the same, over nothing. The colors were made over black,
        // so they already fade out at the avatar's edge; the alpha is never
        // less than they need.
        let a = textureLoad(kept_alpha, p, 0).r;
        return vec4<f32>(rgb, max(a, max(rgb.r, max(rgb.g, rgb.b))));
    }
    return vec4<f32>(to_linear(color.rgb), color.a);
}
