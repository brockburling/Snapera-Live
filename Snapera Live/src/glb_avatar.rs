//! Rigged glTF characters (.glb) as avatars: made into VRM 1.0 on the way
//! into the library.
//!
//! A character from Sketchfab, Mixamo or a game has a skeleton but no VRM
//! data saying which bone is the head or the left hand, or which face shape
//! blinks. This reads them from the names: the skeleton's (Mixamo's
//! "mixamorig:LeftForeArm", VRChat's "Left elbow", Unreal's "lowerarm_l",
//! Blender's "forearm.L", VRoid's "J_Bip_L_LowerArm"…) and the face
//! shapes' (VRChat's visemes "vrc.v_aa", ARKit's "jawOpen", "eyeBlinkLeft",
//! VRoid's "Fcl_MTH_A"…). It writes them as a `VRMC_vrm` extension into the
//! file, which Snapera then loads like any VRM 1.0 avatar (glTF faces +Z as
//! VRM 1.0 does). Nothing else in the file changes.

use std::collections::HashMap;

use bevy::math::{Mat4, Quat, Vec3};
use serde_json::{Value, json};
use snapera_shared::edits::GlbDoc;

/// What was found, for the message after adding.
#[derive(Debug, Default, PartialEq)]
pub struct Made {
    pub bones: usize,
    /// The VRM expressions found ("aa", "blink"…).
    pub expressions: Vec<String>,
    /// No legs: a half-body character (fine on a desk).
    pub no_legs: bool,
    /// The size it was made (1: as it was; 0.01: it was in centimeters).
    pub scaled: f32,
}

/// The VRM file made from a rigged .glb character.
pub fn to_vrm(glb: &[u8], name: &str, author: &str) -> Result<(Vec<u8>, Made), String> {
    let mut doc = GlbDoc::parse(glb)?;
    let ext = &doc.json["extensions"];
    if !ext["VRMC_vrm"].is_null() || !ext["VRM"].is_null() {
        return Err("it's already a VRM avatar (add it as one)".into());
    }
    let bones = humanoid(&doc.json)?;
    let expressions = expressions(&doc.json);
    let no_legs = !bones.contains_key("leftUpperLeg") || !bones.contains_key("rightUpperLeg");
    let scaled = size_fix(&doc.json, &bones, no_legs);
    if scaled != 1.0 {
        wrap_in_scale(&mut doc.json, scaled);
    }
    let made = Made { bones: bones.len(), expressions: expressions.keys().cloned().collect(), no_legs, scaled };
    let human_bones: serde_json::Map<String, Value> =
        bones.into_iter().map(|(bone, node)| (bone.to_owned(), json!({ "node": node }))).collect();
    let preset: serde_json::Map<String, Value> = expressions
        .into_iter()
        .map(|(name, binds)| {
            let binds: Vec<Value> =
                binds.into_iter().map(|(node, index)| json!({ "node": node, "index": index, "weight": 1.0 })).collect();
            (name, json!({ "morphTargetBinds": binds, "isBinary": false }))
        })
        .collect();
    let vrm = json!({
        "specVersion": "1.0",
        "meta": {
            "name": name,
            "version": "1",
            "authors": [if author.is_empty() { "Unknown" } else { author }],
            "licenseUrl": "https://vrm.dev/licenses/1.0/",
            "avatarPermission": "onlyAuthor",
            "commercialUsage": "personalNonProfit",
            "creditNotation": "required",
            "allowRedistribution": false,
            "modification": "prohibited",
            "otherLicenseUrl": "",
        },
        "humanoid": { "humanBones": human_bones },
        "expressions": { "preset": preset },
    });
    let json = &mut doc.json;
    if !json["extensions"].is_object() {
        json["extensions"] = json!({});
    }
    json["extensions"]["VRMC_vrm"] = vrm;
    let used = json["extensionsUsed"].as_array().cloned().unwrap_or_default();
    if !used.iter().any(|u| u == "VRMC_vrm") {
        let mut used = used;
        used.push(json!("VRMC_vrm"));
        json["extensionsUsed"] = Value::Array(used);
    }
    Ok((doc.to_bytes(), made))
}

/// Each node's place in the world (its transform times its parents').
fn world_matrices(json: &Value) -> Vec<Mat4> {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let local = |n: &Value| -> Mat4 {
        let f = |v: &Value, d: &[f32]| -> Vec<f32> {
            v.as_array().map_or_else(|| d.to_vec(), |a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
        };
        if let Some(m) = n["matrix"].as_array().filter(|m| m.len() == 16) {
            let m: Vec<f32> = m.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            return Mat4::from_cols_slice(&m);
        }
        let t = f(&n["translation"], &[0.0, 0.0, 0.0]);
        let r = f(&n["rotation"], &[0.0, 0.0, 0.0, 1.0]);
        let s = f(&n["scale"], &[1.0, 1.0, 1.0]);
        if t.len() < 3 || r.len() < 4 || s.len() < 3 {
            return Mat4::IDENTITY;
        }
        Mat4::from_scale_rotation_translation(
            Vec3::new(s[0], s[1], s[2]),
            Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize(),
            Vec3::new(t[0], t[1], t[2]),
        )
    };
    let mut parent = vec![None; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(c) = child.as_u64().map(|c| c as usize).filter(|&c| c < nodes.len()) {
                parent[c] = Some(i);
            }
        }
    }
    (0..nodes.len())
        .map(|i| {
            let mut m = local(&nodes[i]);
            let (mut at, mut steps) = (i, 0);
            while let Some(p) = parent[at] {
                m = local(&nodes[p]) * m;
                at = p;
                steps += 1;
                if steps > nodes.len() {
                    break;
                }
            }
            m
        })
        .collect()
}

/// The scale that makes a character in the wrong units (centimeters,
/// millimeters, or tiny) person-sized: head to feet about 1.5 m, or hips to
/// head about 0.65 m without legs. A character already between 0.4 and 4 m
/// tall keeps its size (a chibi stays small).
fn size_fix(json: &Value, bones: &HashMap<&'static str, usize>, no_legs: bool) -> f32 {
    let world = world_matrices(json);
    let y = |bone: &str| bones.get(bone).and_then(|&n| world.get(n)).map(|m| m.w_axis.y);
    let height = if no_legs {
        y("head").zip(y("hips")).map(|(h, p)| (h - p).abs() * 1.5 / 0.65)
    } else {
        let feet = ["leftFoot", "rightFoot", "leftLowerLeg", "rightLowerLeg"].iter().filter_map(|b| y(b)).fold(f32::INFINITY, f32::min);
        y("head").filter(|_| feet.is_finite()).map(|h| (h - feet).abs())
    };
    match height {
        Some(h) if h.is_finite() && h > 0.0 && !(0.4..=4.0).contains(&h) => 1.5 / h,
        _ => 1.0,
    }
}

/// Puts the scene's top nodes under a new node of that scale.
fn wrap_in_scale(json: &mut Value, scale: f32) {
    let scene = json["scene"].as_u64().unwrap_or(0) as usize;
    let tops = json["scenes"][scene]["nodes"].clone();
    let Some(nodes) = json["nodes"].as_array_mut() else { return };
    let index = nodes.len();
    nodes.push(json!({ "name": "Snapera size", "scale": [scale, scale, scale], "children": tops }));
    if json["scenes"][scene].is_object() {
        json["scenes"][scene]["nodes"] = json!([index]);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Left,
    Right,
}

/// A bone name in parts: lower case, split at anything that isn't a letter
/// or digit, at lower-to-upper case and at letter-to-digit changes
/// ("mixamorig:LeftHandThumb1" → mixamorig, left, hand, thumb, 1), with the
/// side taken out.
fn parts(name: &str) -> (Vec<String>, Option<Side>) {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut last: Option<char> = None;
    for c in name.chars() {
        let split = match last {
            None => false,
            Some(p) => {
                !c.is_ascii_alphanumeric()
                    || (p.is_ascii_lowercase() && c.is_ascii_uppercase())
                    || (p.is_ascii_alphabetic() != c.is_ascii_alphabetic() && c.is_ascii_alphanumeric() && p.is_ascii_alphanumeric())
            }
        };
        if split && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if c.is_ascii_alphanumeric() {
            word.push(c.to_ascii_lowercase());
        }
        last = Some(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    // Whatever an exporter put in front.
    const NOISE: [&str; 14] =
        ["mixamorig", "mixamo", "bip", "bip01", "bip001", "def", "org", "mch", "j", "armature", "jnt", "joint", "bone", "cc"];
    let mut side = None;
    let mut kept = Vec::new();
    for w in words {
        match w.as_str() {
            "left" | "l" | "lf" => side = Some(Side::Left),
            "right" | "r" | "rt" => side = Some(Side::Right),
            // VRoid's "J_Bip_C_Hips": C for centre.
            "c" => {}
            w if NOISE.contains(&w) => {}
            _ => kept.push(w),
        }
    }
    // 3ds Max's "Bip01 Pelvis": the number left in front.
    while kept.first().is_some_and(|w| w.chars().all(|c| c.is_ascii_digit())) {
        kept.remove(0);
    }
    // Glued sides: "lhand", "upperarml", "handl".
    if side.is_none()
        && let Some(first) = kept.first().cloned()
    {
        for (glue, s) in [("left", Side::Left), ("right", Side::Right)] {
            if let Some(rest) = first.strip_prefix(glue)
                && !rest.is_empty()
            {
                kept[0] = rest.to_owned();
                side = Some(s);
            }
        }
    }
    (kept, side)
}

/// Helper bones that aren't part of the body.
fn helper(words: &[String]) -> bool {
    words.iter().any(|w| {
        matches!(
            w.as_str(),
            "end" | "tip" | "top" | "nub" | "twist" | "roll" | "ik" | "pole" | "target" | "ctrl" | "control" | "socket" | "attach" | "null"
        )
    })
}

/// The finger and its joint (1 to 3), from words like thumb, 1.
fn finger(words: &[String]) -> Option<(&'static str, usize)> {
    let which = words.iter().find_map(|w| match w.as_str() {
        "thumb" => Some("Thumb"),
        "index" | "pointer" => Some("Index"),
        "middle" | "mid" => Some("Middle"),
        "ring" => Some("Ring"),
        "little" | "pinky" | "pinkie" | "small" => Some("Little"),
        _ => None,
    })?;
    let joint = words.iter().filter_map(|w| w.parse::<usize>().ok()).next_back().unwrap_or(1);
    (1..=3).contains(&joint).then_some((which, joint))
}

/// What a bone is, apart from spine and leg words that need the whole
/// skeleton to decide. `knee_style`: the skeleton names knees (VRChat's
/// "Left leg" is the thigh); otherwise "leg" without "up" is the shin
/// (Mixamo's "LeftUpLeg", "LeftLeg").
fn bone_of(words: &[String], side: Option<Side>, knee_style: bool) -> Option<String> {
    if words.is_empty() || helper(words) {
        return None;
    }
    let has = |w: &str| words.iter().any(|x| x == w);
    let joined: String = words.concat();
    let sided = |bone: &str| -> Option<String> {
        side.map(|s| format!("{}{}", if s == Side::Left { "left" } else { "right" }, bone))
    };
    if let Some((f, joint)) = finger(words) {
        let part = match (f, joint) {
            ("Thumb", 1) => "Metacarpal",
            ("Thumb", 2) => "Proximal",
            ("Thumb", _) => "Distal",
            (_, 1) => "Proximal",
            (_, 2) => "Intermediate",
            _ => "Distal",
        };
        return sided(&format!("{f}{part}"));
    }
    let bone = match joined.as_str() {
        "hips" | "hip" | "pelvis" => return Some("hips".into()),
        "neck" | "neck1" | "neck01" => return Some("neck".into()),
        "head" => return Some("head".into()),
        "jaw" => return Some("jaw".into()),
        "eye" | "eyeball" => "Eye",
        "shoulder" | "clavicle" | "collar" => "Shoulder",
        "upperarm" | "uparm" | "arm" => "UpperArm",
        "forearm" | "lowerarm" | "elbow" => "LowerArm",
        "hand" | "wrist" | "fist" | "palm" => "Hand",
        "thigh" | "upleg" | "upperleg" => "UpperLeg",
        "calf" | "shin" | "lowerleg" | "knee" => "LowerLeg",
        "leg" if knee_style => "UpperLeg",
        "leg" => "LowerLeg",
        "foot" | "ankle" => "Foot",
        "toe" | "toes" | "toebase" | "ball" => "Toes",
        _ if has("forearm") || (has("lower") && has("arm")) => "LowerArm",
        _ if has("upper") && has("arm") => "UpperArm",
        _ if has("upper") && has("leg") => "UpperLeg",
        _ if has("lower") && has("leg") => "LowerLeg",
        _ => return None,
    };
    sided(bone)
}

/// Which node is each humanoid bone, by the skin's joint names.
fn humanoid(json: &Value) -> Result<HashMap<&'static str, usize>, String> {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut joints: Vec<usize> = json["skins"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["joints"].as_array().into_iter().flatten())
        .filter_map(|j| j.as_u64().map(|j| j as usize))
        .filter(|&j| j < nodes.len())
        .collect();
    joints.sort_unstable();
    joints.dedup();
    if joints.is_empty() {
        return Err("it has no skeleton (it isn't rigged)".into());
    }
    // Depth from the top, so the bone nearest the root wins a name.
    let mut parent = vec![None; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(c) = child.as_u64().map(|c| c as usize).filter(|&c| c < nodes.len()) {
                parent[c] = Some(i);
            }
        }
    }
    let depth = |mut i: usize| {
        let mut d = 0;
        while let Some(p) = parent[i] {
            i = p;
            d += 1;
            if d > nodes.len() {
                break;
            }
        }
        d
    };
    let named: Vec<(usize, Vec<String>, Option<Side>)> = joints
        .iter()
        .map(|&j| {
            let (words, side) = parts(nodes[j]["name"].as_str().unwrap_or(""));
            (j, words, side)
        })
        .collect();
    let knee_style = named.iter().any(|(_, w, _)| w.iter().any(|x| x == "knee"));
    let mut found: HashMap<&'static str, (usize, usize)> = HashMap::new();
    let mut spine: Vec<(usize, usize)> = Vec::new();
    for (node, words, side) in &named {
        let d = depth(*node);
        // The body between hips and neck, whatever it's called: sorted out
        // below by how far down the skeleton it sits.
        let torso = matches!(words.concat().as_str(), "abdomen" | "torso" | "chest" | "upperchest" | "belly" | "waist");
        if (torso || words.first().is_some_and(|w| w == "spine")) && !helper(words) && side.is_none() {
            spine.push((d, *node));
            continue;
        }
        let Some(bone) = bone_of(words, *side, knee_style) else { continue };
        let Some(bone) = VRM_BONES.iter().find(|b| **b == bone) else { continue };
        let better = found.get(bone).is_none_or(|(old, _)| d < *old);
        if better {
            found.insert(bone, (d, *node));
        }
    }
    // The body, from the hips up: spine, chest, upper chest.
    spine.sort_unstable();
    for (slot, (_, n)) in ["spine", "chest", "upperChest"].into_iter().zip(spine) {
        found.insert(slot, (0, n));
    }
    let bones: HashMap<&'static str, usize> = found.into_iter().map(|(b, (_, n))| (b, n)).collect();
    let missing: Vec<&str> = REQUIRED.iter().copied().filter(|b| !bones.contains_key(b)).collect();
    if !missing.is_empty() {
        return Err(format!("its skeleton isn't one Snapera recognizes (no {})", missing.join(", ")));
    }
    Ok(bones)
}

/// Bones an avatar needs (legs are optional: a half-body character works).
const REQUIRED: [&str; 9] =
    ["hips", "spine", "head", "leftUpperArm", "leftLowerArm", "leftHand", "rightUpperArm", "rightLowerArm", "rightHand"];

const VRM_BONES: [&str; 55] = [
    "hips", "spine", "chest", "upperChest", "neck", "head", "leftEye", "rightEye", "jaw",
    "leftShoulder", "leftUpperArm", "leftLowerArm", "leftHand", "rightShoulder", "rightUpperArm", "rightLowerArm",
    "rightHand", "leftUpperLeg", "leftLowerLeg", "leftFoot", "leftToes", "rightUpperLeg", "rightLowerLeg", "rightFoot",
    "rightToes", "leftThumbMetacarpal", "leftThumbProximal", "leftThumbDistal", "leftIndexProximal",
    "leftIndexIntermediate", "leftIndexDistal", "leftMiddleProximal", "leftMiddleIntermediate", "leftMiddleDistal",
    "leftRingProximal", "leftRingIntermediate", "leftRingDistal", "leftLittleProximal", "leftLittleIntermediate",
    "leftLittleDistal", "rightThumbMetacarpal", "rightThumbProximal", "rightThumbDistal", "rightIndexProximal",
    "rightIndexIntermediate", "rightIndexDistal", "rightMiddleProximal", "rightMiddleIntermediate", "rightMiddleDistal",
    "rightRingProximal", "rightRingIntermediate", "rightRingDistal", "rightLittleProximal", "rightLittleIntermediate",
    "rightLittleDistal",
];

/// A face shape's VRM expression, by its name. Single letters only count
/// alone ("A" is the mouth; "...ia" isn't).
fn expression_of(name: &str) -> Option<&'static str> {
    let n: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    let exact = |list: &[&str]| list.iter().any(|w| n == *w);
    let ends = |list: &[&str]| list.iter().any(|w| n.ends_with(w));
    if ends(&["vrcvaa", "jawopen", "mouthopen", "fclmtha"]) || exact(&["a", "aa", "vaa"]) {
        Some("aa")
    } else if ends(&["vrcvih", "fclmthi"]) || exact(&["i", "ih", "vih"]) {
        Some("ih")
    } else if ends(&["vrcvou", "mouthfunnel", "fclmthu"]) || exact(&["u", "ou", "vou"]) {
        Some("ou")
    } else if ends(&["vrcve", "fclmthe"]) || exact(&["e", "ee", "ve"]) {
        Some("ee")
    } else if ends(&["vrcvoh", "mouthpucker", "fclmtho"]) || exact(&["o", "oh", "voh"]) {
        Some("oh")
    } else if ends(&["eyeblinkleft", "blinkleft", "vrcblinkleft", "winkleft", "fcleyeclosel"]) {
        Some("blinkLeft")
    } else if ends(&["eyeblinkright", "blinkright", "vrcblinkright", "winkright", "fcleyecloser"]) {
        Some("blinkRight")
    } else if ends(&["vrcblink", "eyesclosed", "eyeclose", "fcleyeclose", "blink"]) {
        Some("blink")
    } else {
        None
    }
}

/// Each found expression's face shapes, as (node, morph target index).
fn expressions(json: &Value) -> HashMap<String, Vec<(usize, usize)>> {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut out: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    for (mesh_index, mesh) in json["meshes"].as_array().into_iter().flatten().enumerate() {
        let names = mesh["extras"]["targetNames"].as_array().or(mesh["primitives"][0]["extras"]["targetNames"].as_array());
        for (morph, name) in names.into_iter().flatten().enumerate() {
            let Some(expression) = expression_of(name.as_str().unwrap_or("")) else { continue };
            for (i, node) in nodes.iter().enumerate() {
                if node["mesh"].as_u64() == Some(mesh_index as u64) {
                    out.entry(expression.to_owned()).or_default().push((i, morph));
                }
            }
        }
    }
    // Both eyes' blinks make a blink.
    if !out.contains_key("blink")
        && let (Some(l), Some(r)) = (out.get("blinkLeft"), out.get("blinkRight"))
    {
        let both = [l.clone(), r.clone()].concat();
        out.insert("blink".into(), both);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A skeleton of the given joint names, each the child of the one before
    /// (depth = order), one mesh with the given face shapes.
    fn character(bones: &[&str], shapes: &[&str]) -> Value {
        let mut nodes: Vec<Value> = bones
            .iter()
            .enumerate()
            .map(|(i, n)| {
                if i + 1 < bones.len() {
                    json!({ "name": n, "children": [i + 1] })
                } else {
                    json!({ "name": n })
                }
            })
            .collect();
        nodes.push(json!({ "name": "Body", "mesh": 0, "skin": 0 }));
        json!({
            "asset": { "version": "2.0" },
            "nodes": nodes,
            "skins": [{ "joints": (0..bones.len()).collect::<Vec<_>>() }],
            "meshes": [{ "extras": { "targetNames": shapes }, "primitives": [] }],
        })
    }

    fn glb(json: &Value) -> Vec<u8> {
        GlbDoc { json: json.clone(), bin: vec![0; 4] }.to_bytes()
    }

    const MIXAMO: [&str; 22] = [
        "mixamorig:Hips", "mixamorig:Spine", "mixamorig:Spine1", "mixamorig:Spine2", "mixamorig:Neck", "mixamorig:Head",
        "mixamorig:HeadTop_End", "mixamorig:LeftShoulder", "mixamorig:LeftArm", "mixamorig:LeftForeArm",
        "mixamorig:LeftHand", "mixamorig:LeftHandThumb1", "mixamorig:LeftHandIndex2", "mixamorig:RightShoulder",
        "mixamorig:RightArm", "mixamorig:RightForeArm", "mixamorig:RightHand", "mixamorig:LeftUpLeg", "mixamorig:LeftLeg",
        "mixamorig:LeftFoot", "mixamorig:LeftToeBase", "mixamorig:RightUpLeg",
    ];

    #[test]
    fn reads_a_mixamo_skeleton() {
        let bones = humanoid(&character(&MIXAMO, &[])).unwrap();
        let at = |b: &str| bones.get(b).copied();
        assert_eq!(at("hips"), Some(0));
        assert_eq!((at("spine"), at("chest"), at("upperChest")), (Some(1), Some(2), Some(3)));
        assert_eq!((at("neck"), at("head")), (Some(4), Some(5)));
        assert_eq!((at("leftUpperArm"), at("leftLowerArm"), at("leftHand")), (Some(8), Some(9), Some(10)));
        assert_eq!((at("leftThumbMetacarpal"), at("leftIndexIntermediate")), (Some(11), Some(12)));
        assert_eq!((at("leftUpperLeg"), at("leftLowerLeg"), at("leftFoot"), at("leftToes")), (Some(17), Some(18), Some(19), Some(20)));
        assert!(!bones.values().any(|&n| n == 6), "HeadTop_End is a helper");
    }

    #[test]
    fn reads_vrchat_unreal_and_blender_names() {
        let vrchat = ["Hips", "Spine", "Chest", "Neck", "Head", "Left shoulder", "Left arm", "Left elbow", "Left wrist",
            "Right shoulder", "Right arm", "Right elbow", "Right wrist", "Left leg", "Left knee", "Left ankle", "Thumb1_L"];
        let bones = humanoid(&character(&vrchat, &[])).unwrap();
        assert_eq!(bones["leftUpperLeg"], 13, "VRChat's leg is the thigh");
        assert_eq!((bones["leftLowerLeg"], bones["leftFoot"]), (14, 15));
        assert_eq!((bones["leftLowerArm"], bones["leftHand"]), (7, 8));
        assert_eq!(bones["leftThumbMetacarpal"], 16);
        let unreal = ["pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "head", "clavicle_l", "upperarm_l",
            "lowerarm_l", "hand_l", "upperarm_r", "lowerarm_r", "hand_r", "thigh_l", "calf_l", "foot_l", "index_01_l"];
        let bones = humanoid(&character(&unreal, &[])).unwrap();
        assert_eq!((bones["hips"], bones["chest"], bones["upperChest"], bones["neck"]), (0, 2, 3, 4));
        assert_eq!((bones["leftShoulder"], bones["leftUpperLeg"], bones["leftLowerLeg"]), (6, 13, 14));
        assert_eq!(bones["leftIndexProximal"], 16);
        let blender = ["Hips", "Spine", "Chest", "Neck", "Head", "UpperArm.L", "Forearm.L", "Hand.L", "UpperArm.R",
            "Forearm.R", "Hand.R", "Thigh.L", "Shin.L"];
        let bones = humanoid(&character(&blender, &[])).unwrap();
        assert_eq!((bones["leftUpperArm"], bones["rightHand"], bones["leftLowerLeg"]), (5, 10, 12));
        let vroid = ["J_Bip_C_Hips", "J_Bip_C_Spine", "J_Bip_C_Chest", "J_Bip_C_Neck", "J_Bip_C_Head", "J_Bip_L_UpperArm",
            "J_Bip_L_LowerArm", "J_Bip_L_Hand", "J_Bip_R_UpperArm", "J_Bip_R_LowerArm", "J_Bip_R_Hand"];
        let bones = humanoid(&character(&vroid, &[])).unwrap();
        assert_eq!((bones["hips"], bones["head"], bones["rightLowerArm"]), (0, 4, 9));
    }

    #[test]
    fn makes_a_centimeter_character_person_sized() {
        // Hips at 100, head at 160, feet at 10: centimeters.
        let mut json = character(&["Hips", "Spine", "Head", "LeftArm", "LeftForeArm", "LeftHand", "RightArm", "RightForeArm", "RightHand", "LeftUpLeg", "LeftLeg", "LeftFoot"], &[]);
        json["nodes"][0]["translation"] = json!([0.0, 100.0, 0.0]);
        json["nodes"][2]["translation"] = json!([0.0, 60.0, 0.0]);
        json["nodes"][11]["translation"] = json!([0.0, -150.0, 0.0]);
        json["scenes"] = json!([{ "nodes": [0] }]);
        let (vrm, made) = to_vrm(&glb(&json), "Big", "").unwrap();
        assert!((made.scaled - 0.01).abs() < 0.001, "{}", made.scaled);
        let back = GlbDoc::parse(&vrm).unwrap();
        let top = back.json["scenes"][0]["nodes"][0].as_u64().unwrap() as usize;
        assert_eq!(back.json["nodes"][top]["children"], json!([0]));
        // A small character keeps its size.
        json["nodes"][0]["translation"] = json!([0.0, 0.5, 0.0]);
        json["nodes"][2]["translation"] = json!([0.0, 0.4, 0.0]);
        json["nodes"][11]["translation"] = json!([0.0, -0.5, 0.0]);
        assert_eq!(to_vrm(&glb(&json), "Chibi", "").unwrap().1.scaled, 1.0);
    }

    #[test]
    fn reads_quaternius_characters() {
        // As in Poly Pizza's "Adventurer" (Quaternius, CC0), 2026-11-27.
        let q = ["Root", "Body", "Hips", "Abdomen", "Torso", "Chest", "Neck", "Head", "Shoulder.L", "UpperArm.L",
            "LowerArm.L", "Wrist.L", "Index1.L", "Index4.L", "Thumb1.L", "Shoulder.R", "UpperArm.R", "LowerArm.R",
            "Fist.R", "UpperLeg.L", "LowerLeg.L", "Foot.L", "PoleTarget.L"];
        let bones = humanoid(&character(&q, &[])).unwrap();
        assert_eq!((bones["hips"], bones["spine"], bones["chest"], bones["upperChest"]), (2, 3, 4, 5));
        assert_eq!((bones["leftHand"], bones["rightHand"]), (11, 18));
        assert_eq!((bones["leftIndexProximal"], bones["leftThumbMetacarpal"]), (12, 14));
        assert!(!bones.values().any(|&n| n == 13 || n == 22), "Index4 and the pole target aren't bones");
        assert_eq!((bones["leftUpperLeg"], bones["leftLowerLeg"], bones["leftFoot"]), (19, 20, 21));
    }

    /// Real characters: `SNAPERA_GLB_SAMPLES=<folder of .glb> cargo test
    /// -- --ignored real_characters --nocapture` (writes `<name>.vrm`
    /// beside each).
    #[test]
    #[ignore]
    fn real_characters() {
        let dir = std::path::PathBuf::from(std::env::var("SNAPERA_GLB_SAMPLES").expect("SNAPERA_GLB_SAMPLES"));
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "glb") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            match to_vrm(&bytes, "Test", "") {
                Ok((vrm, made)) => {
                    println!("{}: {made:?}", path.display());
                    std::fs::write(path.with_extension("vrm"), vrm).unwrap();
                }
                Err(why) => println!("{}: {why}", path.display()),
            }
        }
    }

    #[test]
    fn refuses_what_isnt_a_rigged_humanoid() {
        let mut no_skin = character(&MIXAMO, &[]);
        no_skin["skins"] = json!([]);
        assert!(humanoid(&no_skin).unwrap_err().contains("isn't rigged"));
        let tail = ["Root", "Tail1", "Tail2"];
        assert!(humanoid(&character(&tail, &[])).unwrap_err().contains("no hips"));
    }

    #[test]
    fn finds_face_shapes_by_name() {
        assert_eq!(expression_of("vrc.v_aa"), Some("aa"));
        assert_eq!(expression_of("blendShape1.jawOpen"), Some("aa"));
        assert_eq!(expression_of("A"), Some("aa"));
        assert_eq!(expression_of("Fcl_MTH_O"), Some("oh"));
        assert_eq!(expression_of("eyeBlinkLeft"), Some("blinkLeft"));
        assert_eq!(expression_of("vrc.blink"), Some("blink"));
        assert_eq!(expression_of("Pizza"), None, "only a lone A is the mouth");
        let json = character(&MIXAMO, &["Basis", "eyeBlinkLeft", "eyeBlinkRight", "jawOpen"]);
        let found = expressions(&json);
        let body = MIXAMO.len();
        assert_eq!(found["aa"], vec![(body, 3)]);
        assert_eq!(found["blink"], vec![(body, 1), (body, 2)], "both eyes make a blink");
    }

    #[test]
    fn writes_a_vrm_snapera_reads() {
        let json = character(&MIXAMO, &["jawOpen", "eyeBlinkLeft", "eyeBlinkRight"]);
        let (vrm, made) = to_vrm(&glb(&json), "Robot", "Maker").unwrap();
        assert!(made.bones >= 18 && made.expressions.contains(&"aa".to_owned()));
        assert!(!made.no_legs);
        let back = GlbDoc::parse(&vrm).unwrap();
        let ext = &back.json["extensions"]["VRMC_vrm"];
        assert_eq!(ext["humanoid"]["humanBones"]["hips"]["node"], 0);
        assert_eq!(ext["expressions"]["preset"]["aa"]["morphTargetBinds"][0]["index"], 0);
        assert!(back.json["extensionsUsed"].as_array().unwrap().contains(&json!("VRMC_vrm")));
        assert_eq!(crate::avatar::classify_json(&serde_json::to_vec(&back.json).unwrap()), Some(true));
        // Already a VRM: refused, so it's added as it is.
        assert!(to_vrm(&vrm, "Robot", "").is_err());
    }
}
