//! Where things are: the shared assets folder and each app's settings.

use std::path::{Component, Path, PathBuf};

/// One of the two apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Live,
    Create,
}

impl App {
    pub fn name(self) -> &'static str {
        match self {
            App::Live => "Snapera Live",
            App::Create => "Snapera Create",
        }
    }

    /// The program's file name. Both are built (and installed) into the same
    /// folder, so each finds the other beside itself.
    pub fn program(self) -> &'static str {
        match (self, cfg!(windows)) {
            (App::Live, true) => "snapera-live.exe",
            (App::Live, false) => "snapera-live",
            (App::Create, true) => "snapera-create.exe",
            (App::Create, false) => "snapera-create",
        }
    }

    /// For file names and the Linux settings folder.
    pub fn slug(self) -> &'static str {
        match self {
            App::Live => "live",
            App::Create => "create",
        }
    }

    pub fn other(self) -> App {
        match self {
            App::Live => App::Create,
            App::Create => App::Live,
        }
    }
}

/// The folder an app's files are relative to, as Bevy's asset reader sees
/// it: `BEVY_ASSET_ROOT` if set, the app's own folder in the source tree
/// when run with `cargo run`, otherwise the program's folder.
pub fn base_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BEVY_ASSET_ROOT") {
        return dir.into();
    }
    if let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
        return dir.into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The shared assets folder relative to [`base_dir`]: "assets" beside the
/// installed programs, "../assets" in the source tree (where both apps'
/// folders sit next to it).
pub fn assets_relative() -> &'static str {
    let base = base_dir();
    if !base.join("assets").is_dir() && base.join("../assets").is_dir() {
        "../assets"
    } else {
        "assets"
    }
}

/// The shared assets folder: avatars, props and scenes (both apps save to
/// and load from it), and the fonts, icons and models they ship with.
pub fn assets_dir() -> PathBuf {
    tidy(&base_dir().join(assets_relative()))
}

/// The folders (and loose avatar files) that are people's own: what they
/// add, download and save. Everything else in the assets folder ships with
/// the program.
pub const LIBRARY_FOLDERS: [&str; 4] = ["avatars", "props", "scenes", ".preview"];
const LIBRARY_LOOSE: [&str; 3] = ["vrm", "glb", "svrm"];

/// Where people's own avatars, props and scenes are kept, the same place
/// for everyone however Snapera was installed or started: `Documents\Snapera`
/// (`~/Documents/Snapera` elsewhere). `SNAPERA_LIBRARY_DIR` puts it
/// somewhere else (for tests).
pub fn library_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SNAPERA_LIBRARY_DIR").filter(|d| !d.is_empty()) {
        return dir.into();
    }
    dirs::document_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Documents")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Snapera")
}

/// Whether a path in the assets folder (as Bevy asks for it) is one of
/// people's own files, read from [`library_dir`].
pub fn in_library(path: &Path) -> bool {
    let mut parts = path.components();
    let Some(Component::Normal(first)) = parts.next() else { return false };
    if parts.next().is_some() {
        return LIBRARY_FOLDERS.iter().any(|f| first == *f);
    }
    // A loose avatar file, straight in the folder.
    Path::new(first)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| LIBRARY_LOOSE.iter().any(|l| e.eq_ignore_ascii_case(l)))
        || LIBRARY_FOLDERS.iter().any(|f| first == *f)
}

/// The first time: the library made from what's in the program's assets
/// folder (the starter avatar and props it ships with, or a library kept
/// there before 1.0.1). Left alone once it has anything in it. Returns how
/// many files were copied.
pub fn fill_library() -> usize {
    fill_library_from(&assets_dir(), &library_dir())
}

fn fill_library_from(assets: &Path, library: &Path) -> usize {
    let has_any = LIBRARY_FOLDERS[..3].iter().any(|f| library.join(f).is_dir());
    if has_any || assets == library {
        return 0;
    }
    let mut copied = 0;
    let mut copy = |from: &Path, to: &Path| {
        if let Err(err) = copy_tree_counting(from, to, &mut copied) {
            eprintln!("Snapera: couldn't copy {} to {}: {err}", from.display(), to.display());
        }
    };
    for folder in &LIBRARY_FOLDERS[..3] {
        let from = assets.join(folder);
        if from.is_dir() {
            copy(&from, &library.join(folder));
        }
    }
    if let Ok(entries) = std::fs::read_dir(assets) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if path.is_file() && in_library(Path::new(&name)) {
                let _ = std::fs::create_dir_all(library);
                if std::fs::copy(&path, library.join(&name)).is_ok() {
                    copied += 1;
                }
            }
        }
    }
    copied
}

fn copy_tree_counting(from: &Path, to: &Path, copied: &mut usize) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree_counting(&entry.path(), &target, copied)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
            *copied += 1;
        }
    }
    Ok(())
}

/// A path without "." and ".." parts (worked out from the text alone).
pub fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Where an app keeps its own settings: `%APPDATA%\Snapera Live` (or
/// `Snapera Create`) on Windows, `~/.config/snapera-live` elsewhere. With
/// `SNAPERA_SETTINGS_DIR` set (the development start script sets it to the
/// project's `settings` folder), a folder named after the app in there
/// instead; the first time, everything in the usual place is copied over
/// (and left where it was).
pub fn settings_dir(app: App) -> PathBuf {
    let usual = usual_settings_dir(app);
    match std::env::var_os("SNAPERA_SETTINGS_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => {
            let here = PathBuf::from(dir).join(app.name());
            bring_over(&usual, &here);
            here
        }
        None => usual,
    }
}

fn usual_settings_dir(app: App) -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|dir| PathBuf::from(dir).join(app.name()))
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config").join(format!("snapera-{}", app.slug())))
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Copies a settings folder's contents to `to`, once: only while `to` has
/// no settings file yet and `from` has one.
fn bring_over(from: &Path, to: &Path) {
    if to.join("settings.json").exists() || !from.join("settings.json").exists() {
        return;
    }
    if let Err(err) = copy_tree(from, to) {
        eprintln!("Snapera: couldn't copy the settings from {} to {}: {err}", from.display(), to.display());
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Settings both apps share (the look): `%APPDATA%\Snapera`, beside each
/// app's own settings folder. With `SNAPERA_SETTINGS_DIR` set, a folder
/// named "Snapera" in there instead (for tests).
pub fn shared_settings_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SNAPERA_SETTINGS_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir).join("Snapera");
    }
    std::env::var_os("APPDATA")
        .map(|dir| PathBuf::from(dir).join("Snapera"))
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config").join("snapera")))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The look both apps share (colors, shapes, sizes): `look.json` there.
pub fn look_file() -> PathBuf {
    shared_settings_dir().join("look.json")
}

/// The settings file Snapera used before it was split in two
/// (`%APPDATA%\Snapera\settings.json`): each app starts from a copy of it
/// the first time it runs.
pub fn old_settings_file() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|dir| PathBuf::from(dir).join("Snapera"))
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config/snapera")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("settings.json")
}

/// An app's settings file; the first time, a copy of the old one.
pub fn settings_file(app: App) -> PathBuf {
    let path = settings_dir(app).join("settings.json");
    let old = old_settings_file();
    if !path.exists() && old.exists() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::copy(&old, &path);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_takes_out_dots() {
        assert_eq!(tidy(Path::new("a/b/../c/./d")), PathBuf::from("a/c/d"));
        assert_eq!(tidy(Path::new("/w/Snapera Live/../assets")), PathBuf::from("/w/assets"));
    }

    #[test]
    fn settings_are_brought_over_once() {
        let root = std::env::temp_dir().join(format!("snapera-paths-test-{}", std::process::id()));
        let (from, to) = (root.join("usual"), root.join("here"));
        let _ = std::fs::remove_dir_all(&root);
        // Nothing to bring: nothing made.
        bring_over(&from, &to);
        assert!(!to.exists());
        std::fs::create_dir_all(from.join("inner")).unwrap();
        std::fs::write(from.join("settings.json"), "old").unwrap();
        std::fs::write(from.join("inner/kept.txt"), "x").unwrap();
        bring_over(&from, &to);
        assert_eq!(std::fs::read_to_string(to.join("settings.json")).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(to.join("inner/kept.txt")).unwrap(), "x");
        // Left where it was, and not copied again over newer settings.
        assert!(from.join("settings.json").exists());
        std::fs::write(to.join("settings.json"), "new").unwrap();
        bring_over(&from, &to);
        assert_eq!(std::fs::read_to_string(to.join("settings.json")).unwrap(), "new");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn each_app_finds_the_other() {
        assert_eq!(App::Live.other(), App::Create);
        assert!(App::Create.program().starts_with("snapera-create"));
        assert_ne!(settings_dir(App::Live), settings_dir(App::Create));
    }

    #[test]
    fn library_files_are_told_apart() {
        for own in ["avatars/Teddy.vrm", "props/Poly Pizza/Desk.glb", "scenes/Teddy/Empty.json", ".preview/1/a.glb", "avatar.vrm", "avatars"] {
            assert!(in_library(Path::new(own)), "{own}");
        }
        for shipped in ["fonts/Manrope-Medium.ttf", "icon/snapera.png", "models/face.onnx", "fsr/README.md", "shaders/x.wgsl"] {
            assert!(!in_library(Path::new(shipped)), "{shipped}");
        }
    }

    #[test]
    fn the_library_is_filled_once() {
        let root = std::env::temp_dir().join(format!("snapera-fill-{}", std::process::id()));
        let (assets, library) = (root.join("assets"), root.join("library"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(assets.join("avatars")).unwrap();
        std::fs::create_dir_all(assets.join("props/Poly Pizza")).unwrap();
        std::fs::create_dir_all(assets.join("fonts")).unwrap();
        std::fs::write(assets.join("avatars/A.vrm"), b"a").unwrap();
        std::fs::write(assets.join("props/Poly Pizza/Desk.glb"), b"d").unwrap();
        std::fs::write(assets.join("fonts/F.ttf"), b"f").unwrap();
        std::fs::write(assets.join("loose.vrm"), b"l").unwrap();
        assert_eq!(fill_library_from(&assets, &library), 3);
        assert!(library.join("avatars/A.vrm").is_file() && library.join("props/Poly Pizza/Desk.glb").is_file());
        assert!(library.join("loose.vrm").is_file() && !library.join("fonts").exists());
        // Not again, once there's something there.
        std::fs::write(assets.join("avatars/B.vrm"), b"b").unwrap();
        assert_eq!(fill_library_from(&assets, &library), 0);
        assert!(!library.join("avatars/B.vrm").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
