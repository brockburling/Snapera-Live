//! The file formats Snapera reads, as shown next to "Add avatar" and "Add
//! prop" so you know what to download.

use std::path::Path;

pub const AVATAR_EXTENSIONS: [&str; 1] = ["vrm"];
pub const PROP_EXTENSIONS: [&str; 3] = ["glb", "gltf", "vrm"];

/// What avatars can be, in a few words.
pub const AVATAR_FORMATS: &str = "VRM (.vrm), version 0.x or 1.0";
/// Where they come from, and what doesn't work yet.
pub const AVATAR_NOTE: &str = "VRoid Studio, VRoid Hub and most VTuber avatar shops (BOOTH, Gumroad) offer VRM. \
Other formats (FBX, PMX, Unity packages) need converting to VRM first, for example with VRoid Studio or UniVRM.";

pub const PROP_FORMATS: &str = "glTF (.glb, or .gltf with its files), or VRM (.vrm)";
pub const PROP_NOTE: &str = "Sketchfab, Poly Pizza, Poly Haven and most 3D sites offer glTF or GLB downloads. \
Other formats (FBX, OBJ, .blend) need exporting as GLB first, for example from Blender.";

/// Whether a file has one of these extensions (any case).
pub fn has_ext(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_match_in_any_case() {
        assert!(has_ext(Path::new("a/B.VRM"), &AVATAR_EXTENSIONS));
        assert!(has_ext(Path::new("chair.glb"), &PROP_EXTENSIONS));
        assert!(!has_ext(Path::new("a/b.png"), &PROP_EXTENSIONS));
        assert!(!has_ext(Path::new("model.fbx"), &PROP_EXTENSIONS));
    }
}
