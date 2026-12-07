//! The Snapera plugin for the Stream Deck app: whether the app and the
//! plugin are on this PC, and installing the plugin when the user asks.
//!
//! The plugin's files are in Snapera itself (`stream-deck/` in the
//! project, built in), so nothing is downloaded: installing packs them into
//! a `.streamDeckPlugin` file in the temporary folder and opens it, the way
//! double-clicking it would, and the Stream Deck app does the rest. Its
//! buttons talk to Snapera through the local address (see `shortcuts`).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

/// The plugin's id in the Stream Deck app.
pub const UUID: &str = "com.snapera.live";
/// The oldest Stream Deck app it's made for.
pub const NEEDS: &str = "5.0";

macro_rules! plugin_file {
    ($name:literal) => {
        ($name, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../stream-deck/com.snapera.live.sdPlugin/", $name)).as_slice())
    };
}

/// The plugin's files, by their place in its folder.
const FILES: [(&str, &[u8]); 16] = [
    plugin_file!("manifest.json"),
    plugin_file!("plugin.html"),
    plugin_file!("plugin.js"),
    plugin_file!("pi.html"),
    plugin_file!("pi.js"),
    plugin_file!("snapera.js"),
    plugin_file!("imgs/plugin.png"),
    plugin_file!("imgs/plugin@2x.png"),
    plugin_file!("imgs/category.png"),
    plugin_file!("imgs/category@2x.png"),
    plugin_file!("imgs/action.png"),
    plugin_file!("imgs/action@2x.png"),
    plugin_file!("imgs/key.png"),
    plugin_file!("imgs/key@2x.png"),
    plugin_file!("imgs/key-on.png"),
    plugin_file!("imgs/key-on@2x.png"),
];

/// The plugin's version, as its manifest says.
pub fn version() -> String {
    serde_json::from_slice::<serde_json::Value>(FILES[0].1)
        .ok()
        .and_then(|m| m["Version"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Install {
    #[default]
    Idle,
    /// The file was opened; the Stream Deck app asks the rest.
    Started,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Found {
    /// The Stream Deck app is installed.
    pub app: bool,
    /// The plugin's version, if it's installed.
    pub plugin: Option<String>,
}

#[derive(Default)]
struct Shared {
    found: Found,
    install: Install,
}

#[derive(Resource, Clone, Default)]
pub struct StreamDeck(Arc<Mutex<Shared>>);

impl StreamDeck {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn found(&self) -> Found {
        self.lock().found.clone()
    }

    pub fn install_state(&self) -> Install {
        self.lock().install.clone()
    }

    /// Packs the plugin and opens it for the Stream Deck app to install.
    pub fn install(&self) {
        let folder = std::env::temp_dir().join("Snapera");
        let result = pack_into(&folder).and_then(|file| open(&file));
        if let Err(why) = &result {
            warn!("Stream Deck plugin: {why}");
        } else {
            info!("Stream Deck plugin: opened for the Stream Deck app to install");
        }
        self.lock().install = match result {
            Ok(()) => Install::Started,
            Err(why) => Install::Failed(why),
        };
    }
}

/// The plugin as one `.streamDeckPlugin` file (a zip of its folder).
pub fn pack() -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in FILES {
            zip.start_file(format!("{UUID}.sdPlugin/{name}"), options).map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        zip.finish().map_err(|e| e.to_string())?;
    }
    Ok(out.into_inner())
}

fn pack_into(folder: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("Couldn't use the temporary folder: {e}"))?;
    let file = folder.join(format!("{UUID}.streamDeckPlugin"));
    std::fs::write(&file, pack().map_err(|e| format!("Couldn't pack the plugin: {e}"))?).map_err(|e| format!("Couldn't write the plugin: {e}"))?;
    Ok(file)
}

#[cfg(windows)]
fn open(file: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(file)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't open the plugin ({}): {e}", file.display()))
}

#[cfg(not(windows))]
fn open(_file: &Path) -> Result<(), String> {
    Err("The Stream Deck plugin is installed on Windows.".into())
}

/// Where the app and its plugins are, from Windows' folders.
fn places(program_files: Option<&Path>, app_data: Option<&Path>) -> (Vec<PathBuf>, Option<PathBuf>) {
    let mut app = Vec::new();
    if let Some(files) = program_files {
        app.push(files.join("Elgato").join("StreamDeck").join("StreamDeck.exe"));
    }
    let data = app_data.map(|d| d.join("Elgato").join("StreamDeck"));
    if let Some(data) = &data {
        app.push(data.join("Plugins"));
    }
    (app, data.map(|d| d.join("Plugins").join(format!("{UUID}.sdPlugin")).join("manifest.json")))
}

fn look(program_files: Option<&Path>, app_data: Option<&Path>) -> Found {
    let (app, plugin) = places(program_files, app_data);
    let plugin = plugin
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .map(|m| m["Version"].as_str().unwrap_or("?").to_owned());
    Found { app: app.iter().any(|p| p.exists()) || plugin.is_some(), plugin }
}

/// Looks every few seconds (the app or the plugin may be installed while
/// Snapera runs).
fn watch(deck: Res<StreamDeck>, time: Res<Time<Real>>, mut last: Local<Option<f64>>) {
    let now = time.elapsed_secs_f64();
    if last.is_some_and(|at| now - at < 3.0) {
        return;
    }
    *last = Some(now);
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let found = if cfg!(windows) { look(folder("ProgramFiles").as_deref(), folder("APPDATA").as_deref()) } else { Found::default() };
    let mut shared = deck.lock();
    if shared.found != found {
        info!("Stream Deck: app {}, Snapera plugin {}", if found.app { "found" } else { "not found" }, found.plugin.as_deref().unwrap_or("not installed"));
        if found.plugin.is_some() && shared.install == Install::Started {
            shared.install = Install::Idle;
        }
        shared.found = found;
    }
}

pub struct StreamDeckPlugin;

impl Plugin for StreamDeckPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StreamDeck>().add_systems(Update, watch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_plugin_packs_into_its_folder() {
        let bytes = pack().expect("packed");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
        assert_eq!(zip.len(), FILES.len());
        for i in 0..zip.len() {
            assert!(zip.by_index(i).unwrap().name().unwrap().starts_with("com.snapera.live.sdPlugin/"));
        }
        let mut manifest = String::new();
        zip.by_name("com.snapera.live.sdPlugin/manifest.json").unwrap().read_to_string(&mut manifest).unwrap();
        let m: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(m["UUID"], UUID);
        assert_eq!(m["Software"]["MinimumVersion"], NEEDS);
        assert!(!version().is_empty());
        // Every file the manifest names is in it.
        let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned()).collect();
        let has = |path: &str| names.iter().any(|n| n == &format!("com.snapera.live.sdPlugin/{path}"));
        for path in [m["CodePath"].as_str().unwrap(), m["Actions"][0]["PropertyInspectorPath"].as_str().unwrap()] {
            assert!(has(path), "{path}");
        }
        for image in [&m["Icon"], &m["CategoryIcon"], &m["Actions"][0]["Icon"], &m["Actions"][0]["States"][0]["Image"], &m["Actions"][0]["States"][1]["Image"]] {
            let image = image.as_str().unwrap();
            assert!(has(&format!("{image}.png")) && has(&format!("{image}@2x.png")), "{image}");
        }
    }

    #[test]
    fn finds_the_app_and_the_plugin() {
        let root = std::env::temp_dir().join(format!("snapera-deck-{}", std::process::id()));
        let (files, data) = (root.join("Program Files"), root.join("AppData"));
        assert_eq!(look(Some(&files), Some(&data)), Found::default());
        std::fs::create_dir_all(files.join("Elgato/StreamDeck")).unwrap();
        std::fs::write(files.join("Elgato/StreamDeck/StreamDeck.exe"), b"").unwrap();
        assert_eq!(look(Some(&files), Some(&data)), Found { app: true, plugin: None });
        let plugin = data.join("Elgato/StreamDeck/Plugins/com.snapera.live.sdPlugin");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("manifest.json"), br#"{"Version":"1.0.0.0"}"#).unwrap();
        assert_eq!(look(Some(&files), Some(&data)), Found { app: true, plugin: Some("1.0.0.0".into()) });
        let _ = std::fs::remove_dir_all(&root);
    }
}
