//! Developer checks, only when environment variables ask for them (they do
//! nothing otherwise):
//!
//! - `SNAPERA_SECTION=scene` (or avatar, pose, …): start on that section.
//! - `SNAPERA_SHOTS=dir`: after a few seconds, save `window.png` (the whole
//!   window) and `output.png` (what the output and the Snapera Camera show),
//!   then quit.
//! - `SNAPERA_TEST_UPSCALERS=1`: goes through the ways the output is made
//!   while it runs, one every two seconds, see-through and not.
//! - `SNAPERA_TEST_MONITOR=3`: opens on that monitor (as Windows numbers
//!   them), and leaves the keyboard where it is.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::output::OutputImage;

pub struct DevShotPlugin;

impl Plugin for DevShotPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var_os("SNAPERA_SHOTS").is_some() {
            app.add_systems(Update, take_shots);
        }
        if std::env::var_os("SNAPERA_TEST_UPSCALERS").is_some() {
            app.add_systems(Update, go_through_upscalers);
        }
        if std::env::var_os("SNAPERA_TIMES").is_some() {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin).add_systems(Last, say_times);
            // From a frame's start (after the wait for the frame cap) to its
            // last drawing command.
            app.add_systems(PreUpdate, || lock_frame().0 = Some(std::time::Instant::now()));
            if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
                render.add_systems(bevy::render::Render, frame_done.in_set(bevy::render::RenderSystems::Cleanup));
            }
            mark_stages(app);
        }
    }
}

/// Whether this start is a check like these, and not somebody using it.
#[cfg(windows)]
pub fn testing() -> bool {
    std::env::var_os("SNAPERA_SHOTS").is_some()
}

/// `SNAPERA_TOUR=1` (with `SNAPERA_SHOTS`): goes through every section,
/// a screenful at a time, saving `tour-….png` of each, then quits. The
/// panel moves along; this takes the pictures it asks for.
pub fn tour() -> bool {
    std::env::var_os("SNAPERA_TOUR").is_some()
}

/// What a tour goes through, in order: every tab of every page.
pub fn tour_steps() -> Vec<(crate::ui::panel::Section, usize)> {
    crate::ui::panel::Section::EVERY
        .iter()
        .flat_map(|s| (0..s.tab_count()).map(move |t| (*s, t)))
        .collect()
}

/// The picture the tour wants taken next (its file name).
pub static TOUR_SHOT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// The tour has been everywhere.
pub static TOUR_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// When this frame started; and the frames since last asked: how many, how
/// long they took in all, and the longest (seconds).
type FrameTimes = (Option<std::time::Instant>, u32, f32, f32);
static FRAME: std::sync::Mutex<FrameTimes> = std::sync::Mutex::new((None, 0, 0.0, 0.0));

fn lock_frame() -> std::sync::MutexGuard<'static, FrameTimes> {
    FRAME.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn frame_done() {
    let mut frame = lock_frame();
    if let Some(started) = frame.0.take() {
        let took = started.elapsed().as_secs_f32();
        (frame.1, frame.2, frame.3) = (frame.1 + 1, frame.2 + took, frame.3.max(took));
    }
}

/// How long each part of a frame took since last asked (seconds), and when
/// the part before it ended.
type StageTimes = (Option<std::time::Instant>, std::collections::BTreeMap<&'static str, f32>);
static STAGES: std::sync::Mutex<StageTimes> = std::sync::Mutex::new((None, std::collections::BTreeMap::new()));

fn stage_done(name: &'static str) {
    let mut stages = STAGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = std::time::Instant::now();
    if let Some(before) = stages.0.replace(now) {
        *stages.1.entry(name).or_insert(0.0) += now.duration_since(before).as_secs_f32();
    }
}

/// A moment between two of the frame's stages.
#[derive(bevy::ecs::schedule::ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct Between(&'static str);

fn mark_stages(app: &mut App) {
    use bevy::app::MainScheduleOrder;
    use bevy::render::{Render, RenderSystems as R};
    fn after(app: &mut App, stage: impl bevy::ecs::schedule::ScheduleLabel, name: &'static str) {
        app.add_systems(Between(name), move || stage_done(name));
        app.world_mut().resource_mut::<MainScheduleOrder>().insert_after(stage, Between(name));
    }
    after(app, First, "(waiting)");
    after(app, PreUpdate, "PreUpdate");
    after(app, Update, "Update");
    after(app, PostUpdate, "PostUpdate");
    after(app, Last, "Last");
    let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) else { return };
    render.add_systems(
        Render,
        (
            (|| stage_done("extract")).before(R::ExtractCommands),
            (|| stage_done("assets")).after(R::PrepareAssets).after(R::PrepareMeshes).before(R::QueueMeshes),
            (|| stage_done("queue")).after(R::Queue).before(R::PhaseSort),
            (|| stage_done("prepare")).after(R::Prepare).before(R::Render),
            (|| stage_done("draw")).after(R::Render).before(R::Cleanup),
        ),
    );
}

/// Developer check: each way the output is made, after the other.
fn go_through_upscalers(time: Res<Time<bevy::time::Real>>, mut settings: ResMut<crate::persist::AppSettings>, mut done: Local<usize>) {
    use crate::settings::{RenderScale, Upscaler};
    const WAYS: [(Upscaler, RenderScale); 5] = [
        (Upscaler::Dlss, RenderScale::Performance),
        (Upscaler::Fsr1, RenderScale::Performance),
        (Upscaler::FsrSdk, RenderScale::Performance),
        (Upscaler::Dlss, RenderScale::Performance),
        (Upscaler::Fsr1, RenderScale::Native),
    ];
    let step = (time.elapsed_secs() / 2.0) as usize;
    if step == *done || step < 3 {
        return;
    }
    *done = step;
    let at = step - 3;
    (settings.output.upscaler, settings.output.render_scale) = WAYS[at % WAYS.len()];
    settings.output.transparent = (at / WAYS.len()).is_multiple_of(2);
    info!("Output: {:?}, {:?}, see-through: {}", settings.output.upscaler, settings.output.render_scale, settings.output.transparent);
}

/// The processor's own clock.
fn clock() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: reads a counter every x86-64 processor has.
        unsafe { std::arch::x86_64::_rdtsc() }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        0
    }
}

/// Each of Snapera's threads by name, and the processor cycles it has used.
/// (Windows counts time in steps of a sixty-fourth of a second, which misses
/// threads that work in short bursts.) Those with the same name are added up.
#[cfg(windows)]
fn thread_cycles() -> std::collections::BTreeMap<String, f64> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetThreadDescription, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
    #[repr(C)]
    struct Entry {
        size: u32,
        usage: u32,
        thread: u32,
        process: u32,
        base: i32,
        delta: i32,
        flags: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> HANDLE;
        fn Thread32First(snapshot: HANDLE, entry: *mut Entry) -> i32;
        fn Thread32Next(snapshot: HANDLE, entry: *mut Entry) -> i32;
        fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
    }
    let mut all = std::collections::BTreeMap::new();
    // SAFETY: a list of threads read into values that live here; each handle
    // is closed, and the name's memory given back.
    unsafe {
        let list = CreateToolhelp32Snapshot(4, 0);
        if list == INVALID_HANDLE_VALUE {
            return all;
        }
        let mut entry = Entry { size: size_of::<Entry>() as u32, usage: 0, thread: 0, process: 0, base: 0, delta: 0, flags: 0 };
        let mut more = Thread32First(list, &mut entry);
        while more != 0 {
            if entry.process == GetCurrentProcessId() {
                let thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, entry.thread);
                if !thread.is_null() {
                    let mut cycles = 0;
                    QueryThreadCycleTime(thread, &mut cycles);
                    let mut text = std::ptr::null_mut();
                    let mut name = String::new();
                    if GetThreadDescription(thread, &mut text) >= 0 && !text.is_null() {
                        let len = (0..200).take_while(|&i| *text.add(i) != 0).count();
                        name = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
                        LocalFree(text.cast());
                    }
                    // ("Compute Task Pool (3)" and its like together.)
                    let name = name.split(" (").next().unwrap_or("").trim_end_matches(|c: char| c.is_ascii_digit() || c == '-').to_owned();
                    let name = if name.is_empty() { "unnamed (drivers, Windows)".to_owned() } else { name };
                    *all.entry(name).or_insert(0.0) += cycles as f64;
                    CloseHandle(thread);
                }
            }
            more = Thread32Next(list, &mut entry);
        }
        CloseHandle(list);
    }
    all
}

#[cfg(not(windows))]
fn thread_cycles() -> std::collections::BTreeMap<String, f64> {
    Default::default()
}

/// `SNAPERA_TIMES=1`: every two seconds, what a frame costs: processor time
/// (all threads; 100% is one core) and the graphics card's, pass by pass.
fn say_times(
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    time: Res<Time<Real>>,
    mut last: Local<(f32, u32, u64)>,
    mut threads_before: Local<std::collections::BTreeMap<String, f64>>,
) {
    last.1 += 1;
    let now = time.elapsed_secs();
    if now - last.0 < 2.0 {
        return;
    }
    let (seconds, frames, ticks) = (now - last.0, last.1, clock());
    let passed = ticks.saturating_sub(last.2).max(1) as f64;
    let mut passes: Vec<(String, f64)> = diagnostics
        .iter()
        .filter_map(|d| {
            let name = d.path().as_str().strip_suffix("/elapsed_gpu")?;
            // (Passes that didn't run lately still have their old times.)
            let fresh = d.measurement().is_some_and(|m| m.time.elapsed().as_secs_f32() < 1.0);
            fresh.then(|| d.average().map(|ms| (name.trim_start_matches("render/").to_owned(), ms)))?
        })
        .collect();
    passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let gpu: f64 = passes.iter().map(|p| p.1).sum();
    let threads = thread_cycles();
    let mut busy: Vec<(f64, &String)> = threads
        .iter()
        .map(|(name, used)| ((used - threads_before.get(name).copied().unwrap_or(0.0)).max(0.0) / passed * 100.0, name))
        .collect();
    busy.sort_by(|a, b| b.0.total_cmp(&a.0));
    let all: f64 = busy.iter().map(|b| b.0).sum();
    let busy: Vec<String> = busy.iter().filter(|b| b.0 >= 0.3).map(|(percent, name)| format!("{name} {percent:.1}%")).collect();
    info!("Threads: {}", busy.join(", "));
    *threads_before = threads;
    let (_, counted, took, longest) = std::mem::replace(&mut *lock_frame(), (None, 0, 0.0, 0.0));
    let named: Vec<String> = passes.iter().take(9).map(|(name, ms)| format!("{name} {ms:.2}")).collect();
    info!(
        "Times ({}): {:.0} fps, start to end {:.2} ms (longest {:.1}), processor {:.0}% of a core ({:.2} ms a frame), graphics {gpu:.2} ms: {}",
        if windows.iter().any(|w| w.visible) { "window showing" } else { "window hidden" },
        frames as f32 / seconds,
        took * 1000.0 / counted.max(1) as f32,
        longest * 1000.0,
        all,
        all * 10.0 * f64::from(seconds) / f64::from(frames.max(1)),
        named.join(", "),
    );
    let stages = std::mem::take(&mut STAGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).1);
    let named: Vec<String> = stages.iter().map(|(name, took)| format!("{name} {:.2}", took * 1000.0 / frames.max(1) as f32)).collect();
    info!("Stages (ms a frame): {}", named.join(", "));
    *last = (now, 0, ticks);
}

fn take_shots(
    mut commands: Commands,
    time: Res<Time>,
    output: Res<OutputImage>,
    mut step: Local<u32>,
    mut done_at: Local<Option<f32>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(dir) = std::env::var_os("SNAPERA_SHOTS").map(std::path::PathBuf::from) else {
        return;
    };
    if tour() {
        let wanted = TOUR_SHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        if let Some(name) = wanted {
            let _ = std::fs::create_dir_all(&dir);
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(dir.join(name)));
        }
        if TOUR_DONE.load(std::sync::atomic::Ordering::Relaxed) {
            let t = time.elapsed_secs();
            match *done_at {
                None => *done_at = Some(t),
                Some(at) if t > at + 2.0 => {
                    exit.write(AppExit::Success);
                }
                _ => {}
            }
        }
        return;
    }
    let t = time.elapsed_secs();
    let wait: f32 = std::env::var("SNAPERA_SHOTS_AFTER")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8.0);
    match *step {
        0 if t > wait => {
            let _ = std::fs::create_dir_all(&dir);
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(dir.join("window.png")));
            commands
                .spawn(Screenshot::image(output.handle.clone()))
                .observe(save_with_alpha(dir.join("output.png")));
            *step = 1;
        }
        1 if t > wait + 3.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

/// The section to start on, from `SNAPERA_SECTION`.
/// A model to show in Browse's preview (an assets path), with
/// `SNAPERA_SECTION=browse`.
pub fn preview_file() -> Option<String> {
    std::env::var("SNAPERA_PREVIEW_FILE").ok()
}

/// For pictures of what's further down a section: `SNAPERA_SCROLL=900`
/// starts it scrolled that far.
pub fn start_scroll() -> Option<f32> {
    std::env::var("SNAPERA_SCROLL").ok()?.parse().ok()
}

pub fn start_section() -> Option<String> {
    std::env::var("SNAPERA_SECTION").ok().map(|s| s.to_ascii_lowercase())
}

/// Which tab of that page to open, counted from 0 (`SNAPERA_TAB`).
pub fn start_tab() -> Option<usize> {
    std::env::var("SNAPERA_TAB").ok()?.trim().parse().ok()
}

/// Saves a captured picture with its alpha (Bevy's own saving drops it).
fn save_with_alpha(path: std::path::PathBuf) -> impl FnMut(On<bevy::render::view::screenshot::ScreenshotCaptured>) {
    move |captured| match captured.image.clone().try_into_dynamic() {
        Ok(picture) => {
            if let Err(e) = picture.to_rgba8().save(&path) {
                warn!("Couldn't save {}: {e}", path.display());
            }
        }
        Err(e) => warn!("Couldn't read the captured picture: {e}"),
    }
}
