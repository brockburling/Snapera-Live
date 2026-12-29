//! Sway: hair, tails, ears, skirts and ribbons that swing as the avatar
//! moves, on VRM's spring bones (`vrm1_support` runs them).
//!
//! VRM avatars say which of their bones sway. Characters made into
//! avatars here don't, so it's worked out: for MMD models, the bones its
//! physics moved (`pmx_model`); for others, the bones named for such parts
//! that aren't the avatar's own.

use std::collections::HashSet;

use serde_json::{Value, json};

/// The words in a bone's name that say it's something that sways.
const WORDS: [&str; 17] = [
    "hair", "bang", "ponytail", "twintail", "pigtail", "braid", "ahoge", "tail", "ear", "skirt", "ribbon", "cape", "cloak", "scarf", "tassel", "sleeve", "antenna",
];
/// ...unless it also has one of these (the handles riggers steer by).
const NOT: [&str; 6] = ["root", "ik", "target", "pole", "ctrl", "control"];

/// A name's words, in small letters: split at anything that isn't a
/// letter and where a capital starts a new one ("LeftForeArm" is left,
/// fore, arm: no "ear" in it).
fn words(name: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut was_lower = false;
    for c in name.chars() {
        if !c.is_alphabetic() {
            out.push(String::new());
            was_lower = false;
            continue;
        }
        if c.is_uppercase() && was_lower {
            out.push(String::new());
        }
        was_lower = c.is_lowercase();
        out.last_mut().expect("never empty").extend(c.to_lowercase());
    }
    out.retain(|w| !w.is_empty());
    out
}

/// Whether a bone's name says it sways: one of its words is one of
/// `WORDS` (or starts with a longer one: "hairback").
fn named_for_sway(name: &str) -> bool {
    let words = words(name);
    let is = |list: &[&str]| words.iter().any(|w| list.iter().any(|l| w == l || w.strip_suffix('s') == Some(l) || (l.len() >= 4 && w.starts_with(l))));
    is(&WORDS) && !words.iter().any(|w| NOT.contains(&w.as_str()))
}

/// The bones of a character that sway, by their names: skin bones that
/// aren't `own` (the avatar's body), named for a part that sways, and the
/// bones hanging from those.
pub fn by_name(json: &Value, own: &HashSet<usize>) -> HashSet<usize> {
    let nodes = json["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let joints: HashSet<usize> = json["skins"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["joints"].as_array().into_iter().flatten())
        .filter_map(|j| j.as_u64().map(|j| j as usize))
        .collect();
    // (Nothing under a hand or a foot: fingers and toes aren't hair.)
    let mut out = HashSet::new();
    let mut todo: Vec<(usize, bool)> = Vec::new();
    let mut has_parent = vec![false; nodes.len()];
    for node in nodes {
        for child in node["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            if let Some(slot) = has_parent.get_mut(child as usize) {
                *slot = true;
            }
        }
    }
    todo.extend((0..nodes.len()).filter(|i| !has_parent[*i]).map(|i| (i, false)));
    let mut seen = 0;
    while let Some((i, under)) = todo.pop() {
        seen += 1;
        if seen > nodes.len() * 2 {
            break;
        }
        let named = named_for_sway(nodes[i]["name"].as_str().unwrap_or(""));
        let sways = !own.contains(&i) && joints.contains(&i) && (under || named);
        if sways {
            out.insert(i);
        }
        for child in nodes[i]["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            if (child as usize) < nodes.len() {
                todo.push((child as usize, sways));
            }
        }
    }
    out
}

/// Writes the springs for these bones into the file: a spring for each
/// run of them from a bone that doesn't sway down to its tip. Returns how
/// many.
pub fn add_springs(json: &mut Value, swaying: &HashSet<usize>) -> usize {
    add_springs_with(json, swaying, &std::collections::HashMap::new())
}

/// How one swaying bone moves, as VRM's springs have it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    /// How hard it's pulled back to where it was made.
    pub stiffness: f32,
    /// How much it's pulled down (below 0: up).
    pub gravity: f32,
    /// How quickly its swing dies away, 0 to 1.
    pub drag: f32,
    /// How thick it is, in meters.
    pub radius: f32,
}

impl Default for Feel {
    fn default() -> Self {
        Self { stiffness: 1.0, gravity: 0.1, drag: 0.4, radius: 0.02 }
    }
}

/// The same, with how each bone moves where that's known (the rest move
/// as `Feel::default`).
pub fn add_springs_with(json: &mut Value, swaying: &HashSet<usize>, feels: &std::collections::HashMap<usize, Feel>) -> usize {
    if swaying.is_empty() || json["extensions"]["VRMC_springBone"].is_object() {
        return 0;
    }
    let count = json["nodes"].as_array().map_or(0, Vec::len);
    let children = |json: &Value, i: usize| -> Vec<usize> {
        json["nodes"][i]["children"].as_array().into_iter().flatten().filter_map(|c| c.as_u64().map(|c| c as usize)).filter(|c| *c < count).collect()
    };
    let mut parent = vec![None; count];
    for i in 0..count {
        for child in children(json, i) {
            parent[child] = Some(i);
        }
    }
    let mut tops: Vec<usize> = swaying.iter().copied().filter(|b| *b < count && !parent[*b].is_some_and(|p| swaying.contains(&p))).collect();
    tops.sort_unstable();
    let mut springs = Vec::new();
    // Each way down from a top is a spring of its own (a braid that
    // splits in two is two).
    let mut runs: Vec<Vec<usize>> = tops.into_iter().map(|t| vec![t]).collect();
    while let Some(mut run) = runs.pop() {
        loop {
            let last = *run.last().expect("a run has a bone");
            let next: Vec<usize> = children(json, last).into_iter().filter(|c| swaying.contains(c) && !run.contains(c)).collect();
            match next.as_slice() {
                [] => break,
                [one] => run.push(*one),
                [first, others @ ..] => {
                    runs.extend(others.iter().map(|o| vec![*o]));
                    run.push(*first);
                }
            }
            if run.len() > 64 {
                break;
            }
        }
        // The tip the last bone points at: its child, or one made for it,
        // as far again as the bone is from its parent.
        let last = *run.last().expect("a run has a bone");
        let tip = match children(json, last).first() {
            Some(child) => *child,
            None => {
                let t = &json["nodes"][last]["translation"];
                let at = [t[0].as_f64().unwrap_or(0.0), t[1].as_f64().unwrap_or(0.0), t[2].as_f64().unwrap_or(0.0)];
                let far = at.iter().map(|v| v * v).sum::<f64>().sqrt();
                // (Straight down, for a bone that sits on its parent.)
                let at = if far > 1e-5 { at } else { [0.0, -0.05, 0.0] };
                let name = format!("{}_end", json["nodes"][last]["name"].as_str().unwrap_or("bone"));
                let Some(nodes) = json["nodes"].as_array_mut() else { break };
                nodes.push(json!({ "name": name, "translation": at }));
                let tip = nodes.len() - 1;
                match nodes[last]["children"].as_array_mut() {
                    Some(list) => list.push(json!(tip)),
                    None => nodes[last]["children"] = json!([tip]),
                }
                tip
            }
        };
        let joint = |node: usize| {
            let feel = feels.get(&node).copied().unwrap_or_default();
            let down = if feel.gravity < 0.0 { 1.0 } else { -1.0 };
            json!({ "node": node, "hitRadius": feel.radius, "stiffness": feel.stiffness, "gravityPower": feel.gravity.abs(), "gravityDir": [0.0, down, 0.0], "dragForce": feel.drag })
        };
        let mut joints: Vec<Value> = run.iter().map(|b| joint(*b)).collect();
        joints.push(json!({ "node": tip }));
        let name = json["nodes"][run[0]]["name"].as_str().unwrap_or("spring").to_owned();
        springs.push(json!({ "name": name, "joints": joints }));
    }
    if springs.is_empty() {
        return 0;
    }
    let made = springs.len();
    if !json["extensions"].is_object() {
        json["extensions"] = json!({});
    }
    json["extensions"]["VRMC_springBone"] = json!({ "specVersion": "1.0", "springs": springs });
    let mut used = json["extensionsUsed"].as_array().cloned().unwrap_or_default();
    if !used.iter().any(|u| u == "VRMC_springBone") {
        used.push(json!("VRMC_springBone"));
        json["extensionsUsed"] = Value::Array(used);
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_sways_and_springs_it() {
        let mut json = json!({
            "nodes": [
                { "name": "Hips", "children": [1, 4] },
                { "name": "Head", "children": [2] },
                { "name": "Hair_Back_01", "children": [3], "translation": [0.0, 0.1, -0.1] },
                { "name": "Hair_Back_02", "translation": [0.0, -0.2, 0.0] },
                { "name": "LeftHand", "children": [5] },
                { "name": "Thumb_Detail" },
            ],
            "skins": [{ "joints": [0, 1, 2, 3, 4, 5] }],
        });
        let own: HashSet<usize> = [0, 1, 4].into();
        let swaying = by_name(&json, &own);
        assert_eq!(swaying, [2, 3].into());
        assert_eq!(add_springs(&mut json, &swaying), 1);
        let joints = json["extensions"]["VRMC_springBone"]["springs"][0]["joints"].as_array().unwrap().clone();
        // The two bones, and a tip made for the last.
        assert_eq!(joints.len(), 3);
        assert_eq!(json["nodes"][6]["name"], "Hair_Back_02_end");
        assert_eq!(json["nodes"][3]["children"][0], 6);
        assert!(named_for_sway("J_Sec_Hair1_01") && named_for_sway("Tail.002") && named_for_sway("Ears_L"));
        assert!(!named_for_sway("mixamorig:LeftForeArm") && !named_for_sway("Bear_Spine") && !named_for_sway("Tail_IK") && !named_for_sway("Retail"));
        // Not twice.
        assert_eq!(add_springs(&mut json, &swaying), 0);
    }
}
