//! The finer parts of a face: one-sided smiles, frowns, the mouth pulled
//! to a side, eyes held wide, puffed cheeks, a tongue out. An iPhone's
//! face tracking and "perfect sync" senders measure all of them; the
//! webcam tracker works a few out. They move the avatar's face shapes of
//! the same names (ARKit's), where it has them.
//!
//! What `FacePose` already carries (jaw, blinks, brows, smile, where the
//! eyes look) isn't here.

/// How many there are.
pub const N: usize = 34;

/// Their names, as ARKit writes them. "Left" and "Right" are the avatar's
/// own sides.
pub const NAMES: [&str; N] = [
    "mouthFrownLeft",
    "mouthFrownRight",
    "mouthLeft",
    "mouthRight",
    "eyeWideLeft",
    "eyeWideRight",
    "eyeSquintLeft",
    "eyeSquintRight",
    "jawForward",
    "jawLeft",
    "jawRight",
    "mouthClose",
    "mouthFunnel",
    "mouthPucker",
    "mouthDimpleLeft",
    "mouthDimpleRight",
    "mouthStretchLeft",
    "mouthStretchRight",
    "mouthRollLower",
    "mouthRollUpper",
    "mouthShrugLower",
    "mouthShrugUpper",
    "mouthPressLeft",
    "mouthPressRight",
    "mouthLowerDownLeft",
    "mouthLowerDownRight",
    "mouthUpperUpLeft",
    "mouthUpperUpRight",
    "cheekPuff",
    "cheekSquintLeft",
    "cheekSquintRight",
    "noseSneerLeft",
    "noseSneerRight",
    "tongueOut",
];

pub const FROWN_LEFT: usize = 0;
pub const FROWN_RIGHT: usize = 1;
pub const MOUTH_LEFT: usize = 2;
pub const MOUTH_RIGHT: usize = 3;
pub const WIDE_LEFT: usize = 4;
pub const WIDE_RIGHT: usize = 5;

/// Which part of the face one belongs to (the face cutouts cover parts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Eyes,
    Mouth,
    Rest,
}

pub fn part(which: usize) -> Part {
    let name = NAMES[which];
    if name.starts_with("eye") {
        Part::Eyes
    } else if name.starts_with("mouth") || name.starts_with("jaw") || name.starts_with("tongue") {
        Part::Mouth
    } else {
        Part::Rest
    }
}

/// The one a face shape is for, going by the end of its name (whatever an
/// exporter put in front, however it's capitalized).
pub fn named(shape: &str) -> Option<usize> {
    let shape: String = shape.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    NAMES.iter().position(|name| shape.ends_with(&name.to_lowercase()))
}

/// The finer face, each from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct More {
    /// How much more the avatar's left side smiles than `FacePose::smile`
    /// says, and its right side less: -1 to 1, 0 for an even smile.
    pub smile_skew: f32,
    pub fine: [f32; N],
}

impl Default for More {
    fn default() -> Self {
        Self { smile_skew: 0.0, fine: [0.0; N] }
    }
}

impl More {
    /// Read by name from what a sender gave (`get`: a value from 0 to 1 by
    /// ARKit's name, or nothing).
    pub fn from_names(get: impl Fn(&str) -> Option<f32>) -> Self {
        let mut more = Self::default();
        for (slot, name) in more.fine.iter_mut().zip(NAMES) {
            *slot = get(name).unwrap_or(0.0).clamp(0.0, 1.0);
        }
        if let (Some(left), Some(right)) = (get("mouthSmileLeft"), get("mouthSmileRight")) {
            more.smile_skew = ((left - right) / 2.0).clamp(-1.0, 1.0);
        }
        more
    }

    /// As in a mirror: every left is the right.
    pub fn mirrored(mut self) -> Self {
        self.smile_skew = -self.smile_skew;
        for (i, name) in NAMES.iter().enumerate() {
            if let Some(stem) = name.strip_suffix("Left")
                && let Some(other) = NAMES.iter().position(|n| n.strip_suffix("Right") == Some(stem))
            {
                self.fine.swap(i, other);
            }
        }
        self
    }

    /// Moves toward `target` by the share `k`.
    pub fn ease(&mut self, target: &More, k: f32) {
        self.smile_skew += (target.smile_skew - self.smile_skew) * k;
        for (shown, to) in self.fine.iter_mut().zip(target.fine) {
            *shown += (to - *shown) * k;
        }
    }

    /// The smile on the avatar's left and right, from the whole smile.
    pub fn smiles(&self, smile: f32) -> (f32, f32) {
        ((smile + self.smile_skew).clamp(0.0, 1.0), (smile - self.smile_skew).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_where_the_numbers_say() {
        assert_eq!(NAMES[FROWN_LEFT], "mouthFrownLeft");
        assert_eq!(NAMES[FROWN_RIGHT], "mouthFrownRight");
        assert_eq!(NAMES[MOUTH_LEFT], "mouthLeft");
        assert_eq!(NAMES[MOUTH_RIGHT], "mouthRight");
        assert_eq!(NAMES[WIDE_LEFT], "eyeWideLeft");
        assert_eq!(NAMES[WIDE_RIGHT], "eyeWideRight");
    }

    #[test]
    fn a_shape_is_known_by_the_end_of_its_name() {
        assert_eq!(named("Face.M_F00_000_00_mouthFrownLeft"), Some(FROWN_LEFT));
        assert_eq!(named("blendShape1.MOUTH_LEFT"), Some(MOUTH_LEFT));
        assert_eq!(named("cheekPuff").map(|i| NAMES[i]), Some("cheekPuff"));
        // (What's driven elsewhere isn't taken for one of these.)
        for other in ["mouthSmileLeft", "browDownLeft", "eyeBlinkLeft", "jawOpen", "eyeLookOutLeft", "Fcl_MTH_Fun"] {
            assert_eq!(named(other), None, "{other}");
        }
        // No name is the end of another.
        for (i, a) in NAMES.iter().enumerate() {
            assert_eq!(named(a), Some(i));
        }
    }

    #[test]
    fn a_mirror_swaps_the_sides() {
        let mut more = More { smile_skew: 0.4, ..More::default() };
        more.fine[FROWN_LEFT] = 0.7;
        more.fine[WIDE_RIGHT] = 0.3;
        let cheek = named("cheekPuff").unwrap();
        more.fine[cheek] = 0.5;
        let seen = more.mirrored();
        assert_eq!((seen.fine[FROWN_LEFT], seen.fine[FROWN_RIGHT]), (0.0, 0.7));
        assert_eq!((seen.fine[WIDE_LEFT], seen.fine[WIDE_RIGHT]), (0.3, 0.0));
        assert_eq!((seen.fine[cheek], seen.smile_skew), (0.5, -0.4));
        assert_eq!(seen.mirrored(), more);
    }

    #[test]
    fn a_crooked_smile_is_more_on_one_side() {
        let more = More { smile_skew: 0.3, ..More::default() };
        let (left, right) = more.smiles(0.5);
        assert!((left - 0.8).abs() < 1e-6 && (right - 0.2).abs() < 1e-6);
        assert_eq!(More::default().smiles(0.6), (0.6, 0.6));
    }

    #[test]
    fn senders_names_are_read() {
        let more = More::from_names(|name| match name {
            "mouthSmileLeft" => Some(0.9),
            "mouthSmileRight" => Some(0.1),
            "tongueOut" => Some(1.0),
            _ => None,
        });
        assert!((more.smile_skew - 0.4).abs() < 1e-6);
        assert_eq!(more.fine[named("tongueOut").unwrap()], 1.0);
        assert_eq!(more.fine[FROWN_LEFT], 0.0);
    }
}
