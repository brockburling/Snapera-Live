//! FBX files, read with `ufbx` and made into binary glTF: the form the
//! rest of the app already takes (`glb_avatar` makes a rigged one into a VRM
//! avatar; a plain one is a prop).
//!
//! `ufbx` does the hard part of FBX: it puts the file into meters, Y up and
//! right-handed (as glTF is), and works its pivots and geometry transforms
//! into plain node transforms. What's done here is the translation:
//!
//! - every node becomes a glTF node with the same number;
//! - every mesh is cut into triangles, one glTF primitive for each material,
//!   with its positions, normals and texture coordinates;
//! - skin weights (the four strongest for each vertex) and the bones they
//!   belong to become a glTF skin;
//! - blend shapes become morph targets, with their names kept
//!   (`extras.targetNames`), which is how face expressions are found;
//! - materials keep their base color and its texture: the picture inside
//!   the file if there is one, else the file beside it.
//!
//! Not carried over: animations, lights and cameras, and textures other
//! than the base color.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use snapera_shared::edits::GlbDoc;

/// The data chunk being built, and the views and accessors into it.
#[derive(Default)]
struct Pack {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Pack {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let mut view = json!({ "buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len() });
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.bin.extend_from_slice(bytes);
        self.views.push(view);
        self.views.len() - 1
    }

    /// Floats, `width` to an item ("VEC3": 3). `bounds`: with the least and
    /// most of each part (positions need them).
    fn floats(&mut self, values: &[f32], width: usize, kind: &str, bounds: bool) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, (width <= 4).then_some(34962));
        let mut accessor = json!({ "bufferView": view, "componentType": 5126, "count": values.len() / width, "type": kind });
        if bounds {
            let mut least = vec![f32::INFINITY; width];
            let mut most = vec![f32::NEG_INFINITY; width];
            for item in values.chunks(width) {
                for (k, v) in item.iter().enumerate() {
                    least[k] = least[k].min(*v);
                    most[k] = most[k].max(*v);
                }
            }
            accessor["min"] = json!(least);
            accessor["max"] = json!(most);
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn indices(&mut self, values: &[u32]) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34963));
        self.accessors.push(json!({ "bufferView": view, "componentType": 5125, "count": values.len(), "type": "SCALAR" }));
        self.accessors.len() - 1
    }

    fn joints(&mut self, values: &[u16]) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34962));
        self.accessors.push(json!({ "bufferView": view, "componentType": 5123, "count": values.len() / 4, "type": "VEC4" }));
        self.accessors.len() - 1
    }
}

/// A matrix as glTF writes one (16 numbers, column by column).
fn matrix(m: &ufbx::Matrix) -> [f32; 16] {
    [
        m.m00 as f32, m.m10 as f32, m.m20 as f32, 0.0, m.m01 as f32, m.m11 as f32, m.m21 as f32, 0.0, m.m02 as f32, m.m12 as f32,
        m.m22 as f32, 0.0, m.m03 as f32, m.m13 as f32, m.m23 as f32, 1.0,
    ]
}

/// The four strongest bones of a vertex, their weights adding up to 1.
pub(crate) fn strongest_four(mut weights: Vec<(u16, f32)>) -> ([u16; 4], [f32; 4]) {
    weights.retain(|(_, w)| w.is_finite() && *w > 0.0);
    weights.sort_by(|a, b| b.1.total_cmp(&a.1));
    weights.truncate(4);
    let total: f32 = weights.iter().map(|(_, w)| w).sum();
    let (mut joints, mut shares) = ([0u16; 4], [0f32; 4]);
    if total <= 0.0 {
        // (A vertex no bone moves: all of it to the first.)
        shares[0] = 1.0;
        return (joints, shares);
    }
    for (k, (joint, weight)) in weights.into_iter().enumerate() {
        joints[k] = joint;
        shares[k] = weight / total;
    }
    (joints, shares)
}

/// A texture's picture: from inside the FBX, or the file it names, looked
/// for beside the FBX (FBX files carry the path on their maker's computer).
fn picture(texture: &ufbx::Texture, folder: &Path) -> Option<Vec<u8>> {
    let known = |data: &[u8]| data.starts_with(b"\x89PNG") || data.starts_with(&[0xFF, 0xD8, 0xFF]);
    if !texture.content.is_empty() && known(&texture.content) {
        return Some(texture.content.to_vec());
    }
    let mut names: Vec<PathBuf> = Vec::new();
    for name in [&*texture.relative_filename, &*texture.filename, &*texture.absolute_filename] {
        if name.is_empty() {
            continue;
        }
        let name = name.replace('\\', "/");
        if !name.contains("..") && !Path::new(&name).is_absolute() && !name.contains(':') {
            names.push(folder.join(&name));
        }
        if let Some(last) = name.rsplit('/').next().filter(|n| !n.is_empty()) {
            names.push(folder.join(last));
            names.push(folder.join("textures").join(last));
            if let Some(up) = folder.parent() {
                names.push(up.join("textures").join(last));
            }
        }
    }
    names.into_iter().find_map(|file| std::fs::read(file).ok().filter(|data| known(data)))
}

/// An FBX file as binary glTF.
pub fn fbx_to_glb(path: &Path) -> Result<Vec<u8>, String> {
    let opts = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        geometry_transform_handling: ufbx::GeometryTransformHandling::ModifyGeometry,
        inherit_mode_handling: ufbx::InheritModeHandling::Compensate,
        pivot_handling: ufbx::PivotHandling::AdjustToPivot,
        generate_missing_normals: true,
        clean_skin_weights: true,
        ignore_animation: true,
        ..Default::default()
    };
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let scene = ufbx::load_memory(&data, opts).map_err(|e| format!("its FBX data can't be read ({})", &*e.description))?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut pack = Pack::default();

    // Materials, and the pictures they use (each picture once).
    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut image_of: HashMap<u32, Option<usize>> = HashMap::new();
    let mut materials: Vec<Value> = Vec::new();
    for material in scene.materials.iter() {
        let color = &material.pbr.base_color;
        let factor = if material.pbr.base_factor.has_value { material.pbr.base_factor.value_vec4.x as f32 } else { 1.0 };
        let mut base = [1.0f32; 4];
        if color.has_value && color.texture.is_none() {
            base = [color.value_vec4.x as f32 * factor, color.value_vec4.y as f32 * factor, color.value_vec4.z as f32 * factor, 1.0];
        }
        let mut pbr = json!({ "baseColorFactor": base.map(|c| c.clamp(0.0, 1.0)), "metallicFactor": 0.0, "roughnessFactor": 0.9 });
        if let Some(texture) = color.texture.as_ref() {
            let image = *image_of.entry(texture.element.element_id).or_insert_with(|| {
                let data = picture(texture, folder)?;
                let mime = if data.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
                let view = pack.view(&data, None);
                images.push(json!({ "bufferView": view, "mimeType": mime }));
                textures.push(json!({ "source": images.len() - 1 }));
                Some(textures.len() - 1)
            });
            if let Some(index) = image {
                pbr["baseColorTexture"] = json!({ "index": index });
            }
        }
        materials.push(json!({ "name": &*material.element.name, "pbrMetallicRoughness": pbr, "doubleSided": true }));
    }

    // Nodes, numbered as ufbx numbers them.
    let mut nodes: Vec<Value> = scene
        .nodes
        .iter()
        .map(|node| {
            let t = &node.local_transform;
            let mut out = json!({
                "name": &*node.element.name,
                "translation": [t.translation.x as f32, t.translation.y as f32, t.translation.z as f32],
                "rotation": [t.rotation.x as f32, t.rotation.y as f32, t.rotation.z as f32, t.rotation.w as f32],
                "scale": [t.scale.x as f32, t.scale.y as f32, t.scale.z as f32],
            });
            let children: Vec<u32> = node.children.iter().map(|c| c.element.typed_id).collect();
            if !children.is_empty() {
                out["children"] = json!(children);
            }
            out
        })
        .collect();

    let mut meshes: Vec<Value> = Vec::new();
    let mut skins: Vec<Value> = Vec::new();
    for node in scene.nodes.iter() {
        let Some(mesh) = node.mesh.as_ref() else { continue };
        if mesh.num_triangles == 0 || !mesh.vertex_position.exists {
            continue;
        }
        let skin = mesh.skin_deformers.iter().next().filter(|s| !s.clusters.is_empty());
        // The bones this mesh hangs on (a cluster without a bone is dropped).
        let mut joint_nodes: Vec<u32> = Vec::new();
        let mut binds: Vec<f32> = Vec::new();
        let mut joint_of_cluster: Vec<Option<u16>> = Vec::new();
        if let Some(skin) = skin {
            for cluster in skin.clusters.iter() {
                match cluster.bone_node.as_ref() {
                    Some(bone) if joint_nodes.len() < u16::MAX as usize => {
                        joint_of_cluster.push(Some(joint_nodes.len() as u16));
                        joint_nodes.push(bone.element.typed_id);
                        binds.extend_from_slice(&matrix(&cluster.geometry_to_bone));
                    }
                    _ => joint_of_cluster.push(None),
                }
            }
        }
        let skinned = skin.is_some() && !joint_nodes.is_empty();
        // Blend shapes: for each, how far it moves each of the mesh's points.
        let mut shapes: Vec<(String, HashMap<u32, [f32; 3]>)> = Vec::new();
        for deformer in mesh.blend_deformers.iter() {
            for channel in deformer.channels.iter() {
                let Some(shape) = channel.target_shape.as_ref() else { continue };
                let moves: HashMap<u32, [f32; 3]> = shape
                    .offset_vertices
                    .iter()
                    .zip(shape.position_offsets.iter())
                    .map(|(v, o)| (*v, [o.x as f32, o.y as f32, o.z as f32]))
                    .collect();
                shapes.push((channel.element.name.to_string(), moves));
            }
        }

        let all_faces: Vec<u32> = (0..mesh.num_faces as u32).collect();
        let parts: Vec<(Option<usize>, &[u32])> = if mesh.material_parts.is_empty() {
            vec![(None, &all_faces[..])]
        } else {
            mesh.material_parts
                .iter()
                .map(|part| {
                    let material = mesh.materials.get(part.index as usize).map(|m| m.element.typed_id as usize);
                    (material, part.face_indices.as_ref())
                })
                .collect()
        };
        let mut corner = vec![0u32; mesh.max_face_triangles.max(1) * 3];
        let mut primitives: Vec<Value> = Vec::new();
        for (material, faces) in parts {
            // Corners that share a point, a normal and a texture coordinate
            // are one vertex.
            let mut seen: HashMap<(u32, u32, u32), u32> = HashMap::new();
            let (mut positions, mut normals, mut uvs) = (Vec::<f32>::new(), Vec::<f32>::new(), Vec::<f32>::new());
            let (mut joints, mut weights) = (Vec::<u16>::new(), Vec::<f32>::new());
            let mut points: Vec<u32> = Vec::new();
            let mut indices: Vec<u32> = Vec::new();
            for &face in faces {
                let Some(&face) = mesh.faces.get(face as usize) else { continue };
                if face.num_indices < 3 {
                    continue;
                }
                let triangles = mesh.triangulate_face(&mut corner, face) as usize;
                for &ix in &corner[..triangles * 3] {
                    let ix = ix as usize;
                    let Some(&point) = mesh.vertex_indices.get(ix) else { continue };
                    let normal = if mesh.vertex_normal.exists { mesh.vertex_normal.indices.get(ix).copied().unwrap_or(0) } else { 0 };
                    let uv = if mesh.vertex_uv.exists { mesh.vertex_uv.indices.get(ix).copied().unwrap_or(0) } else { 0 };
                    let next = points.len() as u32;
                    let index = *seen.entry((point, normal, uv)).or_insert(next);
                    if index == next {
                        let p = mesh.vertex_position[ix];
                        positions.extend([p.x as f32, p.y as f32, p.z as f32]);
                        if mesh.vertex_normal.exists {
                            let n = mesh.vertex_normal[ix];
                            normals.extend([n.x as f32, n.y as f32, n.z as f32]);
                        }
                        if mesh.vertex_uv.exists {
                            // (glTF counts a picture's rows from the top.)
                            let t = mesh.vertex_uv[ix];
                            uvs.extend([t.x as f32, 1.0 - t.y as f32]);
                        }
                        if let (true, Some(skin)) = (skinned, skin) {
                            let mut of_vertex: Vec<(u16, f32)> = Vec::new();
                            if let Some(v) = skin.vertices.get(point as usize) {
                                for k in v.weight_begin..v.weight_begin + v.num_weights {
                                    if let Some(w) = skin.weights.get(k as usize)
                                        && let Some(Some(joint)) = joint_of_cluster.get(w.cluster_index as usize)
                                    {
                                        of_vertex.push((*joint, w.weight as f32));
                                    }
                                }
                            }
                            let (j, w) = strongest_four(of_vertex);
                            joints.extend(j);
                            weights.extend(w);
                        }
                        points.push(point);
                    }
                    indices.push(index);
                }
            }
            if indices.is_empty() {
                continue;
            }
            let mut attributes = json!({ "POSITION": pack.floats(&positions, 3, "VEC3", true) });
            if !normals.is_empty() {
                attributes["NORMAL"] = json!(pack.floats(&normals, 3, "VEC3", false));
            }
            if !uvs.is_empty() {
                attributes["TEXCOORD_0"] = json!(pack.floats(&uvs, 2, "VEC2", false));
            }
            if skinned {
                attributes["JOINTS_0"] = json!(pack.joints(&joints));
                attributes["WEIGHTS_0"] = json!(pack.floats(&weights, 4, "VEC4", false));
            }
            let mut primitive = json!({ "attributes": attributes, "indices": pack.indices(&indices), "mode": 4 });
            if let Some(material) = material.filter(|m| *m < materials.len()) {
                primitive["material"] = json!(material);
            }
            if !shapes.is_empty() {
                let targets: Vec<Value> = shapes
                    .iter()
                    .map(|(_, moves)| {
                        let by: Vec<f32> = points.iter().flat_map(|p| moves.get(p).copied().unwrap_or([0.0; 3])).collect();
                        json!({ "POSITION": pack.floats(&by, 3, "VEC3", true) })
                    })
                    .collect();
                primitive["targets"] = Value::Array(targets);
            }
            primitives.push(primitive);
        }
        if primitives.is_empty() {
            continue;
        }
        let mut out = json!({ "name": &*mesh.element.name, "primitives": primitives });
        if !shapes.is_empty() {
            out["extras"] = json!({ "targetNames": shapes.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>() });
            out["weights"] = json!(vec![0.0; shapes.len()]);
        }
        meshes.push(out);
        let at = node.element.typed_id as usize;
        nodes[at]["mesh"] = json!(meshes.len() - 1);
        if skinned {
            let bind = pack.floats(&binds, 16, "MAT4", false);
            skins.push(json!({ "joints": joint_nodes, "inverseBindMatrices": bind }));
            nodes[at]["skin"] = json!(skins.len() - 1);
        }
    }
    if meshes.is_empty() {
        return Err("there's no 3D model in it".into());
    }
    if pack.bin.len() > u32::MAX as usize - (1 << 24) {
        return Err("it's too big (over 4 GB)".into());
    }

    let mut doc = json!({
        "asset": { "version": "2.0", "generator": "Snapera Live (from FBX)" },
        "scene": 0,
        "scenes": [{ "nodes": [scene.root_node.element.typed_id] }],
        "nodes": nodes,
        "meshes": meshes,
        "accessors": pack.accessors,
        "bufferViews": pack.views,
        "buffers": [{ "byteLength": pack.bin.len() }],
    });
    if !materials.is_empty() {
        doc["materials"] = Value::Array(materials);
    }
    if !skins.is_empty() {
        doc["skins"] = Value::Array(skins);
    }
    if !images.is_empty() {
        doc["images"] = Value::Array(images);
        doc["textures"] = Value::Array(textures);
    }
    Ok(GlbDoc { json: doc, bin: pack.bin }.to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_four_strongest_bones() {
        let (joints, shares) = strongest_four(vec![(3, 0.1), (7, 0.4), (1, 0.05), (9, 0.3), (2, 0.15), (4, 0.0)]);
        assert_eq!(joints, [7, 9, 2, 3]);
        assert!((shares.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(shares[0] > shares[1] && shares[3] > 0.0);
        // No weights at all: held by the first bone, not left loose.
        assert_eq!(strongest_four(Vec::new()), ([0; 4], [1.0, 0.0, 0.0, 0.0]));
    }

    #[test]
    fn says_so_when_it_isnt_fbx() {
        let file = std::env::temp_dir().join(format!("snapera-not-fbx-{}.fbx", std::process::id()));
        std::fs::write(&file, b"this is not an fbx file").unwrap();
        let result = fbx_to_glb(&file);
        let _ = std::fs::remove_file(&file);
        assert!(result.is_err());
    }

    /// A real download: `SNAPERA_ZIP_SAMPLE=<a .zip> cargo test -- --ignored
    /// real_zip --nocapture` (writes `<zip>.vrm` beside it when it's a
    /// rigged character).
    #[test]
    #[ignore]
    fn real_zip() {
        let zip = std::path::PathBuf::from(std::env::var("SNAPERA_ZIP_SAMPLE").expect("SNAPERA_ZIP_SAMPLE"));
        let (folder, model) = crate::library::unpack(&zip).unwrap();
        println!("model: {}", model.strip_prefix(&folder).unwrap().display());
        let glb = fbx_to_glb(&model).unwrap();
        let doc = GlbDoc::parse(&glb).unwrap();
        println!("images: {}", doc.json["images"].as_array().map_or(0, Vec::len));
        let (vrm, made) = crate::glb_avatar::to_vrm(&glb, "Test", "").unwrap();
        println!("as an avatar: {made:?}");
        std::fs::write(zip.with_extension("vrm"), vrm).unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Real files: `SNAPERA_FBX_SAMPLES=<folder of .fbx> cargo test --
    /// --ignored real_fbx --nocapture` (writes `<name>.glb` beside each,
    /// and `<name>.vrm` when it's a rigged character).
    #[test]
    #[ignore]
    fn real_fbx() {
        let dir = std::path::PathBuf::from(std::env::var("SNAPERA_FBX_SAMPLES").expect("SNAPERA_FBX_SAMPLES"));
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("fbx")) {
                continue;
            }
            match fbx_to_glb(&path) {
                Ok(glb) => {
                    let doc = GlbDoc::parse(&glb).unwrap();
                    let count = |key: &str| doc.json[key].as_array().map_or(0, Vec::len);
                    println!(
                        "{}: {} nodes, {} meshes, {} skins, {} materials, {} images, {} MB",
                        path.display(),
                        count("nodes"),
                        count("meshes"),
                        count("skins"),
                        count("materials"),
                        count("images"),
                        glb.len() / 1_000_000
                    );
                    std::fs::write(path.with_extension("glb"), &glb).unwrap();
                    match crate::glb_avatar::to_vrm(&glb, "Test", "") {
                        Ok((vrm, made)) => {
                            println!("  as an avatar: {made:?}");
                            std::fs::write(path.with_extension("vrm"), vrm).unwrap();
                        }
                        Err(why) => println!("  not an avatar: {why}"),
                    }
                }
                Err(why) => println!("{}: {why}", path.display()),
            }
        }
    }
}
