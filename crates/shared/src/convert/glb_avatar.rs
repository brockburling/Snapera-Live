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

use bevy_math::{Mat4, Quat, Vec3};
use serde_json::{Value, json};
use crate::edits::GlbDoc;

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
    /// Bones an avatar should have that weren't found (made anyway): those
    /// parts don't move.
    pub missing: Vec<String>,
    /// How many of its parts sway (hair, tails: see `sway`).
    pub sways: usize,
    /// Some face shapes were found by what they move, not by name.
    pub guessed: bool,
}

/// A `.gltf` file with the files beside it (its `.bin` and its textures),
/// as one binary glTF: what Sketchfab's "glTF" download unpacks to. A
/// texture that's missing is left blank instead of stopping everything.
pub fn gltf_to_glb(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let text = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut json: Value = serde_json::from_slice(&text).map_err(|e| format!("its .gltf file can't be read ({e})"))?;
    let folder = path.parent().unwrap_or(std::path::Path::new("."));
    // "%20" and the like, as links are written.
    let beside = |uri: &str| -> Option<std::path::PathBuf> {
        if uri.starts_with("data:") || uri.contains("..") {
            return None;
        }
        let mut name = Vec::new();
        let bytes = uri.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let hex = (bytes[i] == b'%').then(|| uri.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
            match hex {
                Some(b) => {
                    name.push(b);
                    i += 3;
                }
                None => {
                    name.push(bytes[i]);
                    i += 1;
                }
            }
        }
        Some(folder.join(String::from_utf8(name).ok()?))
    };
    let mut bin: Vec<u8> = Vec::new();
    let pad = |bin: &mut Vec<u8>| {
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
    };
    // Every buffer, one after the other, in one.
    let mut starts = Vec::new();
    for buffer in json["buffers"].as_array().cloned().unwrap_or_default() {
        let uri = buffer["uri"].as_str().ok_or("it keeps its data in a way Snapera can't read")?;
        let file = beside(uri).ok_or("it keeps its data in a way Snapera can't read")?;
        let data = std::fs::read(&file)
            .map_err(|_| format!("\"{}\" isn't beside it: keep the .gltf with the files it was downloaded with", file.file_name().unwrap_or_default().to_string_lossy()))?;
        pad(&mut bin);
        starts.push(bin.len());
        bin.extend_from_slice(&data);
    }
    let mut views = json["bufferViews"].as_array().cloned().unwrap_or_default();
    for view in &mut views {
        let buffer = view["buffer"].as_u64().unwrap_or(0) as usize;
        let start = starts.get(buffer).copied().ok_or("its .gltf file doesn't add up")?;
        view["byteOffset"] = json!(start as u64 + view["byteOffset"].as_u64().unwrap_or(0));
        view["buffer"] = json!(0);
    }
    // Textures move inside too.
    // (A white 1 by 1 PNG.)
    #[rustfmt::skip]
    const BLANK_PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 94, 99, 248, 255, 255, 255, 127, 0, 9, 251, 3, 253, 150, 25, 165, 5, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    if let Some(images) = json["images"].as_array_mut() {
        for image in images {
            let Some(uri) = image["uri"].as_str().map(str::to_owned) else { continue };
            let data = beside(&uri).and_then(|file| std::fs::read(file).ok()).unwrap_or_else(|| BLANK_PNG.to_vec());
            let mime = if data.starts_with(&[0xFF, 0xD8]) { "image/jpeg" } else { "image/png" };
            pad(&mut bin);
            views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": data.len() }));
            bin.extend_from_slice(&data);
            *image = json!({ "bufferView": views.len() - 1, "mimeType": mime, "name": image["name"].clone() });
        }
    }
    pad(&mut bin);
    if bin.len() > u32::MAX as usize - (1 << 24) {
        return Err("it's too big (over 4 GB)".into());
    }
    json["bufferViews"] = Value::Array(views);
    json["buffers"] = json!([{ "byteLength": bin.len() }]);
    Ok(GlbDoc { json, bin }.to_bytes())
}

/// What a mesh may carry for the avatar loader to take it: with anything
/// else (Sketchfab's files have up to ten sets of texture coordinates) it
/// drops the whole part, and the character isn't there.
const KNOWN_ATTRIBUTES: [&str; 8] = ["POSITION", "NORMAL", "TANGENT", "TEXCOORD_0", "TEXCOORD_1", "COLOR_0", "JOINTS_0", "WEIGHTS_0"];

/// Makes a character's file one the avatar loader shows: mesh data it
/// doesn't know is left out, and materials written the older way
/// ("specular-glossiness": a color and its texture as `diffuse`) get the
/// same as a base color, which is what's drawn.
fn tidy_for_loading(json: &mut Value) {
    for mesh in json["meshes"].as_array_mut().into_iter().flatten() {
        for primitive in mesh["primitives"].as_array_mut().into_iter().flatten() {
            if let Some(attributes) = primitive["attributes"].as_object_mut() {
                attributes.retain(|name, _| KNOWN_ATTRIBUTES.contains(&name.as_str()));
            }
            for target in primitive.get_mut("targets").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some(target) = target.as_object_mut() {
                    target.retain(|name, _| ["POSITION", "NORMAL", "TANGENT"].contains(&name.as_str()));
                }
            }
        }
    }
    mark_decals(json);
    for material in json["materials"].as_array_mut().into_iter().flatten() {
        let old = material["extensions"]["KHR_materials_pbrSpecularGlossiness"].clone();
        if old.is_null() || !material["pbrMetallicRoughness"].is_null() {
            continue;
        }
        let mut pbr = serde_json::json!({ "metallicFactor": 0.0, "roughnessFactor": 1.0 });
        if !old["diffuseFactor"].is_null() {
            pbr["baseColorFactor"] = old["diffuseFactor"].clone();
        }
        if !old["diffuseTexture"].is_null() {
            pbr["baseColorTexture"] = old["diffuseTexture"].clone();
        }
        if let Some(gloss) = old["glossinessFactor"].as_f64() {
            pbr["roughnessFactor"] = (1.0 - gloss).clamp(0.0, 1.0).into();
        }
        material["pbrMetallicRoughness"] = pbr;
    }
}

/// The most memory unnamed face shapes may take on the graphics card.
const MOST_UNNAMED_SHAPE_BYTES: u64 = 768 << 20;

/// About what a file's face shapes take on the graphics card: for every
/// point of a mesh and every shape, where it moves to, its normal and its
/// tangent.
/// Marks the materials that are decals: see-through, and only on small
/// pieces (a face's painted eyes, a lens), next to a body many times
/// their size. The loader draws those a little nearer (`avatar::lift_decals`).
fn mark_decals(json: &mut Value) {
    const SMALL: u64 = 1500;
    let count = |primitive: &Value| primitive["attributes"]["POSITION"].as_u64().and_then(|a| json["accessors"][a as usize]["count"].as_u64()).unwrap_or(0);
    let mut most = 0;
    let mut of_material: HashMap<usize, u64> = HashMap::new();
    for primitive in json["meshes"].as_array().into_iter().flatten().flat_map(|m| m["primitives"].as_array().into_iter().flatten()) {
        let vertices = count(primitive);
        most = most.max(vertices);
        if let Some(material) = primitive["material"].as_u64() {
            *of_material.entry(material as usize).or_default() += vertices;
        }
    }
    let decals: Vec<usize> = of_material
        .into_iter()
        .filter(|(material, vertices)| json["materials"][*material]["alphaMode"].as_str() == Some("BLEND") && *vertices <= SMALL && *vertices * 8 <= most)
        .map(|(material, _)| material)
        .collect();
    for material in decals {
        json["materials"][material]["extras"][crate::convert::import::DECAL_MARK] = true.into();
    }
}

fn shape_bytes(json: &Value) -> u64 {
    let mut bytes = 0;
    for mesh in json["meshes"].as_array().into_iter().flatten() {
        for primitive in mesh["primitives"].as_array().into_iter().flatten() {
            let shapes = primitive["targets"].as_array().map_or(0, Vec::len) as u64;
            let points = primitive["attributes"]["POSITION"].as_u64().and_then(|a| json["accessors"][a as usize]["count"].as_u64()).unwrap_or(0);
            bytes += shapes * points * 48;
        }
    }
    bytes
}

/// The VRM file made from a rigged .glb character.
#[cfg(test)]
pub fn to_vrm(glb: &[u8], name: &str, author: &str) -> Result<(Vec<u8>, Made), String> {
    to_vrm_with(glb, name, author, false)
}

/// How a refusal reads when the skeleton has a body and a head but not
/// every bone an avatar should have: it can be made anyway (`anyway`).
pub const MISSING_BONES: &str = "its skeleton isn't one Snapera recognizes";

/// [`to_vrm`]; `anyway`: also when some of the arms' bones weren't found
/// (those parts won't move). The hips and the head it must have.
pub fn to_vrm_with(glb: &[u8], name: &str, author: &str, anyway: bool) -> Result<(Vec<u8>, Made), String> {
    let mut doc = GlbDoc::parse(glb)?;
    let ext = &doc.json["extensions"];
    if !ext["VRMC_vrm"].is_null() || !ext["VRM"].is_null() {
        return Err("it's already a VRM avatar (add it as one)".into());
    }
    let mut bones = found_bones(&doc.json)?;
    // Its eyes, where the file says which bones they are (a Unity
    // package's own settings, see `unity_package::extras`).
    let said = doc.json["extras"]["snapera"]["eyes"].clone();
    for (bone, side) in [("leftEye", "left"), ("rightEye", "right")] {
        if let Some(node) = said[side].as_str().and_then(|name| doc.json["nodes"].as_array()?.iter().position(|n| n["name"].as_str() == Some(name))) {
            bones.insert(bone, node);
        }
    }
    let missing = missing_bones(&bones);
    if !missing.is_empty() && !(anyway && bones.contains_key("hips") && bones.contains_key("head")) {
        return Err(format!("{MISSING_BONES} (no {})", missing.join(", ")));
    }
    tidy_for_loading(&mut doc.json);
    let world = world_matrices(&doc.json);
    crate::convert::decals::stick(&mut doc, &world);
    let mut expressions = expressions(&doc.json);
    // No mouth or no blink among the names: found by what the shapes move.
    let mut guessed = false;
    if !expressions.contains_key("aa") || !(expressions.contains_key("blink") || expressions.contains_key("blinkLeft")) {
        let eyes = bones.get("leftEye").copied().zip(bones.get("rightEye").copied());
        for (name, binds) in crate::convert::face_guess::guess(&doc, &world, eyes) {
            // A smile and the brows aren't VRM expressions here: the app
            // knows them by their shapes' names (`rig::named_shape`), so
            // the shapes found are given names it knows.
            let known_as = match name.as_str() {
                "smile" => Some("mouthSmileLeft"),
                "browUp" => Some("eyeBrowUp"),
                "browDown" => Some("eyeBrowDown"),
                _ => None,
            };
            if let Some(known_as) = known_as {
                for (node, morph) in binds {
                    let Some(mesh) = doc.json["nodes"][node]["mesh"].as_u64().map(|m| m as usize) else { continue };
                    let count = doc.json["meshes"][mesh]["primitives"][0]["targets"].as_array().map_or(0, Vec::len);
                    let mesh = &mut doc.json["meshes"][mesh];
                    if !mesh["extras"]["targetNames"].is_array() {
                        mesh["extras"]["targetNames"] = (1..=count).map(|i| format!("Shape {i}")).collect::<Vec<_>>().into();
                    }
                    if morph < count {
                        mesh["extras"]["targetNames"][morph] = known_as.into();
                        guessed = true;
                    }
                }
                continue;
            }
            if !expressions.contains_key(&name) {
                expressions.insert(name, binds);
                guessed = true;
            }
        }
    }
    // Face shapes none of which could be told apart by name (Sketchfab
    // drops the names) are kept: which is the blink and which the mouth
    // can be chosen by eye in the app (see `faceshapes`). Unless there are
    // so many, on so detailed a character, that they'd take the graphics
    // card's memory for what may be nothing: then they're left out.
    if expressions.is_empty() && shape_bytes(&doc.json) > MOST_UNNAMED_SHAPE_BYTES {
        for mesh in doc.json["meshes"].as_array_mut().into_iter().flatten() {
            if let Some(mesh) = mesh.as_object_mut() {
                mesh.remove("weights");
                for primitive in mesh.get_mut("primitives").and_then(Value::as_array_mut).into_iter().flatten() {
                    if let Some(primitive) = primitive.as_object_mut() {
                        primitive.remove("targets");
                    }
                }
            }
        }
        for node in doc.json["nodes"].as_array_mut().into_iter().flatten() {
            if let Some(node) = node.as_object_mut() {
                node.remove("weights");
            }
        }
    }
    let no_legs = !bones.contains_key("leftUpperLeg") || !bones.contains_key("rightUpperLeg");
    straighten(&mut doc.json, &bones);
    // What sways: said by the file already (an MMD model's), or worked out
    // from the bones' names.
    let own: std::collections::HashSet<usize> = bones.values().copied().collect();
    let swaying = crate::convert::sway::by_name(&doc.json, &own);
    crate::convert::sway::add_springs(&mut doc.json, &swaying);
    let sways = doc.json["extensions"]["VRMC_springBone"]["springs"].as_array().map_or(0, Vec::len);
    let scaled = size_fix(&doc.json, &bones, no_legs);
    if scaled != 1.0 {
        wrap_in_scale(&mut doc.json, scaled);
    }
    let made = Made { bones: bones.len(), expressions: expressions.keys().cloned().collect(), no_legs, scaled, missing: missing.iter().map(|b| (*b).to_owned()).collect(), sways, guessed };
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
    let mut vrm = vrm;
    // How far its eyes turn, where the file says (else the app's own).
    let degrees = |way: &str| said[way].as_f64().filter(|d| *d > 0.5 && *d < 90.0);
    if degrees("across").is_some() || degrees("up").is_some() || degrees("down").is_some() {
        let map = |d: Option<f64>| json!({ "inputMaxValue": 90.0, "outputScale": d.unwrap_or(10.0) });
        vrm["lookAt"] = json!({
            "type": "bone",
            "rangeMapHorizontalInner": map(degrees("across")),
            "rangeMapHorizontalOuter": map(degrees("across")),
            "rangeMapVerticalDown": map(degrees("down")),
            "rangeMapVerticalUp": map(degrees("up")),
        });
    }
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
pub fn world_matrices(json: &Value) -> Vec<Mat4> {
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
/// head about 0.65 m without legs. A character already between 0.4 and 2.6 m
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
        Some(h) if h.is_finite() && h > 0.0 && !(0.4..=2.6).contains(&h) => 1.5 / h,
        _ => 1.0,
    }
}

/// Puts the limbs the way a VRM avatar has them at rest (a T-pose): arms
/// straight out to the sides, legs straight down. Many characters are
/// built with their arms down or half down; the app's poses lower the
/// arms from straight out, so such a character's arms ended up folded
/// behind its back. Each bone is turned, from the shoulder and hip out, so
/// it points along its limb's line; the mesh follows its bones. Returns
/// how many bones were turned.
fn straighten(json: &mut Value, bones: &HashMap<&'static str, usize>) -> usize {
    let mut parent: Vec<Option<usize>> = vec![None; json["nodes"].as_array().map_or(0, Vec::len)];
    for (i, node) in json["nodes"].as_array().into_iter().flatten().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(c) = child.as_u64().map(|c| c as usize).filter(|&c| c < parent.len()) {
                parent[c] = Some(i);
            }
        }
    }
    let at = |world: &[Mat4], bone: &str| bones.get(bone).and_then(|&n| world.get(n)).map(|m| m.w_axis.truncate());
    let world = world_matrices(json);
    let Some(hips) = at(&world, "hips") else { return 0 };
    let mut turned = 0;
    for side in ["left", "right"] {
        let name = |bone: &str| format!("{side}{bone}");
        // Which way is out to this side: where its arm already is.
        let Some(out) = at(&world, &name("UpperArm")).map(|p| Vec3::X * (p.x - hips.x).signum()) else { continue };
        let finger = ["MiddleProximal", "IndexProximal", "RingProximal"].into_iter().map(name).find(|b| bones.contains_key(b.as_str()));
        let mut chain: Vec<(String, String, Vec3)> = vec![
            (name("UpperArm"), name("LowerArm"), out),
            (name("LowerArm"), name("Hand"), out),
            (name("UpperLeg"), name("LowerLeg"), Vec3::NEG_Y),
            (name("LowerLeg"), name("Foot"), Vec3::NEG_Y),
        ];
        if let Some(finger) = finger {
            chain.insert(2, (name("Hand"), finger, out));
        }
        for (bone, next, toward) in chain {
            // (Afresh each time: turning a bone moves everything below it.)
            let world = world_matrices(json);
            let (Some(from), Some(to), Some(&node)) = (at(&world, &bone), at(&world, &next), bones.get(bone.as_str())) else { continue };
            let Some(now) = (to - from).try_normalize() else { continue };
            // Close enough is left alone (most T-poses aren't exact).
            if now.angle_between(toward) < 4f32.to_radians() {
                continue;
            }
            let turn = Quat::from_rotation_arc(now, toward);
            let above = parent.get(node).copied().flatten().and_then(|p| world.get(p)).copied().unwrap_or(Mat4::IDENTITY);
            let (_, above_turn, _) = above.to_scale_rotation_translation();
            let (scale, own, place) = above.inverse().mul_mat4(&world[node]).to_scale_rotation_translation();
            let own = (above_turn.inverse() * turn * above_turn * own).normalize();
            let Some(n) = json["nodes"][node].as_object_mut() else { continue };
            n.remove("matrix");
            n.insert("translation".into(), json!(place.to_array()));
            n.insert("rotation".into(), json!(own.to_array()));
            n.insert("scale".into(), json!(scale.to_array()));
            turned += 1;
        }
    }
    turned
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
    const NOISE: [&str; 15] =
        ["mixamorig", "mixamo", "bip", "bip01", "bip001", "def", "org", "mch", "j", "armature", "jnt", "joint", "bone", "cc", "base"];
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
    // (Character Creator names toes like fingers: "L_PinkyToe1".)
    if has("toe") && finger(words).is_some() {
        return None;
    }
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
        // ("bip_hip_L": a hip with a side is the top of that leg.)
        "hip" if side.is_some() => "UpperLeg",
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
#[cfg(test)]
fn humanoid(json: &Value) -> Result<HashMap<&'static str, usize>, String> {
    let bones = found_bones(json)?;
    let missing = missing_bones(&bones);
    if !missing.is_empty() {
        return Err(format!("{MISSING_BONES} (no {})", missing.join(", ")));
    }
    Ok(bones)
}

/// The bones an avatar needs that aren't among those found.
fn missing_bones(bones: &HashMap<&'static str, usize>) -> Vec<&'static str> {
    REQUIRED.iter().copied().filter(|b| !bones.contains_key(b)).collect()
}

/// The skeleton's bones that could be told by their names, whichever.
pub fn found_bones(json: &Value) -> Result<HashMap<&'static str, usize>, String> {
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
    // Sketchfab's own files number every bone at the end of its name
    // ("Base_LeftArm_031"): when nearly all of them have such a number,
    // it isn't part of the name.
    let name_of = |j: usize| nodes[j]["name"].as_str().unwrap_or("");
    fn numbered(name: &str) -> Option<&str> {
        let (front, n) = name.rsplit_once('_')?;
        (!front.is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).then_some(front)
    }
    let all_numbered = joints.iter().filter(|&&j| numbered(name_of(j)).is_some()).count() * 10 >= joints.len() * 8;
    let named: Vec<(usize, Vec<String>, Option<Side>)> = joints
        .iter()
        .map(|&j| {
            let name = name_of(j);
            let name = if all_numbered { numbered(name).unwrap_or(name) } else { name };
            let (words, side) = parts(name);
            (j, words, side)
        })
        .collect();
    // Fingers counted from 0 ("index_0", "index_1", "index_2") are the same
    // three joints as ones counted from 1.
    let is_finger = |w: &[String]| w.iter().any(|x| ["thumb", "index", "pointer", "middle", "mid", "ring", "little", "pinky", "pinkie"].contains(&x.as_str()));
    let last_number = |w: &[String]| w.iter().rposition(|x| x.parse::<usize>().is_ok());
    let from_zero = named.iter().any(|(_, w, _)| is_finger(w) && last_number(w).is_some_and(|at| w[at].parse::<usize>() == Ok(0)));
    let named: Vec<(usize, Vec<String>, Option<Side>)> = named
        .into_iter()
        .map(|(j, mut w, side)| {
            if from_zero
                && is_finger(&w)
                && let Some(at) = last_number(&w)
                && let Ok(n) = w[at].parse::<usize>()
            {
                w[at] = (n + 1).to_string();
            }
            (j, w, side)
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
    Ok(found.into_iter().map(|(b, (_, n))| (b, n)).collect())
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
pub fn expression_of(name: &str) -> Option<&'static str> {
    let n: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    let exact = |list: &[&str]| list.iter().any(|w| n == *w);
    let ends = |list: &[&str]| list.iter().any(|w| n.ends_with(w));
    // "talk (a)", "mouth_o", "vowel E": a word for speaking and one vowel.
    let spoken = ["talk", "mouth", "vowel", "viseme", "say", "speak", "lip", "lips"].iter().find_map(|w| n.strip_prefix(w));
    if let Some(vowel) = spoken {
        match vowel {
            "a" | "aa" | "ah" => return Some("aa"),
            "i" | "ih" => return Some("ih"),
            "u" | "ou" => return Some("ou"),
            "e" | "ee" | "eh" => return Some("ee"),
            "o" | "oh" => return Some("oh"),
            _ => {}
        }
    }
    // (A lone "wink" is the only way such a face closes an eye.)
    if n == "wink" {
        return Some("blink");
    }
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
        // One shape of a mesh for each expression: a face with two named
        // for the same sound (VRChat's "vrc.v_aa" and a "mouth_a" beside
        // it) would open its mouth twice as far. VRChat's own names win,
        // then the first.
        let mut of_mesh: Vec<(&'static str, usize, bool)> = Vec::new();
        for (morph, name) in names.into_iter().flatten().enumerate() {
            let name = name.as_str().unwrap_or("");
            let Some(expression) = expression_of(name) else { continue };
            let vrchats = name.to_lowercase().starts_with("vrc");
            match of_mesh.iter_mut().find(|(e, _, _)| *e == expression) {
                Some(had) if vrchats && !had.2 => *had = (expression, morph, true),
                Some(_) => {}
                None => of_mesh.push((expression, morph, vrchats)),
            }
        }
        for (expression, morph, _) in of_mesh {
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

    #[test]
    fn reckons_what_face_shapes_take() {
        let json = serde_json::json!({
            "accessors": [{ "count": 1000 }],
            "meshes": [{ "primitives": [
                { "attributes": { "POSITION": 0 }, "targets": [{}, {}] },
                { "attributes": { "POSITION": 0 } },
            ] }],
        });
        assert_eq!(shape_bytes(&json), 2 * 1000 * 48);
    }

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
    fn reads_bones_sketchfab_has_numbered() {
        let names = ["_rootJoint", "Base_Reference_01", "Base_Hips_02", "Base_LeftUpLeg_06", "Base_LeftLeg_07", "Base_LeftFoot_08",
            "Base_LeftToeBase_09", "Base_Spine_013", "Base_Spine1_014", "Base_CapeLeft1_015", "Base_LeftShoulder_030",
            "Base_LeftArm_031", "Base_LeftForeArm_032", "Base_LeftHand_033", "Base_LeftHandIndex1_034", "Base_LeftHandIndex2_035",
            "Base_LeftHandThumb1_038", "Base_Neck_041", "Base_Head_042", "VFX_Socket_Eye_L_044", "Base_RightArm_046",
            "Base_RightForeArm_047", "Base_RightHand_048"];
        let bones = humanoid(&character(&names, &[])).unwrap();
        let at = |b: &str| bones.get(b).copied();
        assert_eq!((at("hips"), at("spine"), at("chest"), at("neck"), at("head")), (Some(2), Some(7), Some(8), Some(17), Some(18)));
        assert_eq!((at("leftUpperArm"), at("leftLowerArm"), at("leftHand")), (Some(11), Some(12), Some(13)));
        assert_eq!((at("leftUpperLeg"), at("leftLowerLeg"), at("leftToes")), (Some(3), Some(4), Some(6)));
        assert_eq!((at("leftIndexProximal"), at("leftIndexIntermediate"), at("leftThumbMetacarpal")), (Some(14), Some(15), Some(16)));
        assert_eq!(at("leftEye"), None, "a socket is a helper");
    }

    #[test]
    fn reads_character_creator_bones() {
        let names = ["CC_Base_BoneRoot_114", "CC_Base_Hip_113", "CC_Base_Pelvis_32", "CC_Base_L_Thigh_16", "CC_Base_L_Calf_13",
            "CC_Base_L_Foot_9", "CC_Base_L_ToeBase_8", "CC_Base_L_PinkyToe1_3", "CC_Base_L_KneeShareBone_12", "CC_Base_Waist_112",
            "CC_Base_Spine01_111", "CC_Base_Spine02_110", "CC_Base_NeckTwist01_57", "CC_Base_Head_55", "CC_Base_L_Eye_39",
            "CC_Base_L_Clavicle_81", "CC_Base_L_Upperarm_80", "CC_Base_L_Forearm_77", "CC_Base_L_ForearmTwist01_59",
            "CC_Base_L_Hand_76", "CC_Base_L_Pinky1_63", "CC_Base_L_Mid2_68", "CC_Base_R_Upperarm_108", "CC_Base_R_Forearm_105",
            "CC_Base_R_Hand_104"];
        let bones = humanoid(&character(&names, &[])).unwrap();
        let at = |b: &str| bones.get(b).copied();
        assert_eq!((at("hips"), at("spine"), at("chest"), at("upperChest"), at("head")), (Some(1), Some(9), Some(10), Some(11), Some(13)));
        assert_eq!((at("leftUpperLeg"), at("leftLowerLeg"), at("leftFoot"), at("leftToes")), (Some(3), Some(4), Some(5), Some(6)));
        assert_eq!((at("leftShoulder"), at("leftUpperArm"), at("leftLowerArm"), at("leftHand")), (Some(15), Some(16), Some(17), Some(19)));
        assert_eq!(at("leftLittleProximal"), Some(20), "the hand's little finger, not the little toe");
        assert_eq!((at("leftMiddleIntermediate"), at("leftEye")), (Some(21), Some(14)));
    }

    #[test]
    fn packs_a_gltf_and_its_files_into_one() {
        let dir = std::env::temp_dir().join(format!("snapera-gltf-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        std::fs::write(dir.join("scene.bin"), [1u8, 2, 3, 4, 5, 6]).unwrap();
        std::fs::write(dir.join("textures").join("my skin.jpeg"), [0xFFu8, 0xD8, 0xFF, 9, 9]).unwrap();
        let gltf = json!({
            "asset": { "version": "2.0" },
            "buffers": [{ "byteLength": 6, "uri": "scene.bin" }],
            "bufferViews": [{ "buffer": 0, "byteOffset": 2, "byteLength": 4 }],
            "images": [{ "uri": "textures/my%20skin.jpeg" }, { "uri": "textures/gone.png" }],
        });
        std::fs::write(dir.join("scene.gltf"), serde_json::to_vec(&gltf).unwrap()).unwrap();
        let doc = GlbDoc::parse(&gltf_to_glb(&dir.join("scene.gltf")).unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(doc.json["buffers"].as_array().unwrap().len(), 1);
        assert_eq!(&doc.bin[2..6], &[3, 4, 5, 6]);
        let image = &doc.json["images"][0];
        assert_eq!(image["mimeType"], "image/jpeg");
        let view = &doc.json["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
        let at = view["byteOffset"].as_u64().unwrap() as usize;
        assert_eq!(&doc.bin[at..at + 5], &[0xFF, 0xD8, 0xFF, 9, 9]);
        // The missing texture is a blank picture, not an error.
        assert_eq!(doc.json["images"][1]["mimeType"], "image/png");
        let view = &doc.json["bufferViews"][doc.json["images"][1]["bufferView"].as_u64().unwrap() as usize];
        let (at, len) = (view["byteOffset"].as_u64().unwrap() as usize, view["byteLength"].as_u64().unwrap() as usize);
        assert_eq!(image::load_from_memory(&doc.bin[at..at + len]).unwrap().width(), 1);
        assert!(doc.json["images"][1]["uri"].is_null());
    }

    #[test]
    fn arms_built_down_are_put_straight_out() {
        // Hips, a left arm hanging down and a little forward, bent at the
        // elbow, under a node that scales everything (centimeters).
        let mut doc = json!({
            "scenes": [{ "nodes": [0] }],
            "nodes": [
                { "name": "Armature", "scale": [0.01, 0.01, 0.01], "children": [1] },
                { "name": "Hips", "translation": [0.0, 100.0, 0.0], "children": [2] },
                { "name": "LeftArm", "translation": [20.0, 40.0, 0.0], "rotation": [0.0, 0.0, 0.3826834, 0.9238795], "children": [3] },
                { "name": "LeftForeArm", "translation": [0.0, -25.0, 5.0], "rotation": [0.2588190, 0.0, 0.0, 0.9659258], "children": [4] },
                { "name": "LeftHand", "translation": [0.0, -25.0, 0.0] },
            ],
        });
        let bones: HashMap<&'static str, usize> = [("hips", 1), ("leftUpperArm", 2), ("leftLowerArm", 3), ("leftHand", 4)].into();
        assert_eq!(straighten(&mut doc, &bones), 2);
        let world = world_matrices(&doc);
        let at = |n: usize| world[n].w_axis.truncate();
        // Shoulder where it was; elbow and wrist straight out to its side,
        // each bone as long as before.
        assert!(at(2).distance(Vec3::new(0.2, 1.4, 0.0)) < 1e-4);
        let upper = (25.0f32 * 25.0 + 5.0 * 5.0).sqrt() * 0.01;
        assert!(at(3).distance(at(2) + Vec3::X * upper) < 1e-4, "{:?}", at(3));
        assert!(at(4).distance(at(3) + Vec3::X * 0.25) < 1e-4, "{:?}", at(4));
        // Already straight: nothing more to turn.
        assert_eq!(straighten(&mut doc, &bones), 0);
    }

    #[test]
    fn reads_bones_with_hips_for_legs_and_fingers_from_zero() {
        let names = ["bip_pelvis", "bip_hip_L", "bip_knee_L", "bip_foot_L", "bip_toe_L", "bip_spine_0", "bip_spine_1", "bip_neck",
            "bip_head", "bip_collar_L", "bip_upperArm_L", "bip_lowerArm_L", "bip_hand_L", "bip_index_0_L", "bip_index_1_L",
            "bip_index_2_L", "bip_thumb_0_L", "bip_upperArm_R", "bip_lowerArm_R", "bip_hand_R"];
        let bones = humanoid(&character(&names, &[])).unwrap();
        let at = |b: &str| bones.get(b).copied();
        assert_eq!((at("hips"), at("leftUpperLeg"), at("leftLowerLeg"), at("leftFoot")), (Some(0), Some(1), Some(2), Some(3)));
        assert_eq!((at("leftIndexProximal"), at("leftIndexIntermediate"), at("leftIndexDistal")), (Some(13), Some(14), Some(15)));
        assert_eq!(at("leftThumbMetacarpal"), Some(16));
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
            let gltf = path.extension().is_some_and(|e| e == "gltf");
            if !gltf && path.extension().is_none_or(|e| e != "glb") {
                continue;
            }
            let bytes = if gltf { gltf_to_glb(&path).unwrap() } else { std::fs::read(&path).unwrap() };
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
    fn leaves_out_what_the_loader_cant_take() {
        let mut json = json!({
            "meshes": [{ "primitives": [{
                "attributes": { "POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_9": 2, "COLOR_1": 3, "JOINTS_0": 4, "JOINTS_1": 5 },
                "targets": [{ "POSITION": 6, "TEXCOORD_0": 7 }],
            }] }],
            "materials": [
                { "extensions": { "KHR_materials_pbrSpecularGlossiness": {
                    "diffuseFactor": [1.0, 0.5, 0.5, 1.0], "diffuseTexture": { "index": 0 }, "glossinessFactor": 0.25 } } },
                { "pbrMetallicRoughness": { "baseColorFactor": [0.0, 0.0, 0.0, 1.0] },
                  "extensions": { "KHR_materials_pbrSpecularGlossiness": { "diffuseFactor": [1.0, 1.0, 1.0, 1.0] } } },
            ],
        });
        tidy_for_loading(&mut json);
        let primitive = &json["meshes"][0]["primitives"][0];
        let mut kept: Vec<&String> = primitive["attributes"].as_object().unwrap().keys().collect();
        kept.sort();
        assert_eq!(kept, ["JOINTS_0", "POSITION", "TEXCOORD_0"]);
        assert_eq!(primitive["targets"][0], json!({ "POSITION": 6 }));
        // The older kind of material is drawn with its color and texture.
        let pbr = &json["materials"][0]["pbrMetallicRoughness"];
        assert_eq!(pbr["baseColorTexture"]["index"], 0);
        assert_eq!(pbr["baseColorFactor"][1], 0.5);
        assert_eq!((pbr["roughnessFactor"].as_f64(), pbr["metallicFactor"].as_f64()), (Some(0.75), Some(0.0)));
        // One that has a base color keeps it.
        assert_eq!(json["materials"][1]["pbrMetallicRoughness"]["baseColorFactor"][0], 0.0);
    }

    #[test]
    fn a_character_lacking_some_bones_can_be_made_anyway() {
        // No right hand: refused, saying so.
        let names: Vec<&str> = MIXAMO.iter().copied().filter(|n| *n != "mixamorig:RightHand").collect();
        let one_handed = glb(&character(&names, &[]));
        let why = to_vrm(&one_handed, "One", "").unwrap_err();
        assert!(why.contains(MISSING_BONES) && why.contains("no rightHand"), "{why}");
        // Asked for anyway: made, and it says what's missing.
        let (vrm, made) = to_vrm_with(&one_handed, "One", "", true).unwrap();
        assert_eq!(made.missing, ["rightHand"]);
        let back = GlbDoc::parse(&vrm).unwrap();
        let bones = &back.json["extensions"]["VRMC_vrm"]["humanoid"]["humanBones"];
        assert!(bones["rightHand"].is_null() && !bones["leftHand"].is_null());
        // A whole one lacks nothing.
        assert!(to_vrm_with(&glb(&character(&MIXAMO, &[])), "Whole", "", true).unwrap().1.missing.is_empty());
        // Without hips or a head there's nothing to make an avatar of.
        let tail = glb(&character(&["Root", "Tail1", "Tail2"], &[]));
        assert!(to_vrm_with(&tail, "Tail", "", true).is_err());
    }

    #[test]
    fn finds_face_shapes_by_name() {
        assert_eq!(expression_of("vrc.v_aa"), Some("aa"));
        assert_eq!((expression_of("talk (a)"), expression_of("talk (o)"), expression_of("Mouth_E")), (Some("aa"), Some("oh"), Some("ee")));
        assert_eq!((expression_of("wink"), expression_of("cute"), expression_of("mouthSmile")), (Some("blink"), None, None));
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
        // Two shapes for one sound: one is taken, VRChat's before another.
        let found = expressions(&character(&MIXAMO, &["mouth_a", "vrc.v_aa", "mouth_o"]));
        assert_eq!((found["aa"].clone(), found["oh"].clone()), (vec![(body, 1)], vec![(body, 2)]));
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
        assert_eq!(crate::convert::import::classify_json(&serde_json::to_vec(&back.json).unwrap()), Some(true));
        // Already a VRM: refused, so it's added as it is.
        assert!(to_vrm(&vrm, "Robot", "").is_err());
    }
}
