//! Finds where an avatar's eyes and mouth are, from its own expressions.
//!
//! A VRM's "Blink" expression moves the eyelid vertices and its "A" (aa)
//! expression moves the lips. The vertices those morph targets move mark the
//! eyes and mouth exactly, for any avatar shape, so the face cutouts can be
//! placed on them automatically.
//!
//! Positions are in the avatar file's scene space, which is the avatar root's
//! space in the app. No Bevy code here apart from math types.

use std::collections::HashMap;

use bevy::math::{Mat4, Quat, Vec3};
use serde_json::Value;

/// A spot on the avatar's face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    /// Center, in the avatar root's space.
    pub center: Vec3,
    /// Width across the face, in the avatar root's units.
    pub width: f32,
}

/// The avatar's eyes (its own left and right) and mouth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceAnchors {
    pub eye_left: Option<Anchor>,
    pub eye_right: Option<Anchor>,
    pub mouth: Option<Anchor>,
}

impl FaceAnchors {
    pub fn describe(&self) -> String {
        let eyes = self.eye_left.is_some() && self.eye_right.is_some();
        match (eyes, self.mouth.is_some()) {
            (true, true) => "Found the avatar's eyes and mouth".into(),
            (true, false) => "Found the avatar's eyes; no mouth shape to find the mouth".into(),
            (false, true) => "Found the avatar's mouth; no blink shape to find the eyes".into(),
            (false, false) => "Couldn't find the avatar's face".into(),
        }
    }
}

/// glTF accessor component type for 32-bit floats.
const FLOAT: u64 = 5126;

fn index(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok())
}

fn read_u32(bin: &[u8], at: usize, component: u64) -> Option<usize> {
    match component {
        5121 => bin.get(at).map(|b| usize::from(*b)),
        5123 => Some(usize::from(u16::from_le_bytes(
            bin.get(at..at + 2)?.try_into().ok()?,
        ))),
        5125 => usize::try_from(u32::from_le_bytes(bin.get(at..at + 4)?.try_into().ok()?)).ok(),
        _ => None,
    }
}

fn read_f32(bin: &[u8], at: usize) -> Option<f32> {
    Some(f32::from_le_bytes(bin.get(at..at + 4)?.try_into().ok()?))
}

/// Reads a float VEC3 accessor, including sparse accessors (common for
/// morph targets, which move only a few vertices).
fn read_vec3(json: &Value, bin: &[u8], accessor: usize) -> Option<Vec<Vec3>> {
    let acc = &json["accessors"][accessor];
    if acc["componentType"].as_u64()? != FLOAT || acc["type"].as_str()? != "VEC3" {
        return None;
    }
    let count = index(&acc["count"])?;
    let mut out = vec![Vec3::ZERO; count];

    if let Some(view_index) = index(&acc["bufferView"]) {
        let view = &json["bufferViews"][view_index];
        let start =
            index(&view["byteOffset"]).unwrap_or(0) + index(&acc["byteOffset"]).unwrap_or(0);
        let stride = index(&view["byteStride"]).unwrap_or(12);
        for (i, v) in out.iter_mut().enumerate() {
            let at = start + i * stride;
            *v = Vec3::new(
                read_f32(bin, at)?,
                read_f32(bin, at + 4)?,
                read_f32(bin, at + 8)?,
            );
        }
    }

    let sparse = &acc["sparse"];
    if let Some(n) = index(&sparse["count"]) {
        let idx = &sparse["indices"];
        let vals = &sparse["values"];
        let idx_view = &json["bufferViews"][index(&idx["bufferView"])?];
        let val_view = &json["bufferViews"][index(&vals["bufferView"])?];
        let idx_start =
            index(&idx_view["byteOffset"]).unwrap_or(0) + index(&idx["byteOffset"]).unwrap_or(0);
        let val_start =
            index(&val_view["byteOffset"]).unwrap_or(0) + index(&vals["byteOffset"]).unwrap_or(0);
        let component = idx["componentType"].as_u64()?;
        let size = match component {
            5121 => 1,
            5123 => 2,
            _ => 4,
        };
        for k in 0..n {
            let target = read_u32(bin, idx_start + k * size, component)?;
            let at = val_start + k * 12;
            if let Some(v) = out.get_mut(target) {
                *v = Vec3::new(
                    read_f32(bin, at)?,
                    read_f32(bin, at + 4)?,
                    read_f32(bin, at + 8)?,
                );
            }
        }
    }
    Some(out)
}

fn local_matrix(node: &Value) -> Mat4 {
    if let Some(m) = node["matrix"].as_array() {
        let v: Vec<f32> = m
            .iter()
            .filter_map(|x| x.as_f64())
            .map(|x| x as f32)
            .collect();
        if v.len() == 16 {
            return Mat4::from_cols_slice(&v);
        }
    }
    let f = |key: &str, n: usize, default: &[f32]| -> Vec<f32> {
        node[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_f64())
                    .map(|x| x as f32)
                    .collect()
            })
            .filter(|v: &Vec<f32>| v.len() == n)
            .unwrap_or_else(|| default.to_vec())
    };
    let t = f("translation", 3, &[0.0; 3]);
    let r = f("rotation", 4, &[0.0, 0.0, 0.0, 1.0]);
    let s = f("scale", 3, &[1.0; 3]);
    Mat4::from_scale_rotation_translation(
        Vec3::new(s[0], s[1], s[2]),
        Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize(),
        Vec3::new(t[0], t[1], t[2]),
    )
}

/// Scene-space matrix of each node, from the node hierarchy.
fn world_matrices(json: &Value) -> Vec<Mat4> {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut parent: HashMap<usize, usize> = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(c) = index(child) {
                parent.insert(c, i);
            }
        }
    }
    (0..nodes.len())
        .map(|i| {
            let mut m = local_matrix(&nodes[i]);
            let mut current = i;
            let mut guard = 0;
            while let Some(&p) = parent.get(&current) {
                m = local_matrix(&nodes[p]) * m;
                current = p;
                guard += 1;
                if guard > 1000 {
                    break;
                }
            }
            m
        })
        .collect()
}

/// (mesh, morph target) pairs for VRM 0.x presets or VRM 1.0 expressions.
fn binds(json: &Value, vrm0: &[&str], vrm1: &[&str]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let ext = &json["extensions"];
    for group in ext["VRM"]["blendShapeMaster"]["blendShapeGroups"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let preset = group["presetName"].as_str().unwrap_or("").to_lowercase();
        if vrm0.contains(&preset.as_str()) {
            for bind in group["binds"].as_array().into_iter().flatten() {
                if let (Some(mesh), Some(morph)) = (index(&bind["mesh"]), index(&bind["index"])) {
                    out.push((mesh, morph));
                }
            }
        }
    }
    let nodes = &json["nodes"];
    for name in vrm1 {
        let expression = &ext["VRMC_vrm"]["expressions"]["preset"][*name];
        for bind in expression["morphTargetBinds"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let mesh = index(&bind["node"]).and_then(|n| index(&nodes[n]["mesh"]));
            if let (Some(mesh), Some(morph)) = (mesh, index(&bind["index"])) {
                out.push((mesh, morph));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Scene-space points that a morph target clearly moves, each placed halfway
/// along its movement (between the open and closed eyelid, for example).
fn moved_points(json: &Value, bin: &[u8], worlds: &[Mat4], mesh: usize, morph: usize) -> Vec<Vec3> {
    // Skinned meshes are already in scene space at rest; others use their node.
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let matrix = nodes
        .iter()
        .position(|n| index(&n["mesh"]) == Some(mesh))
        .map_or(Mat4::IDENTITY, |i| {
            if nodes[i]["skin"].is_null() {
                worlds[i]
            } else {
                Mat4::IDENTITY
            }
        });
    let mut points = Vec::new();
    for prim in json["meshes"][mesh]["primitives"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let (Some(pos_acc), Some(target_acc)) = (
            index(&prim["attributes"]["POSITION"]),
            index(&prim["targets"][morph]["POSITION"]),
        ) else {
            continue;
        };
        let (Some(base), Some(delta)) = (
            read_vec3(json, bin, pos_acc),
            read_vec3(json, bin, target_acc),
        ) else {
            continue;
        };
        let max = delta.iter().map(|d| d.length()).fold(0.0f32, f32::max);
        if max <= 1e-6 {
            continue;
        }
        // Only vertices that move a fair amount, not those barely nudged.
        for (p, d) in base.iter().zip(&delta) {
            if d.length() >= max * 0.25 {
                points.push(matrix.transform_point3(*p + *d * 0.5));
            }
        }
    }
    points
}

fn anchor(points: &[Vec3], to_own: Quat, widen: f32) -> Option<Anchor> {
    if points.is_empty() {
        return None;
    }
    let center = points.iter().copied().sum::<Vec3>() / points.len() as f32;
    let xs = points.iter().map(|p| (to_own * *p).x);
    let (lo, hi) = xs.fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    Some(Anchor {
        center,
        width: ((hi - lo) * widen).max(1e-3),
    })
}

/// Finds the eyes and mouth. `facing` turns the avatar root's space into the
/// avatar's own space (facing +Z, its left along +X).
pub fn find(json: &Value, bin: &[u8], facing: Quat) -> FaceAnchors {
    let worlds = world_matrices(json);
    let collect = |pairs: Vec<(usize, usize)>| -> Vec<Vec3> {
        pairs
            .into_iter()
            .flat_map(|(mesh, morph)| moved_points(json, bin, &worlds, mesh, morph))
            .collect()
    };

    let eyes = collect(binds(
        json,
        &["blink", "blink_l", "blink_r"],
        &["blink", "blinkLeft", "blinkRight"],
    ));
    let (eye_left, eye_right) = if eyes.is_empty() {
        (None, None)
    } else {
        // Split the eyelid points into the avatar's left and right side.
        let mid = eyes.iter().map(|p| (facing * *p).x).sum::<f32>() / eyes.len() as f32;
        let (left, right): (Vec<Vec3>, Vec<Vec3>) =
            eyes.into_iter().partition(|p| (facing * *p).x > mid);
        (anchor(&left, facing, 1.15), anchor(&right, facing, 1.15))
    };

    let mut mouth_points = collect(binds(json, &["a"], &["aa"]));
    if mouth_points.is_empty() {
        mouth_points = collect(binds(json, &["o"], &["oh"]));
    }
    FaceAnchors {
        eye_left,
        eye_right,
        mouth: anchor(&mouth_points, facing, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a tiny glTF: one mesh with 4 vertices and two morph targets.
    /// Target 0 ("blink") moves vertices 0 and 1 (left and right eye);
    /// target 1 ("a") moves vertex 2 (mouth). Vertex 3 never moves.
    fn tiny_avatar() -> (Value, Vec<u8>) {
        let positions: [[f32; 3]; 4] = [
            [0.05, 1.6, 0.1],  // avatar's left eye (facing +Z, left is +X)
            [-0.05, 1.6, 0.1], // right eye
            [0.0, 1.5, 0.1],   // mouth
            [0.0, 1.0, 0.0],   // body
        ];
        let blink: [[f32; 3]; 4] = [[0.0, -0.01, 0.0], [0.0, -0.01, 0.0], [0.0; 3], [0.0; 3]];
        let mouth: [[f32; 3]; 4] = [[0.0; 3], [0.0; 3], [0.0, -0.02, 0.0], [0.0; 3]];
        let mut bin = Vec::new();
        for set in [positions, blink, mouth] {
            for v in set {
                for c in v {
                    bin.extend_from_slice(&c.to_le_bytes());
                }
            }
        }
        let accessor = |view: usize| serde_json::json!({"bufferView": view, "componentType": 5126, "count": 4, "type": "VEC3"});
        let json = serde_json::json!({
            "nodes": [{"name": "Body", "mesh": 0}],
            "meshes": [{"primitives": [{
                "attributes": {"POSITION": 0},
                "targets": [{"POSITION": 1}, {"POSITION": 2}]
            }]}],
            "accessors": [accessor(0), accessor(1), accessor(2)],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 48},
                {"buffer": 0, "byteOffset": 48, "byteLength": 48},
                {"buffer": 0, "byteOffset": 96, "byteLength": 48}
            ],
            "extensions": {"VRM": {"blendShapeMaster": {"blendShapeGroups": [
                {"presetName": "blink", "binds": [{"mesh": 0, "index": 0, "weight": 100}]},
                {"presetName": "a", "binds": [{"mesh": 0, "index": 1, "weight": 100}]}
            ]}}}
        });
        (json, bin)
    }

    #[test]
    fn finds_eyes_and_mouth() {
        let (json, bin) = tiny_avatar();
        let face = find(&json, &bin, Quat::IDENTITY);
        let left = face.eye_left.expect("left eye");
        let right = face.eye_right.expect("right eye");
        let mouth = face.mouth.expect("mouth");
        assert!((left.center.x - 0.05).abs() < 1e-5);
        assert!((right.center.x + 0.05).abs() < 1e-5);
        // Halfway along the blink movement.
        assert!((left.center.y - 1.595).abs() < 1e-5);
        assert!((mouth.center.y - 1.49).abs() < 1e-5);
    }

    #[test]
    fn sides_follow_the_facing() {
        // Turned around (like VRM 0.x files), the avatar's left is at -X.
        let (json, bin) = tiny_avatar();
        let face = find(&json, &bin, Quat::from_rotation_y(std::f32::consts::PI));
        assert!(face.eye_left.expect("left").center.x < 0.0);
    }

    /// Runs on the project's own avatar, if it is there.
    #[test]
    fn finds_the_project_avatar_face() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/avatar.vrm");
        let Some((json, bin)) = crate::avatar::read_glb(&path) else {
            return;
        };
        let json: Value = serde_json::from_slice(&json).expect("json");
        // VRM 0.x avatars face away in their file; the app turns them around.
        let facing = Quat::from_rotation_y(std::f32::consts::PI);
        let face = find(&json, &bin, facing);
        println!("{face:?}");
        let (Some(l), Some(r)) = (face.eye_left, face.eye_right) else {
            return;
        };
        // In the avatar's own space its left eye is on +X, both at one height.
        assert!((facing * l.center).x > (facing * r.center).x);
        assert!((l.center.y - r.center.y).abs() < 0.05);
        // The mouth sits between the eyes sideways (on Cool Potato it is even
        // level with them, so don't assume it is lower).
        if let Some(m) = face.mouth {
            let x = (facing * m.center).x;
            assert!(x < (facing * l.center).x && x > (facing * r.center).x);
        }
    }

    #[test]
    fn reads_sparse_accessors() {
        let mut bin = Vec::new();
        bin.extend_from_slice(&1u16.to_le_bytes());
        bin.extend_from_slice(&[0, 0]); // padding to 4 bytes
        for c in [1.0f32, 2.0, 3.0] {
            bin.extend_from_slice(&c.to_le_bytes());
        }
        let json = serde_json::json!({
            "accessors": [{"componentType": 5126, "count": 3, "type": "VEC3",
                "sparse": {"count": 1,
                    "indices": {"bufferView": 0, "componentType": 5123},
                    "values": {"bufferView": 1}}}],
            "bufferViews": [{"byteOffset": 0, "byteLength": 2}, {"byteOffset": 4, "byteLength": 12}]
        });
        let v = read_vec3(&json, &bin, 0).expect("reads");
        assert_eq!(v, vec![Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO]);
    }
}
