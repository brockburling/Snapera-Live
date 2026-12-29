//! Avatar editing, file side: what can be edited in a .vrm, the list of
//! edits, and writing a .vrm with the edits applied.
//!
//! - [`GlbDoc`]: a .vrm (binary glTF) split into its JSON and binary data,
//!   and written back.
//! - [`AvatarSummary`]: what the file has that can be edited (materials,
//!   parts, face shapes, expressions, info, textures, humanoid bones).
//! - [`AvatarEdits`]: the user's changes. Plain data, so undo and redo are
//!   copies of it. Values are absolute (a color, a scale factor), and saving
//!   always applies the full list to the file as it was loaded, so saving
//!   twice never stacks changes.
//!
//! Works for VRM 0.x and VRM 1.0 files. No Bevy here; the live preview is in
//! `editing`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Map, Value, json};

// ---------------------------------------------------------------------------
// Edits
// ---------------------------------------------------------------------------

/// Face expressions Snapera drives, which the user can re-bind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Expr {
    Blink,
    BlinkLeft,
    BlinkRight,
    Ah,
    Oh,
}

impl Expr {
    pub const ALL: [Self; 5] = [
        Self::Blink,
        Self::BlinkLeft,
        Self::BlinkRight,
        Self::Ah,
        Self::Oh,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blink => "Blink",
            Self::BlinkLeft => "Blink left",
            Self::BlinkRight => "Blink right",
            Self::Ah => "Mouth \"ah\"",
            Self::Oh => "Mouth \"oh\"",
        }
    }

    fn vrm0(self) -> &'static str {
        match self {
            Self::Blink => "blink",
            Self::BlinkLeft => "blink_l",
            Self::BlinkRight => "blink_r",
            Self::Ah => "a",
            Self::Oh => "o",
        }
    }

    fn vrm1(self) -> &'static str {
        match self {
            Self::Blink => "blink",
            Self::BlinkLeft => "blinkLeft",
            Self::BlinkRight => "blinkRight",
            Self::Ah => "aa",
            Self::Oh => "oh",
        }
    }

    fn from_vrm0(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.vrm0() == name.to_lowercase())
    }

    fn from_vrm1(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.vrm1() == name)
    }
}

/// One face shape (morph target) an expression moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExprBind {
    /// glTF node with the mesh.
    pub node: usize,
    /// Morph target index in that mesh.
    pub morph: usize,
    /// 0 to 1.
    pub weight: f32,
}

/// Color changes to one material. Colors are as stored in the file (linear).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MaterialEdit {
    pub base: Option<[f32; 4]>,
    pub shade: Option<[f32; 3]>,
    pub emissive: Option<[f32; 3]>,
}

impl MaterialEdit {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Body proportions, as size factors (1 = unchanged). Each scales a body
/// part (its length and thickness); the parts below it keep their own size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proportions {
    pub head: f32,
    pub neck: f32,
    pub torso: f32,
    pub shoulders: f32,
    pub arms: f32,
    pub hands: f32,
    pub legs: f32,
    pub feet: f32,
}

impl Default for Proportions {
    fn default() -> Self {
        Self {
            head: 1.0,
            neck: 1.0,
            torso: 1.0,
            shoulders: 1.0,
            arms: 1.0,
            hands: 1.0,
            legs: 1.0,
            feet: 1.0,
        }
    }
}

impl Proportions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Overall size of a humanoid bone (VRM 0.x, VRM 1.0 or Bevy bone names,
    /// any case): the factor of the body part it belongs to.
    pub fn factor(&self, bone: &str) -> f32 {
        let b = bone.to_lowercase();
        let has = |s: &str| b.contains(s);
        if has("eye") || has("jaw") || has("head") {
            self.head
        } else if has("neck") {
            self.neck
        } else if has("thumb")
            || has("index")
            || has("middle")
            || has("ring")
            || has("little")
            || has("hand")
        {
            self.hands
        } else if has("upperarm") || has("lowerarm") {
            self.arms
        } else if has("shoulder") {
            self.shoulders
        } else if has("upperleg") || has("lowerleg") {
            self.legs
        } else if has("foot") || has("toe") {
            self.feet
        } else if has("spine") || has("chest") {
            self.torso
        } else {
            1.0
        }
    }

    /// Local scale for a bone whose nearest humanoid ancestor is `parent`:
    /// its own size divided by what it inherits.
    pub fn local_scale(&self, bone: &str, parent: Option<&str>) -> f32 {
        self.factor(bone) / parent.map_or(1.0, |p| self.factor(p))
    }
}

/// Avatar information shown to people who use the avatar.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Meta {
    pub name: String,
    pub version: String,
    pub author: String,
    pub contact: String,
    /// License name or URL, as stored (shown, not edited).
    pub license: String,
}

/// All of the user's changes to one avatar.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AvatarEdits {
    /// By glTF material index.
    pub materials: BTreeMap<usize, MaterialEdit>,
    /// glTF nodes whose mesh is hidden (removed when saved).
    pub hidden: BTreeSet<usize>,
    pub proportions: Proportions,
    /// Expressions with new face shapes.
    pub expressions: BTreeMap<Expr, Vec<ExprBind>>,
    pub meta: Option<Meta>,
    /// By glTF image index: path of the replacement image (PNG or JPEG).
    pub textures: BTreeMap<usize, String>,
    /// By glTF material index: an image of its own for the material (an AI
    /// texture), shown as its color and shade texture. Works on materials
    /// that had no texture, and leaves shared textures alone.
    pub material_textures: BTreeMap<usize, String>,
    /// Limbs removed for good (keys of `settings::LIMBS`): their bone is
    /// saved at almost no size, so the limb folds into its joint.
    pub removed_limbs: BTreeSet<String>,
}

impl AvatarEdits {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Number of things changed, for the "unsaved changes" label.
    pub fn count(&self) -> usize {
        self.materials.values().filter(|m| !m.is_empty()).count()
            + self.hidden.len()
            + usize::from(!self.proportions.is_default())
            + self.expressions.len()
            + usize::from(self.meta.is_some())
            + self.textures.len()
            + self.material_textures.len()
            + self.removed_limbs.len()
    }
}

/// Appends `value` to the array `json[key]` (made if missing); its index.
fn push(json: &mut Value, key: &str, value: Value) -> usize {
    if !json[key].is_array() {
        json[key] = json!([]);
    }
    let list = json[key].as_array_mut().expect("just made an array");
    list.push(value);
    list.len() - 1
}

// ---------------------------------------------------------------------------
// Summary of the file
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct MaterialInfo {
    pub index: usize,
    pub name: String,
    pub base: [f32; 4],
    /// MToon shade color (None for plain glTF materials).
    pub shade: Option<[f32; 3]>,
    pub emissive: [f32; 3],
    /// glTF image of the main (color) texture.
    pub image: Option<usize>,
    /// MToon shading shift and toony, as VRM 1.0 values (0.x values are
    /// converted).
    pub shading: Option<[f32; 2]>,
}

/// A piece of the avatar with its own mesh (body, hair, glasses...).
#[derive(Clone, Debug, PartialEq)]
pub struct PartInfo {
    pub node: usize,
    pub name: String,
    /// Number of face shapes (morph targets).
    pub morphs: usize,
}

/// One face shape (morph target).
#[derive(Clone, Debug, PartialEq)]
pub struct MorphInfo {
    pub node: usize,
    pub morph: usize,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageInfo {
    pub index: usize,
    pub name: String,
    pub mime: String,
    pub bytes: usize,
}

/// What a .vrm file has that can be edited.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AvatarSummary {
    pub vrm1: bool,
    pub materials: Vec<MaterialInfo>,
    pub parts: Vec<PartInfo>,
    pub morphs: Vec<MorphInfo>,
    pub expressions: BTreeMap<Expr, Vec<ExprBind>>,
    pub meta: Meta,
    pub images: Vec<ImageInfo>,
    /// Node names, as Bevy names the entities ("Node12" when unnamed).
    pub node_names: Vec<String>,
    /// Humanoid bone name and node.
    pub humanoid: Vec<(String, usize)>,
    /// VRM 0.x material property index to glTF material index.
    pub mtoon_props: Vec<Option<usize>>,
    /// glTF texture index to image index.
    pub texture_images: Vec<Option<usize>>,
    /// Made by Snapera's base avatar generator (Create → Shape).
    pub is_snapera_base: bool,
}

impl AvatarSummary {
    pub fn material(&self, index: usize) -> Option<&MaterialInfo> {
        self.materials.iter().find(|m| m.index == index)
    }

    /// Expression binds after edits.
    pub fn binds<'a>(&'a self, edits: &'a AvatarEdits, expr: Expr) -> &'a [ExprBind] {
        edits
            .expressions
            .get(&expr)
            .or_else(|| self.expressions.get(&expr))
            .map_or(&[], Vec::as_slice)
    }
}

// ---------------------------------------------------------------------------
// The file
// ---------------------------------------------------------------------------

/// A .vrm (binary glTF) as JSON plus binary data.
#[derive(Clone, Debug)]
pub struct GlbDoc {
    pub json: Value,
    pub bin: Vec<u8>,
}

fn index(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok())
}

fn floats<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let a = v.as_array()?;
    let mut out = [0.0; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = a.get(i)?.as_f64()? as f32;
    }
    Some(out)
}

fn to_json(v: &[f32]) -> Value {
    Value::Array(v.iter().map(|x| json!(f64::from(*x))).collect())
}

/// Sets `obj[key]`, making `obj` an object if it isn't one.
fn set(obj: &mut Value, key: &str, value: Value) {
    if !obj.is_object() {
        *obj = Value::Object(Map::new());
    }
    obj[key] = value;
}

fn to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(c: f32) -> f32 {
    let c = c.max(0.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn image_mime(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else {
        None
    }
}

impl GlbDoc {
    /// Splits binary glTF into JSON and the binary chunk.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let u32_at = |o: usize| -> Option<u32> {
            bytes
                .get(o..o + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        if bytes.get(0..4) != Some(b"glTF") {
            return Err("not a binary glTF / VRM file".into());
        }
        let total = (u32_at(8).ok_or("truncated file")? as usize).min(bytes.len());
        let mut offset = 12;
        let mut json = None;
        let mut bin = Vec::new();
        while offset + 8 <= total {
            let len = u32_at(offset).ok_or("truncated chunk")? as usize;
            let kind = u32_at(offset + 4).ok_or("truncated chunk")?;
            let data = bytes
                .get(offset + 8..offset + 8 + len)
                .ok_or("chunk runs past the end of the file")?;
            match kind {
                0x4E4F_534A => {
                    json = Some(
                        serde_json::from_slice::<Value>(data)
                            .map_err(|e| format!("bad JSON: {e}"))?,
                    );
                }
                0x004E_4942 => bin = data.to_vec(),
                _ => {}
            }
            offset += 8 + len;
        }
        let json = json.ok_or("no JSON chunk")?;
        Ok(Self { json, bin })
    }

    /// Writes binary glTF.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut json = serde_json::to_vec(&self.json).unwrap_or_default();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut bin = self.bin.clone();
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let has_bin = !bin.is_empty();
        let total = 12 + 8 + json.len() + if has_bin { 8 + bin.len() } else { 0 };
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        out.extend_from_slice(&json);
        if has_bin {
            out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
            out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
            out.extend_from_slice(&bin);
        }
        out
    }

    fn vrm1(&self) -> bool {
        self.json["extensions"]["VRMC_vrm"].is_object()
    }

    fn nodes(&self) -> &[Value] {
        self.json["nodes"].as_array().map_or(&[], Vec::as_slice)
    }

    /// Node name as Bevy names its entity.
    fn node_name(&self, i: usize) -> String {
        self.nodes()
            .get(i)
            .and_then(|n| n["name"].as_str())
            .map_or_else(|| format!("Node{i}"), str::to_owned)
    }

    fn texture_image(&self, texture: usize) -> Option<usize> {
        index(&self.json["textures"][texture]["source"])
    }

    /// VRM 0.x: each material property's glTF material (matched by name,
    /// else by position).
    fn mtoon_props(&self) -> Vec<Option<usize>> {
        let materials = self.json["materials"].as_array().map_or(&[][..], Vec::as_slice);
        let props = self.json["extensions"]["VRM"]["materialProperties"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        props
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let name = p["name"].as_str();
                materials
                    .iter()
                    .position(|m| name.is_some() && m["name"].as_str() == name)
                    .or((i < materials.len()).then_some(i))
            })
            .collect()
    }

    /// Bytes and MIME type of an image stored in the file.
    pub fn image_bytes(&self, image: usize) -> Option<(&[u8], String)> {
        let img = &self.json["images"][image];
        let view = &self.json["bufferViews"][index(&img["bufferView"])?];
        let start = index(&view["byteOffset"]).unwrap_or(0);
        let len = index(&view["byteLength"])?;
        let data = self.bin.get(start..start + len)?;
        let mime = img["mimeType"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| image_mime(data).map(str::to_owned))
            .unwrap_or_default();
        Some((data, mime))
    }

    pub fn summary(&self) -> AvatarSummary {
        let j = &self.json;
        let vrm1 = self.vrm1();
        let nodes = self.nodes();
        let node_names = (0..nodes.len()).map(|i| self.node_name(i)).collect();
        let texture_images = (0..j["textures"].as_array().map_or(0, Vec::len))
            .map(|t| self.texture_image(t))
            .collect();

        // Materials, from plain glTF first.
        let mut materials: Vec<MaterialInfo> = j["materials"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let pbr = &m["pbrMetallicRoughness"];
                let mtoon = &m["extensions"]["VRMC_materials_mtoon"];
                MaterialInfo {
                    index: i,
                    name: m["name"]
                        .as_str()
                        .map_or_else(|| format!("Material {i}"), str::to_owned),
                    base: floats(&pbr["baseColorFactor"]).unwrap_or([1.0; 4]),
                    shade: mtoon.is_object().then(|| {
                        floats(&mtoon["shadeColorFactor"]).unwrap_or([0.0; 3])
                    }),
                    emissive: floats(&m["emissiveFactor"]).unwrap_or([0.0; 3]),
                    image: index(&pbr["baseColorTexture"]["index"])
                        .and_then(|t| self.texture_image(t)),
                    shading: mtoon.is_object().then(|| {
                        [
                            mtoon["shadingShiftFactor"].as_f64().unwrap_or(0.0) as f32,
                            mtoon["shadingToonyFactor"].as_f64().unwrap_or(0.9) as f32,
                        ]
                    }),
                }
            })
            .collect();
        // VRM 0.x MToon properties hold the colors Snapera actually shows.
        let mtoon_props = self.mtoon_props();
        let props = j["extensions"]["VRM"]["materialProperties"].as_array();
        for (p, target) in props.into_iter().flatten().zip(&mtoon_props) {
            let Some(m) = target.and_then(|t| materials.get_mut(t)) else {
                continue;
            };
            if p["shader"].as_str() != Some("VRM/MToon") {
                continue;
            }
            // 0.x MToon colors are sRGB; everything here is linear.
            let v = &p["vectorProperties"];
            if let Some([r, g, b, a]) = floats(&v["_Color"]) {
                m.base = [to_linear(r), to_linear(g), to_linear(b), a];
            }
            m.shade = Some(floats::<3>(&v["_ShadeColor"]).unwrap_or([0.0; 3]).map(to_linear));
            if let Some(e) = floats::<3>(&v["_EmissionColor"]) {
                m.emissive = e.map(to_linear);
            }
            let fl = &p["floatProperties"];
            let (shift, toony) = crate::vrm1::shading_from_vrm0(
                fl["_ShadeShift"].as_f64().unwrap_or(0.0) as f32,
                fl["_ShadeToony"].as_f64().unwrap_or(0.9) as f32,
            );
            m.shading = Some([shift, toony]);
            if let Some(t) = index(&p["textureProperties"]["_MainTex"]) {
                m.image = self.texture_image(t);
            }
        }

        // Parts and face shapes.
        let mut parts = Vec::new();
        let mut morphs = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            let Some(mesh) = index(&node["mesh"]) else {
                continue;
            };
            let m = &j["meshes"][mesh];
            let count = m["primitives"][0]["targets"].as_array().map_or(0, Vec::len);
            let names = m["extras"]["targetNames"]
                .as_array()
                .or_else(|| m["primitives"][0]["extras"]["targetNames"].as_array());
            for k in 0..count {
                let name = names
                    .and_then(|n| n.get(k))
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("Shape {k}"), str::to_owned);
                morphs.push(MorphInfo {
                    node: i,
                    morph: k,
                    name,
                });
            }
            parts.push(PartInfo {
                node: i,
                name: node["name"]
                    .as_str()
                    .or_else(|| m["name"].as_str())
                    .map_or_else(|| format!("Part {i}"), str::to_owned),
                morphs: count,
            });
        }

        // Expressions.
        let mut expressions: BTreeMap<Expr, Vec<ExprBind>> = BTreeMap::new();
        let groups = j["extensions"]["VRM"]["blendShapeMaster"]["blendShapeGroups"].as_array();
        for group in groups.into_iter().flatten() {
            let Some(expr) = group["presetName"].as_str().and_then(Expr::from_vrm0) else {
                continue;
            };
            for bind in group["binds"].as_array().into_iter().flatten() {
                let (Some(mesh), Some(morph)) = (index(&bind["mesh"]), index(&bind["index"]))
                else {
                    continue;
                };
                let weight = bind["weight"].as_f64().unwrap_or(100.0) as f32 / 100.0;
                for (n, node) in nodes.iter().enumerate() {
                    if index(&node["mesh"]) == Some(mesh) {
                        expressions.entry(expr).or_default().push(ExprBind {
                            node: n,
                            morph,
                            weight,
                        });
                    }
                }
            }
        }
        let presets = j["extensions"]["VRMC_vrm"]["expressions"]["preset"].as_object();
        for (name, e) in presets.into_iter().flatten() {
            let Some(expr) = Expr::from_vrm1(name) else {
                continue;
            };
            for bind in e["morphTargetBinds"].as_array().into_iter().flatten() {
                let (Some(node), Some(morph)) = (index(&bind["node"]), index(&bind["index"]))
                else {
                    continue;
                };
                expressions.entry(expr).or_default().push(ExprBind {
                    node,
                    morph,
                    weight: bind["weight"].as_f64().unwrap_or(1.0) as f32,
                });
            }
        }

        // Info.
        let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
        let meta = if vrm1 {
            let m = &j["extensions"]["VRMC_vrm"]["meta"];
            Meta {
                name: s(&m["name"]),
                version: s(&m["version"]),
                author: m["authors"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default(),
                contact: s(&m["contactInformation"]),
                license: s(&m["licenseUrl"]),
            }
        } else {
            let m = &j["extensions"]["VRM"]["meta"];
            Meta {
                name: s(&m["title"]),
                version: s(&m["version"]),
                author: s(&m["author"]),
                contact: s(&m["contactInformation"]),
                license: s(&m["licenseName"]),
            }
        };

        let images = j["images"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .enumerate()
            .map(|(i, img)| {
                let (bytes, mime) = self
                    .image_bytes(i)
                    .map_or((0, String::new()), |(d, m)| (d.len(), m));
                ImageInfo {
                    index: i,
                    name: img["name"]
                        .as_str()
                        .map_or_else(|| format!("Image {i}"), str::to_owned),
                    mime,
                    bytes,
                }
            })
            .collect();

        let mut humanoid = Vec::new();
        if let Some(bones) = j["extensions"]["VRM"]["humanoid"]["humanBones"].as_array() {
            for b in bones {
                if let (Some(name), Some(node)) = (b["bone"].as_str(), index(&b["node"])) {
                    humanoid.push((name.to_owned(), node));
                }
            }
        }
        if let Some(bones) = j["extensions"]["VRMC_vrm"]["humanoid"]["humanBones"].as_object() {
            for (name, b) in bones {
                if let Some(node) = index(&b["node"]) {
                    humanoid.push((name.clone(), node));
                }
            }
        }

        AvatarSummary {
            vrm1,
            materials,
            parts,
            morphs,
            expressions,
            meta,
            images,
            node_names,
            humanoid,
            mtoon_props,
            texture_images,
            is_snapera_base: self.json["extras"]["snaperaBase"].is_object(),
        }
    }

    /// Applies the edits. `read` loads a replacement image file.
    pub fn apply(
        &mut self,
        edits: &AvatarEdits,
        read: impl Fn(&str) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let vrm1 = self.vrm1();
        let summary = self.summary();

        // Materials.
        let mtoon_props = summary.mtoon_props.clone();
        for (&i, e) in &edits.materials {
            if e.is_empty() || self.json["materials"].get(i).is_none() {
                continue;
            }
            let m = &mut self.json["materials"][i];
            if let Some(base) = e.base {
                set(&mut m["pbrMetallicRoughness"], "baseColorFactor", to_json(&base));
            }
            if let Some(emissive) = e.emissive {
                m["emissiveFactor"] = to_json(&emissive);
            }
            if vrm1
                && let Some(shade) = e.shade
                && m["extensions"]["VRMC_materials_mtoon"].is_object()
            {
                m["extensions"]["VRMC_materials_mtoon"]["shadeColorFactor"] = to_json(&shade);
            }
            for (p, target) in mtoon_props.iter().enumerate() {
                if *target != Some(i) {
                    continue;
                }
                let v = &mut self.json["extensions"]["VRM"]["materialProperties"][p]
                    ["vectorProperties"];
                // 0.x MToon stores sRGB colors.
                if let Some([r, g, b, a]) = e.base {
                    set(v, "_Color", to_json(&[to_srgb(r), to_srgb(g), to_srgb(b), a]));
                }
                if let Some([r, g, b]) = e.shade {
                    set(v, "_ShadeColor", to_json(&[to_srgb(r), to_srgb(g), to_srgb(b), 1.0]));
                }
                if let Some([r, g, b]) = e.emissive {
                    set(v, "_EmissionColor", to_json(&[to_srgb(r), to_srgb(g), to_srgb(b), 1.0]));
                }
            }
        }

        // Hidden parts lose their mesh.
        for &n in &edits.hidden {
            if let Some(node) = self.json["nodes"].get_mut(n).and_then(Value::as_object_mut) {
                node.remove("mesh");
                node.remove("skin");
            }
        }

        // Proportions: a scale on each humanoid bone.
        if !edits.proportions.is_default() {
            let mut parent = HashMap::new();
            for (i, node) in self.nodes().iter().enumerate() {
                for c in node["children"].as_array().into_iter().flatten() {
                    if let Some(c) = index(c) {
                        parent.insert(c, i);
                    }
                }
            }
            let bone_of: HashMap<usize, &str> = summary
                .humanoid
                .iter()
                .map(|(name, node)| (*node, name.as_str()))
                .collect();
            for (name, node) in &summary.humanoid {
                // Nearest humanoid ancestor.
                let mut up = parent.get(node).copied();
                while let Some(p) = up {
                    if bone_of.contains_key(&p) {
                        break;
                    }
                    up = parent.get(&p).copied();
                }
                let s = edits
                    .proportions
                    .local_scale(name, up.and_then(|p| bone_of.get(&p).copied()));
                if (s - 1.0).abs() < 1e-5 {
                    continue;
                }
                let n = &mut self.json["nodes"][*node];
                if n.get("matrix").is_some() {
                    return Err(format!(
                        "bone \"{name}\" uses a matrix; resizing it isn't supported"
                    ));
                }
                let old = floats::<3>(&n["scale"]).unwrap_or([1.0; 3]);
                n["scale"] = to_json(&[old[0] * s, old[1] * s, old[2] * s]);
            }
        }

        // Removed limbs: their bone at almost no size.
        for (key, _, root) in crate::LIMBS {
            if !edits.removed_limbs.contains(key) {
                continue;
            }
            let Some((_, node)) = summary.humanoid.iter().find(|(name, _)| name.eq_ignore_ascii_case(root)) else {
                continue;
            };
            let n = &mut self.json["nodes"][*node];
            if n.get("matrix").is_some() {
                return Err(format!("bone \"{root}\" uses a matrix; removing it isn't supported"));
            }
            let old = floats::<3>(&n["scale"]).unwrap_or([1.0; 3]);
            n["scale"] = to_json(&old.map(|v| v * 0.001));
        }

        // Expressions.
        let mesh_of = |doc: &Self, node: usize| index(&doc.json["nodes"][node]["mesh"]);
        for (expr, binds) in &edits.expressions {
            if vrm1 {
                let presets = &mut self.json["extensions"]["VRMC_vrm"]["expressions"]["preset"];
                if !presets.is_object() {
                    set(
                        &mut self.json["extensions"]["VRMC_vrm"]["expressions"],
                        "preset",
                        json!({}),
                    );
                }
                let list: Vec<Value> = binds
                    .iter()
                    .map(|b| json!({"node": b.node, "index": b.morph, "weight": f64::from(b.weight)}))
                    .collect();
                let e = &mut self.json["extensions"]["VRMC_vrm"]["expressions"]["preset"]
                    [expr.vrm1()];
                set(e, "morphTargetBinds", Value::Array(list));
            } else {
                let list: Vec<Value> = binds
                    .iter()
                    .filter_map(|b| {
                        mesh_of(self, b.node).map(|mesh| {
                            json!({"mesh": mesh, "index": b.morph, "weight": f64::from(b.weight * 100.0)})
                        })
                    })
                    .collect();
                let master = &mut self.json["extensions"]["VRM"]["blendShapeMaster"];
                if !master["blendShapeGroups"].is_array() {
                    set(master, "blendShapeGroups", json!([]));
                }
                let groups = master["blendShapeGroups"]
                    .as_array_mut()
                    .ok_or("blend shape groups aren't a list")?;
                let found = groups.iter().position(|g| {
                    g["presetName"].as_str().and_then(Expr::from_vrm0) == Some(*expr)
                });
                match found {
                    Some(g) => groups[g]["binds"] = Value::Array(list),
                    None => groups.push(json!({
                        "name": expr.vrm0().to_uppercase(),
                        "presetName": expr.vrm0(),
                        "binds": list,
                        "materialValues": [],
                        "isBinary": false,
                    })),
                }
            }
        }

        // Info.
        if let Some(meta) = &edits.meta {
            if vrm1 {
                let m = &mut self.json["extensions"]["VRMC_vrm"]["meta"];
                set(m, "name", json!(meta.name));
                set(m, "version", json!(meta.version));
                let authors: Vec<&str> = meta
                    .author
                    .split(',')
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                    .collect();
                // VRM 1.0 requires at least one author.
                set(
                    m,
                    "authors",
                    if authors.is_empty() {
                        json!(["Unknown"])
                    } else {
                        json!(authors)
                    },
                );
                set(m, "contactInformation", json!(meta.contact));
            } else {
                let m = &mut self.json["extensions"]["VRM"]["meta"];
                set(m, "title", json!(meta.name));
                set(m, "version", json!(meta.version));
                set(m, "author", json!(meta.author));
                set(m, "contactInformation", json!(meta.contact));
            }
        }

        // Textures: replace image data, then lay the binary chunk out again.
        let mut replaced: HashMap<usize, (Vec<u8>, &'static str)> = HashMap::new();
        for (&image, path) in &edits.textures {
            let data = read(path)?;
            let mime =
                image_mime(&data).ok_or_else(|| format!("{path} isn't a PNG or JPEG image"))?;
            replaced.insert(image, (data, mime));
        }
        // Materials given an image of their own: a new image and texture each.
        for (&material, path) in &edits.material_textures {
            if !self.json["materials"].get(material).is_some_and(Value::is_object) {
                continue;
            }
            let data = read(path)?;
            let mime =
                image_mime(&data).ok_or_else(|| format!("{path} isn't a PNG or JPEG image"))?;
            let image = push(&mut self.json, "images", json!({ "name": format!("material{material}") }));
            let texture = push(&mut self.json, "textures", json!({ "source": image }));
            let m = &mut self.json["materials"][material];
            m["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": texture });
            if vrm1 && m["extensions"]["VRMC_materials_mtoon"].is_object() {
                m["extensions"]["VRMC_materials_mtoon"]["shadeMultiplyTexture"] =
                    json!({ "index": texture });
            }
            for (p, target) in mtoon_props.iter().enumerate() {
                if *target != Some(material) {
                    continue;
                }
                let props = &mut self.json["extensions"]["VRM"]["materialProperties"][p];
                if props.is_object() {
                    props["textureProperties"]["_MainTex"] = json!(texture);
                    props["textureProperties"]["_ShadeTexture"] = json!(texture);
                }
            }
            replaced.insert(image, (data, mime));
        }
        if !replaced.is_empty() {
            self.replace_images(replaced)?;
        }
        Ok(())
    }

    /// Puts new data into images, then rebuilds the binary chunk so every
    /// buffer view is contiguous again (no leftover old image data).
    fn replace_images(
        &mut self,
        mut replaced: HashMap<usize, (Vec<u8>, &'static str)>,
    ) -> Result<(), String> {
        let buffers = self.json["buffers"].as_array().map_or(0, Vec::len);
        if buffers > 1 {
            return Err("files with more than one buffer aren't supported".into());
        }
        let views_len = self.json["bufferViews"].as_array().map_or(0, Vec::len);
        // Images without their own buffer view get a new one.
        let mut extra = Vec::new();
        for (&image, (data, mime)) in &mut replaced {
            let img = &mut self.json["images"][image];
            if !img.is_object() {
                return Err(format!("image {image} doesn't exist"));
            }
            img["mimeType"] = json!(mime);
            if let Some(obj) = img.as_object_mut() {
                obj.remove("uri");
            }
            if index(&img["bufferView"]).is_none() {
                img["bufferView"] = json!(views_len + extra.len());
                extra.push(std::mem::take(data));
            }
        }
        let mut new_data: HashMap<usize, Vec<u8>> = HashMap::new();
        for (image, (data, _)) in replaced {
            if let Some(v) = index(&self.json["images"][image]["bufferView"])
                && v < views_len
            {
                new_data.insert(v, data);
            }
        }
        let mut views: Vec<Value> = self.json["bufferViews"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut bin = Vec::with_capacity(self.bin.len());
        for (i, view) in views.iter_mut().enumerate() {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            let start = index(&view["byteOffset"]).unwrap_or(0);
            let len = index(&view["byteLength"]).unwrap_or(0);
            let data: &[u8] = match new_data.get(&i) {
                Some(d) => d,
                None => self
                    .bin
                    .get(start..start + len)
                    .ok_or("a buffer view runs past the data")?,
            };
            view["byteOffset"] = json!(bin.len());
            view["byteLength"] = json!(data.len());
            if new_data.contains_key(&i)
                && let Some(obj) = view.as_object_mut()
            {
                obj.remove("byteStride");
                obj.remove("target");
            }
            bin.extend_from_slice(data);
        }
        for data in extra {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len()}));
            bin.extend_from_slice(&data);
        }
        self.json["bufferViews"] = Value::Array(views);
        if self.json["buffers"].as_array().is_none_or(Vec::is_empty) {
            self.json["buffers"] = json!([{}]);
        }
        self.json["buffers"][0]["byteLength"] = json!(bin.len());
        self.bin = bin;
        Ok(())
    }
}

/// A file name for "Save as new": the name typed, made safe for Windows.
pub fn file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_().".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "Avatar".to_owned()
    } else {
        trimmed.chars().take(80).collect()
    }
}

/// "2026-11-20 18-05-09" from seconds since 1970 (UTC), for backup names.
pub fn timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}-{:02}-{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> GlbDoc {
        let bytes = std::fs::read("../../assets/avatar.vrm").expect("sample avatar");
        GlbDoc::parse(&bytes).expect("parses")
    }

    /// A 1×1 PNG.
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn round_trips_unchanged() {
        let doc = sample();
        let again = GlbDoc::parse(&doc.to_bytes()).expect("written file parses");
        assert_eq!(doc.json, again.json);
        assert_eq!(doc.bin.len().div_ceil(4), again.bin.len().div_ceil(4));
        assert_eq!(doc.summary(), again.summary());
    }

    #[test]
    fn summarizes_the_sample() {
        let s = sample().summary();
        assert!(!s.vrm1);
        assert_eq!(s.materials.len(), 1);
        assert!(s.materials[0].shade.is_some(), "MToon material");
        assert_eq!(s.materials[0].image, Some(0));
        assert_eq!(s.parts.len(), 1);
        assert_eq!(s.morphs.len(), 16);
        assert!(s.morphs.iter().any(|m| m.name.contains("blink")));
        assert_eq!(s.expressions[&Expr::Blink][0].morph, 14);
        assert_eq!(s.meta.license, "CC0");
        assert!(s.humanoid.iter().any(|(b, _)| b == "head"));
    }

    #[test]
    fn saves_colors_info_and_expressions() {
        let mut doc = sample();
        let s = doc.summary();
        let node = s.parts[0].node;
        let mut edits = AvatarEdits::default();
        edits.materials.insert(
            0,
            MaterialEdit {
                base: Some([1.0, 0.0, 0.0, 1.0]),
                shade: Some([0.5, 0.0, 0.0]),
                emissive: None,
            },
        );
        edits.expressions.insert(
            Expr::Oh,
            vec![ExprBind {
                node,
                morph: 3,
                weight: 0.5,
            }],
        );
        edits.expressions.insert(
            Expr::BlinkLeft,
            vec![ExprBind {
                node,
                morph: 14,
                weight: 1.0,
            }],
        );
        edits.meta = Some(Meta {
            name: "Red Potato".into(),
            ..s.meta.clone()
        });
        doc.apply(&edits, |_| Err("no files".into())).expect("applies");
        let saved = GlbDoc::parse(&doc.to_bytes()).expect("parses").summary();
        assert_eq!(saved.materials[0].base, [1.0, 0.0, 0.0, 1.0]);
        let shade = saved.materials[0].shade.unwrap();
        assert!((shade[0] - 0.5).abs() < 1e-4 && shade[1].abs() < 1e-6);
        assert_eq!(saved.meta.name, "Red Potato");
        assert_eq!(saved.meta.license, "CC0");
        assert_eq!(saved.expressions[&Expr::Oh], edits.expressions[&Expr::Oh]);
        // A group that didn't exist before is created.
        assert_eq!(saved.expressions[&Expr::BlinkLeft][0].morph, 14);
    }

    #[test]
    fn saves_hidden_parts_and_proportions() {
        let mut doc = sample();
        let s = doc.summary();
        let head = s.humanoid.iter().find(|(b, _)| b == "head").map(|(_, n)| *n).unwrap();
        let mut edits = AvatarEdits::default();
        edits.proportions.head = 1.2;
        edits.hidden.insert(s.parts[0].node);
        doc.apply(&edits, |_| Err("no files".into())).expect("applies");
        let saved = GlbDoc::parse(&doc.to_bytes()).expect("parses");
        let scale = floats::<3>(&saved.json["nodes"][head]["scale"]).unwrap();
        assert!((scale[0] - 1.2).abs() < 1e-5);
        assert!(saved.summary().parts.is_empty());
    }

    #[test]
    fn replaces_a_texture_and_keeps_the_mesh_data() {
        let mut doc = sample();
        let before = doc.clone();
        let mut edits = AvatarEdits::default();
        edits.textures.insert(0, "new.png".into());
        doc.apply(&edits, |p| {
            assert_eq!(p, "new.png");
            Ok(PNG.to_vec())
        })
        .expect("applies");
        let saved = GlbDoc::parse(&doc.to_bytes()).expect("parses");
        assert_eq!(saved.image_bytes(0).unwrap().0, PNG);
        // The old image is gone, not left behind (allowing for padding).
        let old = before.image_bytes(0).unwrap().0.len();
        let expected = before.bin.len() - old + PNG.len();
        assert!(saved.bin.len().abs_diff(expected) <= 4 * 64, "{} vs {expected}", saved.bin.len());
        // Every other buffer view still has the same bytes.
        let views = before.json["bufferViews"].as_array().unwrap();
        let image_view = index(&before.json["images"][0]["bufferView"]).unwrap();
        for (i, v) in views.iter().enumerate() {
            if i == image_view {
                continue;
            }
            let get = |doc: &GlbDoc, i: usize| {
                let v = &doc.json["bufferViews"][i];
                let s = index(&v["byteOffset"]).unwrap_or(0);
                doc.bin[s..s + index(&v["byteLength"]).unwrap()].to_vec()
            };
            assert_eq!(get(&before, i), get(&saved, i), "view {i} ({v})");
        }
    }

    #[test]
    fn gives_a_material_its_own_texture() {
        let mut doc = sample();
        let images = doc.json["images"].as_array().map_or(0, Vec::len);
        let mut edits = AvatarEdits::default();
        edits.material_textures.insert(0, "ai.png".into());
        doc.apply(&edits, |_| Ok(PNG.to_vec())).expect("applies");
        let saved = GlbDoc::parse(&doc.to_bytes()).expect("parses");
        // A new image, used by the material (and its VRM 0.x MToon colors).
        assert_eq!(saved.json["images"].as_array().unwrap().len(), images + 1);
        assert_eq!(saved.image_bytes(images).unwrap().0, PNG);
        let texture = index(&saved.json["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["index"]).unwrap();
        assert_eq!(saved.texture_image(texture), Some(images));
        let props = &saved.json["extensions"]["VRM"]["materialProperties"];
        let p = saved.summary().mtoon_props.iter().position(|m| *m == Some(0)).unwrap();
        assert_eq!(index(&props[p]["textureProperties"]["_MainTex"]), Some(texture));
        assert!(!saved.to_bytes().is_empty());
        assert!(!saved.json.to_string().contains("null"), "no nulls");
    }

    #[test]
    fn edits_vrm1_json() {
        let mut doc = GlbDoc {
            json: json!({
                "asset": {"version": "2.0"},
                "nodes": [{"name": "Face", "mesh": 0}],
                "meshes": [{"primitives": [{"targets": [{}, {}]}]}],
                "materials": [{"name": "Skin", "extensions": {"VRMC_materials_mtoon": {"shadeColorFactor": [0.1, 0.1, 0.1]}}}],
                "extensions": {"VRMC_vrm": {
                    "meta": {"name": "A", "authors": ["Me"], "licenseUrl": "https://vrm.dev/licenses/1.0/"},
                    "humanoid": {"humanBones": {"head": {"node": 0}}},
                    "expressions": {"preset": {"aa": {"morphTargetBinds": [{"node": 0, "index": 1, "weight": 1.0}]}}}
                }}
            }),
            bin: Vec::new(),
        };
        let s = doc.summary();
        assert!(s.vrm1);
        assert_eq!(s.expressions[&Expr::Ah][0].morph, 1);
        let mut edits = AvatarEdits::default();
        edits.materials.insert(0, MaterialEdit { shade: Some([0.9, 0.2, 0.2]), ..Default::default() });
        edits.expressions.insert(Expr::Blink, vec![ExprBind { node: 0, morph: 0, weight: 1.0 }]);
        edits.meta = Some(Meta { name: "B".into(), author: "".into(), ..s.meta });
        doc.apply(&edits, |_| Err("none".into())).unwrap();
        let s = doc.summary();
        assert_eq!(s.materials[0].shade, Some([0.9, 0.2, 0.2]));
        assert_eq!(s.expressions[&Expr::Blink][0].morph, 0);
        assert_eq!(s.meta.name, "B");
        assert_eq!(doc.json["extensions"]["VRMC_vrm"]["meta"]["authors"], json!(["Unknown"]));
    }

    fn has_null(v: &Value) -> bool {
        match v {
            Value::Null => true,
            Value::Array(a) => a.iter().any(has_null),
            Value::Object(o) => o.values().any(has_null),
            _ => false,
        }
    }

    #[test]
    fn saving_every_kind_of_edit_writes_no_nulls() {
        let mut doc = sample();
        let s = doc.summary();
        let mut edits = AvatarEdits::default();
        edits.materials.insert(0, MaterialEdit { base: Some([0.2; 4]), shade: Some([0.1; 3]), emissive: Some([0.3; 3]) });
        edits.hidden.insert(s.parts[0].node);
        edits.proportions.arms = 1.1;
        edits.expressions.insert(Expr::BlinkRight, vec![ExprBind { node: s.parts[0].node, morph: 1, weight: 0.5 }]);
        edits.meta = Some(Meta { name: "X".into(), ..s.meta.clone() });
        edits.textures.insert(0, "x.png".into());
        doc.apply(&edits, |_| Ok(PNG.to_vec())).unwrap();
        assert!(!has_null(&doc.json));
    }

    #[test]
    fn proportions_compensate_children() {
        let p = Proportions {
            arms: 1.2,
            hands: 1.0,
            ..Proportions::default()
        };
        assert!((p.local_scale("leftUpperArm", Some("leftShoulder")) - 1.2).abs() < 1e-6);
        assert!((p.local_scale("leftLowerArm", Some("leftUpperArm")) - 1.0).abs() < 1e-6);
        assert!((p.local_scale("leftHand", Some("leftLowerArm")) - 1.0 / 1.2).abs() < 1e-6);
        assert!((p.local_scale("LeftHand", Some("LeftLowerArm")) - 1.0 / 1.2).abs() < 1e-6);
    }

    #[test]
    fn names_and_times() {
        assert_eq!(file_stem("My <cool>: avatar?"), "My _cool__ avatar_");
        assert_eq!(file_stem("  ..  "), "Avatar");
        assert_eq!(timestamp(0), "1970-01-01 00-00-00");
        assert_eq!(timestamp(1_795_132_800), "2026-11-20 00-00-00");
    }
}
