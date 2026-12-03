//! Decals: see-through layers lying right on a character's skin, such as
//! painted-on eyes on their own little mesh. Many are hung on one bone (the
//! head) a few millimeters off a skin that bends with several (head and
//! neck), so a turned head swallowed its own eyes. Here each point of a
//! decal takes the bones of the skin right under it, and bends with it.

use bevy::math::{Mat4, Vec3};
use serde_json::{Value, json};
use snapera_shared::edits::GlbDoc;

/// The most points a piece may have to count as a decal.
const SMALL: usize = 1500;

struct Piece {
    mesh: usize,
    primitive: usize,
    positions: Vec<Vec3>,
    normals: Option<Vec<Vec3>>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    see_through: bool,
    shapes: bool,
}

fn accessor<'a>(doc: &'a GlbDoc, index: &Value) -> Option<(&'a Value, usize, usize, usize)> {
    let accessor = &doc.json["accessors"][index.as_u64()? as usize];
    let view = &doc.json["bufferViews"][accessor["bufferView"].as_u64()? as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
    Some((accessor, start, view["byteStride"].as_u64().unwrap_or(0) as usize, accessor["count"].as_u64()? as usize))
}

/// Numbers as they're written (floats, or whole numbers standing for 0 to 1
/// when `unit`), `width` to a point.
pub(crate) fn numbers(doc: &GlbDoc, index: &Value, width: usize, unit: bool) -> Option<Vec<f32>> {
    let (accessor, start, stride, count) = accessor(doc, index)?;
    let kind = accessor["componentType"].as_u64()?;
    let size = match kind {
        5126 | 5125 => 4,
        5123 => 2,
        5121 => 1,
        _ => return None,
    };
    let stride = if stride == 0 { size * width } else { stride };
    let mut out = Vec::with_capacity(count * width);
    for i in 0..count {
        for j in 0..width {
            let at = start + i * stride + j * size;
            let b = doc.bin.get(at..at + size)?;
            out.push(match kind {
                5126 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                5123 if unit => f32::from(u16::from_le_bytes([b[0], b[1]])) / 65535.0,
                5123 => f32::from(u16::from_le_bytes([b[0], b[1]])),
                _ if unit => f32::from(b[0]) / 255.0,
                _ => f32::from(b[0]),
            });
        }
    }
    Some(out)
}

fn piece(doc: &GlbDoc, mesh: usize, primitive: usize) -> Option<Piece> {
    let p = &doc.json["meshes"][mesh]["primitives"][primitive];
    let attributes = &p["attributes"];
    let vec3 = |name: &str| -> Option<Vec<Vec3>> {
        let (accessor, ..) = accessor(doc, &attributes[name])?;
        (accessor["componentType"].as_u64() == Some(5126)).then_some(())?;
        Some(numbers(doc, &attributes[name], 3, false)?.chunks_exact(3).map(|v| Vec3::new(v[0], v[1], v[2])).collect())
    };
    let positions = vec3("POSITION")?;
    let joints: Vec<[u16; 4]> = numbers(doc, &attributes["JOINTS_0"], 4, false)?.chunks_exact(4).map(|v| [v[0] as u16, v[1] as u16, v[2] as u16, v[3] as u16]).collect();
    let weights: Vec<[f32; 4]> = numbers(doc, &attributes["WEIGHTS_0"], 4, true)?.chunks_exact(4).map(|v| [v[0], v[1], v[2], v[3]]).collect();
    if joints.len() != positions.len() || weights.len() != positions.len() || positions.is_empty() {
        return None;
    }
    let material = &doc.json["materials"][p["material"].as_u64().unwrap_or(u64::MAX) as usize];
    Some(Piece {
        mesh,
        primitive,
        normals: vec3("NORMAL").filter(|n| n.len() == positions.len()),
        positions,
        joints,
        weights,
        see_through: material["alphaMode"].as_str() == Some("BLEND"),
        shapes: p["targets"].as_array().is_some_and(|t| !t.is_empty()),
    })
}

/// How a point with these bones is moved at rest.
pub(crate) fn moved(by: &[Mat4], joints: [u16; 4], weights: [f32; 4]) -> Mat4 {
    let mut sum = Mat4::ZERO;
    let mut total = 0.0;
    for (joint, weight) in joints.into_iter().zip(weights) {
        if weight > 0.0
            && let Some(m) = by.get(usize::from(joint))
        {
            sum += *m * weight;
            total += weight;
        }
    }
    if total > 0.0 { sum * (1.0 / total) } else { Mat4::IDENTITY }
}

fn append(doc: &mut GlbDoc, bytes: &[u8], kind: u64, shape: &str, count: usize, bounds: Option<(Vec3, Vec3)>) -> usize {
    while !doc.bin.len().is_multiple_of(4) {
        doc.bin.push(0);
    }
    let at = doc.bin.len();
    doc.bin.extend_from_slice(bytes);
    let json = &mut doc.json;
    if !json["bufferViews"].is_array() {
        json["bufferViews"] = json!([]);
    }
    let views = json["bufferViews"].as_array_mut().expect("just made");
    views.push(json!({ "buffer": 0, "byteOffset": at, "byteLength": bytes.len() }));
    let view = views.len() - 1;
    let mut accessor = json!({ "bufferView": view, "componentType": kind, "count": count, "type": shape });
    if let Some((least, most)) = bounds {
        accessor["min"] = json!([least.x, least.y, least.z]);
        accessor["max"] = json!([most.x, most.y, most.z]);
    }
    let accessors = json["accessors"].as_array_mut().expect("a mesh has accessors");
    accessors.push(accessor);
    accessors.len() - 1
}

/// Makes the decals of the skinned meshes bend with the skin under them.
/// Returns how many pieces were changed.
pub fn stick(doc: &mut GlbDoc, world: &[Mat4]) -> usize {
    // How each skeleton's bones move a point at rest.
    let skins = doc.json["skins"].as_array().map_or(0, Vec::len);
    let by: Vec<Vec<Mat4>> = (0..skins)
        .map(|skin| {
            let joints: Vec<usize> = doc.json["skins"][skin]["joints"].as_array().into_iter().flatten().filter_map(|j| j.as_u64().map(|j| j as usize)).collect();
            let binds = numbers(doc, &doc.json["skins"][skin]["inverseBindMatrices"], 16, false).unwrap_or_default();
            joints
                .iter()
                .enumerate()
                .map(|(i, joint)| {
                    let bind = binds.get(i * 16..i * 16 + 16).map_or(Mat4::IDENTITY, Mat4::from_cols_slice);
                    world.get(*joint).copied().unwrap_or(Mat4::IDENTITY) * bind
                })
                .collect()
        })
        .collect();
    // The pieces, each with the node that draws it and that node's skeleton
    // (FBX files give every mesh its own).
    let drawn: Vec<(usize, usize, usize)> = doc.json["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(node, n)| Some((node, n["mesh"].as_u64()? as usize, n["skin"].as_u64()? as usize)))
        .filter(|(_, _, skin)| *skin < skins)
        .collect();
    let mut pieces: Vec<(usize, usize, Piece)> = Vec::new();
    for &(node, mesh, skin) in &drawn {
        // (A mesh drawn twice is left alone.)
        if drawn.iter().filter(|d| d.1 == mesh).count() != 1 {
            continue;
        }
        let count = doc.json["meshes"][mesh]["primitives"].as_array().map_or(0, Vec::len);
        pieces.extend((0..count).filter_map(|primitive| Some((node, skin, piece(doc, mesh, primitive)?))));
    }
    let most = pieces.iter().map(|p| p.2.positions.len()).max().unwrap_or(0);
    let rest = |skin: usize, p: &Piece, i: usize| moved(&by[skin], p.joints[i], p.weights[i]);
    // The skin: every point of the pieces that aren't see-through.
    let mut skin_points: Vec<(Vec3, usize, [u16; 4], [f32; 4])> = Vec::new();
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for (_, skin, p) in pieces.iter().filter(|p| !p.2.see_through) {
        for i in 0..p.positions.len() {
            let at = rest(*skin, p, i).transform_point3(p.positions[i]);
            low = low.min(at.y);
            high = high.max(at.y);
            skin_points.push((at, *skin, p.joints[i], p.weights[i]));
        }
    }
    if skin_points.is_empty() || high <= low {
        return 0;
    }
    let near = (high - low) * 0.012;
    let mut changed = 0;
    for (node, own, p) in &pieces {
        // A decal: see-through, small next to the body, without face
        // shapes, every point of it hung on one bone, and alone in its mesh.
        let one_bone = p.weights.iter().all(|w| w.iter().copied().fold(0.0, f32::max) > 0.99);
        let alone = doc.json["meshes"][p.mesh]["primitives"].as_array().map_or(0, Vec::len) == 1;
        if !p.see_through || p.shapes || p.positions.len() > SMALL || p.positions.len() * 8 > most || !one_bone || !alone {
            continue;
        }
        let nearest = |at: Vec3, of: Option<usize>| {
            skin_points
                .iter()
                .filter(|point| of.is_none_or(|skin| point.1 == skin))
                .map(|(point, skin, joints, weights)| (point.distance_squared(at), *skin, *joints, *weights))
                .min_by(|a, b| a.0.total_cmp(&b.0))
        };
        let places: Vec<(Mat4, Vec3)> = (0..p.positions.len())
            .map(|i| {
                let was = rest(*own, p, i);
                (was, was.transform_point3(p.positions[i]))
            })
            .collect();
        // The skeleton of the skin under most of it.
        let mut votes = vec![0usize; skins];
        for (_, at) in &places {
            if let Some((_, skin, ..)) = nearest(*at, None) {
                votes[skin] += 1;
            }
        }
        let Some(target) = (0..skins).max_by_key(|skin| votes[*skin]) else { continue };
        let mut positions = Vec::with_capacity(places.len());
        let mut normals = Vec::with_capacity(places.len());
        let mut new_joints = Vec::with_capacity(places.len());
        let mut new_weights = Vec::with_capacity(places.len());
        let mut far = 0;
        for (i, (was, at)) in places.iter().enumerate() {
            let Some((gap, _, joints, weights)) = nearest(*at, Some(target)) else { break };
            if gap.sqrt() > near {
                far += 1;
            }
            let back = moved(&by[target], joints, weights).inverse();
            positions.push(back.transform_point3(*at));
            normals.push(p.normals.as_ref().map(|n| back.transform_vector3(was.transform_vector3(n[i])).normalize_or_zero()));
            new_joints.push(joints);
            new_weights.push(weights);
        }
        // (One mostly away from the skin, like a visor, isn't lying on it.)
        if positions.len() != places.len() || far * 4 > positions.len() || positions.iter().any(|v| !v.is_finite()) {
            continue;
        }
        let count = positions.len();
        let least = positions.iter().copied().reduce(Vec3::min).unwrap_or_default();
        let greatest = positions.iter().copied().reduce(Vec3::max).unwrap_or_default();
        let floats = |v: &[Vec3]| v.iter().flat_map(|v| v.to_array()).flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
        let position = append(doc, &floats(&positions), 5126, "VEC3", count, Some((least, greatest)));
        let normal = normals.iter().copied().collect::<Option<Vec<Vec3>>>().map(|n| append(doc, &floats(&n), 5126, "VEC3", count, None));
        let joint_bytes: Vec<u8> = new_joints.iter().flatten().flat_map(|j| j.to_le_bytes()).collect();
        let joint = append(doc, &joint_bytes, 5123, "VEC4", count, None);
        let weight_bytes: Vec<u8> = new_weights.iter().flatten().flat_map(|w| w.to_le_bytes()).collect();
        let weight = append(doc, &weight_bytes, 5126, "VEC4", count, None);
        let attributes = &mut doc.json["meshes"][p.mesh]["primitives"][p.primitive]["attributes"];
        attributes["POSITION"] = position.into();
        attributes["JOINTS_0"] = joint.into();
        attributes["WEIGHTS_0"] = weight.into();
        if let Some(normal) = normal {
            attributes["NORMAL"] = normal.into();
        }
        doc.json["nodes"][*node]["skin"] = target.into();
        changed += 1;
    }
    if changed > 0 && doc.json["buffers"][0].is_object() {
        doc.json["buffers"][0]["byteLength"] = doc.bin.len().into();
    }
    changed
}

#[cfg(test)]
mod tests {
    /// With `SNAPERA_DECAL_IN` and `SNAPERA_DECAL_OUT` set: makes that
    /// character into a VRM again, to look at what `stick` did to it.
    #[test]
    fn remakes_a_character_when_asked() {
        let (Ok(from), Ok(to)) = (std::env::var("SNAPERA_DECAL_IN"), std::env::var("SNAPERA_DECAL_OUT")) else { return };
        let bytes = std::fs::read(from).unwrap();
        let (made, _) = crate::glb_avatar::to_vrm_with(&bytes, "test", "test", true).unwrap();
        std::fs::write(to, made).unwrap();
    }
}
