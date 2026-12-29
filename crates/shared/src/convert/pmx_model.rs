//! MikuMikuDance models (.pmx) as binary glTF, so they can be made into
//! avatars like any rigged character (`glb_avatar`).
//!
//! What's taken: the mesh (a piece per material), its bones and how the
//! skin follows them, the face shapes that move points ("vertex morphs"),
//! each material's color and picture, and which bones MMD's physics moves
//! (hair, skirts, ribbons: they become spring bones, see `sway`).
//!
//! What isn't: the physics itself (bodies and joints: springs stand in for
//! them), IK and the bones that copy others' turns (the avatar is posed by
//! tracking instead; where a model has "D" leg bones, which the skin
//! really hangs on, those are the legs), sphere and toon pictures, edge
//! lines, and the morphs that move bones, materials or UVs.
//!
//! MMD's space is left-handed, in units of about 8 cm, the model facing
//! away along +z; here it's turned into glTF's (meters, facing +z).
//!
//! Only .pmx (2.0 and 2.1). The older .pmd isn't read.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Meters to an MMD unit.
const UNIT: f32 = 0.08;

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    utf8: bool,
    /// Bytes to an index of: vertex, texture, material, bone, morph, body.
    sizes: [u8; 6],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.data.len()).ok_or("the file ends early (it may be cut short)")?;
        let bytes = &self.data[self.at..end];
        self.at = end;
        Ok(bytes)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn count(&mut self) -> Result<usize, String> {
        let n = self.i32()?;
        // (Nothing in a model comes in more than this many.)
        usize::try_from(n).ok().filter(|n| *n <= 50_000_000).ok_or_else(|| "a count in it makes no sense (it may be damaged)".to_owned())
    }

    fn f32(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn vec3(&mut self) -> Result<[f32; 3], String> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }

    fn skip(&mut self, n: usize) -> Result<(), String> {
        self.take(n).map(|_| ())
    }

    fn text(&mut self) -> Result<String, String> {
        let len = self.count()?;
        let bytes = self.take(len)?;
        Ok(if self.utf8 {
            String::from_utf8_lossy(bytes).into_owned()
        } else {
            let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            String::from_utf16_lossy(&units)
        })
    }

    /// An index of the given kind (see `sizes`); none is -1. Vertex
    /// indices have no "none" and use the whole range.
    fn index(&mut self, kind: usize) -> Result<i32, String> {
        Ok(match (self.sizes[kind], kind) {
            (1, 0) => i32::from(self.u8()?),
            (1, _) => i32::from(self.u8()? as i8),
            (2, 0) => i32::from(self.u16()?),
            (2, _) => i32::from(self.u16()? as i16),
            _ => self.i32()?,
        })
    }
}

#[derive(Default, Clone)]
struct Bone {
    name: String,
    english: String,
    at: [f32; 3],
    parent: i32,
}

struct Material {
    name: String,
    color: [f32; 4],
    two_sided: bool,
    texture: i32,
    /// How many of the face indices are its.
    indices: usize,
}

struct Morph {
    name: String,
    english: String,
    /// The points it moves, and by how much.
    moves: Vec<(u32, [f32; 3])>,
}

#[derive(Default)]
struct Model {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    faces: Vec<u32>,
    textures: Vec<String>,
    materials: Vec<Material>,
    bones: Vec<Bone>,
    morphs: Vec<Morph>,
    /// The bones MMD's physics moves.
    swaying: HashSet<usize>,
}

fn read(data: &[u8]) -> Result<Model, String> {
    if data.starts_with(b"Pmd") {
        return Err("it's an older MMD model (.pmd): open it in PMX Editor and save it as .pmx".into());
    }
    if !data.starts_with(b"PMX ") {
        return Err("it isn't a .pmx model".into());
    }
    let mut r = Reader { data, at: 4, utf8: false, sizes: [4; 6] };
    let version = r.f32()?;
    if !(1.9..2.2).contains(&version) {
        return Err(format!("it's PMX version {version}, which Snapera doesn't read (2.0 and 2.1 only)"));
    }
    let globals = r.u8()? as usize;
    let g = r.take(globals)?;
    if g.len() < 8 {
        return Err("its header is too short".into());
    }
    r.utf8 = g[0] == 1;
    let more_uvs = usize::from(g[1]);
    r.sizes = [g[2], g[3], g[4], g[5], g[6], g[7]];
    for _ in 0..4 {
        r.text()?;
    }
    let mut m = Model::default();

    // Points.
    let count = r.count()?;
    for _ in 0..count {
        m.positions.push(r.vec3()?);
        m.normals.push(r.vec3()?);
        m.uvs.push([r.f32()?, r.f32()?]);
        r.skip(16 * more_uvs)?;
        let mut of: Vec<(u16, f32)> = Vec::new();
        let bone = |r: &mut Reader| -> Result<u16, String> { Ok(u16::try_from(r.index(3)?.max(0)).unwrap_or(0)) };
        match r.u8()? {
            0 => of.push((bone(&mut r)?, 1.0)),
            // (3: the same two bones, with three more points for MMD's
            // rounder bending, which aren't used.)
            kind @ (1 | 3) => {
                let (a, b) = (bone(&mut r)?, bone(&mut r)?);
                let w = r.f32()?;
                of.extend([(a, w), (b, 1.0 - w)]);
                if kind == 3 {
                    r.skip(36)?;
                }
            }
            2 | 4 => {
                let b = [bone(&mut r)?, bone(&mut r)?, bone(&mut r)?, bone(&mut r)?];
                for joint in b {
                    of.push((joint, r.f32()?));
                }
            }
            other => return Err(format!("a point hangs on its bones in a way Snapera doesn't know ({other})")),
        }
        let (joints, weights) = crate::convert::fbx_model::strongest_four(of);
        m.joints.push(joints);
        m.weights.push(weights);
        r.skip(4)?;
    }

    // Faces.
    let count = r.count()?;
    for _ in 0..count {
        m.faces.push(r.index(0)? as u32);
    }

    let count = r.count()?;
    for _ in 0..count {
        m.textures.push(r.text()?);
    }

    let count = r.count()?;
    for _ in 0..count {
        let name = r.text()?;
        let english = r.text()?;
        let color = [r.f32()?, r.f32()?, r.f32()?, r.f32()?];
        r.skip(12 + 4 + 12)?;
        let flags = r.u8()?;
        r.skip(16 + 4)?;
        let texture = r.index(1)?;
        r.index(1)?;
        r.skip(1)?;
        if r.u8()? == 0 {
            r.index(1)?;
        } else {
            r.skip(1)?;
        }
        r.text()?;
        let indices = r.count()?;
        let name = if english.trim().is_empty() || !english.is_ascii() { name } else { english };
        m.materials.push(Material { name, color, two_sided: flags & 1 != 0, texture, indices });
    }

    let count = r.count()?;
    for _ in 0..count {
        let name = r.text()?;
        let english = r.text()?;
        let at = r.vec3()?;
        let parent = r.index(3)?;
        r.skip(4)?;
        let flags = r.u16()?;
        if flags & 0x0001 != 0 {
            r.index(3)?;
        } else {
            r.skip(12)?;
        }
        if flags & 0x0300 != 0 {
            r.index(3)?;
            r.skip(4)?;
        }
        if flags & 0x0400 != 0 {
            r.skip(12)?;
        }
        if flags & 0x0800 != 0 {
            r.skip(24)?;
        }
        if flags & 0x2000 != 0 {
            r.skip(4)?;
        }
        if flags & 0x0020 != 0 {
            r.index(3)?;
            r.skip(8)?;
            let links = r.count()?;
            for _ in 0..links {
                r.index(3)?;
                if r.u8()? != 0 {
                    r.skip(24)?;
                }
            }
        }
        m.bones.push(Bone { name, english, at, parent });
    }

    let count = r.count()?;
    for _ in 0..count {
        let name = r.text()?;
        let english = r.text()?;
        r.skip(1)?;
        let kind = r.u8()?;
        let offsets = r.count()?;
        let mut moves = Vec::new();
        for _ in 0..offsets {
            match kind {
                0 | 9 => {
                    r.index(4)?;
                    r.skip(4)?;
                }
                1 => {
                    let point = r.index(0)? as u32;
                    moves.push((point, r.vec3()?));
                }
                2 => {
                    r.index(3)?;
                    r.skip(28)?;
                }
                3..=7 => {
                    r.index(0)?;
                    r.skip(16)?;
                }
                8 => {
                    r.index(2)?;
                    r.skip(1 + 28 * 4)?;
                }
                10 => {
                    r.index(5)?;
                    r.skip(1 + 24)?;
                }
                other => return Err(format!("it has a kind of morph Snapera doesn't know ({other})")),
            }
        }
        if kind == 1 && !moves.is_empty() {
            m.morphs.push(Morph { name, english, moves });
        }
    }

    // What's after the morphs is only wanted for the physics' bones: a
    // file that ends oddly there is still a model.
    let _ = (|| -> Result<(), String> {
        let frames = r.count()?;
        for _ in 0..frames {
            r.text()?;
            r.text()?;
            r.skip(1)?;
            let items = r.count()?;
            for _ in 0..items {
                let kind = if r.u8()? == 0 { 3 } else { 4 };
                r.index(kind)?;
            }
        }
        let bodies = r.count()?;
        for _ in 0..bodies {
            r.text()?;
            r.text()?;
            let bone = r.index(3)?;
            r.skip(1 + 2 + 1 + 36 + 20)?;
            // (0 follows its bone; 1 and 2 are moved by the physics.)
            if r.u8()? != 0
                && let Ok(bone) = usize::try_from(bone)
                && bone < m.bones.len()
            {
                m.swaying.insert(bone);
            }
        }
        Ok(())
    })();
    Ok(m)
}

/// MMD's names for the bones an avatar needs, as `glb_avatar` knows them.
/// (Left and right are the model's own: 左 is its left.)
fn english_bone(name: &str) -> Option<String> {
    let (side, rest) = match name.chars().next() {
        Some('左') => ("Left", &name['左'.len_utf8()..]),
        Some('右') => ("Right", &name['右'.len_utf8()..]),
        _ => ("", name),
    };
    if side.is_empty() {
        return match name {
            "下半身" => Some("Hips".to_owned()),
            "上半身" => Some("Spine".to_owned()),
            "上半身2" | "上半身２" => Some("Chest".to_owned()),
            "上半身3" | "上半身３" => Some("UpperChest".to_owned()),
            "首" => Some("Neck".to_owned()),
            "頭" => Some("Head".to_owned()),
            _ => None,
        };
    }
    let finger = |rest: &str, word: &str, english: &str| -> Option<String> {
        let digit = rest.strip_prefix(word)?;
        let part = match digit {
            "０" | "0" => "Metacarpal",
            "１" | "1" => "Proximal",
            "２" | "2" => "Intermediate",
            "３" | "3" => "Distal",
            _ => return None,
        };
        Some(format!("{english}{part}"))
    };
    let middle = match rest {
        "肩" => "Shoulder".to_owned(),
        "腕" => "UpperArm".to_owned(),
        "ひじ" => "LowerArm".to_owned(),
        "手首" => "Hand".to_owned(),
        "足" | "足D" => "UpperLeg".to_owned(),
        "ひざ" | "ひざD" => "LowerLeg".to_owned(),
        "足首" | "足首D" => "Foot".to_owned(),
        "足先EX" | "つま先" => "Toes".to_owned(),
        "目" => "Eye".to_owned(),
        _ => {
            // (MMD's thumb starts one joint further in than its fingers.)
            if let Some(part) = rest.strip_prefix("親指") {
                match part {
                    "０" | "0" => "ThumbProximal".to_owned(),
                    "１" | "1" => "ThumbIntermediate".to_owned(),
                    "２" | "2" => "ThumbDistal".to_owned(),
                    _ => return None,
                }
            } else {
                finger(rest, "人指", "Index")
                    .or_else(|| finger(rest, "中指", "Middle"))
                    .or_else(|| finger(rest, "薬指", "Ring"))
                    .or_else(|| finger(rest, "小指", "Little"))?
            }
        }
    };
    Some(format!("{side}{middle}"))
}

/// MMD's names for the face shapes Snapera uses, as `glb_avatar` knows
/// them; others keep their own (the face-shape editor lists them).
fn english_morph(name: &str) -> Option<&'static str> {
    Some(match name {
        "まばたき" => "blink",
        // (Not "ウィンク２", a second, smiling wink many models have: two
        // shapes for one eye would both close it.)
        "ウィンク" | "ｳｨﾝｸ" => "blinkLeft",
        "ウィンク右" | "ｳｨﾝｸ右" => "blinkRight",
        "あ" => "aa",
        "い" => "ih",
        "う" => "ou",
        "え" => "ee",
        "お" => "oh",
        _ => return None,
    })
}

/// The pictures beside the model, by their place from its folder, in
/// small letters with forward slashes; and by file name alone, for paths
/// written for another computer.
fn pictures(folder: &Path) -> (HashMap<String, PathBuf>, HashMap<String, PathBuf>) {
    let (mut by_path, mut by_name) = (HashMap::new(), HashMap::new());
    let mut todo = vec![(folder.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 4 {
                    todo.push((path, depth + 1));
                }
            } else if let Ok(from) = path.strip_prefix(folder) {
                by_path.insert(from.to_string_lossy().replace('\\', "/").to_lowercase(), path.clone());
                by_name.entry(entry.file_name().to_string_lossy().to_lowercase()).or_insert(path);
            }
        }
    }
    (by_path, by_name)
}

/// A picture as PNG (MMD's are often .bmp or .tga, which glTF can't hold).
pub fn as_png(path: &Path) -> Option<Vec<u8>> {
    let data = std::fs::read(path).ok()?;
    if data.starts_with(b"\x89PNG") || data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(data);
    }
    let picture = image::load_from_memory(&data).ok().or_else(|| {
        // (.tga has no mark of its own to be told by.)
        image::load_from_memory_with_format(&data, image::ImageFormat::Tga).ok()
    })?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// A .pmx model as binary glTF.
pub fn pmx_to_glb(path: &Path) -> Result<Vec<u8>, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let (by_path, by_name) = pictures(path.parent().unwrap_or(Path::new(".")));
    to_glb(&data, &|asked: &str| {
        let asked = asked.replace('\\', "/").to_lowercase();
        let found = by_path.get(asked.trim_start_matches("./")).or_else(|| by_name.get(asked.rsplit('/').next().unwrap_or(&asked)))?;
        as_png(found)
    })
}

fn to_glb(data: &[u8], picture: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut m = read(data)?;
    if m.positions.is_empty() || m.bones.is_empty() {
        return Err("it has no mesh or no bones".into());
    }
    // Into glTF's space.
    let turn = |v: [f32; 3], scale: f32| [v[0] * scale, v[1] * scale, -v[2] * scale];
    for p in &mut m.positions {
        *p = turn(*p, UNIT);
    }
    for n in &mut m.normals {
        *n = turn(*n, 1.0);
    }
    for bone in &mut m.bones {
        bone.at = turn(bone.at, UNIT);
    }
    for morph in &mut m.morphs {
        for (_, by) in &mut morph.moves {
            *by = turn(*by, UNIT);
        }
    }
    for face in m.faces.chunks_exact_mut(3) {
        face.swap(1, 2);
    }

    // Bones by the names avatars go by. Where the skin hangs on "D" leg
    // bones, those are the legs (the plain ones only steer them, in MMD).
    let has = |name: &str| m.bones.iter().any(|b| b.name == name);
    let d_legs = has("左足D") && has("右足D");
    let mut names: Vec<String> = Vec::with_capacity(m.bones.len());
    let mut used: HashSet<String> = HashSet::new();
    for bone in &m.bones {
        let plain_leg = d_legs && matches!(bone.name.as_str(), "左足" | "右足" | "左ひざ" | "右ひざ" | "左足首" | "右足首" | "左つま先" | "右つま先");
        let known = if plain_leg { None } else { english_bone(&bone.name) };
        let mut name = known.unwrap_or_else(|| if bone.english.trim().is_empty() || !bone.english.is_ascii() { bone.name.clone() } else { format!("mmd_{}", bone.english) });
        while !used.insert(name.clone()) {
            name.push('_');
        }
        names.push(name);
    }
    // The upper body hangs from the hips, as avatars have it (in MMD both
    // hang from one bone above them).
    let find = |name: &str| names.iter().position(|n| n == name);
    if let (Some(hips), Some(spine)) = (find("Hips"), find("Spine")) {
        let mut above = m.bones[spine].parent;
        let mut under_hips = false;
        let mut steps = 0;
        while let Ok(bone) = usize::try_from(above) {
            if bone == hips {
                under_hips = true;
                break;
            }
            above = m.bones.get(bone).map_or(-1, |b| b.parent);
            steps += 1;
            if steps > m.bones.len() {
                break;
            }
        }
        if !under_hips {
            m.bones[spine].parent = hips as i32;
        }
    }

    let mut pack = crate::convert::fbx_model::Pack::default();
    // Nodes: one per bone (the same numbers), then the armature and the
    // mesh.
    let mut nodes: Vec<Value> = Vec::new();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); m.bones.len()];
    let mut tops = Vec::new();
    for (i, bone) in m.bones.iter().enumerate() {
        match usize::try_from(bone.parent).ok().filter(|p| *p < m.bones.len() && *p != i) {
            Some(parent) => children[parent].push(i),
            None => tops.push(i),
        }
    }
    for (i, bone) in m.bones.iter().enumerate() {
        let from = usize::try_from(bone.parent).ok().filter(|p| *p < m.bones.len() && *p != i).map_or([0.0; 3], |p| m.bones[p].at);
        let mut node = json!({ "name": names[i], "translation": [bone.at[0] - from[0], bone.at[1] - from[1], bone.at[2] - from[2]] });
        if !children[i].is_empty() {
            node["children"] = json!(children[i]);
        }
        nodes.push(node);
    }
    let armature = nodes.len();
    nodes.push(json!({ "name": "Armature", "children": tops }));
    let mesh_node = nodes.len();
    nodes.push(json!({ "name": "Body", "mesh": 0, "skin": 0 }));

    let binds: Vec<f32> = m
        .bones
        .iter()
        .flat_map(|b| [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -b.at[0], -b.at[1], -b.at[2], 1.0])
        .collect();
    let binds = pack.floats(&binds, 16, "MAT4", false);

    // Pictures (each once) and materials.
    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut made: HashMap<i32, Option<(usize, Option<&'static str>)>> = HashMap::new();
    let mut materials: Vec<Value> = Vec::new();
    for material in &m.materials {
        let c = material.color.map(|v| v.clamp(0.0, 1.0));
        let texture = *made.entry(material.texture).or_insert_with(|| {
            let name = m.textures.get(usize::try_from(material.texture).ok()?)?;
            let data = picture(name)?;
            let mode = crate::convert::fbx_model::alpha_mode(&data);
            let mime = if data.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
            let view = pack.view(&data, None);
            images.push(json!({ "bufferView": view, "mimeType": mime }));
            textures.push(json!({ "source": images.len() - 1 }));
            Some((textures.len() - 1, mode))
        });
        // (With a picture, the picture is the color: MMD multiplies the
        // two, but its colors are set for its own lighting and come out
        // dull here.)
        let mut pbr = json!({ "baseColorFactor": [c[0], c[1], c[2], c[3]], "metallicFactor": 0.0, "roughnessFactor": 0.9 });
        let mut mode = None;
        if let Some((index, of_picture)) = texture {
            pbr["baseColorFactor"] = json!([1.0, 1.0, 1.0, c[3]]);
            pbr["baseColorTexture"] = json!({ "index": index });
            mode = of_picture;
        }
        if c[3] < 0.99 {
            mode = Some("BLEND");
        }
        let mut made = json!({ "name": material.name, "pbrMetallicRoughness": pbr, "doubleSided": material.two_sided });
        if let Some(mode) = mode {
            made["alphaMode"] = json!(mode);
        }
        materials.push(made);
    }

    // A piece per material, each with its own points and every face shape.
    let mut primitives: Vec<Value> = Vec::new();
    let mut start = 0;
    for (index, material) in m.materials.iter().enumerate() {
        let end = (start + material.indices).min(m.faces.len());
        let faces = &m.faces[start..end];
        start = end;
        if faces.len() < 3 {
            continue;
        }
        let mut new_of: HashMap<u32, u32> = HashMap::new();
        let mut old: Vec<u32> = Vec::new();
        let indices: Vec<u32> = faces
            .iter()
            .map(|&v| {
                *new_of.entry(v).or_insert_with(|| {
                    old.push(v);
                    old.len() as u32 - 1
                })
            })
            .collect();
        if old.iter().any(|v| *v as usize >= m.positions.len()) {
            return Err("a face names a point that isn't there (the file may be damaged)".into());
        }
        let gather3 = |from: &[[f32; 3]]| old.iter().flat_map(|v| from[*v as usize]).collect::<Vec<f32>>();
        let mut attributes = json!({
            "POSITION": pack.floats(&gather3(&m.positions), 3, "VEC3", true),
            "NORMAL": pack.floats(&gather3(&m.normals), 3, "VEC3", false),
            "TEXCOORD_0": pack.floats(&old.iter().flat_map(|v| m.uvs[*v as usize]).collect::<Vec<f32>>(), 2, "VEC2", false),
        });
        attributes["JOINTS_0"] = json!(pack.joints(&old.iter().flat_map(|v| m.joints[*v as usize]).collect::<Vec<u16>>()));
        attributes["WEIGHTS_0"] = json!(pack.floats(&old.iter().flat_map(|v| m.weights[*v as usize]).collect::<Vec<f32>>(), 4, "VEC4", false));
        let targets: Vec<Value> = m
            .morphs
            .iter()
            .map(|morph| {
                let mut moved = vec![0.0f32; old.len() * 3];
                for (point, by) in &morph.moves {
                    if let Some(new) = new_of.get(point) {
                        let at = *new as usize * 3;
                        moved[at..at + 3].copy_from_slice(by);
                    }
                }
                json!({ "POSITION": pack.floats(&moved, 3, "VEC3", true) })
            })
            .collect();
        let mut primitive = json!({ "attributes": attributes, "indices": pack.indices(&indices), "material": index, "mode": 4 });
        if !targets.is_empty() {
            primitive["targets"] = json!(targets);
        }
        primitives.push(primitive);
    }
    if primitives.is_empty() {
        return Err("none of its materials has any faces".into());
    }
    let shape_names: Vec<String> = m
        .morphs
        .iter()
        .map(|morph| match english_morph(&morph.name) {
            Some(known) => known.to_owned(),
            None if !morph.english.trim().is_empty() && morph.english.is_ascii() => morph.english.clone(),
            None => morph.name.clone(),
        })
        .collect();
    let mut mesh = json!({ "name": "Body", "primitives": primitives });
    if !shape_names.is_empty() {
        mesh["extras"] = json!({ "targetNames": shape_names });
        mesh["weights"] = json!(vec![0.0; shape_names.len()]);
    }

    if pack.bin.len() > u32::MAX as usize {
        return Err("it's too big (over 4 GB)".into());
    }
    let mut doc = json!({
        "asset": { "version": "2.0", "generator": "Snapera Live (from PMX)" },
        "scene": 0,
        "scenes": [{ "nodes": [armature, mesh_node] }],
        "nodes": nodes,
        "meshes": [mesh],
        "skins": [{ "joints": (0..m.bones.len()).collect::<Vec<_>>(), "inverseBindMatrices": binds, "skeleton": armature }],
        "accessors": pack.accessors,
        "bufferViews": pack.views,
        "buffers": [{ "byteLength": pack.bin.len() }],
        "materials": materials,
    });
    if !images.is_empty() {
        doc["images"] = json!(images);
        doc["textures"] = json!(textures);
        doc["samplers"] = json!([{}]);
    }
    // What MMD's physics moved sways on springs (not the avatar's own
    // bones, should a model have bodies on those).
    let swaying: HashSet<usize> = m.swaying.iter().copied().filter(|b| english_bone(&m.bones[*b].name).is_none()).collect();
    crate::convert::sway::add_springs(&mut doc, &swaying);
    Ok(crate::edits::GlbDoc { json: doc, bin: pack.bin }.to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(out: &mut Vec<u8>, s: &str) {
        let units: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        out.extend((units.len() as i32).to_le_bytes());
        out.extend(units);
    }

    fn floats(out: &mut Vec<u8>, v: &[f32]) {
        for f in v {
            out.extend(f.to_le_bytes());
        }
    }

    /// A little model: a body of bones (one-byte indices), a triangle on
    /// the head with a blink, and a strand of hair the physics moves.
    fn model() -> Vec<u8> {
        let mut o = Vec::new();
        o.extend(b"PMX ");
        floats(&mut o, &[2.0]);
        o.extend([8u8, 0, 0, 1, 1, 1, 1, 1, 1]);
        for _ in 0..4 {
            text(&mut o, "");
        }
        let bones: Vec<(&str, i8, [f32; 3])> = vec![
            ("センター", -1, [0.0, 8.0, 0.0]),
            ("下半身", 0, [0.0, 12.0, 0.0]),
            ("上半身", 0, [0.0, 12.0, 0.0]),
            ("上半身2", 2, [0.0, 14.0, 0.0]),
            ("首", 3, [0.0, 16.0, 0.0]),
            ("頭", 4, [0.0, 17.0, 0.0]),
            ("左肩", 3, [0.5, 15.5, 0.0]),
            ("左腕", 6, [1.5, 15.5, 0.0]),
            ("左ひじ", 7, [4.0, 15.5, 0.0]),
            ("左手首", 8, [6.0, 15.5, 0.0]),
            ("右肩", 3, [-0.5, 15.5, 0.0]),
            ("右腕", 10, [-1.5, 15.5, 0.0]),
            ("右ひじ", 11, [-4.0, 15.5, 0.0]),
            ("右手首", 12, [-6.0, 15.5, 0.0]),
            ("左足", 1, [1.0, 11.0, 0.0]),
            ("左ひざ", 14, [1.0, 6.0, 0.0]),
            ("左足首", 15, [1.0, 1.0, 0.0]),
            ("右足", 1, [-1.0, 11.0, 0.0]),
            ("右ひざ", 17, [-1.0, 6.0, 0.0]),
            ("右足首", 18, [-1.0, 1.0, 0.0]),
            ("髪1", 5, [0.0, 18.0, 1.0]),
            ("髪2", 20, [0.0, 16.0, 1.5]),
        ];
        // Points: a triangle on the head.
        o.extend(3i32.to_le_bytes());
        for p in [[0.0f32, 17.0, 0.0], [1.0, 17.0, 0.0], [0.0, 18.0, 0.0]] {
            floats(&mut o, &p);
            floats(&mut o, &[0.0, 0.0, -1.0]);
            floats(&mut o, &[0.0, 0.0]);
            o.extend([0u8, 5]);
            floats(&mut o, &[1.0]);
        }
        o.extend(3i32.to_le_bytes());
        o.extend([0u8, 1, 2]);
        o.extend(0i32.to_le_bytes());
        // One material.
        o.extend(1i32.to_le_bytes());
        text(&mut o, "肌");
        text(&mut o, "skin");
        floats(&mut o, &[1.0, 0.8, 0.7, 1.0]);
        floats(&mut o, &[0.0; 3]);
        floats(&mut o, &[5.0]);
        floats(&mut o, &[0.5; 3]);
        o.push(1);
        floats(&mut o, &[0.0; 4]);
        floats(&mut o, &[1.0]);
        o.extend([0xFFu8, 0xFF, 0, 1, 0]);
        text(&mut o, "");
        o.extend(3i32.to_le_bytes());
        // Bones.
        o.extend((bones.len() as i32).to_le_bytes());
        for (name, parent, at) in &bones {
            text(&mut o, name);
            text(&mut o, "");
            floats(&mut o, at);
            o.push(*parent as u8);
            o.extend(0i32.to_le_bytes());
            o.extend(0u16.to_le_bytes());
            floats(&mut o, &[0.0; 3]);
        }
        // A blink.
        o.extend(1i32.to_le_bytes());
        text(&mut o, "まばたき");
        text(&mut o, "");
        o.extend([2u8, 1]);
        o.extend(1i32.to_le_bytes());
        o.push(2);
        floats(&mut o, &[0.0, -0.5, 0.0]);
        // No display frames; bodies on the two hair bones.
        o.extend(0i32.to_le_bytes());
        o.extend(2i32.to_le_bytes());
        for bone in [20u8, 21] {
            text(&mut o, "髪");
            text(&mut o, "");
            o.push(bone);
            o.extend([0u8, 0, 0, 0]);
            floats(&mut o, &[0.0; 14]);
            o.push(1);
        }
        o.extend(0i32.to_le_bytes());
        o
    }

    #[test]
    fn makes_an_mmd_model_into_an_avatar() {
        let glb = to_glb(&model(), &|_| None).unwrap();
        let doc = crate::edits::GlbDoc::parse(&glb).unwrap();
        let names: Vec<&str> = doc.json["nodes"].as_array().unwrap().iter().filter_map(|n| n["name"].as_str()).collect();
        assert!(names.contains(&"Hips") && names.contains(&"LeftUpperArm") && names.contains(&"RightFoot"));
        // The upper body hangs from the hips now.
        let hips = names.iter().position(|n| *n == "Hips").unwrap();
        let spine = names.iter().position(|n| *n == "Spine").unwrap();
        assert!(doc.json["nodes"][hips]["children"].as_array().unwrap().iter().any(|c| c.as_u64() == Some(spine as u64)));
        // Meters, facing +z: the hair hangs behind (-z).
        let hair = names.iter().position(|n| *n == "髪1").unwrap();
        assert!(doc.json["nodes"][hair]["translation"][2].as_f64().unwrap() < 0.0);
        assert_eq!(doc.json["meshes"][0]["extras"]["targetNames"][0], "blink");
        // The hair sways.
        let springs = doc.json["extensions"]["VRMC_springBone"]["springs"].as_array().unwrap();
        assert_eq!(springs.len(), 1);
        assert_eq!(springs[0]["joints"].as_array().unwrap().len(), 3);
        // And it's a character Snapera can make into an avatar.
        let (_, made) = crate::convert::glb_avatar::to_vrm_with(&glb, "test", "", true).unwrap();
        assert!(made.expressions.iter().any(|e| e == "blink"), "{made:?}");
        assert!(made.missing.is_empty(), "{made:?}");
    }

    #[test]
    fn says_what_it_cant_read() {
        assert!(to_glb(b"Pmd\0\0\0", &|_| None).unwrap_err().contains(".pmd"));
        assert!(to_glb(b"glTF", &|_| None).is_err());
        let mut cut = model();
        cut.truncate(200);
        assert!(to_glb(&cut, &|_| None).unwrap_err().contains("ends early"));
    }

    /// With `SNAPERA_PMX_IN` and `SNAPERA_PMX_OUT` set: makes that model
    /// into a VRM, to look at.
    #[test]
    fn makes_a_pmx_when_asked() {
        let (Ok(from), Ok(to)) = (std::env::var("SNAPERA_PMX_IN"), std::env::var("SNAPERA_PMX_OUT")) else { return };
        let glb = pmx_to_glb(Path::new(&from)).unwrap();
        let (made, what) = crate::convert::glb_avatar::to_vrm_with(&glb, "test", "test", true).unwrap();
        println!("{what:?}");
        std::fs::write(to, made).unwrap();
    }
}
