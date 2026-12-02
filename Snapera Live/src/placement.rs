//! Where the window is: its size, its place and whether it fills the screen
//! are remembered (`settings.window`) and put back at the next start, on
//! the same monitor.
//!
//! - At start the saved place is asked for before the window exists
//!   (`at_start`), so it doesn't appear somewhere else first.
//! - If that place isn't on any monitor now (one was unplugged, or the
//!   layout changed), the window goes to the middle of the main one.
//! - While running, the place is saved once it has stayed the same for a
//!   moment (not on every step of a drag), and not while minimized. While
//!   maximized, the size and place from before are kept, so un-maximizing
//!   after a restart gives the old window back.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::window::{Monitor, MonitorSelection, PrimaryWindow, WindowPosition};

use crate::persist::AppSettings;
use crate::settings::WindowPlace;

/// How long the window has to stay put before its place is saved.
const SETTLED: Duration = Duration::from_millis(600);
/// The smallest size put back (a saved size smaller than this is a mistake).
const LEAST: (u32, u32) = (640, 400);

pub struct PlacementPlugin;

impl Plugin for PlacementPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (onto_a_monitor, remember).chain());
    }
}

/// Asks for the saved place and size as the window is made.
pub fn at_start(window: &mut Window, saved: &WindowPlace) {
    if !saved.known {
        return;
    }
    window.position = WindowPosition::At(IVec2::new(saved.x, saved.y));
    window.resolution = (saved.width.max(LEAST.0), saved.height.max(LEAST.1)).into();
    if saved.maximized {
        window.set_maximized(true);
    }
}

/// Whether enough of a window at `place` (its top edge, to grab it by) is on
/// one of the monitors (each: its corner and its size, in pixels).
pub(crate) fn reachable(place: &WindowPlace, monitors: &[(IVec2, UVec2)]) -> bool {
    // A strip along the title bar: 100 pixels of it showing is enough.
    let (left, right) = (place.x, place.x + place.width as i32);
    let top = place.y;
    monitors.iter().any(|(at, size)| {
        let (m_left, m_right) = (at.x, at.x + size.x as i32);
        let (m_top, m_bottom) = (at.y, at.y + size.y as i32);
        let shown = right.min(m_right) - left.max(m_left);
        shown >= 100 && top >= m_top - 10 && top < m_bottom - 40
    })
}

/// Once, when the monitors are known: a saved place that's on none of them
/// is given up for the middle of the main monitor.
fn onto_a_monitor(
    settings: Res<AppSettings>,
    monitors: Query<&Monitor>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut done: Local<bool>,
) {
    if *done || monitors.is_empty() {
        return;
    }
    *done = true;
    let saved = settings.window;
    if !saved.known {
        return;
    }
    let all: Vec<(IVec2, UVec2)> = monitors.iter().map(|m| (m.physical_position, UVec2::new(m.physical_width, m.physical_height))).collect();
    if !reachable(&saved, &all)
        && let Ok(mut window) = windows.single_mut()
    {
        info!("The window's saved place isn't on a monitor any more: centering it");
        window.position = WindowPosition::Centered(MonitorSelection::Primary);
    }
}

/// Saves the window's place once it has settled.
fn remember(
    mut settings: ResMut<AppSettings>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut seen: Local<Option<(WindowPlace, Instant)>>,
) {
    let Ok((entity, window)) = windows.single() else { return };
    let WindowPosition::At(at) = window.position else { return };
    let (width, height) = (window.resolution.physical_width(), window.resolution.physical_height());
    if !window.visible || width < 200 || height < 200 {
        return;
    }
    // (Maximized and minimized are only known to the window itself.)
    let (maximized, minimized) = bevy::winit::WINIT_WINDOWS.with_borrow(|all| {
        all.get_window(entity).map_or((false, false), |w| (w.is_maximized(), w.is_minimized() == Some(true)))
    });
    if minimized {
        return;
    }
    let before = settings.window;
    let now = if maximized {
        WindowPlace { maximized: true, known: true, ..before }
    } else {
        WindowPlace { x: at.x, y: at.y, width, height, maximized: false, known: true }
    };
    if now == before {
        *seen = None;
        return;
    }
    match *seen {
        Some((place, since)) if place == now => {
            if since.elapsed() >= SETTLED {
                settings.window = now;
                *seen = None;
            }
        }
        _ => *seen = Some((now, Instant::now())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: i32, y: i32) -> WindowPlace {
        WindowPlace { x, y, width: 1600, height: 900, maximized: false, known: true }
    }

    #[test]
    fn a_place_on_a_second_monitor_is_kept() {
        // The main monitor, and one to its left (so at negative x).
        let monitors = [(IVec2::ZERO, UVec2::new(2560, 1440)), (IVec2::new(-1920, 0), UVec2::new(1920, 1080))];
        assert!(reachable(&place(100, 100), &monitors));
        assert!(reachable(&place(-1800, 50), &monitors));
        // Straddling both: still reachable.
        assert!(reachable(&place(-400, 200), &monitors));
    }

    #[test]
    fn a_place_on_a_monitor_that_is_gone_is_not() {
        let only_main = [(IVec2::ZERO, UVec2::new(2560, 1440))];
        assert!(!reachable(&place(-1800, 50), &only_main));
        // Below the bottom, or with only a sliver showing.
        assert!(!reachable(&place(100, 1430), &only_main));
        assert!(!reachable(&place(2500, 100), &only_main));
        assert!(!reachable(&place(100, 100), &[]));
    }

    #[test]
    fn nothing_is_asked_for_before_a_place_was_ever_saved() {
        let mut window = Window::default();
        at_start(&mut window, &WindowPlace::default());
        assert!(matches!(window.position, WindowPosition::Automatic));
        at_start(&mut window, &place(-1800, 50));
        assert!(matches!(window.position, WindowPosition::At(p) if p == IVec2::new(-1800, 50)));
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((onto_a_monitor, remember));
    }
}
