//! Bringing characters in: a downloaded zip or Unity package unpacked and
//! the model in it found, a character's file made into one .glb, and what
//! to tell the person once it's a VRM. (Moved here from Snapera Live, so
//! both apps use the same.)

use std::path::{Path, PathBuf};

/// What marks a material as a decal in a character Snapera made into a VRM
/// (see `glb_avatar`): a see-through layer lying right on the skin, such
/// as painted-on eyes.
pub const DECAL_MARK: &str = "snapera_decal";

/// Whether the file has one of these endings (any case).
pub fn has_ext(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The most a zip may unpack to, and the most files in it.
const ZIP_MOST_BYTES: u64 = 4 << 30;
const ZIP_MOST_FILES: usize = 5000;

/// Unpacks a downloaded zip into a new folder among the temporary files and
/// finds the model in it: a .vrm before a .glb before a .gltf before a
/// .fbx, the biggest of its kind. Sites wrap things differently (Sketchfab
/// puts the original in a zip inside the zip, avatar shops a Unity package),
/// so a zip or a Unity package inside is unpacked too. Returns the folder (to take away afterwards) and the model's file.
pub fn unpack(zip: &Path) -> Result<(PathBuf, PathBuf), String> {
    unpack_all(zip).map(|(folder, mut models)| (folder, models.remove(0)))
}

/// The same, with every model in it that could be the one meant, the
/// likeliest first: a zip can hold several characters, or one in several
/// versions. Models of the best kind found, the biggest first; cut-down
/// versions (for phones, fallbacks) and ones much smaller than the
/// biggest (parts, animations) only when there's nothing else.
pub fn unpack_all(zip: &Path) -> Result<(PathBuf, Vec<PathBuf>), String> {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("snapera-unzip-{}-{n}", std::process::id()));
    let stem = zip.file_stem().map_or_else(|| "model".to_owned(), |s| s.to_string_lossy().into_owned());
    let into = folder.join(stem);
    let result = (|| {
        let mut left = ZIP_MOST_BYTES;
        if has_ext(zip, &["unitypackage"]) {
            crate::convert::unity_package::unpack_into(zip, &into, &mut left)?;
        } else {
            unpack_into(zip, &into, &mut left)?;
        }
        // Zips inside (one level: no zip bombs).
        for inner in files_under(&into).into_iter().filter(|f| has_ext(f, &["zip"])) {
            let beside = inner.with_extension("");
            unpack_into(&inner, &beside, &mut left)?;
        }
        // Unity packages inside, when there's no avatar ready-made beside
        // them (shops zip the package with a readme; some add the shader's
        // installer, which has no model in it and is passed over).
        let files = files_under(&into);
        if !files.iter().any(|f| has_ext(f, &["vrm"])) {
            for inner in files.iter().filter(|f| has_ext(f, &["unitypackage"])) {
                let _ = crate::convert::unity_package::unpack_into(inner, &inner.with_extension(""), &mut left);
            }
        }
        let files = files_under(&into);
        for kind in ["vrm", "glb", "gltf", "fbx", "pmx"] {
            let size = |f: &PathBuf| std::fs::metadata(f).map_or(0, |m| m.len());
            let mut found: Vec<PathBuf> = files.iter().filter(|f| has_ext(f, &[kind])).cloned().collect();
            if found.is_empty() {
                continue;
            }
            found.sort_by_key(|f| std::cmp::Reverse(size(f)));
            let lesser = |f: &PathBuf| {
                let inside = f.strip_prefix(&into).unwrap_or(f).to_string_lossy().to_lowercase();
                crate::convert::unity_package::LESSER.iter().any(|w| inside.contains(w))
            };
            if found.iter().any(|f| !lesser(f)) {
                found.retain(|f| !lesser(f));
            }
            let biggest = size(&found[0]);
            found.retain(|f| size(f) >= biggest / 4);
            found.truncate(12);
            return Ok(found);
        }
        if files.iter().any(|f| has_ext(f, &["rar", "7z"])) {
            return Err("the model inside is in a .rar or .7z archive, which Snapera can't open: unpack that one yourself and add the model file".to_owned());
        }
        Err("there's no model in it Snapera can use (.vrm, .glb, .gltf, .fbx, .pmx, or a Unity package with one of those)".to_owned())
    })();
    match result {
        Ok(models) => Ok((folder, models)),
        Err(why) => {
            let _ = std::fs::remove_dir_all(&folder);
            Err(why)
        }
    }
}

fn files_under(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![folder.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

fn unpack_into(zip: &Path, into: &Path, left: &mut u64) -> Result<(), String> {
    let file = std::fs::File::open(zip).map_err(|e| e.to_string())?;
    let size = file.metadata().map_or(0, |m| m.len());
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| {
        // (A zip has its list of files at its end: one still being
        // downloaded has none yet, or is empty.)
        if size < 22 || e.to_string().contains("EOCD") {
            "it isn't a whole zip. If it's still downloading, wait for it to finish and add it again; if not, download it again".to_owned()
        } else {
            format!("it can't be read as a zip ({e})")
        }
    })?;
    if archive.len() > ZIP_MOST_FILES {
        return Err("it has too many files in it".into());
    }
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("it can't be read as a zip ({e})"))?;
        // (Only names that stay inside the folder.)
        let Some(name) = entry.enclosed_name() else { continue };
        let to = into.join(name);
        if entry.is_dir() {
            continue;
        }
        if entry.size() > *left {
            return Err("it unpacks to more than 4 GB".into());
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&to).map_err(|e| e.to_string())?;
        // (The size a zip states can be a lie: count what's written.)
        let written = std::io::copy(&mut std::io::Read::take(&mut entry, *left + 1), &mut out).map_err(|e| e.to_string())?;
        if written > *left {
            return Err("it unpacks to more than 4 GB".into());
        }
        *left -= written;
    }
    Ok(())
}

/// A character's file (.glb, .gltf, .fbx, .pmx; or one from a Unity
/// package) made into one .glb, ready to be made into a VRM; and the name
/// it should have.
pub fn character_glb(source: &Path) -> Result<(Vec<u8>, String), String> {
    let gltf = has_ext(source, &["gltf"]);
    let fbx = has_ext(source, &["fbx"]);
    let bytes = if gltf {
        crate::convert::glb_avatar::gltf_to_glb(source)?
    } else if fbx {
        let mut glb = crate::convert::fbx_model::fbx_to_glb(source)?;
        // (From a Unity package: with its materials' toon shading.)
        let toon = crate::convert::unity_package::toon_materials(&mut glb, source);
        if toon > 0 {
            tracing::info!("{toon} materials given the toon shading they had in Unity");
        }
        // (What its prefab says of how it's shown: parts off, its
        // menu's switches, its eyes. Before the shapes are renamed.)
        let (off, switches) = crate::convert::unity_package::extras(&mut glb, source);
        if off + switches > 0 {
            tracing::info!("{off} parts off as it comes, {switches} switches from its menu");
        }
        // (With its face shapes named as its own settings say.)
        let named = crate::convert::unity_package::face_shapes(&mut glb, source);
        if named > 0 {
            tracing::info!("{named} face shapes named from the package's own settings");
        }
        // (And with the sway it was set up with there.)
        let springs = crate::convert::unity_package::sway_bones(&mut glb, source);
        if springs > 0 {
            tracing::info!("{springs} springs made from the package's own sway settings");
        }
        glb
    } else if has_ext(source, &["pmx"]) {
        crate::convert::pmx_model::pmx_to_glb(source)?
    } else {
        std::fs::read(source).map_err(|e| e.to_string())?
    };
    // (Sketchfab's are all called "scene.gltf": the folder has the name.)
    let named = if gltf && source.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("scene")) { source.parent().unwrap_or(source) } else { source };
    let stem = named.file_stem().map_or_else(|| "Character".to_owned(), |s| s.to_string_lossy().into_owned());
    // (One of several versions in a Unity package: named for the one chosen.)
    let stem = if fbx { crate::convert::unity_package::chosen_name(source).unwrap_or(stem) } else { stem };
    // A .glb that's really something else: say what, not just "not glTF".
    if !gltf && !fbx && bytes.starts_with(b"PK") {
        return Err("it's a zip archive: unpack it first, then add the .glb or .gltf file inside".into());
    }
    if !gltf && !fbx && bytes.first() == Some(&b'{') {
        return Err("it's a text glTF saved with the wrong ending: rename it to .gltf and keep it with the files it came with".into());
    }
    Ok((bytes, stem))
}

/// What the panel says after a character was made into a VRM.
pub fn made_note(made: &crate::convert::glb_avatar::Made) -> String {
    let face = if made.expressions.is_empty() {
        "no face shapes were found, so only the head and body follow you".to_owned()
    } else {
        let mut e = made.expressions.clone();
        e.sort();
        let how = if made.guessed { " (some worked out from what they move: the face-shape editor shows which, and can change them)" } else { "" };
        format!("face shapes: {}{how}", e.join(", "))
    };
    let legs = if made.no_legs { " It has no legs (fine at a desk)." } else { "" };
    let missing = if made.missing.is_empty() {
        String::new()
    } else {
        format!(" Some bones weren't found ({}): those parts won't move.", made.missing.join(", "))
    };
    let sways = match made.sways {
        0 => String::new(),
        1 => " One part of it sways as you move.".to_owned(),
        n => format!(" {n} parts of it sway as you move (hair, tails, cloth)."),
    };
    format!("Made it into a VRM avatar: {} bones, {face}.{legs}{missing}{sways}", made.bones)
}

/// Whether a VRM file's text says it's VRM 1.0 (`Some(true)`) or 0.x
/// (`Some(false)`); `None`: neither.
pub fn classify_json(json: &[u8]) -> Option<bool> {
    if contains(json, b"\"VRMC_vrm\"") {
        Some(true)
    } else if contains(json, b"\"VRM\"") {
        Some(false)
    } else {
        None
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}
