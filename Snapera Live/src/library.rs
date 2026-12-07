//! The avatar and prop libraries: files in `assets/` (and `assets/avatars/`)
//! and `assets/props/`. Adding a file copies it into the right folder, so the
//! settings only ever point inside `assets`.
//!
//! File dialogs run on their own thread, so the output keeps rendering while
//! one is open.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use crate::avatar::library_dir as assets_dir;
use crate::persist::AppSettings;
use crate::settings::{PropSettings, avatar_key};
use crate::ui::panel::LibraryEntry;

pub struct LibraryPlugin;

impl Plugin for LibraryPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(scan())
            .init_resource::<Dialogs>()
            .add_systems(Startup, adopt_earlier_scenes)
            .add_systems(Update, finish_dialogs);
    }
}

#[derive(Resource, Default)]
pub struct Library {
    pub avatars: Vec<LibraryEntry>,
    /// What happened to the last avatar added (good, what), for the panel.
    pub notice: Option<(bool, String)>,
    pub props: Vec<LibraryEntry>,
    /// Each avatar's saved scenes (`assets/scenes/<avatar>/*.json`), by
    /// avatar name (`settings::avatar_key`).
    pub scenes: BTreeMap<String, Vec<LibraryEntry>>,
    /// Scenes saved before 0.13, when they weren't per avatar
    /// (`assets/scenes/*.json`). They can be imported.
    pub earlier_scenes: Vec<LibraryEntry>,
}

impl Library {
    /// The saved scenes of this avatar (file inside `assets`).
    pub fn scenes_of(&self, avatar_file: &str) -> &[LibraryEntry] {
        self.scenes.get(&avatar_key(avatar_file)).map_or(&[], Vec::as_slice)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Avatar,
    Prop,
}

/// Files picked in dialogs, waiting to be imported.
#[derive(Resource, Default, Clone)]
pub struct Dialogs {
    picked: Arc<Mutex<Vec<(Kind, PathBuf)>>>,
    open: Arc<Mutex<bool>>,
}

/// Avatars that can be added: VRM, and rigged glTF characters (made into
/// VRM on the way in, see `glb_avatar`).
const AVATAR_EXT: [&str; 2] = ["vrm", "glb"];
/// What "Add avatar" takes: also a `.gltf` with its files beside it.
const ADD_AVATAR_EXT: [&str; 7] = ["vrm", "glb", "gltf", "fbx", "pmx", "zip", "unitypackage"];
/// What "Add prop" takes: also FBX, made into a .glb on the way in.
const ADD_PROP_EXT: [&str; 5] = ["glb", "gltf", "vrm", "fbx", "zip"];
/// Avatars in the library: also those downloaded from VRoid Hub, which are
/// kept locked (see `locked`).
const LIBRARY_AVATAR_EXT: [&str; 2] = ["vrm", crate::locked::EXT];
const PROP_EXT: [&str; 3] = ["glb", "gltf", "vrm"];

fn has_ext(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Lists matching files in `dir` and up to `below` folder levels under it,
/// as paths relative to `assets` with forward slashes.
fn list(dir: &Path, prefix: &str, exts: &[&str], below: usize) -> Vec<LibraryEntry> {
    let mut out = Vec::new();
    let Ok(read) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in read.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if below > 0 {
                out.extend(list(&path, &format!("{prefix}{name}/"), exts, below - 1));
            }
        } else if has_ext(&path, exts) {
            out.push(LibraryEntry {
                file: format!("{prefix}{name}"),
                name: path
                    .file_stem()
                    .map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned()),
                size_kb: entry.metadata().map_or(0, |m| m.len() / 1024),
            });
        }
    }
    out.sort_by_key(|entry| entry.name.to_lowercase());
    out
}

pub fn scan() -> Library {
    let assets = assets_dir();
    let mut avatars = list(&assets, "", &AVATAR_EXT, 0);
    avatars.extend(list(
        &assets.join("avatars"),
        "avatars/",
        &LIBRARY_AVATAR_EXT,
        0,
    ));
    Library {
        avatars,
        // (Two levels: downloads with files beside them sit in a folder of
        // their own inside their site's, "props/Smithsonian/<name>/".)
        props: list(&assets.join("props"), "props/", &PROP_EXT, 2),
        scenes: scenes_by_avatar(&assets.join("scenes")),
        earlier_scenes: list(&assets.join("scenes"), "scenes/", &["json"], 0),
        notice: None,
    }
}

// ---------------------------------------------------------------------------
// Scenes
// ---------------------------------------------------------------------------

/// A saved scene file: the props and where they are, where the avatar
/// stands, and its pose. Scenes are kept per avatar, but attached props name
/// their body part (VRM humanoid bone), so a scene can be imported for any
/// avatar.
#[derive(serde::Serialize, serde::Deserialize)]
struct SceneFile {
    #[serde(rename = "snaperaScene")]
    version: u32,
    /// Missing in scenes saved before 0.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    avatar: Option<crate::settings::AvatarPlacement>,
    props: Vec<crate::settings::PropSettings>,
    /// Limbs hidden in the scene (0.10 on).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden_limbs: Vec<String>,
    /// The avatar's pose (0.13 on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pose: Option<crate::settings::PoseSettings>,
    /// The camera, lights and background (1.8 on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    look: Option<crate::settings::SceneLook>,
}

/// A scene read from its file.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SavedScene {
    pub props: Vec<crate::settings::PropSettings>,
    /// Where the avatar stands (none in older scenes).
    pub avatar: Option<crate::settings::AvatarPlacement>,
    pub hidden_limbs: Vec<String>,
    /// The avatar's pose (none in scenes from before 0.13).
    pub pose: Option<crate::settings::PoseSettings>,
    /// The camera, lights and background (none in scenes from before 1.8).
    pub look: Option<crate::settings::SceneLook>,
}

/// A scene's name, from its path ("scenes/Kaiju/Desk.json" is "Desk").
pub fn scene_name(file: &str) -> &str {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.strip_suffix(".json").unwrap_or(name)
}

/// Every avatar's scenes: one folder per avatar inside `scenes`.
fn scenes_by_avatar(scenes: &Path) -> BTreeMap<String, Vec<LibraryEntry>> {
    let mut out = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(scenes) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(key) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        if path.is_dir() {
            let found = list(&path, &format!("scenes/{key}/"), &["json"], 0);
            if !found.is_empty() {
                out.insert(key, found);
            }
        }
    }
    out
}

fn write_scene(path: &Path, scene: &SavedScene) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make the scenes folder: {e}"))?;
    }
    let file = SceneFile {
        version: 1,
        avatar: scene.avatar,
        props: scene.props.clone(),
        hidden_limbs: scene.hidden_limbs.clone(),
        pose: scene.pose.clone(),
        look: scene.look.clone(),
    };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("saving");
    std::fs::write(&tmp, text).map_err(|e| format!("couldn't save the scene: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("couldn't save the scene: {e}"))
}

/// Saves a scene for an avatar (file inside `assets`), over one of the same
/// name. Returns the scene's path inside `assets`.
pub fn save_scene(avatar_file: &str, name: &str, scene: &SavedScene) -> Result<String, String> {
    save_scene_in(&assets_dir(), avatar_file, name, scene)
}

fn save_scene_in(assets: &Path, avatar_file: &str, name: &str, scene: &SavedScene) -> Result<String, String> {
    let key = avatar_key(avatar_file);
    let stem = crate::edits::file_stem(name);
    write_scene(&assets.join("scenes").join(&key).join(format!("{stem}.json")), scene)?;
    Ok(format!("scenes/{key}/{stem}.json"))
}

/// Reads a saved scene (path inside `assets`).
pub fn load_scene(file: &str) -> Result<SavedScene, String> {
    load_scene_in(&assets_dir(), file)
}

fn load_scene_in(assets: &Path, file: &str) -> Result<SavedScene, String> {
    let text = std::fs::read_to_string(assets.join(file)).map_err(|e| format!("couldn't read {file}: {e}"))?;
    let scene: SceneFile =
        serde_json::from_str(&text).map_err(|e| format!("{file} isn't a Snapera scene: {e}"))?;
    Ok(SavedScene {
        props: scene.props,
        avatar: scene.avatar,
        hidden_limbs: scene.hidden_limbs,
        pose: scene.pose,
        look: scene.look,
    })
}

/// Renames a saved scene. Returns its new path inside `assets`.
pub fn rename_scene(file: &str, new_name: &str) -> Result<String, String> {
    rename_scene_in(&assets_dir(), file, new_name)
}

fn rename_scene_in(assets: &Path, file: &str, new_name: &str) -> Result<String, String> {
    if file.contains("..") || !file.starts_with("scenes/") {
        return Err("not a scene file".into());
    }
    let stem = crate::edits::file_stem(new_name);
    let folder = file.rsplit_once('/').map_or("scenes", |(f, _)| f);
    let renamed = format!("{folder}/{stem}.json");
    if renamed == file {
        return Ok(renamed);
    }
    let (from, to) = (assets.join(file), assets.join(&renamed));
    // Windows file names ignore case: "desk" to "Desk" is the same file.
    let same_file = renamed.to_lowercase() == file.to_lowercase();
    if to.exists() && !same_file {
        return Err(format!("There's already a scene called {stem}."));
    }
    std::fs::rename(&from, &to).map_err(|e| format!("couldn't rename the scene: {e}"))?;
    Ok(renamed)
}

/// Renames an avatar: its file, and the folder of its saved scenes with it.
/// Returns the file's new path inside `assets`.
pub fn rename_avatar(file: &str, new_name: &str) -> Result<String, String> {
    rename_avatar_in(&assets_dir(), file, new_name)
}

fn rename_avatar_in(assets: &Path, file: &str, new_name: &str) -> Result<String, String> {
    if file.contains("..") || !has_ext(Path::new(file), &LIBRARY_AVATAR_EXT) {
        return Err("not an avatar file".into());
    }
    let stem = crate::edits::file_stem(new_name);
    let ext = file.rsplit_once('.').map_or("vrm", |(_, e)| e);
    let renamed = match file.rsplit_once('/') {
        Some((folder, _)) => format!("{folder}/{stem}.{ext}"),
        None => format!("{stem}.{ext}"),
    };
    if renamed == file {
        return Ok(renamed);
    }
    let (from, to) = (assets.join(file), assets.join(&renamed));
    // Windows file names ignore case: "kaiju" to "Kaiju" is the same file.
    let same_file = renamed.to_lowercase() == file.to_lowercase();
    let (old_key, new_key) = (avatar_key(file), avatar_key(&renamed));
    let scenes = assets.join("scenes");
    let (old_scenes, new_scenes) = (scenes.join(&old_key), scenes.join(&new_key));
    let moves_scenes = old_key != new_key && old_scenes.is_dir();
    if (to.exists() || (moves_scenes && new_scenes.exists())) && !same_file {
        return Err(format!("There's already an avatar called {stem}."));
    }
    std::fs::rename(&from, &to).map_err(|e| format!("couldn't rename the avatar: {e}"))?;
    if moves_scenes && let Err(e) = std::fs::rename(&old_scenes, &new_scenes) {
        // Not half done: the avatar gets its old name back.
        let _ = std::fs::rename(&to, &from);
        return Err(format!("couldn't move the avatar's scenes: {e}"));
    }
    Ok(renamed)
}

/// Copies a scene (path inside `assets`) into an avatar's own scenes, with
/// or without its pose. Returns the copy's path inside `assets`.
pub fn import_scene(file: &str, avatar_file: &str, with_pose: bool) -> Result<String, String> {
    import_scene_in(&assets_dir(), file, avatar_file, with_pose)
}

fn import_scene_in(assets: &Path, file: &str, avatar_file: &str, with_pose: bool) -> Result<String, String> {
    let mut scene = load_scene_in(assets, file)?;
    if !with_pose {
        scene.pose = None;
    }
    let key = avatar_key(avatar_file);
    let dir = assets.join("scenes").join(&key);
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make the scenes folder: {e}"))?;
    // Never over a scene this avatar already has: "Desk (2)".
    let name = free_name(&dir, &format!("{}.json", scene_name(file)));
    write_scene(&dir.join(&name), &scene)?;
    Ok(format!("scenes/{key}/{name}"))
}

/// Once, when scenes become per avatar (0.13): the scenes saved before are
/// copied to the avatar in use. The originals stay where they are, and can
/// be imported for other avatars.
fn adopt_earlier_scenes(settings: Res<AppSettings>, mut library: ResMut<Library>) {
    if adopt_earlier_scenes_in(&assets_dir(), &settings.avatar.file) > 0 {
        *library = scan();
    }
}

fn adopt_earlier_scenes_in(assets: &Path, avatar_file: &str) -> usize {
    let scenes = assets.join("scenes");
    let earlier = list(&scenes, "scenes/", &["json"], 0);
    // Any avatar's folder means this was done before.
    let done = std::fs::read_dir(&scenes).is_ok_and(|d| d.flatten().any(|e| e.path().is_dir()));
    if earlier.is_empty() || done {
        return 0;
    }
    let mut copied = 0;
    for entry in &earlier {
        match import_scene_in(assets, &entry.file, avatar_file, true) {
            Ok(_) => copied += 1,
            Err(e) => warn!("Couldn't copy the scene {}: {e}", entry.file),
        }
    }
    if copied > 0 {
        info!("Scenes are kept per avatar now: copied {copied} to {}", avatar_key(avatar_file));
    }
    copied
}

impl Dialogs {
    /// Opens a native file dialog on its own thread. Ignored if one is open.
    pub fn open(&self, kind: Kind) {
        {
            let mut open = self.open.lock().unwrap_or_else(|p| p.into_inner());
            if *open {
                return;
            }
            *open = true;
        }
        let this = self.clone();
        std::thread::spawn(move || {
            let (title, name, exts): (&str, &str, &[&str]) = match kind {
                Kind::Avatar => ("Add an avatar", "VRM avatar or rigged character", &ADD_AVATAR_EXT),
                Kind::Prop => ("Add a prop", "3D model", &ADD_PROP_EXT),
            };
            let picked = rfd::FileDialog::new()
                .set_title(title)
                .add_filter(name, exts)
                .pick_file();
            if let Some(path) = picked {
                this.picked
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push((kind, path));
            }
            *this.open.lock().unwrap_or_else(|p| p.into_inner()) = false;
        });
    }
}

/// A file name in `dir` that is not taken yet, based on `name`.
pub(crate) fn free_name(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_owned();
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let ext = path
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !dir.join(candidate).exists())
        .unwrap_or_else(|| name.to_owned())
}

/// Copies a picked file into the library and returns its path inside `assets`.
/// A `.gltf` file usually needs the files next to it (buffers, textures), so
/// its whole folder is copied into a subfolder of `props`.
pub fn import(kind: Kind, source: &Path) -> std::io::Result<String> {
    let (folder, prefix) = match kind {
        Kind::Avatar => ("avatars", "avatars/"),
        Kind::Prop => ("props", "props/"),
    };
    let dir = assets_dir().join(folder);
    std::fs::create_dir_all(&dir)?;
    let file_name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| std::io::Error::other("no file name"))?;

    // FBX: made into a .glb (textures and all), which is what's kept.
    if has_ext(source, &["fbx"]) {
        let glb = crate::fbx_model::fbx_to_glb(source).map_err(std::io::Error::other)?;
        let stem = source.file_stem().map_or_else(|| "model".to_owned(), |s| s.to_string_lossy().into_owned());
        let name = free_name(&dir, &format!("{stem}.glb"));
        std::fs::write(dir.join(&name), glb)?;
        return Ok(format!("{prefix}{name}"));
    }

    if has_ext(source, &["gltf"]) {
        let stem = source
            .file_stem()
            .map_or_else(|| "model".to_owned(), |s| s.to_string_lossy().into_owned());
        let sub = free_name(&dir, &stem);
        let target = dir.join(&sub);
        std::fs::create_dir_all(&target)?;
        if let Some(src_dir) = source.parent() {
            for entry in std::fs::read_dir(src_dir)?.flatten() {
                let path = entry.path();
                if path.is_file() {
                    std::fs::copy(&path, target.join(entry.file_name()))?;
                }
            }
        }
        return Ok(format!("{prefix}{sub}/{file_name}"));
    }

    let name = free_name(&dir, &file_name);
    std::fs::copy(source, dir.join(&name))?;
    Ok(format!("{prefix}{name}"))
}

/// Default settings for a new prop from a library file.
pub fn new_prop(settings: &crate::settings::Settings, file: &str) -> PropSettings {
    let name = Path::new(file)
        .file_stem()
        .map_or_else(|| "Prop".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut prop = PropSettings {
        id: settings.next_prop_id(),
        name,
        file: file.to_owned(),
        ..PropSettings::default()
    };
    // One made in other units (a museum scan in millimeters, a toy in
    // kilometers) comes in at a size that can be seen and handled.
    if let Some(size) = model_size(&assets_dir().join(file))
        && let Some(scale) = sensible_scale(size)
    {
        info!("{file} is {size:.3} m across as made: shown at {scale:.4} of that");
        prop.scale = scale;
    }
    prop
}

/// The scale a new prop this big (its longest side, in meters as made)
/// is given, if it's too big or too small to be meant: over 4 m comes in
/// a meter long, under 2 cm comes in 20 cm long.
pub(crate) fn sensible_scale(size: f32) -> Option<f32> {
    if !size.is_finite() || size <= 0.0 {
        None
    } else if size > 4.0 {
        Some(1.0 / size)
    } else if size < 0.02 {
        Some(0.2 / size)
    } else {
        None
    }
}

/// How big a model is as made: the longest side of the box around its
/// meshes, where they sit in the file. A `.glb`, `.vrm` or `.gltf`.
pub(crate) fn model_size(path: &Path) -> Option<f32> {
    let json: serde_json::Value = if has_ext(path, &["gltf"]) {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()?
    } else {
        snapera_shared::edits::GlbDoc::parse(&std::fs::read(path).ok()?).ok()?.json
    };
    let world = crate::glb_avatar::world_matrices(&json);
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for (node, matrix) in json["nodes"].as_array()?.iter().zip(&world) {
        let Some(mesh) = node["mesh"].as_u64() else { continue };
        for primitive in json["meshes"][mesh as usize]["primitives"].as_array().into_iter().flatten() {
            let Some(accessor) = primitive["attributes"]["POSITION"].as_u64() else { continue };
            let corner = |which: &str| -> Option<Vec3> {
                let v = json["accessors"][accessor as usize][which].as_array()?;
                Some(Vec3::new(v.first()?.as_f64()? as f32, v.get(1)?.as_f64()? as f32, v.get(2)?.as_f64()? as f32))
            };
            let (Some(least), Some(most)) = (corner("min"), corner("max")) else { continue };
            for i in 0..8 {
                let at = matrix.transform_point3(Vec3::new(if i & 1 == 0 { least.x } else { most.x }, if i & 2 == 0 { least.y } else { most.y }, if i & 4 == 0 { least.z } else { most.z }));
                low = low.min(at);
                high = high.max(at);
            }
        }
    }
    (low.x <= high.x).then(|| (high - low).max_element())
}

fn finish_dialogs(
    dialogs: Res<Dialogs>,
    mut library: ResMut<Library>,
    mut settings: ResMut<AppSettings>,
) {
    // (For pictures in tests: `SNAPERA_TEST_ADD=<file>` adds that file as
    // an avatar when the app starts, as if it were picked.)
    static HOOKED: std::sync::Once = std::sync::Once::new();
    HOOKED.call_once(|| {
        if let Ok(file) = std::env::var("SNAPERA_TEST_ADD") {
            dialogs.picked.lock().unwrap_or_else(|p| p.into_inner()).push((Kind::Avatar, PathBuf::from(file)));
        }
    });
    // (Each: what it's added as, its file, the folder to take away after,
    // and the version chosen of a model with several in its package.)
    let mut picked: Vec<(Kind, PathBuf, Option<Arc<Tidy>>, Option<PathBuf>)> = {
        let mut guard = dialogs.picked.lock().unwrap_or_else(|p| p.into_inner());
        guard.drain(..).map(|(kind, path)| (kind, path, None, None)).collect()
    };
    // The characters chosen from a zip that had several.
    if let Some(chosen) = CHOSEN.lock().unwrap_or_else(|p| p.into_inner()).take()
        && let Some(choosing) = CHOOSING.lock().unwrap_or_else(|p| p.into_inner()).take()
    {
        // (The folder goes when the last of them is added, or at once
        // when none was chosen.)
        let tidy = Arc::new(Tidy(Some(choosing.folder)));
        picked.extend(chosen.into_iter().filter_map(|i| choosing.models.get(i)).map(|(model, version)| (Kind::Avatar, model.clone(), Some(tidy.clone()), version.as_ref().map(|(_, prefab)| prefab.clone()))));
    }
    if picked.is_empty() {
        return;
    }
    let mut notice = None;
    for (kind, path, tidy, version) in picked {
        if has_ext(&path, &["fbx"]) {
            crate::unity_package::choose_prefab(&path, version.as_deref());
        }
        // A zip as it was downloaded: unpacked to a folder of its own (taken
        // away again below), and the model inside is what's added.
        let mut unpacked = None;
        let path = if has_ext(&path, &["zip", "unitypackage"]) {
            match unpack_all(&path) {
                Ok((folder, models)) if kind == Kind::Avatar && choices(models.clone()).len() > 1 => {
                    // Several characters, or versions of one: the panel
                    // asks which.
                    let models = choices(models);
                    info!("Unpacked {}: {} to choose between, asking which", path.display(), models.len());
                    let from = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    let earlier = CHOOSING.lock().unwrap_or_else(|p| p.into_inner()).replace(Choosing { from, folder, models });
                    if let Some(earlier) = earlier {
                        let _ = std::fs::remove_dir_all(earlier.folder);
                    }
                    continue;
                }
                Ok((folder, mut models)) => {
                    let model = models.remove(0);
                    info!("Unpacked {}: adding {}", path.display(), model.display());
                    unpacked = Some(folder);
                    model
                }
                Err(why) => {
                    warn!("Could not add {}: {why}", path.display());
                    notice = Some((false, format!("Couldn't use that {}: {why}.", if has_ext(&path, &["unitypackage"]) { "Unity package" } else { "zip" })));
                    continue;
                }
            }
        } else {
            path
        };
        let _tidy = (Tidy(unpacked), tidy);
        if kind == Kind::Avatar && has_ext(&path, &["glb", "gltf", "fbx", "pmx"]) {
            match import_character(&path) {
                Ok((file, made)) => {
                    info!("Added {file} (made into a VRM: {made:?})");
                    let mut note = made_note(&made);
                    if has_ext(&path, &["pmx"]) {
                        note.push_str(" This is an MMD model, made into Snapera's own kind of avatar to be used here. Many MMD models come with rules against converting, changing or passing them on: read the note that came with it before you use it on stream.");
                    }
                    notice = Some((true, note));
                    settings.avatar.file = file;
                }
                Err(why) => {
                    warn!("Could not add {}: {why}", path.display());
                    notice = Some((false, format!("Couldn't use that file as an avatar: {why}.")));
                }
            }
            continue;
        }
        match import(kind, &path) {
            Ok(file) => {
                info!("Added {}", file);
                match kind {
                    Kind::Avatar => settings.avatar.file = file,
                    Kind::Prop => {
                        let prop = new_prop(&settings, &file);
                        settings.props.push(prop);
                    }
                }
            }
            Err(err) => {
                warn!("Could not add {}: {err}", path.display());
                notice = Some((false, format!("Couldn't add that file: {err}.")));
            }
        }
    }
    *library = scan();
    library.notice = notice;
}

/// A zip with several characters in it, unpacked and waiting for the
/// panel to ask which is wanted.
struct Choosing {
    /// The zip's name.
    from: String,
    folder: PathBuf,
    /// Each: the model's file, and for a model with several versions in
    /// its Unity package, the version's prefab and name.
    models: Vec<(PathBuf, Option<(String, PathBuf)>)>,
}

/// The things to choose between in an unpacked zip: its models, and for
/// a model with several versions in its Unity package, each version.
fn choices(models: Vec<PathBuf>) -> Vec<(PathBuf, Option<(String, PathBuf)>)> {
    let mut out = Vec::new();
    for model in models {
        let versions = if has_ext(&model, &["fbx"]) { crate::unity_package::prefab_choices(&model) } else { Vec::new() };
        if versions.is_empty() {
            out.push((model, None));
        } else {
            out.extend(versions.into_iter().map(|v| (model.clone(), Some(v))));
        }
    }
    out
}

static CHOOSING: Mutex<Option<Choosing>> = Mutex::new(None);
/// Which of them were chosen (none: the zip is dropped).
static CHOSEN: Mutex<Option<Vec<usize>>> = Mutex::new(None);

/// The characters to choose between, if a zip with several is waiting:
/// the zip's name, and for each a name to show and its size in bytes.
pub fn choosing() -> Option<(String, Vec<(String, u64)>)> {
    let guard = CHOOSING.lock().unwrap_or_else(|p| p.into_inner());
    let choosing = guard.as_ref()?;
    // (Two with the same name are told apart by their folders.)
    let stem = |m: &(PathBuf, Option<(String, PathBuf)>)| match m {
        (_, Some((version, _))) => version.clone(),
        (model, None) => model.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
    };
    let names = choosing
        .models
        .iter()
        .map(|m| {
            let name = stem(m);
            let twice = choosing.models.iter().filter(|o| stem(o) == name).count() > 1;
            let folder = m.0.parent().and_then(Path::file_name).map(|f| f.to_string_lossy().into_owned()).filter(|_| twice);
            (folder.map_or_else(|| name.clone(), |f| format!("{name} (in {f})")), std::fs::metadata(&m.0).map_or(0, |d| d.len()))
        })
        .collect();
    Some((choosing.from.clone(), names))
}

/// Adds these of the characters waiting to be chosen (by their places in
/// `choosing`'s list); none drops the zip.
pub fn choose(which: Vec<usize>) {
    *CHOSEN.lock().unwrap_or_else(|p| p.into_inner()) = Some(which);
}

/// Takes an unpacked zip's folder away again when the adding is done.
struct Tidy(Option<PathBuf>);

impl Drop for Tidy {
    fn drop(&mut self) {
        if let Some(folder) = self.0.take() {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The most a zip may unpack to, and the most files in it.
const ZIP_MOST_BYTES: u64 = 4 << 30;
const ZIP_MOST_FILES: usize = 5000;

/// Unpacks a downloaded zip into a new folder among the temporary files and
/// finds the model in it: a .vrm before a .glb before a .gltf before a
/// .fbx, the biggest of its kind. Sites wrap things differently (Sketchfab
/// puts the original in a zip inside the zip, avatar shops a Unity package),
/// so a zip or a Unity package inside is unpacked too. Returns the folder (to take away afterwards) and the model's file.
#[cfg(test)]
pub(crate) fn unpack(zip: &Path) -> Result<(PathBuf, PathBuf), String> {
    unpack_all(zip).map(|(folder, mut models)| (folder, models.remove(0)))
}

/// The same, with every model in it that could be the one meant, the
/// likeliest first: a zip can hold several characters, or one in several
/// versions. Models of the best kind found, the biggest first; cut-down
/// versions (for phones, fallbacks) and ones much smaller than the
/// biggest (parts, animations) only when there's nothing else.
pub(crate) fn unpack_all(zip: &Path) -> Result<(PathBuf, Vec<PathBuf>), String> {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("snapera-unzip-{}-{n}", std::process::id()));
    let stem = zip.file_stem().map_or_else(|| "model".to_owned(), |s| s.to_string_lossy().into_owned());
    let into = folder.join(stem);
    let result = (|| {
        let mut left = ZIP_MOST_BYTES;
        if has_ext(zip, &["unitypackage"]) {
            crate::unity_package::unpack_into(zip, &into, &mut left)?;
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
                let _ = crate::unity_package::unpack_into(inner, &inner.with_extension(""), &mut left);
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
                crate::unity_package::LESSER.iter().any(|w| inside.contains(w))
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

/// A rigged .glb character, made into a VRM in the avatars folder.
pub fn import_character(source: &Path) -> Result<(String, crate::glb_avatar::Made), String> {
    let gltf = has_ext(source, &["gltf"]);
    let fbx = has_ext(source, &["fbx"]);
    let bytes = if gltf {
        crate::glb_avatar::gltf_to_glb(source)?
    } else if fbx {
        let mut glb = crate::fbx_model::fbx_to_glb(source)?;
        // (From a Unity package: with its materials' toon shading.)
        let toon = crate::unity_package::toon_materials(&mut glb, source);
        if toon > 0 {
            info!("{toon} materials given the toon shading they had in Unity");
        }
        // (What its prefab says of how it's shown: parts off, its
        // menu's switches, its eyes. Before the shapes are renamed.)
        let (off, switches) = crate::unity_package::extras(&mut glb, source);
        if off + switches > 0 {
            info!("{off} parts off as it comes, {switches} switches from its menu");
        }
        // (With its face shapes named as its own settings say.)
        let named = crate::unity_package::face_shapes(&mut glb, source);
        if named > 0 {
            info!("{named} face shapes named from the package's own settings");
        }
        // (And with the sway it was set up with there.)
        let springs = crate::unity_package::sway_bones(&mut glb, source);
        if springs > 0 {
            info!("{springs} springs made from the package's own sway settings");
        }
        glb
    } else if has_ext(source, &["pmx"]) {
        crate::pmx_model::pmx_to_glb(source)?
    } else {
        std::fs::read(source).map_err(|e| e.to_string())?
    };
    // (Sketchfab's are all called "scene.gltf": the folder has the name.)
    let named = if gltf && source.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("scene")) { source.parent().unwrap_or(source) } else { source };
    let stem = named.file_stem().map_or_else(|| "Character".to_owned(), |s| s.to_string_lossy().into_owned());
    // (One of several versions in a Unity package: named for the one chosen.)
    let stem = if fbx { crate::unity_package::chosen_name(source).unwrap_or(stem) } else { stem };
    // A .glb that's really something else: say what, not just "not glTF".
    if !gltf && !fbx && bytes.starts_with(b"PK") {
        return Err("it's a zip archive: unpack it first, then add the .glb or .gltf file inside".into());
    }
    if !gltf && !fbx && bytes.first() == Some(&b'{') {
        return Err("it's a text glTF saved with the wrong ending: rename it to .gltf and keep it with the files it came with".into());
    }
    // (A file picked by hand is made into an avatar even when some of its
    // arms' bones weren't found: the note says which.)
    save_character(&bytes, &stem, "", true)
}

/// Makes a .glb character into a VRM and saves it in the avatars folder.
pub fn save_character(glb: &[u8], name: &str, author: &str, anyway: bool) -> Result<(String, crate::glb_avatar::Made), String> {
    let (vrm, made) = crate::glb_avatar::to_vrm_with(glb, name, author, anyway)?;
    let dir = assets_dir().join("avatars");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = free_name(&dir, &format!("{}.vrm", crate::edits::file_stem(name)));
    std::fs::write(dir.join(&file), vrm).map_err(|e| e.to_string())?;
    Ok((format!("avatars/{file}"), made))
}

/// What the panel says after a character was made into a VRM.
pub fn made_note(made: &crate::glb_avatar::Made) -> String {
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

/// Moves a library file (path inside `assets`) to the Recycle Bin, and the
/// credit note Browse saved beside it (`<file>.credit.txt`), if it has one.
pub fn remove(file: &str) -> Result<(), String> {
    // Only files inside the library, never anything outside it.
    if file.contains("..") || Path::new(file).is_absolute() {
        return Err("not a library file".into());
    }
    let path = assets_dir().join(file);
    trash::delete(&path).map_err(|err| err.to_string())?;
    if let Some(credit) = credit_beside(&path)
        && let Err(err) = trash::delete(&credit)
    {
        warn!("Could not remove {}: {err}", credit.display());
    }
    Ok(())
}

/// The credit note saved beside a downloaded file, if there is one.
fn credit_beside(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let credit = path.with_file_name(format!("{name}.credit.txt"));
    credit.is_file().then_some(credit)
}

/// Opens the library folder (Documents\Snapera) in the system file manager.
pub fn open_assets_folder() {
    open_folder(&assets_dir());
}

/// Opens a folder in the system file manager.
pub fn open_folder(dir: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    if let Err(err) = std::process::Command::new(program).arg(dir).spawn() {
        warn!("Could not open {}: {err}", dir.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((finish_dialogs, adopt_earlier_scenes));
    }

    #[test]
    fn finds_the_credit_note_beside_a_file() {
        let dir = std::env::temp_dir().join(format!("snapera-credit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (avatar, other) = (dir.join("Hero.vrm"), dir.join("Other.vrm"));
        std::fs::write(dir.join("Hero.vrm.credit.txt"), "By: someone").unwrap();
        assert_eq!(credit_beside(&avatar), Some(dir.join("Hero.vrm.credit.txt")));
        assert_eq!(credit_beside(&other), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn free_name_adds_a_number() {
        let dir = std::env::temp_dir().join(format!("snapera-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(dir.join("hat.glb"), b"x").expect("write");
        assert_eq!(free_name(&dir, "hat.glb"), "hat (2).glb");
        assert_eq!(free_name(&dir, "desk.glb"), "desk.glb");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_extensions_case_insensitively() {
        assert!(has_ext(Path::new("a/B.VRM"), &AVATAR_EXT));
        assert!(!has_ext(Path::new("a/b.png"), &PROP_EXT));
    }
}

#[cfg(test)]
mod scene_tests {
    use super::*;
    use crate::settings::{AvatarPlacement, PoseSettings, PropMode};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("snapera-scenes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn sample() -> SavedScene {
        SavedScene {
            props: vec![PropSettings {
                id: 7,
                name: "Mug".into(),
                file: "props/mug.glb".into(),
                mode: PropMode::Attached,
                bone: "RightHand".into(),
                ..PropSettings::default()
            }],
            avatar: Some(AvatarPlacement { position: [0.2, 0.0, -0.1], scale: 1.1, yaw: 15.0 }),
            hidden_limbs: vec!["leftArm".into()],
            pose: Some(PoseSettings { lean: 7.0, ..PoseSettings::default() }),
            look: Some(crate::settings::SceneLook { camera_yaw: 20.0, background_image: "backgrounds/room.png".into(), ..Default::default() }),
        }
    }

    #[test]
    fn a_new_prop_made_too_big_or_small_comes_in_at_a_sensible_size() {
        assert_eq!(sensible_scale(1.2), None);
        assert_eq!(sensible_scale(1000.0), Some(0.001));
        assert_eq!(sensible_scale(0.002), Some(100.0));
        // (A model's size: its mesh's box, where its node puts it.)
        let dir = std::env::temp_dir().join(format!("snapera-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("box.gltf");
        std::fs::write(&file, r#"{"nodes":[{"mesh":0,"scale":[2,2,2]}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"accessors":[{"min":[0,0,0],"max":[1,3,1]}]}"#).unwrap();
        assert_eq!(model_size(&file), Some(6.0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn scenes_are_kept_per_avatar() {
        let assets = temp("per-avatar");
        let file = save_scene_in(&assets, "avatars/Kaiju.vrm", "Desk", &sample()).unwrap();
        assert_eq!(file, "scenes/Kaiju/Desk.json");
        assert_eq!(scene_name(&file), "Desk");
        assert!(std::fs::read_to_string(assets.join(&file)).unwrap().contains("snaperaScene"));
        assert_eq!(load_scene_in(&assets, &file).unwrap(), sample());
        save_scene_in(&assets, "avatars/Potato.vrm", "Kitchen", &sample()).unwrap();
        let all = scenes_by_avatar(&assets.join("scenes"));
        assert_eq!(all.keys().collect::<Vec<_>>(), ["Kaiju", "Potato"]);
        assert_eq!(all["Kaiju"][0].name, "Desk");
        let _ = std::fs::remove_dir_all(&assets);
    }

    #[test]
    fn renames_an_avatar_with_its_scenes() {
        let assets = temp("rename-avatar");
        std::fs::create_dir_all(assets.join("avatars")).unwrap();
        std::fs::write(assets.join("avatars/Kaiju.vrm"), b"k").unwrap();
        std::fs::write(assets.join("avatars/Robot.vrm"), b"r").unwrap();
        let scene = save_scene_in(&assets, "avatars/Kaiju.vrm", "Desk", &sample()).unwrap();
        assert_eq!(scene, "scenes/Kaiju/Desk.json");
        // Not onto another avatar, and only avatar files.
        assert!(rename_avatar_in(&assets, "avatars/Kaiju.vrm", "Robot").is_err());
        assert!(rename_avatar_in(&assets, "scenes/Kaiju/Desk.json", "x").is_err());
        assert!(rename_avatar_in(&assets, "../Kaiju.vrm", "x").is_err());
        let renamed = rename_avatar_in(&assets, "avatars/Kaiju.vrm", "Big: lizard").unwrap();
        assert_eq!(renamed, "avatars/Big_ lizard.vrm");
        assert!(!assets.join("avatars/Kaiju.vrm").exists());
        assert_eq!(std::fs::read(assets.join(&renamed)).unwrap(), b"k");
        // Its scenes came along.
        assert!(!assets.join("scenes/Kaiju").exists());
        assert_eq!(load_scene_in(&assets, "scenes/Big_ lizard/Desk.json").unwrap(), sample());
        // Only the letters' case: the same file on Windows.
        let again = rename_avatar_in(&assets, &renamed, "big: lizard").unwrap();
        assert_eq!(again, "avatars/big_ lizard.vrm");
        let _ = std::fs::remove_dir_all(&assets);
    }

    #[test]
    fn renames_a_scene() {
        let assets = temp("rename");
        let file = save_scene_in(&assets, "avatars/Kaiju.vrm", "Desk", &sample()).unwrap();
        save_scene_in(&assets, "avatars/Kaiju.vrm", "Sofa", &sample()).unwrap();
        // Not over another scene.
        assert!(rename_scene_in(&assets, &file, "Sofa").is_err());
        assert!(rename_scene_in(&assets, "../settings.json", "x").is_err());
        let renamed = rename_scene_in(&assets, &file, "Office: day").unwrap();
        assert_eq!(renamed, "scenes/Kaiju/Office_ day.json");
        assert!(!assets.join(&file).exists());
        assert_eq!(load_scene_in(&assets, &renamed).unwrap(), sample());
        let _ = std::fs::remove_dir_all(&assets);
    }

    #[test]
    fn imports_a_scene_from_another_avatar() {
        let assets = temp("import");
        let from = save_scene_in(&assets, "avatars/Kaiju.vrm", "Desk", &sample()).unwrap();
        // With its pose.
        let copy = import_scene_in(&assets, &from, "avatars/Potato.vrm", true).unwrap();
        assert_eq!(copy, "scenes/Potato/Desk.json");
        assert_eq!(load_scene_in(&assets, &copy).unwrap(), sample());
        // Again, without: a second copy, never over the first.
        let copy = import_scene_in(&assets, &from, "avatars/Potato.vrm", false).unwrap();
        assert_eq!(copy, "scenes/Potato/Desk (2).json");
        let scene = load_scene_in(&assets, &copy).unwrap();
        assert_eq!(scene.pose, None);
        assert_eq!(scene.props, sample().props);
        // The original is untouched.
        assert_eq!(load_scene_in(&assets, &from).unwrap(), sample());
        let _ = std::fs::remove_dir_all(&assets);
    }

    #[test]
    fn earlier_scenes_go_to_the_avatar_in_use_once() {
        let assets = temp("adopt");
        std::fs::create_dir_all(assets.join("scenes")).unwrap();
        // A scene from before 0.8: no placement, no pose.
        std::fs::write(assets.join("scenes/Old.json"), r#"{"snaperaScene":1,"props":[]}"#).unwrap();
        assert_eq!(adopt_earlier_scenes_in(&assets, "avatar.vrm"), 1);
        let copy = load_scene_in(&assets, "scenes/avatar/Old.json").unwrap();
        assert_eq!(copy, SavedScene::default());
        // The original stays, and it isn't done twice (or for another avatar).
        assert!(assets.join("scenes/Old.json").exists());
        assert_eq!(adopt_earlier_scenes_in(&assets, "avatar.vrm"), 0);
        assert_eq!(adopt_earlier_scenes_in(&assets, "avatars/Kaiju.vrm"), 0);
        let _ = std::fs::remove_dir_all(&assets);
    }
    #[test]
    fn props_two_folders_down_are_listed() {
        let dir = std::env::temp_dir().join(format!("snapera-list-{}", std::process::id()));
        let deep = dir.join("Smithsonian").join("Shuttle");
        std::fs::create_dir_all(deep.join("more")).unwrap();
        std::fs::write(dir.join("a.glb"), b"").unwrap();
        std::fs::write(deep.join("shuttle.gltf"), b"").unwrap();
        std::fs::write(deep.join("more").join("too-deep.glb"), b"").unwrap();
        let files: Vec<String> = list(&dir, "props/", &PROP_EXT, 2).into_iter().map(|e| e.file).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(files, vec!["props/a.glb", "props/Smithsonian/Shuttle/shuttle.gltf"]);
    }

}
