//! Tracking from other programs and devices, and the avatar's pose sent on.
//!
//! - **VMC in** (the "Virtual Motion Capture protocol": OSC messages over
//!   UDP, port 39539 unless changed): another program moves the avatar's
//!   bones and face. That's how headsets, controllers and body trackers
//!   reach Snapera: Virtual Motion Capture (SteamVR), SlimeVR, VSeeFace,
//!   iPhone apps and most mocap suits speak it. Bone turns are taken;
//!   where the body stands is not (the avatar stays where the scene has
//!   it).
//! - **VMC out**: Snapera's own pose and face sent to another program the
//!   same way, 30 times a second.
//! - **iPhone face tracking** (iFacialMocap's format, UDP port 49983):
//!   Apple's 52 face shapes and the head's turn, made into the face Snapera
//!   shows in place of the webcam's.
//!
//! Each listens on a thread of its own and costs nothing while nothing
//! arrives. What arrived is used while it's fresh (the last second); after
//! that the webcam has the avatar again.
//!
//! None of this could be tried against the real programs when it was
//! written (2026-12-02): the message formats are tested here, the fit to a
//! given avatar (which way a turn goes) is not. `mirror` swaps left and
//! right if a sender's turn out the wrong way round.

use std::collections::HashMap;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::persist::AppSettings;
use crate::rig::{FaceLevels, HumanBone};
use crate::tracking::FacePose;

/// How long what arrived counts as now.
const FRESH: Duration = Duration::from_secs(1);
const IPHONE_PORT: u16 = 49983;
/// What iFacialMocap waits to hear before it sends.
const IPHONE_HELLO: &[u8] = b"iFacialMocap_sahuasouryya9218sauhuiayeta91555dy3719";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct RemoteSettings {
    pub vmc_in: bool,
    pub vmc_in_port: u16,
    pub vmc_out: bool,
    /// Where the pose is sent ("127.0.0.1:39540").
    pub vmc_out_to: String,
    pub iphone: bool,
    /// The phone's address on the network ("192.168.1.23"), as its app
    /// shows it.
    pub iphone_address: String,
    /// Left and right swapped in what arrives.
    pub mirror: bool,
    /// The headset and controllers read from SteamVR (see `steamvr`).
    pub steamvr: bool,
}

impl Default for RemoteSettings {
    fn default() -> Self {
        Self {
            vmc_in: false,
            vmc_in_port: 39539,
            vmc_out: false,
            vmc_out_to: "127.0.0.1:39540".into(),
            iphone: false,
            iphone_address: String::new(),
            mirror: false,
            steamvr: false,
        }
    }
}

// -- OSC ----------------------------------------------------------------------

/// One OSC value (the kinds VMC uses).
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Text(String),
    Float(f32),
    Int(i32),
}

fn padded(len: usize) -> usize {
    (len + 4) & !3
}

fn text_at(data: &[u8], at: &mut usize) -> Option<String> {
    let rest = data.get(*at..)?;
    let end = rest.iter().position(|b| *b == 0)?;
    let text = String::from_utf8_lossy(&rest[..end]).into_owned();
    *at += padded(end);
    Some(text)
}

/// Every message in an OSC packet (a message, or a bundle of them), as
/// (address, values).
pub fn read_osc(data: &[u8], out: &mut Vec<(String, Vec<Arg>)>) {
    if data.starts_with(b"#bundle\0") {
        let mut at = 16;
        while let Some(size) = data.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize) {
            at += 4;
            let Some(part) = data.get(at..at + size) else { return };
            read_osc(part, out);
            at += size;
        }
        return;
    }
    let mut at = 0;
    let (Some(address), Some(kinds)) = (text_at(data, &mut at), text_at(data, &mut at)) else { return };
    let mut args = Vec::new();
    for kind in kinds.chars().skip(1) {
        match kind {
            's' => {
                let Some(text) = text_at(data, &mut at) else { return };
                args.push(Arg::Text(text));
            }
            'f' | 'i' => {
                let Some(b) = data.get(at..at + 4) else { return };
                let bytes = [b[0], b[1], b[2], b[3]];
                args.push(if kind == 'f' { Arg::Float(f32::from_be_bytes(bytes)) } else { Arg::Int(i32::from_be_bytes(bytes)) });
                at += 4;
            }
            // (True, false, nil: nothing follows.)
            'T' | 'F' | 'N' => {}
            _ => return,
        }
    }
    out.push((address, args));
}

fn write_text(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(text.as_bytes());
    out.resize(out.len() + padded(text.len()) - text.len(), 0);
}

/// One OSC message.
pub fn write_osc(address: &str, args: &[Arg]) -> Vec<u8> {
    let mut out = Vec::new();
    write_text(&mut out, address);
    let kinds: String = std::iter::once(',')
        .chain(args.iter().map(|a| match a {
            Arg::Text(_) => 's',
            Arg::Float(_) => 'f',
            Arg::Int(_) => 'i',
        }))
        .collect();
    write_text(&mut out, &kinds);
    for arg in args {
        match arg {
            Arg::Text(t) => write_text(&mut out, t),
            Arg::Float(f) => out.extend_from_slice(&f.to_be_bytes()),
            Arg::Int(i) => out.extend_from_slice(&i.to_be_bytes()),
        }
    }
    out
}

/// Several messages as one packet.
fn bundle(messages: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"#bundle\0".to_vec();
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    for m in messages {
        out.extend_from_slice(&(m.len() as u32).to_be_bytes());
        out.extend_from_slice(m);
    }
    out
}

// -- Between Unity's space and ours -------------------------------------------

/// A turn as VMC sends it (Unity: left-handed, the avatar's right at +x)
/// in Snapera's space (right-handed, its right at -x), and back: the same
/// change both ways.
pub fn flip(q: Quat) -> Quat {
    Quat::from_xyzw(q.x, -q.y, -q.z, q.w)
}

/// A bone's turn from its parent, for a bone whose rest isn't "no turn"
/// (`rest_local` from its parent, `rest_in_root` from the avatar), given
/// the turn VMC means: that of a skeleton whose every bone rests unturned.
pub fn to_local(rest_local: Quat, rest_in_root: Quat, vmc: Quat) -> Quat {
    rest_local * (rest_in_root.inverse() * vmc * rest_in_root)
}

/// The other way: what VMC should be told for a bone turned like this.
pub fn from_local(rest_local: Quat, rest_in_root: Quat, local: Quat) -> Quat {
    rest_in_root * (rest_local.inverse() * local) * rest_in_root.inverse()
}

/// Whether the avatar's own skeleton faces backward (-z): VRM 0.x avatars
/// do, and are shown turned round; VRM 1.0 ones and made-over characters
/// face forward. Told by which side its left arm is on.
pub(crate) fn faces_back<'a>(bones: impl Iterator<Item = &'a HumanBone>) -> bool {
    let (mut left, mut right) = (None, None);
    for bone in bones {
        match format!("{:?}", bone.name).as_str() {
            "LeftUpperArm" => left = Some(bone.rest_matrix.w_axis.x),
            "RightUpperArm" => right = Some(bone.rest_matrix.w_axis.x),
            _ => {}
        }
    }
    matches!((left, right), (Some(l), Some(r)) if l < r)
}

/// A turn meant for a skeleton facing forward, for one facing as this one
/// does (and back: it's the same change both ways).
pub(crate) fn facing(back: bool, turn: Quat) -> Quat {
    if back { Quat::from_xyzw(-turn.x, turn.y, -turn.z, turn.w) } else { turn }
}

/// A bone's name with left and right swapped.
fn other_side(name: &str) -> String {
    if let Some(rest) = name.strip_prefix("Left") {
        format!("Right{rest}")
    } else if let Some(rest) = name.strip_prefix("Right") {
        format!("Left{rest}")
    } else {
        name.to_owned()
    }
}

// -- What arrived -------------------------------------------------------------

#[derive(Default)]
struct Arrived {
    /// Bone turns by Unity's bone name, in Snapera's space.
    bones: HashMap<String, Quat>,
    bones_at: Option<Instant>,
    /// VMC's face shapes by name, lower case ("a", "blink_l").
    blends: HashMap<String, f32>,
    face: Option<FacePose>,
    face_at: Option<Instant>,
    /// What each listener says of itself, for the panel.
    vmc_note: String,
    iphone_note: String,
    vr_note: String,
    /// The controllers as tracked hands (your left, your right: see
    /// `steamvr::hands_for_tracking`).
    hands: [Option<crate::hands::HandPose>; 2],
    hands_at: Option<Instant>,
}

#[derive(Resource, Clone, Default)]
pub struct Remote(Arc<Mutex<Arrived>>);

impl Remote {
    fn lock(&self) -> std::sync::MutexGuard<'_, Arrived> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The face another program or the phone tracks, while it's fresh.
    pub fn face(&self) -> Option<FacePose> {
        let a = self.lock();
        a.face.filter(|_| a.face_at.is_some_and(|at| at.elapsed() < FRESH))
    }

    /// The same, if any of these is turned on (one just turned off can have
    /// sent a face a moment ago).
    pub fn face_for(&self, settings: &RemoteSettings) -> Option<FacePose> {
        (settings.vmc_in || settings.iphone || settings.steamvr).then(|| self.face()).flatten()
    }

    /// Whether bone turns are arriving.
    pub fn has_bones(&self) -> bool {
        self.lock().bones_at.is_some_and(|at| at.elapsed() < FRESH)
    }

    /// What the listeners say of themselves: VMC, the phone, SteamVR.
    pub fn notes(&self) -> (String, String, String) {
        let a = self.lock();
        (a.vmc_note.clone(), a.iphone_note.clone(), a.vr_note.clone())
    }

    /// The hands a headset's controllers give, while they're fresh.
    pub fn hands(&self) -> Option<[Option<crate::hands::HandPose>; 2]> {
        let a = self.lock();
        a.hands_at.is_some_and(|at| at.elapsed() < FRESH).then_some(a.hands)
    }

    /// From SteamVR: the head's turn and the controllers.
    pub fn set_vr(&self, face: FacePose, hands: [Option<crate::hands::HandPose>; 2]) {
        let mut a = self.lock();
        let now = Instant::now();
        (a.face, a.face_at, a.hands, a.hands_at) = (Some(face), Some(now), hands, Some(now));
    }

    pub fn set_vr_note(&self, note: String) {
        self.lock().vr_note = note;
    }
}

/// The face VMC's shapes make ("A", "Blink_L", "Joy"…: VRM's own names).
fn face_of_blends(blends: &HashMap<String, f32>) -> FacePose {
    let get = |name: &str| blends.get(name).copied().unwrap_or(0.0).clamp(0.0, 1.0);
    let both = get("blink");
    let open = [get("a"), get("i"), get("u"), get("e"), get("o")].into_iter().fold(0.0, f32::max);
    FacePose {
        mouth_open: open,
        // (Wide for "ee" and "eh", narrow for "oo" and "oh".)
        mouth_wide: (get("i").max(get("e")) - get("u").max(get("o"))).clamp(-1.0, 1.0),
        blink_left: both.max(get("blink_l")),
        blink_right: both.max(get("blink_r")),
        smile: get("joy").max(get("fun")).max((get("mouthsmileleft") + get("mouthsmileright")) / 2.0),
        // ("Perfect sync" senders give ARKit's shapes by name as well.)
        brow_left: (get("browinnerup").max(get("browouterupleft")) - get("browdownleft")).clamp(-1.0, 1.0),
        brow_right: (get("browinnerup").max(get("browouterupright")) - get("browdownright")).clamp(-1.0, 1.0),
        more: crate::face_more::More::from_names(|name| blends.get(&name.to_lowercase()).copied()),
        ..default()
    }
}

/// Takes one VMC message in.
fn take_vmc(arrived: &mut Arrived, address: &str, args: &[Arg], mirror: bool) {
    match (address, args) {
        ("/VMC/Ext/Bone/Pos", [Arg::Text(name), _, _, _, Arg::Float(x), Arg::Float(y), Arg::Float(z), Arg::Float(w)]) => {
            let turn = flip(Quat::from_xyzw(*x, *y, *z, *w).normalize());
            let (name, turn) = if mirror { (other_side(name), Quat::from_xyzw(turn.x, -turn.y, -turn.z, turn.w)) } else { (name.clone(), turn) };
            if turn.is_finite() {
                arrived.bones.insert(name, turn);
                arrived.bones_at = Some(Instant::now());
            }
        }
        ("/VMC/Ext/Blend/Val", [Arg::Text(name), Arg::Float(value)]) => {
            arrived.blends.insert(name.to_lowercase(), *value);
        }
        ("/VMC/Ext/Blend/Apply", _) => {
            let mut face = face_of_blends(&arrived.blends);
            if mirror {
                std::mem::swap(&mut face.blink_left, &mut face.blink_right);
                std::mem::swap(&mut face.brow_left, &mut face.brow_right);
                face.more = face.more.mirrored();
            }
            arrived.face = Some(face);
            arrived.face_at = Some(Instant::now());
        }
        _ => {}
    }
}

/// iFacialMocap's line: `name-value|name-value|…|=head#rx,ry,rz,x,y,z|…`
/// (values 0 to 100; newer versions write `name&value`). Angles are
/// degrees.
pub fn face_of_iphone(line: &str, mirror: bool) -> Option<FacePose> {
    let mut shapes: HashMap<String, f32> = HashMap::new();
    let mut head = [0.0f32; 3];
    let mut any = false;
    for part in line.split('|') {
        let part = part.trim().trim_start_matches('=');
        if let Some(turns) = part.strip_prefix("head#") {
            for (slot, value) in head.iter_mut().zip(turns.split(',')) {
                *slot = value.trim().parse().unwrap_or(0.0);
            }
            any = true;
        } else if let Some((name, value)) = part.rsplit_once('&').or(part.rsplit_once('-'))
            && let Ok(value) = value.trim().parse::<f32>()
        {
            shapes.insert(name.trim().to_lowercase(), (value / 100.0).clamp(0.0, 1.0));
            any = true;
        }
    }
    if !any {
        return None;
    }
    // (The app writes sides as "_L"/"_R"; Apple's own names end "Left"/"Right".)
    let get = |name: &str, side: &str| {
        let short = format!("{name}_{}", &side[..1]);
        let long = format!("{name}{side}");
        shapes.get(&short.to_lowercase()).or(shapes.get(&long.to_lowercase())).copied().unwrap_or(0.0)
    };
    let one = |name: &str| shapes.get(&name.to_lowercase()).copied().unwrap_or(0.0);
    let brow = |side: &str| (one("browInnerUp").max(get("browOuterUp", side)) - get("browDown", side)).clamp(-1.0, 1.0);
    let wide = (get("mouthStretch", "Left") + get("mouthStretch", "Right")) / 2.0 - one("mouthPucker").max(one("mouthFunnel"));
    let look = |a: &str, b: &str| (get(a, "Left") + get(a, "Right") - get(b, "Left") - get(b, "Right")) / 2.0;
    let mut face = FacePose {
        pitch: head[0].to_radians(),
        yaw: head[1].to_radians(),
        roll: head[2].to_radians(),
        mouth_open: one("jawOpen"),
        blink_left: get("eyeBlink", "Left"),
        blink_right: get("eyeBlink", "Right"),
        brow_left: brow("Left"),
        brow_right: brow("Right"),
        smile: (get("mouthSmile", "Left") + get("mouthSmile", "Right")) / 2.0,
        mouth_wide: wide.clamp(-1.0, 1.0),
        // (Each eye's "in" and "out" are the other's: both eyes to the
        // avatar's left is the left eye out and the right eye in.)
        gaze_x: ((get("eyeLookOut", "Left") + get("eyeLookIn", "Right") - get("eyeLookIn", "Left") - get("eyeLookOut", "Right")) / 2.0).clamp(-1.0, 1.0),
        gaze_y: look("eyeLookDown", "eyeLookUp").clamp(-1.0, 1.0),
        more: crate::face_more::More::from_names(|name| {
            // (Sided names as the app writes them, "mouthFrown_L", or as
            // Apple does.)
            let short = name.strip_suffix("Left").map(|stem| format!("{stem}_l")).or(name.strip_suffix("Right").map(|stem| format!("{stem}_r")));
            short.and_then(|short| shapes.get(&short.to_lowercase())).or(shapes.get(&name.to_lowercase())).copied()
        }),
        ..default()
    };
    if mirror {
        face.yaw = -face.yaw;
        face.roll = -face.roll;
        face.gaze_x = -face.gaze_x;
        std::mem::swap(&mut face.blink_left, &mut face.blink_right);
        std::mem::swap(&mut face.brow_left, &mut face.brow_right);
        face.more = face.more.mirrored();
    }
    Some(face)
}

// -- Listening ----------------------------------------------------------------

/// The listeners' stop flags, by what they are, with what they were
/// started for.
#[derive(Resource, Default)]
struct Listeners {
    vmc: Option<(u16, bool, Arc<AtomicBool>)>,
    iphone: Option<(String, bool, Arc<AtomicBool>)>,
}

fn listen_vmc(socket: UdpSocket, remote: Remote, mirror: bool, run: Arc<AtomicBool>) {
    let _ = socket.set_read_timeout(Some(Duration::from_millis(300)));
    let mut buffer = vec![0u8; 65536];
    let mut messages = Vec::new();
    let mut heard = false;
    while run.load(Ordering::Relaxed) {
        let Ok((size, from)) = socket.recv_from(&mut buffer) else { continue };
        messages.clear();
        read_osc(&buffer[..size], &mut messages);
        let mut arrived = remote.lock();
        for (address, args) in &messages {
            take_vmc(&mut arrived, address, args, mirror);
        }
        if !heard {
            heard = true;
            arrived.vmc_note = format!("Receiving from {}", from.ip());
        }
    }
}

fn listen_iphone(socket: UdpSocket, address: String, remote: Remote, mirror: bool, run: Arc<AtomicBool>) {
    let _ = socket.set_read_timeout(Some(Duration::from_millis(300)));
    let mut buffer = vec![0u8; 16384];
    let mut asked = Instant::now() - Duration::from_secs(10);
    let mut heard = false;
    while run.load(Ordering::Relaxed) {
        // The app sends once it's been asked, and now and then again in
        // case it was restarted.
        if !address.is_empty() && asked.elapsed() > Duration::from_secs(3) {
            asked = Instant::now();
            let _ = socket.send_to(IPHONE_HELLO, (address.as_str(), IPHONE_PORT));
        }
        let Ok((size, _)) = socket.recv_from(&mut buffer) else { continue };
        let Some(face) = face_of_iphone(&String::from_utf8_lossy(&buffer[..size]), mirror) else { continue };
        let mut arrived = remote.lock();
        arrived.face = Some(face);
        arrived.face_at = Some(Instant::now());
        if !heard {
            heard = true;
            arrived.iphone_note = "Receiving the phone's face".into();
        }
    }
}

/// Starts and stops the listeners as the settings say.
fn run_listeners(settings: Res<AppSettings>, remote: Res<Remote>, mut listeners: ResMut<Listeners>) {
    if !settings.is_changed() && (listeners.vmc.is_some() == settings.remote.vmc_in) && (listeners.iphone.is_some() == settings.remote.iphone) {
        return;
    }
    let r = &settings.remote;
    // VMC.
    let wanted = r.vmc_in.then_some((r.vmc_in_port, r.mirror));
    if listeners.vmc.as_ref().map(|(port, mirror, _)| (*port, *mirror)) != wanted {
        if let Some((.., run)) = listeners.vmc.take() {
            run.store(false, Ordering::Relaxed);
        }
        remote.lock().vmc_note.clear();
        if let Some((port, mirror)) = wanted {
            let run = Arc::new(AtomicBool::new(true));
            match UdpSocket::bind(("0.0.0.0", port)) {
                Ok(socket) => {
                    remote.lock().vmc_note = format!("Listening on port {port}: nothing received yet");
                    let (remote, flag) = (remote.clone(), run.clone());
                    std::thread::Builder::new().name("vmc-in".into()).spawn(move || listen_vmc(socket, remote, mirror, flag)).ok();
                }
                Err(e) => remote.lock().vmc_note = format!("Couldn't listen on port {port}: another program has it ({e})"),
            }
            // (Kept even when it couldn't start, so it isn't tried every frame.)
            listeners.vmc = Some((port, mirror, run));
        }
    }
    // The phone.
    let wanted = r.iphone.then(|| (r.iphone_address.trim().to_owned(), r.mirror));
    if listeners.iphone.as_ref().map(|(address, mirror, _)| (address.clone(), *mirror)) != wanted {
        if let Some((.., run)) = listeners.iphone.take() {
            run.store(false, Ordering::Relaxed);
        }
        remote.lock().iphone_note.clear();
        if let Some((address, mirror)) = wanted {
            let run = Arc::new(AtomicBool::new(true));
            match UdpSocket::bind(("0.0.0.0", IPHONE_PORT)) {
                Ok(socket) => {
                    remote.lock().iphone_note = if address.is_empty() {
                        "Type the phone's address, as iFacialMocap shows it".into()
                    } else {
                        format!("Asking {address}: nothing received yet")
                    };
                    let (remote, flag, to) = (remote.clone(), run.clone(), address.clone());
                    std::thread::Builder::new().name("iphone".into()).spawn(move || listen_iphone(socket, to, remote, mirror, flag)).ok();
                }
                Err(e) => remote.lock().iphone_note = format!("Couldn't listen on port {IPHONE_PORT} ({e})"),
            }
            listeners.iphone = Some((address, mirror, run));
        }
    }
}

/// Turns the avatar's bones as VMC says, over what the webcam posed.
pub(crate) fn apply_bones(settings: Res<AppSettings>, remote: Res<Remote>, mut bones: Query<(&HumanBone, &mut Transform)>) {
    if !settings.remote.vmc_in || !remote.has_bones() {
        return;
    }
    let arrived = remote.lock();
    let back = faces_back(bones.iter().map(|(bone, _)| bone));
    for (bone, mut transform) in &mut bones {
        let Some(turn) = arrived.bones.get(&format!("{:?}", bone.name)) else { continue };
        let local = to_local(bone.rest_local, bone.rest_in_root, facing(back, *turn));
        if transform.rotation != local {
            transform.rotation = local;
        }
    }
}

/// Sends the avatar's pose and face on, 30 times a second.
fn send_vmc(
    settings: Res<AppSettings>,
    time: Res<Time<Real>>,
    bones: Query<(&HumanBone, &Transform)>,
    levels: Res<FaceLevels>,
    mut socket: Local<Option<UdpSocket>>,
    mut last: Local<f64>,
) {
    let r = &settings.remote;
    if !r.vmc_out {
        *socket = None;
        return;
    }
    let now = time.elapsed_secs_f64();
    if now - *last < 1.0 / 30.0 {
        return;
    }
    *last = now;
    if socket.is_none() {
        *socket = UdpSocket::bind(("0.0.0.0", 0)).ok();
    }
    let Some(socket) = socket.as_ref() else { return };
    let to = r.vmc_out_to.trim();
    let f = Arg::Float;
    let mut messages = vec![
        write_osc("/VMC/Ext/OK", &[Arg::Int(1)]),
        write_osc("/VMC/Ext/T", &[f(now as f32)]),
        write_osc("/VMC/Ext/Root/Pos", &[Arg::Text("root".into()), f(0.0), f(0.0), f(0.0), f(0.0), f(0.0), f(0.0), f(1.0)]),
    ];
    let back = faces_back(bones.iter().map(|(bone, _)| bone));
    for (bone, transform) in &bones {
        let turn = flip(facing(back, from_local(bone.rest_local, bone.rest_in_root, transform.rotation)));
        // (Where a bone sits doesn't change: only the hips' height is said.)
        let at = if format!("{:?}", bone.name) == "Hips" { bone.rest_matrix.w_axis.truncate() } else { Vec3::ZERO };
        messages.push(write_osc(
            "/VMC/Ext/Bone/Pos",
            &[Arg::Text(format!("{:?}", bone.name)), f(-at.x), f(at.y), f(at.z), f(turn.x), f(turn.y), f(turn.z), f(turn.w)],
        ));
    }
    for (name, value) in [("A", levels.mouth), ("Blink", levels.blink), ("Joy", levels.smile.max(0.0))] {
        messages.push(write_osc("/VMC/Ext/Blend/Val", &[Arg::Text(name.into()), f(value.clamp(0.0, 1.0))]));
    }
    messages.push(write_osc("/VMC/Ext/Blend/Apply", &[]));
    // (In a few packets: one would be bigger than some programs take.)
    for part in messages.chunks(20) {
        let _ = socket.send_to(&bundle(part), to);
    }
}

pub struct RemotePlugin;

impl Plugin for RemotePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Remote>().init_resource::<Listeners>().add_systems(Update, run_listeners).add_systems(PostUpdate, send_vmc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfect_sync_names_over_vmc_are_read() {
        let blends: HashMap<String, f32> = [("mouthfrownleft", 0.6), ("browdownleft", 1.0), ("mouthsmileleft", 0.8), ("mouthsmileright", 0.2), ("a", 0.5)].into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        let face = face_of_blends(&blends);
        assert!((face.more.fine[crate::face_more::FROWN_LEFT] - 0.6).abs() < 1e-6);
        assert!((face.brow_left + 1.0).abs() < 1e-6 && face.brow_right == 0.0);
        assert!((face.smile - 0.5).abs() < 1e-6 && (face.more.smile_skew - 0.3).abs() < 1e-6);
        assert!((face.mouth_open - 0.5).abs() < 1e-6);
    }

    #[test]
    fn osc_goes_out_and_comes_back() {
        let bone = [Arg::Text("Head".into()), Arg::Float(0.0), Arg::Float(1.5), Arg::Float(0.0), Arg::Float(0.0), Arg::Float(0.5), Arg::Float(0.0), Arg::Float(0.866)];
        let one = write_osc("/VMC/Ext/Bone/Pos", &bone);
        assert_eq!(one.len() % 4, 0);
        // (As the protocol writes it: the address, padded with zeros.)
        assert!(one.starts_with(b"/VMC/Ext/Bone/Pos\0\0\0,sfffffff\0\0\0Head\0\0\0\0"));
        let mut read = Vec::new();
        read_osc(&one, &mut read);
        assert_eq!(read, vec![("/VMC/Ext/Bone/Pos".to_owned(), bone.to_vec())]);
        // A bundle of two, one of them with nothing in it.
        let packet = bundle(&[one, write_osc("/VMC/Ext/Blend/Apply", &[]), write_osc("/VMC/Ext/OK", &[Arg::Int(1)])]);
        read.clear();
        read_osc(&packet, &mut read);
        assert_eq!(read.len(), 3);
        assert_eq!(read[2], ("/VMC/Ext/OK".to_owned(), vec![Arg::Int(1)]));
        // Cut short or nonsense: nothing, and no panic.
        read.clear();
        read_osc(&packet[..packet.len() - 3], &mut read);
        read_osc(b"junk", &mut read);
        read_osc(&[], &mut read);
        assert_eq!(read.len(), 2);
    }

    #[test]
    fn a_vmc_turn_fits_a_bone_whatever_its_rest() {
        // Nodding 30° (about x, which both spaces share).
        let nod = Quat::from_rotation_x(0.5);
        assert!(flip(nod).abs_diff_eq(nod, 1e-6));
        // Turning the head to the avatar's left is the other way round in
        // the two spaces.
        let turn = Quat::from_rotation_y(0.4);
        assert!(flip(turn).abs_diff_eq(Quat::from_rotation_y(-0.4), 1e-6));
        // A bone that rests unturned takes the turn as it is.
        assert!(to_local(Quat::IDENTITY, Quat::IDENTITY, nod).abs_diff_eq(nod, 1e-6));
        // One that rests turned (a Mixamo arm): in the avatar's space it
        // ends up turned by what was asked, from its rest.
        let (rest_local, rest_in_root) = (Quat::from_rotation_z(1.2), Quat::from_rotation_z(1.2) * Quat::from_rotation_y(0.3));
        let local = to_local(rest_local, rest_in_root, nod);
        // (Its parent rests at rest_in_root * rest_local⁻¹ and hasn't moved.)
        let now_in_root = rest_in_root * rest_local.inverse() * local;
        assert!(now_in_root.abs_diff_eq(nod * rest_in_root, 1e-5));
        // A skeleton that faces backward takes it turned round: raising
        // the right arm (about z) is the other way, nodding (about x) too,
        // turning the head (about y) the same.
        assert!(facing(true, Quat::from_rotation_z(0.5)).abs_diff_eq(Quat::from_rotation_z(-0.5), 1e-6));
        assert!(facing(true, Quat::from_rotation_y(0.5)).abs_diff_eq(Quat::from_rotation_y(0.5), 1e-6));
        assert!(facing(false, nod) == nod && facing(true, facing(true, nod)) == nod);
        // And the way back says the same turn.
        assert!(from_local(rest_local, rest_in_root, local).abs_diff_eq(nod, 1e-5));
    }

    #[test]
    fn takes_vmcs_bones_and_face() {
        let mut arrived = Arrived::default();
        let f = Arg::Float;
        let turn = Quat::from_rotation_y(0.4);
        let bone = [Arg::Text("LeftUpperArm".into()), f(0.0), f(0.0), f(0.0), f(turn.x), f(turn.y), f(turn.z), f(turn.w)];
        take_vmc(&mut arrived, "/VMC/Ext/Bone/Pos", &bone, false);
        assert!(arrived.bones["LeftUpperArm"].abs_diff_eq(Quat::from_rotation_y(-0.4), 1e-6));
        // Mirrored: the other arm, turned the other way.
        take_vmc(&mut arrived, "/VMC/Ext/Bone/Pos", &bone, true);
        assert!(arrived.bones["RightUpperArm"].abs_diff_eq(Quat::from_rotation_y(0.4), 1e-6));
        // The face is taken when "apply" comes.
        take_vmc(&mut arrived, "/VMC/Ext/Blend/Val", &[Arg::Text("A".into()), f(0.7)], false);
        take_vmc(&mut arrived, "/VMC/Ext/Blend/Val", &[Arg::Text("Blink_L".into()), f(1.0)], false);
        assert!(arrived.face.is_none());
        take_vmc(&mut arrived, "/VMC/Ext/Blend/Apply", &[], false);
        let face = arrived.face.unwrap();
        assert_eq!((face.mouth_open, face.blink_left, face.blink_right), (0.7, 1.0, 0.0));
        // What isn't VMC's is left alone.
        take_vmc(&mut arrived, "/other", &[f(1.0)], false);
    }

    #[test]
    fn reads_the_phones_face() {
        let line = "mouthSmile_R-40|mouthSmile_L-60|jawOpen-50|eyeBlink_L-100|eyeBlink_R-0|browInnerUp-30|browDown_L-0|=head#10.0,-20.0,5.0,0.1,0.2,0.3|rightEye#1,2,3|leftEye#1,2,3|";
        let face = face_of_iphone(line, false).unwrap();
        assert!((face.mouth_open - 0.5).abs() < 1e-6 && (face.smile - 0.5).abs() < 1e-6);
        assert_eq!((face.blink_left, face.blink_right), (1.0, 0.0));
        assert!((face.brow_left - 0.3).abs() < 1e-6);
        assert!((face.pitch - 10f32.to_radians()).abs() < 1e-6 && (face.yaw + 20f32.to_radians()).abs() < 1e-6);
        // Mirrored: the other eye, the head turned the other way.
        let mirrored = face_of_iphone(line, true).unwrap();
        assert_eq!((mirrored.blink_left, mirrored.blink_right), (0.0, 1.0));
        assert!((mirrored.yaw - 20f32.to_radians()).abs() < 1e-6);
        // The newer way of writing it.
        assert!((face_of_iphone("jawOpen&25|eyeBlinkLeft&100", false).unwrap().mouth_open - 0.25).abs() < 1e-6);
        assert_eq!(face_of_iphone("jawOpen&25|eyeBlinkLeft&100", false).unwrap().blink_left, 1.0);
        assert!(face_of_iphone("hello", false).is_none());
        // The finer face comes through by name, in either spelling, and
        // swaps sides in the mirror.
        use crate::face_more::{FROWN_LEFT, FROWN_RIGHT, named};
        let line = "mouthFrown_L-80|mouthFrownRight&20|cheekPuff-50|tongueOut-100|mouthSmile_L-90|mouthSmile_R-10";
        let face = face_of_iphone(line, false).unwrap();
        assert!((face.more.fine[FROWN_LEFT] - 0.8).abs() < 1e-6 && (face.more.fine[FROWN_RIGHT] - 0.2).abs() < 1e-6, "{face:?}");
        assert!((face.more.fine[named("cheekPuff").unwrap()] - 0.5).abs() < 1e-6 && face.more.fine[named("tongueOut").unwrap()] == 1.0);
        assert!((face.smile - 0.5).abs() < 1e-6 && (face.more.smile_skew - 0.4).abs() < 1e-6);
        let mirrored = face_of_iphone(line, true).unwrap();
        assert!((mirrored.more.fine[FROWN_RIGHT] - 0.8).abs() < 1e-6 && (mirrored.more.smile_skew + 0.4).abs() < 1e-6);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((run_listeners, apply_bones, send_vmc));
    }
}
