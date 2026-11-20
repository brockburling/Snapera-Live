//! Stage 3: applies the tracked face to the avatar.
//!
//! - Head turn: split between the VRM `neck` and `head` bones.
//! - Mouth: the VRM "A" (VRM 0.x) / "aa" (VRM 1.0) expression.
//! - Eyes: "Blink_L"/"Blink_R" if the avatar has them, otherwise "Blink".
//!
//! Expressions are read from the avatar file's JSON and applied as glTF morph
//! target weights, because bevy_vrm does not expose VRM expressions.
//!
//! Keys: C recalibrates the neutral pose, T turns face tracking on and off.

use bevy::mesh::morph::MorphWeights;
use bevy::prelude::*;
use bevy_vrm::BoneName;
use serde_json::Value;

use crate::avatar::{self, Avatar};
use crate::tracking::{FacePose, TrackerShared};

/// Share of the head turn done by the neck; the head bone does the rest.
const NECK_SHARE: f32 = 0.4;
/// How quickly the avatar follows new tracking data (per second). It smooths
/// the steps between 30 Hz tracking updates.
const FOLLOW_RATE: f32 = 25.0;
/// How quickly the avatar returns to neutral when the face is lost.
const RETURN_RATE: f32 = 4.0;

/// The face tracker, shared with the capture and tracking threads.
#[derive(Resource, Clone)]
pub struct Tracking(pub TrackerShared);

pub struct RigPlugin;

impl Plugin for RigPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DisplayedPose>()
            .add_systems(Startup, load_expressions)
            .add_systems(
                Update,
                (
                    tracking_keys,
                    find_head_bones,
                    (follow_tracking, pose_bones, pose_expressions).chain(),
                )
                    .chain(),
            );
    }
}

/// The pose currently shown, eased toward the newest tracking result.
#[derive(Resource, Default)]
struct DisplayedPose(FacePose);

/// A bone moved by head tracking, with its rest pose.
#[derive(Component)]
struct RigBone {
    /// Rotation relative to the parent bone at rest.
    rest_local: Quat,
    /// Rotation relative to the avatar root at rest.
    rest_in_root: Quat,
    /// This bone does the part of the head turn from `from` to `to` (0 to 1).
    from: f32,
    to: f32,
}

fn tracking_keys(keys: Res<ButtonInput<KeyCode>>, tracking: Res<Tracking>) {
    if keys.just_pressed(KeyCode::KeyC) {
        tracking.0.request_recalibration();
    }
    if keys.just_pressed(KeyCode::KeyT) {
        let enabled = !tracking.0.is_enabled();
        tracking.0.set_enabled(enabled);
        info!("Face tracking {}", if enabled { "on" } else { "off" });
    }
}

/// Finds the neck and head bones once the avatar has spawned.
fn find_head_bones(
    mut commands: Commands,
    rigged: Query<(), With<RigBone>>,
    bones: Query<(Entity, &BoneName), Without<RigBone>>,
    transforms: Query<(&Transform, Option<&ChildOf>)>,
    avatars: Query<(), With<Avatar>>,
) {
    if !rigged.is_empty() {
        return;
    }
    let find = |wanted: BoneName| {
        bones
            .iter()
            .find_map(|(entity, name)| (*name == wanted).then_some(entity))
    };
    let Some(head) = find(BoneName::Head) else {
        return;
    };
    let neck = find(BoneName::Neck);

    let rest = |entity: Entity| -> Option<(Quat, Quat)> {
        let (transform, _) = transforms.get(entity).ok()?;
        Some((
            transform.rotation,
            rotation_in_root(entity, &transforms, &avatars)?,
        ))
    };
    // Wait until the bones are attached under the avatar root.
    let Some((head_local, head_root)) = rest(head) else {
        return;
    };

    let head_from = match neck.and_then(|neck| Some((neck, rest(neck)?))) {
        Some((neck, (neck_local, neck_root))) => {
            commands.entity(neck).insert(RigBone {
                rest_local: neck_local,
                rest_in_root: neck_root,
                from: 0.0,
                to: NECK_SHARE,
            });
            NECK_SHARE
        }
        None => 0.0,
    };
    commands.entity(head).insert(RigBone {
        rest_local: head_local,
        rest_in_root: head_root,
        from: head_from,
        to: 1.0,
    });
    info!(
        "Face tracking will move the {}head bone",
        if head_from > 0.0 { "neck and " } else { "" }
    );
}

/// Rotation of `entity` relative to the avatar root, from the local transforms
/// of it and its ancestors. None if it is not under an avatar yet.
fn rotation_in_root(
    entity: Entity,
    transforms: &Query<(&Transform, Option<&ChildOf>)>,
    avatars: &Query<(), With<Avatar>>,
) -> Option<Quat> {
    let mut rotation = Quat::IDENTITY;
    let mut current = entity;
    loop {
        let (transform, parent) = transforms.get(current).ok()?;
        rotation = transform.rotation * rotation;
        let parent = parent?.parent();
        if avatars.contains(parent) {
            return Some(rotation);
        }
        current = parent;
    }
}

/// Eases the displayed pose toward the newest tracking result, or back to
/// neutral when no face is tracked.
fn follow_tracking(time: Res<Time>, tracking: Res<Tracking>, mut shown: ResMut<DisplayedPose>) {
    let state = tracking.0.state();
    let (target, rate) = if state.tracking {
        (state.pose, FOLLOW_RATE)
    } else {
        (FacePose::default(), RETURN_RATE)
    };
    let k = 1.0 - (-rate * time.delta_secs()).exp();
    let p = &mut shown.0;
    p.yaw += (target.yaw - p.yaw) * k;
    p.pitch += (target.pitch - p.pitch) * k;
    p.roll += (target.roll - p.roll) * k;
    p.mouth_open += (target.mouth_open - p.mouth_open) * k;
    p.blink_left += (target.blink_left - p.blink_left) * k;
    p.blink_right += (target.blink_right - p.blink_right) * k;
}

fn pose_bones(
    shown: Res<DisplayedPose>,
    avatars: Query<&Transform, (With<Avatar>, Without<RigBone>)>,
    mut bones: Query<(&RigBone, &mut Transform)>,
) {
    let Ok(avatar) = avatars.single() else {
        return;
    };
    let p = shown.0;
    // The turn in world space, for an avatar facing the camera (+Z)...
    let world = Quat::from_euler(EulerRot::YXZ, p.yaw, p.pitch, p.roll);
    // ...expressed in the avatar root's space, which may be turned around.
    let root = avatar.rotation.inverse() * world * avatar.rotation;

    for (bone, mut transform) in &mut bones {
        // This bone's part of the turn: from `from` to `to` of the full turn.
        let part =
            Quat::IDENTITY.slerp(root, bone.from).inverse() * Quat::IDENTITY.slerp(root, bone.to);
        // Apply the turn in avatar-root space, converted to the bone's space.
        let in_bone = bone.rest_in_root.inverse() * part * bone.rest_in_root;
        let rotation = bone.rest_local * in_bone;
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
    }
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

/// One morph target driven by an expression.
#[derive(Debug, Clone, PartialEq)]
struct Bind {
    /// Name of the glTF node that has the mesh.
    node: String,
    morph: usize,
    weight: f32,
}

#[derive(Resource, Debug, Default, PartialEq)]
struct ExpressionBinds {
    mouth: Vec<Bind>,
    blink: Vec<Bind>,
    blink_left: Vec<Bind>,
    blink_right: Vec<Bind>,
}

impl ExpressionBinds {
    fn is_empty(&self) -> bool {
        self.mouth.is_empty()
            && self.blink.is_empty()
            && self.blink_left.is_empty()
            && self.blink_right.is_empty()
    }
}

fn load_expressions(mut commands: Commands) {
    let path = avatar::avatar_path();
    let binds = avatar::read_glb_json(&path)
        .and_then(|json| serde_json::from_slice::<Value>(&json).ok())
        .map(|json| parse_expressions(&json))
        .unwrap_or_default();
    if binds.is_empty() {
        warn!("The avatar has no mouth or blink expressions; only the head will move");
    } else {
        info!(
            "Avatar expressions: mouth {}, blink {}, blink left {}, blink right {}",
            !binds.mouth.is_empty(),
            !binds.blink.is_empty(),
            !binds.blink_left.is_empty(),
            !binds.blink_right.is_empty(),
        );
    }
    commands.insert_resource(binds);
}

/// Reads the mouth and blink expressions from VRM 0.x or VRM 1.0 JSON.
fn parse_expressions(json: &Value) -> ExpressionBinds {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    // bevy_gltf_kun names unnamed nodes "Node{index}".
    let node_name = |i: usize| -> String {
        nodes
            .get(i)
            .and_then(|n| n["name"].as_str())
            .map_or_else(|| format!("Node{i}"), str::to_owned)
    };
    let index = |v: &Value| v.as_u64().and_then(|i| usize::try_from(i).ok());
    let mut out = ExpressionBinds::default();

    // VRM 0.x: blend shape groups bind (mesh, morph index, weight 0..100).
    if let Some(groups) =
        json["extensions"]["VRM"]["blendShapeMaster"]["blendShapeGroups"].as_array()
    {
        for group in groups {
            let preset = group["presetName"].as_str().unwrap_or("").to_lowercase();
            let list = match preset.as_str() {
                "a" => &mut out.mouth,
                "blink" => &mut out.blink,
                "blink_l" => &mut out.blink_left,
                "blink_r" => &mut out.blink_right,
                _ => continue,
            };
            for bind in group["binds"].as_array().into_iter().flatten() {
                let (Some(mesh), Some(morph)) = (index(&bind["mesh"]), index(&bind["index"]))
                else {
                    continue;
                };
                let weight = bind["weight"].as_f64().unwrap_or(100.0) as f32 / 100.0;
                // A mesh can be used by several nodes; drive all of them.
                for (i, node) in nodes.iter().enumerate() {
                    if index(&node["mesh"]) == Some(mesh) {
                        list.push(Bind {
                            node: node_name(i),
                            morph,
                            weight,
                        });
                    }
                }
            }
        }
    }

    // VRM 1.0: preset expressions bind (node, morph index, weight 0..1).
    if let Some(presets) = json["extensions"]["VRMC_vrm"]["expressions"]["preset"].as_object() {
        for (name, expression) in presets {
            let list = match name.as_str() {
                "aa" => &mut out.mouth,
                "blink" => &mut out.blink,
                "blinkLeft" => &mut out.blink_left,
                "blinkRight" => &mut out.blink_right,
                _ => continue,
            };
            for bind in expression["morphTargetBinds"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let (Some(node), Some(morph)) = (index(&bind["node"]), index(&bind["index"]))
                else {
                    continue;
                };
                list.push(Bind {
                    node: node_name(node),
                    morph,
                    weight: bind["weight"].as_f64().unwrap_or(1.0) as f32,
                });
            }
        }
    }
    out
}

fn pose_expressions(
    shown: Res<DisplayedPose>,
    binds: Option<Res<ExpressionBinds>>,
    mut meshes: Query<(&Name, &mut MorphWeights)>,
    mut values: Local<Vec<f32>>,
) {
    let Some(binds) = binds else {
        return;
    };
    if binds.is_empty() {
        return;
    }
    let p = shown.0;
    let separate_eyes = !binds.blink_left.is_empty() && !binds.blink_right.is_empty();
    let both_eyes = (p.blink_left + p.blink_right) / 2.0;
    let (blink, left, right) = if separate_eyes {
        (0.0, p.blink_left, p.blink_right)
    } else {
        (both_eyes, 0.0, 0.0)
    };
    let driven = [
        (&binds.mouth, p.mouth_open),
        (&binds.blink, blink),
        (&binds.blink_left, left),
        (&binds.blink_right, right),
    ];

    for (name, mut weights) in &mut meshes {
        let name = name.as_str();
        if !driven
            .iter()
            .any(|(list, _)| list.iter().any(|b| b.node == name))
        {
            continue;
        }
        // Start from the current weights, zero the ones we drive, then add.
        values.clear();
        values.extend_from_slice(weights.weights());
        for (list, _) in &driven {
            for bind in list.iter().filter(|b| b.node == name) {
                if let Some(v) = values.get_mut(bind.morph) {
                    *v = 0.0;
                }
            }
        }
        for (list, amount) in &driven {
            for bind in list.iter().filter(|b| b.node == name) {
                if let Some(v) = values.get_mut(bind.morph) {
                    *v = (*v + bind.weight * amount).clamp(0.0, 1.0);
                }
            }
        }
        // Only write when something changed, so the mesh is not re-uploaded.
        if weights.weights() != values.as_slice() {
            weights.weights_mut().copy_from_slice(&values);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vrm0_expressions() {
        let json: Value = serde_json::from_str(
            r#"{
              "nodes": [{"name": "Body", "mesh": 0}, {"name": "Hair"}, {"mesh": 0}],
              "extensions": {"VRM": {"blendShapeMaster": {"blendShapeGroups": [
                {"presetName": "a", "binds": [{"mesh": 0, "index": 13, "weight": 100}]},
                {"presetName": "blink", "binds": [{"mesh": 0, "index": 14, "weight": 50}]},
                {"presetName": "blink_l", "binds": []},
                {"presetName": "joy", "binds": [{"mesh": 0, "index": 1, "weight": 100}]}
              ]}}}
            }"#,
        )
        .expect("valid json");
        let binds = parse_expressions(&json);
        assert_eq!(
            binds.mouth,
            vec![
                Bind {
                    node: "Body".into(),
                    morph: 13,
                    weight: 1.0
                },
                Bind {
                    node: "Node2".into(),
                    morph: 13,
                    weight: 1.0
                },
            ]
        );
        assert_eq!(binds.blink.len(), 2);
        assert!((binds.blink[0].weight - 0.5).abs() < 1e-6);
        assert!(binds.blink_left.is_empty() && binds.blink_right.is_empty());
    }

    #[test]
    fn parses_vrm1_expressions() {
        let json: Value = serde_json::from_str(
            r#"{
              "nodes": [{"name": "Face"}],
              "extensions": {"VRMC_vrm": {"expressions": {"preset": {
                "aa": {"morphTargetBinds": [{"node": 0, "index": 3, "weight": 1.0}]},
                "blinkLeft": {"morphTargetBinds": [{"node": 0, "index": 5, "weight": 0.8}]},
                "blinkRight": {"morphTargetBinds": [{"node": 0, "index": 6, "weight": 1.0}]}
              }}}}
            }"#,
        )
        .expect("valid json");
        let binds = parse_expressions(&json);
        assert_eq!(binds.mouth[0].morph, 3);
        assert_eq!(binds.blink_left[0].morph, 5);
        assert_eq!(binds.blink_right[0].node, "Face");
        assert!(binds.blink.is_empty());
    }

    #[test]
    fn neck_and_head_parts_compose_to_full_turn() {
        let turn = Quat::from_euler(EulerRot::YXZ, 0.6, -0.3, 0.2);
        let part = |from: f32, to: f32| {
            Quat::IDENTITY.slerp(turn, from).inverse() * Quat::IDENTITY.slerp(turn, to)
        };
        let combined = part(0.0, NECK_SHARE) * part(NECK_SHARE, 1.0);
        assert!(combined.angle_between(turn) < 1e-4);
    }
}
