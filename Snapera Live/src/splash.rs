//! The splash screen: the Snapera Live art, a progress bar and what's
//! loading, shown the moment the program starts (Windows).
//!
//! It's a plain window of its own, on its own thread, drawn without the
//! graphics card, so it's up before Bevy, the renderer, the camera or the
//! avatar. The main window stays hidden until the avatar and its props have
//! loaded (or [`SHOW_ANYWAY_AFTER`]), then appears as the splash closes.

use std::sync::Mutex;
use std::time::Duration;

use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// The art: 1920×1080, made from the "Snapera Live splash art" design.
#[cfg(windows)]
static ART: &[u8] = include_bytes!("../../assets/icon/snapera-splash.png");
#[cfg(windows)]
static FONT: &[u8] = include_bytes!("../../assets/fonts/Manrope-Medium.ttf");

/// The main window appears after this even if something is still loading.
pub const SHOW_ANYWAY_AFTER: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq)]
struct Status {
    text: String,
    /// 0 to 1.
    fraction: f32,
    close: bool,
}

static STATUS: Mutex<Option<Status>> = Mutex::new(None);

fn set(f: impl FnOnce(&mut Status)) {
    if let Ok(mut s) = STATUS.lock()
        && let Some(status) = s.as_mut()
    {
        f(status);
    }
}

/// Puts the splash up (once), on the monitor the window was last on (`over`),
/// or the main one. Does nothing where there's no splash.
pub fn show(over: Option<crate::settings::WindowPlace>) {
    if let Ok(mut s) = STATUS.lock() {
        if s.is_some() {
            return;
        }
        *s = Some(Status { text: "Starting…".into(), fraction: 0.02, close: false });
    }
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new().name("splash".into()).spawn(move || win::run(over));
    }
    #[cfg(not(windows))]
    let _ = over;
}

/// What's loading now, and how far along (0 to 1) the whole start is.
pub fn stage(text: &str, fraction: f32) {
    set(|s| {
        if s.text != text {
            s.text = text.to_owned();
        }
        // The bar never goes back.
        s.fraction = s.fraction.max(fraction.clamp(0.0, 1.0));
    });
}

/// Takes the splash down.
pub fn close() {
    set(|s| {
        s.fraction = 1.0;
        s.close = true;
    });
}

fn shown() -> bool {
    STATUS.lock().map(|s| s.as_ref().is_some_and(|s| !s.close)).unwrap_or(false)
}

/// Whether the main window starts hidden (it does while a splash is up).
pub fn hide_main_window() -> bool {
    shown()
}

/// What's loading in the app, as the splash says it, and how far along.
/// `None`: done, the main window can show.
pub fn loading_stage(avatar_loading: bool, props: Option<(usize, usize)>, frames: u32) -> Option<(String, f32)> {
    if frames < 3 {
        return Some(("Starting the graphics…".into(), 0.45));
    }
    if avatar_loading {
        return Some(("Loading your avatar…".into(), 0.6));
    }
    if let Some((waiting, total)) = props {
        let done = total.saturating_sub(waiting);
        let part = if total == 0 { 1.0 } else { done as f32 / total as f32 };
        return Some((format!("Loading props ({done} of {total})…"), 0.75 + 0.2 * part));
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn follow_loading(
    frames: Res<FrameCount>,
    time: Res<Time<Real>>,
    settings: Res<crate::persist::AppSettings>,
    bones: Res<crate::rig::AvatarBones>,
    scene: Res<crate::props::SceneLoading>,
    failed: Res<crate::avatar::AvatarFailed>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    // An avatar file that couldn't be read is done loading too: waited for,
    // the window stayed hidden the full half minute.
    let avatar_loading = !settings.0.avatar.file.is_empty()
        && bones.by_name.is_empty()
        && failed.0.is_none()
        && crate::avatar::asset_file_path(&settings.0.avatar.file).exists();
    let props = scene.holding().then_some((scene.waiting, scene.total));
    let stage_now = loading_stage(avatar_loading, props, frames.0);
    let late = time.elapsed() > SHOW_ANYWAY_AFTER;
    match stage_now {
        Some((text, fraction)) if !late => stage(&text, fraction),
        _ => {
            *done = true;
            if late {
                warn!("Showing the window after {} s, though it's still loading", SHOW_ANYWAY_AFTER.as_secs());
            } else {
                info!("Loaded: showing the window after {:.1} s", time.elapsed_secs());
            }
            for mut window in &mut windows {
                window.visible = true;
            }
            close();
        }
    }
}

pub struct SplashPlugin;

impl Plugin for SplashPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, follow_loading);
    }
}

#[cfg(windows)]
mod win {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        AddFontMemResourceEx, BI_RGB, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromRect, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CLEARTYPE_QUALITY,
        CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, EndPaint, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
        SelectObject, SetBkMode, SetTextAlign, SetTextColor, TA_LEFT, TA_RIGHT, TA_TOP, TRANSPARENT, TextOutW,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI,
        SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IDC_ARROW,
        LoadCursorW, LoadIconW, MSG, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage,
        WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::w;

    use super::STATUS;

    /// The art's own size, in the design's units (the PNG is twice this).
    const DESIGN: (f32, f32) = (960.0, 540.0);

    struct Painter {
        width: i32,
        height: i32,
        scale: f32,
        /// The art at window size, BGRA, top row first.
        base: Vec<u8>,
        /// The bar as drawn (it eases toward the real progress).
        shown: f32,
        text: String,
        font: HFONT,
        small: HFONT,
    }

    thread_local! {
        static PAINTER: RefCell<Option<Painter>> = const { RefCell::new(None) };
    }

    pub fn run(over: Option<crate::settings::WindowPlace>) {
        // SAFETY: plain Win32 calls on this thread's own window; every
        // pointer handed over lives for the call.
        unsafe {
            // Sharp on high-DPI screens. (Bevy's window asks for the same
            // later; a second ask is refused, harmlessly.)
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            // (No place known yet, or one that's on no monitor now: the
            // main one, which has its corner at 0, 0.)
            let place = over.map_or(RECT { left: 0, top: 0, right: 1, bottom: 1 }, |w| RECT {
                left: w.x,
                top: w.y,
                right: w.x + w.width as i32,
                bottom: w.y + w.height as i32,
            });
            let monitor = MonitorFromRect(&place, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return;
            }
            let screen = info.rcMonitor;
            let (mut dpi, mut dpi_y) = (0, 0);
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).is_err() || dpi == 0 {
                dpi = GetDpiForSystem();
            }
            let scale = dpi as f32 / 96.0;
            let (screen_w, screen_h) = ((screen.right - screen.left) as f32, (screen.bottom - screen.top) as f32);
            let mut width = DESIGN.0 * scale;
            let fit = (screen_w * 0.6 / width).min(screen_h * 0.6 / (DESIGN.1 * scale)).min(1.0);
            width *= fit;
            let scale = scale * fit;
            let height = DESIGN.1 * scale;
            let (width, height) = (width.round() as i32, height.round() as i32);

            let Ok(art) = image::load_from_memory_with_format(super::ART, image::ImageFormat::Png) else { return };
            let art = image::imageops::resize(&art.to_rgba8(), width as u32, height as u32, image::imageops::FilterType::Triangle);
            let mut base = art.into_raw();
            for px in base.as_chunks_mut::<4>().0 {
                px.swap(0, 2); // RGBA to BGRA
            }

            let fonts = 0u32;
            let _ = AddFontMemResourceEx(super::FONT.as_ptr().cast(), super::FONT.len() as u32, None, &fonts);
            let font = |px: f32| {
                CreateFontW(
                    -(px * scale).round() as i32,
                    0,
                    0,
                    0,
                    500,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    0,
                    w!("Manrope"),
                )
            };
            let shown = STATUS.lock().ok().and_then(|s| s.as_ref().map(|s| s.fraction)).unwrap_or(0.0);
            PAINTER.with(|p| {
                *p.borrow_mut() = Some(Painter {
                    width,
                    height,
                    scale,
                    base,
                    shown,
                    text: String::new(),
                    font: font(13.0),
                    small: font(11.5),
                })
            });

            let Ok(module) = GetModuleHandleW(None) else { return };
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module.into(),
                lpszClassName: w!("SnaperaLiveSplash"),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                // The app icon built into the exe (build.rs, resource 1), so
                // the taskbar shows it while the splash is up.
                hIcon: LoadIconW(Some(module.into()), windows::core::PCWSTR(std::ptr::without_provenance::<u16>(1))).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassW(&class);
            let Ok(hwnd) = CreateWindowExW(
                // (Started for a test, it leaves the keyboard where it is.)
                if crate::devshot::testing() { WS_EX_APPWINDOW | WS_EX_NOACTIVATE } else { WS_EX_APPWINDOW },
                w!("SnaperaLiveSplash"),
                w!("Snapera Live"),
                WS_POPUP | WS_VISIBLE,
                screen.left + ((screen_w as i32) - width) / 2,
                screen.top + ((screen_h as i32) - height) / 2,
                width,
                height,
                None,
                None,
                Some(module.into()),
                None,
            ) else {
                return;
            };
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const round).cast(),
                std::mem::size_of_val(&round) as u32,
            );
            SetTimer(Some(hwnd), 1, 16, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: called by Windows on this thread, with its own arguments.
        unsafe {
            match msg {
                WM_TIMER => {
                    let status = STATUS.lock().ok().and_then(|s| s.clone());
                    let Some(status) = status else { return LRESULT(0) };
                    if status.close {
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }
                    PAINTER.with(|p| {
                        if let Some(p) = p.borrow_mut().as_mut() {
                            // Ease toward the real progress, creeping on a
                            // little while a step takes its time.
                            let target = status.fraction;
                            p.shown += (target - p.shown) * 0.12;
                            p.shown = p.shown.min(1.0);
                            p.text = status.text;
                        }
                    });
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    LRESULT(0)
                }
                WM_ERASEBKGND => LRESULT(1),
                WM_PAINT => {
                    PAINTER.with(|p| {
                        if let Some(p) = p.borrow().as_ref() {
                            paint(hwnd, p);
                        }
                    });
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    }

    /// The frame: the art, the bar over it, then the words.
    unsafe fn paint(hwnd: HWND, p: &Painter) {
        // SAFETY: see `run`; the DIB's memory is `width * height * 4`
        // bytes, as asked for.
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mem = CreateCompatibleDC(Some(hdc));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: p.width,
                    biHeight: -p.height, // top row first
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            if let Ok(bitmap) = CreateDIBSection(Some(hdc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), p.base.len());
                pixels.copy_from_slice(&p.base);
                draw_bar(pixels, p);
                let old = SelectObject(mem, bitmap.into());
                let s = p.scale;
                SetBkMode(mem, TRANSPARENT);
                let left = (100.0 * s) as i32;
                let right = (860.0 * s) as i32;
                let text_y = (446.0 * s) as i32;
                SelectObject(mem, p.font.into());
                SetTextColor(mem, COLORREF(0x00B2_A3A3)); // #A3A3B2
                SetTextAlign(mem, TA_LEFT | TA_TOP);
                let words: Vec<u16> = p.text.encode_utf16().collect();
                let _ = TextOutW(mem, left, text_y, &words);
                SelectObject(mem, p.small.into());
                SetTextColor(mem, COLORREF(0x007E_6E6E)); // #6E6E7E
                SetTextAlign(mem, TA_RIGHT | TA_TOP);
                let version: Vec<u16> = format!("v{}", crate::VERSION).encode_utf16().collect();
                let _ = TextOutW(mem, right, text_y + (1.5 * s) as i32, &version);
                let _ = BitBlt(hdc, 0, 0, p.width, p.height, Some(mem), 0, 0, SRCCOPY);
                SelectObject(mem, old);
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(mem);
            let _ = EndPaint(hwnd, &ps);
        }
    }

    /// The bar: a faint track and the orange-to-pink fill, as in the art.
    fn draw_bar(pixels: &mut [u8], p: &Painter) {
        let s = p.scale;
        let (x0, x1) = ((100.0 * s) as i32, (860.0 * s) as i32);
        let y0 = (472.0 * s) as i32;
        let thick = (4.0 * s).round().max(3.0) as i32;
        let fill_to = x0 + ((x1 - x0) as f32 * p.shown) as i32;
        let (from, to) = ([0x5E, 0xA2, 0xFF], [0x6E, 0x4F, 0xFF]); // BGR of #FFA25E, #FF4F6E
        for y in y0..(y0 + thick).min(p.height) {
            for x in x0.max(0)..x1.min(p.width) {
                let i = ((y * p.width + x) * 4) as usize;
                let px = &mut pixels[i..i + 3];
                if x < fill_to {
                    let t = (x - x0) as f32 / (x1 - x0).max(1) as f32;
                    for c in 0..3 {
                        px[c] = (from[c] as f32 + (to[c] as f32 - from[c] as f32) * t) as u8;
                    }
                } else {
                    for c in px.iter_mut() {
                        *c = (*c as f32 + (255.0 - *c as f32) * 0.10) as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_loading_until_it_is_all_there() {
        assert_eq!(loading_stage(true, None, 1).map(|s| s.0), Some("Starting the graphics…".into()));
        assert_eq!(loading_stage(true, None, 10).map(|s| s.0), Some("Loading your avatar…".into()));
        let (text, fraction) = loading_stage(false, Some((3, 7)), 10).unwrap();
        assert_eq!(text, "Loading props (4 of 7)…");
        assert!(fraction > 0.75 && fraction < 0.95);
        assert_eq!(loading_stage(false, None, 10), None, "no avatar loading, no props: ready");
    }

    #[test]
    fn the_bar_never_goes_back() {
        show(None);
        stage("A", 0.5);
        stage("B", 0.3);
        let s = STATUS.lock().unwrap().clone().unwrap();
        assert_eq!((s.text.as_str(), s.fraction), ("B", 0.5));
        close();
        assert!(!hide_main_window());
    }
}
