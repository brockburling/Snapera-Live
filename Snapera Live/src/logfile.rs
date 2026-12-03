//! Snapera's log file, and a freeze detector.
//!
//! Everything Snapera logs (and the `[tracking]` lines) also goes to
//! `logs/snapera-live.log` in the settings folder, so it's still there after
//! the window is closed. Each start moves the earlier logs along
//! (`snapera-live.1.log` … `.4.log`).
//!
//! The freeze detector: the app ticks a heartbeat every update. If it stops
//! for [`FROZEN_AFTER`], a thread writes that in the log and, on Windows,
//! saves a snapshot of what every thread was doing (`freeze-*.dmp`, beside
//! the log), to find out where it's stuck.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use bevy::log::BoxedLayer;
use bevy::log::tracing_subscriber::{self, Layer};
use bevy::prelude::*;

/// How many earlier logs are kept.
const KEEP: usize = 4;
/// A log stops growing past this (a runaway warning can't fill the disk).
const MAX_BYTES: u64 = 50 * 1024 * 1024;
/// The window counts as frozen after this long without an update.
pub const FROZEN_AFTER: Duration = Duration::from_secs(10);
/// Freeze snapshots kept.
#[cfg(windows)]
const KEEP_DUMPS: usize = 3;

struct Log {
    file: File,
    written: u64,
}

static LOG: OnceLock<Mutex<Option<Log>>> = OnceLock::new();
static STARTED: OnceLock<Instant> = OnceLock::new();
/// Milliseconds since start at the last update (0: none yet).
static BEAT: AtomicU64 = AtomicU64::new(0);

fn log() -> &'static Mutex<Option<Log>> {
    LOG.get_or_init(|| Mutex::new(None))
}

/// The folder the logs (and freeze snapshots) go in.
pub fn folder() -> PathBuf {
    snapera_shared::paths::settings_dir(snapera_shared::paths::App::Live).join("logs")
}

/// Moves `snapera-live.log` to `.1.log`, `.1` to `.2` …, dropping the oldest.
fn rotate(dir: &Path) {
    let name = |n: usize| if n == 0 { dir.join("snapera-live.log") } else { dir.join(format!("snapera-live.{n}.log")) };
    let _ = std::fs::remove_file(name(KEEP));
    for n in (0..KEEP).rev() {
        let _ = std::fs::rename(name(n), name(n + 1));
    }
}

/// Opens a fresh log file (once), and catches panics into it.
fn open() {
    if log().lock().map(|l| l.is_some()).unwrap_or(true) {
        return;
    }
    STARTED.get_or_init(Instant::now);
    let dir = folder();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    rotate(&dir);
    let Ok(file) = File::create(dir.join("snapera-live.log")) else { return };
    if let Ok(mut l) = log().lock() {
        *l = Some(Log { file, written: 0 });
    }
    write_str(&format!(
        "Snapera Live {} ({}), started {} seconds after 1970 (UTC)\n",
        crate::VERSION,
        if cfg!(feature = "dlss") { "with DLSS" } else { "without DLSS" },
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
    ));
    let earlier = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        write_str(&format!(
            "PANIC in thread {}: {info}\n{}\n",
            thread.name().unwrap_or("unnamed"),
            std::backtrace::Backtrace::force_capture()
        ));
        earlier(info);
    }));
}

/// Appends to the log (never waits long: a busy log skips the line).
fn write_str(text: &str) {
    let Ok(mut guard) = log().lock() else { return };
    let Some(l) = guard.as_mut() else { return };
    if l.written > MAX_BYTES {
        return;
    }
    let _ = l.file.write_all(text.as_bytes());
    l.written += text.len() as u64;
    if l.written > MAX_BYTES {
        let _ = l.file.write_all(b"(The log got too long; nothing more is written to it this time.)\n");
    }
    let _ = l.file.flush();
}

/// Seconds since start, for lines that don't come through the logger.
fn since_start() -> f64 {
    STARTED.get().map_or(0.0, |t| t.elapsed().as_secs_f64())
}

/// A plain line, for the terminal and the log (the `[tracking]` lines).
pub fn line(text: &str) {
    eprintln!("{text}");
    write_str(&format!("[+{:.1}s] {text}\n", since_start()));
}

/// Prints a line in the terminal and writes it in the log file.
#[macro_export]
macro_rules! log_line {
    ($($arg:tt)*) => { $crate::logfile::line(&format!($($arg)*)) };
}

/// Where the logger's lines go besides the terminal.
struct ToFile;

impl Write for ToFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        write_str(&String::from_utf8_lossy(buf));
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// For `LogPlugin::custom_layer`: the log file, at the terminal's level of
/// detail. Also starts the freeze detector.
pub fn layer(_app: &mut App) -> Option<BoxedLayer> {
    open();
    watch_for_freezes();
    let filter = tracing_subscriber::EnvFilter::builder()
        .parse_lossy(std::env::var("RUST_LOG").unwrap_or_else(|_| format!("info,{}", crate::QUIET_LOGS)));
    Some(
        tracing_subscriber::fmt::Layer::default()
            .with_ansi(false)
            .with_writer(|| ToFile)
            .with_filter(filter)
            .boxed(),
    )
}

/// Ticks the heartbeat; runs first in every update.
fn beat() {
    let ms = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    BEAT.store(ms.max(1), Ordering::Relaxed);
}

/// What the freeze detector concludes from the last beat (`None`: no beat
/// yet) and the time now, both in ms since start.
fn frozen_for(last_beat: u64, now: u64) -> Option<Duration> {
    if last_beat == 0 {
        return None;
    }
    let quiet = Duration::from_millis(now.saturating_sub(last_beat));
    (quiet >= FROZEN_AFTER).then_some(quiet)
}

fn watch_for_freezes() {
    let _ = std::thread::Builder::new().name("freeze-watch".into()).spawn(|| {
        let mut reported = false;
        // Other programs' files loaded inside Snapera (overlays, recorders):
        // said half a minute in, whenever the list changes, and at a freeze.
        let mut hooked: Vec<String> = Vec::new();
        let mut looked = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
            if now >= 30_000 && (looked == 0 || now >= looked + 60_000) {
                looked = now;
                let found = crate::overlays::hooked();
                if found != hooked {
                    if found.is_empty() {
                        info!("No other program is hooked into Snapera any more.");
                    } else {
                        warn!("Other programs are hooked into Snapera (overlays or recorders: they can stall it): {}", found.join(", "));
                    }
                    hooked = found;
                }
            }
            match frozen_for(BEAT.load(Ordering::Relaxed), now) {
                Some(quiet) if !reported => {
                    reported = true;
                    let snapshot = snapshot();
                    let text = format!(
                        "FROZEN: the window hasn't updated for {:.0} s (dragging or resizing the window \
                         can pause it too). {}",
                        quiet.as_secs_f64(),
                        match &snapshot {
                            Ok(file) => format!("Snapshot of every thread saved: {}", file.display()),
                            Err(why) => format!("No snapshot: {why}"),
                        }
                    );
                    warn!("{text}");
                    let inside = crate::overlays::hooked();
                    if inside.is_empty() {
                        warn!("At the freeze, no other program was hooked into Snapera.");
                    } else {
                        warn!("At the freeze, hooked into Snapera: {}", inside.join(", "));
                    }
                }
                None if reported => {
                    reported = false;
                    let text = "The window is updating again.";
                    info!("{text}");
                }
                _ => {}
            }
        }
    });
}

/// Saves a minidump of the whole process beside the log, keeping the last
/// few.
#[cfg(windows)]
fn snapshot() -> Result<PathBuf, String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Diagnostics::Debug::{
        MiniDumpNormal, MiniDumpWithThreadInfo, MiniDumpWithUnloadedModules, MiniDumpWriteDump,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};

    let dir = folder();
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("freeze-") && n.ends_with(".dmp")))
                .collect()
        })
        .unwrap_or_default();
    old.sort();
    while old.len() >= KEEP_DUMPS {
        let _ = std::fs::remove_file(old.remove(0));
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let path = dir.join(format!("freeze-{stamp}.dmp"));
    let file = File::create(&path).map_err(|e| e.to_string())?;
    // SAFETY: the process and file handles are valid for the call; the
    // optional pointers are null.
    unsafe {
        MiniDumpWriteDump(
            GetCurrentProcess(),
            GetCurrentProcessId(),
            HANDLE(file.as_raw_handle()),
            MiniDumpNormal | MiniDumpWithThreadInfo | MiniDumpWithUnloadedModules,
            None,
            None,
            None,
        )
    }
    .map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(not(windows))]
fn snapshot() -> Result<PathBuf, String> {
    Err("snapshots are only made on Windows".into())
}

pub struct LogFilePlugin;

impl Plugin for LogFilePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(First, beat);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_freeze_is_only_seen_after_updates_stop_long_enough() {
        assert_eq!(frozen_for(0, 60_000), None, "no update yet: still starting");
        assert_eq!(frozen_for(50_000, 59_000), None);
        assert_eq!(frozen_for(50_000, 60_000), Some(Duration::from_secs(10)));
        assert_eq!(frozen_for(60_500, 60_000), None, "a beat just after the reading");
    }

    #[test]
    fn keeps_the_last_few_logs() {
        let dir = std::env::temp_dir().join(format!("snapera-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for run in 0..7 {
            rotate(&dir);
            std::fs::write(dir.join("snapera-live.log"), format!("run {run}")).unwrap();
        }
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        assert_eq!(read("snapera-live.log").as_deref(), Some("run 6"));
        assert_eq!(read("snapera-live.1.log").as_deref(), Some("run 5"));
        assert_eq!(read("snapera-live.4.log").as_deref(), Some("run 2"));
        assert_eq!(read("snapera-live.5.log"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
