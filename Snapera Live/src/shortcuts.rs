//! Triggers set off from the keyboard and from other programs.
//!
//! - **Keys**: a trigger whose "when" is a key ("Ctrl+Shift+1", "F13") goes
//!   when that key is pressed, whichever program has the keyboard: the
//!   keys' state is asked of Windows every frame (`GetAsyncKeyState`), so
//!   nothing is taken from the other program.
//! - **From outside** (Settings, off until switched on): a tiny web server
//!   on this computer only (`127.0.0.1:47633`). Opening
//!   `http://127.0.0.1:47633/trigger/<a trigger's name>` sets that trigger
//!   off, whatever its "when" is: what a Stream Deck's "open a website"
//!   button, a script or a browser bookmark can do.
//!
//! Both only put an event in [`StreamEvents`]; `triggers` does the rest.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::persist::AppSettings;
use crate::triggers::{Direct, StreamEvent, StreamEvents, When};

/// Where the web server listens.
pub const API_PORT: u16 = 47633;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct ControlSettings {
    /// Other programs on this computer may set triggers off.
    pub api: bool,
    /// Stream Deck buttons (the Snapera plugin, see `streamdeck`): the
    /// same address, on by itself.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stream_deck: bool,
}

impl ControlSettings {
    /// Whether the address is to be listened on.
    pub fn listening(&self) -> bool {
        self.api || self.stream_deck
    }
}

/// What `/status` answers (JSON), kept up to date by `keep_status` while
/// the address is listened on.
static STATUS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// What there is to pick from by name, and what's on: for the Stream Deck
/// plugin's lists and lit buttons.
pub(crate) fn status_json(settings: &crate::settings::Settings, library: &crate::library::Library, animations: &[(String, String)], parts: &crate::parts::AvatarParts) -> String {
    use serde_json::json;
    let shown = |name: &str| crate::translate::shown(name);
    let named = |list: &[crate::ui::panel::LibraryEntry]| list.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    let mut triggers: Vec<String> = settings.triggers.iter().filter(|t| t.enabled).map(|t| t.name.trim().to_owned()).filter(|n| !n.is_empty()).collect();
    triggers.dedup();
    let own = parts.file == settings.avatar.file;
    let switches: Vec<_> = if own {
        parts
            .toggles
            .iter()
            .map(|t| json!({ "name": t.name, "shown": shown(&t.name), "on": settings.avatar.toggles.get(&t.name).copied().unwrap_or(t.starts_on) }))
            .collect()
    } else {
        Vec::new()
    };
    let pieces: Vec<_> = if own {
        parts
            .parts
            .iter()
            .map(|(n, at_first)| json!({ "name": n, "shown": shown(n), "on": settings.avatar.parts.get(n).copied().unwrap_or(*at_first) }))
            .collect()
    } else {
        Vec::new()
    };
    json!({
        "app": "Snapera Live",
        "version": crate::VERSION,
        "avatar": crate::settings::avatar_key(&settings.avatar.file),
        "scene": settings.scene.name,
        "triggers": triggers,
        "scenes": named(library.scenes_of(&settings.avatar.file)),
        "props": settings.props.iter().map(|p| json!({ "name": p.name, "on": p.visible })).collect::<Vec<_>>(),
        "animations": animations.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>(),
        "avatars": library.avatars.iter().map(|e| e.name.clone()).collect::<Vec<_>>(),
        "switches": switches,
        "pieces": pieces,
    })
    .to_string()
}

/// Keeps `/status` up to date, a few times a second, while it can be asked.
fn keep_status(
    settings: Res<AppSettings>,
    library: Res<crate::library::Library>,
    clips: Res<crate::animation::Clips>,
    time: Res<Time<Real>>,
    mut last: Local<f64>,
) {
    let now = time.elapsed_secs_f64();
    if !settings.control.listening() || now - *last < 0.3 {
        return;
    }
    *last = now;
    let parts = crate::parts::current();
    let text = status_json(&settings, &library, &clips.list, &parts);
    *STATUS.lock().unwrap_or_else(|p| p.into_inner()) = text;
}

/// A key with the keys held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Windows' number for the key (a "virtual key").
    pub key: u16,
}

/// Reads a key as written: "F5", "ctrl+shift+1", "Alt + Numpad 3". Letters,
/// digits, F1 to F24 and the number pad's digits, with Ctrl, Shift and Alt.
pub fn parse_key(text: &str) -> Option<Combo> {
    let mut combo = Combo { ctrl: false, shift: false, alt: false, key: 0 };
    for part in text.split('+') {
        let part: String = part.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        match part.as_str() {
            "" => return None,
            "ctrl" | "control" => combo.ctrl = true,
            "shift" => combo.shift = true,
            "alt" => combo.alt = true,
            key => {
                if combo.key != 0 {
                    return None;
                }
                combo.key = key_number(key)?;
            }
        }
    }
    (combo.key != 0).then_some(combo)
}

fn key_number(key: &str) -> Option<u16> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return match c {
            'a'..='z' => Some(0x41 + (c as u16 - 'a' as u16)),
            '0'..='9' => Some(0x30 + (c as u16 - '0' as u16)),
            _ => None,
        };
    }
    if let Some(n) = key.strip_prefix("numpad").or(key.strip_prefix("num")) {
        return n.parse::<u16>().ok().filter(|n| *n <= 9).map(|n| 0x60 + n);
    }
    if let Some(n) = key.strip_prefix('f') {
        return n.parse::<u16>().ok().filter(|n| (1..=24).contains(n)).map(|n| 0x70 + n - 1);
    }
    None
}

/// The key written one way ("Ctrl+Shift+F5"), or nothing if it isn't one.
pub fn key_name(text: &str) -> Option<String> {
    let combo = parse_key(text)?;
    let key = match combo.key {
        k @ 0x41..=0x5A => char::from(b'A' + (k - 0x41) as u8).to_string(),
        k @ 0x30..=0x39 => char::from(b'0' + (k - 0x30) as u8).to_string(),
        k @ 0x60..=0x69 => format!("Numpad{}", k - 0x60),
        k => format!("F{}", k - 0x70 + 1),
    };
    let mut parts = Vec::new();
    for (held, name) in [(combo.ctrl, "Ctrl"), (combo.shift, "Shift"), (combo.alt, "Alt")] {
        if held {
            parts.push(name.to_owned());
        }
    }
    parts.push(key);
    Some(parts.join("+"))
}

/// When the key recorder was last open, in milliseconds since the app
/// started (keys pressed for it aren't shortcuts).
static RECORDING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn clock() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1000
}

/// The key recorder is open (said every frame it is).
pub fn recording_now() {
    RECORDING.store(clock(), Ordering::Relaxed);
}

/// Whether a key is being recorded: Snapera's own keys and the triggers'
/// stay quiet meanwhile.
pub fn recording() -> bool {
    clock().saturating_sub(RECORDING.load(Ordering::Relaxed)) < 300
}

/// The key held right now, as a trigger's key is written ("Ctrl+Shift+F5",
/// "Numpad3"), once one that isn't Ctrl, Shift or Alt is down.
pub fn held_now() -> Option<String> {
    let key = (0x30..=0x39u16).chain(0x41..=0x5A).chain(0x60..=0x69).chain(0x70..=0x87).find(|k| down(*k))?;
    let mut text = String::new();
    for (code, name) in [(0x11u16, "Ctrl+"), (0x10, "Shift+"), (0x12, "Alt+")] {
        if down(code) {
            text.push_str(name);
        }
    }
    let name = match key {
        k @ 0x60..=0x69 => format!("Numpad{}", k - 0x60),
        k @ 0x70..=0x87 => format!("F{}", k - 0x70 + 1),
        k => char::from(k as u8).to_string(),
    };
    key_name(&(text + &name))
}

/// What's risky about a key, if anything: one Snapera uses itself, or a
/// letter or digit alone.
pub fn key_warning(key: &str) -> Option<String> {
    let combo = parse_key(key)?;
    let name = key_name(key)?;
    let own = match name.as_str() {
        "F1" => Some("hides and shows the controls"),
        "H" => Some("shows the list of keys"),
        "T" => Some("switches tracking on and off"),
        "C" => Some("recalibrates"),
        "R" => Some("turns the avatar around"),
        "Ctrl+Z" | "Ctrl+Shift+Z" | "Ctrl+Y" => Some("is undo and redo"),
        _ => None,
    };
    if let Some(own) = own {
        return Some(format!("{name} already {own} in Snapera: both will happen."));
    }
    typed_too(combo).then(|| {
        format!("{name} alone is a key you type and games use: the trigger goes every time it's pressed, in any program. Hold Ctrl or Alt with it, or use an F key.")
    })
}

/// A letter or digit alone: also what typing makes.
fn typed_too(combo: Combo) -> bool {
    !combo.ctrl && !combo.alt && (0x30..=0x5A).contains(&combo.key)
}

#[cfg(windows)]
fn down(key: u16) -> bool {
    // SAFETY: asks Windows for a key's state; any number is allowed.
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(i32::from(key)) < 0 }
}

#[cfg(not(windows))]
fn down(_key: u16) -> bool {
    false
}

/// Whether exactly this is held: the key, and Ctrl, Shift and Alt as it
/// says (so "1" doesn't go with Ctrl+1).
fn held(combo: Combo, down: impl Fn(u16) -> bool) -> bool {
    const SHIFT: u16 = 0x10;
    const CTRL: u16 = 0x11;
    const ALT: u16 = 0x12;
    down(combo.key) && down(CTRL) == combo.ctrl && down(SHIFT) == combo.shift && down(ALT) == combo.alt
}

/// Sets off the triggers whose key was just pressed.
fn watch_keys(settings: Res<AppSettings>, events: Res<StreamEvents>, typing: Option<Res<crate::ui::Typing>>, mut were_down: Local<HashSet<String>>) {
    let typing = typing.is_some_and(|t| t.0);
    let recording = recording();
    let mut now_down = HashSet::new();
    for trigger in settings.triggers.iter().filter(|t| t.enabled) {
        let When::Shortcut { key } = &trigger.when else { continue };
        let (Some(combo), Some(name)) = (parse_key(key.as_str()), key_name(key.as_str())) else { continue };
        // (A plain letter typed into one of Snapera's own boxes is typing.)
        if typing && typed_too(combo) {
            continue;
        }
        if held(combo, down) && now_down.insert(name.clone()) && !were_down.contains(&name) && !recording {
            events.push(StreamEvent::Shortcut { key: name });
        }
    }
    *were_down = now_down;
}

/// What a request for a path does: the event to send, and the answer.
pub(crate) fn answer(path: &str) -> (Option<StreamEvent>, String) {
    let path = path.split('?').next().unwrap_or("");
    if path == "/status" {
        let status = STATUS.lock().unwrap_or_else(|p| p.into_inner()).clone();
        return (None, if status.is_empty() { "{}".to_owned() } else { status });
    }
    if let Some(name) = path.strip_prefix("/trigger/").map(decode)
        && !name.trim().is_empty()
    {
        let said = format!("Sent to Snapera: trigger \"{}\"\n", name.trim());
        return (Some(StreamEvent::Remote { name: name.trim().to_owned() }), said);
    }
    // "/prop/Mug/hide": one thing, by name, with no trigger.
    for what in Direct::ALL {
        let Some(rest) = path.strip_prefix('/').and_then(|p| p.strip_prefix(what.word())).and_then(|p| p.strip_prefix('/')) else {
            continue;
        };
        let (name, on) = match rest.rsplit_once('/') {
            Some((name, last)) => match last.to_ascii_lowercase().as_str() {
                "on" | "show" => (name, Some(true)),
                "off" | "hide" => (name, Some(false)),
                "toggle" | "" => (name, None),
                _ => (rest, None),
            },
            None => (rest, None),
        };
        let name = decode(name).trim().to_owned();
        if name.is_empty() {
            break;
        }
        let event = StreamEvent::Direct { what, name, on };
        let said = format!("Sent to Snapera: {}\n", event.describe().trim_end_matches(" asked for from outside"));
        return (Some(event), said);
    }
    (None, HELP.to_owned())
}

/// What the address answers when it isn't asked for anything it knows.
const HELP: &str = "Snapera Live. Spaces as %20.
/trigger/<name>    sets off the triggers of that name
/scene/<name>      loads one of this avatar's scenes
/pose/<name>       takes a scene's pose
/prop/<name>       shows or hides a prop of the scene (add /show or /hide to choose)
/animation/<name>  plays an animation once
/avatar/<name>     switches to an avatar
/switch/<name>     turns one of the avatar's switches on or off (add /on or /off)
/piece/<name>      shows or hides one of the avatar's pieces (add /show or /hide)
/status            what there is to pick from, and what's on (JSON)
";

/// A web address's "%20" and "+" back into what they stand for.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
        match (bytes[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(a), Some(b)) => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            (b'+', ..) => {
                out.push(b' ');
                i += 1;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The web server's thread, while it runs.
#[derive(Resource, Default)]
struct Server(Option<Arc<AtomicBool>>);

/// Whether the server couldn't start (its port is taken), for the panel.
#[derive(Resource, Default)]
pub struct ServerProblem(pub Option<String>);

/// Whether a request comes from a website open in a browser. Programs, a
/// Stream Deck, an address typed in, and pages on this PC (OBS calls its
/// local files "http://absolute") may set things off; any website someone
/// happens to visit may not, nor read what's in their library. Browsers say
/// which it is.
fn from_a_website(request: &str) -> bool {
    let header = |name: &str| {
        request.lines().skip(1).take_while(|line| !line.is_empty()).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim().to_ascii_lowercase())
        })
    };
    match header("origin") {
        Some(origin) => origin.strip_prefix("http").is_some_and(|rest| {
            let host = rest.trim_start_matches('s').trim_start_matches("://");
            let host = if host.starts_with('[') { host.split_inclusive(']').next() } else { host.split(':').next() };
            !matches!(host, Some("localhost" | "127.0.0.1" | "[::1]" | "absolute"))
        }),
        // (Pictures and links on a page come without that.)
        None => matches!(header("sec-fetch-site").as_deref(), Some("cross-site" | "same-site")),
    }
}

fn serve(listener: TcpListener, events: StreamEvents, run: Arc<AtomicBool>) {
    let _ = listener.set_nonblocking(true);
    while run.load(Ordering::Relaxed) {
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(40));
            continue;
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let mut buffer = [0u8; 2048];
        let read = stream.read(&mut buffer).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]);
        // "GET /trigger/Wave HTTP/1.1"
        let mut words = request.split_whitespace();
        let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or("/"));
        if from_a_website(&request) {
            let said = "Snapera doesn't take this from websites.\n";
            let _ = write!(stream, "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len());
            continue;
        }
        let (event, said) = if matches!(method, "GET" | "POST") { answer(path) } else { (None, "Only GET and POST.\n".to_owned()) };
        if let Some(event) = event {
            events.push(event);
        }
        // (Pages that may ask may read the answer too.)
        let kind = if said.starts_with('{') { "application/json" } else { "text/plain" };
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {kind}; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}",
            said.len()
        );
    }
}

/// Starts and stops the web server with its switch.
fn run_server(settings: Res<AppSettings>, events: Res<StreamEvents>, mut server: ResMut<Server>, mut problem: ResMut<ServerProblem>) {
    let wanted = settings.control.listening();
    if wanted == server.0.is_some() {
        return;
    }
    if let Some(run) = server.0.take() {
        run.store(false, Ordering::Relaxed);
        return;
    }
    if problem.0.is_some() {
        // (Tried, and it couldn't: again when the switch is flipped.)
        return;
    }
    match TcpListener::bind(("127.0.0.1", API_PORT)) {
        Ok(listener) => {
            let run = Arc::new(AtomicBool::new(true));
            let (events, flag) = (events.clone(), run.clone());
            let started = std::thread::Builder::new().name("control-api".into()).spawn(move || serve(listener, events, flag));
            if started.is_ok() {
                info!("Triggers can be set off from http://127.0.0.1:{API_PORT}/trigger/<name>");
                server.0 = Some(run);
            }
        }
        Err(e) => {
            warn!("Couldn't listen on port {API_PORT}: {e}");
            problem.0 = Some(format!("Couldn't start: port {API_PORT} is in use by another program ({e})"));
        }
    }
}

/// Forgets a failed start once the switch is off, so on tries again.
fn forget_problem(settings: Res<AppSettings>, mut problem: ResMut<ServerProblem>) {
    if !settings.control.listening() && problem.0.is_some() {
        problem.0 = None;
    }
}

pub struct ShortcutsPlugin;

impl Plugin for ShortcutsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Server>()
            .init_resource::<ServerProblem>()
            .add_systems(Update, (watch_keys, forget_problem, run_server, keep_status).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_keys_as_written() {
        assert_eq!(parse_key("F5"), Some(Combo { ctrl: false, shift: false, alt: false, key: 0x74 }));
        assert_eq!(parse_key(" ctrl + Shift+1 "), Some(Combo { ctrl: true, shift: true, alt: false, key: 0x31 }));
        assert_eq!(parse_key("Alt+Numpad 3").map(|c| c.key), Some(0x63));
        assert_eq!(parse_key("control+k").map(|c| (c.ctrl, c.key)), Some((true, 0x4B)));
        assert_eq!(parse_key("F24").map(|c| c.key), Some(0x87));
        // Not keys: nothing, only held keys, two keys, an unknown one.
        for bad in ["", "Ctrl", "Ctrl+", "A+B", "F25", "F0", "Numpad12", "Enter", "é"] {
            assert_eq!(parse_key(bad), None, "{bad}");
        }
        assert_eq!(key_name("shift + ctrl + f5").as_deref(), Some("Ctrl+Shift+F5"));
        assert_eq!(key_name("num7").as_deref(), Some("Numpad7"));
        assert_eq!(key_name("q").as_deref(), Some("Q"));
        assert_eq!(key_name("nope"), None);
    }

    #[test]
    fn a_key_goes_only_with_its_own_held_keys() {
        let combo = parse_key("Ctrl+1").unwrap();
        let pressed = |keys: &'static [u16]| move |k: u16| keys.contains(&k);
        assert!(held(combo, pressed(&[0x31, 0x11])));
        assert!(!held(combo, pressed(&[0x31])));
        assert!(!held(combo, pressed(&[0x31, 0x11, 0x10])));
        assert!(held(parse_key("1").unwrap(), pressed(&[0x31])));
        assert!(!held(parse_key("1").unwrap(), pressed(&[0x31, 0x11])));
        assert!(typed_too(parse_key("Shift+A").unwrap()) && !typed_too(parse_key("Ctrl+A").unwrap()) && !typed_too(parse_key("F5").unwrap()));
    }

    #[test]
    fn answers_direct_requests() {
        let direct = |path: &str| answer(path).0;
        let ask = |what, name: &str, on| Some(StreamEvent::Direct { what, name: name.into(), on });
        assert_eq!(direct("/scene/Couch%20time"), ask(Direct::Scene, "Couch time", None));
        assert_eq!(direct("/pose/Desk?x=1"), ask(Direct::Pose, "Desk", None));
        assert_eq!(direct("/prop/Mug/hide"), ask(Direct::Prop, "Mug", Some(false)));
        assert_eq!(direct("/prop/Mug/SHOW"), ask(Direct::Prop, "Mug", Some(true)));
        assert_eq!(direct("/prop/Mug"), ask(Direct::Prop, "Mug", None));
        assert_eq!(direct("/prop/Mug/toggle"), ask(Direct::Prop, "Mug", None));
        assert_eq!(direct("/switch/Hat+off/on"), ask(Direct::Switch, "Hat off", Some(true)));
        assert_eq!(direct("/piece/Hat/off"), ask(Direct::Piece, "Hat", Some(false)));
        assert_eq!(direct("/animation/Wave"), ask(Direct::Animation, "Wave", None));
        assert_eq!(direct("/avatar/Potato"), ask(Direct::Avatar, "Potato", None));
        // Japanese names, as a browser sends them.
        assert_eq!(direct("/switch/%E5%B8%BD%E5%AD%90"), ask(Direct::Switch, "帽子", None));
        // A name with a slash keeps it when the last part isn't on or off.
        assert_eq!(direct("/prop/AC/DC"), ask(Direct::Prop, "AC/DC", None));
        for nothing in ["/scene/", "/scene/%20", "/scenes/Desk", "/propeller/x", "/"] {
            let (event, said) = answer(nothing);
            assert_eq!(event, None, "{nothing}");
            assert!(said.contains("/scene/<name>"));
        }
        assert!(answer("/prop/Mug/hide").1.contains("prop \"Mug\" off"));
    }

    #[test]
    fn status_lists_what_there_is() {
        use crate::ui::panel::LibraryEntry;
        let mut settings = crate::settings::Settings::default();
        settings.avatar.file = "avatars/Potato.vrm".into();
        settings.props.push(crate::settings::PropSettings { name: "Mug".into(), visible: false, ..Default::default() });
        settings.triggers.push(crate::triggers::Trigger { name: "Wave".into(), ..Default::default() });
        settings.avatar.toggles.insert("帽子オフ".into(), true);
        let mut library = crate::library::Library::default();
        library.avatars.push(LibraryEntry { file: "avatars/Potato.vrm".into(), name: "Potato".into(), size_kb: 1 });
        library.scenes.insert("Potato".into(), vec![LibraryEntry { file: "scenes/Potato/Desk.json".into(), name: "Desk".into(), size_kb: 1 }]);
        let parts = crate::parts::AvatarParts {
            file: "avatars/Potato.vrm".into(),
            parts: vec![("Hat".into(), true)],
            toggles: vec![crate::parts::Toggle { name: "帽子オフ".into(), group: String::new(), starts_on: false, on: Default::default(), off: Default::default() }],
        };
        let text = status_json(&settings, &library, &[("animations/Wave.vrma".into(), "Wave".into())], &parts);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["avatar"], "Potato");
        assert_eq!(v["triggers"], serde_json::json!(["Wave"]));
        assert_eq!(v["scenes"], serde_json::json!(["Desk"]));
        assert_eq!(v["props"], serde_json::json!([{ "name": "Mug", "on": false }]));
        assert_eq!(v["animations"], serde_json::json!(["Wave"]));
        assert_eq!(v["switches"][0]["name"], "帽子オフ");
        assert_eq!(v["switches"][0]["on"], true);
        assert_eq!(v["pieces"][0]["on"], true);
        // Another avatar's switches aren't listed as this one's.
        settings.avatar.file = "avatars/Other.vrm".into();
        let v: serde_json::Value = serde_json::from_str(&status_json(&settings, &library, &[], &parts)).unwrap();
        assert_eq!(v["switches"], serde_json::json!([]));
        // Asked for, it's answered as it was last kept.
        *STATUS.lock().unwrap() = text.clone();
        assert_eq!(answer("/status"), (None, text));
    }

    #[test]
    fn answers_requests() {
        let (event, said) = answer("/trigger/Wave%20hello?x=1");
        assert_eq!(event, Some(StreamEvent::Remote { name: "Wave hello".into() }));
        assert!(said.contains("Wave hello"));
        assert_eq!(answer("/trigger/a+b").0, Some(StreamEvent::Remote { name: "a b".into() }));
        for other in ["/", "/trigger/", "/trigger/%20", "/favicon.ico"] {
            assert_eq!(answer(other).0, None, "{other}");
        }
    }

    #[test]
    fn websites_are_turned_away_and_programs_arent() {
        let asked = |headers: &str| from_a_website(&format!("GET /trigger/Wave HTTP/1.1\r\nHost: 127.0.0.1:47633\r\n{headers}\r\n"));
        // A program, an address typed into a browser, a Stream Deck's page,
        // pages on this PC and in OBS.
        for fine in ["", "Sec-Fetch-Site: none\r\n", "Origin: null\r\nSec-Fetch-Site: cross-site\r\n", "Origin: file://\r\n", "Origin: http://localhost:8080\r\n", "Origin: http://127.0.0.1\r\n", "Origin: http://[::1]:3000\r\n", "origin: http://absolute\r\n"] {
            assert!(!asked(fine), "{fine}");
        }
        for site in ["Origin: https://example.com\r\n", "Origin: http://127.0.0.1.example.com\r\n", "Origin: http://localhost.example.com:80\r\n", "Sec-Fetch-Site: cross-site\r\nSec-Fetch-Dest: image\r\n"] {
            assert!(asked(site), "{site}");
        }
    }

    #[test]
    fn the_server_sets_a_trigger_off() {
        // (On a port of its own, so a running Snapera isn't in the way.)
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (events, run) = (StreamEvents::default(), Arc::new(AtomicBool::new(true)));
        let (their_events, flag) = (events.clone(), run.clone());
        let thread = std::thread::spawn(move || serve(listener, their_events, flag));
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET /trigger/Wave HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut said = String::new();
        stream.read_to_string(&mut said).unwrap();
        assert!(said.starts_with("HTTP/1.1 200 OK") && said.contains("trigger \"Wave\""), "{said}");
        run.store(false, Ordering::Relaxed);
        thread.join().unwrap();
        assert_eq!(events.take_for_test(), vec![StreamEvent::Remote { name: "Wave".into() }]);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((watch_keys, forget_problem, run_server));
    }
}
