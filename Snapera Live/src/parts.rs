//! An avatar's parts and switches (Avatar & pose, "Parts"): each mesh it's
//! made of can be shown or hidden, and an avatar that came from a Unity
//! package brings the switches of its VRChat menu (hat off, jacket off),
//! which show and hide parts or set shapes. What's as the avatar came is
//! in its file (`extras.snapera`, written by `unity_package::extras`);
//! what the user changed is in the settings, per avatar.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use bevy::mesh::morph::MorphWeights;
use bevy::prelude::*;
use serde_json::Value;

use crate::avatar::Avatar;

/// What a switch sets: shapes (the mesh's name, the shape's place in its
/// list, how far) and parts (the mesh's name, shown).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub shapes: Vec<(String, usize, f32)>,
    pub parts: Vec<(String, bool)>,
    /// Materials put on pieces of meshes: the mesh's name, which piece,
    /// which of the file's materials.
    pub materials: Vec<(String, usize, usize)>,
}

/// A switch from the avatar's own menu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Toggle {
    pub name: String,
    /// The menus it was under ("Body / Outfit").
    pub group: String,
    pub starts_on: bool,
    pub on: Effects,
    pub off: Effects,
}

/// An avatar's parts (each mesh's name, and whether it's shown as the
/// avatar came) and switches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AvatarParts {
    /// The avatar's file these are of.
    pub file: String,
    pub parts: Vec<(String, bool)>,
    pub toggles: Vec<Toggle>,
}

static CURRENT: Mutex<Option<Arc<AvatarParts>>> = Mutex::new(None);

/// The avatar in use's parts and switches, for the panel.
pub fn current() -> Arc<AvatarParts> {
    CURRENT.lock().unwrap_or_else(|p| p.into_inner()).clone().unwrap_or_default()
}

/// A file's parts and switches, from its glTF.
pub fn read(json: &Value) -> AvatarParts {
    let ours = &json["extras"]["snapera"];
    let hidden: Vec<&str> = ours["hidden"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut parts: Vec<(String, bool)> = Vec::new();
    for node in json["nodes"].as_array().into_iter().flatten() {
        if let (Some(name), true) = (node["name"].as_str(), node["mesh"].is_u64())
            && !parts.iter().any(|(n, _)| n == name)
        {
            parts.push((name.to_owned(), !hidden.contains(&name)));
        }
    }
    let effects = |v: &Value| Effects {
        shapes: v["shapes"].as_array().into_iter().flatten().filter_map(|s| Some((s[0].as_str()?.to_owned(), s[1].as_u64()? as usize, s[2].as_f64()? as f32))).collect(),
        parts: v["parts"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?.to_owned(), p[1].as_bool()?))).collect(),
        materials: v["materials"].as_array().into_iter().flatten().filter_map(|m| Some((m[0].as_str()?.to_owned(), m[1].as_u64()? as usize, m[2].as_u64()? as usize))).collect(),
    };
    let toggles = ours["toggles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            Some(Toggle {
                name: t["name"].as_str()?.to_owned(),
                group: t["group"].as_str().unwrap_or("").to_owned(),
                starts_on: t["starts_on"].as_bool().unwrap_or(false),
                on: effects(&t["on"]),
                off: effects(&t["off"]),
            })
        })
        .collect();
    AvatarParts { file: String::new(), parts, toggles }
}

/// The materials the switches want on pieces of the avatar's meshes now:
/// the avatar's file, and by (the mesh's name, which piece) which of the
/// file's materials. Kept for `vrm1_support`, which puts them on.
pub type WantedMaterials = (String, BTreeMap<(String, usize), usize>);

static MATERIALS: Mutex<Option<Arc<WantedMaterials>>> = Mutex::new(None);

pub fn wanted_materials() -> Arc<WantedMaterials> {
    MATERIALS.lock().unwrap_or_else(|p| p.into_inner()).clone().unwrap_or_default()
}

/// The materials these switches want (a switch not touched is as it
/// starts; later switches win).
pub fn materials_wanted(of: &AvatarParts, switches: &BTreeMap<String, bool>) -> BTreeMap<(String, usize), usize> {
    let mut out = BTreeMap::new();
    for toggle in &of.toggles {
        let on = switches.get(&toggle.name).copied().unwrap_or(toggle.starts_on);
        for (mesh, slot, material) in if on { &toggle.on.materials } else { &toggle.off.materials } {
            out.insert((mesh.clone(), *slot), *material);
        }
    }
    out
}

/// What's shown and how far each shape is set, with these switches and
/// parts as the user has them (a switch not touched is as it starts; a
/// part not touched is as the switches leave it).
pub fn wanted(of: &AvatarParts, switches: &BTreeMap<String, bool>, shown: &BTreeMap<String, bool>) -> (BTreeMap<String, bool>, BTreeMap<(String, usize), f32>) {
    let mut parts: BTreeMap<String, bool> = of.parts.iter().cloned().collect();
    let mut shapes = BTreeMap::new();
    for toggle in &of.toggles {
        let on = switches.get(&toggle.name).copied().unwrap_or(toggle.starts_on);
        let effects = if on { &toggle.on } else { &toggle.off };
        for (mesh, index, amount) in &effects.shapes {
            shapes.insert((mesh.clone(), *index), *amount);
        }
        for (mesh, show) in &effects.parts {
            parts.insert(mesh.clone(), *show);
        }
    }
    for (mesh, show) in shown {
        if parts.contains_key(mesh) {
            parts.insert(mesh.clone(), *show);
        }
    }
    (parts, shapes)
}

pub struct PartsPlugin;

impl Plugin for PartsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (read_parts, apply_parts).chain());
    }
}

/// Reads the avatar's parts and switches when the avatar changes.
fn read_parts(settings: Res<crate::persist::AppSettings>, mut last: Local<Option<String>>) {
    let file = &settings.0.avatar.file;
    if last.as_deref() == Some(file.as_str()) {
        return;
    }
    *last = Some(file.clone());
    let mut parts = std::fs::read(crate::avatar::asset_file_path(file))
        .ok()
        .and_then(|bytes| snapera_shared::edits::GlbDoc::parse(&bytes).ok())
        .map(|doc| read(&doc.json))
        .unwrap_or_default();
    parts.file = file.clone();
    *CURRENT.lock().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(parts));
}

/// Shows and hides the avatar's parts and sets its switches' shapes.
#[allow(clippy::too_many_arguments)]
fn apply_parts(
    settings: Res<crate::persist::AppSettings>,
    avatars: Query<Entity, With<Avatar>>,
    children: Query<&Children>,
    names: Query<&Name>,
    meshes: Query<(), With<Mesh3d>>,
    mut shown: Query<&mut Visibility>,
    mut morphs: Query<&mut MorphWeights>,
    mut wait: Local<f32>,
    mut last: Local<(BTreeMap<String, bool>, BTreeMap<String, bool>)>,
    time: Res<Time>,
) {
    let avatar = &settings.0.avatar;
    // (A few times a second, and at once when a switch is turned: an
    // avatar's meshes arrive a little after it does.)
    let turned = last.0 != avatar.toggles || last.1 != avatar.parts;
    *wait -= time.delta_secs();
    if !turned && *wait > 0.0 {
        return;
    }
    *wait = 0.25;
    if turned {
        *last = (avatar.toggles.clone(), avatar.parts.clone());
    }
    let parts = current();
    if parts.file == avatar.file {
        let wanted = materials_wanted(&parts, &avatar.toggles);
        let mut kept = MATERIALS.lock().unwrap_or_else(|p| p.into_inner());
        if kept.as_ref().is_none_or(|k| k.0 != parts.file || k.1 != wanted) {
            *kept = Some(Arc::new((parts.file.clone(), wanted)));
        }
    }
    if parts.file != avatar.file || (parts.toggles.is_empty() && avatar.parts.is_empty() && parts.parts.iter().all(|(_, show)| *show)) {
        return;
    }
    let (want_shown, want_shapes) = wanted(&parts, &avatar.toggles, &avatar.parts);
    let mut todo: Vec<Entity> = avatars.iter().collect();
    while let Some(entity) = todo.pop() {
        let kids: Vec<Entity> = children.get(entity).map(|c| c.iter().collect()).unwrap_or_default();
        todo.extend(kids.iter().copied());
        let Ok(name) = names.get(entity) else { continue };
        // (A mesh's own object: a bone can have the same name.)
        if !kids.iter().any(|k| meshes.contains(*k)) && !morphs.contains(entity) {
            continue;
        }
        if let Some(show) = want_shown.get(name.as_str())
            && let Ok(mut visibility) = shown.get_mut(entity)
        {
            let want = if *show { Visibility::Inherited } else { Visibility::Hidden };
            if *visibility != want {
                *visibility = want;
            }
        }
        if let Ok(mut weights) = morphs.get_mut(entity) {
            for ((_, index), amount) in want_shapes.range((name.as_str().to_owned(), 0)..=(name.as_str().to_owned(), usize::MAX)) {
                if weights.weights().get(*index).is_some_and(|now| (now - amount).abs() > 1e-4) {
                    weights.weights_mut()[*index] = *amount;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_parts_and_switches_and_what_they_want() {
        let json = serde_json::json!({
            "nodes": [{ "name": "Body", "mesh": 0 }, { "name": "Hat", "mesh": 1 }, { "name": "Spare", "mesh": 2 }, { "name": "Hips" }],
            "extras": { "snapera": {
                "hidden": ["Spare"],
                "toggles": [{ "name": "Hat off", "group": "Body", "starts_on": false,
                    "on": { "shapes": [["Body", 3, 1.0]], "parts": [["Hat", false]], "materials": [["Body", 0, 7]] },
                    "off": { "shapes": [["Body", 3, 0.0]], "parts": [["Hat", true]] } }],
            } },
        });
        let parts = read(&json);
        assert_eq!(parts.parts, vec![("Body".to_owned(), true), ("Hat".to_owned(), true), ("Spare".to_owned(), false)]);
        assert_eq!(parts.toggles[0].on.shapes, vec![("Body".to_owned(), 3, 1.0)]);
        // As it came: the hat on, the spare part off, the shape at none.
        let (shown, shapes) = wanted(&parts, &BTreeMap::new(), &BTreeMap::new());
        assert_eq!((shown["Hat"], shown["Spare"], shapes[&("Body".to_owned(), 3)]), (true, false, 0.0));
        // The switch on, and the spare part shown by hand.
        let (shown, shapes) = wanted(&parts, &[("Hat off".to_owned(), true)].into(), &[("Spare".to_owned(), true)].into());
        assert_eq!((shown["Hat"], shown["Spare"], shapes[&("Body".to_owned(), 3)]), (false, true, 1.0));
        assert!(materials_wanted(&parts, &BTreeMap::new()).is_empty());
        assert_eq!(materials_wanted(&parts, &[("Hat off".to_owned(), true)].into())[&("Body".to_owned(), 0)], 7);
    }
}
