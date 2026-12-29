//! The microphone, for lip sync: a background thread opens it (only while
//! voice lip sync is on) and measures the sound as it arrives (`voice`).
//! Nothing is recorded, kept or sent; only the newest loudness and vowel are
//! shared with the app.
//!
//! The thread owns the audio stream (it can't move between threads on every
//! system). It reopens the microphone when the setting or the chosen device
//! changes, and tries again every few seconds if it's unplugged.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::persist::AppSettings;
use crate::voice::{Analyzer, Voice};

/// A measurement older than this means the microphone stopped: silence.
const STALE: Duration = Duration::from_millis(300);

/// What the thread should have open.
#[derive(Clone, Debug, Default, PartialEq)]
struct MicConfig {
    on: bool,
    /// The microphone's name, or empty for Windows' default one.
    device: String,
}

/// What the control panel shows about the microphone.
#[derive(Clone, Debug, Default)]
pub struct MicStatus {
    /// Names of the microphones found.
    pub devices: Vec<String>,
    pub status: String,
    /// It's open and measuring.
    pub listening: bool,
    /// It isn't yet, on purpose: Snapera has only just started.
    pub waiting: bool,
}

struct Heard {
    voice: Voice,
    /// The loudest moment of the last 1.5 seconds, dB.
    recent_peak_db: f32,
    at: Instant,
}

struct Inner {
    config: Mutex<(MicConfig, u64)>,
    /// Noise gate (dB) and sensitivity: used as they change, no reopening.
    tuning: Mutex<(f32, f32)>,
    status: Mutex<MicStatus>,
    heard: Mutex<Option<Heard>>,
    refresh: AtomicBool,
    failed: AtomicBool,
}

/// Shared between the app and the microphone thread.
#[derive(Resource, Clone)]
pub struct Mic(Arc<Inner>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Default for Mic {
    fn default() -> Self {
        Self(Arc::new(Inner {
            config: Mutex::new((MicConfig::default(), 0)),
            tuning: Mutex::new((-45.0, 1.0)),
            status: Mutex::new(MicStatus {
                status: "Microphone off".into(),
                ..MicStatus::default()
            }),
            heard: Mutex::new(None),
            refresh: AtomicBool::new(true),
            failed: AtomicBool::new(false),
        }))
    }
}

impl Mic {
    fn set_config(&self, config: MicConfig) {
        let mut guard = lock(&self.0.config);
        if guard.0 != config {
            guard.0 = config;
            guard.1 += 1;
        }
    }

    fn config(&self) -> (MicConfig, u64) {
        lock(&self.0.config).clone()
    }

    fn generation(&self) -> u64 {
        lock(&self.0.config).1
    }

    pub fn status(&self) -> MicStatus {
        lock(&self.0.status).clone()
    }

    fn update_status(&self, f: impl FnOnce(&mut MicStatus)) {
        f(&mut lock(&self.0.status));
    }

    /// Asks the thread to list the microphones again.
    pub fn request_refresh(&self) {
        self.0.refresh.store(true, Ordering::Relaxed);
        lock(&self.0.config).1 += 1;
    }

    /// The voice right now (silent if the microphone is off or stopped).
    pub fn voice(&self) -> Voice {
        match lock(&self.0.heard).as_ref() {
            Some(h) if h.at.elapsed() < STALE => h.voice,
            _ => Voice::default(),
        }
    }

    /// The loudest moment of the last 1.5 seconds in dB, while listening.
    pub fn recent_peak_db(&self) -> Option<f32> {
        lock(&self.0.heard)
            .as_ref()
            .filter(|h| h.at.elapsed() < STALE)
            .map(|h| h.recent_peak_db)
    }
}

pub struct MicPlugin;

impl Plugin for MicPlugin {
    fn build(&self, app: &mut App) {
        let mic = Mic::default();
        spawn_mic_thread(mic.clone());
        app.insert_resource(mic).add_systems(Update, follow_settings);
    }
}

fn follow_settings(settings: Res<AppSettings>, mic: Res<Mic>) {
    if !settings.is_changed() {
        return;
    }
    let v = &settings.voice;
    *lock(&mic.0.tuning) = (v.gate_db, v.sensitivity);
    mic.set_config(MicConfig {
        on: v.enabled,
        device: v.device.clone(),
    });
}

/// How long after the app starts the microphone is first opened.
const QUIET_START: Duration = Duration::from_secs(10);

/// How often to look whether the chosen microphone is back, while it's
/// unplugged.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

fn spawn_mic_thread(mic: Mic) {
    let spawned = thread::Builder::new().name("microphone".into()).spawn(move || {
        let host = cpal::default_host();
        let started = std::time::Instant::now();
        loop {
            if mic.0.refresh.swap(false, Ordering::Relaxed) {
                let names = device_names(&host);
                mic.update_status(|s| s.devices = names);
            }
            let (config, generation) = mic.config();
            if !config.on {
                *lock(&mic.0.heard) = None;
                mic.update_status(|s| {
                    s.status = "Microphone off".into();
                    s.listening = false;
                });
                wait_for_change(&mic, generation, Duration::from_secs(3600));
                continue;
            }
            // Not while the app is still starting. A microphone opened in
            // the first busy seconds (the avatar loading, the graphics
            // card's programs being made) made a mixer's virtual microphone
            // crackle for every program until it was opened again; opened
            // once things are quiet, it didn't.
            if let Some(left) = QUIET_START.checked_sub(started.elapsed()) {
                mic.update_status(|s| {
                    s.status = "Listening starts a few seconds after Snapera does".into();
                    s.listening = false;
                    s.waiting = true;
                });
                wait_for_change(&mic, generation, left);
                mic.update_status(|s| s.waiting = false);
                continue;
            }
            mic.0.failed.store(false, Ordering::Relaxed);
            match open(&host, &config.device, &mic) {
                Ok((stream, note, missing)) => {
                    mic.update_status(|s| {
                        s.status = note;
                        s.listening = true;
                    });
                    // Listen until the settings change or the stream fails,
                    // or the chosen microphone is back (another stands in
                    // for it while it's unplugged).
                    let mut looked = Instant::now();
                    while mic.generation() == generation && !mic.0.failed.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(150));
                        if missing && looked.elapsed() > LOOK_AGAIN {
                            looked = Instant::now();
                            if device_names(&host).contains(&config.device) {
                                mic.0.refresh.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                    }
                    drop(stream);
                    *lock(&mic.0.heard) = None;
                    if mic.0.failed.load(Ordering::Relaxed) {
                        mic.update_status(|s| {
                            s.status = "The microphone stopped. Trying again…".into();
                            s.listening = false;
                        });
                        mic.0.refresh.store(true, Ordering::Relaxed);
                        wait_for_change(&mic, generation, Duration::from_secs(2));
                    }
                }
                Err(e) => {
                    mic.update_status(|s| {
                        s.status = e;
                        s.listening = false;
                    });
                    // Unplugged, or in use: look again in a few seconds.
                    mic.0.refresh.store(true, Ordering::Relaxed);
                    wait_for_change(&mic, generation, Duration::from_secs(3));
                }
            }
        }
    });
    if let Err(e) = spawned {
        warn!("Couldn't start the microphone thread: {e}");
    }
}

/// Sleeps until the configuration changes or `limit` passes.
fn wait_for_change(mic: &Mic, generation: u64, limit: Duration) {
    let start = Instant::now();
    while mic.generation() == generation && start.elapsed() < limit {
        thread::sleep(Duration::from_millis(150));
    }
}

fn device_names(host: &cpal::Host) -> Vec<String> {
    let mut names: Vec<String> = host
        .input_devices()
        .map(|devices| devices.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default();
    names.dedup();
    names
}

/// Opens the named microphone (or the default one). Returns the stream, a
/// status line, and whether the named one is missing.
fn open(host: &cpal::Host, wanted: &str, mic: &Mic) -> Result<(cpal::Stream, String, bool), String> {
    let named = (!wanted.is_empty())
        .then(|| {
            host.input_devices()
                .ok()?
                .find(|d| d.name().is_ok_and(|n| n == wanted))
        })
        .flatten();
    let missing = !wanted.is_empty() && named.is_none();
    let device = named.or_else(|| host.default_input_device()).ok_or_else(|| {
        "No microphone found. Plug one in; Snapera checks every few seconds.".to_owned()
    })?;
    let name = device.name().unwrap_or_else(|_| "Microphone".into());
    let supported = device.default_input_config().map_err(|e| {
        format!(
            "Couldn't use {name}: {e}. If Windows blocks it, allow desktop apps under \
             Settings → Privacy & security → Microphone."
        )
    })?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, mic),
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, mic),
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, mic),
        cpal::SampleFormat::I32 => build::<i32>(&device, &config, mic),
        cpal::SampleFormat::I8 => build::<i8>(&device, &config, mic),
        cpal::SampleFormat::U8 => build::<u8>(&device, &config, mic),
        cpal::SampleFormat::F64 => build::<f64>(&device, &config, mic),
        other => return Err(format!("{name} uses a sound format Snapera can't read ({other}).")),
    }
    .map_err(|e| format!("Couldn't open {name}: {e}"))?;
    stream.play().map_err(|e| format!("Couldn't start {name}: {e}"))?;
    let note = if missing {
        format!("{wanted} isn't connected; using {name}")
    } else {
        format!("Listening on {name}")
    };
    Ok((stream, note, missing))
}

fn build<T>(device: &cpal::Device, config: &cpal::StreamConfig, mic: &Mic) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let mut analyzer = Analyzer::new(config.sample_rate.0);
    let mut mono: Vec<f32> = Vec::new();
    let heard = mic.clone();
    let failed = mic.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            mono.clear();
            mono.extend(data.chunks(channels).map(|frame| {
                frame.iter().map(|&s| <f32 as cpal::Sample>::from_sample(s)).sum::<f32>() / frame.len() as f32
            }));
            let (gate_db, sensitivity) = *lock(&heard.0.tuning);
            if analyzer.push(&mono, gate_db, sensitivity) {
                *lock(&heard.0.heard) = Some(Heard {
                    voice: analyzer.latest(),
                    recent_peak_db: analyzer.recent_peak_db(),
                    at: Instant::now(),
                });
            }
        },
        move |e| {
            warn!("Microphone: {e}");
            failed.0.failed.store(true, Ordering::Relaxed);
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid(follow_settings);
    }

    #[test]
    fn old_measurements_count_as_silence() {
        let mic = Mic::default();
        assert_eq!(mic.voice(), Voice::default());
        let loud = Voice { level: 0.8, db: -20.0, ..Voice::default() };
        *lock(&mic.0.heard) = Some(Heard { voice: loud, recent_peak_db: -20.0, at: Instant::now() });
        assert_eq!(mic.voice(), loud);
        assert_eq!(mic.recent_peak_db(), Some(-20.0));
        *lock(&mic.0.heard) = Some(Heard {
            voice: loud,
            recent_peak_db: -20.0,
            at: Instant::now() - Duration::from_secs(1),
        });
        assert_eq!(mic.voice(), Voice::default());
        assert_eq!(mic.recent_peak_db(), None);
    }

    #[test]
    fn only_real_changes_reopen_the_microphone() {
        let mic = Mic::default();
        let g = mic.generation();
        mic.set_config(MicConfig::default());
        assert_eq!(mic.generation(), g);
        mic.set_config(MicConfig { on: true, device: String::new() });
        assert_eq!(mic.generation(), g + 1);
    }
}
