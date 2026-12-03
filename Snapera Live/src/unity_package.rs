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
use std::io::Read;
use std::path::{Component, Path, PathBuf};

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
            _ => {}
        }
    }
    if assets.is_empty() {
        return Err("there are no files in it".into());
    }
    for (id, bytes) in assets.into_iter().take(MOST_FILES) {
        let Some(to) = names.get(&id).and_then(|n| place(into, n)) else { continue };
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(&to, &tar[bytes]).map_err(|e| e.to_string())?;
    }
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

/// Gives a model taken from a Unity package the toon shading its
/// materials had there, where those are a shader Snapera knows how to
/// read (Arktoon). `model`: the model's file, among the package's
/// unpacked files; each material goes by the .mat file of its name.
/// Returns how many materials were set.
pub fn toon_materials(glb: &mut Vec<u8>, model: &Path) -> usize {
    // The package's files: from the model's folder up to the top of what
    // was unpacked ("Assets").
    let mut top = model.parent();
    for _ in 0..8 {
        match top {
            Some(dir) if dir.file_name().is_some_and(|n| n == "Assets") => break,
            Some(dir) => top = dir.parent().or(Some(dir)),
            None => break,
        }
    }
    let Some(top) = top.filter(|t| t.file_name().is_some_and(|n| n == "Assets")) else { return 0 };
    let mut mats: HashMap<String, PathBuf> = HashMap::new();
    let mut todo = vec![top.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mat")) {
                if let Some(stem) = path.file_stem() {
                    mats.insert(stem.to_string_lossy().into_owned(), path);
                }
            }
        }
    }
    if mats.is_empty() {
        return 0;
    }
    let Ok(mut doc) = snapera_shared::edits::GlbDoc::parse(glb) else { return 0 };
    let mut set = 0;
    for material in doc.json["materials"].as_array_mut().into_iter().flatten() {
        let Some(data) = material["name"].as_str().and_then(|n| mats.get(n)).and_then(|p| std::fs::read(p).ok()) else { continue };
        let props = Props(&data);
        let Some((mut toon, glow)) = arktoon(&props) else { continue };
        // The shade is the picture itself, darkened.
        if let Some(picture) = material["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64() {
            toon["shadeMultiplyTexture"] = serde_json::json!({ "index": picture });
        }
        if let Some(tint) = props.color("_Color") {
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
        set += 1;
    }
    if set > 0 {
        let mut used = doc.json["extensionsUsed"].as_array().cloned().unwrap_or_default();
        if !used.iter().any(|u| u == "VRMC_materials_mtoon") {
            used.push("VRMC_materials_mtoon".into());
            doc.json["extensionsUsed"] = serde_json::Value::Array(used);
        }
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
        let (folder, model) = crate::library::unpack(Path::new(&from)).unwrap();
        println!("model: {}", model.display());
        let mut glb = crate::fbx_model::fbx_to_glb(&model).unwrap();
        println!("toon materials: {}", toon_materials(&mut glb, &model));
        let (made, what) = crate::glb_avatar::to_vrm_with(&glb, "test", "test", true).unwrap();
        println!("{what:?}");
        std::fs::write(to, made).unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }
}
