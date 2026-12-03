//! Face shapes chosen by hand: which of an avatar's shapes is its blink,
//! its mouth, its smile (Avatar section, "Face shapes").
//!
//! An avatar's file says which of its shapes ("blend shapes", "morph
//! targets") are the blink and the mouth, by VRM's expressions or by the
//! shapes' names. Many characters don't: Sketchfab takes the names off, and
//! every maker names shapes their own way. So the choice can be made by
//! eye: move a shape with its slider, see what the face does, say what it
//! is.
//!
//! - [`FaceShapes`]: every shape the avatar in use has, and what its file
//!   says of them. Filled by `rig::load_expressions`.
//! - `settings.face_maps`: the choices, by avatar file. Each one says what a
//!   shape is ([`FaceRole`]), and outweighs what the file says of that
//!   shape; "not used" takes a shape the file uses out.
//! - [`with_choices`] puts the two together into the expressions `rig`
//!   drives.
//! - [`ShapePreview`]: the shape being tried with its slider, held at that
//!   amount on the avatar until another is tried or the editor closes.

use bevy::mesh::morph::MorphWeights;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rig::{Bind, ExpressionBinds};

/// What a face shape is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FaceRole {
    /// Taken out of whatever the avatar's file uses it for.
    NotUsed,
    Blink,
    BlinkLeft,
    BlinkRight,
    MouthA,
    MouthI,
    MouthU,
    MouthE,
    MouthO,
    Smile,
    BrowUp,
    BrowDown,
    /// A consonant's mouth shape, for voice lip sync (see
    /// `voice::CONSONANTS`: 0 "s", 1 "sh", 2 "f", 3 "p", 4 "k", 5 "t").
    Consonant(u8),
    /// The mouth at rest, shown while nothing is said (a lip-sync set's
    /// "sil").
    Silence,
}

impl FaceRole {
    /// Everything a shape can be set to, in the order shown.
    pub const ALL: [FaceRole; 22] = [
        FaceRole::NotUsed,
        FaceRole::Blink,
        FaceRole::BlinkLeft,
        FaceRole::BlinkRight,
        FaceRole::MouthA,
        FaceRole::MouthI,
        FaceRole::MouthU,
        FaceRole::MouthE,
        FaceRole::MouthO,
        FaceRole::Smile,
        FaceRole::BrowUp,
        FaceRole::BrowDown,
        FaceRole::Consonant(0),
        FaceRole::Consonant(1),
        FaceRole::Consonant(2),
        FaceRole::Consonant(3),
        FaceRole::Consonant(4),
        FaceRole::Consonant(5),
        FaceRole::Consonant(6),
        FaceRole::Consonant(7),
        FaceRole::Consonant(8),
        FaceRole::Silence,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FaceRole::NotUsed => "Not used",
            FaceRole::Blink => "Blink (both eyes)",
            FaceRole::BlinkLeft => "Blink, left eye",
            FaceRole::BlinkRight => "Blink, right eye",
            FaceRole::MouthA => "Mouth open (\"ah\")",
            FaceRole::MouthI => "Mouth \"ee\" (wide)",
            FaceRole::MouthU => "Mouth \"oo\" (small)",
            FaceRole::MouthE => "Mouth \"eh\"",
            FaceRole::MouthO => "Mouth \"oh\" (round)",
            FaceRole::Smile => "Smile",
            FaceRole::BrowUp => "Eyebrows up",
            FaceRole::BrowDown => "Eyebrows down",
            FaceRole::Consonant(0) => "Consonant \"s, z\"",
            FaceRole::Consonant(1) => "Consonant \"sh, ch, j\"",
            FaceRole::Consonant(2) => "Consonant \"f, v\"",
            FaceRole::Consonant(3) => "Consonant \"p, b, m\"",
            FaceRole::Consonant(4) => "Consonant \"k, g\"",
            FaceRole::Consonant(5) => "Consonant \"t, d\"",
            FaceRole::Consonant(6) => "Consonant \"th\"",
            FaceRole::Consonant(7) => "Consonant \"n, m\"",
            FaceRole::Consonant(_) => "Consonant \"r\"",
            FaceRole::Silence => "Mouth at rest (silence)",
        }
    }
}

/// One choice: this shape (a mesh's node by name, and the shape's number on
/// it) is this.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceChoice {
    pub node: String,
    pub morph: usize,
    pub role: FaceRole,
}

/// A shape the avatar has.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeInfo {
    /// The node of the mesh it's on ("Face", "Body").
    pub node: String,
    pub morph: usize,
    /// Its name in the file, or "Shape 12" when it has none.
    pub name: String,
    pub named: bool,
    /// What the avatar's file uses it for, if anything.
    pub from_file: Option<FaceRole>,
    /// It moves something (some files carry shapes that are empty).
    pub moves: bool,
}

/// The avatar in use: its shapes, and the expressions its file gives.
#[derive(Resource, Default)]
pub(crate) struct FaceShapes {
    pub file: String,
    pub shapes: Vec<ShapeInfo>,
    pub(crate) from_file: ExpressionBinds,
}

/// The shape being tried in the editor: (node, shape, amount 0 to 1).
#[derive(Resource, Default, Clone, PartialEq)]
pub struct ShapePreview(pub Option<(String, usize, f32)>);

/// The editor's "Test": seconds into a run through everything the face
/// does, one after the other, in place of what the camera sees.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct FaceTest(pub Option<f32>);

/// How long each step of the test is held (seconds).
pub const TEST_STEP: f32 = 0.9;
/// The steps of the test, in order.
pub const TEST_STEPS: [FaceRole; 21] = [
    FaceRole::Blink,
    FaceRole::BlinkLeft,
    FaceRole::BlinkRight,
    FaceRole::MouthA,
    FaceRole::MouthI,
    FaceRole::MouthU,
    FaceRole::MouthE,
    FaceRole::MouthO,
    FaceRole::Smile,
    FaceRole::BrowUp,
    FaceRole::BrowDown,
    FaceRole::Consonant(0),
    FaceRole::Consonant(1),
    FaceRole::Consonant(2),
    FaceRole::Consonant(3),
    FaceRole::Consonant(4),
    FaceRole::Consonant(5),
    FaceRole::Consonant(6),
    FaceRole::Consonant(7),
    FaceRole::Consonant(8),
    FaceRole::Silence,
];

/// Which step the test is at, and how far that one is shown (0 to 1: up,
/// held, and down again); `None` once it's over.
pub fn test_step(seconds: f32) -> Option<(FaceRole, f32)> {
    let at = seconds.max(0.0) / TEST_STEP;
    let role = *TEST_STEPS.get(at as usize)?;
    let within = at.fract();
    Some((role, (within.min(1.0 - within) * 5.0).clamp(0.0, 1.0)))
}

fn list_of(binds: &mut ExpressionBinds, role: FaceRole) -> Option<&mut Vec<Bind>> {
    Some(match role {
        FaceRole::NotUsed => return None,
        FaceRole::Blink => &mut binds.blink,
        FaceRole::BlinkLeft => &mut binds.blink_left,
        FaceRole::BlinkRight => &mut binds.blink_right,
        FaceRole::MouthA => &mut binds.mouth,
        FaceRole::MouthI => &mut binds.mouth_i,
        FaceRole::MouthU => &mut binds.mouth_u,
        FaceRole::MouthE => &mut binds.mouth_e,
        FaceRole::MouthO => &mut binds.mouth_o,
        FaceRole::Smile => &mut binds.smile,
        FaceRole::BrowUp => &mut binds.brow_up,
        FaceRole::BrowDown => &mut binds.brow_down,
        FaceRole::Consonant(which) => binds.consonants.get_mut(which as usize)?,
        FaceRole::Silence => &mut binds.silence,
    })
}

/// What the file's expressions use a shape for (the first that does).
pub(crate) fn role_in(binds: &ExpressionBinds, node: &str, morph: usize) -> Option<FaceRole> {
    let has = |list: &Vec<Bind>| list.iter().any(|b| b.node == node && b.morph == morph);
    [
        // (One eye's before both: the blink of both is often made of the
        // two.)
        (&binds.blink_left, FaceRole::BlinkLeft),
        (&binds.blink_right, FaceRole::BlinkRight),
        (&binds.blink, FaceRole::Blink),
        (&binds.mouth, FaceRole::MouthA),
        (&binds.mouth_i, FaceRole::MouthI),
        (&binds.mouth_u, FaceRole::MouthU),
        (&binds.mouth_e, FaceRole::MouthE),
        (&binds.mouth_o, FaceRole::MouthO),
        (&binds.smile, FaceRole::Smile),
        (&binds.brow_up, FaceRole::BrowUp),
        (&binds.brow_down, FaceRole::BrowDown),
        (&binds.consonants[0], FaceRole::Consonant(0)),
        (&binds.consonants[1], FaceRole::Consonant(1)),
        (&binds.consonants[2], FaceRole::Consonant(2)),
        (&binds.consonants[3], FaceRole::Consonant(3)),
        (&binds.consonants[4], FaceRole::Consonant(4)),
        (&binds.consonants[5], FaceRole::Consonant(5)),
        (&binds.consonants[6], FaceRole::Consonant(6)),
        (&binds.consonants[7], FaceRole::Consonant(7)),
        (&binds.consonants[8], FaceRole::Consonant(8)),
        (&binds.silence, FaceRole::Silence),
    ]
    .into_iter()
    .find_map(|(list, role)| has(list).then_some(role))
}

/// The file's expressions with the choices made by hand on top: a chosen
/// shape is taken out of everything the file uses it for, then put where
/// it was chosen for (nowhere, for "not used").
pub(crate) fn with_choices(from_file: &ExpressionBinds, choices: &[FaceChoice]) -> ExpressionBinds {
    let mut out = from_file.clone();
    for choice in choices {
        for role in FaceRole::ALL {
            if let Some(list) = list_of(&mut out, role) {
                list.retain(|b| !(b.node == choice.node && b.morph == choice.morph));
            }
        }
        if let Some(list) = list_of(&mut out, choice.role) {
            list.push(Bind { node: choice.node.clone(), morph: choice.morph, weight: 1.0 });
        }
    }
    out
}

/// Every face shape in an avatar's file, mesh by mesh.
pub(crate) fn shapes_in(json: &Value, from_file: &ExpressionBinds) -> Vec<ShapeInfo> {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    for (i, node) in nodes.iter().enumerate() {
        let Some(mesh) = node["mesh"].as_u64().and_then(|m| json["meshes"].get(m as usize)) else { continue };
        let count = mesh["primitives"][0]["targets"].as_array().map_or(0, Vec::len);
        if count == 0 {
            continue;
        }
        let names = mesh["extras"]["targetNames"].as_array().or(mesh["primitives"][0]["extras"]["targetNames"].as_array());
        // (bevy_gltf_kun names unnamed nodes "Node{index}".)
        let node_name = node["name"].as_str().map_or_else(|| format!("Node{i}"), str::to_owned);
        for morph in 0..count {
            // Empty when the file says outright that it moves no point
            // (its positions' least and most are all zero).
            let positions = mesh["primitives"][0]["targets"][morph]["POSITION"].as_u64().map(|a| &json["accessors"][a as usize]);
            let all_zero = |v: &Value| v.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(|n| n.as_f64() == Some(0.0)));
            let moves = !positions.is_some_and(|a| all_zero(&a["min"]) && all_zero(&a["max"]));
            let name = names.and_then(|n| n.get(morph)).and_then(Value::as_str).filter(|n| !n.trim().is_empty());
            out.push(ShapeInfo {
                node: node_name.clone(),
                morph,
                name: name.map_or_else(|| format!("Shape {}", morph + 1), str::to_owned),
                named: name.is_some(),
                from_file: role_in(from_file, &node_name, morph),
                moves,
            });
        }
    }
    out
}

/// Holds the shape being tried at its amount, and lets go of the last one
/// (back to nothing) when another is tried or the trying ends. Runs after
/// the expressions are posed, so the tried shape shows whatever it's
/// otherwise used for.
pub fn preview_shape(preview: Res<ShapePreview>, mut meshes: Query<(&Name, &mut MorphWeights)>, mut last: Local<Option<(String, usize)>>) {
    let now = preview.0.as_ref().map(|(node, morph, _)| (node.clone(), *morph));
    if now.is_none() && last.is_none() {
        return;
    }
    for (name, mut weights) in &mut meshes {
        let name = name.as_str();
        if let Some((node, morph)) = last.as_ref()
            && *last != now
            && node == name
            && weights.weights().get(*morph).is_some_and(|w| *w != 0.0)
        {
            weights.weights_mut()[*morph] = 0.0;
        }
        if let Some((node, morph, amount)) = preview.0.as_ref()
            && node == name
            && weights.weights().get(*morph).is_some_and(|w| *w != *amount)
        {
            weights.weights_mut()[*morph] = *amount;
        }
    }
    *last = now;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bind(node: &str, morph: usize) -> Bind {
        Bind { node: node.into(), morph, weight: 1.0 }
    }

    #[test]
    fn a_choice_outweighs_the_file() {
        // The file: shape 0 is the blink, shape 1 the mouth.
        let from_file = ExpressionBinds { blink: vec![bind("Face", 0)], mouth: vec![bind("Face", 1)], ..Default::default() };
        // By hand: shape 1 is really the smile, shape 4 the mouth, and
        // shape 0 isn't to be used at all.
        let choices = [
            FaceChoice { node: "Face".into(), morph: 1, role: FaceRole::Smile },
            FaceChoice { node: "Face".into(), morph: 4, role: FaceRole::MouthA },
            FaceChoice { node: "Face".into(), morph: 0, role: FaceRole::NotUsed },
        ];
        let out = with_choices(&from_file, &choices);
        assert!(out.blink.is_empty());
        assert_eq!(out.mouth, vec![bind("Face", 4)]);
        assert_eq!(out.smile, vec![bind("Face", 1)]);
        // No choices: just what the file says.
        assert_eq!(with_choices(&from_file, &[]), from_file);
        // A shape of the same number on another mesh is another shape.
        let other = [FaceChoice { node: "Body".into(), morph: 0, role: FaceRole::NotUsed }];
        assert_eq!(with_choices(&from_file, &other).blink, vec![bind("Face", 0)]);
    }

    #[test]
    fn lists_every_shape_with_its_name_or_a_number() {
        let json = json!({
            "nodes": [{ "name": "Root" }, { "name": "Face", "mesh": 0 }, { "mesh": 1 }],
            "meshes": [
                { "extras": { "targetNames": ["blink", ""] }, "primitives": [{ "targets": [{}, {}, {}] }] },
                { "primitives": [{ "targets": [{}] }] },
            ],
        });
        let from_file = ExpressionBinds { blink: vec![bind("Face", 0)], ..Default::default() };
        let shapes = shapes_in(&json, &from_file);
        assert_eq!(shapes.len(), 4);
        assert_eq!((shapes[0].name.as_str(), shapes[0].named, shapes[0].from_file), ("blink", true, Some(FaceRole::Blink)));
        assert_eq!((shapes[1].name.as_str(), shapes[1].named), ("Shape 2", false));
        assert_eq!((shapes[2].name.as_str(), shapes[2].from_file), ("Shape 3", None));
        // (An unnamed node goes by the name the loader gives it.)
        assert_eq!((shapes[3].node.as_str(), shapes[3].morph), ("Node2", 0));
        assert!(shapes.iter().all(|s| s.moves));
    }

    #[test]
    fn tells_empty_shapes() {
        let json = json!({
            "nodes": [{ "name": "Face", "mesh": 0 }],
            "accessors": [{ "min": [0.0, 0.0, 0.0], "max": [0.0, 0.0, 0.0] }, { "min": [0.0, -0.1, 0.0], "max": [0.0, 0.0, 0.0] }, {}],
            "meshes": [{ "primitives": [{ "targets": [{ "POSITION": 0 }, { "POSITION": 1 }, { "POSITION": 2 }] }] }],
        });
        let moves: Vec<bool> = shapes_in(&json, &ExpressionBinds::default()).iter().map(|s| s.moves).collect();
        assert_eq!(moves, [false, true, true]);
    }

    #[test]
    fn the_test_goes_through_every_step() {
        assert_eq!(test_step(0.0), Some((FaceRole::Blink, 0.0)));
        let (role, amount) = test_step(TEST_STEP * 3.5).unwrap();
        assert_eq!((role, amount), (FaceRole::MouthA, 1.0));
        assert_eq!(test_step(TEST_STEP * 10.5).unwrap().0, FaceRole::BrowDown);
        assert_eq!(test_step(TEST_STEP * 11.0).unwrap().0, FaceRole::Consonant(0));
        assert_eq!(test_step(TEST_STEP * 20.5).unwrap().0, FaceRole::Silence);
        assert_eq!(test_step(TEST_STEP * 21.0), None);
    }

    #[test]
    fn one_eyes_blink_is_told_from_both() {
        let binds = ExpressionBinds { blink: vec![bind("Face", 0), bind("Face", 1)], blink_left: vec![bind("Face", 0)], ..Default::default() };
        assert_eq!(role_in(&binds, "Face", 0), Some(FaceRole::BlinkLeft));
        assert_eq!(role_in(&binds, "Face", 1), Some(FaceRole::Blink));
        assert_eq!(role_in(&binds, "Face", 2), None);
    }

    #[test]
    fn every_role_has_its_list() {
        let mut binds = ExpressionBinds::default();
        for role in FaceRole::ALL {
            assert_eq!(list_of(&mut binds, role).is_none(), role == FaceRole::NotUsed);
            assert!(!role.name().is_empty());
        }
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid(preview_shape);
    }
}
