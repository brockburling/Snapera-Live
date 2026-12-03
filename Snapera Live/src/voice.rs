//! Voice analysis for microphone lip sync: how loud you are, and which vowel
//! you're saying. Plain math on sound samples (no microphone code here; see
//! `mic`). The sound is only measured, never kept.
//!
//! - Loudness: the level of the last 20 ms in decibels, mapped to 0..1
//!   above a noise gate.
//! - Vowel: the two lowest resonances of the mouth (formants), found with
//!   linear prediction, compared with typical values for A, I, U, E and O.
//! - Consonant: the ones a mouth shows. Hisses ("s", "sh", "f") are noise
//!   with no voice in it, told apart by how high the noise is (how often
//!   the sound crosses zero, at the microphone's own rate) and how strong;
//!   pops ("p", "k", "t") are a short silence inside speech and then a
//!   sudden sound, told apart by how high that first sound is. Rough, as
//!   it has to be from sound alone: enough for a mouth that closes on "p"
//!   and shows its teeth on "s".

use std::collections::VecDeque;

/// Vowels in the order used everywhere: A, I, U, E, O.
pub const VOWELS: usize = 5;
pub const A: usize = 0;
pub const I: usize = 1;
pub const U: usize = 2;
pub const E: usize = 3;
pub const O: usize = 4;

/// The consonants heard, in the order used everywhere: the hisses "s/z",
/// "sh/ch/j" and "f/v", the pops "p/b", "k/g" and "t/d", then "th" (a
/// weak, lower hiss), the hums "n/m" (the voice, low and dull) and "r"
/// (the voice with its third resonance down by the second).
pub const CONSONANTS: usize = 9;
pub const SS: usize = 0;
pub const CH: usize = 1;
pub const FF: usize = 2;
pub const PP: usize = 3;
pub const KK: usize = 4;
pub const DD: usize = 5;
pub const TH: usize = 6;
pub const NN: usize = 7;
pub const RR: usize = 8;

/// A hum: the voice this low by its crossings (Hz), and this far under
/// the loudest of the last third of a second (dB).
const HUM_HZ: f32 = 600.0;
const HUM_UNDER_DB: f32 = 7.0;
/// An "r": the second resonance about here (Hz), the third this near it.
const R_SECOND: std::ops::Range<f32> = 900.0..1700.0;
const R_THIRD_NEAR: f32 = 550.0;

/// Noise this high (Hz, by its zero crossings) has no voice in it: a hiss.
const HISS_HZ: f32 = 2500.0;
/// ...and this high it's an "s"; lower, a "sh".
const S_HZ: f32 = 4500.0;
/// A hiss this far above the gate (dB) is an "s" or "sh"; weaker, an "f".
const STRONG_HISS_DB: f32 = 4.0;
/// A pop: this long a silence at least and at most (in 10 ms steps), then
/// the sound back this many decibels up in one step.
const POP_SILENCE: std::ops::RangeInclusive<u32> = 3..=25;
const POP_JUMP_DB: f32 = 12.0;
/// How long a pop is shown (steps).
const POP_SHOWN: u32 = 5;
/// A hiss counts as speech this long after the voice (steps): hisses are
/// often below the gate, and a keyboard's clicks must not be taken for them.
const AFTER_VOICE: u32 = 25;

/// The quietest level shown, in decibels (0 dB is the loudest possible).
pub const FLOOR_DB: f32 = -80.0;
/// Decibels from the gate to a fully open mouth, at sensitivity 1.
const SPAN_DB: f32 = 24.0;
/// The gate closes this far below where it opens, so it doesn't flutter.
const GATE_HYSTERESIS_DB: f32 = 3.0;
/// Sample rate the vowel analysis aims for (speech formants are below 4 kHz).
const TARGET_RATE: f32 = 11_025.0;
/// Linear prediction order: enough for five or six resonances.
const ORDER: usize = 12;
/// Typical first and second formants of each vowel, in Hz (between typical
/// low and high voices).
const FORMANTS: [(f32, f32); VOWELS] = [
    (800.0, 1300.0), // A
    (300.0, 2400.0), // I
    (330.0, 1200.0), // U
    (520.0, 2000.0), // E
    (520.0, 880.0),  // O
];

/// What the voice is doing right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    /// How open the mouth should be, 0 to 1 (0 below the noise gate).
    pub level: f32,
    /// Loudness in decibels, `FLOOR_DB` to 0.
    pub db: f32,
    /// How much it sounds like each vowel (A, I, U, E, O); they add up to 1.
    pub vowels: [f32; VOWELS],
    /// The consonant being said, if one the mouth shows: 1 for it, 0 for
    /// the others (see `CONSONANTS`).
    pub consonants: [f32; CONSONANTS],
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            level: 0.0,
            db: FLOOR_DB,
            vowels: [1.0, 0.0, 0.0, 0.0, 0.0],
            consonants: [0.0; CONSONANTS],
        }
    }
}

/// Mouth opening for a loudness, given the gate and sensitivity.
pub fn level_for(db: f32, gate_db: f32, sensitivity: f32) -> f32 {
    let span = SPAN_DB / sensitivity.clamp(0.1, 10.0);
    ((db - gate_db) / span).clamp(0.0, 1.0)
}

/// Measures a stream of mono samples.
pub struct Analyzer {
    /// Input samples averaged into one analysis sample.
    decimate: usize,
    /// Analysis sample rate, Hz.
    rate: f32,
    pending: f32,
    pending_count: usize,
    /// The newest analysis samples (one window's worth).
    window: VecDeque<f32>,
    window_len: usize,
    hop: usize,
    since_hop: usize,
    gate_open: bool,
    latest: Voice,
    /// Loudness of the last 1.5 seconds, for "set from room noise".
    recent_db: VecDeque<f32>,
    /// The microphone's own rate, and at that rate: a slow average (to
    /// take a steady offset out), the last sample's sign, and how often
    /// the sound crossed zero in this step and the one before, over how
    /// many samples.
    raw_rate: f32,
    offset: f32,
    was_positive: bool,
    crossings: [u32; 2],
    raw_count: [u32; 2],
    /// Steps since the gate was open, steps of silence before now, the
    /// loudness of the step before, and a pop being shown (which, and for
    /// how many more steps).
    since_voice: u32,
    silence: u32,
    last_db: f32,
    pop: Option<(usize, u32)>,
    /// The second and third resonances of this step, where it has them.
    resonances: Option<(f32, Option<f32>)>,
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(4000) as f32;
        let decimate = ((sr / TARGET_RATE).round() as usize).max(1);
        let rate = sr / decimate as f32;
        let window_len = (rate * 0.030) as usize;
        Self {
            decimate,
            rate,
            pending: 0.0,
            pending_count: 0,
            window: VecDeque::with_capacity(window_len + 1),
            window_len,
            hop: ((rate * 0.010) as usize).max(1),
            since_hop: 0,
            gate_open: false,
            latest: Voice::default(),
            recent_db: VecDeque::with_capacity(151),
            raw_rate: sr,
            offset: 0.0,
            was_positive: false,
            crossings: [0; 2],
            raw_count: [0; 2],
            since_voice: u32::MAX,
            silence: 0,
            last_db: FLOOR_DB,
            pop: None,
            resonances: None,
        }
    }

    /// The newest measurement.
    pub fn latest(&self) -> Voice {
        self.latest
    }

    /// The loudest moment of the last 1.5 seconds, in decibels.
    pub fn recent_peak_db(&self) -> f32 {
        self.recent_db.iter().copied().fold(FLOOR_DB, f32::max)
    }

    /// Takes more samples (mono, -1 to 1). True when there's a new measurement.
    pub fn push(&mut self, samples: &[f32], gate_db: f32, sensitivity: f32) -> bool {
        let mut measured = false;
        for &s in samples {
            let s = if s.is_finite() { s } else { 0.0 };
            // (Zero crossings, at the microphone's own rate: a hiss is
            // above what the slowed-down sound below can carry.)
            self.offset += (s - self.offset) * 0.002;
            let positive = s - self.offset > 0.0;
            self.crossings[1] += u32::from(positive != self.was_positive);
            self.raw_count[1] += 1;
            self.was_positive = positive;
            self.pending += s;
            self.pending_count += 1;
            if self.pending_count < self.decimate {
                continue;
            }
            let sample = self.pending / self.decimate as f32;
            self.pending = 0.0;
            self.pending_count = 0;
            if self.window.len() == self.window_len {
                self.window.pop_front();
            }
            self.window.push_back(sample);
            self.since_hop += 1;
            if self.since_hop >= self.hop && self.window.len() == self.window_len {
                self.since_hop = 0;
                self.measure(gate_db, sensitivity);
                measured = true;
            }
        }
        measured
    }

    fn measure(&mut self, gate_db: f32, sensitivity: f32) {
        // Loudness of the newest 20 ms, without any steady offset.
        let recent = self.hop * 2;
        let tail = self.window.iter().skip(self.window_len.saturating_sub(recent));
        let n = recent.min(self.window_len) as f32;
        let mean = tail.clone().sum::<f32>() / n;
        let power = tail.map(|s| (s - mean) * (s - mean)).sum::<f32>() / n;
        let db = (10.0 * power.max(1e-12).log10()).clamp(FLOOR_DB, 0.0);
        if self.recent_db.len() == 150 {
            self.recent_db.pop_front();
        }
        self.recent_db.push_back(db);

        let threshold = if self.gate_open { gate_db - GATE_HYSTERESIS_DB } else { gate_db };
        let was_open = self.gate_open;
        self.gate_open = db > threshold;
        // How high the sound of the last two steps is, by its crossings.
        let counted = (self.raw_count[0] + self.raw_count[1]).max(1) as f32;
        let high = (self.crossings[0] + self.crossings[1]) as f32 / 2.0 / (counted / self.raw_rate);
        (self.crossings, self.raw_count) = ([self.crossings[1], 0], [self.raw_count[1], 0]);
        self.latest.db = db;
        self.latest.level = if self.gate_open {
            level_for(db, gate_db - GATE_HYSTERESIS_DB, sensitivity)
        } else {
            0.0
        };
        // The vowel only while speaking; between words the last one stays.
        if self.gate_open {
            let samples: Vec<f32> = self.window.iter().copied().collect();
            let found = formants3(&samples, self.rate);
            self.resonances = found.map(|(_, f2, f3)| (f2, f3));
            if let Some((f1, f2, _)) = found {
                self.latest.vowels = vowel_weights(f1, f2);
            }
        } else {
            self.resonances = None;
        }
        self.hear_consonant(db, gate_db, high, was_open);
    }
}

impl Analyzer {
    /// Which consonant this step is, if any (see the top of the file).
    fn hear_consonant(&mut self, db: f32, gate_db: f32, high: f32, was_open: bool) {
        let mut heard = None;
        // A pop: the sound comes back at once after a short silence.
        if self.gate_open && !was_open && POP_SILENCE.contains(&self.silence) && db - self.last_db >= POP_JUMP_DB {
            self.pop = Some((pop_of(high), POP_SHOWN));
        }
        if let Some((which, left)) = self.pop {
            heard = Some(which);
            self.pop = (left > 1).then_some((which, left - 1));
        } else if self.gate_open || (self.since_voice <= AFTER_VOICE && db > gate_db - 12.0) {
            heard = hiss_of(high, db - gate_db);
            if heard.is_none() && self.gate_open {
                // The voice itself: a hum, or an "r".
                let loudest = self.recent_db.iter().rev().take(30).copied().fold(FLOOR_DB, f32::max);
                heard = voiced_of(high, loudest - db, self.resonances);
            }
        }
        if self.gate_open {
            // (A hiss isn't the voice: only what has a voice in it keeps
            // hisses after it counting.)
            if high < HISS_HZ {
                self.since_voice = 0;
            }
            self.silence = 0;
        } else {
            self.silence = self.silence.saturating_add(1);
        }
        if !(self.gate_open && high < HISS_HZ) {
            self.since_voice = self.since_voice.saturating_add(1);
        }
        self.last_db = db;
        self.latest.consonants = [0.0; CONSONANTS];
        if let Some(which) = heard {
            self.latest.consonants[which] = 1.0;
        }
    }
}

/// The hiss a noise this high (Hz) and this far above the gate (dB) is.
pub fn hiss_of(high: f32, above_gate: f32) -> Option<usize> {
    if high < HISS_HZ {
        None
    } else if above_gate < STRONG_HISS_DB {
        // ("th" is duller than "f".)
        Some(if high >= S_HZ { FF } else { TH })
    } else if high >= S_HZ {
        Some(SS)
    } else {
        Some(CH)
    }
}

/// What the voice is when it isn't an open vowel: a hum ("n", "m": low,
/// dull, and quieter than the vowels round it) or an "r" (its third
/// resonance down by the second).
pub fn voiced_of(high: f32, under_loudest: f32, resonances: Option<(f32, Option<f32>)>) -> Option<usize> {
    if high < HUM_HZ && under_loudest >= HUM_UNDER_DB {
        return Some(NN);
    }
    match resonances {
        Some((second, Some(third))) if R_SECOND.contains(&second) && third - second < R_THIRD_NEAR => Some(RR),
        _ => None,
    }
}

/// The pop whose first sound is this high (Hz): lips, the back of the
/// mouth, the tongue's tip.
pub fn pop_of(high: f32) -> usize {
    if high < 1200.0 {
        PP
    } else if high < 3000.0 {
        KK
    } else {
        DD
    }
}

/// How much a sound with these two formants is like each vowel (sums to 1).
pub fn vowel_weights(f1: f32, f2: f32) -> [f32; VOWELS] {
    let mut w = [0.0; VOWELS];
    for (w, (t1, t2)) in w.iter_mut().zip(FORMANTS) {
        let d1 = (f1 - t1) / 130.0;
        let d2 = (f2 - t2) / 380.0;
        *w = (-(d1 * d1 + d2 * d2) / 2.0).exp();
    }
    let sum: f32 = w.iter().sum();
    if sum < 1e-6 {
        // Nothing like any vowel: the plain open mouth.
        return [1.0, 0.0, 0.0, 0.0, 0.0];
    }
    w.map(|v| v / sum)
}

/// The two lowest formants of a short piece of speech, in Hz (and the
/// third where there is one), or None when it has no clear resonances
/// (silence, hiss).
pub fn formants3(samples: &[f32], rate: f32) -> Option<(f32, f32, Option<f32>)> {
    let n = samples.len();
    if n <= ORDER * 2 {
        return None;
    }
    // Remove the offset, lift the high end (speech falls off with pitch),
    // and fade the ends.
    let mean = samples.iter().sum::<f32>() / n as f32;
    let mut x = vec![0.0f64; n];
    let mut prev = 0.0f32;
    for (i, &s) in samples.iter().enumerate() {
        let s = s - mean;
        let hamming = 0.54 - 0.46 * (std::f32::consts::TAU * i as f32 / (n - 1) as f32).cos();
        x[i] = f64::from((s - 0.97 * prev) * hamming);
        prev = s;
    }
    let mut r = [0.0f64; ORDER + 1];
    for (lag, r) in r.iter_mut().enumerate() {
        *r = x[lag..].iter().zip(&x[..n - lag]).map(|(a, b)| a * b).sum();
    }
    if r[0] < 1e-12 {
        return None;
    }
    // A little noise floor keeps the solution steady.
    r[0] *= 1.0 + 1e-6;

    // Levinson-Durbin: the predictor polynomial 1 + a1 z^-1 + ... + ap z^-p.
    let mut a = [0.0f64; ORDER + 1];
    a[0] = 1.0;
    let mut err = r[0];
    for i in 1..=ORDER {
        let mut acc = r[i];
        for j in 1..i {
            acc += a[j] * r[i - j];
        }
        let k = -acc / err;
        let prev = a;
        for j in 1..i {
            a[j] = prev[j] + k * prev[i - j];
        }
        a[i] = k;
        err *= 1.0 - k * k;
        if err <= 0.0 || !err.is_finite() {
            return None;
        }
    }

    // Its roots are the resonances: angle = frequency, radius = sharpness.
    let roots = polynomial_roots(&a)?;
    let mut found: Vec<f32> = roots
        .iter()
        .filter(|(_, im)| *im > 0.0)
        .filter_map(|&(re, im)| {
            let radius = (re * re + im * im).sqrt();
            let freq = (im.atan2(re) * f64::from(rate) / std::f64::consts::TAU) as f32;
            let bandwidth = (-radius.ln() * f64::from(rate) / std::f64::consts::PI) as f32;
            (freq > 150.0 && freq < 3600.0 && bandwidth < 500.0).then_some(freq)
        })
        .collect();
    found.sort_by(f32::total_cmp);
    let f1 = *found.first()?;
    let f2 = *found.get(1)?;
    (f1 < 1200.0).then_some((f1, f2, found.get(2).copied()))
}

/// All roots of z^p + a1 z^(p-1) + ... + ap (Durand-Kerner), as (re, im).
fn polynomial_roots(a: &[f64; ORDER + 1]) -> Option<[(f64, f64); ORDER]> {
    let mul = |(ar, ai): (f64, f64), (br, bi): (f64, f64)| (ar * br - ai * bi, ar * bi + ai * br);
    let mut z = [(0.0, 0.0); ORDER];
    // Start on a spiral inside the unit circle.
    let mut p = (1.0, 0.0);
    for z in &mut z {
        p = mul(p, (0.4, 0.9));
        *z = p;
    }
    for _ in 0..80 {
        let mut moved = 0.0f64;
        for i in 0..ORDER {
            // The polynomial at z[i] (Horner).
            let mut value = (1.0, 0.0);
            for &c in &a[1..] {
                value = mul(value, z[i]);
                value.0 += c;
            }
            let mut denom = (1.0, 0.0);
            for (j, &other) in z.iter().enumerate() {
                if j != i {
                    denom = mul(denom, (z[i].0 - other.0, z[i].1 - other.1));
                }
            }
            let d = denom.0 * denom.0 + denom.1 * denom.1;
            if d < 1e-300 {
                continue;
            }
            let step = mul(value, (denom.0 / d, -denom.1 / d));
            z[i] = (z[i].0 - step.0, z[i].1 - step.1);
            moved = moved.max(step.0.abs() + step.1.abs());
        }
        if !moved.is_finite() {
            return None;
        }
        if moved < 1e-9 {
            break;
        }
    }
    Some(z)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sung vowel: pulses at the voice's pitch through three resonances.
    fn vowel(rate: f32, pitch: f32, formants: [f32; 3], seconds: f32, loudness: f32) -> Vec<f32> {
        let n = (rate * seconds) as usize;
        let mut out = vec![0.0f32; n];
        let period = (rate / pitch) as usize;
        for (i, s) in out.iter_mut().enumerate() {
            if i % period == 0 {
                *s = 1.0;
            }
        }
        for (f, bw) in formants.into_iter().zip([70.0, 90.0, 140.0]) {
            let r = (-std::f32::consts::PI * bw / rate).exp();
            let (c1, c2) = (2.0 * r * (std::f32::consts::TAU * f / rate).cos(), -r * r);
            let (mut y1, mut y2) = (0.0, 0.0);
            for s in &mut out {
                let y = *s + c1 * y1 + c2 * y2;
                y2 = y1;
                y1 = y;
                *s = y;
            }
        }
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        out.iter().map(|s| s / peak * loudness).collect()
    }

    fn strongest(w: [f32; VOWELS]) -> usize {
        (0..VOWELS).max_by(|&a, &b| w[a].total_cmp(&w[b])).unwrap()
    }

    /// Noise with most of itself around `hz`: a hiss.
    fn hiss(rate: f32, hz: f32, seconds: f32, loudness: f32) -> Vec<f32> {
        let mut seed = 12345u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / 8_388_608.0 - 1.0
        };
        // (A resonance at that pitch, fed with noise.)
        let r = (-std::f32::consts::PI * 900.0 / rate).exp();
        let (c1, c2) = (2.0 * r * (std::f32::consts::TAU * hz / rate).cos(), -r * r);
        let (mut y1, mut y2) = (0.0, 0.0);
        let out: Vec<f32> = (0..(rate * seconds) as usize)
            .map(|_| {
                let y = noise() + c1 * y1 + c2 * y2;
                y2 = y1;
                y1 = y;
                y
            })
            .collect();
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        out.iter().map(|s| s / peak * loudness).collect()
    }

    /// What's heard most while these samples go in.
    fn mostly(analyzer: &mut Analyzer, samples: &[f32]) -> Option<usize> {
        let mut counts = [0u32; CONSONANTS];
        let mut steps = 0;
        for chunk in samples.chunks(480) {
            if analyzer.push(chunk, -45.0, 1.0) {
                steps += 1;
                for (count, c) in counts.iter_mut().zip(analyzer.latest().consonants) {
                    *count += u32::from(c > 0.5);
                }
            }
        }
        let (which, most) = (0..CONSONANTS).map(|i| (i, counts[i])).max_by_key(|(_, n)| *n).unwrap();
        (most * 2 > steps).then_some(which)
    }

    #[test]
    fn hears_hisses_after_the_voice() {
        let rate = 48_000.0;
        let a = vowel(rate, 140.0, [800.0, 1300.0, 2700.0], 0.3, 0.5);
        // "ass", "ash", and a faint "af".
        for (hz, loudness, want) in [(6500.0, 0.2, SS), (3300.0, 0.2, CH), (6500.0, 0.01, FF), (3300.0, 0.01, TH)] {
            let mut analyzer = Analyzer::new(48_000);
            assert_eq!(mostly(&mut analyzer, &a), None, "a vowel is no consonant");
            assert_eq!(mostly(&mut analyzer, &hiss(rate, hz, 0.15, loudness)), Some(want), "{hz} Hz");
        }
        // A hiss with no voice before it (a fan, keys): nothing, when it's
        // under the gate.
        let mut analyzer = Analyzer::new(48_000);
        assert_eq!(mostly(&mut analyzer, &hiss(rate, 5000.0, 0.3, 0.004)), None);
        assert_eq!(hiss_of(1000.0, 20.0), None);
        assert_eq!((hiss_of(6000.0, 10.0), hiss_of(3000.0, 10.0), hiss_of(6000.0, 0.0), hiss_of(3000.0, 0.0)), (Some(SS), Some(CH), Some(FF), Some(TH)));
    }

    #[test]
    fn hears_hums_and_r() {
        // A hum: low, and well under the vowel before it.
        assert_eq!(voiced_of(300.0, 10.0, None), Some(NN));
        assert_eq!(voiced_of(300.0, 2.0, None), None, "a quiet vowel isn't a hum");
        assert_eq!(voiced_of(1200.0, 10.0, None), None);
        // An "r": the third resonance down by the second.
        assert_eq!(voiced_of(1000.0, 0.0, Some((1300.0, Some(1700.0)))), Some(RR));
        assert_eq!(voiced_of(1000.0, 0.0, Some((1300.0, Some(2700.0)))), None, "an ordinary vowel");
        assert_eq!(voiced_of(1000.0, 0.0, Some((2300.0, Some(2700.0)))), None, "an \"ee\"");
        // In sound: "ar" against "a".
        let rate = 48_000.0;
        let a = vowel(rate, 140.0, [800.0, 1300.0, 2700.0], 0.3, 0.5);
        let r = vowel(rate, 140.0, [450.0, 1250.0, 1650.0], 0.2, 0.5);
        let mut analyzer = Analyzer::new(48_000);
        assert_eq!(mostly(&mut analyzer, &a), None);
        assert_eq!(mostly(&mut analyzer, &r), Some(RR));
        // "am": the voice going low, dull and quiet.
        let m = vowel(rate, 140.0, [250.0, 1000.0, 2200.0], 0.2, 0.08);
        let mut analyzer = Analyzer::new(48_000);
        mostly(&mut analyzer, &a);
        assert_eq!(mostly(&mut analyzer, &m), Some(NN));
    }

    #[test]
    fn hears_a_pop_after_a_short_silence() {
        let rate = 48_000.0;
        let a = vowel(rate, 140.0, [800.0, 1300.0, 2700.0], 0.3, 0.5);
        let gap = vec![0.0f32; (rate * 0.08) as usize];
        // "a(p)a": the voice, lips shut for a moment, the voice at once.
        let mut analyzer = Analyzer::new(48_000);
        mostly(&mut analyzer, &a);
        mostly(&mut analyzer, &gap);
        let mut pops = 0;
        for chunk in a.chunks(480) {
            if analyzer.push(chunk, -45.0, 1.0) {
                pops += u32::from(analyzer.latest().consonants[PP] > 0.5);
            }
        }
        assert!((3..=6).contains(&pops), "{pops}");
        // After a long silence a word just begins: no pop.
        let mut analyzer = Analyzer::new(48_000);
        mostly(&mut analyzer, &a);
        mostly(&mut analyzer, &vec![0.0f32; (rate * 0.6) as usize]);
        assert_eq!(mostly(&mut analyzer, &a), None);
        assert_eq!((pop_of(500.0), pop_of(2000.0), pop_of(5000.0)), (PP, KK, DD));
    }

    #[test]
    fn hears_which_vowel() {
        let third = 2700.0f32;
        for rate in [48_000.0, 44_100.0, 16_000.0] {
            for pitch in [110.0, 210.0] {
                for (want, (f1, f2)) in FORMANTS.into_iter().enumerate() {
                    let sound = vowel(rate, pitch, [f1, f2, third.max(f2 + 500.0)], 0.4, 0.3);
                    let mut an = Analyzer::new(rate as u32);
                    assert!(an.push(&sound, -45.0, 1.0));
                    let v = an.latest();
                    assert!(v.level > 0.3, "level {} at {rate} Hz", v.level);
                    let heard = strongest(v.vowels);
                    // U and O are neighbours (both rounded, and drawn much
                    // alike on avatars); a high voice can blur them.
                    let close = pitch > 150.0 && matches!((heard, want), (U, O) | (O, U));
                    assert!(
                        heard == want || close,
                        "vowel {want} heard as {heard} at {rate} Hz, pitch {pitch}: {:?}",
                        v.vowels
                    );
                }
            }
        }
    }

    #[test]
    fn silence_and_noise_below_the_gate_keep_the_mouth_shut() {
        let mut an = Analyzer::new(48_000);
        assert!(an.push(&vec![0.0; 4800], -45.0, 1.0));
        assert_eq!(an.latest().level, 0.0);
        assert_eq!(an.latest().db, FLOOR_DB);
        // Quiet hiss (about -60 dB).
        let mut seed = 1u32;
        let hiss: Vec<f32> = (0..4800)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.002
            })
            .collect();
        an.push(&hiss, -45.0, 1.0);
        assert_eq!(an.latest().level, 0.0);
        assert!(an.recent_peak_db() < -50.0 && an.recent_peak_db() > -75.0, "{}", an.recent_peak_db());
    }

    #[test]
    fn louder_opens_wider_and_sensitivity_helps() {
        assert_eq!(level_for(-50.0, -45.0, 1.0), 0.0);
        assert!((level_for(-33.0, -45.0, 1.0) - 0.5).abs() < 1e-6);
        assert_eq!(level_for(-10.0, -45.0, 1.0), 1.0);
        assert!(level_for(-39.0, -45.0, 2.0) > level_for(-39.0, -45.0, 1.0));
    }

    #[test]
    fn the_gate_does_not_flutter() {
        let mut an = Analyzer::new(11_025);
        // A steady tone right between the gate's opening and closing levels.
        let tone = |amp: f32| -> Vec<f32> {
            (0..2205).map(|i| amp * (i as f32 * 0.25).sin()).collect()
        };
        // -46.5 dB: under the gate (-45), so shut.
        an.push(&tone(0.0067), -45.0, 1.0);
        assert_eq!(an.latest().level, 0.0);
        // Loud: open.
        an.push(&tone(0.1), -45.0, 1.0);
        assert!(an.latest().level > 0.0);
        // Back to -46.5 dB: still open, as it's above the closing level (-48).
        an.push(&tone(0.0067), -45.0, 1.0);
        assert!(an.latest().level > 0.0);
        // Much quieter: shut.
        an.push(&tone(0.001), -45.0, 1.0);
        assert_eq!(an.latest().level, 0.0);
    }

    #[test]
    fn bad_samples_do_no_harm() {
        let mut an = Analyzer::new(48_000);
        an.push(&[f32::NAN, f32::INFINITY, 0.5, -0.5].repeat(2000), -45.0, 1.0);
        let v = an.latest();
        assert!(v.level.is_finite() && v.db.is_finite());
        assert!(v.vowels.iter().all(|w| w.is_finite()));
    }
}
