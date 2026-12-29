//! Converting a VRM 0.x avatar to VRM 1.0 ("Save as VRM 1.0").
//!
//! Follows what UniVRM's migration does:
//!
//! - The model is turned 180° about the vertical axis (VRM 0.x avatars face
//!   −Z, VRM 1.0 ones +Z): node transforms, vertex positions, normals,
//!   tangents, face shape offsets, bind matrices, spring and look-at offsets.
//! - Humanoid bones (thumb names changed in 1.0), expressions (mesh binds
//!   become node binds, weights 0–100 become 0–1, material colors and UV
//!   offsets carried over), first-person and look-at settings.
//! - Spring bones: each 0.x bone group becomes chains of joints.
//! - MToon materials: 0.x shader properties become `VRMC_materials_mtoon`
//!   (colors from sRGB to linear, the shading formula re-expressed for 1.0).
//! - License: VRM 1.0 has its own license fields. The user reviews them
//!   before converting, because changing an avatar's license requires the
//!   right to do so; [`License::from_vrm0`] only suggests values.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::edits::GlbDoc;

// ---------------------------------------------------------------------------
// License
// ---------------------------------------------------------------------------

/// Who may use the avatar as themselves (VRM 1.0 `avatarPermission`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AvatarPermission {
    #[default]
    OnlyAuthor,
    OnlySeparatelyLicensedPerson,
    Everyone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CommercialUsage {
    #[default]
    PersonalNonProfit,
    PersonalProfit,
    Corporation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Modification {
    #[default]
    Prohibited,
    Allowed,
    AllowedWithRedistribution,
}

/// VRM 1.0 license fields.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct License {
    pub avatar_permission: AvatarPermission,
    pub violent: bool,
    pub sexual: bool,
    pub commercial: CommercialUsage,
    pub political_or_religious: bool,
    pub antisocial_or_hate: bool,
    pub credit_required: bool,
    pub redistribution: bool,
    pub modification: Modification,
    pub other_license_url: String,
    /// The user confirmed they may set this avatar's license.
    pub confirmed: bool,
}

impl License {
    /// Suggested 1.0 license from the 0.x meta. Where 0.x says nothing, the
    /// more restrictive choice is suggested.
    pub fn from_vrm0(meta: &Value) -> Self {
        let s = |k: &str| meta[k].as_str().unwrap_or("").to_owned();
        let license = s("licenseName");
        let allow = |k: &str| s(k).eq_ignore_ascii_case("allow");
        let (credit, redistribution, modification) = match license.as_str() {
            "CC0" => (false, true, Modification::AllowedWithRedistribution),
            "CC_BY" => (true, true, Modification::AllowedWithRedistribution),
            "CC_BY_SA" => (true, true, Modification::Allowed),
            "CC_BY_NC" => (true, true, Modification::AllowedWithRedistribution),
            "CC_BY_NC_SA" => (true, true, Modification::Allowed),
            "CC_BY_ND" | "CC_BY_NC_ND" => (true, true, Modification::Prohibited),
            _ => (true, false, Modification::Prohibited),
        };
        let non_commercial = license.contains("NC");
        Self {
            avatar_permission: match s("allowedUserName").as_str() {
                "Everyone" => AvatarPermission::Everyone,
                "ExplicitlyLicensedPerson" => AvatarPermission::OnlySeparatelyLicensedPerson,
                _ => AvatarPermission::OnlyAuthor,
            },
            violent: allow("violentUssageName"),
            sexual: allow("sexualUssageName"),
            commercial: if allow("commercialUssageName") && !non_commercial {
                CommercialUsage::PersonalProfit
            } else {
                CommercialUsage::PersonalNonProfit
            },
            political_or_religious: false,
            antisocial_or_hate: false,
            credit_required: credit,
            redistribution,
            modification,
            other_license_url: {
                let other = s("otherLicenseUrl");
                if other.is_empty() {
                    s("otherPermissionUrl")
                } else {
                    other
                }
            },
            confirmed: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn index(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok())
}

fn f(v: &Value, default: f32) -> f32 {
    v.as_f64().map_or(default, |x| x as f32)
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A 0.x MToon color (sRGB, RGBA) as linear RGB.
fn linear_rgb(v: &Value, default: [f32; 3]) -> [f32; 3] {
    match v.as_array() {
        Some(a) if a.len() >= 3 => [0, 1, 2].map(|i| srgb_to_linear(f(&a[i], 0.0))),
        _ => default,
    }
}

fn num(x: f32) -> Value {
    json!(f64::from(x))
}

fn arr(v: &[f32]) -> Value {
    Value::Array(v.iter().map(|x| num(*x)).collect())
}

/// MToon 0.x shade shift / toony as the 1.0 shading shift / toony.
///
/// 0.x maps the light term from [shift, lerp(1, shift, toony)] to [0, 1];
/// 1.0 maps it from [−1 + toony₁ − shift₁, 1 − toony₁ − shift₁]. Equal ranges:
pub fn shading_from_vrm0(shade_shift: f32, shade_toony: f32) -> (f32, f32) {
    let toony = 1.0 - (1.0 - shade_shift) * (1.0 - shade_toony) / 2.0;
    let shift = toony - 1.0 - shade_shift;
    (shift, toony)
}

const R: [f32; 3] = [-1.0, 1.0, -1.0];

// ---------------------------------------------------------------------------
// Conversion
// ---------------------------------------------------------------------------

/// Converts a VRM 0.x file to VRM 1.0.
pub fn convert(doc: &GlbDoc, license: &License) -> Result<GlbDoc, String> {
    if doc.json["extensions"]["VRMC_vrm"].is_object() {
        return Err("this avatar is already VRM 1.0".into());
    }
    let vrm = doc.json["extensions"]["VRM"].clone();
    if !vrm.is_object() {
        return Err("this file isn't a VRM 0.x avatar".into());
    }
    if !license.confirmed {
        return Err("the license wasn't confirmed".into());
    }
    let mut out = doc.clone();
    rotate_model(&mut out)?;

    let mesh_nodes = |doc: &GlbDoc, mesh: usize| -> Vec<usize> {
        doc.json["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, n)| index(&n["mesh"]) == Some(mesh))
            .map(|(i, _)| i)
            .collect()
    };

    // Humanoid.
    let mut bones = Map::new();
    for b in vrm["humanoid"]["humanBones"].as_array().into_iter().flatten() {
        let (Some(name), Some(node)) = (b["bone"].as_str(), index(&b["node"])) else {
            continue;
        };
        let name = match name {
            "leftThumbProximal" => "leftThumbMetacarpal",
            "leftThumbIntermediate" => "leftThumbProximal",
            "rightThumbProximal" => "rightThumbMetacarpal",
            "rightThumbIntermediate" => "rightThumbProximal",
            other => other,
        };
        bones.insert(name.to_owned(), json!({ "node": node }));
    }
    for required in ["hips", "spine", "head", "leftUpperArm", "rightUpperArm"] {
        if !bones.contains_key(required) {
            return Err(format!("the avatar has no \"{required}\" bone"));
        }
    }

    // Material names to indices, for expression material binds.
    let material_index: HashMap<String, usize> = out.json["materials"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, m)| m["name"].as_str().map(|n| (n.to_owned(), i)))
        .collect();

    // Expressions.
    let mut preset = Map::new();
    let mut custom = Map::new();
    for g in vrm["blendShapeMaster"]["blendShapeGroups"].as_array().into_iter().flatten() {
        let preset_name = g["presetName"].as_str().unwrap_or("unknown").to_lowercase();
        let v1 = match preset_name.as_str() {
            "neutral" => Some("neutral"),
            "a" => Some("aa"),
            "i" => Some("ih"),
            "u" => Some("ou"),
            "e" => Some("ee"),
            "o" => Some("oh"),
            "blink" => Some("blink"),
            "blink_l" => Some("blinkLeft"),
            "blink_r" => Some("blinkRight"),
            "joy" => Some("happy"),
            "angry" => Some("angry"),
            "sorrow" => Some("sad"),
            "fun" => Some("relaxed"),
            "lookup" => Some("lookUp"),
            "lookdown" => Some("lookDown"),
            "lookleft" => Some("lookLeft"),
            "lookright" => Some("lookRight"),
            _ => None,
        };
        let mut morph_binds = Vec::new();
        for b in g["binds"].as_array().into_iter().flatten() {
            let (Some(mesh), Some(morph)) = (index(&b["mesh"]), index(&b["index"])) else {
                continue;
            };
            let weight = (f(&b["weight"], 100.0) / 100.0).clamp(0.0, 1.0);
            for node in mesh_nodes(&out, mesh) {
                morph_binds.push(json!({"node": node, "index": morph, "weight": num(weight)}));
            }
        }
        let mut color_binds = Vec::new();
        let mut uv_binds = Vec::new();
        for mv in g["materialValues"].as_array().into_iter().flatten() {
            let Some(&material) = mv["materialName"].as_str().and_then(|n| material_index.get(n))
            else {
                continue;
            };
            let t = &mv["targetValue"];
            let kind = match mv["propertyName"].as_str().unwrap_or("") {
                "_Color" => Some("color"),
                "_EmissionColor" => Some("emissionColor"),
                "_ShadeColor" => Some("shadeColor"),
                "_RimColor" => Some("rimColor"),
                "_OutlineColor" => Some("outlineColor"),
                "_MainTex_ST" | "_MainTex_ST_S" | "_MainTex_ST_T" => {
                    let (sx, sy, ox, oy) = (f(&t[0], 1.0), f(&t[1], 1.0), f(&t[2], 0.0), f(&t[3], 0.0));
                    // Unity's V runs up, glTF's down.
                    uv_binds.push(json!({
                        "material": material,
                        "scale": arr(&[sx, sy]),
                        "offset": arr(&[ox, 1.0 - oy - sy]),
                    }));
                    None
                }
                _ => None,
            };
            if let Some(kind) = kind {
                let rgb = linear_rgb(t, [0.0; 3]);
                color_binds.push(json!({
                    "material": material,
                    "type": kind,
                    "targetValue": arr(&[rgb[0], rgb[1], rgb[2], f(&t[3], 1.0)]),
                }));
            }
        }
        let mut e = json!({
            "isBinary": g["isBinary"].as_bool().unwrap_or(false),
            "overrideBlink": "none",
            "overrideLookAt": "none",
            "overrideMouth": "none",
        });
        if !morph_binds.is_empty() {
            e["morphTargetBinds"] = Value::Array(morph_binds);
        }
        if !color_binds.is_empty() {
            e["materialColorBinds"] = Value::Array(color_binds);
        }
        if !uv_binds.is_empty() {
            e["textureTransformBinds"] = Value::Array(uv_binds);
        }
        match v1 {
            Some(name) => {
                preset.insert(name.to_owned(), e);
            }
            None => {
                let base = g["name"].as_str().unwrap_or("Expression").to_owned();
                let mut name = base.clone();
                let mut n = 2;
                while custom.contains_key(&name) || is_preset_name(&name) {
                    name = format!("{base}{n}");
                    n += 1;
                }
                custom.insert(name, e);
            }
        }
    }

    // First person and look-at.
    let fp = &vrm["firstPerson"];
    let mut annotations = Vec::new();
    for a in fp["meshAnnotations"].as_array().into_iter().flatten() {
        let Some(mesh) = index(&a["mesh"]) else {
            continue;
        };
        let kind = match a["firstPersonFlag"].as_str().unwrap_or("Auto") {
            "Both" => "both",
            "ThirdPersonOnly" => "thirdPersonOnly",
            "FirstPersonOnly" => "firstPersonOnly",
            _ => "auto",
        };
        for node in mesh_nodes(&out, mesh) {
            annotations.push(json!({"node": node, "type": kind}));
        }
    }
    let offset = &fp["firstPersonBoneOffset"];
    let range = |v: &Value, default_out: f32| {
        json!({
            "inputMaxValue": num(f(&v["xRange"], 90.0)),
            "outputScale": num(f(&v["yRange"], default_out)),
        })
    };
    let expression_look = fp["lookAtTypeName"].as_str() == Some("BlendShape");
    let out_default = if expression_look { 1.0 } else { 10.0 };
    let look_at = json!({
        "offsetFromHeadBone": arr(&[
            -f(&offset["x"], 0.0),
            f(&offset["y"], 0.06),
            -f(&offset["z"], 0.0),
        ]),
        "type": if expression_look { "expression" } else { "bone" },
        "rangeMapHorizontalInner": range(&fp["lookAtHorizontalInner"], out_default),
        "rangeMapHorizontalOuter": range(&fp["lookAtHorizontalOuter"], out_default),
        "rangeMapVerticalDown": range(&fp["lookAtVerticalDown"], out_default),
        "rangeMapVerticalUp": range(&fp["lookAtVerticalUp"], out_default),
    });

    // Meta.
    let m = &vrm["meta"];
    let s = |k: &str| m[k].as_str().unwrap_or("").to_owned();
    let mut meta = json!({
        "name": if s("title").is_empty() { "Avatar".to_owned() } else { s("title") },
        "version": s("version"),
        "authors": [if s("author").is_empty() { "Unknown".to_owned() } else { s("author") }],
        "contactInformation": s("contactInformation"),
        "licenseUrl": "https://vrm.dev/licenses/1.0/",
        "avatarPermission": match license.avatar_permission {
            AvatarPermission::OnlyAuthor => "onlyAuthor",
            AvatarPermission::OnlySeparatelyLicensedPerson => "onlySeparatelyLicensedPerson",
            AvatarPermission::Everyone => "everyone",
        },
        "allowExcessivelyViolentUsage": license.violent,
        "allowExcessivelySexualUsage": license.sexual,
        "commercialUsage": match license.commercial {
            CommercialUsage::PersonalNonProfit => "personalNonProfit",
            CommercialUsage::PersonalProfit => "personalProfit",
            CommercialUsage::Corporation => "corporation",
        },
        "allowPoliticalOrReligiousUsage": license.political_or_religious,
        "allowAntisocialOrHateUsage": license.antisocial_or_hate,
        "creditNotation": if license.credit_required { "required" } else { "unnecessary" },
        "allowRedistribution": license.redistribution,
        "modification": match license.modification {
            Modification::Prohibited => "prohibited",
            Modification::Allowed => "allowModification",
            Modification::AllowedWithRedistribution => "allowModificationRedistribution",
        },
    });
    // An empty list isn't allowed: left out instead.
    if !s("reference").is_empty() {
        meta["references"] = json!([s("reference")]);
    }
    if !license.other_license_url.is_empty() {
        meta["otherLicenseUrl"] = json!(license.other_license_url);
    }
    if let Some(image) = index(&m["texture"]).and_then(|t| index(&out.json["textures"][t]["source"]))
    {
        meta["thumbnailImage"] = json!(image);
    }

    let mut expressions = json!({ "preset": preset });
    if !custom.is_empty() {
        expressions["custom"] = Value::Object(custom);
    }
    let mut vrmc = json!({
        "specVersion": "1.0",
        "meta": meta,
        "humanoid": { "humanBones": bones },
        "expressions": expressions,
        "lookAt": look_at,
    });
    if !annotations.is_empty() {
        vrmc["firstPerson"] = json!({ "meshAnnotations": annotations });
    }

    // Spring bones.
    let springs = convert_springs(&out, &vrm["secondaryAnimation"]);

    // Materials.
    let used_texture_transform = convert_materials(&mut out, &vrm["materialProperties"]);

    // Swap the extensions.
    let ext = out.json["extensions"]
        .as_object_mut()
        .ok_or("the file has no extensions")?;
    ext.remove("VRM");
    ext.insert("VRMC_vrm".into(), vrmc);
    let has_springs = springs.is_some();
    if let Some(s) = springs {
        ext.insert("VRMC_springBone".into(), s);
    }
    let mut used: Vec<String> = out.json["extensionsUsed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .filter(|e| e != "VRM")
        .collect();
    let mut add = |name: &str| {
        if !used.iter().any(|u| u == name) {
            used.push(name.to_owned());
        }
    };
    add("VRMC_vrm");
    if has_springs {
        add("VRMC_springBone");
    }
    let uses_mtoon = out.json["materials"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|m| m["extensions"]["VRMC_materials_mtoon"].is_object());
    if uses_mtoon {
        add("VRMC_materials_mtoon");
    }
    if used_texture_transform {
        add("KHR_texture_transform");
    }
    out.json["extensionsUsed"] = json!(used);
    out.json["asset"]["generator"] = json!(format!("Snapera {}", env!("CARGO_PKG_VERSION")));
    set_buffer_view_targets(&mut out);
    Ok(out)
}

/// Marks buffer views holding only vertex data (ARRAY_BUFFER) or only
/// indices (ELEMENT_ARRAY_BUFFER), as glTF recommends. Views with anything
/// else in them (images, bind matrices) are left unmarked.
fn set_buffer_view_targets(doc: &mut GlbDoc) {
    const VERTICES: u64 = 34962;
    const INDICES: u64 = 34963;
    let view_of = |a: usize| index(&doc.json["accessors"][a]["bufferView"]);
    let mut usage: HashMap<usize, HashSet<u64>> = HashMap::new();
    let mut mark = |view: Option<usize>, kind: u64| {
        if let Some(v) = view {
            usage.entry(v).or_default().insert(kind);
        }
    };
    for mesh in doc.json["meshes"].as_array().into_iter().flatten() {
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            for a in p["attributes"].as_object().into_iter().flatten().filter_map(|(_, v)| index(v)) {
                mark(view_of(a), VERTICES);
            }
            for t in p["targets"].as_array().into_iter().flatten() {
                for a in t.as_object().into_iter().flatten().filter_map(|(_, v)| index(v)) {
                    mark(view_of(a), VERTICES);
                }
            }
            if let Some(a) = index(&p["indices"]) {
                mark(view_of(a), INDICES);
            }
        }
    }
    // Anything else using a view rules out a target.
    for s in doc.json["skins"].as_array().into_iter().flatten() {
        if let Some(a) = index(&s["inverseBindMatrices"]) {
            mark(view_of(a), 0);
        }
    }
    for img in doc.json["images"].as_array().into_iter().flatten() {
        mark(index(&img["bufferView"]), 0);
    }
    for acc in doc.json["accessors"].as_array().into_iter().flatten() {
        let sparse = &acc["sparse"];
        mark(index(&sparse["indices"]["bufferView"]), 0);
        mark(index(&sparse["values"]["bufferView"]), 0);
    }
    let Some(views) = doc.json.get_mut("bufferViews").and_then(Value::as_array_mut) else {
        return;
    };
    for (i, view) in views.iter_mut().enumerate() {
        if let Some(kinds) = usage.get(&i)
            && kinds.len() == 1
            && let Some(&kind) = kinds.iter().next()
            && kind != 0
            && view.get("target").is_none()
        {
            view["target"] = json!(kind);
        }
    }
}

fn is_preset_name(name: &str) -> bool {
    [
        "happy", "angry", "sad", "relaxed", "surprised", "aa", "ih", "ou", "ee", "oh", "blink",
        "blinkLeft", "blinkRight", "lookUp", "lookDown", "lookLeft", "lookRight", "neutral",
    ]
    .contains(&name)
}

/// VRM 0.x bone groups and colliders as `VRMC_springBone`.
fn convert_springs(doc: &GlbDoc, sec: &Value) -> Option<Value> {
    let nodes = doc.json["nodes"].as_array()?;
    let children = |n: usize| -> Vec<usize> {
        nodes
            .get(n)
            .and_then(|n| n["children"].as_array())
            .into_iter()
            .flatten()
            .filter_map(index)
            .collect()
    };

    // Colliders: one per sphere; groups keep their 0.x index.
    let mut colliders = Vec::new();
    let mut groups = Vec::new();
    for g in sec["colliderGroups"].as_array().into_iter().flatten() {
        let Some(node) = index(&g["node"]) else {
            groups.push(json!({"colliders": []}));
            continue;
        };
        let mut list = Vec::new();
        for c in g["colliders"].as_array().into_iter().flatten() {
            let o = &c["offset"];
            list.push(colliders.len());
            colliders.push(json!({
                "node": node,
                "shape": {"sphere": {
                    "offset": arr(&[-f(&o["x"], 0.0), f(&o["y"], 0.0), -f(&o["z"], 0.0)]),
                    "radius": num(f(&c["radius"], 0.0)),
                }},
            }));
        }
        groups.push(json!({ "colliders": list }));
    }

    // Springs: each root bone's descendants, split into chains (a joint may
    // belong to only one spring).
    let mut springs = Vec::new();
    let mut taken: HashSet<usize> = HashSet::new();
    for (gi, g) in sec["boneGroups"].as_array().into_iter().flatten().enumerate() {
        let gd = &g["gravityDir"];
        let joint = |node: usize| {
            json!({
                "node": node,
                "hitRadius": num(f(&g["hitRadius"], 0.02)),
                "stiffness": num(f(&g["stiffiness"], 1.0)),
                "gravityPower": num(f(&g["gravityPower"], 0.0)),
                "gravityDir": arr(&[-f(&gd["x"], 0.0), f(&gd["y"], -1.0), -f(&gd["z"], 0.0)]),
                "dragForce": num(f(&g["dragForce"], 0.4)),
            })
        };
        let group_list: Vec<usize> = g["colliderGroups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(index)
            .filter(|i| *i < groups.len())
            .collect();
        let center = g["center"].as_i64().and_then(|c| usize::try_from(c).ok());
        let mut starts: Vec<usize> = g["bones"].as_array().into_iter().flatten().filter_map(index).collect();
        let mut n_chain = 0;
        while let Some(start) = starts.pop() {
            if !taken.insert(start) {
                continue;
            }
            let mut chain = vec![start];
            let mut cur = start;
            loop {
                let kids = children(cur);
                let Some((&first, rest)) = kids.split_first() else {
                    break;
                };
                starts.extend(rest.iter().copied());
                if !taken.insert(first) {
                    break;
                }
                chain.push(first);
                cur = first;
            }
            if chain.len() < 2 {
                continue;
            }
            n_chain += 1;
            let mut spring = json!({
                "name": format!("{} {n_chain}", g["comment"].as_str().filter(|c| !c.is_empty()).map_or_else(|| format!("Group {gi}"), str::to_owned)),
                "joints": chain.iter().map(|n| joint(*n)).collect::<Vec<_>>(),
            });
            if !group_list.is_empty() {
                spring["colliderGroups"] = json!(group_list);
            }
            if let Some(c) = center {
                spring["center"] = json!(c);
            }
            springs.push(spring);
        }
    }
    if springs.is_empty() && colliders.is_empty() {
        return None;
    }
    let mut out = json!({"specVersion": "1.0", "springs": springs});
    if !colliders.is_empty() {
        out["colliders"] = json!(colliders);
        out["colliderGroups"] = json!(groups);
    }
    Some(out)
}

/// VRM 0.x material properties as glTF materials with `VRMC_materials_mtoon`.
/// Returns whether `KHR_texture_transform` was used.
fn convert_materials(doc: &mut GlbDoc, props: &Value) -> bool {
    let mut uses_transform = false;
    let names: Vec<Option<String>> = doc.json["materials"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| m["name"].as_str().map(str::to_owned))
        .collect();
    let props = props.as_array().map_or(&[][..], Vec::as_slice);
    // Transparent render queues are ranked to the 1.0 offsets (−9…0, 0…9).
    let mut queues: BTreeMap<i64, ()> = BTreeMap::new();
    for p in props {
        if let Some(q) = p["renderQueue"].as_i64() {
            queues.insert(q, ());
        }
    }
    for (i, p) in props.iter().enumerate() {
        let name = p["name"].as_str();
        let Some(mi) = names
            .iter()
            .position(|n| name.is_some() && n.as_deref() == name)
            .or((i < names.len()).then_some(i))
        else {
            continue;
        };
        let fl = &p["floatProperties"];
        let v = &p["vectorProperties"];
        let tex = &p["textureProperties"];
        let shader = p["shader"].as_str().unwrap_or("");
        let m = &mut doc.json["materials"][mi];
        if !m.is_object() {
            continue;
        }
        let texture = |k: &str| index(&tex[k]).map(|t| json!({ "index": t }));

        if shader == "VRM/MToon" {
            let base = linear_rgb(&v["_Color"], [1.0; 3]);
            let alpha = v["_Color"].get(3).map_or(1.0, |a| f(a, 1.0));
            let blend = f(&fl["_BlendMode"], 0.0) as i32;
            let pbr = json!({
                "baseColorFactor": arr(&[base[0], base[1], base[2], alpha]),
                "metallicFactor": 0.0,
                "roughnessFactor": 1.0,
            });
            m["pbrMetallicRoughness"] = pbr;
            if let Some(t) = texture("_MainTex") {
                let mut t = t;
                // 0.x stores the main texture's scale and offset with it.
                if let Some(st) = v["_MainTex"].as_array()
                    && st.len() == 4
                {
                    let (ox, oy, sx, sy) = (f(&st[0], 0.0), f(&st[1], 0.0), f(&st[2], 1.0), f(&st[3], 1.0));
                    if (ox, oy, sx, sy) != (0.0, 0.0, 1.0, 1.0) {
                        t["extensions"] = json!({"KHR_texture_transform": {
                            "offset": arr(&[ox, 1.0 - oy - sy]),
                            "scale": arr(&[sx, sy]),
                        }});
                        uses_transform = true;
                    }
                }
                m["pbrMetallicRoughness"]["baseColorTexture"] = t;
            }
            m["emissiveFactor"] = arr(&linear_rgb(&v["_EmissionColor"], [0.0; 3]));
            if let Some(t) = texture("_EmissionMap") {
                m["emissiveTexture"] = t;
            }
            if let Some(mut t) = texture("_BumpMap") {
                t["scale"] = num(f(&fl["_BumpScale"], 1.0));
                m["normalTexture"] = t;
            }
            match blend {
                1 => {
                    m["alphaMode"] = json!("MASK");
                    m["alphaCutoff"] = num(f(&fl["_Cutoff"], 0.5));
                }
                2 | 3 => m["alphaMode"] = json!("BLEND"),
                _ => m["alphaMode"] = json!("OPAQUE"),
            }
            m["doubleSided"] = json!(f(&fl["_CullMode"], 2.0) as i32 == 0);

            let (shift, toony) =
                shading_from_vrm0(f(&fl["_ShadeShift"], 0.0), f(&fl["_ShadeToony"], 0.9));
            let queue = p["renderQueue"].as_i64().unwrap_or(-1);
            let rank = |q: i64, low: i64, high: i64| -> i64 {
                // Position among the file's queues in [low, high].
                queues.keys().filter(|k| **k >= low && **k <= high && **k < q).count() as i64
            };
            let offset = match blend {
                2 => (rank(queue, 2951, 3049) - 9).clamp(-9, 0),
                3 => rank(queue, 2451, 2549).clamp(0, 9),
                _ => 0,
            };
            let outline_mode = match f(&fl["_OutlineWidthMode"], 0.0) as i32 {
                1 => "worldCoordinates",
                2 => "screenCoordinates",
                _ => "none",
            };
            let mut mt = json!({
                "specVersion": "1.0",
                "transparentWithZWrite": blend == 3,
                "renderQueueOffsetNumber": offset,
                "shadeColorFactor": arr(&linear_rgb(&v["_ShadeColor"], [0.97, 0.81, 0.86].map(srgb_to_linear))),
                "shadingShiftFactor": num(shift),
                "shadingToonyFactor": num(toony),
                "giEqualizationFactor": num(1.0 - f(&fl["_IndirectLightIntensity"], 0.1)),
                "parametricRimColorFactor": arr(&linear_rgb(&v["_RimColor"], [0.0; 3])),
                "rimLightingMixFactor": 1.0,
                "parametricRimFresnelPowerFactor": num(f(&fl["_RimFresnelPower"], 1.0)),
                "parametricRimLiftFactor": num(f(&fl["_RimLift"], 0.0)),
                "outlineWidthMode": outline_mode,
                "outlineWidthFactor": num(f(&fl["_OutlineWidth"], 0.0) * 0.01),
                "outlineColorFactor": arr(&linear_rgb(&v["_OutlineColor"], [0.0; 3])),
                "outlineLightingMixFactor": num(if f(&fl["_OutlineColorMode"], 0.0) as i32 == 1 {
                    f(&fl["_OutlineLightingMix"], 1.0)
                } else {
                    0.0
                }),
                "uvAnimationScrollXSpeedFactor": num(f(&fl["_UvAnimScrollX"], 0.0)),
                "uvAnimationScrollYSpeedFactor": num(-f(&fl["_UvAnimScrollY"], 0.0)),
                "uvAnimationRotationSpeedFactor": num(f(&fl["_UvAnimRotation"], 0.0)),
            });
            // A missing shade texture uses the main one, as in UniVRM.
            if let Some(t) = texture("_ShadeTexture").or_else(|| texture("_MainTex")) {
                mt["shadeMultiplyTexture"] = t;
            }
            match texture("_SphereAdd") {
                Some(t) => {
                    mt["matcapTexture"] = t;
                    mt["matcapFactor"] = arr(&[1.0, 1.0, 1.0]);
                }
                None => mt["matcapFactor"] = arr(&[0.0, 0.0, 0.0]),
            }
            if let Some(t) = texture("_RimTexture") {
                mt["rimMultiplyTexture"] = t;
            }
            if let Some(t) = texture("_OutlineWidthTexture") {
                mt["outlineWidthMultiplyTexture"] = t;
            }
            if let Some(t) = texture("_UvAnimMaskTexture") {
                mt["uvAnimationMaskTexture"] = t;
            }
            let obj = m.as_object_mut().expect("checked above");
            let ext = obj.entry("extensions").or_insert_with(|| json!({}));
            if let Some(ext) = ext.as_object_mut() {
                // MToon replaces the unlit fallback the 0.x exporter added.
                ext.remove("KHR_materials_unlit");
                ext.insert("VRMC_materials_mtoon".into(), mt);
            }
        } else if shader.starts_with("VRM/Unlit") {
            let ext = m
                .as_object_mut()
                .expect("checked above")
                .entry("extensions")
                .or_insert_with(|| json!({}));
            if let Some(ext) = ext.as_object_mut() {
                ext.entry("KHR_materials_unlit").or_insert_with(|| json!({}));
            }
            match shader {
                "VRM/UnlitCutout" => {
                    m["alphaMode"] = json!("MASK");
                    m["alphaCutoff"] = num(f(&fl["_Cutoff"], 0.5));
                }
                "VRM/UnlitTransparent" | "VRM/UnlitTransparentZWrite" => {
                    m["alphaMode"] = json!("BLEND");
                }
                _ => {}
            }
        }
    }
    // Clean up empty extension objects and the unlit extension list entry
    // if no material uses it any more.
    let still_unlit = doc.json["materials"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|m| m["extensions"]["KHR_materials_unlit"].is_object());
    if !still_unlit
        && let Some(used) = doc.json.get_mut("extensionsUsed").and_then(Value::as_array_mut)
    {
        used.retain(|e| e.as_str() != Some("KHR_materials_unlit"));
    }
    uses_transform
}

// ---------------------------------------------------------------------------
// Turning the model around
// ---------------------------------------------------------------------------

/// Turns every node and all vertex data 180° about Y (x → −x, z → −z).
fn rotate_model(doc: &mut GlbDoc) -> Result<(), String> {
    // Node transforms: conjugate by the rotation.
    // `get_mut`, not `[...]`: indexing a missing key for writing would add
    // it as null, which is invalid glTF.
    if let Some(nodes) = doc.json.get_mut("nodes").and_then(Value::as_array_mut) {
        for n in nodes {
            if let Some(t) = n.get_mut("translation").and_then(Value::as_array_mut)
                && t.len() == 3
            {
                for i in [0, 2] {
                    t[i] = num(-f(&t[i], 0.0));
                }
            }
            if let Some(r) = n.get_mut("rotation").and_then(Value::as_array_mut)
                && r.len() == 4
            {
                for i in [0, 2] {
                    r[i] = num(-f(&r[i], 0.0));
                }
            }
            if let Some(m) = n.get_mut("matrix").and_then(Value::as_array_mut)
                && m.len() == 16
            {
                for col in 0..4 {
                    for row in 0..4 {
                        let s = sign4(row) * sign4(col);
                        if s < 0.0 {
                            m[col * 4 + row] = num(-f(&m[col * 4 + row], 0.0));
                        }
                    }
                }
            }
        }
    }

    // Accessors to turn: vertex positions, normals and tangents (also in
    // face shapes), and bind matrices. Each accessor once.
    let mut vec_accessors: HashSet<usize> = HashSet::new();
    for mesh in doc.json["meshes"].as_array().into_iter().flatten() {
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            for key in ["POSITION", "NORMAL", "TANGENT"] {
                if let Some(a) = index(&p["attributes"][key]) {
                    vec_accessors.insert(a);
                }
            }
            for t in p["targets"].as_array().into_iter().flatten() {
                for key in ["POSITION", "NORMAL", "TANGENT"] {
                    if let Some(a) = index(&t[key]) {
                        vec_accessors.insert(a);
                    }
                }
            }
        }
    }
    let mut mat_accessors: HashSet<usize> = HashSet::new();
    for s in doc.json["skins"].as_array().into_iter().flatten() {
        if let Some(a) = index(&s["inverseBindMatrices"]) {
            mat_accessors.insert(a);
        }
    }
    let mut done_ranges: HashSet<(usize, usize)> = HashSet::new();
    let mut sorted: Vec<usize> = vec_accessors.into_iter().collect();
    sorted.sort_unstable();
    for a in sorted {
        transform_accessor(doc, a, Kind::Vector, &mut done_ranges)?;
    }
    let mut sorted: Vec<usize> = mat_accessors.into_iter().collect();
    sorted.sort_unstable();
    for a in sorted {
        transform_accessor(doc, a, Kind::Matrix, &mut done_ranges)?;
    }
    Ok(())
}

fn sign4(i: usize) -> f32 {
    if i < 3 { R[i] } else { 1.0 }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// VEC3 or VEC4: negate x and z.
    Vector,
    /// MAT4 (column-major): R · M · R.
    Matrix,
}

/// Transforms one float accessor's data in the binary chunk (and its sparse
/// values), and fixes its min/max.
fn transform_accessor(
    doc: &mut GlbDoc,
    a: usize,
    kind: Kind,
    done: &mut HashSet<(usize, usize)>,
) -> Result<(), String> {
    let acc = doc.json["accessors"][a].clone();
    if acc["componentType"].as_u64() != Some(5126) {
        return Err(format!("accessor {a} isn't float data; can't turn the model"));
    }
    let comps = match (acc["type"].as_str(), kind) {
        (Some("VEC3"), Kind::Vector) => 3,
        (Some("VEC4"), Kind::Vector) => 4,
        (Some("MAT4"), Kind::Matrix) => 16,
        (t, _) => return Err(format!("accessor {a} has unexpected type {t:?}")),
    };
    let count = index(&acc["count"]).unwrap_or(0);
    let apply = |data: &mut [f32]| match kind {
        Kind::Vector => {
            data[0] = -data[0];
            data[2] = -data[2];
        }
        Kind::Matrix => {
            for col in 0..4 {
                for row in 0..4 {
                    if sign4(row) * sign4(col) < 0.0 {
                        data[col * 4 + row] = -data[col * 4 + row];
                    }
                }
            }
        }
    };
    let mut edit = |view: usize, offset: usize, n: usize, doc: &mut GlbDoc| -> Result<(), String> {
        let v = &doc.json["bufferViews"][view];
        let start = index(&v["byteOffset"]).unwrap_or(0) + offset;
        let stride = index(&v["byteStride"]).unwrap_or(comps * 4).max(comps * 4);
        if !done.insert((start, stride)) {
            return Ok(());
        }
        let end = start + stride * n.saturating_sub(1) + comps * 4;
        if n > 0 && end > doc.bin.len() {
            return Err(format!("accessor {a} runs past the data"));
        }
        let mut tmp = vec![0f32; comps];
        for k in 0..n {
            let o = start + k * stride;
            for (c, t) in tmp.iter_mut().enumerate() {
                let b = &doc.bin[o + c * 4..o + c * 4 + 4];
                *t = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            }
            apply(&mut tmp);
            for (c, t) in tmp.iter().enumerate() {
                doc.bin[o + c * 4..o + c * 4 + 4].copy_from_slice(&t.to_le_bytes());
            }
        }
        Ok(())
    };
    if let Some(view) = index(&acc["bufferView"]) {
        edit(view, index(&acc["byteOffset"]).unwrap_or(0), count, doc)?;
    }
    if let Some(sparse) = acc.get("sparse").filter(|s| s.is_object()) {
        let n = index(&sparse["count"]).unwrap_or(0);
        if let Some(view) = index(&sparse["values"]["bufferView"]) {
            edit(view, index(&sparse["values"]["byteOffset"]).unwrap_or(0), n, doc)?;
        }
    }
    // Bounds: x and z swap their min and max, negated.
    if kind == Kind::Vector
        && let (Some(min), Some(max)) = (acc["min"].as_array(), acc["max"].as_array())
        && min.len() >= 3
        && max.len() >= 3
    {
        let mut new_min = min.clone();
        let mut new_max = max.clone();
        for i in [0, 2] {
            new_min[i] = num(-f(&max[i], 0.0));
            new_max[i] = num(-f(&min[i], 0.0));
        }
        doc.json["accessors"][a]["min"] = Value::Array(new_min);
        doc.json["accessors"][a]["max"] = Value::Array(new_max);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> GlbDoc {
        GlbDoc::parse(&std::fs::read("../../assets/avatar.vrm").unwrap()).unwrap()
    }

    fn confirmed(doc: &GlbDoc) -> License {
        License {
            confirmed: true,
            ..License::from_vrm0(&doc.json["extensions"]["VRM"]["meta"])
        }
    }

    /// Rest-pose world position of a node, from its TRS chain.
    fn world(doc: &GlbDoc, node: usize) -> [f32; 3] {
        let nodes = doc.json["nodes"].as_array().unwrap();
        let parent = |n: usize| {
            nodes.iter().position(|p| {
                p["children"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|c| index(c) == Some(n)))
            })
        };
        let mut chain = vec![node];
        while let Some(p) = parent(*chain.last().unwrap()) {
            chain.push(p);
        }
        let mut p = [0.0f32; 3];
        for &n in &chain {
            let t = &nodes[n]["translation"];
            let r = &nodes[n]["rotation"];
            let s = &nodes[n]["scale"];
            let scale = if s.is_array() { [f(&s[0], 1.0), f(&s[1], 1.0), f(&s[2], 1.0)] } else { [1.0; 3] };
            let q = if r.is_array() { [f(&r[0], 0.0), f(&r[1], 0.0), f(&r[2], 0.0), f(&r[3], 1.0)] } else { [0.0, 0.0, 0.0, 1.0] };
            let v = [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]];
            // Rotate v by q.
            let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
            let u = [qx, qy, qz];
            let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let t1 = cross(u, v).map(|x| x * 2.0);
            let t2 = cross(u, t1);
            let rv = [v[0] + qw * t1[0] + t2[0], v[1] + qw * t1[1] + t2[1], v[2] + qw * t1[2] + t2[2]];
            let tr = if t.is_array() { [f(&t[0], 0.0), f(&t[1], 0.0), f(&t[2], 0.0)] } else { [0.0; 3] };
            p = [rv[0] + tr[0], rv[1] + tr[1], rv[2] + tr[2]];
        }
        p
    }

    #[test]
    fn shading_formula_matches_both_ends() {
        // Defaults: 0.x shift 0, toony 0.9 → light term mapped from [0, 0.1].
        let (shift, toony) = shading_from_vrm0(0.0, 0.9);
        let lo = -1.0 + toony - shift;
        let hi = 1.0 - toony - shift;
        assert!((lo - 0.0).abs() < 1e-6 && (hi - 0.1).abs() < 1e-6, "{lo} {hi}");
        let (shift, toony) = shading_from_vrm0(-0.3, 0.5);
        let (lo, hi) = (-1.0 + toony - shift, 1.0 - toony - shift);
        assert!((lo + 0.3).abs() < 1e-6);
        assert!((hi - (1.0 + 0.5 * (-0.3 - 1.0))).abs() < 1e-6);
    }

    #[test]
    fn converts_the_sample() {
        let doc = sample();
        let out = convert(&doc, &confirmed(&doc)).expect("converts");
        let again = GlbDoc::parse(&out.to_bytes()).expect("written file parses");
        let s = again.summary();
        assert!(s.vrm1);
        assert_eq!(s.humanoid.len(), doc.summary().humanoid.len());
        assert_eq!(s.expressions[&crate::edits::Expr::Ah][0].morph, 13);
        assert!((s.expressions[&crate::edits::Expr::Blink][0].weight - 1.0).abs() < 1e-6);
        let v = &again.json["extensions"]["VRMC_vrm"];
        assert_eq!(v["meta"]["authors"][0], "Polygonal Mind");
        assert_eq!(v["meta"]["licenseUrl"], "https://vrm.dev/licenses/1.0/");
        assert_eq!(v["meta"]["creditNotation"], "unnecessary", "CC0 needs no credit");
        assert!(again.json["extensions"].get("VRM").is_none());
        let used = again.json["extensionsUsed"].as_array().unwrap();
        assert!(used.iter().any(|e| e == "VRMC_vrm"));
        assert!(!used.iter().any(|e| e == "VRM"));
        let mt = &again.json["materials"][0]["extensions"]["VRMC_materials_mtoon"];
        assert_eq!(mt["specVersion"], "1.0");
        assert!((f(&mt["giEqualizationFactor"], 0.0) - 0.9).abs() < 1e-5);
        // Shade color went from sRGB to linear (darker numbers).
        assert!(f(&mt["shadeColorFactor"][1], 1.0) < 0.81);
    }

    #[test]
    fn turns_the_model_around() {
        let doc = sample();
        let out = convert(&doc, &confirmed(&doc)).unwrap();
        // Every bone's rest position is mirrored in x and z.
        for (_, node) in doc.summary().humanoid {
            let (a, b) = (world(&doc, node), world(&out, node));
            assert!((a[0] + b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4 && (a[2] + b[2]).abs() < 1e-4);
        }
        // Vertex data too, with bounds that still hold.
        let acc = index(&doc.json["meshes"][0]["primitives"][0]["attributes"]["POSITION"]).unwrap();
        let read = |d: &GlbDoc| {
            let a = &d.json["accessors"][acc];
            let v = &d.json["bufferViews"][index(&a["bufferView"]).unwrap()];
            let o = index(&v["byteOffset"]).unwrap_or(0) + index(&a["byteOffset"]).unwrap_or(0);
            let b = &d.bin[o..o + 12];
            [0, 4, 8].map(|i| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]))
        };
        let (a, b) = (read(&doc), read(&out));
        assert_eq!([-a[0], a[1], -a[2]], b);
        let min = &out.json["accessors"][acc]["min"];
        let max = &out.json["accessors"][acc]["max"];
        assert!(f(&min[0], 0.0) <= b[0] && b[0] <= f(&max[0], 0.0));
        assert!(f(&min[2], 0.0) <= b[2] && b[2] <= f(&max[2], 0.0));
    }

    /// Every null in a JSON tree, by path. glTF never allows null values.
    fn nulls(v: &Value, path: &str, out: &mut Vec<String>) {
        match v {
            Value::Null => out.push(path.to_owned()),
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    nulls(x, &format!("{path}/{i}"), out);
                }
            }
            Value::Object(o) => {
                for (k, x) in o {
                    nulls(x, &format!("{path}/{k}"), out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn writes_no_nulls_or_empty_lists() {
        let doc = sample();
        let out = GlbDoc::parse(&convert(&doc, &confirmed(&doc)).unwrap().to_bytes()).unwrap();
        let mut found = Vec::new();
        nulls(&out.json, "", &mut found);
        assert!(found.is_empty(), "nulls at {found:?}");
        let meta = &out.json["extensions"]["VRMC_vrm"]["meta"];
        assert!(meta.get("references").is_none_or(|r| !r.as_array().is_some_and(Vec::is_empty)));
    }

    #[test]
    fn marks_vertex_and_index_views() {
        let doc = sample();
        let out = convert(&doc, &confirmed(&doc)).unwrap();
        let p = &out.json["meshes"][0]["primitives"][0];
        let target = |a: &Value| {
            let view = index(&out.json["accessors"][index(a).unwrap()]["bufferView"]).unwrap();
            out.json["bufferViews"][view]["target"].as_u64()
        };
        assert_eq!(target(&p["attributes"]["POSITION"]), Some(34962));
        assert_eq!(target(&p["indices"]), Some(34963));
        let image_view = index(&out.json["images"][0]["bufferView"]).unwrap();
        assert!(out.json["bufferViews"][image_view].get("target").is_none());
    }

    #[test]
    fn needs_confirmation_and_vrm0() {
        let doc = sample();
        assert!(convert(&doc, &License::default()).is_err());
        let out = convert(&doc, &confirmed(&doc)).unwrap();
        assert!(convert(&out, &confirmed(&doc)).is_err(), "already 1.0");
    }

    #[test]
    fn license_suggestions() {
        let l = License::from_vrm0(&json!({"licenseName": "CC_BY_NC_ND", "commercialUssageName": "Allow", "allowedUserName": "Everyone"}));
        assert_eq!(l.commercial, CommercialUsage::PersonalNonProfit);
        assert_eq!(l.modification, Modification::Prohibited);
        assert!(l.credit_required);
        assert_eq!(l.avatar_permission, AvatarPermission::Everyone);
        let l = License::from_vrm0(&json!({"licenseName": "Other"}));
        assert!(!l.redistribution);
        assert!(!l.confirmed);
    }

    #[test]
    fn springs_become_chains() {
        let doc = GlbDoc {
            json: json!({
                "nodes": [
                    {"children": [1, 3]}, {"children": [2]}, {}, {}
                ]
            }),
            bin: vec![],
        };
        let sec = json!({"boneGroups": [{"bones": [0], "stiffiness": 0.5, "gravityDir": {"x": 1.0, "y": 0.0, "z": 0.0}}]});
        let s = convert_springs(&doc, &sec).unwrap();
        let springs = s["springs"].as_array().unwrap();
        // 0 → 1 → 2 is one chain; 3 alone isn't a chain.
        assert_eq!(springs.len(), 1);
        assert_eq!(springs[0]["joints"].as_array().unwrap().len(), 3);
        assert!((f(&springs[0]["joints"][0]["gravityDir"][0], 0.0) + 1.0).abs() < 1e-6);
    }
}
