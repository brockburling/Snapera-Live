//! The Spout2 plugin for OBS, which OBS needs to show Snapera's Spout
//! output: whether it's installed, and fetching and starting its installer
//! when the user asks for that.
//!
//! The installer is the plugin's own (Off World Live, on GitHub), one fixed
//! version: Snapera downloads it to the temporary folder, checks it is
//! exactly that file (size and SHA-256), and only then starts it. From there
//! it is the plugin's installer that asks Windows for permission and does
//! the installing. Nothing is downloaded or started without the user saying
//! so in Snapera first.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

/// The plugin's page, for reading about it or installing by hand.
pub const PAGE_URL: &str = "https://github.com/Off-World-Live/obs-spout2-plugin/releases/tag/1.12.0";
pub const VERSION: &str = "1.12.0";
const FILE: &str = "OBS_Spout2_Plugin_Install_v1.12.0.exe";
const FETCH_URL: &str =
    "https://github.com/Off-World-Live/obs-spout2-plugin/releases/download/1.12.0/OBS_Spout2_Plugin_Install_v1.12.0.exe";
const FETCH_BYTES: u64 = 356_227;
const FETCH_SHA256: &str = "561f2d96b15bbf4f911960f36aedf4833a26cd129769734e39aa53376e60e630";

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Install {
    #[default]
    Idle,
    Downloading,
    /// The installer is open; the rest happens in its own window.
    Started,
    Failed(String),
}

#[derive(Default)]
struct Shared {
    install: Install,
    /// The plugin's files are where OBS looks for them.
    installed: bool,
}

#[derive(Resource, Clone, Default)]
pub struct ObsPlugin(Arc<Mutex<Shared>>);

impl ObsPlugin {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn install_state(&self) -> Install {
        self.lock().install.clone()
    }

    pub fn installed(&self) -> bool {
        self.lock().installed
    }

    /// Downloads the installer and starts it, unless that's under way.
    pub fn install(&self) {
        if self.install_state() == Install::Downloading {
            return;
        }
        self.lock().install = Install::Downloading;
        let this = self.clone();
        std::thread::spawn(move || {
            let folder = std::env::temp_dir().join("Snapera");
            let result = fetch_into(&folder).and_then(|file| start(&file));
            this.lock().install = match result {
                Ok(()) => Install::Started,
                Err(why) => Install::Failed(why),
            };
        });
    }
}

/// Downloads the installer into `folder`, checks it, and only then gives it
/// its name there. Returns where it is.
fn fetch_into(folder: &Path) -> Result<PathBuf, String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};

    std::fs::create_dir_all(folder).map_err(|e| format!("Couldn't use the temporary folder: {e}"))?;
    let part = folder.join(format!("{FILE}.part"));
    let response = ureq::AgentBuilder::new()
        .try_proxy_from_env(true)
        .build()
        .get(FETCH_URL)
        .call()
        .map_err(|e| format!("Couldn't reach the download on GitHub: {e}"))?;
    let mut file = std::fs::File::create(&part).map_err(|e| format!("Couldn't save the download: {e}"))?;
    let mut reader = response.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        // (Never more than the file is: something else is being sent.)
        done += n as u64;
        if done > FETCH_BYTES {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| format!("Couldn't save the download: {e}"))?;
    }
    drop(file);
    let sum: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !is_the_installer(done, &sum) {
        let _ = std::fs::remove_file(&part);
        return Err("What arrived wasn't the plugin's installer (its checksum didn't match), so it wasn't started. \
                    Use the plugin's page instead."
            .into());
    }
    let place = folder.join(FILE);
    let _ = std::fs::remove_file(&place);
    std::fs::rename(&part, &place).map_err(|e| format!("Couldn't put the installer in place: {e}"))?;
    Ok(place)
}

fn is_the_installer(bytes: u64, sha256: &str) -> bool {
    bytes == FETCH_BYTES && sha256 == FETCH_SHA256
}

/// Opens the installer the way double-clicking it would (so Windows can ask
/// for permission).
#[cfg(windows)]
fn start(file: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // (No console window flashing up.)
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(file)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't start the installer ({}): {e}", file.display()))
}

#[cfg(not(windows))]
fn start(_file: &Path) -> Result<(), String> {
    Err("The plugin's installer is for Windows.".into())
}

/// Where the plugin's files are once installed, under the folders Windows
/// keeps programs and their shared data in.
fn plugin_places(program_data: Option<&Path>, program_files: Option<&Path>) -> Vec<PathBuf> {
    let mut places = Vec::new();
    if let Some(data) = program_data {
        places.push(data.join("obs-studio").join("plugins").join("win-spout"));
    }
    if let Some(files) = program_files {
        places.push(files.join("obs-studio").join("obs-plugins").join("64bit").join("win-spout.dll"));
    }
    places
}

fn look_for_plugin() -> bool {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let (data, files) = (folder("ProgramData"), folder("ProgramFiles"));
    plugin_places(data.as_deref(), files.as_deref()).iter().any(|p| p.exists())
}

/// Looks every few seconds whether the plugin is there (it may be installed
/// while Snapera runs).
fn watch(plugin: Res<ObsPlugin>, time: Res<Time>, mut last: Local<Option<f64>>) {
    let now = time.elapsed_secs_f64();
    if last.is_some_and(|at| now - at < 3.0) {
        return;
    }
    *last = Some(now);
    let installed = cfg!(windows) && look_for_plugin();
    let mut shared = plugin.lock();
    if shared.installed != installed {
        shared.installed = installed;
    }
}

pub struct ObsPluginPlugin;

impl Plugin for ObsPluginPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ObsPlugin>().add_systems(Update, watch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_installer_is_started() {
        assert!(is_the_installer(FETCH_BYTES, FETCH_SHA256));
        assert!(!is_the_installer(FETCH_BYTES - 1, FETCH_SHA256));
        assert!(!is_the_installer(FETCH_BYTES, &FETCH_SHA256.replace('5', "6")));
        // The address, the file's name and the page are of the same version.
        assert!(FETCH_URL.ends_with(FILE) && FETCH_URL.contains(&format!("/download/{VERSION}/")));
        assert!(PAGE_URL.ends_with(VERSION) && FILE.contains(VERSION));
        assert!(FETCH_URL.starts_with("https://github.com/Off-World-Live/obs-spout2-plugin/"));
    }

    #[test]
    fn knows_where_obs_keeps_the_plugin() {
        let places = plugin_places(Some(Path::new("D")), Some(Path::new("F")));
        assert_eq!(places[0], Path::new("D").join("obs-studio").join("plugins").join("win-spout"));
        assert!(places[1].ends_with(Path::new("obs-plugins").join("64bit").join("win-spout.dll")));
        assert!(plugin_places(None, None).is_empty());
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((watch,));
    }
}
