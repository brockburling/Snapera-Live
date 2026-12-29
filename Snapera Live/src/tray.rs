//! Minimize to tray: with the setting on, minimizing hides the window and
//! leaves an icon by the clock. Everything else carries on: the avatar, the
//! tracking, and the Snapera Camera and Spout.
//!
//! - The window is only ever hidden once its icon is really there, and it
//!   comes back by itself if the icon can't be kept (the taskbar restarted
//!   and wouldn't take it again): a window with no way back to it would look
//!   like Snapera had closed.
//! - The icon belongs to a small hidden window on its own thread, so an open
//!   menu, or a taskbar slow to answer, never holds up the avatar.
//! - Started again while in the tray (from the desktop, say), Snapera opens
//!   the one that's running instead of a second one.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::winit::WINIT_WINDOWS;

use crate::persist::AppSettings;

/// Asked for from the icon: the window back, or Snapera closed.
static OPEN: AtomicBool = AtomicBool::new(false);
static QUIT: AtomicBool = AtomicBool::new(false);

/// How the icon stands. Asking for it takes a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Icon {
    Gone,
    Asked,
    Up,
    /// Windows wouldn't take it.
    Refused,
}

static ICON: AtomicU8 = AtomicU8::new(0);

fn icon() -> Icon {
    match ICON.load(Ordering::SeqCst) {
        0 => Icon::Gone,
        1 => Icon::Asked,
        2 => Icon::Up,
        _ => Icon::Refused,
    }
}

fn set_icon(to: Icon) {
    ICON.store(to as u8, Ordering::SeqCst);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Nothing,
    AddIcon,
    Hide,
    Open,
    DropIcon,
}

/// What to do now. `on`: the setting. `away`: the window is hidden in the
/// tray. `open`: the icon was clicked.
fn step(on: bool, minimized: bool, away: bool, icon: Icon, open: bool) -> Do {
    if away {
        // (Asked: being put up again, the taskbar has just restarted.)
        let lost = matches!(icon, Icon::Gone | Icon::Refused);
        return if open || lost { Do::Open } else { Do::Nothing };
    }
    match icon {
        Icon::Gone if on && minimized => Do::AddIcon,
        Icon::Gone => Do::Nothing,
        Icon::Up if on && minimized => Do::Hide,
        Icon::Asked | Icon::Refused if on && minimized => Do::Nothing,
        Icon::Asked | Icon::Up | Icon::Refused => Do::DropIcon,
    }
}

pub struct TrayPlugin;

impl Plugin for TrayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, follow).add_systems(Last, leave);
        if std::env::var_os("SNAPERA_TEST_TRAY").is_some() {
            app.add_systems(Update, try_it.before(follow));
        }
    }
}

fn follow(
    // (Only the main thread knows the windows.)
    _main_thread: NonSendMarker,
    settings: Res<AppSettings>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
    mut away: Local<bool>,
    mut focus_in: Local<u8>,
) {
    if QUIT.swap(false, Ordering::SeqCst) {
        exit.write(AppExit::Success);
        return;
    }
    let open = OPEN.swap(false, Ordering::SeqCst);
    let Ok((entity, mut window)) = windows.single_mut() else { return };
    if !*away && !window.visible {
        // Still behind the splash.
        return;
    }
    let minimized = WINIT_WINDOWS.with_borrow(|all| all.get_window(entity).is_some_and(|w| w.is_minimized() == Some(true)));
    match step(settings.to_tray, minimized, *away, icon(), open) {
        Do::Nothing => {}
        Do::AddIcon => add_icon(),
        Do::Hide => {
            // (Said again so winit knows it too: however Windows minimized
            // it, hidden without winit knowing, it can't be put back.)
            window.set_minimized(true);
            window.visible = false;
            *away = true;
            info!("In the tray: the window is hidden, the avatar goes on");
        }
        Do::Open => {
            window.visible = true;
            window.set_minimized(false);
            *away = false;
            *focus_in = 2;
            drop_icon();
        }
        Do::DropIcon => drop_icon(),
    }
    // In front once it's really back (a frame later).
    if *focus_in > 0 {
        *focus_in -= 1;
        if *focus_in == 0 {
            WINIT_WINDOWS.with_borrow(|all| {
                if let Some(w) = all.get_window(entity) {
                    w.focus_window();
                }
            });
        }
    }
}

/// Closing: no icon left behind.
fn leave(mut exits: MessageReader<AppExit>) {
    if exits.read().next().is_some() && icon() != Icon::Gone {
        #[cfg(windows)]
        win::drop_now();
    }
}

fn add_icon() {
    #[cfg(windows)]
    win::add();
    #[cfg(not(windows))]
    set_icon(Icon::Refused);
}

fn drop_icon() {
    #[cfg(windows)]
    win::drop();
    #[cfg(not(windows))]
    set_icon(Icon::Gone);
}

/// If Snapera is running in the tray, opens that one. `true`: it was, so
/// this one isn't needed.
pub fn open_the_running_one() -> bool {
    // (A test's own Snapera has nothing to do with the one in use.)
    if std::env::var_os("SNAPERA_SETTINGS_DIR").is_some() {
        return false;
    }
    #[cfg(windows)]
    {
        win::open_the_running_one()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// `SNAPERA_TEST_TRAY=1` (or `max`, maximized first): goes to the tray and
/// back by itself, and says in the log how it went.
fn try_it(
    _main_thread: NonSendMarker,
    time: Res<Time<Real>>,
    mut settings: ResMut<AppSettings>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
    mut at: Local<(u8, f32, u32)>,
) {
    let Ok((entity, mut window)) = windows.single_mut() else { return };
    let (stage, since, frames) = &mut *at;
    let now = time.elapsed_secs();
    *frames += 1;
    let says = |what: &str, frames: u32| {
        WINIT_WINDOWS.with_borrow(|all| {
            let Some(w) = all.get_window(entity) else { return };
            info!(
                "Tray test, {what}: icon {:?}, on screen {:?}, minimized {:?}, maximized {}, size {:?}, {frames} frames",
                icon(),
                w.is_visible(),
                w.is_minimized(),
                w.is_maximized(),
                w.inner_size(),
            );
        });
    };
    let wait = [6.0, 2.0, 5.0, 3.0, 2.0][usize::from(*stage).min(4)];
    if !window.visible && *stage == 0 {
        *since = now;
        return;
    }
    if now - *since < wait {
        return;
    }
    match *stage {
        0 => {
            settings.to_tray = true;
            if std::env::var("SNAPERA_TEST_TRAY").is_ok_and(|v| v == "max") {
                window.set_maximized(true);
            }
        }
        1 => {
            says("before", *frames);
            window.set_minimized(true);
        }
        2 => {
            says("5 seconds in the tray", *frames);
            OPEN.store(true, Ordering::SeqCst);
        }
        3 => says("back", *frames),
        _ => {
            exit.write(AppExit::Success);
        }
    }
    *stage += 1;
    *since = now;
    *frames = 0;
}

#[cfg(windows)]
mod win {
    use std::sync::Once;
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

    use bevy::prelude::warn;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NIN_SELECT,
        NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONDATAW_0, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
        DispatchMessageW, FindWindowW, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId, HICON, IDI_APPLICATION,
        IMAGE_ICON, LR_DEFAULTCOLOR, LoadIconW, LoadImageW, MF_STRING, MSG, PostMessageW, RegisterClassW,
        RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SMTO_ABORTIFHUNG, SendMessageTimeoutW, SetForegroundWindow,
        SetMenuDefaultItem, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP,
        WM_CONTEXTMENU, WM_NULL, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{PCWSTR, w};

    use super::{Icon, OPEN, QUIT, icon, set_icon};

    const CLASS: PCWSTR = w!("SnaperaLiveTray");
    /// The icon's own messages, and what's asked of its window.
    const FROM_ICON: u32 = WM_APP + 1;
    const ADD: u32 = WM_APP + 2;
    const DROP: u32 = WM_APP + 3;
    /// From a second Snapera: is there one in the tray? And: open it.
    const ASK: u32 = WM_APP + 4;
    const OPEN_IT: u32 = WM_APP + 5;
    /// Picked with the keyboard (NIN_SELECT with NINF_KEY).
    const KEY_SELECT: u32 = NIN_SELECT + 1;

    static START: Once = Once::new();
    /// The icon's window, once there is one.
    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    /// What Windows sends when the taskbar has started again (without icons).
    static TASKBAR_IS_BACK: AtomicU32 = AtomicU32::new(0);

    fn window() -> Option<HWND> {
        let at = WINDOW.load(Ordering::SeqCst);
        (at != 0).then_some(HWND(at as _))
    }

    fn tell(message: u32) {
        if let Some(window) = window() {
            // SAFETY: a message with nothing in it, to our own window.
            let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn add() {
        set_icon(Icon::Asked);
        START.call_once(|| {
            if let Err(why) = std::thread::Builder::new().name("tray".into()).spawn(run) {
                warn!("No tray icon ({why}): the window stays on the taskbar");
                set_icon(Icon::Refused);
            }
        });
        // (Not made yet: it looks for itself once it is.)
        tell(ADD);
    }

    pub fn drop() {
        set_icon(Icon::Gone);
        tell(DROP);
    }

    /// Without waiting for the icon's own thread (Snapera is closing).
    pub fn drop_now() {
        set_icon(Icon::Gone);
        if let Some(window) = window() {
            // SAFETY: `about` lives for the call.
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &about(window)) };
        }
    }

    pub fn open_the_running_one() -> bool {
        // SAFETY: plain calls; `up` and `process` live for theirs.
        unsafe {
            let Ok(window) = FindWindowW(CLASS, PCWSTR::null()) else { return false };
            let mut up = 0_usize;
            SendMessageTimeoutW(window, ASK, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, Some(&mut up));
            if up != 1 {
                return false;
            }
            // (Only the program in front may bring another one forward:
            // passed on, or it would only blink on the taskbar.)
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            let _ = AllowSetForegroundWindow(process);
            PostMessageW(Some(window), OPEN_IT, WPARAM(0), LPARAM(0)).is_ok()
        }
    }

    /// The icon, by its window and number.
    fn about(window: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
    }

    /// Puts the icon up. `false`: Windows wouldn't have it.
    fn put_up(window: HWND) -> bool {
        // SAFETY: `it` lives for the calls; the icon is the program's own
        // (build.rs, resource 1) and stays for as long as it runs.
        unsafe {
            let own = GetModuleHandleW(None).ok().and_then(|module| {
                let number = PCWSTR(std::ptr::without_provenance::<u16>(1));
                let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
                LoadImageW(Some(module.into()), number, IMAGE_ICON, w, h, LR_DEFAULTCOLOR).ok()
            });
            let picture = own.map_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap_or_default(), |i| HICON(i.0));
            let mut it = NOTIFYICONDATAW {
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
                uCallbackMessage: FROM_ICON,
                hIcon: picture,
                Anonymous: NOTIFYICONDATAW_0 { uVersion: NOTIFYICON_VERSION_4 },
                ..about(window)
            };
            for (to, from) in it.szTip.iter_mut().zip("Snapera Live".encode_utf16()) {
                *to = from;
            }
            // (One left from before would be in the way.)
            let _ = Shell_NotifyIconW(NIM_DELETE, &it);
            Shell_NotifyIconW(NIM_ADD, &it).as_bool() && Shell_NotifyIconW(NIM_SETVERSION, &it).as_bool()
        }
    }

    /// Puts the icon up, if it's (still) wanted, and says how that went.
    fn put_up_if_wanted(window: HWND) {
        if !matches!(icon(), Icon::Asked) {
            return;
        }
        let up = put_up(window);
        if !up {
            warn!("Windows wouldn't take the tray icon: the window stays on the taskbar");
        }
        // (Not wanted any more by now: `drop`'s message is on its way.)
        if icon() == Icon::Asked {
            set_icon(if up { Icon::Up } else { Icon::Refused });
        }
    }

    fn run() {
        // SAFETY: a window of our own on this thread, and calls whose
        // pointers live for the call.
        unsafe {
            TASKBAR_IS_BACK.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::SeqCst);
            let module = GetModuleHandleW(None).unwrap_or_default();
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module.into(),
                lpszClassName: CLASS,
                ..Default::default()
            });
            // Never shown. (A plain one, not a "message-only" one: those
            // aren't told when the taskbar has started again.)
            let made = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!("Snapera Live"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None);
            let window = match made {
                Ok(window) => window,
                Err(why) => {
                    warn!("No tray icon ({why}): the window stays on the taskbar");
                    set_icon(Icon::Refused);
                    return;
                }
            };
            WINDOW.store(window.0 as isize, Ordering::SeqCst);
            put_up_if_wanted(window);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// The icon's menu, at `x`, `y` on the desktop.
    fn menu(window: HWND, x: i32, y: i32) {
        const OPEN_ITEM: usize = 1;
        const QUIT_ITEM: usize = 2;
        // SAFETY: a menu made, shown and thrown away here.
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(menu, MF_STRING, OPEN_ITEM, w!("Open Snapera"));
            let _ = AppendMenuW(menu, MF_STRING, QUIT_ITEM, w!("Quit"));
            let _ = SetMenuDefaultItem(menu, OPEN_ITEM as u32, 0);
            // (In front, or a click beside the menu wouldn't close it; and
            // the empty message after, for the same reason.)
            let _ = SetForegroundWindow(window);
            let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, x, y, None, window, None);
            let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            match picked.0 as usize {
                OPEN_ITEM => OPEN.store(true, Ordering::SeqCst),
                QUIT_ITEM => QUIT.store(true, Ordering::SeqCst),
                _ => {}
            }
        }
    }

    unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            ADD => put_up_if_wanted(window),
            DROP => {
                // SAFETY: `about` lives for the call.
                let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &about(window)) };
            }
            ASK => return LRESULT(isize::from(icon() == Icon::Up)),
            OPEN_IT => OPEN.store(true, Ordering::SeqCst),
            FROM_ICON => match lparam.0 as u32 & 0xffff {
                NIN_SELECT | KEY_SELECT => OPEN.store(true, Ordering::SeqCst),
                // (Where the pointer is, in two halves that can be negative:
                // a monitor to the left of the main one.)
                WM_CONTEXTMENU => menu(window, i32::from(wparam.0 as u16 as i16), i32::from((wparam.0 >> 16) as u16 as i16)),
                _ => {}
            },
            other if other != 0 && other == TASKBAR_IS_BACK.load(Ordering::SeqCst) => {
                if matches!(icon(), Icon::Up | Icon::Asked) {
                    set_icon(Icon::Asked);
                    put_up_if_wanted(window);
                }
            }
            // SAFETY: passed on as it came.
            _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
        LRESULT(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimizing_hides_only_with_the_setting_on() {
        assert_eq!(step(false, true, false, Icon::Gone, false), Do::Nothing);
        assert_eq!(step(true, false, false, Icon::Gone, false), Do::Nothing);
        assert_eq!(step(true, true, false, Icon::Gone, false), Do::AddIcon);
    }

    #[test]
    fn the_window_is_never_hidden_without_its_icon() {
        // Asked for, not there yet; and refused: it stays minimized as usual.
        assert_eq!(step(true, true, false, Icon::Asked, false), Do::Nothing);
        assert_eq!(step(true, true, false, Icon::Refused, false), Do::Nothing);
        assert_eq!(step(true, true, false, Icon::Up, false), Do::Hide);
        // Hidden, and the icon is lost for good: back on its own.
        assert_eq!(step(true, true, true, Icon::Refused, false), Do::Open);
        assert_eq!(step(true, true, true, Icon::Gone, false), Do::Open);
        // Being put up again after the taskbar restarted: waits for it.
        assert_eq!(step(true, true, true, Icon::Asked, false), Do::Nothing);
    }

    #[test]
    fn a_click_on_the_icon_brings_the_window_back() {
        assert_eq!(step(true, true, true, Icon::Up, false), Do::Nothing);
        assert_eq!(step(true, true, true, Icon::Up, true), Do::Open);
        // Also when the setting was switched off meanwhile.
        assert_eq!(step(false, true, true, Icon::Up, true), Do::Open);
    }

    #[test]
    fn no_icon_is_left_while_the_window_shows() {
        assert_eq!(step(true, false, false, Icon::Up, false), Do::DropIcon);
        // Put back quickly, before the icon was up.
        assert_eq!(step(true, false, false, Icon::Asked, false), Do::DropIcon);
        // Refused last time: tried again at the next minimizing.
        assert_eq!(step(true, false, false, Icon::Refused, false), Do::DropIcon);
        // Switched off while minimized the usual way.
        assert_eq!(step(false, true, false, Icon::Up, false), Do::DropIcon);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((follow, leave, try_it));
    }
}
