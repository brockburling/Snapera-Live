//! A VR headset and its controllers, read straight from SteamVR.
//!
//! SteamVR is what nearly every PC headset runs through: Valve Index and
//! HTC Vive natively; Meta Quest (Link, Air Link, Steam Link or Virtual
//! Desktop) and Oculus Rift through Meta's software; Windows Mixed Reality
//! and Pico through their bridges; Apple Vision Pro through ALVR. So one
//! reader serves them all, as long as SteamVR is running.
//!
//! Snapera joins SteamVR as a "background" program: it draws nothing in
//! the headset and doesn't start SteamVR, it only asks where the headset
//! and controllers are, 60 times a second. SteamVR's own library
//! (`openvr_api.dll`, found where SteamVR is installed) is loaded when
//! this is switched on; nothing of it is shipped with Snapera.
//!
//! What's taken, for now: the head's turn (as the face tracker's would
//! be), and the two controllers as hands (as the webcam's hand tracking
//! would give them: the arms reach for them; fingers and the turn of the
//! palm aren't taken). Body trackers (waist, feet) come through VMC (see
//! `remote`) with Virtual Motion Capture or SlimeVR in between.
//!
//! Written without a headset to try it on (2026-12-02): how SteamVR is
//! asked is from its header and checked field by field; which way things
//! come out on the avatar is reasoned, not seen.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;

use crate::hands::{HandPose, JOINTS};
use crate::persist::AppSettings;
use crate::remote::Remote;
use crate::tracking::FacePose;

/// A real face's width, and how far the webcam is taken to be: hands are
/// handed on as the webcam's tracker measures them (see `hands::HandPose`).
const FACE_WIDTH: f32 = 0.15;
const CAMERA_DISTANCE: f32 = 0.6;

/// Where SteamVR says a device is: the turn and the place, in meters, in
/// the room (y up, right-handed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub turn: Quat,
    pub at: Vec3,
}

/// The heading of a turn: how far round the up axis it faces, from -z.
pub fn heading(turn: Quat) -> f32 {
    let forward = turn * Vec3::NEG_Z;
    (-forward.x).atan2(-forward.z)
}

/// The head's turn as the face tracker gives it, from the headset's turn
/// and the heading that counts as straight ahead. Not mirrored: turning
/// your head to your right turns the avatar's to its right. `mirror`: as
/// the webcam does it, like a mirror.
pub fn head_face(head: Quat, ahead: f32, mirror: bool) -> FacePose {
    let from_ahead = Quat::from_rotation_y(-ahead) * head;
    // (The headset looks along -z, the avatar along +z: the same turn seen
    // from a frame turned half round.)
    let q = Quat::from_xyzw(-from_ahead.x, from_ahead.y, -from_ahead.z, from_ahead.w);
    let (yaw, pitch, roll) = q.to_euler(EulerRot::YXZ);
    let side = if mirror { -1.0 } else { 1.0 };
    FacePose { yaw: yaw * side, pitch, roll: roll * side, ..default() }
}

/// A controller as a tracked hand: where it is from the face, as a webcam
/// in front of you would see it (x to the right of its picture, y down, in
/// face widths; and how near it is compared with the face).
pub fn hand_seen(head: Placed, ahead: f32, hand: Vec3) -> HandPose {
    // In your own frame: to your right, up, ahead.
    let own = Quat::from_rotation_y(-ahead) * (hand - head.at);
    let (right, up, forward) = (own.x, own.y, -own.z);
    HandPose {
        // (The camera faces you: your right is its picture's left.)
        offset: [-right / FACE_WIDTH, -up / FACE_WIDTH],
        depth: ((CAMERA_DISTANCE - forward) / CAMERA_DISTANCE).clamp(0.2, 2.0),
        joints: [[0.0; 3]; JOINTS],
    }
}

/// The two hands as tracking's slots have them (your left, your right:
/// the webcam's way, where your right hand moves the avatar's left arm).
/// Not mirrored, your right hand is to move the avatar's right arm: it's
/// handed on as a left hand, on the other side of the picture.
pub fn hands_for_tracking(left: Option<HandPose>, right: Option<HandPose>, mirror: bool) -> [Option<HandPose>; 2] {
    if mirror {
        return [left, right];
    }
    let across = |hand: HandPose| HandPose { offset: [-hand.offset[0], hand.offset[1]], ..hand };
    [right.map(across), left.map(across)]
}

/// Where SteamVR's library is: SteamVR writes where it's installed into
/// `%LOCALAPPDATA%\openvr\openvrpaths.vrpath`.
pub fn library_in(paths_file: &str) -> Option<PathBuf> {
    let json: serde_json::Value = serde_json::from_str(paths_file).ok()?;
    let runtime = json["runtime"].as_array()?.iter().find_map(|r| r.as_str())?;
    Some(PathBuf::from(runtime).join("bin").join("win64").join("openvr_api.dll"))
}

#[cfg(windows)]
mod sdk {
    //! SteamVR's library, asked through its C interface ("FnTable": a
    //! list of functions, in the order of `openvr_capi.h`).
    use std::ffi::{CString, c_char, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use bevy::math::{Mat3, Quat, Vec3};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    use super::Placed;

    /// `TrackedDevicePose_t`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pose {
        matrix: [[f32; 4]; 3],
        velocity: [f32; 3],
        angular: [f32; 3],
        result: i32,
        valid: bool,
        connected: bool,
    }

    const DEVICES: usize = 64;
    const BACKGROUND: i32 = 3;
    const STANDING: i32 = 1;
    pub const NO_STEAMVR: i32 = 121;
    const CLASS_HMD: i32 = 1;
    const CLASS_CONTROLLER: i32 = 2;
    const LEFT_HAND: i32 = 1;
    const RIGHT_HAND: i32 = 2;

    /// Where the three functions used are in `VR_IVRSystem_FnTable`, by
    /// the interface's version: (name, GetDeviceToAbsoluteTrackingPose,
    /// GetControllerRoleForTrackedDeviceIndex, GetTrackedDeviceClass).
    /// Checked against openvr_capi.h of SDK 1.23.7 (IVRSystem_022) and of
    /// 2.x (IVRSystem_026, which has ComputeDistortionSet before them).
    const VERSIONS: [(&str, usize, usize, usize); 2] = [("IVRSystem_022", 11, 18, 19), ("IVRSystem_026", 12, 19, 20)];

    type GetPoses = unsafe extern "system" fn(i32, f32, *mut Pose, u32);
    type OfDevice = unsafe extern "system" fn(u32) -> i32;

    pub struct Session {
        shutdown: unsafe extern "C" fn(),
        get_poses: GetPoses,
        role: OfDevice,
        class: OfDevice,
    }

    /// What's tracked right now.
    #[derive(Default)]
    pub struct Seen {
        pub head: Option<Placed>,
        pub left: Option<Vec3>,
        pub right: Option<Vec3>,
    }

    impl Session {
        /// Joins SteamVR. `Err((code, why))`: `NO_STEAMVR` when it isn't
        /// running.
        pub fn open(library: &Path) -> Result<Self, (i32, String)> {
            let wide: Vec<u16> = library.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            // SAFETY: loads SteamVR's own library by its full path; the
            // functions looked up are its documented C entry points, called
            // with the argument types openvr_capi.h gives them.
            unsafe {
                let module = LoadLibraryW(wide.as_ptr());
                if module.is_null() {
                    return Err((0, format!("SteamVR's library couldn't be loaded ({})", library.display())));
                }
                let find = |name: &[u8]| GetProcAddress(module, name.as_ptr()).ok_or((0, "SteamVR's library is one Snapera doesn't know".to_owned()));
                let init: unsafe extern "C" fn(*mut i32, i32) -> isize = std::mem::transmute(find(b"VR_InitInternal\0")?);
                let shutdown: unsafe extern "C" fn() = std::mem::transmute(find(b"VR_ShutdownInternal\0")?);
                let interface: unsafe extern "C" fn(*const c_char, *mut i32) -> isize = std::mem::transmute(find(b"VR_GetGenericInterface\0")?);
                let valid: unsafe extern "C" fn(*const c_char) -> bool = std::mem::transmute(find(b"VR_IsInterfaceVersionValid\0")?);
                let mut error = 0;
                init(&mut error, BACKGROUND);
                if error != 0 {
                    return Err((error, format!("SteamVR said no (error {error})")));
                }
                for (version, poses, role, class) in VERSIONS {
                    let name = CString::new(version).unwrap_or_default();
                    if !valid(name.as_ptr()) {
                        continue;
                    }
                    let table_name = CString::new(format!("FnTable:{version}")).unwrap_or_default();
                    let table = interface(table_name.as_ptr(), &mut error) as *const *const c_void;
                    if error != 0 || table.is_null() {
                        continue;
                    }
                    return Ok(Self {
                        shutdown,
                        get_poses: std::mem::transmute::<*const c_void, GetPoses>(*table.add(poses)),
                        role: std::mem::transmute::<*const c_void, OfDevice>(*table.add(role)),
                        class: std::mem::transmute::<*const c_void, OfDevice>(*table.add(class)),
                    });
                }
                shutdown();
                Err((0, "This SteamVR is a version Snapera doesn't know how to ask: update SteamVR, or Snapera".to_owned()))
            }
        }

        pub fn seen(&self) -> Seen {
            let mut poses = [Pose { matrix: [[0.0; 4]; 3], velocity: [0.0; 3], angular: [0.0; 3], result: 0, valid: false, connected: false }; DEVICES];
            let mut seen = Seen::default();
            // SAFETY: the array is as long as said, of the struct SteamVR
            // fills; device numbers are below its count.
            unsafe {
                (self.get_poses)(STANDING, 0.0, poses.as_mut_ptr(), DEVICES as u32);
                for (i, pose) in poses.iter().enumerate() {
                    if !pose.valid || !pose.connected {
                        continue;
                    }
                    let m = pose.matrix;
                    let at = Vec3::new(m[0][3], m[1][3], m[2][3]);
                    let turn = Quat::from_mat3(&Mat3::from_cols(
                        Vec3::new(m[0][0], m[1][0], m[2][0]),
                        Vec3::new(m[0][1], m[1][1], m[2][1]),
                        Vec3::new(m[0][2], m[1][2], m[2][2]),
                    ));
                    match (self.class)(i as u32) {
                        CLASS_HMD if seen.head.is_none() => seen.head = Some(Placed { turn: turn.normalize(), at }),
                        CLASS_CONTROLLER => match (self.role)(i as u32) {
                            LEFT_HAND => seen.left = Some(at),
                            RIGHT_HAND => seen.right = Some(at),
                            _ => {}
                        },
                        _ => {}
                    }
                }
            }
            seen
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            // SAFETY: leaves SteamVR, once, after joining it.
            unsafe { (self.shutdown)() }
        }
    }

    pub fn library() -> Option<std::path::PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        let file = std::path::PathBuf::from(local).join("openvr").join("openvrpaths.vrpath");
        super::library_in(&std::fs::read_to_string(file).ok()?)
    }
}

/// The reader's thread, while it runs: its stop flag, and whether it was
/// started mirrored.
#[derive(Resource, Default)]
struct Reader(Option<(bool, Arc<AtomicBool>)>);

/// "Straight ahead is where I'm looking now", asked for from the panel.
static RECENTER: AtomicBool = AtomicBool::new(false);

pub fn recenter() {
    RECENTER.store(true, Ordering::Relaxed);
}

#[cfg(windows)]
fn read(remote: Remote, mirror: bool, run: Arc<AtomicBool>) {
    use std::time::Duration;
    let say = |text: String| remote.set_vr_note(text);
    let Some(library) = sdk::library().filter(|l| l.exists()) else {
        say("SteamVR isn't installed on this computer (its library wasn't found)".into());
        return;
    };
    let mut ahead: Option<f32> = None;
    while run.load(Ordering::Relaxed) {
        let session = match sdk::Session::open(&library) {
            Ok(session) => session,
            Err((code, why)) => {
                say(if code == sdk::NO_STEAMVR { "Waiting for SteamVR: start it, with your headset on".into() } else { why });
                // (Asked again every few seconds: SteamVR may be started later.)
                for _ in 0..30 {
                    if !run.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                continue;
            }
        };
        info!("SteamVR: joined, reading the headset and controllers");
        let mut blank = 0u32;
        while run.load(Ordering::Relaxed) {
            let seen = session.seen();
            if let Some(head) = seen.head {
                blank = 0;
                if RECENTER.swap(false, Ordering::Relaxed) {
                    ahead = None;
                }
                let ahead = *ahead.get_or_insert_with(|| heading(head.turn));
                let face = head_face(head.turn, ahead, mirror);
                let hands = hands_for_tracking(seen.left.map(|at| hand_seen(head, ahead, at)), seen.right.map(|at| hand_seen(head, ahead, at)), mirror);
                remote.set_vr(face, hands);
                let controllers = usize::from(seen.left.is_some()) + usize::from(seen.right.is_some());
                say(format!("Headset tracked, {controllers} controller{}", if controllers == 1 { "" } else { "s" }));
            } else {
                blank += 1;
                if blank == 120 {
                    say("SteamVR is running, but the headset isn't tracked".into());
                }
                // (SteamVR closed: its answers stay empty. Joined again.)
                if blank > 600 {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }
}

#[cfg(not(windows))]
fn read(remote: Remote, _mirror: bool, _run: Arc<AtomicBool>) {
    remote.set_vr_note("SteamVR is read on Windows only for now".into());
}

/// Starts and stops the reader with its switch.
fn run_reader(settings: Res<AppSettings>, remote: Res<Remote>, mut reader: ResMut<Reader>) {
    let wanted = settings.remote.steamvr.then_some(settings.remote.mirror);
    if reader.0.as_ref().map(|(mirror, _)| *mirror) == wanted {
        return;
    }
    if let Some((_, run)) = reader.0.take() {
        run.store(false, Ordering::Relaxed);
    }
    remote.set_vr_note(String::new());
    if let Some(mirror) = wanted {
        let run = Arc::new(AtomicBool::new(true));
        let (remote, flag) = (remote.clone(), run.clone());
        std::thread::Builder::new().name("steamvr".into()).spawn(move || read(remote, mirror, flag)).ok();
        reader.0 = Some((mirror, run));
    }
}

pub struct SteamVrPlugin;

impl Plugin for SteamVrPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Reader>().add_systems(Update, run_reader);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heads_turn_comes_out_the_avatars_way() {
        // Looking straight ahead: nothing.
        let none = head_face(Quat::IDENTITY, 0.0, false);
        assert!(none.yaw.abs() < 1e-5 && none.pitch.abs() < 1e-5 && none.roll.abs() < 1e-5);
        // Turning your head to your left (a turn about up, the usual way):
        // the avatar's to its left, which is positive.
        let left = head_face(Quat::from_rotation_y(0.4), 0.0, false);
        assert!((left.yaw - 0.4).abs() < 1e-5, "{left:?}");
        // Mirrored, it's the other way, as the webcam has it.
        assert!((head_face(Quat::from_rotation_y(0.4), 0.0, true).yaw + 0.4).abs() < 1e-5);
        // Looking down (the headset pitches about its x, negative): the
        // avatar's pitch is positive when it looks down.
        let down = head_face(Quat::from_rotation_x(-0.3), 0.0, false);
        assert!((down.pitch - 0.3).abs() < 1e-5 && down.yaw.abs() < 1e-5, "{down:?}");
        // Whichever way the room faces: only the turn from "ahead" counts.
        let turned_room = head_face(Quat::from_rotation_y(1.0 + 0.4), 1.0, false);
        assert!((turned_room.yaw - 0.4).abs() < 1e-5);
        assert!((heading(Quat::from_rotation_y(1.0)) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_controller_is_a_hand_the_webcam_would_see() {
        let head = Placed { turn: Quat::IDENTITY, at: Vec3::new(0.0, 1.6, 0.0) };
        // Your right hand: 30 cm to your right, 45 cm below your face, 30 cm ahead.
        let right = hand_seen(head, 0.0, Vec3::new(0.3, 1.15, -0.3));
        // To a camera facing you that's the left of the picture, below the
        // face, and nearer than the face.
        assert!((right.offset[0] + 2.0).abs() < 1e-4 && (right.offset[1] - 3.0).abs() < 1e-4, "{right:?}");
        assert!((right.depth - 0.5).abs() < 1e-4);
        // The room turned round under you changes nothing.
        let turn = Quat::from_rotation_y(2.0);
        let same = hand_seen(Placed { turn, at: turn * head.at }, 2.0, turn * Vec3::new(0.3, 1.15, -0.3));
        assert!((same.offset[0] - right.offset[0]).abs() < 1e-4 && (same.depth - right.depth).abs() < 1e-4);
        // Mirrored (the webcam's way): your right hand stays your right hand.
        assert_eq!(hands_for_tracking(None, Some(right), true), [None, Some(right)]);
        // Not mirrored: it's handed on as a left hand, across the picture,
        // so it moves the avatar's right arm, out to the avatar's right.
        let [as_left, as_right] = hands_for_tracking(None, Some(right), false);
        assert!(as_right.is_none());
        assert!((as_left.unwrap().offset[0] - 2.0).abs() < 1e-4 && as_left.unwrap().offset[1] == right.offset[1]);
    }

    #[test]
    fn finds_steamvrs_library() {
        let file = r#"{ "config": ["C:\\x"], "runtime": ["C:\\Program Files (x86)\\Steam\\steamapps\\common\\SteamVR"], "version": 1 }"#;
        let path = library_in(file).unwrap();
        assert!(path.ends_with("SteamVR/bin/win64/openvr_api.dll") || path.to_string_lossy().ends_with("SteamVR\\bin\\win64\\openvr_api.dll"));
        assert!(library_in("{}").is_none() && library_in("nope").is_none());
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid(run_reader);
    }
}
