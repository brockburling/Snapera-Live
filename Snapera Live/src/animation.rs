//! Animations played on the avatar (Avatar section, "Animations").
//!
//! A clip is a `.vrma` file (VRM's own animation format) or a `.glb` of a
//! rigged character with an animation in it (Mixamo's, for one). Either
//! way it's a skeleton with turns over time; what's kept of it is, for
//! each of the avatar's bones it has, the turn from that bone's rest, in
//! the avatar's own space. That fits any avatar, whatever its bones rest
//! like (the same reckoning as VMC's, see `remote`).
//!
//! While a clip plays its bones are turned by it, over what tracking
//! posed, easing in and out; bones it doesn't have (and the face) carry on
//! as they were. Where the hips move to is taken too, as a share of how
//! high the clip's hips rest, so a step is a step on a small avatar and a
//! tall one: up and down from rest, and sideways and forward from where
//! the clip starts (the avatar sets off from where it is).
//!
//! Clips live in the library's `animations` folder. Triggers can play
//! them (`Then::Animation`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use serde_json::Value;
use snapera_shared::edits::GlbDoc;

use crate::rig::HumanBone;

/// How long a clip takes to take the bones over, and to give them back.
const EASE: f32 = 0.3;
pub const CLIP_EXT: [&str; 2] = ["vrma", "glb"];

/// One bone's turns over time (from its rest, in the avatar's space).
#[derive(Clone, Debug, PartialEq)]
struct Track {
    times: Vec<f32>,
    turns: Vec<Quat>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    /// By the bone's name as `rig` has it ("LeftUpperArm").
    tracks: HashMap<String, Track>,
    /// Where the hips are over time, in hip heights (see the top).
    travel: Option<(Vec<f32>, Vec<Vec3>)>,
    pub seconds: f32,
}

/// A VRM bone name ("leftUpperArm", VRM 1.0's) as `rig` names bones
/// (Unity's: "LeftUpperArm", and its thumb joints one name further out).
fn rig_name(vrm: &str) -> String {
    let name = match vrm {
        "leftThumbMetacarpal" => "leftThumbProximal",
        "leftThumbProximal" => "leftThumbIntermediate",
        "rightThumbMetacarpal" => "rightThumbProximal",
        "rightThumbProximal" => "rightThumbIntermediate",
        other => other,
    };
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn quat_of(v: &Value) -> Quat {
    let f = |i: usize| v[i].as_f64().unwrap_or(if i == 3 { 1.0 } else { 0.0 }) as f32;
    if v.is_array() { Quat::from_xyzw(f(0), f(1), f(2), f(3)).normalize() } else { Quat::IDENTITY }
}

/// An accessor's numbers, as floats (`width` to a value).
fn floats(doc: &GlbDoc, accessor: &Value, width: usize) -> Option<Vec<f32>> {
    let view = &doc.json["bufferViews"][accessor["bufferView"].as_u64()? as usize];
    let count = accessor["count"].as_u64()? as usize;
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
    let kind = accessor["componentType"].as_u64()?;
    let size = match kind {
        5126 => 4,
        5122 | 5123 => 2,
        5120 | 5121 => 1,
        _ => return None,
    };
    let stride = view["byteStride"].as_u64().map_or(size * width, |s| s as usize);
    let mut out = Vec::with_capacity(count * width);
    for i in 0..count {
        for j in 0..width {
            let at = start + i * stride + j * size;
            let b = doc.bin.get(at..at + size)?;
            // (Whole numbers stand for -1 to 1 or 0 to 1, as glTF says.)
            out.push(match kind {
                5126 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                5122 => (f32::from(i16::from_le_bytes([b[0], b[1]])) / 32767.0).max(-1.0),
                5123 => f32::from(u16::from_le_bytes([b[0], b[1]])) / 65535.0,
                5120 => (f32::from(b[0] as i8) / 127.0).max(-1.0),
                _ => f32::from(b[0]) / 255.0,
            });
        }
    }
    Some(out)
}

/// Reads a clip out of a `.vrma` or an animated `.glb`.
pub fn read_clip(bytes: &[u8]) -> Result<Clip, String> {
    let doc = GlbDoc::parse(bytes)?;
    let json = &doc.json;
    // Which node is which bone: said by a .vrma, found by name otherwise.
    let said = &json["extensions"]["VRMC_vrm_animation"]["humanoid"]["humanBones"];
    let bones: HashMap<usize, String> = match said.as_object() {
        Some(map) => map.iter().filter_map(|(name, b)| Some((b["node"].as_u64()? as usize, rig_name(name)))).collect(),
        None => crate::glb_avatar::found_bones(json)
            .map_err(|why| format!("it's neither a .vrma nor a character Snapera knows the bones of ({why})"))?
            .into_iter()
            .map(|(name, node)| (node, rig_name(name)))
            .collect(),
    };
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut parent = vec![None; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(c) = child.as_u64().map(|c| c as usize).filter(|c| *c < nodes.len()) {
                parent[c] = Some(i);
            }
        }
    }
    // How each node is turned at rest, from the top.
    let rest = |i: usize| quat_of(&nodes[i]["rotation"]);
    let world_rest = |mut i: usize| {
        let mut turn = rest(i);
        let mut steps = 0;
        while let Some(p) = parent[i] {
            turn = rest(p) * turn;
            i = p;
            steps += 1;
            if steps > nodes.len() {
                break;
            }
        }
        turn
    };
    let animation = json["animations"].as_array().and_then(|a| a.first()).ok_or("it has no animation in it")?;
    let mut clip = Clip::default();
    let world = crate::glb_avatar::world_matrices(json);
    for channel in animation["channels"].as_array().into_iter().flatten() {
        let Some(node) = channel["target"]["node"].as_u64().map(|n| n as usize).filter(|n| *n < nodes.len()) else { continue };
        let Some(bone) = bones.get(&node) else { continue };
        if channel["target"]["path"].as_str() == Some("translation") && bone == "Hips" {
            let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap_or(u64::MAX) as usize];
            let accessor = |key: &str| sampler[key].as_u64().map(|a| &json["accessors"][a as usize]);
            let (Some(input), Some(output)) = (accessor("input"), accessor("output")) else { continue };
            let (Some(times), Some(values)) = (floats(&doc, input, 1), floats(&doc, output, 3)) else { continue };
            let per = if sampler["interpolation"].as_str() == Some("CUBICSPLINE") { 3 } else { 1 };
            let above = parent[node].and_then(|p| world.get(p).copied()).unwrap_or(Mat4::IDENTITY);
            let rest_at = world.get(node).map_or(Vec3::ZERO, |m| m.w_axis.truncate());
            let places: Vec<Vec3> = (0..times.len())
                .filter_map(|i| {
                    let at = (i * per + per / 2) * 3;
                    let v = values.get(at..at + 3)?;
                    Some(above.transform_point3(Vec3::new(v[0], v[1], v[2])))
                })
                .collect();
            if places.len() == times.len() && !times.is_empty() && rest_at.y.abs() > 1e-4 {
                let start = places[0];
                let moves = places.iter().map(|p| Vec3::new(p.x - start.x, p.y - rest_at.y, p.z - start.z) / rest_at.y.abs()).collect();
                clip.seconds = clip.seconds.max(times[times.len() - 1]);
                clip.travel = Some((times, moves));
            }
            continue;
        }
        if channel["target"]["path"].as_str() != Some("rotation") {
            continue;
        }
        let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap_or(u64::MAX) as usize];
        let accessor = |key: &str| sampler[key].as_u64().map(|a| &json["accessors"][a as usize]);
        let (Some(input), Some(output)) = (accessor("input"), accessor("output")) else { continue };
        let (Some(times), Some(values)) = (floats(&doc, input, 1), floats(&doc, output, 4)) else { continue };
        // (Curved samplers carry a tangent before and after each value.)
        let per = if sampler["interpolation"].as_str() == Some("CUBICSPLINE") { 3 } else { 1 };
        let above = parent[node].map_or(Quat::IDENTITY, world_rest);
        let own = (above * rest(node)).inverse();
        let turns: Vec<Quat> = (0..times.len())
            .filter_map(|i| {
                let at = (i * per + per / 2) * 4;
                let v = values.get(at..at + 4)?;
                // From the clip's own skeleton into "from rest, in the
                // model's space": the parent's rest, the turn, the bone's
                // own rest undone.
                Some((above * Quat::from_xyzw(v[0], v[1], v[2], v[3]).normalize() * own).normalize())
            })
            .collect();
        if turns.len() == times.len() && !times.is_empty() {
            clip.seconds = clip.seconds.max(times[times.len() - 1]);
            clip.tracks.insert(bone.clone(), Track { times, turns });
        }
    }
    if clip.tracks.is_empty() {
        return Err("none of its animation turns a bone Snapera knows".into());
    }
    Ok(clip)
}

impl Track {
    fn at(&self, time: f32) -> Quat {
        let next = self.times.partition_point(|t| *t <= time);
        if next == 0 {
            return self.turns[0];
        }
        if next >= self.times.len() {
            return self.turns[self.turns.len() - 1];
        }
        let (a, b) = (self.times[next - 1], self.times[next]);
        let part = if b > a { (time - a) / (b - a) } else { 0.0 };
        self.turns[next - 1].slerp(self.turns[next], part.clamp(0.0, 1.0))
    }
}

/// What's playing.
#[derive(Resource, Default)]
pub struct Playing {
    /// The clip's file (inside the library), for the panel.
    pub file: String,
    clip: Option<Arc<Clip>>,
    /// Seconds into it.
    at: f32,
    pub looped: bool,
    /// Being let go of (eased out), since this long.
    ending: Option<f32>,
    pub problem: Option<String>,
}

impl Playing {
    pub fn is_on(&self) -> bool {
        self.clip.is_some() && self.ending.is_none()
    }

    /// How far through it is, 0 to 1.
    pub fn progress(&self) -> f32 {
        self.clip.as_ref().map_or(0.0, |c| if c.seconds > 0.0 { (self.at / c.seconds).clamp(0.0, 1.0) } else { 1.0 })
    }
}

/// Asked for from anywhere (the panel, a trigger): play this file, or stop.
static ASKED: Mutex<Vec<Option<(String, bool)>>> = Mutex::new(Vec::new());

/// Plays a clip of the library (`animations/wave.vrma`), once or on and on.
pub fn play(file: &str, looped: bool) {
    ASKED.lock().unwrap_or_else(|p| p.into_inner()).push(Some((file.to_owned(), looped)));
}

pub fn stop() {
    ASKED.lock().unwrap_or_else(|p| p.into_inner()).push(None);
}

/// The clips in the library, by file ("animations/wave.vrma") and name.
pub fn list() -> Vec<(String, String)> {
    let dir = snapera_shared::paths::library_dir().join("animations");
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let ext = path.extension()?.to_str()?.to_lowercase();
            CLIP_EXT.contains(&ext.as_str()).then(|| {
                let name = entry.file_name().to_string_lossy().into_owned();
                (format!("animations/{name}"), path.file_stem().map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned()))
            })
        })
        .collect();
    out.sort_by_key(|(_, name)| name.to_lowercase());
    out
}

/// The clips there are, looked up again every couple of seconds (and
/// right after one was added).
#[derive(Resource, Default)]
pub struct Clips {
    pub list: Vec<(String, String)>,
    looked: Option<f64>,
}

/// A file picked to be added, and the dialog being open.
#[derive(Resource, Default, Clone)]
pub struct ClipPick {
    picked: Arc<Mutex<Option<PathBuf>>>,
    open: Arc<Mutex<bool>>,
}

impl ClipPick {
    pub fn open(&self) {
        {
            let mut open = self.open.lock().unwrap_or_else(|p| p.into_inner());
            if *open {
                return;
            }
            *open = true;
        }
        let this = self.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new().set_title("Add an animation").add_filter("Animation (.vrma, or a .glb with one)", &CLIP_EXT).pick_file();
            if let Some(path) = picked {
                *this.picked.lock().unwrap_or_else(|p| p.into_inner()) = Some(path);
            }
            *this.open.lock().unwrap_or_else(|p| p.into_inner()) = false;
        });
    }
}

/// Copies a clip into the library, if it is one.
fn add(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    read_clip(&bytes)?;
    let dir = snapera_shared::paths::library_dir().join("animations");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("no file name")?;
    let name = crate::library::free_name(&dir, &name);
    std::fs::write(dir.join(&name), bytes).map_err(|e| e.to_string())?;
    Ok(format!("animations/{name}"))
}

/// Takes in what was picked and asked for, and keeps the list.
fn manage(time: Res<Time<Real>>, pick: Res<ClipPick>, mut clips: ResMut<Clips>, mut playing: ResMut<Playing>, mut hooked: Local<bool>) {
    let now = time.elapsed_secs_f64();
    // (For pictures in tests: `SNAPERA_TEST_CLIP=<file in the library>`
    // plays it on and on from the start.)
    if !*hooked {
        *hooked = true;
        if let Ok(file) = std::env::var("SNAPERA_TEST_CLIP") {
            play(&file, true);
        }
    }
    if let Some(path) = pick.picked.lock().unwrap_or_else(|p| p.into_inner()).take() {
        match add(&path) {
            Ok(file) => {
                playing.problem = None;
                clips.looked = None;
                play(&file, false);
            }
            Err(why) => playing.problem = Some(format!("Couldn't add that animation: {why}")),
        }
    }
    if clips.looked.is_none_or(|at| now - at > 2.0) {
        clips.looked = Some(now);
        let found = list();
        if clips.list != found {
            clips.list = found;
        }
    }
    let asked: Vec<_> = std::mem::take(&mut *ASKED.lock().unwrap_or_else(|p| p.into_inner()));
    for ask in asked {
        match ask {
            None => {
                if playing.clip.is_some() && playing.ending.is_none() {
                    playing.ending = Some(0.0);
                }
            }
            Some((file, looped)) => {
                let read = std::fs::read(snapera_shared::paths::library_dir().join(&file)).map_err(|e| e.to_string()).and_then(|b| read_clip(&b));
                match read {
                    Ok(clip) => {
                        *playing = Playing { file, clip: Some(Arc::new(clip)), at: 0.0, looped, ending: None, problem: None };
                    }
                    Err(why) => playing.problem = Some(format!("Couldn't play it: {why}")),
                }
            }
        }
    }
}

/// How much the clip has the bones: easing in at its start, out at its end
/// or when it's stopped.
fn weight(at: f32, seconds: f32, looped: bool, ending: Option<f32>) -> f32 {
    let ease_in = (at / EASE).clamp(0.0, 1.0);
    let out = match ending {
        Some(since) => 1.0 - (since / EASE).clamp(0.0, 1.0),
        None if looped => 1.0,
        None => ((seconds - at) / EASE).clamp(0.0, 1.0),
    };
    // (Smooth at both ends.)
    let w = ease_in.min(out);
    w * w * (3.0 - 2.0 * w)
}

/// Turns the avatar's bones as the clip says, over what was posed.
pub(crate) fn apply(time: Res<Time>, mut playing: ResMut<Playing>, mut bones: Query<(&HumanBone, &mut Transform)>) {
    let Some(clip) = playing.clip.clone() else { return };
    let dt = time.delta_secs();
    playing.at += dt;
    if let Some(since) = playing.ending.as_mut() {
        *since += dt;
    }
    if playing.at >= clip.seconds {
        if playing.looped && clip.seconds > 0.0 {
            playing.at %= clip.seconds;
        } else {
            playing.at = clip.seconds;
        }
    }
    let w = weight(playing.at, clip.seconds, playing.looped, playing.ending);
    let over = playing.ending.is_some_and(|since| since >= EASE) || (!playing.looped && playing.ending.is_none() && playing.at >= clip.seconds);
    if over {
        playing.clip = None;
        playing.ending = None;
        playing.file.clear();
        for (bone, mut transform) in &mut bones {
            if format!("{:?}", bone.name) == "Hips" && transform.translation != bone.rest_at {
                transform.translation = bone.rest_at;
            }
        }
        return;
    }
    // (Clips are made for a skeleton facing forward: see `remote::facing`.)
    let back = crate::remote::faces_back(bones.iter().map(|(bone, _)| bone));
    for (bone, mut transform) in &mut bones {
        let Some(track) = clip.tracks.get(&format!("{:?}", bone.name)) else { continue };
        let turn = crate::remote::facing(back, track.at(playing.at));
        let turned = crate::remote::to_local(bone.rest_local, bone.rest_in_root, turn);
        transform.rotation = transform.rotation.slerp(turned, w);
    }
    // Where the hips go.
    if let Some((times, moves)) = &clip.travel {
        let next = times.partition_point(|t| *t <= playing.at);
        let moved = if next == 0 {
            moves[0]
        } else if next >= times.len() {
            moves[moves.len() - 1]
        } else {
            let (a, b) = (times[next - 1], times[next]);
            moves[next - 1].lerp(moves[next], if b > a { ((playing.at - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 })
        };
        let moved = if back { Vec3::new(-moved.x, moved.y, -moved.z) } else { moved };
        for (bone, mut transform) in &mut bones {
            if format!("{:?}", bone.name) != "Hips" {
                continue;
            }
            // From the avatar's own space into the hips' parent's.
            let height = bone.rest_matrix.w_axis.y.abs();
            let above = bone.rest_in_root * bone.rest_local.inverse();
            let local = above.inverse() * (moved * height) / bone.scale_in_root.max(1e-6);
            transform.translation = bone.rest_at + local * w;
        }
    }
}

pub struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Playing>().init_resource::<Clips>().init_resource::<ClipPick>().add_systems(Update, manage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A clip file: two bones (hips, and an upper arm that rests turned),
    /// the arm turning from rest to a quarter turn about x over a second.
    fn clip_file(vrma: bool) -> Vec<u8> {
        let rest = Quat::from_rotation_z(1.0);
        let end = rest * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let mut bin = Vec::new();
        for t in [0.0f32, 1.0] {
            bin.extend_from_slice(&t.to_le_bytes());
        }
        for q in [rest, end] {
            for v in [q.x, q.y, q.z, q.w] {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        let names = if vrma { ["a", "b"] } else { ["mixamorig:Hips", "mixamorig:LeftArm"] };
        let mut json = json!({
            "asset": { "version": "2.0" },
            "nodes": [
                { "name": names[0], "children": [1] },
                { "name": names[1], "rotation": [rest.x, rest.y, rest.z, rest.w] },
            ],
            "skins": [{ "joints": [0, 1] }],
            "buffers": [{ "byteLength": bin.len() }],
            "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 8 }, { "buffer": 0, "byteOffset": 8, "byteLength": 32 }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 2, "type": "SCALAR" },
                { "bufferView": 1, "componentType": 5126, "count": 2, "type": "VEC4" },
            ],
            "animations": [{
                "channels": [{ "sampler": 0, "target": { "node": 1, "path": "rotation" } }, { "sampler": 0, "target": { "node": 0, "path": "translation" } }],
                "samplers": [{ "input": 0, "output": 1, "interpolation": "LINEAR" }],
            }],
        });
        if vrma {
            json["extensions"] = json!({ "VRMC_vrm_animation": { "humanoid": { "humanBones": { "hips": { "node": 0 }, "leftUpperArm": { "node": 1 } } } } });
        }
        GlbDoc { json, bin }.to_bytes()
    }

    #[test]
    fn reads_a_vrma_and_an_animated_character() {
        for vrma in [true, false] {
            let clip = read_clip(&clip_file(vrma)).unwrap();
            assert_eq!(clip.seconds, 1.0);
            let arm = &clip.tracks["LeftUpperArm"];
            // At rest it's no turn at all, whatever the clip's bone rests like.
            assert!(arm.at(0.0).abs_diff_eq(Quat::IDENTITY, 1e-5), "{vrma}");
            // At the end: the quarter turn, about the axis the rest carries x to.
            let rest = Quat::from_rotation_z(1.0);
            let want = rest * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2) * rest.inverse();
            assert!(arm.at(1.0).abs_diff_eq(want, 1e-5) || arm.at(1.0).abs_diff_eq(-want, 1e-5));
            // Halfway, half of it; past the end, the end.
            assert!(arm.at(0.5).angle_between(arm.at(1.0)) > 0.7 && arm.at(5.0) == arm.at(1.0));
            // (Only turns are taken: the hips' moving isn't a track.)
            assert_eq!(clip.tracks.len(), 1);
        }
        assert!(read_clip(b"nope").is_err());
    }

    #[test]
    fn names_bones_as_the_rig_does() {
        assert_eq!(rig_name("leftUpperArm"), "LeftUpperArm");
        assert_eq!(rig_name("hips"), "Hips");
        assert_eq!((rig_name("leftThumbMetacarpal"), rig_name("leftThumbProximal"), rig_name("leftThumbDistal")), ("LeftThumbProximal".into(), "LeftThumbIntermediate".into(), "LeftThumbDistal".into()));
    }

    #[test]
    fn eases_in_and_out() {
        assert_eq!(weight(0.0, 2.0, false, None), 0.0);
        assert_eq!(weight(1.0, 2.0, false, None), 1.0);
        assert!(weight(1.9, 2.0, false, None) < 0.5);
        // A loop doesn't let go at its end; a stopped one does.
        assert_eq!(weight(1.99, 2.0, true, None), 1.0);
        assert!(weight(1.0, 2.0, true, Some(0.15)) < 0.6 && weight(1.0, 2.0, true, Some(EASE)) == 0.0);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((manage, apply));
    }
}
