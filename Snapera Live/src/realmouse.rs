//! Where the real mouse is, so the avatar's mouse can move as yours does.
//!
//! On the desktop that's the pointer's place on the screens. Games hide the
//! pointer and hold it still, so there the mouse's own movement is read
//! instead (Windows "raw input": only how far it moved, no clicks or keys),
//! and the avatar's mouse goes that way, drifting back to the middle when
//! yours stops, as a mouse on its pad comes back to where it's comfortable.

use bevy::prelude::*;

use crate::persist::AppSettings;

/// The mouse's place: x from -1 (far left) to 1 (far right), y from -1
/// (top) to 1 (bottom). None when it can't be read (or isn't wanted).
#[derive(Resource, Default)]
pub struct RealMouse(pub Option<Vec2>);

/// Developer check: a pointer held somewhere, as in `SNAPERA_TEST_MOUSE="0.8,-0.5"`.
fn test_pointer() -> Option<Vec2> {
    let text = std::env::var("SNAPERA_TEST_MOUSE").ok()?;
    let (x, y) = text.split_once(',')?;
    Some(Vec2::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// What the pointer is doing this frame.
struct Pointer {
    /// Where it is, in pixels.
    pixels: Vec2,
    /// The same, from -1 to 1 across all screens.
    across: Vec2,
    /// Whether it's showing (games hide it).
    shown: bool,
}

#[cfg(windows)]
mod win {
    use std::sync::Once;
    use std::sync::atomic::{AtomicI64, Ordering};

    use bevy::prelude::*;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::{
        GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEMOUSE,
        RegisterRawInputDevices,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CURSOR_SHOWING, CURSOR_SUPPRESSED, CURSORINFO, CreateWindowExW, DispatchMessageW, GetCursorInfo, GetMessageW,
        GetSystemMetrics, HWND_MESSAGE, MSG, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT,
    };
    use windows::core::w;

    use super::{Pointer, across};

    static MOVED_X: AtomicI64 = AtomicI64::new(0);
    static MOVED_Y: AtomicI64 = AtomicI64::new(0);
    static START: Once = Once::new();

    pub fn pointer() -> Option<Pointer> {
        let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        // SAFETY: plain calls that fill in numbers; `info` outlives the call.
        let (left, top, width, height) = unsafe {
            GetCursorInfo(&mut info).ok()?;
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        if width <= 0 || height <= 0 {
            return None;
        }
        let POINT { x, y } = info.ptScreenPos;
        let pixels = Vec2::new(x as f32, y as f32);
        // Hidden by a game; "suppressed" is only touch or pen use.
        let shown = info.flags.0 & (CURSOR_SHOWING.0 | CURSOR_SUPPRESSED.0) != 0;
        Some(Pointer {
            pixels,
            across: across(pixels, Vec2::new(left as f32, top as f32), Vec2::new(width as f32, height as f32)),
            shown,
        })
    }

    /// How far the mouse moved (in its own counts) since last asked. The
    /// first call starts listening.
    pub fn moved() -> Vec2 {
        START.call_once(|| {
            let started = std::thread::Builder::new().name("snapera-mouse".into()).spawn(listen);
            if let Err(why) = started {
                warn!("Mouse movement can't be read ({why}): in games the avatar's mouse stays put");
            }
        });
        Vec2::new(MOVED_X.swap(0, Ordering::Relaxed) as f32, MOVED_Y.swap(0, Ordering::Relaxed) as f32)
    }

    /// A hidden window that is sent the mouse's movement even while another
    /// app (a game) is in front, kept for as long as Snapera runs.
    fn listen() {
        // SAFETY: a message-only window of a built-in class, and calls that
        // read into values living on this stack for their whole call.
        unsafe {
            let window = match CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Snapera mouse"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            ) {
                Ok(window) => window,
                Err(why) => {
                    warn!("Mouse movement can't be read ({why}): in games the avatar's mouse stays put");
                    return;
                }
            };
            let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
            if let Err(why) = RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32) {
                warn!("Mouse movement can't be read ({why}): in games the avatar's mouse stays put");
                return;
            }
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_INPUT {
                    let mut input = RAWINPUT::default();
                    let mut size = size_of::<RAWINPUT>() as u32;
                    let read = GetRawInputData(
                        HRAWINPUT(message.lParam.0 as _),
                        RID_INPUT,
                        Some(&mut input as *mut RAWINPUT as _),
                        &mut size,
                        size_of::<RAWINPUTHEADER>() as u32,
                    );
                    if read != u32::MAX && input.header.dwType == RIM_TYPEMOUSE.0 {
                        let mouse = input.data.mouse;
                        // Only movement by so much; not tablets or remote
                        // desktops, which give places.
                        if mouse.usFlags.0 & 1 == 0 {
                            MOVED_X.fetch_add(mouse.lLastX as i64, Ordering::Relaxed);
                            MOVED_Y.fetch_add(mouse.lLastY as i64, Ordering::Relaxed);
                        }
                    }
                }
                // Lets Windows tidy up after the input.
                DispatchMessageW(&message);
            }
        }
    }
}

#[cfg(windows)]
use win::{moved, pointer};

#[cfg(not(windows))]
fn pointer() -> Option<Pointer> {
    None
}

#[cfg(not(windows))]
fn moved() -> Vec2 {
    Vec2::ZERO
}

/// A place on the screens, from -1 to 1 each way.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn across(at: Vec2, corner: Vec2, size: Vec2) -> Vec2 {
    (((at - corner) / size) * 2.0 - Vec2::ONE).clamp(Vec2::NEG_ONE, Vec2::ONE)
}

/// Mouse counts that take the avatar's mouse from the middle to the side,
/// at speed 1 (about 4 cm of a mouse at 1600 DPI).
const COUNTS: f32 = 2500.0;
/// How quickly it drifts back to the middle in a game, per second.
const BACK: f32 = 1.0;

/// Follows the pointer on the desktop, and the mouse's movement in games.
#[derive(Default)]
struct Follow {
    /// In a game: the pointer is hidden, or stays put while the mouse moves.
    game: bool,
    /// The mouse has moved since the pointer was hidden (Windows also hides
    /// it while you type: then the avatar's mouse stays where it was).
    moving: bool,
    at: Vec2,
    last: Option<Vec2>,
}

impl Follow {
    fn step(&mut self, pointer: Option<Pointer>, moved: Vec2, dt: f32, speed: f32) -> Option<Vec2> {
        let went = match (&pointer, self.last) {
            (Some(p), Some(last)) => (p.pixels - last).length(),
            _ => 0.0,
        };
        self.last = pointer.as_ref().map(|p| p.pixels);
        let counts = moved.length();
        match &pointer {
            Some(p) if !p.shown => self.game = true,
            Some(_) if counts > 4.0 && went < 0.1 * counts => self.game = true,
            Some(_) if went > 2.0 && went > 0.3 * counts => self.game = false,
            None if counts > 0.0 => self.game = true,
            _ => {}
        }
        self.moving = self.game && (self.moving || counts > 0.0);
        if self.game {
            let back = if self.moving { (-BACK * dt).exp() } else { 1.0 };
            self.at = ((self.at + moved * speed / COUNTS) * back).clamp(Vec2::NEG_ONE, Vec2::ONE);
            Some(self.at)
        } else {
            self.at = pointer?.across;
            Some(self.at)
        }
    }
}

fn read_mouse(
    settings: Res<AppSettings>,
    time: Res<Time>,
    mut mouse: ResMut<RealMouse>,
    mut test: Local<Option<Option<Vec2>>>,
    mut follow: Local<Follow>,
) {
    let wanted = settings.tracking.mouse_moves && settings.slides_with().iter().any(Option::is_some);
    let now = if !wanted {
        None
    } else if let Some(held) = *test.get_or_insert_with(test_pointer) {
        Some(held)
    } else {
        follow.step(pointer(), moved(), time.delta_secs(), settings.tracking.game_mouse.clamp(0.05, 20.0))
    };
    if mouse.0 != now {
        mouse.0 = now;
    }
}

pub struct RealMousePlugin;

impl Plugin for RealMousePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RealMouse>().add_systems(PreUpdate, read_mouse);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointers_place_is_measured_across_all_screens() {
        // Two screens side by side, the left one at negative places.
        let (corner, size) = (Vec2::new(-1920.0, 0.0), Vec2::new(4480.0, 1440.0));
        assert_eq!(across(Vec2::new(-1920.0, 0.0), corner, size), Vec2::new(-1.0, -1.0));
        assert_eq!(across(Vec2::new(2560.0, 1440.0), corner, size), Vec2::new(1.0, 1.0));
        assert_eq!(across(Vec2::new(320.0, 720.0), corner, size), Vec2::ZERO);
        assert_eq!(across(Vec2::new(9000.0, -50.0), corner, size), Vec2::new(1.0, -1.0));
    }

    fn at(x: f32, shown: bool) -> Option<Pointer> {
        Some(Pointer { pixels: Vec2::new(x, 500.0), across: Vec2::new(x / 1000.0 - 1.0, 0.0), shown })
    }

    #[test]
    fn on_the_desktop_the_pointer_is_followed() {
        let mut follow = Follow::default();
        assert_eq!(follow.step(at(1000.0, true), Vec2::ZERO, 0.016, 1.0), Some(Vec2::ZERO));
        assert_eq!(follow.step(at(1500.0, true), Vec2::new(500.0, 0.0), 0.016, 1.0), Some(Vec2::new(0.5, 0.0)));
        assert!(!follow.game);
    }

    #[test]
    fn in_a_game_the_mouse_itself_is_followed_and_drifts_back() {
        let mut follow = Follow::default();
        follow.step(at(1000.0, true), Vec2::ZERO, 0.016, 1.0);
        // The game hides the pointer and holds it still: the mouse moves right.
        let now = follow.step(at(1000.0, false), Vec2::new(1250.0, 0.0), 0.0, 1.0).unwrap();
        assert!(follow.game && (now.x - 0.5).abs() < 1e-4, "{now}");
        // Faster at a higher speed, never past the side.
        let now = follow.step(at(1000.0, false), Vec2::new(10000.0, 0.0), 0.0, 2.0).unwrap();
        assert_eq!(now.x, 1.0);
        // Left alone, it comes back toward the middle.
        let mut now = now;
        for _ in 0..120 {
            now = follow.step(at(1000.0, false), Vec2::ZERO, 1.0 / 60.0, 1.0).unwrap();
        }
        assert!(now.x < 0.2, "{now}");
        // A pointer held still while the mouse moves is a game too, even showing.
        let mut other = Follow::default();
        other.step(at(1000.0, true), Vec2::ZERO, 0.016, 1.0);
        other.step(at(1000.0, true), Vec2::new(300.0, 0.0), 0.016, 1.0);
        assert!(other.game);
        // Back on the desktop: the pointer moves with the mouse again.
        let now = follow.step(at(1400.0, true), Vec2::new(400.0, 0.0), 0.016, 1.0).unwrap();
        assert!((now.x - 0.4).abs() < 1e-5, "{now}");
        assert!(!follow.game);
    }

    #[test]
    fn typing_with_the_pointer_hidden_leaves_the_mouse_where_it_was() {
        let mut follow = Follow::default();
        follow.step(at(1500.0, true), Vec2::ZERO, 0.016, 1.0);
        for _ in 0..60 {
            assert_eq!(follow.step(at(1500.0, false), Vec2::ZERO, 1.0 / 60.0, 1.0), Some(Vec2::new(0.5, 0.0)));
        }
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid(read_mouse);
    }
}
