//! Unity packages (.unitypackage), as far as getting the model out of
//! one: it's a gzipped tar with a folder per file, named by an id, holding
//! the file itself ("asset") and where it goes in a project ("pathname").
//! Unpacked here to those places, so the model in it (an .fbx as a rule)
//! and its pictures can be added like any downloaded folder.
//!
//! Of the materials' settings, the toon shading of one shader is read
//! (Arktoon: see `toon_materials`) and given to the avatar as VRM's own
//! toon shading. What isn't read: other shaders' settings, and the
//! components on the model (VRChat's, Dynamic Bone's).

use std::collections::HashMap;

use bevy_math::{Quat, Vec3};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The list written beside a package's unpacked files: each file's id in
/// the package and its place, one to a line.
const IDS: &str = "snapera-ids.txt";
/// Written beside it when the user chose which of a model's prefabs is
/// meant: that prefab's place among the unpacked files.
const CHOSEN: &str = "snapera-prefab.txt";

/// The most files taken from one package.
const MOST_FILES: usize = 5000;

fn octal(field: &[u8]) -> u64 {
    field.iter().take_while(|b| **b != 0 && **b != b' ').fold(0, |n, b| n * 8 + u64::from(b.saturating_sub(b'0') & 7))
}

fn text(field: &[u8]) -> String {
    String::from_utf8_lossy(&field[..field.iter().position(|b| *b == 0).unwrap_or(field.len())]).into_owned()
}

/// The files of a tar: (name, where its bytes are).
fn tar_files(tar: &[u8]) -> Vec<(String, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut long_name: Option<String> = None;
    while at + 512 <= tar.len() {
        let head = &tar[at..at + 512];
        if head.iter().all(|b| *b == 0) {
            break;
        }
        let size = octal(&head[124..136]) as usize;
        let start = at + 512;
        let Some(end) = start.checked_add(size).filter(|e| *e <= tar.len()) else { break };
        match head[156] {
            // (A name too long for the header comes in a file before it.)
            b'L' => long_name = Some(text(&tar[start..end])),
            b'0' | 0 => {
                let prefix = text(&head[345..500]);
                let name = text(&head[..100]);
                let name = long_name.take().unwrap_or(if prefix.is_empty() { name } else { format!("{prefix}/{name}") });
                out.push((name, start..end));
            }
            _ => long_name = None,
        }
        at = start + size.div_ceil(512) * 512;
    }
    out
}

/// A place inside the folder for a project path ("Assets/Model/a.fbx"):
/// never outside it, whatever the package says.
fn place(into: &Path, pathname: &str) -> Option<PathBuf> {
    let mut out = into.to_path_buf();
    let mut any = false;
    for part in Path::new(pathname.trim()).components() {
        match part {
            Component::Normal(name) => {
                out.push(name);
                any = true;
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    any.then_some(out)
}

/// Unpacks a package's files into a folder, at their places in the
/// project. `left`: how many bytes may still be unpacked.
pub fn unpack_into(package: &Path, into: &Path, left: &mut u64) -> Result<(), String> {
    let file = std::fs::File::open(package).map_err(|e| e.to_string())?;
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(std::io::BufReader::new(file))
        .take(*left + 1)
        .read_to_end(&mut tar)
        .map_err(|_| "it isn't a Unity package Snapera can open (or it's cut short)".to_owned())?;
    if tar.len() as u64 > *left {
        return Err("it unpacks to more than Snapera takes".into());
    }
    *left -= tar.len() as u64;
    // Per id: where it goes, and its bytes.
    let mut names: HashMap<String, String> = HashMap::new();
    let mut assets: HashMap<String, std::ops::Range<usize>> = HashMap::new();
    // (A model's settings: they can list the ids of its parts.)
    let mut metas: HashMap<String, std::ops::Range<usize>> = HashMap::new();
    for (name, bytes) in tar_files(&tar) {
        let name = name.trim_start_matches("./").replace('\\', "/");
        let Some((id, what)) = name.split_once('/') else { continue };
        match what {
            "pathname" => {
                // (The first line; some have a second with nothing of use.)
                let path = String::from_utf8_lossy(&tar[bytes]).lines().next().unwrap_or("").to_owned();
                names.insert(id.to_owned(), path);
            }
            "asset" => {
                assets.insert(id.to_owned(), bytes);
            }
            "asset.meta" => {
                metas.insert(id.to_owned(), bytes);
            }
            _ => {}
        }
    }
    if assets.is_empty() {
        return Err("there are no files in it".into());
    }
    let mut ids = String::new();
    for (id, bytes) in assets.into_iter().take(MOST_FILES) {
        let Some(to) = names.get(&id).and_then(|n| place(into, n)) else { continue };
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(&to, &tar[bytes]).map_err(|e| e.to_string())?;
        if to.extension().is_some_and(|e| e.eq_ignore_ascii_case("fbx"))
            && let Some(meta) = metas.get(&id)
        {
            let _ = std::fs::write(PathBuf::from(format!("{}.meta", to.display())), &tar[meta.clone()]);
        }
        // (Unity's files name each other by these ids, not by path.)
        if let Ok(from) = to.strip_prefix(into) {
            ids.push_str(&format!("{id}\t{}\n", from.to_string_lossy().replace('\\', "/")));
        }
    }
    let _ = std::fs::write(into.join(IDS), ids);
    Ok(())
}

/// A Unity material's numbers and colors, by their names ("_OutlineWidth"),
/// from its file: text in newer packages, packed in older ones (there each
/// name is written with its length before it and its value after).
struct Props<'a>(&'a [u8]);

impl Props<'_> {
    fn text(&self) -> Option<&str> {
        self.0.starts_with(b"%YAML").then(|| std::str::from_utf8(self.0).ok()).flatten()
    }

    fn after(&self, name: &str) -> Option<&[u8]> {
        let mut mark = (name.len() as u32).to_le_bytes().to_vec();
        mark.extend(name.as_bytes());
        let at = self.0.windows(mark.len()).position(|w| w == mark)?;
        self.0.get(at + 4 + name.len().div_ceil(4) * 4..)
    }

    fn number(&self, name: &str) -> Option<f32> {
        if let Some(text) = self.text() {
            let line = text.lines().find_map(|l| l.trim().strip_prefix("- ")?.strip_prefix(name)?.strip_prefix(':'))?;
            return line.trim().parse().ok();
        }
        let b = self.after(name)?.get(..4)?;
        Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]])).filter(|v| v.is_finite())
    }

    fn color(&self, name: &str) -> Option<[f32; 4]> {
        if let Some(text) = self.text() {
            let line = text.lines().find_map(|l| l.trim().strip_prefix("- ")?.strip_prefix(name)?.strip_prefix(':'))?;
            let part = |key: &str| line.split(&['{', ',', '}'][..]).find_map(|p| p.trim().strip_prefix(key)?.trim().parse::<f32>().ok());
            return Some([part("r:")?, part("g:")?, part("b:")?, part("a:").unwrap_or(1.0)]);
        }
        let b = self.after(name)?.get(..16)?;
        let v: Vec<f32> = b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        v.iter().all(|c| c.is_finite() && (-0.01..=64.0).contains(c)).then(|| [v[0], v[1], v[2], v[3]])
    }
}

/// A color as glTF keeps them (Unity's are as painted).
fn linear(c: [f32; 4]) -> [f32; 3] {
    [c[0], c[1], c[2]].map(|v| v.clamp(0.0, 1.0).powf(2.2))
}

/// An Arktoon material's settings as VRM's toon shading (MToon) has them:
/// where light turns to shade and how sharply, how dark the shade is, the
/// outline, the rim light. Returns the MToon settings and the glow color.
fn arktoon(props: &Props) -> Option<(serde_json::Value, Option<[f32; 3]>)> {
    // (Only Arktoon has these.)
    let border = props.number("_Shadowborder")?;
    let blur = props.number("_ShadowborderBlur").unwrap_or(0.05);
    let strength = props.number("_ShadowStrength").unwrap_or(0.5).clamp(0.0, 1.0);
    // The shade: the color itself, darker by the shadow's strength. Its
    // "plan B" shifts the color first (brighter or duller) and says how
    // much of that darkening is mixed in.
    let dark = if props.number("_ShadowPlanBUsePlanB").is_some_and(|v| v > 0.5) {
        let mix = props.number("_ShadowPlanBDefaultShadowMix").unwrap_or(1.0).clamp(0.0, 1.0);
        props.number("_ShadowPlanBValueFromBase").unwrap_or(1.0).clamp(0.0, 1.5) * (1.0 - strength * mix)
    } else {
        1.0 - strength
    };
    let shade = dark.clamp(0.0, 1.0).powf(2.2);
    let mut toon = serde_json::json!({
        "specVersion": "1.0",
        "shadeColorFactor": [shade, shade, shade],
        // (Arktoon's border is on light from 0 to 1; MToon's shift on
        // light from -1 to 1, the other way round.)
        "shadingShiftFactor": (1.0 - 2.0 * border).clamp(-1.0, 1.0),
        "shadingToonyFactor": (1.0 - 2.0 * blur).clamp(0.0, 1.0),
        "giEqualizationFactor": 0.9,
    });
    if props.number("_UseOutline").is_some_and(|v| v > 0.5) {
        // (Arktoon's width is in centimeters.)
        toon["outlineWidthMode"] = "worldCoordinates".into();
        toon["outlineWidthFactor"] = (props.number("_OutlineWidth").unwrap_or(0.1).clamp(0.0, 1.0) * 0.01).into();
        toon["outlineColorFactor"] = serde_json::json!(linear(props.color("_OutlineColor").unwrap_or([0.0, 0.0, 0.0, 1.0])));
        toon["outlineLightingMixFactor"] = 0.0.into();
    }
    if props.number("_UseRim").is_some_and(|v| v > 0.5) {
        let much = props.number("_RimBlend").unwrap_or(1.0).clamp(0.0, 1.0);
        toon["parametricRimColorFactor"] = serde_json::json!(linear(props.color("_RimColor").unwrap_or([1.0; 4])).map(|v| v * much));
        toon["parametricRimFresnelPowerFactor"] = props.number("_RimFresnelPower").unwrap_or(1.0).max(0.1).into();
    }
    let glow = props.color("_EmissionColor").map(linear).filter(|c| c.iter().any(|v| *v > 0.001));
    Some((toon, glow))
}

/// The same for lilToon. (Its names, from its source: not tried on a
/// package.)
fn liltoon(props: &Props) -> Option<(serde_json::Value, Option<[f32; 3]>)> {
    let border = props.number("_ShadowBorder")?;
    props.number("_UseShadow")?;
    let mut toon = serde_json::json!({ "specVersion": "1.0", "giEqualizationFactor": 0.9 });
    if props.number("_UseShadow").is_some_and(|v| v > 0.5) {
        let strength = props.number("_ShadowStrength").unwrap_or(1.0).clamp(0.0, 1.0);
        let shade = linear(props.color("_ShadowColor").unwrap_or([0.82, 0.76, 0.85, 1.0])).map(|v| 1.0 - strength * (1.0 - v));
        toon["shadeColorFactor"] = serde_json::json!(shade);
        toon["shadingShiftFactor"] = (1.0 - 2.0 * border).clamp(-1.0, 1.0).into();
        toon["shadingToonyFactor"] = (1.0 - 2.0 * props.number("_ShadowBlur").unwrap_or(0.1)).clamp(0.0, 1.0).into();
    } else {
        // Its shadows are off: in Unity it's lit flat, the same from every
        // side. Here that reads as a cutout, so it gets a soft shade in
        // the color its own shadow would have had.
        toon["shadeColorFactor"] = serde_json::json!(linear(props.color("_ShadowColor").unwrap_or([0.82, 0.76, 0.85, 1.0])).map(|v| v * 0.55));
        toon["shadingShiftFactor"] = (-0.15).into();
        toon["shadingToonyFactor"] = 0.85.into();
    }
    // (Its outline is a shader of its own; the width is there either way,
    // in centimeters.)
    // (Newer ones say outright whether the outline is on.)
    let outlined = props.number("_UseOutline").is_none_or(|v| v > 0.5);
    if let Some(width) = props.number("_OutlineWidth").filter(|w| *w > 0.0 && outlined) {
        if props.color("_OutlineColor").is_some() {
            toon["outlineWidthMode"] = "worldCoordinates".into();
            toon["outlineWidthFactor"] = (width.clamp(0.0, 1.0) * 0.01).into();
            toon["outlineColorFactor"] = serde_json::json!(linear(props.color("_OutlineColor").unwrap_or([0.0, 0.0, 0.0, 1.0])));
            toon["outlineLightingMixFactor"] = 0.0.into();
        }
    }
    if props.number("_UseRim").is_some_and(|v| v > 0.5) {
        let c = props.color("_RimColor").unwrap_or([1.0; 4]);
        toon["parametricRimColorFactor"] = serde_json::json!(linear(c).map(|v| v * c[3].clamp(0.0, 1.0)));
        toon["parametricRimFresnelPowerFactor"] = props.number("_RimFresnelPower").unwrap_or(3.0).max(0.1).into();
    }
    let glow = props.number("_UseEmission").is_some_and(|v| v > 0.5).then(|| props.color("_EmissionColor").map(linear)).flatten().filter(|c| c.iter().any(|v| *v > 0.001));
    Some((toon, glow))
}

/// The same for Unity-chan Toon Shader 2: its first shade color and where
/// that shade starts, and its outline (in millimeters).
fn unity_chan(props: &Props) -> Option<(serde_json::Value, Option<[f32; 3]>)> {
    // (Only it has these.)
    let step = props.number("_BaseColor_Step")?;
    let shade = linear(props.color("_1st_ShadeColor")?);
    let mut toon = serde_json::json!({
        "specVersion": "1.0",
        "shadeColorFactor": shade,
        "shadingShiftFactor": (1.0 - 2.0 * step).clamp(-1.0, 1.0),
        "shadingToonyFactor": (1.0 - props.number("_BaseShade_Feather").unwrap_or(0.0)).clamp(0.0, 1.0),
        "giEqualizationFactor": 0.9,
    });
    if let (Some(width), Some(color)) = (props.number("_Outline_Width").filter(|w| *w > 0.0), props.color("_Outline_Color")) {
        toon["outlineWidthMode"] = "worldCoordinates".into();
        toon["outlineWidthFactor"] = (width.min(10.0) * 0.001).into();
        toon["outlineColorFactor"] = serde_json::json!(linear(color));
        toon["outlineLightingMixFactor"] = 0.0.into();
    }
    if props.number("_RimLight").is_some_and(|v| v > 0.5) {
        let c = props.color("_RimLightColor").unwrap_or([1.0; 4]);
        toon["parametricRimColorFactor"] = serde_json::json!(linear(c));
        toon["parametricRimFresnelPowerFactor"] = 3.0.into();
    }
    Some((toon, None))
}

/// The same for Poiyomi Toon. (Its names, as its materials keep them: not
/// tried on a package.)
fn poiyomi(props: &Props) -> Option<(serde_json::Value, Option<[f32; 3]>)> {
    // (Only Poiyomi has these two together.)
    props.number("_LightingMode")?;
    let strength = props.number("_ShadowStrength").or_else(|| props.number("_LightingShadowStrength"))?.clamp(0.0, 1.0);
    let tint = props.color("_LightingShadowColor").map_or([0.0; 3], linear);
    let shade = tint.map(|v| 1.0 - strength * (1.0 - v));
    let mut toon = serde_json::json!({
        "specVersion": "1.0",
        "shadeColorFactor": shade,
        "shadingShiftFactor": (-props.number("_ShadowOffset").unwrap_or(0.0)).clamp(-1.0, 1.0),
        "shadingToonyFactor": 0.9,
        "giEqualizationFactor": 0.9,
    });
    if props.number("_EnableOutlines").is_some_and(|v| v > 0.5) {
        // (Its width is in centimeters too.)
        toon["outlineWidthMode"] = "worldCoordinates".into();
        toon["outlineWidthFactor"] = (props.number("_LineWidth").unwrap_or(1.0).clamp(0.0, 10.0) * 0.001).into();
        toon["outlineColorFactor"] = serde_json::json!(linear(props.color("_LineColor").unwrap_or([0.0, 0.0, 0.0, 1.0])));
        toon["outlineLightingMixFactor"] = 0.0.into();
    }
    if props.number("_EnableRimLighting").is_some_and(|v| v > 0.5) {
        let much = props.number("_RimStrength").unwrap_or(1.0).clamp(0.0, 1.0);
        toon["parametricRimColorFactor"] = serde_json::json!(linear(props.color("_RimLightColor").unwrap_or([1.0; 4])).map(|v| v * much));
        toon["parametricRimFresnelPowerFactor"] = (1.0 / props.number("_RimWidth").unwrap_or(0.8).clamp(0.05, 1.0) * 2.0).into();
    }
    let glow = props.number("_EnableEmission").is_some_and(|v| v > 0.5).then(|| props.color("_EmissionColor").map(linear)).flatten().filter(|c| c.iter().any(|v| *v > 0.001));
    Some((toon, glow))
}

/// The parts of a prefab in text: each one's kind (Unity's class number),
/// its id in the file, and what it says.
fn prefab_parts(prefab: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    prefab.split("\n--- !u!").skip(1).filter_map(|doc| {
        let (head, body) = doc.split_once('\n').unwrap_or((doc, ""));
        let mut head = head.split_whitespace();
        Some((head.next()?, head.next()?.strip_prefix('&')?, body))
    })
}

/// A setting of a prefab's part: what follows `name:` on its line.
fn field<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    body.lines().find_map(|l| l.trim_start_matches([' ', '-']).strip_prefix(name)?.strip_prefix(':').map(str::trim))
}

/// The id in a setting that points at another part (`{fileID: 12}`). None
/// for one that points at nothing.
fn pointed(value: &str) -> Option<&str> {
    let id = value.split("fileID:").nth(1)?.trim_start();
    let id = &id[..id.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(id.len())];
    (!id.is_empty() && id != "0").then_some(id)
}

/// A number setting.
fn amount(body: &str, name: &str) -> Option<f32> {
    field(body, name)?.parse().ok().filter(|v: &f32| v.is_finite())
}

/// The names of a prefab's objects, by the object's id and by the id of
/// its place among the bones (its "transform").
fn prefab_names(prefab: &str) -> HashMap<&str, &str> {
    let mut names: HashMap<&str, &str> = HashMap::new();
    for (class, id, body) in prefab_parts(prefab) {
        if class == "1"
            && let Some(name) = field(body, "m_Name")
        {
            names.insert(id, name.trim_matches(|c| c == '"' || c == '\''));
        }
    }
    let mut places = Vec::new();
    for (class, id, body) in prefab_parts(prefab) {
        if class == "4"
            && let Some(name) = field(body, "m_GameObject").and_then(pointed).and_then(|o| names.get(o))
        {
            places.push((id, *name));
        }
    }
    names.extend(places);
    names
}

/// Which material each piece of each mesh has, as a prefab in text says
/// it: by the mesh object's name, the materials' ids in order. (Only
/// prefabs that hold their whole model say; ones that only list changes
/// to it name nothing.)
fn prefab_materials(prefab: &str) -> HashMap<String, Vec<String>> {
    let names = prefab_names(prefab);
    let mut out = HashMap::new();
    for (class, _, body) in prefab_parts(prefab) {
        // (Skinned and plain mesh renderers.)
        if class != "137" && class != "23" {
            continue;
        }
        let Some(name) = field(body, "m_GameObject").and_then(pointed).and_then(|o| names.get(o)) else { continue };
        let materials: Vec<String> = body
            .lines()
            .skip_while(|l| l.trim() != "m_Materials:")
            .skip(1)
            .take_while(|l| l.trim_start().starts_with("- "))
            .map(|l| l.split("guid:").nth(1).map_or(String::new(), |g| g.trim().chars().take_while(char::is_ascii_hexdigit).collect()))
            .collect();
        out.insert((*name).to_owned(), materials);
    }
    out
}

/// The bones a prefab's sway settings move, and how: for each set of
/// settings (Dynamic Bone's, or VRChat's PhysBones), the name of the bone
/// names of the bones it moves (the one it starts at and all under it,
/// as the prefab arranges them, but for those it's told to leave alone)
/// and how they move, and the ids of the shapes they're kept out of
/// (their colliders). The two are told by their settings' names.
///
/// How they move is matched by feel, not by formula: the three work
/// differently inside. Dynamic Bone's numbers go the way VRM converters
/// take them the other way (its elasticity is a twentieth of VRM's
/// stiffness); its damping is VRM's drag.
fn prefab_sways(prefab: &str) -> Vec<(Vec<String>, crate::convert::sway::Feel, Vec<String>)> {
    let names = prefab_names(prefab);
    // What's under what: a prefab often sorts a model's bones into groups
    // of its own, so it's the prefab's tree that says.
    let mut under: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut place_of: HashMap<&str, &str> = HashMap::new();
    for (class, id, body) in prefab_parts(prefab) {
        if class != "4" {
            continue;
        }
        if let Some(father) = field(body, "m_Father").and_then(pointed) {
            under.entry(father).or_default().push(id);
        }
        if let Some(object) = field(body, "m_GameObject").and_then(pointed) {
            place_of.insert(object, id);
        }
    }
    let mut out = Vec::new();
    for (class, _, body) in prefab_parts(prefab) {
        if class != "114" || amount(body, "m_Enabled") == Some(0.0) {
            continue;
        }
        // (A list of bones: the lines after its name, or `[]` on it.)
        let listed = |name: &str| -> Vec<&str> {
            body.lines()
                .skip_while(|l| !l.trim().starts_with(name))
                .skip(1)
                .take_while(|l| l.trim_start().starts_with("- "))
                .filter_map(pointed)
                .collect()
        };
        let (root, left_alone, feel, hits) = if let (Some(root), Some(damping), Some(elasticity)) = (field(body, "m_Root"), amount(body, "m_Damping"), amount(body, "m_Elasticity")) {
            let gravity = field(body, "m_Gravity").and_then(|g| g.split("y:").nth(1)).and_then(|y| y.trim_matches(|c: char| c == '}' || c == ',' || c.is_whitespace()).split(',').next()?.trim().parse::<f32>().ok()).unwrap_or(0.0);
            let feel = crate::convert::sway::Feel {
                stiffness: (elasticity / 0.05 + amount(body, "m_Stiffness").unwrap_or(0.0) * 2.0).clamp(0.1, 4.0),
                gravity: (-gravity / 0.05).clamp(-2.0, 2.0),
                drag: damping.clamp(0.05, 0.9),
                radius: amount(body, "m_Radius").unwrap_or(0.0).clamp(0.0, 0.5),
            };
            (root, listed("m_Exclusions:"), feel, listed("m_Colliders:"))
        } else if let (Some(root), Some(pull), Some(spring)) = (field(body, "rootTransform"), amount(body, "pull"), amount(body, "spring")) {
            let feel = crate::convert::sway::Feel {
                stiffness: (pull * 5.0 + amount(body, "stiffness").unwrap_or(0.0) * 2.0).clamp(0.1, 4.0),
                // (A PhysBone at full spring bounces on and on; VRM's
                // springs with no drag whip about, so some always stays.)
                gravity: (amount(body, "gravity").unwrap_or(0.0) * 0.2).clamp(-2.0, 2.0),
                drag: (1.0 - spring * 0.75).clamp(0.25, 0.9),
                radius: amount(body, "radius").unwrap_or(0.0).clamp(0.0, 0.5),
            };
            (root, listed("ignoreTransforms:"), feel, listed("colliders:"))
        } else {
            continue;
        };
        // (Set on no bone: it starts at the object it's on.)
        let Some(at) = pointed(root).or_else(|| field(body, "m_GameObject").and_then(pointed).and_then(|o| place_of.get(o).copied())) else { continue };
        let mut bones = Vec::new();
        let mut todo = vec![at];
        while let Some(id) = todo.pop() {
            if left_alone.contains(&id) || bones.len() > 4096 {
                continue;
            }
            if let Some(name) = names.get(id) {
                bones.push((*name).to_owned());
            }
            todo.extend(under.get(id).into_iter().flatten().copied());
        }
        if !bones.is_empty() {
            out.push((bones, feel, hits.into_iter().map(str::to_owned).collect()));
        }
    }
    out
}

/// How each bone is turned in a prefab (a prefab can pose a model's bones
/// its own way: a tail curled down that the model's file has straight
/// up), by the bone's name, as glTF counts turns (Unity's are mirrored).
/// A name used twice is left out.
fn prefab_turns(prefab: &str) -> HashMap<String, [f32; 4]> {
    let names = prefab_names(prefab);
    let mut out: HashMap<String, Option<[f32; 4]>> = HashMap::new();
    for (class, id, body) in prefab_parts(prefab) {
        if class != "4" {
            continue;
        }
        let (Some(name), Some(turn)) = (names.get(id), field(body, "m_LocalRotation")) else { continue };
        let part = |key: &str| turn.split(&['{', ',', '}'][..]).find_map(|p| p.trim().strip_prefix(key)?.trim().parse::<f32>().ok());
        let turn = (|| Some([part("x:")?, -part("y:")?, -part("z:")?, part("w:")?]))();
        out.entry((*name).to_owned()).and_modify(|t| *t = None).or_insert(turn);
    }
    out.into_iter().filter_map(|(name, turn)| Some((name, turn?))).collect()
}

/// A vector setting (`{x: 1, y: 2, z: 3}`), as Unity has it.
fn vector(value: &str) -> Option<Vec3> {
    let part = |key: &str| value.split(&['{', ',', '}'][..]).find_map(|p| p.trim().strip_prefix(key)?.trim().parse::<f32>().ok());
    Some(Vec3::new(part("x:")?, part("y:")?, part("z:")?))
}

/// Where each object of a prefab sits in the one above it, by the id of
/// its place: (the place above, the object's name, position, turn,
/// size), as Unity has them.
fn prefab_places(prefab: &str) -> HashMap<&str, (Option<&str>, &str, Vec3, Quat, Vec3)> {
    let names = prefab_names(prefab);
    let mut out = HashMap::new();
    for (class, id, body) in prefab_parts(prefab) {
        if class != "4" {
            continue;
        }
        let Some(name) = names.get(id) else { continue };
        let turn = field(body, "m_LocalRotation").and_then(|t| {
            let part = |key: &str| t.split(&['{', ',', '}'][..]).find_map(|p| p.trim().strip_prefix(key)?.trim().parse::<f32>().ok());
            Some(Quat::from_xyzw(part("x:")?, part("y:")?, part("z:")?, part("w:")?))
        });
        out.insert(
            id,
            (
                field(body, "m_Father").and_then(pointed),
                *name,
                field(body, "m_LocalPosition").and_then(vector).unwrap_or(Vec3::ZERO),
                turn.filter(|t| (t.length() - 1.0).abs() < 0.01).map_or(Quat::IDENTITY, Quat::normalize),
                field(body, "m_LocalScale").and_then(vector).unwrap_or(Vec3::ONE),
            ),
        );
    }
    out
}

/// A shape that swaying parts are kept out of: a ball, or a capsule from
/// `at` to `end`, on a bone, as Unity has it (in the bone's own space).
#[derive(Clone, Debug, PartialEq)]
struct Shape {
    /// The id of the place it's set on.
    on: String,
    at: Vec3,
    end: Option<Vec3>,
    radius: f32,
}

/// The collision shapes a prefab's sway settings name, by their ids:
/// VRChat's PhysBone colliders and Dynamic Bone's, balls and capsules
/// that keep things out. (Planes, and ones that keep things in, aren't
/// taken.)
fn prefab_shapes(prefab: &str) -> HashMap<String, Shape> {
    let mut place_of: HashMap<&str, &str> = HashMap::new();
    for (class, id, body) in prefab_parts(prefab) {
        if class == "4"
            && let Some(object) = field(body, "m_GameObject").and_then(pointed)
        {
            place_of.insert(object, id);
        }
    }
    let mut out = HashMap::new();
    for (class, id, body) in prefab_parts(prefab) {
        if class != "114" {
            continue;
        }
        let own = field(body, "m_GameObject").and_then(pointed).and_then(|o| place_of.get(o).copied());
        // (Along which way a capsule lies, how long with its caps.)
        let (on, at, along, height, radius) = if let (Some(kind), Some(inside), Some(radius)) = (amount(body, "shapeType"), amount(body, "insideBounds"), amount(body, "radius")) {
            if inside > 0.5 || kind > 1.5 {
                continue;
            }
            let turn = field(body, "rotation")
                .and_then(|t| {
                    let part = |key: &str| t.split(&['{', ',', '}'][..]).find_map(|p| p.trim().strip_prefix(key)?.trim().parse::<f32>().ok());
                    Some(Quat::from_xyzw(part("x:")?, part("y:")?, part("z:")?, part("w:")?))
                })
                .filter(|t| (t.length() - 1.0).abs() < 0.01)
                .map_or(Quat::IDENTITY, Quat::normalize);
            let height = if kind > 0.5 { amount(body, "height").unwrap_or(0.0) } else { 0.0 };
            (field(body, "rootTransform").and_then(pointed).or(own), field(body, "position").and_then(vector).unwrap_or(Vec3::ZERO), turn * Vec3::Y, height, radius)
        } else if let (Some(bound), Some(radius), Some(direction)) = (amount(body, "m_Bound"), amount(body, "m_Radius"), amount(body, "m_Direction")) {
            if bound > 0.5 {
                continue;
            }
            let along = [Vec3::X, Vec3::Y, Vec3::Z][(direction as usize).min(2)];
            (own, field(body, "m_Center").and_then(vector).unwrap_or(Vec3::ZERO), along, amount(body, "m_Height").unwrap_or(0.0), radius)
        } else {
            continue;
        };
        let Some(on) = on else { continue };
        if !(radius > 0.0 && radius < 10.0) {
            continue;
        }
        let half = (height / 2.0 - radius).max(0.0);
        let (at, end) = if half > 1e-5 { (at - along * half, Some(at + along * half)) } else { (at, None) };
        out.insert(id.to_owned(), Shape { on: on.to_owned(), at, end, radius });
    }
    out
}

/// The face shapes a VRChat avatar's own settings name: its mouth's
/// sounds and its blink, as (the mesh object's name, the shape, VRChat's
/// name for what it is). A shape is its name (the mouth's) or its place
/// in the mesh's list (the blink's).
fn prefab_face(prefab: &str) -> Vec<(String, Result<String, usize>, &'static str)> {
    let names = prefab_names(prefab);
    // (A renderer's object.)
    let mesh_of = |renderer: &str| {
        prefab_parts(prefab).find(|(class, id, _)| *class == "137" && *id == renderer).and_then(|(_, _, body)| field(body, "m_GameObject").and_then(pointed)).and_then(|o| names.get(o).copied())
    };
    let mut out = Vec::new();
    for (class, _, body) in prefab_parts(prefab) {
        if class != "114" || !body.contains("VisemeBlendShapes:") {
            continue;
        }
        if let Some(mesh) = field(body, "VisemeSkinnedMesh").and_then(pointed).and_then(mesh_of) {
            let listed: Vec<&str> = body.lines().skip_while(|l| l.trim() != "VisemeBlendShapes:").skip(1).take_while(|l| l.trim_start().starts_with("- ")).map(|l| l.trim_start()[2..].trim().trim_matches(|c| c == '"' || c == '\'')).collect();
            // (VRChat's fifteen, in its order: the five vowels are last.)
            for (at, known) in [(10, "vrc.v_aa"), (11, "vrc.v_e"), (12, "vrc.v_ih"), (13, "vrc.v_oh"), (14, "vrc.v_ou")] {
                if let Some(shape) = listed.get(at).filter(|s| !s.is_empty()) {
                    out.push((mesh.to_owned(), Ok((*shape).to_owned()), known));
                }
            }
        }
        // The eyelids' shapes: three numbers packed as text (blink, looking
        // up, looking down), each the shape's place in the mesh's list.
        if let (Some(mesh), Some(packed)) = (field(body, "eyelidsSkinnedMesh").and_then(pointed).and_then(mesh_of), field(body, "eyelidsBlendshapes"))
            && let Some(first) = packed.get(..8)
            && let Ok(bytes) = (0..4).map(|i| u8::from_str_radix(&first[i * 2..i * 2 + 2], 16)).collect::<Result<Vec<u8>, _>>()
        {
            let blink = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            if blink >= 0 {
                out.push((mesh.to_owned(), Err(blink as usize), "vrc.blink"));
            }
        }
    }
    out
}

/// A prefab that only lists changes to another prefab (a "variant"),
/// written out whole: the other one's text with the changes made to it
/// and what the variant adds put after. None if it isn't one, or the
/// other can't be had (`other`: a prefab's text by its id in the
/// package).
fn whole_prefab(text: &str, other: &dyn Fn(&str) -> Option<String>, deep: usize) -> Option<String> {
    let guid = |line: &str| line.split("guid:").nth(1).map(|g| g.trim().chars().take_while(char::is_ascii_hexdigit).collect::<String>());
    let source = text.lines().find_map(|l| l.trim().strip_prefix("m_SourcePrefab:").and_then(guid))?;
    let mut base = other(&source)?;
    if base.contains("m_SourcePrefab:") && deep < 4 {
        base = whole_prefab(&base, other, deep + 1).unwrap_or(base);
    }
    // The other's parts the variant speaks of are in it by ids of its
    // own: each back to the other's.
    let mut same: Vec<(String, String)> = Vec::new();
    let mut added = String::new();
    for doc in text.split("\n--- !u!").skip(1) {
        let (head, body) = doc.split_once('\n').unwrap_or((doc, ""));
        let mut words = head.split_whitespace();
        let (Some(_), Some(id)) = (words.next(), words.next().and_then(|i| i.strip_prefix('&'))) else { continue };
        if head.contains("stripped") {
            if let Some(of) = field(body, "m_CorrespondingSourceObject").and_then(pointed) {
                same.push((id.to_owned(), of.to_owned()));
            }
        } else if !head.starts_with("1001 ") {
            added.push_str("\n--- !u!");
            added.push_str(doc);
        }
    }
    for (mine, theirs) in &same {
        added = added.replace(&format!("{{fileID: {mine}}}"), &format!("{{fileID: {theirs}}}"));
    }
    // The changes: each names a part of the other, what of it, and the
    // new value (a number, or another file for a material).
    let mut changes: Vec<(String, String, String)> = Vec::new();
    let mut lines = text.lines().skip_while(|l| l.trim() != "m_Modifications:").skip(1).peekable();
    while let Some(line) = lines.next() {
        let Some(target) = line.trim().strip_prefix("- target:") else {
            if !line.starts_with("    ") {
                break;
            }
            continue;
        };
        let (Some(target), Some(path)) = (pointed(target), lines.next().and_then(|l| l.trim().strip_prefix("propertyPath:")).map(str::trim)) else { continue };
        let value = lines.next().and_then(|l| l.trim().strip_prefix("value:")).map(str::trim).unwrap_or("");
        let file = lines.peek().and_then(|l| l.trim().strip_prefix("objectReference:")).map(str::trim).unwrap_or("");
        changes.push((target.to_owned(), path.to_owned(), if path.starts_with("m_Materials") { file.to_owned() } else { value.to_owned() }));
    }
    let mut out = String::with_capacity(base.len() + added.len());
    for (n, doc) in base.split("\n--- !u!").enumerate() {
        if n == 0 {
            out.push_str(doc);
            continue;
        }
        out.push_str("\n--- !u!");
        let id = doc.split_whitespace().nth(1).and_then(|i| i.strip_prefix('&')).unwrap_or("");
        let mine: Vec<&(String, String, String)> = changes.iter().filter(|(target, _, _)| target == id).collect();
        if mine.is_empty() {
            out.push_str(doc);
            continue;
        }
        let mut material = 0;
        let mut in_materials = false;
        for (i, line) in doc.lines().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let trimmed = line.trim();
            if trimmed == "m_Materials:" {
                in_materials = true;
                out.push_str(line);
                continue;
            }
            if in_materials && trimmed.starts_with("- ") {
                let wanted = format!("m_Materials.Array.data[{material}]");
                material += 1;
                match mine.iter().find(|(_, path, _)| *path == wanted) {
                    Some((_, _, file)) => out.push_str(&format!("  - {file}")),
                    None => out.push_str(line),
                }
                continue;
            }
            in_materials = false;
            // (A turn or a place: one of its numbers at a time.)
            let changed = ["m_LocalRotation", "m_LocalPosition", "m_LocalScale"].iter().find_map(|name| {
                let rest = trimmed.strip_prefix(name)?.strip_prefix(':')?;
                let mut parts: Vec<(String, String)> = rest.trim().trim_matches(|c| c == '{' || c == '}').split(',').filter_map(|p| p.split_once(':').map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))).collect();
                let mut any = false;
                for (key, value) in &mut parts {
                    if let Some((_, _, new)) = mine.iter().find(|(_, path, _)| *path == format!("{name}.{key}")) {
                        *value = new.clone();
                        any = true;
                    }
                }
                any.then(|| format!("  {name}: {{{}}}", parts.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", ")))
            });
            match changed {
                Some(new) => out.push_str(&new),
                None => out.push_str(line),
            }
        }
    }
    out.push_str(&added);
    Some(out)
}

/// The 64-bit xxHash of some bytes (seed 0): how Unity numbers the parts
/// of a model it imports (see `model_as_prefab`).
fn xxh64(data: &[u8]) -> u64 {
    const P1: u64 = 11400714785074694791;
    const P2: u64 = 14029467366897019727;
    const P3: u64 = 1609587929392839161;
    const P4: u64 = 9650029242287828579;
    const P5: u64 = 2870177450012600261;
    let word = |at: usize| u64::from_le_bytes(data[at..at + 8].try_into().expect("eight bytes"));
    let round = |acc: u64, input: u64| acc.wrapping_add(input.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1);
    let (n, mut i) = (data.len(), 0);
    let mut h = if n >= 32 {
        let mut v = [P1.wrapping_add(P2), P2, 0, 0u64.wrapping_sub(P1)];
        while i + 32 <= n {
            for (k, v) in v.iter_mut().enumerate() {
                *v = round(*v, word(i + 8 * k));
            }
            i += 32;
        }
        let mut h = v[0].rotate_left(1).wrapping_add(v[1].rotate_left(7)).wrapping_add(v[2].rotate_left(12)).wrapping_add(v[3].rotate_left(18));
        for v in v {
            h = (h ^ round(0, v)).wrapping_mul(P1).wrapping_add(P4);
        }
        h
    } else {
        P5
    };
    h = h.wrapping_add(n as u64);
    while i + 8 <= n {
        h = (h ^ round(0, word(i))).rotate_left(27).wrapping_mul(P1).wrapping_add(P4);
        i += 8;
    }
    if i + 4 <= n {
        let four = u64::from(u32::from_le_bytes(data[i..i + 4].try_into().expect("four bytes")));
        h = (h ^ four.wrapping_mul(P1)).rotate_left(23).wrapping_mul(P2).wrapping_add(P3);
        i += 4;
    }
    while i < n {
        h = (h ^ u64::from(data[i]).wrapping_mul(P5)).rotate_left(11).wrapping_mul(P1);
        i += 1;
    }
    h ^= h >> 33;
    h = h.wrapping_mul(P2);
    h ^= h >> 29;
    h = h.wrapping_mul(P3);
    h ^ (h >> 32)
}

/// A model written out as a prefab would have it: an object and its place
/// for every node, a renderer for every mesh, each under the id Unity
/// gives it. A prefab made straight from a model (and changed, added to)
/// speaks of the model's parts by those ids alone; with this for what
/// it's changes to, it reads like any other variant.
///
/// The ids: older Unity lists them in the model's `.meta` (`meta`), by
/// name. Newer Unity (2019.3 on) works each out from the part's kind and
/// name ("Type:Mesh->Body0", hashed; the number counts parts of that kind
/// with the same name). That was checked against one avatar's meshes; for
/// objects, places and renderers it's taken to be the same.
fn model_as_prefab(json: &serde_json::Value, meta: &str) -> String {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    // The table, where there is one: ids by (kind, name). The kind is the
    // id's hundred-thousands (1 object, 4 place, 137 and 23 renderers).
    let mut listed: HashMap<(u64, String), String> = HashMap::new();
    let mut first: Option<&str> = None;
    for line in meta.lines().map(str::trim) {
        // (Old: `100000: Armature`. Later: `- first: {1: 100000}` then
        // `second: Armature`.)
        if let Some(pair) = line.strip_prefix("- first:") {
            first = pair.trim().trim_matches(|c| c == '{' || c == '}').split(':').nth(1).map(str::trim);
        } else if let (Some(name), Some(id)) = (line.strip_prefix("second:"), first.take()) {
            if let Ok(number) = id.parse::<u64>() {
                listed.insert((number / 100_000, unquoted(name)), id.to_owned());
            }
        } else if let Some((id, name)) = line.split_once(':').filter(|(id, _)| id.len() >= 6 && id.chars().all(|c| c.is_ascii_digit())) {
            if let Ok(number) = id.parse::<u64>() {
                listed.insert((number / 100_000, unquoted(name)), id.to_owned());
            }
        }
    }
    // (The number after a name counts parts of that kind so named.)
    let mut seen: HashMap<(&'static str, String), usize> = HashMap::new();
    let mut id_of = |kind: &'static str, class: u64, name: &str| -> String {
        if let Some(id) = listed.get(&(class, name.to_owned())) {
            return id.clone();
        }
        let count = seen.entry((kind, name.to_owned())).or_insert(0);
        let id = xxh64(format!("Type:{kind}->{name}{count}").as_bytes()) as i64;
        *count += 1;
        // (Unity writes them as signed numbers.)
        id.to_string()
    };
    let parent: HashMap<usize, usize> = nodes.iter().enumerate().flat_map(|(i, n)| n["children"].as_array().into_iter().flatten().filter_map(move |c| Some((c.as_u64()? as usize, i)))).collect();
    let ids: Vec<Option<(String, String, String)>> = nodes
        .iter()
        .map(|n| {
            let name = n["name"].as_str()?;
            let renderer = if n["skin"].is_u64() { ("SkinnedMeshRenderer", 137) } else { ("MeshRenderer", 23) };
            Some((id_of("GameObject", 1, name), id_of("Transform", 4, name), id_of(renderer.0, renderer.1, name)))
        })
        .collect();
    let mut out = String::from("%YAML 1.1");
    for (i, node) in nodes.iter().enumerate() {
        let (Some((object, place, renderer)), Some(name)) = (&ids[i], node["name"].as_str()) else { continue };
        let above = parent.get(&i).and_then(|p| ids[*p].as_ref()).map_or("0", |(_, place, _)| place.as_str());
        let number = |v: &serde_json::Value, or: f64| v.as_f64().unwrap_or(or);
        // (As Unity has turns and places: mirrored.)
        let (r, t) = (&node["rotation"], &node["translation"]);
        out.push_str(&format!(
            "\n--- !u!1 &{object}\nGameObject:\n  m_Name: {name}\n  m_IsActive: 1\n--- !u!4 &{place}\nTransform:\n  m_GameObject: {{fileID: {object}}}\n  m_LocalRotation: {{x: {}, y: {}, z: {}, w: {}}}\n  m_LocalPosition: {{x: {}, y: {}, z: {}}}\n  m_LocalScale: {{x: 1, y: 1, z: 1}}\n  m_Father: {{fileID: {above}}}",
            number(&r[0], 0.0),
            -number(&r[1], 0.0),
            -number(&r[2], 0.0),
            number(&r[3], 1.0),
            -number(&t[0], 0.0),
            number(&t[1], 0.0),
            number(&t[2], 0.0),
        ));
        if let Some(mesh) = node["mesh"].as_u64() {
            let class = if node["skin"].is_u64() { 137 } else { 23 };
            out.push_str(&format!("\n--- !u!{class} &{renderer}\nRenderer:\n  m_GameObject: {{fileID: {object}}}\n  m_Enabled: 1\n  m_Materials:"));
            for _ in 0..json["meshes"][mesh as usize]["primitives"].as_array().map_or(0, Vec::len) {
                out.push_str("\n  - {fileID: 0}");
            }
            out.push_str("\n  m_StaticBatchInfo:");
        }
    }
    out.push('\n');
    out
}

/// What a Unity package's unpacked files say about a model among them.
struct Package {
    /// The package's files by their ids in it.
    by_id: HashMap<String, PathBuf>,
    /// Its materials' files, by name.
    mats: HashMap<String, PathBuf>,
    /// Its prefabs: the plain ones before their variants for phones and
    /// fallbacks.
    prefabs: Vec<PathBuf>,
    /// The model's own id.
    model_id: Option<String>,
    /// The folder everything was unpacked into.
    root: PathBuf,
    /// The model itself written out as a prefab would have it (see
    /// `model_as_prefab`), for prefabs that are changes to the model.
    model_text: Option<String>,
}

impl Package {
    /// `model`: the model's file, among the package's unpacked files.
    fn around(model: &Path) -> Option<Self> {
        // The package's files: from the model's folder up to the top of
        // what was unpacked ("Assets").
        let top = model.ancestors().skip(1).take(10).find(|dir| dir.file_name().is_some_and(|n| n == "Assets"))?;
        let root = top.parent().unwrap_or(top);
        let ids = std::fs::read_to_string(root.join(IDS)).unwrap_or_default();
        let by_id: HashMap<String, PathBuf> = ids.lines().filter_map(|l| l.split_once('\t')).map(|(id, path)| (id.to_owned(), root.join(path))).collect();
        let mut mats = HashMap::new();
        let mut prefabs = Vec::new();
        let mut todo = vec![top.to_path_buf()];
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = entry.path();
                let is = |kind: &str| path.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind));
                if path.is_dir() {
                    todo.push(path);
                } else if is("mat") {
                    if let Some(stem) = path.file_stem() {
                        mats.insert(stem.to_string_lossy().into_owned(), path);
                    }
                } else if is("prefab") {
                    prefabs.push(path);
                }
            }
        }
        prefabs.sort_by_key(|p| {
            let low = p.to_string_lossy().to_lowercase();
            (LESSER.iter().any(|w| low.contains(w)), low.len(), low)
        });
        let model_id = by_id.iter().find(|(_, path)| path.as_path() == model).map(|(id, _)| id.clone());
        Some(Self { by_id, mats, prefabs, model_id, root: root.to_path_buf(), model_text: None })
    }

    /// The prefab that holds this model whole, in text.
    ///
    /// Of several, the one with the most set up to sway (a package often
    /// has the bare model and the finished avatar side by side), before
    /// any cut-down one; then the first. A prefab that only lists changes
    /// to another is read with those changes made.
    fn prefab(&self) -> Option<String> {
        self.prefab_at().map(|(_, text)| text)
    }

    /// The same, knowing the model as it was read (its glTF): a prefab
    /// that is changes to the model itself can then be read too.
    fn around_model(model: &Path, glb: &[u8]) -> Option<Self> {
        let mut package = Self::around(model)?;
        if let Ok(doc) = crate::edits::GlbDoc::parse(glb) {
            let meta = std::fs::read_to_string(PathBuf::from(format!("{}.meta", model.display()))).unwrap_or_default();
            package.model_text = Some(model_as_prefab(&doc.json, &meta));
        }
        Some(package)
    }

    /// Another file of the package as a prefab's text: a prefab, or the
    /// model itself.
    fn as_prefab(&self, guid: &str) -> Option<String> {
        if self.model_id.as_deref() == Some(guid) {
            return self.model_text.clone();
        }
        self.by_id.get(guid).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("prefab"))).and_then(|p| std::fs::read_to_string(p).ok())
    }

    /// One prefab's text whole (a variant with its changes made), if it
    /// holds this model.
    fn whole(&self, path: &Path) -> Option<String> {
        let id = self.model_id.as_deref()?;
        let other = |guid: &str| self.as_prefab(guid);
        let text = std::fs::read_to_string(path).ok().filter(|t| t.starts_with("%YAML"))?;
        let text = whole_prefab(&text, &other, 0).unwrap_or(text);
        (text.contains(id) && !prefab_names(&text).is_empty()).then_some(text)
    }

    /// The full (not cut-down) prefabs that hold this model.
    fn full_prefabs(&self) -> Vec<PathBuf> {
        self.prefabs.iter().filter(|p| !LESSER.iter().any(|w| p.to_string_lossy().to_lowercase().contains(w))).filter(|p| self.whole(p).is_some()).cloned().collect()
    }

    /// The prefab that holds this model whole, and its text: the one
    /// chosen, else by the rule above.
    fn prefab_at(&self) -> Option<(PathBuf, String)> {
        let id = self.model_id.as_deref()?;
        if let Some(chosen) = std::fs::read_to_string(self.root.join(CHOSEN)).ok().map(|c| self.root.join(c.trim()))
            && let Some(text) = self.whole(&chosen)
        {
            return Some((chosen, text));
        }
        let other = |guid: &str| self.as_prefab(guid);
        let mut best: Option<(bool, usize, String, PathBuf)> = None;
        for path in &self.prefabs {
            let Ok(text) = std::fs::read_to_string(path) else { continue };
            if !text.starts_with("%YAML") {
                continue;
            }
            let text = whole_prefab(&text, &other, 0).unwrap_or(text);
            if !text.contains(id) || prefab_names(&text).is_empty() {
                continue;
            }
            let low = path.to_string_lossy().to_lowercase();
            let lesser = LESSER.iter().any(|w| low.contains(w));
            let sways = prefab_sways(&text).len();
            // (Sorted already: an earlier one wins a tie.)
            if best.as_ref().is_none_or(|(was_lesser, most, _, _)| (*was_lesser && !lesser) || (*was_lesser == lesser && sways > *most)) {
                best = Some((lesser, sways, text, path.clone()));
            }
        }
        let (_, _, text, path) = best?;
        // (Once for each model added, to follow what was read.)
        static SAID: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
        let mut said = SAID.lock().unwrap_or_else(|p| p.into_inner());
        if said.as_deref() != Some(path.as_path()) {
            let variant = std::fs::read_to_string(&path).is_ok_and(|t| t.contains("m_SourcePrefab:"));
            tracing::info!(
                "Unity package: read the prefab {}{}: {} sets of sway settings, {} collision shapes, {} prefabs in the package",
                path.strip_prefix(&self.root).unwrap_or(&path).display(),
                if variant { " (a variant: read with its changes made to the prefab it's of)" } else { "" },
                prefab_sways(&text).len(),
                prefab_shapes(&text).len(),
                self.prefabs.len()
            );
            *said = Some(path.clone());
        }
        Some((path, text))
    }
}

/// The words in a file's name or folder that mark a cut-down version of a
/// character (for phones, or shown while the real one loads).
pub const LESSER: [&str; 5] = ["quest", "android", "fallback", "mobile", "lod"];

/// Gives a model taken from a Unity package the sway it was set up with
/// there (Dynamic Bone, or VRChat's PhysBones), as VRM's springs: which
/// bones, and how they move. Returns how many springs were made (none:
/// the bones' names decide, as for any other character).
pub fn sway_bones(glb: &mut Vec<u8>, model: &Path) -> usize {
    let Some(prefab) = Package::around_model(model, glb).and_then(|p| p.prefab()) else { return 0 };
    let sways = prefab_sways(&prefab);
    if sways.is_empty() {
        return 0;
    }
    let Ok(mut doc) = crate::edits::GlbDoc::parse(glb) else { return 0 };
    let nodes = doc.json["nodes"].as_array().cloned().unwrap_or_default();
    // (A mesh is often named as the bone its hair hangs from: the bone is
    // the one meant.)
    let joints: std::collections::HashSet<usize> =
        doc.json["skins"].as_array().into_iter().flatten().flat_map(|s| s["joints"].as_array().into_iter().flatten()).filter_map(|j| j.as_u64().map(|j| j as usize)).collect();
    let named = |name: &str| {
        let all = || nodes.iter().enumerate().filter(|(_, n)| n["name"].as_str() == Some(name));
        all().find(|(i, _)| joints.contains(i)).or_else(|| all().next()).map(|(i, _)| i)
    };
    let mut swaying = std::collections::HashSet::new();
    let mut feels = HashMap::new();
    // The shapes each bone is kept out of (their ids in the prefab).
    let mut hits: HashMap<usize, Vec<String>> = HashMap::new();
    for (bones, feel, shapes) in sways {
        // (Only the model's own bones: a group the prefab made isn't in it.)
        for bone in bones.iter().filter_map(|n| named(n)).filter(|b| joints.contains(b)) {
            if swaying.insert(bone) {
                feels.insert(bone, feel);
                hits.insert(bone, shapes.clone());
            }
        }
    }
    // Posed as the prefab has them: what sways hangs from where the prefab
    // put it, not from where the model's file drew it.
    let turns = prefab_turns(&prefab);
    for &bone in &swaying {
        let Some(turn) = nodes[bone]["name"].as_str().and_then(|n| turns.get(n)) else { continue };
        let length = turn.iter().map(|v| v * v).sum::<f32>().sqrt();
        if (length - 1.0).abs() < 0.01 {
            doc.json["nodes"][bone]["rotation"] = serde_json::json!(turn.map(|v| v / length));
        }
    }
    let made = crate::convert::sway::add_springs_with(&mut doc.json, &swaying, &feels);
    if made > 0 {
        // The shapes, each on the nearest bone above it that the model has
        // (a prefab often hangs them on objects of its own), as VRM's
        // colliders; and each spring kept out of its bones' ones.
        let places = prefab_places(&prefab);
        let mut colliders: Vec<serde_json::Value> = Vec::new();
        let mut number: HashMap<String, usize> = HashMap::new();
        for (id, shape) in prefab_shapes(&prefab) {
            let (mut at, mut end, mut radius, mut on) = (shape.at, shape.end, shape.radius, shape.on.as_str());
            let mut bone = None;
            for _ in 0..32 {
                let Some((above, name, position, turn, size)) = places.get(on) else { break };
                if let Some(found) = named(name).filter(|b| joints.contains(b)) {
                    bone = Some(found);
                    break;
                }
                at = *position + *turn * (*size * at);
                end = end.map(|e| *position + *turn * (*size * e));
                radius *= size.abs().max_element();
                let Some(above) = above else { break };
                on = above;
            }
            let Some(bone) = bone else { continue };
            // (Unity's sides are mirrored.)
            let flipped = |v: Vec3| [-v.x, v.y, v.z];
            let shape = match end {
                Some(end) => serde_json::json!({ "capsule": { "offset": flipped(at), "tail": flipped(end), "radius": radius } }),
                None => serde_json::json!({ "sphere": { "offset": flipped(at), "radius": radius } }),
            };
            number.insert(id, colliders.len());
            colliders.push(serde_json::json!({ "node": bone, "shape": shape }));
        }
        if !colliders.is_empty() {
            let ext = &mut doc.json["extensions"]["VRMC_springBone"];
            ext["colliderGroups"] = colliders.iter().enumerate().map(|(i, _)| serde_json::json!({ "colliders": [i] })).collect();
            ext["colliders"] = colliders.into();
            for spring in ext["springs"].as_array_mut().into_iter().flatten() {
                let first = spring["joints"][0]["node"].as_u64().map(|n| n as usize);
                let groups: Vec<usize> = first.and_then(|b| hits.get(&b)).into_iter().flatten().filter_map(|id| number.get(id).copied()).collect();
                if !groups.is_empty() {
                    spring["colliderGroups"] = groups.into();
                }
            }
        }
        *glb = doc.to_bytes();
    }
    made
}

/// The versions of a model its package has to choose between: its full
/// prefabs, when there's more than one (name to show, the prefab's file).
pub fn prefab_choices(model: &Path) -> Vec<(String, PathBuf)> {
    let Some(package) = Package::around(model) else { return Vec::new() };
    let full = package.full_prefabs();
    if full.len() < 2 {
        return Vec::new();
    }
    full.into_iter().map(|p| (p.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()), p)).collect()
}

/// Says which of a model's prefabs is meant, for everything read from
/// its package after (`None`: by the usual rule again).
pub fn choose_prefab(model: &Path, prefab: Option<&Path>) {
    let Some(package) = Package::around(model) else { return };
    let marker = package.root.join(CHOSEN);
    match prefab.and_then(|p| p.strip_prefix(&package.root).ok()) {
        Some(inside) => {
            let _ = std::fs::write(marker, inside.to_string_lossy().as_bytes());
        }
        None => {
            let _ = std::fs::remove_file(marker);
        }
    }
}

/// The name of the prefab chosen for a model, if one was.
pub fn chosen_name(model: &Path) -> Option<String> {
    let package = Package::around(model)?;
    let chosen = std::fs::read_to_string(package.root.join(CHOSEN)).ok()?;
    Path::new(chosen.trim()).file_stem().map(|s| s.to_string_lossy().into_owned())
}

/// A scalar as Unity writes text: bare, or in quotes with its escapes
/// (`"\u5E3D\u5B50"`, `\n`).
fn unquoted(text: &str) -> String {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n') => out.push(' '),
                Some('u') => {
                    let code: String = chars.by_ref().take(4).collect();
                    out.push(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32).unwrap_or('?'));
                }
                Some(other) => out.push(other),
                None => {}
            }
        }
        return out;
    }
    text.trim_matches('\'').to_owned()
}

/// What an animation clip holds things at: for each thing it sets to one
/// value throughout, (the kind of thing as Unity numbers it, the object's
/// path, what of it, the value). A switch's clips are like that: a shape
/// at 100, an object off.
fn clip_holds(clip: &str) -> Vec<(String, String, String, f32)> {
    let mut out = Vec::new();
    let mut values: Vec<f32> = Vec::new();
    let mut attribute: Option<String> = None;
    let mut path: Option<String> = None;
    // (Only the first list of curves: the same again, for the editor,
    // comes after.)
    for line in clip.lines().skip_while(|l| l.trim() != "m_FloatCurves:").skip(1).take_while(|l| l.starts_with("  - ") || l.starts_with("    ")) {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("value:") {
            values.extend(v.trim().parse::<f32>().ok());
        } else if let Some(a) = line.strip_prefix("attribute:") {
            attribute = Some(unquoted(a));
        } else if let Some(p) = line.strip_prefix("path:") {
            path = Some(unquoted(p));
        } else if let Some(class) = line.strip_prefix("classID:") {
            if let (Some(attribute), Some(path), Some(first)) = (attribute.take(), path.take(), values.first().copied())
                && values.iter().all(|v| (v - first).abs() < 1e-4)
            {
                out.push((class.trim().to_owned(), path, attribute, first));
            }
            values.clear();
        }
    }
    out
}

/// The materials an animation clip puts on things: (the object's path,
/// which of its materials, the material's id in the package).
fn clip_swaps(clip: &str) -> Vec<(String, usize, String)> {
    let mut out = Vec::new();
    let mut material: Option<String> = None;
    let mut slot: Option<usize> = None;
    let mut path: Option<String> = None;
    for line in clip.lines().skip_while(|l| l.trim() != "m_PPtrCurves:").skip(1).take_while(|l| l.starts_with("  - ") || l.starts_with("    ")) {
        let line = line.trim();
        if let Some(v) = line.trim_start_matches("- ").strip_prefix("value:").filter(|_| material.is_none()) {
            material = v.split("guid:").nth(1).map(|g| g.trim().chars().take_while(char::is_ascii_hexdigit).collect());
        } else if let Some(a) = line.strip_prefix("attribute:") {
            slot = unquoted(a).strip_prefix("m_Materials.Array.data[").and_then(|n| n.trim_end_matches(']').parse().ok());
        } else if let Some(p) = line.strip_prefix("path:") {
            path = Some(unquoted(p));
        } else if line.starts_with("classID:") {
            if let (Some(material), Some(slot), Some(path)) = (material.take(), slot.take(), path.take()) {
                out.push((path, slot, material));
            }
            (material, slot, path) = (None, None, None);
        }
    }
    out
}

/// When an animator goes to each of its clips: for every way into a
/// state that plays a clip, each thing it waits for: (the setting's name,
/// how it's compared as Unity numbers it, with what, the clip's id, how
/// many things that way waits for).
fn controller_ways(controller: &str) -> Vec<(String, u32, f32, String, usize)> {
    let parts: HashMap<&str, (&str, &str)> = prefab_parts(controller).map(|(class, id, body)| (id, (class, body))).collect();
    let mut out = Vec::new();
    for (class, body) in parts.values() {
        if *class != "1101" {
            continue;
        }
        let Some((_, state)) = field(body, "m_DstState").and_then(pointed).and_then(|id| parts.get(id)) else { continue };
        let Some(clip) = field(state, "m_Motion").filter(|m| m.contains("guid:")).and_then(|m| m.split("guid:").nth(1)).map(|g| g.trim().chars().take_while(char::is_ascii_hexdigit).collect::<String>()) else { continue };
        let mut waits = Vec::new();
        let mut lines = body.lines().map(str::trim).peekable();
        while let Some(line) = lines.next() {
            let Some(mode) = line.trim_start_matches("- ").strip_prefix("m_ConditionMode:").and_then(|m| m.trim().parse::<u32>().ok()) else { continue };
            let name = lines.next().and_then(|l| l.strip_prefix("m_ConditionEvent:")).map(unquoted).unwrap_or_default();
            let with = lines.next().and_then(|l| l.strip_prefix("m_EventTreshold:")).and_then(|t| t.trim().parse::<f32>().ok()).unwrap_or(0.0);
            waits.push((name, mode, with));
        }
        let count = waits.len();
        out.extend(waits.into_iter().map(|(name, mode, with)| (name, mode, with, clip.clone(), count)));
    }
    out
}

/// The switches of a VRChat avatar's menu, with its menus inside: (the
/// menus it's under, its name, the setting it turns, the value it sets).
fn menu_switches(menu: &str, text_of: &dyn Fn(&str) -> Option<String>, under: &[String], deep: usize, out: &mut Vec<(Vec<String>, String, String, f32)>) {
    let mut lines = menu.lines().skip_while(|l| l.trim() != "controls:").skip(1).peekable();
    while let Some(line) = lines.next() {
        let Some(name) = line.strip_prefix("  - name:") else { continue };
        // (A long name runs on over the next lines.)
        let mut name = name.trim().to_owned();
        while lines.peek().is_some_and(|l| !l.trim_start().starts_with("icon:") && !l.starts_with("  - name:")) {
            name.push(' ');
            name.push_str(lines.next().unwrap_or("").trim());
        }
        let name = unquoted(&name);
        let (mut kind, mut setting, mut value, mut inside) = (0, String::new(), 1.0, None);
        while let Some(next) = lines.peek().filter(|l| !l.starts_with("  - name:")) {
            let next = next.trim();
            if let Some(k) = next.strip_prefix("type:") {
                kind = k.trim().parse().unwrap_or(0);
            } else if let Some(v) = next.strip_prefix("value:") {
                value = v.trim().parse().unwrap_or(1.0);
            } else if let Some(n) = next.strip_prefix("name:").filter(|_| setting.is_empty() && inside.is_none()) {
                setting = unquoted(n);
            } else if let Some(m) = next.strip_prefix("subMenu:") {
                inside = Some(m.split("guid:").nth(1).map(|g| g.trim().chars().take_while(char::is_ascii_hexdigit).collect::<String>()));
            }
            lines.next();
        }
        match kind {
            // A menu inside.
            103 if deep < 6 => {
                if let Some(text) = inside.flatten().and_then(|guid| text_of(&guid)) {
                    let mut under = under.to_vec();
                    under.push(name);
                    menu_switches(&text, text_of, &under, deep + 1, out);
                }
            }
            // A button or a switch.
            101 | 102 if !setting.is_empty() => out.push((under.to_vec(), name, setting, value)),
            _ => {}
        }
    }
}

/// Keeps with a model taken from a Unity package what its prefab says of
/// how it's shown, for Snapera to offer in the app (the file's
/// `extras.snapera`, read by `parts`): the parts that are switched off as
/// it comes, the shapes that are set as it comes, the switches of its
/// VRChat menu that show and hide parts or set shapes, and its eyes.
/// Returns (parts off, switches).
pub fn extras(glb: &mut Vec<u8>, model: &Path) -> (usize, usize) {
    let Some(package) = Package::around_model(model, glb) else { return (0, 0) };
    let Some((at, prefab)) = package.prefab_at() else { return (0, 0) };
    let Ok(mut doc) = crate::edits::GlbDoc::parse(glb) else { return (0, 0) };
    let places = prefab_places(&prefab);
    let names = prefab_names(&prefab);
    let mesh_nodes: HashMap<String, usize> = doc.json["nodes"].as_array().into_iter().flatten().filter_map(|n| Some((n["name"].as_str()?.to_owned(), n["mesh"].as_u64()? as usize))).collect();
    // Which objects are off: themselves, or under one that is.
    let mut off_objects: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut place_of: HashMap<&str, &str> = HashMap::new();
    for (class, id, body) in prefab_parts(&prefab) {
        match class {
            "1" if amount(body, "m_IsActive") == Some(0.0) => {
                off_objects.insert(id);
            }
            "4" => {
                if let Some(object) = field(body, "m_GameObject").and_then(pointed) {
                    place_of.insert(id, object);
                }
            }
            _ => {}
        }
    }
    let is_off = |place: &str| {
        let mut at = Some(place);
        for _ in 0..64 {
            let Some(place) = at else { break };
            if place_of.get(place).is_some_and(|o| off_objects.contains(o)) {
                return true;
            }
            at = places.get(place).and_then(|p| p.0);
        }
        false
    };
    let object_place: HashMap<&str, &str> = place_of.iter().map(|(place, object)| (*object, *place)).collect();
    let mut hidden: Vec<String> = Vec::new();
    for (class, _, body) in prefab_parts(&prefab) {
        if class != "137" && class != "23" {
            continue;
        }
        let Some(object) = field(body, "m_GameObject").and_then(pointed) else { continue };
        let Some(name) = names.get(object).copied().filter(|n| mesh_nodes.contains_key(*n)) else { continue };
        if amount(body, "m_Enabled") == Some(0.0) || object_place.get(object).is_some_and(|p| is_off(p)) {
            hidden.push(name.to_owned());
        }
        // The shapes it comes with set (in hundredths).
        let weights: Vec<f32> = body.lines().skip_while(|l| l.trim() != "m_BlendShapeWeights:").skip(1).take_while(|l| l.trim_start().starts_with("- ")).filter_map(|l| l.trim_start()[2..].trim().parse::<f32>().ok()).collect();
        let mesh = &mut doc.json["meshes"][mesh_nodes[name]];
        let count = mesh["primitives"][0]["targets"].as_array().map_or(0, Vec::len);
        if count > 0 && weights.iter().any(|w| w.abs() > 0.01) {
            mesh["weights"] = (0..count).map(|i| weights.get(i).map_or(0.0, |w| (w / 100.0).clamp(0.0, 1.0))).collect::<Vec<f32>>().into();
        }
    }
    hidden.sort();
    hidden.dedup();
    // The menu's switches: for each, the clips its setting leads to when
    // it's on and when it's off, and what those hold.
    let text_of = |guid: &str| package.by_id.get(guid).and_then(|p| std::fs::read_to_string(p).ok());
    let guid_after = |name: &str| prefab.lines().find_map(|l| l.trim().trim_start_matches("- ").strip_prefix(name)).and_then(|l| l.split("guid:").nth(1)).map(|g| g.trim().chars().take_while(char::is_ascii_hexdigit).collect::<String>());
    let mut switches = Vec::new();
    if let Some(menu) = guid_after("expressionsMenu:").and_then(|g| text_of(&g)) {
        menu_switches(&menu, &text_of, &[], 0, &mut switches);
    }
    let ways: Vec<(String, u32, f32, String, usize)> = prefab
        .lines()
        .filter_map(|l| l.trim().strip_prefix("animatorController:"))
        .filter_map(|l| l.split("guid:").nth(1))
        .map(|g| g.trim().chars().take_while(char::is_ascii_hexdigit).collect::<String>())
        .collect::<std::collections::BTreeSet<String>>()
        .into_iter()
        .filter_map(|g| text_of(&g))
        .flat_map(|c| controller_ways(&c))
        .collect();
    // (What a setting starts at.)
    let starts: HashMap<String, f32> = guid_after("expressionParameters:")
        .and_then(|g| text_of(&g))
        .map(|text| {
            let mut out = HashMap::new();
            let mut name = None;
            for line in text.lines().map(str::trim) {
                if let Some(n) = line.strip_prefix("- name:") {
                    name = Some(unquoted(n));
                } else if let (Some(v), Some(n)) = (line.strip_prefix("defaultValue:"), name.as_ref()) {
                    out.insert(n.clone(), v.trim().parse().unwrap_or(0.0));
                }
            }
            out
        })
        .unwrap_or_default();
    // What a clip holds, as Snapera keeps it: shapes by (mesh's name, its
    // place in the mesh's list, how far), parts by (mesh's name, shown).
    let shape_at = |mesh: &str, shape: &str| -> Option<usize> {
        let names = doc.json["meshes"][*mesh_nodes.get(mesh)?]["extras"]["targetNames"].as_array()?;
        names.iter().position(|n| n.as_str() == Some(shape))
    };
    // (The meshes at or under an object, by its path from the avatar.)
    let meshes_under = |path: &str| -> Vec<String> {
        let last = path.rsplit('/').next().unwrap_or(path);
        let Some(start) = places.iter().find(|(_, p)| p.1 == last).map(|(id, _)| *id) else { return Vec::new() };
        let mut found = Vec::new();
        let mut todo = vec![start];
        while let Some(place) = todo.pop() {
            if let Some(name) = places.get(place).map(|p| p.1).filter(|n| mesh_nodes.contains_key(*n)) {
                found.push(name.to_owned());
            }
            todo.extend(places.iter().filter(|(_, p)| p.0 == Some(place)).map(|(id, _)| *id));
            if found.len() > 256 {
                break;
            }
        }
        found
    };
    // (Which material file each piece of each mesh has, as the prefab
    // has them.)
    let slot_files: HashMap<String, Vec<Option<PathBuf>>> = prefab_materials(&prefab).into_iter().map(|(mesh, ids)| (mesh, ids.iter().map(|id| package.by_id.get(id).cloned()).collect())).collect();
    // A material a switch wants on a piece of a mesh: the mesh, which
    // piece, the material's file, and the settings of it that the switch
    // changes (by name: the value).
    type Wanted = (String, usize, PathBuf, Vec<(String, f32)>);
    let held = |clips: &[&String]| -> (Vec<(String, usize, f32)>, Vec<(String, bool)>, Vec<Wanted>) {
        let (mut shapes, mut parts) = (Vec::new(), Vec::new());
        let mut materials: Vec<Wanted> = Vec::new();
        for clip in clips {
            let Some(text) = text_of(clip) else { continue };
            for (path, slot, id) in clip_swaps(&text) {
                let mesh = path.rsplit('/').next().unwrap_or(&path);
                let Some(file) = package.by_id.get(&id).filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("mat"))) else { continue };
                // (Not the one it has anyway.)
                let has = slot_files.get(mesh).and_then(|s| s.get(slot)).and_then(Option::as_ref);
                if mesh_nodes.contains_key(mesh) && has != Some(file) && !materials.iter().any(|(m, s, ..)| m == mesh && *s == slot) {
                    materials.push((mesh.to_owned(), slot, file.clone(), Vec::new()));
                }
            }
            for (class, path, what, value) in clip_holds(&text) {
                let mesh = path.rsplit('/').next().unwrap_or(&path);
                if let Some(shape) = what.strip_prefix("blendShape.") {
                    if let Some(index) = shape_at(mesh, shape)
                        && !shapes.iter().any(|(m, i, _): &(String, usize, f32)| m == mesh && *i == index)
                    {
                        shapes.push((mesh.to_owned(), index, (value / 100.0).clamp(0.0, 1.0)));
                    }
                } else if what == "m_IsActive" && class == "1" {
                    for mesh in meshes_under(&path) {
                        if !parts.iter().any(|(m, _): &(String, bool)| *m == mesh) {
                            parts.push((mesh, value > 0.5));
                        }
                    }
                } else if let Some(setting) = what.strip_prefix("material.") {
                    // A setting of the mesh's materials (its glow on): on
                    // each of them that has it, unless it's so already.
                    for (slot, file) in slot_files.get(mesh).into_iter().flatten().enumerate() {
                        let Some(file) = file else { continue };
                        let Ok(now) = std::fs::read(file) else { continue };
                        let Some(is) = Props(&now).number(setting) else { continue };
                        match materials.iter_mut().find(|(m, s, ..)| m == mesh && *s == slot) {
                            Some((.., changes)) => changes.push((setting.to_owned(), value)),
                            None if (is - value).abs() > 1e-4 => materials.push((mesh.to_owned(), slot, file.clone(), vec![(setting.to_owned(), value)])),
                            None => {}
                        }
                    }
                }
            }
        }
        (shapes, parts, materials)
    };
    // (First what each switch wants; its materials are made after, when
    // the model can be written to.)
    let mut found = Vec::new();
    for (under, name, setting, value) in switches {
        // On: true, or equal to its value, or past it. Off: the others.
        let is_on = |mode: u32, with: f32| mode == 1 || (mode == 6 && (with - value).abs() < 1e-4) || (mode == 3 && with < value);
        let is_off = |mode: u32, with: f32| mode == 2 || (mode == 7 && (with - value).abs() < 1e-4) || (mode == 6 && with == 0.0 && value != 0.0) || (mode == 4 && with <= value);
        // (The ways that wait for the least else: one that also waits for
        // another switch is that switch's too.)
        let pick = |on: bool| -> Vec<&String> {
            let mine: Vec<&(String, u32, f32, String, usize)> = ways.iter().filter(|w| w.0 == setting && if on { is_on(w.1, w.2) } else { is_off(w.1, w.2) }).collect();
            let least = mine.iter().map(|w| w.4).min().unwrap_or(0);
            let mut clips: Vec<&String> = mine.iter().filter(|w| w.4 == least).map(|w| &w.3).collect();
            clips.sort();
            clips.dedup();
            clips
        };
        let (on_shapes, on_parts, on_materials) = held(&pick(true));
        let (off_shapes, off_parts, off_materials) = held(&pick(false));
        // Only a switch that changes something Snapera can show.
        let changes = on_shapes.iter().any(|(m, i, v)| off_shapes.iter().find(|(om, oi, _)| om == m && oi == i).map_or(*v > 0.01, |(_, _, ov)| (ov - v).abs() > 0.01))
            || on_parts.iter().any(|(m, shown)| off_parts.iter().find(|(om, _)| om == m).is_none_or(|(_, other)| other != shown))
            || on_materials.iter().any(|on| !off_materials.contains(on));
        if !changes {
            continue;
        }
        let starts_on = starts.get(&setting).is_some_and(|start| (start - value).abs() < 1e-4);
        found.push((under, name, starts_on, (on_shapes, on_parts, on_materials), (off_shapes, off_parts, off_materials)));
    }
    // The materials the switches want, each made once: the piece's own
    // material again, dressed from the other file (or the same file with
    // the settings changed).
    let mut made: Vec<(PathBuf, Vec<(String, f32)>, usize)> = Vec::new();
    let mut pictures = HashMap::new();
    let mut material_for = |doc: &mut crate::edits::GlbDoc, wanted: &Wanted| -> Option<(String, usize, usize)> {
        let (mesh, slot, file, changes) = wanted;
        if let Some((.., index)) = made.iter().find(|(f, c, _)| f == file && c == changes) {
            return Some((mesh.clone(), *slot, *index));
        }
        let own = doc.json["meshes"][*mesh_nodes.get(mesh)?]["primitives"][*slot]["material"].as_u64()? as usize;
        let mut data = std::fs::read(file).ok()?;
        // (In a material's text: `- _UseEmission: 0`.)
        if !changes.is_empty() {
            let mut text = String::from_utf8(data).ok()?;
            for (setting, value) in changes {
                let key = format!("- {setting}:");
                let start = text.find(&key)? + key.len();
                let end = start + text[start..].find('\n')?;
                text.replace_range(start..end, &format!(" {value}"));
            }
            data = text.into_bytes();
        }
        let mut material = doc.json["materials"][own].clone();
        material["name"] = file.file_stem().map(|s| s.to_string_lossy().into_owned()).into();
        let materials = doc.json["materials"].as_array_mut()?;
        materials.push(material);
        let index = materials.len() - 1;
        dress(doc, index, &data, &package.by_id, &mut pictures);
        made.push((file.clone(), changes.clone(), index));
        Some((mesh.clone(), *slot, index))
    };
    let mut toggles: Vec<serde_json::Value> = Vec::new();
    for (under, name, starts_on, on, off) in found {
        let on_materials: Vec<(String, usize, usize)> = on.2.iter().filter_map(|w| material_for(&mut doc, w)).collect();
        let off_materials: Vec<(String, usize, usize)> = off.2.iter().filter_map(|w| material_for(&mut doc, w)).collect();
        toggles.push(serde_json::json!({
            "name": name,
            "group": under.join(" / "),
            "starts_on": starts_on,
            "on": { "shapes": on.0, "parts": on.1, "materials": on_materials },
            "off": { "shapes": off.0, "parts": off.1, "materials": off_materials },
        }));
    }
    // Its eyes: which bones, and how far they turn each way (the turn
    // of its "looking up" and so on, in degrees).
    let mut eyes = serde_json::Value::Null;
    if prefab.contains("customEyeLookSettings:") {
        let bone = |name: &str| field(&prefab, name).and_then(pointed).and_then(|id| names.get(id)).map(|n| (*n).to_owned());
        let turn = |name: &str| -> Option<f32> {
            let line = prefab.lines().skip_while(|l| l.trim() != format!("{name}:")).skip(1).find(|l| l.trim().starts_with("left:"))?;
            let w: f32 = line.split("w:").nth(1)?.trim().trim_end_matches('}').trim().parse().ok()?;
            Some((2.0 * w.abs().min(1.0).acos()).to_degrees()).filter(|d| *d > 0.5)
        };
        let across = match (turn("eyesLookingLeft"), turn("eyesLookingRight")) {
            (Some(a), Some(b)) => Some((a + b) / 2.0),
            (a, b) => a.or(b),
        };
        eyes = serde_json::json!({ "left": bone("leftEye"), "right": bone("rightEye"), "across": across, "down": turn("eyesLookingDown"), "up": turn("eyesLookingUp") });
    }
    let made = (hidden.len(), toggles.len());
    if !doc.json["extras"].is_object() {
        doc.json["extras"] = serde_json::json!({});
    }
    doc.json["extras"]["snapera"] = serde_json::json!({
        "prefab": at.file_stem().map(|s| s.to_string_lossy().into_owned()),
        "hidden": hidden,
        "toggles": toggles,
        "eyes": eyes,
    });
    *glb = doc.to_bytes();
    made
}

/// Names the face shapes a VRChat avatar's own settings point at (its
/// mouth's sounds, its blink) the way VRChat names them, so they're found
/// whatever their maker called them. Returns how many were renamed.
pub fn face_shapes(glb: &mut Vec<u8>, model: &Path) -> usize {
    let Some(prefab) = Package::around_model(model, glb).and_then(|p| p.prefab()) else { return 0 };
    let wanted = prefab_face(&prefab);
    if wanted.is_empty() {
        return 0;
    }
    let Ok(mut doc) = crate::edits::GlbDoc::parse(glb) else { return 0 };
    let mut renamed = 0;
    for (mesh, shape, known) in wanted {
        let Some(index) = doc.json["nodes"].as_array().into_iter().flatten().find(|n| n["name"].as_str() == Some(mesh.as_str()) && n["mesh"].is_u64()).and_then(|n| n["mesh"].as_u64()) else { continue };
        let Some(names) = doc.json["meshes"][index as usize]["extras"]["targetNames"].as_array_mut() else { continue };
        let at = match shape {
            Err(place) => Some(place).filter(|p| *p < names.len()),
            // (Unity may put the mesh's name before the shape's.)
            Ok(name) => names.iter().position(|n| n.as_str().is_some_and(|n| n == name || name.rsplit('.').next() == Some(n) || n.rsplit('.').next() == Some(name.as_str()))),
        };
        let Some(at) = at else { continue };
        let now = names[at].as_str().unwrap_or("");
        if crate::convert::glb_avatar::expression_of(now) != crate::convert::glb_avatar::expression_of(known) {
            names[at] = known.into();
            renamed += 1;
        }
    }
    if renamed > 0 {
        *glb = doc.to_bytes();
    }
    renamed
}

/// Gives one of a model's materials what a Unity material's file says:
/// its color picture, and the toon shading of the shaders Snapera knows.
/// `pictures`: the pictures taken so far (by their files: the texture
/// each became, and how it's see-through). Returns whether anything was
/// set.
fn dress(doc: &mut crate::edits::GlbDoc, index: usize, data: &[u8], by_id: &HashMap<String, PathBuf>, pictures: &mut HashMap<PathBuf, (usize, Option<&'static str>)>) -> bool {
    let props = Props(data);
    let mut changed = false;
    // Its color picture, where the file names one.
    let picture_at = props
        .text()
        .and_then(|text| text.split("- _MainTex:").nth(1))
        .and_then(|after| after.lines().nth(1))
        .and_then(|line| line.split("guid:").nth(1))
        .map(|g| g.trim().chars().take_while(char::is_ascii_hexdigit).collect::<String>())
        .and_then(|id| by_id.get(id.as_str()));
    // (A picture already taken for another material is used again.)
    if let Some(&(texture, blend)) = picture_at.and_then(|p| pictures.get(p)) {
        let material = &mut doc.json["materials"][index];
        material["pbrMetallicRoughness"]["baseColorTexture"] = serde_json::json!({ "index": texture });
        material["pbrMetallicRoughness"]["baseColorFactor"] = serde_json::json!([1.0, 1.0, 1.0, 1.0]);
        if let Some(mode) = blend.filter(|_| material["alphaMode"].is_null()) {
            material["alphaMode"] = mode.into();
        }
        changed = true;
    } else if let Some((path, picture)) = picture_at.and_then(|path| Some((path, crate::convert::pmx_model::as_png(path)?))) {
        while !doc.bin.len().is_multiple_of(4) {
            doc.bin.push(0);
        }
        let at = doc.bin.len();
        doc.bin.extend_from_slice(&picture);
        let mime = if picture.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
        let json = &mut doc.json;
        for list in ["bufferViews", "images", "textures"] {
            if !json[list].is_array() {
                json[list] = serde_json::json!([]);
            }
        }
        let push = |json: &mut serde_json::Value, list: &str, value: serde_json::Value| {
            let list = json[list].as_array_mut().expect("just made");
            list.push(value);
            list.len() - 1
        };
        let view = push(json, "bufferViews", serde_json::json!({ "buffer": 0, "byteOffset": at, "byteLength": picture.len() }));
        let image = push(json, "images", serde_json::json!({ "bufferView": view, "mimeType": mime }));
        let texture = push(json, "textures", serde_json::json!({ "source": image }));
        let material = &mut json["materials"][index];
        material["pbrMetallicRoughness"]["baseColorTexture"] = serde_json::json!({ "index": texture });
        material["pbrMetallicRoughness"]["baseColorFactor"] = serde_json::json!([1.0, 1.0, 1.0, 1.0]);
        let blend = crate::convert::fbx_model::alpha_mode(&picture);
        if let Some(mode) = blend.filter(|_| material["alphaMode"].is_null()) {
            material["alphaMode"] = mode.into();
        }
        pictures.insert(path.clone(), (texture, blend));
        json["buffers"][0]["byteLength"] = doc.bin.len().into();
        changed = true;
    }
    let material = &mut doc.json["materials"][index];
    if let Some((mut toon, glow)) = arktoon(&props).or_else(|| liltoon(&props)).or_else(|| unity_chan(&props)).or_else(|| poiyomi(&props)) {
        // The shade is the picture itself, darkened.
        if let Some(picture) = material["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64() {
            toon["shadeMultiplyTexture"] = serde_json::json!({ "index": picture });
        }
        if let Some(tint) = props.color("_BaseColor").or_else(|| props.color("_Color")) {
            let [r, g, b] = linear(tint);
            let alpha = material["pbrMetallicRoughness"]["baseColorFactor"][3].as_f64().unwrap_or(1.0);
            material["pbrMetallicRoughness"]["baseColorFactor"] = serde_json::json!([r, g, b, alpha]);
        }
        if let Some(glow) = glow {
            material["emissiveFactor"] = serde_json::json!(glow);
        }
        if !material["extensions"].is_object() {
            material["extensions"] = serde_json::json!({});
        }
        material["extensions"]["VRMC_materials_mtoon"] = toon;
        let mut used = doc.json["extensionsUsed"].as_array().cloned().unwrap_or_default();
        if !used.iter().any(|u| u == "VRMC_materials_mtoon") {
            used.push("VRMC_materials_mtoon".into());
            doc.json["extensionsUsed"] = serde_json::Value::Array(used);
        }
        changed = true;
    }
    changed
}

/// Gives a model taken from a Unity package the materials it had there,
/// as far as Snapera can read them: which material each piece has (from
/// the package's prefab, or by name), its color picture, and the toon
/// shading of the shaders it knows (Arktoon, lilToon, Poiyomi Toon), as
/// VRM's own. `model`: the model's file, among the package's unpacked
/// files. Returns how many materials were set.
pub fn toon_materials(glb: &mut Vec<u8>, model: &Path) -> usize {
    let Some(package) = Package::around_model(model, glb) else { return 0 };
    if package.mats.is_empty() {
        return 0;
    }
    let (by_id, mats) = (&package.by_id, &package.mats);
    let Ok(mut doc) = crate::edits::GlbDoc::parse(glb) else { return 0 };
    let count = doc.json["materials"].as_array().map_or(0, Vec::len);
    let mut files: Vec<Option<PathBuf>> = vec![None; count];
    if let Some(prefab) = package.prefab() {
        let of_meshes = prefab_materials(&prefab);
        for node in doc.json["nodes"].as_array().into_iter().flatten() {
            let (Some(name), Some(mesh)) = (node["name"].as_str(), node["mesh"].as_u64()) else { continue };
            let Some(wanted) = of_meshes.get(name) else { continue };
            for (slot, primitive) in doc.json["meshes"][mesh as usize]["primitives"].as_array().into_iter().flatten().enumerate() {
                let (Some(material), Some(path)) = (primitive["material"].as_u64().map(|m| m as usize), wanted.get(slot).and_then(|id| by_id.get(id.as_str()))) else { continue };
                if material < count && files[material].is_none() {
                    files[material] = Some(path.clone());
                }
            }
        }
    }
    let mut pictures = HashMap::new();
    let mut set = 0;
    for index in 0..count {
        // (Otherwise: the .mat file of the material's own name.)
        let file = files[index].clone().or_else(|| doc.json["materials"][index]["name"].as_str().and_then(|n| mats.get(n)).cloned());
        let Some(data) = file.and_then(|p| std::fs::read(p).ok()) else { continue };
        let changed = dress(&mut doc, index, &data, by_id, &mut pictures);
        set += usize::from(changed);
    }
    if set > 0 {
        *glb = doc.to_bytes();
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(tar: &mut Vec<u8>, name: &str, data: &[u8]) {
        let mut head = [0u8; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        head[156] = b'0';
        tar.extend(head);
        tar.extend(data);
        tar.resize(tar.len().div_ceil(512) * 512, 0);
    }

    #[test]
    fn reads_a_materials_settings_packed_or_in_text() {
        let mut packed = Vec::new();
        for (name, values) in [("_OutlineWidthMask", vec![9.0f32]), ("_OutlineWidth", vec![0.25]), ("_Shadowborder", vec![0.6]), ("_OutlineColor", vec![1.0, 0.5, 0.0, 1.0])] {
            packed.extend((name.len() as u32).to_le_bytes());
            packed.extend(name.as_bytes());
            packed.resize(packed.len().div_ceil(4) * 4, 0);
            packed.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        }
        let props = Props(&packed);
        assert_eq!(props.number("_OutlineWidth"), Some(0.25));
        assert_eq!(props.color("_OutlineColor"), Some([1.0, 0.5, 0.0, 1.0]));
        assert_eq!(props.number("_NotThere"), None);
        let text = b"%YAML 1.1\n    m_Floats:\n    - _OutlineWidth: 0.25\n    - _Shadowborder: 0.6\n    - _UseOutline: 1\n    m_Colors:\n    - _OutlineColor: {r: 1, g: 0.5, b: 0, a: 1}\n";
        let props = Props(text);
        assert_eq!(props.number("_OutlineWidth"), Some(0.25));
        assert_eq!(props.color("_OutlineColor"), Some([1.0, 0.5, 0.0, 1.0]));
        let (toon, _) = arktoon(&props).unwrap();
        assert!((toon["shadingShiftFactor"].as_f64().unwrap() + 0.2).abs() < 1e-5);
        assert!((toon["outlineWidthFactor"].as_f64().unwrap() - 0.0025).abs() < 1e-6);
        assert!(liltoon(&props).is_none() && poiyomi(&props).is_none());
        let lil = b"%YAML 1.1\n    - _UseShadow: 1\n    - _ShadowBorder: 0.5\n    - _ShadowBlur: 0.1\n    - _ShadowStrength: 1\n    - _OutlineWidth: 0.08\n    - _ShadowColor: {r: 0.5, g: 0.5, b: 0.5, a: 1}\n    - _OutlineColor: {r: 0, g: 0, b: 0, a: 1}\n";
        let (toon, _) = liltoon(&Props(lil)).unwrap();
        assert!(toon["shadingShiftFactor"].as_f64().unwrap().abs() < 1e-5);
        assert!((toon["outlineWidthFactor"].as_f64().unwrap() - 0.0008).abs() < 1e-6);
        assert!(arktoon(&Props(lil)).is_none());
        let poi = b"%YAML 1.1\n    - _LightingMode: 1\n    - _ShadowStrength: 0.5\n    - _EnableOutlines: 1\n    - _LineWidth: 2\n";
        let (toon, _) = poiyomi(&Props(poi)).unwrap();
        assert!((toon["outlineWidthFactor"].as_f64().unwrap() - 0.002).abs() < 1e-6);
    }

    #[test]
    fn reads_unity_chan_toon_and_a_liltoon_outline_turned_off() {
        let uts = b"%YAML 1.1\n    - _BaseColor_Step: 0.5\n    - _BaseShade_Feather: 0.25\n    - _Outline_Width: 2\n    - _1st_ShadeColor: {r: 1, g: 0, b: 0, a: 1}\n    - _Outline_Color: {r: 0, g: 0, b: 0, a: 1}\n";
        let (toon, _) = unity_chan(&Props(uts)).expect("unity-chan");
        assert_eq!(toon["shadingShiftFactor"].as_f64(), Some(0.0));
        assert_eq!(toon["shadingToonyFactor"].as_f64(), Some(0.75));
        assert!((toon["outlineWidthFactor"].as_f64().unwrap() - 0.002).abs() < 1e-6);
        let lil = b"%YAML 1.1\n    - _OutlineWidth: 0.08\n    - _ShadowBorder: 0.1\n    - _UseOutline: 0\n    - _UseShadow: 0\n    - _OutlineColor: {r: 0, g: 0, b: 0, a: 1}\n";
        let (toon, _) = liltoon(&Props(lil)).expect("liltoon");
        assert!(toon["outlineWidthFactor"].is_null());
    }

    #[test]
    fn reads_sway_settings_from_a_prefab() {
        let prefab = "%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: Armature\n--- !u!4 &2\nTransform:\n  m_GameObject: {fileID: 1}\n--- !u!1 &3\nGameObject:\n  m_Name: Tail\n--- !u!4 &4\nTransform:\n  m_GameObject: {fileID: 3}\n--- !u!1 &5\nGameObject:\n  m_Name: TailTip\n--- !u!4 &6\nTransform:\n  m_GameObject: {fileID: 5}\n  m_Father: {fileID: 4}\n--- !u!114 &7\nMonoBehaviour:\n  m_GameObject: {fileID: 1}\n  m_Enabled: 1\n  m_Root: {fileID: 4}\n  m_Damping: 0.3\n  m_Elasticity: 0.1\n  m_Stiffness: 0\n  m_Radius: 0.01\n  m_Gravity: {x: 0, y: -0.01, z: 0}\n  m_Exclusions:\n  - {fileID: 6}\n  m_FreezeAxis: 0\n--- !u!114 &8\nMonoBehaviour:\n  m_GameObject: {fileID: 3}\n  m_Enabled: 1\n  rootTransform: {fileID: 0}\n  ignoreTransforms: []\n  pull: 0.2\n  spring: 0.7\n  stiffness: 0\n  gravity: 0.5\n  radius: 0.03\n";
        let found = prefab_sways(prefab);
        assert_eq!(found.len(), 2);
        let (bones, feel, hits) = &found[0];
        assert!(hits.is_empty());
        assert_eq!(bones, &["Tail".to_owned()]);
        assert!((feel.stiffness - 2.0).abs() < 1e-4 && (feel.drag - 0.3).abs() < 1e-4 && (feel.gravity - 0.2).abs() < 1e-4);
        // (A PhysBone set on no bone starts at its own object.)
        assert_eq!(prefab_turns("%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: Tail\n--- !u!4 &2\nTransform:\n  m_GameObject: {fileID: 1}\n  m_LocalRotation: {x: 0.5, y: 0.5, z: -0.5, w: 0.5}\n").get("Tail"), Some(&[0.5, -0.5, 0.5, 0.5]));
        let (bones, feel, _) = &found[1];
        assert_eq!(bones, &["Tail".to_owned(), "TailTip".to_owned()]);
        assert!((feel.stiffness - 1.0).abs() < 1e-4 && (feel.drag - 0.475).abs() < 1e-4 && (feel.gravity - 0.1).abs() < 1e-4);
    }

    #[test]
    fn reads_colliders_faces_and_variants_from_prefabs() {
        // A capsule collider (PhysBone's) on an object of the prefab's own,
        // and a ball (Dynamic Bone's).
        let prefab = "%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: Head\n--- !u!4 &2\nTransform:\n  m_GameObject: {fileID: 1}\n  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}\n  m_LocalPosition: {x: 0, y: 1, z: 0}\n  m_LocalScale: {x: 1, y: 1, z: 1}\n  m_Father: {fileID: 0}\n--- !u!114 &3\nMonoBehaviour:\n  m_GameObject: {fileID: 1}\n  rootTransform: {fileID: 0}\n  shapeType: 1\n  insideBounds: 0\n  radius: 0.1\n  height: 0.6\n  position: {x: 0.5, y: 0, z: 0}\n  rotation: {x: 0, y: 0, z: 0, w: 1}\n--- !u!114 &4\nMonoBehaviour:\n  m_GameObject: {fileID: 1}\n  m_Direction: 0\n  m_Center: {x: 0, y: 0.2, z: 0}\n  m_Bound: 0\n  m_Radius: 0.3\n  m_Height: 0\n";
        let shapes = prefab_shapes(prefab);
        let capsule = &shapes["3"];
        assert!(capsule.on == "2" && (capsule.at - Vec3::new(0.5, -0.2, 0.0)).length() < 1e-5 && (capsule.end.unwrap() - Vec3::new(0.5, 0.2, 0.0)).length() < 1e-5 && capsule.radius == 0.1);
        assert_eq!(shapes["4"], Shape { on: "2".into(), at: Vec3::new(0.0, 0.2, 0.0), end: None, radius: 0.3 });
        assert_eq!(prefab_places(prefab)["2"].2, Vec3::new(0.0, 1.0, 0.0));
        // A VRChat avatar's own list of its mouth's shapes, and its blink.
        let avatar = "%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: Body\n--- !u!137 &2\nSkinnedMeshRenderer:\n  m_GameObject: {fileID: 1}\n--- !u!114 &3\nMonoBehaviour:\n  VisemeSkinnedMesh: {fileID: 2}\n  VisemeBlendShapes:\n  - s\n  - p\n  - f\n  - t\n  - d\n  - k\n  - c\n  - s2\n  - n\n  - r\n  - Kuchi_A\n  - Kuchi_E\n  - Kuchi_I\n  - Kuchi_O\n  - Kuchi_U\n  unityVersion: 2022\n    eyelidsSkinnedMesh: {fileID: 2}\n    eyelidsBlendshapes: 2e000000ffffffffffffffff\n";
        let face = prefab_face(avatar);
        assert_eq!(face[0], ("Body".to_owned(), Ok("Kuchi_A".to_owned()), "vrc.v_aa"));
        assert_eq!(face[5], ("Body".to_owned(), Err(46), "vrc.blink"));
        // A variant: the other prefab with a material and a turn changed,
        // and what it adds (on one of the other's objects) put after.
        let base = "%YAML 1.1\n--- !u!1 &10\nGameObject:\n  m_Name: Tail\n--- !u!4 &11\nTransform:\n  m_GameObject: {fileID: 10}\n  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}\n--- !u!137 &12\nSkinnedMeshRenderer:\n  m_GameObject: {fileID: 10}\n  m_Materials:\n  - {fileID: 2100000, guid: aaaa, type: 2}\n  m_StaticBatchInfo:\n";
        let variant = "%YAML 1.1\n--- !u!1001 &1\nPrefabInstance:\n  m_Modification:\n    m_Modifications:\n    - target: {fileID: 12, guid: f00d, type: 3}\n      propertyPath: m_Materials.Array.data[0]\n      value: \n      objectReference: {fileID: 2100000, guid: bbbb, type: 2}\n    - target: {fileID: 11, guid: f00d, type: 3}\n      propertyPath: m_LocalRotation.w\n      value: 0.5\n      objectReference: {fileID: 0}\n    m_RemovedComponents: []\n  m_SourcePrefab: {fileID: 100100000, guid: f00d, type: 3}\n--- !u!4 &77 stripped\nTransform:\n  m_CorrespondingSourceObject: {fileID: 11, guid: f00d, type: 3}\n  m_PrefabInstance: {fileID: 1}\n--- !u!114 &78\nMonoBehaviour:\n  m_GameObject: {fileID: 0}\n  m_Enabled: 1\n  rootTransform: {fileID: 77}\n  ignoreTransforms: []\n  pull: 0.2\n  spring: 0.7\n";
        let whole = whole_prefab(variant, &|guid| (guid == "f00d").then(|| base.to_owned()), 0).unwrap();
        assert_eq!(prefab_materials(&whole)["Tail"], vec!["bbbb".to_owned()]);
        assert_eq!(prefab_turns(&whole)["Tail"][3], 0.5);
        assert_eq!(prefab_sways(&whole)[0].0, vec!["Tail".to_owned()]);
        assert!(whole_prefab(base, &|_| None, 0).is_none());
    }

    #[test]
    fn reads_menu_switches_and_what_their_clips_hold() {
        assert_eq!(unquoted("\"\\u5E3D\\u5B50 A\\nB\""), "帽子 A B");
        assert_eq!(unquoted("Props"), "Props");
        let clip = "AnimationClip:\n  m_FloatCurves:\n  - serializedVersion: 2\n    curve:\n      serializedVersion: 2\n      m_Curve:\n      - serializedVersion: 3\n        time: 0\n        value: 100\n      - serializedVersion: 3\n        time: 1\n        value: 100\n      m_PreInfinity: 2\n    attribute: \"blendShape.\\u5E3D\"\n    path: Props\n    classID: 137\n    script: {fileID: 0}\n  - serializedVersion: 2\n    curve:\n      m_Curve:\n      - serializedVersion: 3\n        time: 0\n        value: 0\n    attribute: m_IsActive\n    path: Armature/Hat\n    classID: 1\n  m_PPtrCurves: []\n  m_EditorCurves:\n  - curve:\n";
        assert_eq!(clip_holds(clip), vec![("137".to_owned(), "Props".to_owned(), "blendShape.帽".to_owned(), 100.0), ("1".to_owned(), "Armature/Hat".to_owned(), "m_IsActive".to_owned(), 0.0)]);
        let swap = "AnimationClip:\n  m_PPtrCurves:\n  - serializedVersion: 2\n    curve:\n    - time: 0\n      value: {fileID: 2100000, guid: c71a, type: 2}\n    attribute: m_Materials.Array.data[1]\n    path: Body\n    classID: 137\n    script: {fileID: 0}\n  m_SampleRate: 60\n";
        assert_eq!(clip_swaps(swap), vec![("Body".to_owned(), 1, "c71a".to_owned())]);
        let controller = "%YAML 1.1\n--- !u!1102 &5\nAnimatorState:\n  m_Motion: {fileID: 7400000, guid: c11b, type: 2}\n--- !u!1101 &6\nAnimatorStateTransition:\n  m_Conditions:\n  - m_ConditionMode: 1\n    m_ConditionEvent: Sotai/Hat_Off\n    m_EventTreshold: 0\n  m_DstState: {fileID: 5}\n";
        assert_eq!(controller_ways(controller), vec![("Sotai/Hat_Off".to_owned(), 1, 0.0, "c11b".to_owned(), 1)]);
        let top = "MonoBehaviour:\n  controls:\n  - name: Body\n    icon: {fileID: 0}\n    type: 103\n    parameter:\n      name: \n    value: 1\n    style: 0\n    subMenu: {fileID: 11400000, guid: 5ub, type: 2}\n    subParameters: []\n    labels: []\n";
        let inner = "MonoBehaviour:\n  controls:\n  - name: \"Hat\n      off\"\n    icon: {fileID: 0}\n    type: 102\n    parameter:\n      name: Sotai/Hat_Off\n    value: 1\n    style: 0\n    subMenu: {fileID: 0}\n    subParameters:\n    - name: Other\n    labels: []\n";
        let mut found = Vec::new();
        menu_switches(top, &|guid| (guid == "5").then(|| inner.to_owned()), &[], 0, &mut found);
        assert_eq!(found, vec![(vec!["Body".to_owned()], "Hat off".to_owned(), "Sotai/Hat_Off".to_owned(), 1.0)]);
    }

    #[test]
    fn a_prefab_made_straight_from_a_model_is_read_through_the_models_ids() {
        assert_eq!(xxh64(b""), 0xEF46_DB37_51D8_E999);
        assert_eq!(xxh64(b"a"), 0xD24E_C4F1_A98C_6E5B);
        // (One avatar's meshes, as its prefab numbers them.)
        assert_eq!(xxh64(b"Type:Mesh->Body0") as i64, 2959467708922500008);
        assert_eq!(xxh64(b"Type:Mesh->HairEar0") as i64, -5185060504562972606);
        let json = serde_json::json!({ "nodes": [{ "name": "Hips", "children": [1] }, { "name": "Tail" }, { "name": "Body", "mesh": 0, "skin": 0 }], "meshes": [{ "primitives": [{}, {}] }] });
        // Newer Unity: the ids worked out from the names.
        let base = model_as_prefab(&json, "");
        let tail = xxh64(b"Type:Transform->Tail0") as i64;
        let body = xxh64(b"Type:SkinnedMeshRenderer->Body0") as i64;
        let variant = format!("%YAML 1.1\n--- !u!1001 &1\nPrefabInstance:\n  m_Modification:\n    m_Modifications:\n    - target: {{fileID: {body}, guid: f00d, type: 3}}\n      propertyPath: m_Materials.Array.data[1]\n      value: \n      objectReference: {{fileID: 2100000, guid: bbbb, type: 2}}\n    m_RemovedComponents: []\n  m_SourcePrefab: {{fileID: 100100000, guid: f00d, type: 3}}\n--- !u!4 &77 stripped\nTransform:\n  m_CorrespondingSourceObject: {{fileID: {tail}, guid: f00d, type: 3}}\n--- !u!114 &78\nMonoBehaviour:\n  m_Enabled: 1\n  rootTransform: {{fileID: 77}}\n  ignoreTransforms: []\n  pull: 0.2\n  spring: 0.7\n");
        let whole = whole_prefab(&variant, &|guid| (guid == "f00d").then(|| base.clone()), 0).unwrap();
        assert_eq!(prefab_materials(&whole)["Body"], vec![String::new(), "bbbb".to_owned()]);
        assert_eq!(prefab_sways(&whole)[0].0, vec!["Tail".to_owned()]);
        assert_eq!(prefab_places(&whole).values().find(|p| p.1 == "Tail").and_then(|p| p.0).and_then(|above| prefab_names(&whole).get(above).copied()), Some("Hips"));
        // Older Unity: the ids listed in the model's .meta.
        let listed = model_as_prefab(&json, "  fileIDToRecycleName:\n    100000: Hips\n    100002: Tail\n    400002: Tail\n    13700000: Body\n");
        assert!(listed.contains("--- !u!4 &400002\n") && listed.contains("--- !u!137 &13700000\n") && listed.contains("--- !u!1 &100002\n"));
    }

    #[test]
    fn reads_which_material_a_mesh_has_from_a_prefab() {
        let prefab = "%YAML 1.1\n--- !u!1 &11\nGameObject:\n  m_Name: Body\n--- !u!137 &12\nSkinnedMeshRenderer:\n  m_GameObject: {fileID: 11}\n  m_Materials:\n  - {fileID: 2100000, guid: aaaa1111, type: 2}\n  - {fileID: 2100000, guid: bbbb2222, type: 2}\n  m_StaticBatchInfo:\n--- !u!1 &13\nGameObject:\n  m_Name: Hair\n";
        let found = prefab_materials(prefab);
        assert_eq!(found.get("Body"), Some(&vec!["aaaa1111".to_owned(), "bbbb2222".to_owned()]));
        assert!(!found.contains_key("Hair"));
    }

    #[test]
    fn unpacks_a_package_to_its_project_places() {
        let mut tar = Vec::new();
        entry(&mut tar, "abc/asset", b"model");
        entry(&mut tar, "abc/pathname", b"Assets/Cat/cat.fbx\n00");
        entry(&mut tar, "abc/asset.meta", b"meta");
        entry(&mut tar, "evil/asset", b"x");
        entry(&mut tar, "evil/pathname", b"../../outside.txt");
        entry(&mut tar, "dir/pathname", b"Assets/Cat");
        tar.extend([0u8; 1024]);
        let folder = std::env::temp_dir().join(format!("snapera-unity-test-{}", std::process::id()));
        let package = folder.join("cat.unitypackage");
        std::fs::create_dir_all(&folder).unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &tar).unwrap();
        std::fs::write(&package, gz.finish().unwrap()).unwrap();
        let into = folder.join("out");
        let mut left = 1 << 20;
        unpack_into(&package, &into, &mut left).unwrap();
        assert_eq!(std::fs::read(into.join("Assets/Cat/cat.fbx")).unwrap(), b"model");
        assert!(!folder.join("outside.txt").exists() && !folder.parent().unwrap().join("outside.txt").exists());
        assert!(left < 1 << 20);
        let mut none = 10;
        assert!(unpack_into(&package, &into, &mut none).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With `SNAPERA_UNITY_IN` and `SNAPERA_UNITY_OUT` set: makes the model
    /// in that package into a VRM, to look at.
    #[test]
    fn makes_a_package_when_asked() {
        let (Ok(from), Ok(to)) = (std::env::var("SNAPERA_UNITY_IN"), std::env::var("SNAPERA_UNITY_OUT")) else { return };
        let (folder, model) = crate::convert::import::unpack(Path::new(&from)).unwrap();
        println!("model: {}", model.display());
        let mut glb = crate::convert::fbx_model::fbx_to_glb(&model).unwrap();
        println!("toon materials: {}", toon_materials(&mut glb, &model));
        println!("parts off and switches from the package: {:?}", extras(&mut glb, &model));
        println!("face shapes named from the package: {}", face_shapes(&mut glb, &model));
        println!("springs from the package: {}", sway_bones(&mut glb, &model));
        let (made, what) = crate::convert::glb_avatar::to_vrm_with(&glb, "test", "test", true).unwrap();
        println!("{what:?}");
        std::fs::write(to, made).unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }
}
