//! The link between Snapera Live and Snapera Create.
//!
//! Each app leaves the other a request in the settings folder both share
//! (`%APPDATA%\Snapera\link\to-live.json`, `to-create.json`; not beside
//! the programs, where an installed copy can't write): Create asks Live to show an
//! avatar it just saved; Live asks Create to open one for editing (or to
//! start a new one: no avatar). The other app takes it within a second while
//! running, or when it starts (Live starts Create for it, from the same
//! folder as itself). A request is taken once, and one older than a few
//! minutes is dropped. Each app also touches `link/<app>.alive` every second
//! while it runs, so the other can tell (Live only where Create is: `around`).

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::paths::{App, base_dir, shared_settings_dir};

/// How long a request waits for the other app.
const FRESH: Duration = Duration::from_secs(5 * 60);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Request {
    /// The avatar to show or open, relative to the assets folder
    /// ("avatars/Kaiju.vrm"). Empty: a new avatar (Create).
    pub avatar: String,
    /// When it was sent, milliseconds since 1970.
    pub sent: u64,
}

/// Where the requests and the "running" marks are.
fn link_dir() -> PathBuf {
    shared_settings_dir().join("link")
}

fn inbox(app: App) -> PathBuf {
    link_dir().join(format!("to-{}.json", app.slug()))
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Leaves `to` a request for this avatar.
pub fn send(to: App, avatar: &str) -> Result<(), String> {
    let path = inbox(to);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    }
    let request = Request { avatar: avatar.to_owned(), sent: now_ms() };
    let text = serde_json::to_string_pretty(&request).map_err(|e| e.to_string())?;
    let part = path.with_extension("part");
    std::fs::write(&part, text).map_err(|e| format!("couldn't write {}: {e}", part.display()))?;
    std::fs::rename(&part, &path).map_err(|e| format!("couldn't write {}: {e}", path.display()))
}

/// Takes this app's request, if there is a fresh one.
pub fn take(app: App) -> Option<Request> {
    let path = inbox(app);
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    let request: Request = serde_json::from_str(&text).ok()?;
    let age = Duration::from_millis(now_ms().saturating_sub(request.sent));
    (age < FRESH).then_some(request)
}

fn alive_file(app: App) -> PathBuf {
    link_dir().join(format!("{}.alive", app.slug()))
}

/// Says this app is running (call it every second or so).
pub fn beat(app: App) {
    let path = alive_file(app);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, now_ms().to_string());
}

/// Whether the app said it was running in the last few seconds.
pub fn running(app: App) -> bool {
    std::fs::read_to_string(alive_file(app))
        .ok()
        .and_then(|t| t.trim().parse::<u64>().ok())
        .is_some_and(|ms| now_ms().saturating_sub(ms) < 4000)
}

/// Whether a request is waiting (cheap: for checking every second).
pub fn waiting(app: App) -> bool {
    inbox(app).exists()
}

/// The other app's program: beside this one (a build), or in its own
/// folder next to this one's (installed: `Snapera\Snapera Live` and
/// `Snapera\Snapera Create`; or the two portable folders side by side).
/// And whether it's beside this one.
fn find_program(app: App) -> Option<(PathBuf, bool)> {
    let exe = std::env::current_exe().ok()?;
    let here = exe.parent()?;
    if here.join(app.program()).is_file() {
        return Some((here.join(app.program()), true));
    }
    let installed = format!("{}{}", app.name(), if cfg!(windows) { ".exe" } else { "" });
    here.parent().map(|up| up.join(app.name()).join(&installed)).filter(|p| p.is_file()).map(|p| (p, false))
}

/// The other app's program, if it's there (see `find_program`).
pub fn program(app: App) -> Option<PathBuf> {
    find_program(app).map(|(program, _)| program)
}

/// Whether an app is on this PC: installed, or running from somewhere.
/// (With no other app there's nobody to say anything to.)
pub fn around(app: App) -> bool {
    program(app).is_some() || running(app)
}

/// Starts the other app (it takes its request when it starts).
pub fn start(app: App) -> Result<(), String> {
    let Some((program, beside)) = find_program(app) else {
        return Err(if std::env::var_os("CARGO_MANIFEST_DIR").is_some() {
            format!("{} isn't built yet: cargo build -p snapera-{}", app.name(), app.slug())
        } else {
            format!("{} isn't installed", app.name())
        });
    };
    let mut command = std::process::Command::new(&program);
    // A build beside this one: the same assets folder, wherever it was
    // started from. (Installed, each app has its own.)
    if beside {
        command.env("BEVY_ASSET_ROOT", base_dir());
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("couldn't start {}: {e}", app.name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_taken_once() {
        let dir = std::env::temp_dir().join(format!("snapera-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: only this test reads it, before any threads use it.
        unsafe { std::env::set_var("SNAPERA_SETTINGS_DIR", &dir) };
        send(App::Live, "avatars/Kaiju.vrm").unwrap();
        assert!(waiting(App::Live));
        assert!(!waiting(App::Create));
        assert_eq!(take(App::Live).map(|r| r.avatar), Some("avatars/Kaiju.vrm".into()));
        assert_eq!(take(App::Live), None, "taken once");
        send(App::Create, "").unwrap();
        assert_eq!(take(App::Create).map(|r| r.avatar), Some(String::new()), "a new avatar");
        assert!(!running(App::Create));
        beat(App::Create);
        assert!(running(App::Create));
        // In the shared settings folder, not beside the program.
        assert!(dir.join("Snapera").join("link").join("create.alive").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
