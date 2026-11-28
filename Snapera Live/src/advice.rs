//! Which output suits this PC: a recommendation among Snapera Camera, the
//! OBS window and Spout, from the graphics card and the processor. Looked up
//! once, on a thread of its own, when Snapera starts.
//!
//! The rule is a rule of thumb, not a measurement: Spout and the camera copy
//! every frame off the graphics card, which a PC with a card of its own and
//! cores to spare doesn't notice; the OBS window copies nothing, so it's the
//! pick when there's less to go around.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use crate::settings::OutputTo;

/// What the recommendation goes by.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Specs {
    /// The best graphics card: its name, its own video memory in MB, and
    /// whether it shares system memory instead. None: not known.
    pub gpu: Option<(String, u64, bool)>,
    /// Processor threads.
    pub threads: usize,
}

/// A card with this much memory of its own, and this many processor
/// threads, has room for copying frames while a game runs.
const ROOMY_VRAM_MB: u64 = 6_000;
const ROOMY_THREADS: usize = 12;

/// The output to suggest, and why, in a sentence.
pub fn recommend(specs: &Specs, windows: bool) -> (OutputTo, String) {
    if !windows {
        return (
            OutputTo::Window,
            "Snapera Camera and Spout are for Windows; the window works everywhere.".into(),
        );
    }
    let threads = specs.threads;
    match &specs.gpu {
        None => (
            OutputTo::Window,
            "Snapera couldn't tell which graphics card this PC has, so it suggests the lightest way.".into(),
        ),
        Some((name, _, true)) => (
            OutputTo::Window,
            format!("{name} shares the PC's memory, so the way that copies no frames suits it best."),
        ),
        Some((name, vram, false)) if *vram < ROOMY_VRAM_MB => (
            OutputTo::Window,
            format!(
                "{name} has {:.0} GB of its own: best kept for the game, with the way that copies no frames.",
                *vram as f64 / 1024.0
            ),
        ),
        Some((name, ..)) if threads < ROOMY_THREADS => (
            OutputTo::Window,
            format!("{name} could take more, but with {threads} processor threads the lightest way is the safe one."),
        ),
        Some((name, vram, false)) => (
            OutputTo::Spout,
            format!(
                "{name} ({:.0} GB) and {threads} processor threads have room for it: a transparent background, \
                 no green screen to key out.",
                *vram as f64 / 1024.0
            ),
        ),
    }
}

/// The recommendation for this PC, once it's known.
#[derive(Resource, Clone, Default)]
pub struct OutputAdvice(Arc<Mutex<Option<(OutputTo, String)>>>);

impl OutputAdvice {
    pub fn get(&self) -> Option<(OutputTo, String)> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

fn look(advice: Res<OutputAdvice>) {
    let advice = advice.clone();
    // (Asking Windows about the graphics cards can take a moment.)
    let spawned = std::thread::Builder::new().name("pc-specs".into()).spawn(move || {
        let specs = Specs {
            gpu: snapera_sysinfo::gpus().into_iter().next().map(|g| (g.name, g.vram_mb, g.integrated)),
            threads: std::thread::available_parallelism().map_or(0, usize::from),
        };
        let pick = recommend(&specs, cfg!(windows));
        *advice.0.lock().unwrap_or_else(|p| p.into_inner()) = Some(pick);
    });
    if let Err(e) = spawned {
        warn!("Couldn't look at this PC's specs: {e}");
    }
}

pub struct AdvicePlugin;

impl Plugin for AdvicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OutputAdvice>().add_systems(Startup, look);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(gpu: Option<(&str, u64, bool)>, threads: usize) -> Specs {
        Specs {
            gpu: gpu.map(|(n, v, i)| (n.to_owned(), v, i)),
            threads,
        }
    }

    #[test]
    fn suggests_spout_only_where_theres_room() {
        // A strong desktop.
        let (to, why) = recommend(&pc(Some(("GeForce RTX 4080", 16_376, false)), 16), true);
        assert_eq!(to, OutputTo::Spout);
        assert!(why.contains("RTX 4080") && why.contains("16 GB") && why.contains("16 processor threads"), "{why}");
        // A small card, a laptop's shared graphics, few threads, or unknown.
        assert_eq!(recommend(&pc(Some(("GTX 1650", 4_096, false)), 16), true).0, OutputTo::Window);
        assert_eq!(recommend(&pc(Some(("Intel Iris Xe", 128, true)), 16), true).0, OutputTo::Window);
        assert_eq!(recommend(&pc(Some(("RTX 3060", 12_288, false)), 8), true).0, OutputTo::Window);
        assert_eq!(recommend(&pc(None, 32), true).0, OutputTo::Window);
        // Not Windows: the window is the one that works.
        assert_eq!(recommend(&pc(Some(("RTX 4080", 16_376, false)), 16), false).0, OutputTo::Window);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((look,));
    }
}
