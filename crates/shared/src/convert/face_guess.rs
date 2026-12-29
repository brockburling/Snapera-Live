//! Which of a character's unnamed face shapes is the blink and which the
//! mouth, worked out from what each one moves.
//!
//! Sites like Sketchfab drop the shapes' names, so `glb_avatar` can't tell
//! them by name. Here each shape is looked at instead: where on the face
//! its points are (by the eyes, or below them), and what it does there.
//! One that brings an eye's upper lid furthest down is a blink; one that opens the
//! mouth is "aa", one that opens and narrows it "oh", one that only
//! narrows it "ou", one that only widens it "ih", one that lifts its
//! corners a smile; one that raises or lowers both brows is the brows'.
//!
//! A guess: a smiling "happy eyes" shape closes the lids too. The
//! face-shape editor shows what was picked and lets it be changed.

use std::collections::HashMap;

use bevy_math::{Mat4, Vec3};
use crate::edits::GlbDoc;

/// One face shape of one mesh: the points it moves (where they are at
/// rest, and by how much), among all the mesh's points.
struct Shape {
    node: usize,
    morph: usize,
    moves: Vec<(u32, Vec3)>,
}

struct Measured {
    node: usize,
    morph: usize,
    /// Where it moves, weighed by how much.
    at: Vec3,
    /// The share of it on the avatar's left.
    left: f32,
    /// How tall and how wide the part it moves is after, to before.
    taller: f32,
    wider: f32,
    /// The furthest any of its points goes down, and how much of all its
    /// movement is downward.
    drop: f32,
    downward: f32,
    /// The same, upward.
    rise: f32,
    upward: f32,
    /// How much of its movement is the sides of it going up (a mouth's
    /// corners, in a smile).
    corners_up: f32,
}

fn spread(values: impl Iterator<Item = f32> + Clone) -> f32 {
    let n = values.clone().count().max(1) as f32;
    let mean = values.clone().sum::<f32>() / n;
    (values.map(|v| (v - mean) * (v - mean)).sum::<f32>() / n).sqrt()
}

/// The face shapes found by what they move, as (node, morph) per VRM
/// expression. `eyes`: the eye bones' nodes (left, right), if there are.
pub fn guess(doc: &GlbDoc, world: &[Mat4], eyes: Option<(usize, usize)>) -> HashMap<String, Vec<(usize, usize)>> {
    let json = &doc.json;
    // Every mesh with shapes: its points at rest, and its shapes.
    let mut meshes: Vec<(Vec<Vec3>, Vec<Shape>)> = Vec::new();
    for (node_index, node) in json["nodes"].as_array().into_iter().flatten().enumerate() {
        let Some(mesh) = node["mesh"].as_u64().map(|m| m as usize) else { continue };
        let by: Option<Vec<Mat4>> = node["skin"].as_u64().map(|skin| {
            let skin = &json["skins"][skin as usize];
            let binds = crate::convert::decals::numbers(doc, &skin["inverseBindMatrices"], 16, false).unwrap_or_default();
            skin["joints"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(i, joint)| {
                    let bind = binds.get(i * 16..i * 16 + 16).map_or(Mat4::IDENTITY, Mat4::from_cols_slice);
                    world.get(joint.as_u64().unwrap_or(0) as usize).copied().unwrap_or(Mat4::IDENTITY) * bind
                })
                .collect()
        });
        let own = world.get(node_index).copied().unwrap_or(Mat4::IDENTITY);
        let mut points: Vec<Vec3> = Vec::new();
        let mut shapes: Vec<Shape> = Vec::new();
        for primitive in json["meshes"][mesh]["primitives"].as_array().into_iter().flatten() {
            let Some(targets) = primitive["targets"].as_array().filter(|t| !t.is_empty()) else { continue };
            let attributes = &primitive["attributes"];
            let Some(positions) = crate::convert::decals::numbers(doc, &attributes["POSITION"], 3, false) else { continue };
            let count = positions.len() / 3;
            let joints = crate::convert::decals::numbers(doc, &attributes["JOINTS_0"], 4, false).filter(|j| j.len() == count * 4);
            let weights = crate::convert::decals::numbers(doc, &attributes["WEIGHTS_0"], 4, true).filter(|w| w.len() == count * 4);
            // How each point is moved at rest.
            let placed: Vec<Mat4> = (0..count)
                .map(|i| match (&by, &joints, &weights) {
                    (Some(by), Some(j), Some(w)) => {
                        let at = i * 4;
                        crate::convert::decals::moved(by, [j[at] as u16, j[at + 1] as u16, j[at + 2] as u16, j[at + 3] as u16], [w[at], w[at + 1], w[at + 2], w[at + 3]])
                    }
                    _ => own,
                })
                .collect();
            let first = points.len() as u32;
            points.extend((0..count).map(|i| placed[i].transform_point3(Vec3::new(positions[i * 3], positions[i * 3 + 1], positions[i * 3 + 2]))));
            for (morph, target) in targets.iter().enumerate() {
                let Some(moved) = crate::convert::decals::numbers(doc, &target["POSITION"], 3, false).filter(|m| m.len() == count * 3) else { continue };
                let moves: Vec<(u32, Vec3)> = (0..count)
                    .filter_map(|i| {
                        let by = placed[i].transform_vector3(Vec3::new(moved[i * 3], moved[i * 3 + 1], moved[i * 3 + 2]));
                        (by.length_squared() > 1e-12).then_some((first + i as u32, by))
                    })
                    .collect();
                match shapes.iter_mut().find(|s| s.morph == morph) {
                    Some(shape) => shape.moves.extend(moves),
                    None => shapes.push(Shape { node: node_index, morph, moves }),
                }
            }
        }
        if !shapes.is_empty() {
            meshes.push((points, shapes));
        }
    }
    if meshes.is_empty() {
        return HashMap::new();
    }
    // The eyes: the bones', or reckoned from everything the shapes move
    // (the face: eyes a little above its middle, a third of it apart).
    let place = |node: usize| world.get(node).map(|m| m.w_axis.truncate());
    let (left_eye, right_eye) = match eyes.and_then(|(l, r)| Some((place(l)?, place(r)?))).filter(|(l, r)| l.distance(*r) > 1e-4) {
        Some(found) => found,
        None => {
            let moved = meshes.iter().flat_map(|(points, shapes)| shapes.iter().flat_map(|s| s.moves.iter().map(|(i, _)| points[*i as usize])));
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for p in moved {
                low = low.min(p);
                high = high.max(p);
            }
            if high.x <= low.x {
                return HashMap::new();
            }
            let (middle, size) = ((low + high) / 2.0, high - low);
            let y = low.y + size.y * 0.62;
            (Vec3::new(middle.x + size.x * 0.17, y, middle.z), Vec3::new(middle.x - size.x * 0.17, y, middle.z))
        }
    };
    let between = left_eye.distance(right_eye);
    let middle = (left_eye + right_eye) / 2.0;
    let to_left = (left_eye - right_eye).normalize_or_zero();

    let mut measured: Vec<Measured> = Vec::new();
    for (points, shapes) in &meshes {
        // What a shape must move to count: more than a blemish.
        let strongest = shapes.iter().map(|s| s.moves.iter().map(|(_, d)| d.length()).fold(0.0, f32::max)).fold(0.0, f32::max);
        for shape in shapes {
            let much: f32 = shape.moves.iter().map(|(_, d)| d.length()).sum();
            let reach = shape.moves.iter().map(|(_, d)| d.length()).fold(0.0, f32::max);
            if shape.moves.len() < 3 || reach < strongest * 0.08 || reach < between * 0.01 {
                continue;
            }
            let at = shape.moves.iter().map(|(i, d)| points[*i as usize] * d.length()).sum::<Vec3>() / much;
            let left = shape.moves.iter().filter(|(i, _)| (points[*i as usize] - middle).dot(to_left) > 0.0).map(|(_, d)| d.length()).sum::<f32>() / much;
            // The part of the face it's on: the box of what it moves much,
            // a little wider, with the points in it that it leaves alone
            // (an opening mouth is a lip that stays and a jaw that goes).
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for (i, d) in &shape.moves {
                if d.length() > reach * 0.25 {
                    low = low.min(points[*i as usize]);
                    high = high.max(points[*i as usize]);
                }
            }
            let grow = (high - low) * 0.25 + Vec3::splat(between * 0.05);
            let (low, high) = (low - grow, high + grow);
            let by: HashMap<u32, Vec3> = shape.moves.iter().copied().collect();
            let part: Vec<(Vec3, Vec3)> = points
                .iter()
                .enumerate()
                .filter(|(_, p)| p.cmpge(low).all() && p.cmple(high).all())
                .map(|(i, p)| (*p, by.get(&(i as u32)).copied().unwrap_or(Vec3::ZERO)))
                .collect();
            let across = |v: Vec3| (v - middle).dot(to_left);
            let taller = spread(part.iter().map(|(p, d)| p.y + d.y)) / spread(part.iter().map(|(p, _)| p.y)).max(1e-6);
            let wider = spread(part.iter().map(|(p, d)| across(*p + *d))) / spread(part.iter().map(|(p, _)| across(*p))).max(1e-6);
            let drop = shape.moves.iter().map(|(_, d)| -d.y).fold(0.0, f32::max);
            let downward = shape.moves.iter().map(|(_, d)| (-d.y).max(0.0)).sum::<f32>() / much;
            let rise = shape.moves.iter().map(|(_, d)| d.y).fold(0.0, f32::max);
            let upward = shape.moves.iter().map(|(_, d)| d.y.max(0.0)).sum::<f32>() / much;
            let corners_up = shape.moves.iter().filter(|(i, _)| across(points[*i as usize]).abs() > between * 0.3).map(|(_, d)| d.y.max(0.0)).sum::<f32>() / much;
            measured.push(Measured { node: shape.node, morph: shape.morph, at, left, taller, wider, drop, downward, rise, upward, corners_up });
        }
    }

    let mut out: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    let mut nodes: Vec<usize> = measured.iter().map(|m| m.node).collect();
    nodes.sort_unstable();
    nodes.dedup();
    for node in nodes {
        let of_mesh: Vec<&Measured> = measured.iter().filter(|m| m.node == node).collect();
        let height = |m: &Measured| (m.at.y - middle.y) / between;
        // (At the eyes, not up at the brows.)
        let by_eyes = |m: &&&Measured| (-0.25..0.3).contains(&height(m));
        let by_mouth = |m: &&&Measured| (-2.8..-0.55).contains(&height(m)) && (0.3..0.7).contains(&m.left);
        let mut taken: Vec<usize> = Vec::new();
        // Blinks: of the shapes at the eyes that mostly move down, the
        // one whose lid comes down furthest (looking down lowers the lids
        // too, but less), for both eyes and for each.
        for (name, sides) in [("blink", 0.35..0.65), ("blinkLeft", 0.85..1.01), ("blinkRight", -0.01..0.15)] {
            let best = of_mesh
                .iter()
                .filter(by_eyes)
                .filter(|m| sides.contains(&m.left) && m.downward > 0.55 && m.drop > between * 0.06 && !taken.contains(&m.morph))
                .max_by(|a, b| a.drop.total_cmp(&b.drop));
            if let Some(best) = best {
                taken.push(best.morph);
                out.entry(name.to_owned()).or_default().push((best.node, best.morph));
            }
        }
        // The mouth: what opens it most; then what opens and narrows it,
        // only narrows it, only widens it.
        type Fits = fn(&Measured) -> Option<f32>;
        // (A smile before "ih": both widen the mouth, but only a smile
        // lifts its corners.)
        let mouths: [(&str, Fits); 5] = [
            ("aa", |m| (m.taller > 1.2 && (0.85..1.2).contains(&m.wider)).then_some(m.taller - 1.0)),
            ("oh", |m| (m.taller > 1.08 && m.wider < 0.93).then_some((m.taller - 1.0) + (1.0 - m.wider))),
            ("ou", |m| (m.wider < 0.9 && m.taller <= 1.2).then_some(1.0 - m.wider)),
            ("smile", |m| (m.corners_up > 0.3 && m.wider > 1.0 && m.taller < 1.25).then_some(m.corners_up * m.rise)),
            ("ih", |m| (m.wider > 1.06 && m.taller < 1.2).then_some(m.wider - 1.0)),
        ];
        for (name, fits) in mouths {
            let best = of_mesh
                .iter()
                .filter(by_mouth)
                .filter(|m| !taken.contains(&m.morph))
                .filter_map(|m| Some((fits(m)?, *m)))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, best)) = best {
                taken.push(best.morph);
                out.entry(name.to_owned()).or_default().push((best.node, best.morph));
            }
        }
        // The brows: above the eyes, both sides alike, going up or down.
        let by_brows = |m: &&&Measured| (0.3..1.3).contains(&height(m)) && (0.3..0.7).contains(&m.left);
        if let Some(best) = of_mesh.iter().filter(by_brows).filter(|m| m.upward > 0.6 && m.rise > between * 0.04 && !taken.contains(&m.morph)).max_by(|a, b| a.rise.total_cmp(&b.rise)) {
            taken.push(best.morph);
            out.entry("browUp".to_owned()).or_default().push((best.node, best.morph));
        }
        if let Some(best) = of_mesh.iter().filter(by_brows).filter(|m| m.downward > 0.6 && m.drop > between * 0.04 && !taken.contains(&m.morph)).max_by(|a, b| a.drop.total_cmp(&b.drop)) {
            out.entry("browDown".to_owned()).or_default().push((best.node, best.morph));
        }
    }
    out
}
