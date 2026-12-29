//! What Snapera Live and Snapera Create share:
//!
//! - [`look`]: the interface's look (theme settings, drawing, widgets), so
//!   both apps look the same;
//! - [`paths`]: the shared assets folder (avatars, props, scenes) and where
//!   each app keeps its settings;
//! - [`formats`]: the file formats Snapera reads, as shown to the user;
//! - [`link`]: the link between the apps (open an avatar in the other one);
//! - [`edits`] and [`vrm1`]: avatar files (reading, editing and saving
//!   them; VRM 0.x to 1.0);
//! - [`convert`]: other kinds of character made into VRM avatars (FBX,
//!   glTF, MMD, Unity packages, zips).

pub mod convert;
pub mod edits;
pub mod formats;
pub mod link;
pub mod look;
pub mod paths;
pub mod vrm1;

/// Limbs that can be hidden (in a Live scene) or removed (in Create): key,
/// label, the bone that hides it (with everything below it).
pub const LIMBS: [(&str, &str, &str); 8] = [
    ("leftArm", "Left arm", "leftUpperArm"),
    ("rightArm", "Right arm", "rightUpperArm"),
    ("leftHand", "Left hand", "leftHand"),
    ("rightHand", "Right hand", "rightHand"),
    ("leftLeg", "Left leg", "leftUpperLeg"),
    ("rightLeg", "Right leg", "rightUpperLeg"),
    ("leftFoot", "Left foot", "leftFoot"),
    ("rightFoot", "Right foot", "rightFoot"),
];

/// An sRGB color.
pub type Rgb = [u8; 3];
