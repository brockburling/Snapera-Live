//! Face cutouts: your real eyes and mouth from the webcam, on the avatar.
//!
//! The tracker reports where your eyes and mouth are in each camera frame.
//! Those regions are cut out of the full-resolution picture with soft edges
//! (see [`crop`]) into three small textures, shown on flat panels attached to
//! the avatar's head bone, so they turn and tilt with the head.
//!
//! In the mirror view your right eye shows on the avatar's left eye, flipped,
//! like a selfie.
//!
//! Placement is automatic by default: [`faceanchor`](crate::faceanchor) finds
//! the avatar's eyes and mouth from its blink and mouth shapes. Manual
//! placement (positions relative to the head bone) is the fallback.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::avatar::{self, Avatar, CurrentAvatar};
use crate::capture::Frame;
use crate::faceanchor::{self, Anchor, FaceAnchors};
use crate::output::OVERLAY_LAYER;
use crate::persist::AppSettings;
use crate::rig::{AvatarBones, HumanBone, Tracking};
use crate::settings::CutoutSettings;
use crate::tracking::{CUTOUT_ASPECT, FaceRegions, Region};
use bevy::camera::visibility::RenderLayers;

/// Texture sizes, in pixels. Eyes and mouth keep the cutout aspect ratio.
const EYE_TEXTURE: (u32, u32) = (160, 100);
const MOUTH_TEXTURE: (u32, u32) = (240, 150);

pub struct CutoutsPlugin;

impl Plugin for CutoutsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AvatarFace>()
            .init_resource::<HiddenFeatures>()
            .add_systems(Startup, setup_cutouts)
            .add_systems(
                Update,
                (find_avatar_face, place_cutouts, hide_avatar_features).chain(),
            );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The avatar's own left eye (shows your right eye).
    EyeLeft,
    EyeRight,
    Mouth,
}

const PARTS: [Part; 3] = [Part::EyeLeft, Part::EyeRight, Part::Mouth];

/// The three cutout textures and what's needed to show them.
#[derive(Resource)]
pub struct CutoutTextures {
    eye_left: Handle<Image>,
    eye_right: Handle<Image>,
    mouth: Handle<Image>,
    eye_mesh: Handle<Mesh>,
    mouth_mesh: Handle<Mesh>,
    materials: [Handle<StandardMaterial>; 3],
}

/// Where the current avatar's eyes and mouth are, found from its file.
#[derive(Resource, Default)]
pub struct AvatarFace {
    generation: u64,
    facing: Quat,
    anchors: Option<FaceAnchors>,
    pub status: String,
}

impl CutoutTextures {
    /// The three textures (avatar's left eye, right eye, mouth), for previews.
    pub fn images(&self) -> [&Handle<Image>; 3] {
        [&self.eye_left, &self.eye_right, &self.mouth]
    }

    fn image(&self, part: Part) -> &Handle<Image> {
        match part {
            Part::EyeLeft => &self.eye_left,
            Part::EyeRight => &self.eye_right,
            Part::Mouth => &self.mouth,
        }
    }
}

#[derive(Component)]
struct CutoutPanel(Part);

fn blank(width: u32, height: u32) -> Image {
    Image::new_fill(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        // Kept in the main world so it can be rewritten every frame.
        RenderAssetUsages::default(),
    )
}

fn setup_cutouts(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let eye_left = images.add(blank(EYE_TEXTURE.0, EYE_TEXTURE.1));
    let eye_right = images.add(blank(EYE_TEXTURE.0, EYE_TEXTURE.1));
    let mouth = images.add(blank(MOUTH_TEXTURE.0, MOUTH_TEXTURE.1));
    let material = |image: &Handle<Image>| StandardMaterial {
        base_color_texture: Some(image.clone()),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    let materials = [
        materials.add(material(&eye_left)),
        materials.add(material(&eye_right)),
        materials.add(material(&mouth)),
    ];
    // Panels are 1 unit wide; their transform scales them to the set size.
    let panel = meshes.add(Rectangle::new(1.0, 1.0 / CUTOUT_ASPECT));
    commands.insert_resource(CutoutTextures {
        eye_left,
        eye_right,
        mouth,
        eye_mesh: panel.clone(),
        mouth_mesh: panel,
        materials,
    });
}

/// Cuts `region` out of an RGBA frame into `out` (`out_w` × `out_h` RGBA),
/// with an oval mask whose edge softness is `feather` (0..1). `zoom` above 1
/// takes in more of the face around the region. `mirror` flips it sideways.
#[allow(clippy::too_many_arguments)]
pub fn crop(
    rgba: &[u8],
    width: u32,
    height: u32,
    region: &Region,
    mirror: bool,
    feather: f32,
    zoom: f32,
    out: &mut [u8],
    out_w: u32,
    out_h: u32,
) {
    let (w, h) = (width as usize, height as usize);
    let feather = feather.clamp(0.02, 1.0);
    let (sin, cos) = region.angle.sin_cos();
    let (across, down) = (region.width * zoom, region.height * zoom);
    let (most_x, most_y) = (w as f32 - 1.0, h as f32 - 1.0);
    // How far each column is from the middle: in the picture, and in the oval.
    let columns: Vec<(f32, f32)> = (0..out_w)
        .map(|x| {
            let u = (x as f32 + 0.5) / out_w as f32;
            let from_middle = if mirror { 0.5 - u } else { u - 0.5 };
            (from_middle * across, ((u - 0.5) * 2.0).powi(2))
        })
        .collect();
    for (y, row) in out.chunks_exact_mut(out_w as usize * 4).take(out_h as usize).enumerate() {
        let v = (y as f32 + 0.5) / out_h as f32;
        let (dy, oval_y) = ((v - 0.5) * down, ((v - 0.5) * 2.0).powi(2));
        for ((dx, oval_x), pixel) in columns.iter().zip(row.as_chunks_mut::<4>().0) {
            // (Pixel middles sit at half coordinates.)
            let (sx, sy) = (region.cx + dx * cos - dy * sin - 0.5, region.cy + dx * sin + dy * cos - 0.5);
            // Clear outside the oval (but with its color: the texture is
            // smoothed, and black there would leave a dark rim), and where
            // the picture ends.
            let alpha = ((1.0 - (oval_x + oval_y).sqrt()) / feather).clamp(0.0, 1.0);
            if sx < 0.0 || sy < 0.0 || sx >= most_x || sy >= most_y {
                *pixel = [0; 4];
                continue;
            }
            let (x0, y0) = (sx as usize, sy as usize);
            let (ax, ay) = (sx - x0 as f32, sy - y0 as f32);
            let top = (y0 * w + x0) * 4;
            let Some((top, bottom)) = rgba.get(top..top + 8).zip(rgba.get(top + w * 4..top + w * 4 + 8)) else {
                *pixel = [0; 4];
                continue;
            };
            let weights = [(1.0 - ax) * (1.0 - ay), ax * (1.0 - ay), (1.0 - ax) * ay, ax * ay];
            for c in 0..3 {
                let value = weights[0] * f32::from(top[c])
                    + weights[1] * f32::from(top[c + 4])
                    + weights[2] * f32::from(bottom[c])
                    + weights[3] * f32::from(bottom[c + 4]);
                pixel[c] = (value + 0.5) as u8;
            }
            pixel[3] = (alpha * 255.0 + 0.5) as u8;
        }
    }
}

/// The way across your face (from your right eye to your left) and down
/// it, in the picture, and the eye span (between the middles of the eyes):
/// what moving and sizing the cutouts is measured in.
fn face_frame(r: &FaceRegions) -> (Vec2, Vec2, Vec2, f32) {
    let across = Vec2::from_angle(r.eye_right.angle);
    let down = across.perp();
    let (right, left) = (Vec2::new(r.eye_right.cx, r.eye_right.cy), Vec2::new(r.eye_left.cx, r.eye_left.cy));
    ((right + left) / 2.0, across, down, right.distance(left).max(1.0))
}

/// The regions moved and sized as Calibrate and the fine-tuning say.
pub fn fitted(r: &FaceRegions, c: &CutoutSettings) -> FaceRegions {
    let (_, across, down, span) = face_frame(r);
    let apply = |region: &Region, [dx, dy, size]: [f32; 3], toward_nose: f32, up: f32| {
        let by = (across * (dx + toward_nose) + down * (dy - up)) * span;
        let size = size.clamp(0.3, 3.0);
        Region {
            cx: region.cx + by.x,
            cy: region.cy + by.y,
            width: region.width * size,
            height: region.height * size,
            angle: region.angle,
        }
    };
    let [nose, up] = c.eye_shift;
    FaceRegions {
        // (Your right eye is on the right of your face: toward the nose is
        // across, from it to the other eye.)
        eye_right: apply(&r.eye_right, c.fit.eye_right, nose, up),
        eye_left: apply(&r.eye_left, c.fit.eye_left, -nose, up),
        mouth: apply(&r.mouth, c.fit.mouth, 0.0, c.mouth_shift),
    }
}

/// Where the eyes and mouth are on your face in one frame: each one's
/// middle across and down from between the eyes, and its width (all in eye
/// spans). `[right eye, left eye, mouth]`.
pub fn face_shape(r: &FaceRegions) -> [Vec3; 3] {
    let (middle, across, down, span) = face_frame(r);
    let at = |region: &Region| {
        let d = Vec2::new(region.cx, region.cy) - middle;
        Vec3::new(d.dot(across) / span, d.dot(down) / span, region.width / span)
    };
    [at(&r.eye_right), at(&r.eye_left), at(&r.mouth)]
}

/// The fit from your face's shape looking straight at the camera
/// (averaged): both eyes cut out the same size and level with each other,
/// and the mouth under the middle between them.
pub fn fit_from(shape: [Vec3; 3]) -> crate::settings::CutoutFit {
    let [right, left, mouth] = shape;
    let level = (right.y + left.y) / 2.0;
    let width = (right.z + left.z) / 2.0;
    let eye = |e: Vec3| [0.0, level - e.y, if e.z > 1e-4 { width / e.z } else { 1.0 }];
    crate::settings::CutoutFit {
        eye_right: eye(right),
        eye_left: eye(left),
        mouth: [-mouth.x, 0.0, 1.0],
    }
}

/// Updates the cutout textures from a new camera frame. Called by the
/// preview system, which owns the frames.
pub fn update_textures(
    frame: &Frame,
    regions: &FaceRegions,
    settings: &CutoutSettings,
    textures: &CutoutTextures,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
) {
    let regions = &fitted(regions, settings);
    for (i, part) in PARTS.into_iter().enumerate() {
        let wanted = match part {
            Part::EyeLeft | Part::EyeRight => settings.eyes,
            Part::Mouth => settings.mouth,
        };
        if !wanted {
            continue;
        }
        // Mirror: your right eye is shown on the avatar's left eye.
        let (region, (w, h)) = match part {
            Part::EyeLeft => (&regions.eye_right, EYE_TEXTURE),
            Part::EyeRight => (&regions.eye_left, EYE_TEXTURE),
            Part::Mouth => (&regions.mouth, MOUTH_TEXTURE),
        };
        let Some(data) = images
            .get_mut(textures.image(part))
            .and_then(|image| image.data.as_mut())
        else {
            continue;
        };
        if data.len() != (w * h * 4) as usize {
            continue;
        }
        crop(
            &frame.rgba,
            frame.width,
            frame.height,
            region,
            true,
            settings.feather,
            settings.zoom,
            data,
            w,
            h,
        );
        // A material keeps the texture it was prepared with; marking it
        // changed makes it pick up the new picture.
        let _ = materials.get_mut(&textures.materials[i]);
    }
}

/// Finds the avatar's eyes and mouth whenever the avatar (or its facing)
/// changes, while face cutouts are on. (It reads the avatar's file again, so
/// it isn't done for nothing; turning cutouts on does it then.)
fn find_avatar_face(
    settings: Res<AppSettings>,
    current: Res<CurrentAvatar>,
    avatars: Query<&Avatar>,
    mut face: ResMut<AvatarFace>,
) {
    if !settings.cutouts.enabled {
        return;
    }
    let Ok(avatar) = avatars.single() else {
        return;
    };
    if face.generation == current.generation && face.facing == avatar.facing {
        return;
    }
    face.generation = current.generation;
    face.facing = avatar.facing;
    let path = avatar::asset_file_path(&current.file);
    let found = avatar::read_glb(&path).and_then(|(json, bin)| {
        let json: serde_json::Value = serde_json::from_slice(&json).ok()?;
        Some(faceanchor::find(&json, &bin, avatar.facing))
    });
    face.status = found.as_ref().map_or_else(
        || "Couldn't read the avatar file".to_owned(),
        FaceAnchors::describe,
    );
    info!("Face cutouts: {}", face.status);
    face.anchors = found;
}

/// Which avatar features are hidden, and the original mesh indices to put back.
#[derive(Resource, Default)]
struct HiddenFeatures {
    /// (avatar generation, eyes hidden, mouth hidden) last applied.
    applied: Option<(u64, bool, bool)>,
    originals: Vec<(Handle<Mesh>, Indices)>,
}

/// For each triangle, whether to keep it. Triangles of small, separate mesh
/// pieces (islands) whose center is near one of `targets` (center, radius)
/// are dropped. Vertices at the same position count as connected, so UV
/// seams don't split a piece.
fn keep_triangles(positions: &[[f32; 3]], indices: &[u32], targets: &[(Vec3, f32)]) -> Vec<bool> {
    let n = positions.len();
    // Weld vertices by position.
    let mut weld: HashMap<[i32; 3], usize> = HashMap::new();
    let rep: Vec<usize> = positions
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let key = p.map(|c| (c * 100_000.0).round() as i32);
            *weld.entry(key).or_insert(i)
        })
        .collect();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|v| rep.get(v as usize).copied().unwrap_or(0));
        for (u, v) in [(a, b), (b, c)] {
            let (ru, rv) = (root(&mut parent, u), root(&mut parent, v));
            if ru != rv {
                parent[ru] = rv;
            }
        }
    }
    // Size and center of each island.
    let mut sum: HashMap<usize, (Vec3, usize)> = HashMap::new();
    let island: Vec<usize> = (0..n).map(|i| root(&mut parent, rep[i])).collect();
    for (i, p) in positions.iter().enumerate() {
        let e = sum.entry(island[i]).or_insert((Vec3::ZERO, 0));
        e.0 += Vec3::from_array(*p);
        e.1 += 1;
    }
    // Only small pieces: never hide the main body.
    let limit = (n / 5).max(1);
    let hidden: Vec<usize> = sum
        .iter()
        .filter(|(_, (total, count))| {
            let center = *total / *count as f32;
            *count <= limit && targets.iter().any(|(t, r)| center.distance(*t) <= *r)
        })
        .map(|(id, _)| *id)
        .collect();
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| !hidden.contains(&island[tri[0] as usize % n.max(1)]))
        .collect()
}

/// Hides the avatar's own eyes and mouth while their cutouts show, by
/// removing those mesh pieces' triangles; puts them back otherwise.
#[allow(clippy::too_many_arguments)]
fn hide_avatar_features(
    settings: Res<AppSettings>,
    current: Res<CurrentAvatar>,
    face: Res<AvatarFace>,
    mut state: ResMut<HiddenFeatures>,
    mut meshes: ResMut<Assets<Mesh>>,
    mesh_entities: Query<(Entity, &Mesh3d), Without<CutoutPanel>>,
    parents: Query<&ChildOf>,
    avatars: Query<(), With<Avatar>>,
) {
    let c = &settings.cutouts;
    // Only the output avatar's: Create's copy keeps its real face.
    let hide = c.enabled && c.hide_avatar_features;
    let wanted = (current.generation, hide && c.eyes, hide && c.mouth);
    if state.applied == Some(wanted) {
        return;
    }
    // Put back anything hidden before (only for the same avatar).
    let originals = std::mem::take(&mut state.originals);
    if state
        .applied
        .is_some_and(|(g, _, _)| g == current.generation)
    {
        for (handle, indices) in originals {
            if let Some(mesh) = meshes.get_mut(&handle) {
                mesh.insert_indices(indices);
            }
        }
    }
    if !wanted.1 && !wanted.2 {
        state.applied = Some(wanted);
        return;
    }
    // Wait for the face to be found.
    let Some(anchors) = face
        .anchors
        .as_ref()
        .filter(|_| face.generation == current.generation)
    else {
        return;
    };
    let mut targets = Vec::new();
    if wanted.1 {
        targets.extend(
            [anchors.eye_left, anchors.eye_right]
                .into_iter()
                .flatten()
                .map(|a| (a.center, a.width * 0.9)),
        );
    }
    if wanted.2
        && let Some(a) = anchors.mouth
    {
        targets.push((a.center, a.width * 0.9));
    }

    // The avatar's meshes: those under the avatar root.
    let is_avatar = |mut e: Entity| loop {
        if avatars.contains(e) {
            return true;
        }
        match parents.get(e) {
            Ok(p) => e = p.parent(),
            Err(_) => return false,
        }
    };
    let mut handles: Vec<Handle<Mesh>> = mesh_entities
        .iter()
        .filter(|(e, _)| is_avatar(*e))
        .map(|(_, m)| m.0.clone())
        .collect();
    handles.sort_by_key(|h| h.id());
    handles.dedup_by_key(|h| h.id());
    if handles.is_empty() {
        // The avatar hasn't spawned its meshes yet; try again next frame.
        return;
    }

    for handle in handles {
        let Some(mesh) = meshes.get_mut(&handle) else {
            continue;
        };
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            continue;
        };
        let Some(indices) = mesh.indices().cloned() else {
            continue;
        };
        let flat: Vec<u32> = indices.iter().map(|i| i as u32).collect();
        let keep = keep_triangles(positions, &flat, &targets);
        if keep.iter().all(|k| *k) {
            continue;
        }
        let kept: Vec<u32> = flat
            .as_chunks::<3>()
            .0
            .iter()
            .zip(&keep)
            .filter(|(_, k)| **k)
            .flat_map(|(tri, _)| tri.iter().copied())
            .collect();
        mesh.insert_indices(Indices::U32(kept));
        state.originals.push((handle, indices));
    }
    state.applied = Some(wanted);
}

/// Automatic placement of one panel, in the avatar root's space.
fn auto_transform(
    part: Part,
    anchors: &FaceAnchors,
    c: &CutoutSettings,
    facing: Quat,
) -> Option<Transform> {
    let (anchor, nudge, scale): (Anchor, [f32; 3], f32) = match part {
        Part::EyeLeft => (anchors.eye_left?, c.eye_nudge, c.eye_scale),
        Part::EyeRight => {
            // Mirror the sideways nudge, so both eyes move apart or together.
            let [x, y, z] = c.eye_nudge;
            (anchors.eye_right?, [-x, y, z], c.eye_scale)
        }
        Part::Mouth => (anchors.mouth?, c.mouth_nudge, c.mouth_scale),
    };
    let to_root = facing.inverse();
    let width = anchor.width * scale.max(0.05);
    // Sit a little in front of the face, so the panel isn't inside it.
    let lift = Vec3::new(0.0, 0.0, width * 0.2);
    Some(Transform {
        translation: anchor.center + to_root * (Vec3::from_array(nudge) + lift),
        rotation: to_root,
        scale: Vec3::splat(width),
    })
}

/// Where a panel sits, in the avatar's own space relative to the head bone.
fn offset(part: Part, c: &CutoutSettings) -> (Vec3, f32) {
    match part {
        // The avatar faces +Z, so its left is +X.
        Part::EyeLeft => (
            Vec3::new(c.eye_spacing, c.eye_height, c.eye_forward),
            c.eye_size,
        ),
        Part::EyeRight => (
            Vec3::new(-c.eye_spacing, c.eye_height, c.eye_forward),
            c.eye_size,
        ),
        Part::Mouth => (
            Vec3::new(0.0, c.mouth_height, c.mouth_forward),
            c.mouth_size,
        ),
    }
}

/// Keeps the three panels attached to the head bone and placed per the settings.
#[allow(clippy::too_many_arguments)]
fn place_cutouts(
    mut commands: Commands,
    settings: Res<AppSettings>,
    tracking: Res<Tracking>,
    bones: Res<AvatarBones>,
    textures: Option<Res<CutoutTextures>>,
    face: Res<AvatarFace>,
    heads: Query<&HumanBone>,
    avatars: Query<&Avatar>,
    mut panels: Query<(
        Entity,
        &CutoutPanel,
        &ChildOf,
        &mut Transform,
        &mut Visibility,
    )>,
) {
    let Some(textures) = textures else {
        return;
    };
    let c = &settings.cutouts;
    let head = bones.by_name.get("Head").copied();

    // Remove panels that belong to an old avatar's head.
    let mut have_panels = false;
    for (entity, _, parent, _, _) in &panels {
        if Some(parent.parent()) == head {
            have_panels = true;
        } else {
            commands.entity(entity).despawn();
        }
    }

    let (Some(head), Ok(avatar)) = (head, avatars.single()) else {
        return;
    };
    let Ok(bone) = heads.get(head) else {
        return;
    };

    // Off: nothing to place. (Panels already there are only hidden.)
    if !c.enabled {
        for (.., mut visibility) in &mut panels {
            if *visibility != Visibility::Hidden {
                *visibility = Visibility::Hidden;
            }
        }
        return;
    }

    if !have_panels {
        for (i, part) in PARTS.into_iter().enumerate() {
            let mesh = if part == Part::Mouth {
                textures.mouth_mesh.clone()
            } else {
                textures.eye_mesh.clone()
            };
            commands.spawn((
                CutoutPanel(part),
                // Drawn by the overlay camera, on top of the avatar.
                RenderLayers::layer(OVERLAY_LAYER),
                Mesh3d(mesh),
                MeshMaterial3d(textures.materials[i].clone()),
                Transform::default(),
                Visibility::Hidden,
                ChildOf(head),
            ));
        }
        return;
    }

    let face_seen = tracking.0.state().regions.is_some();
    // From the avatar's own space to the head bone's space (at rest).
    let to_head = bone.rest_in_root.inverse() * avatar.facing.inverse();
    let scale = bone.scale_in_root.abs().max(1e-4);
    let head_from_root = bone.rest_matrix.inverse();
    for (_, panel, _, mut transform, mut visibility) in &mut panels {
        let part_on = match panel.0 {
            Part::EyeLeft | Part::EyeRight => c.eyes,
            Part::Mouth => c.mouth,
        };
        let auto = if c.auto_place {
            face.anchors
                .as_ref()
                .and_then(|a| auto_transform(panel.0, a, c, avatar.facing))
        } else {
            None
        };
        let placed = match auto {
            // Root-space placement, made relative to the head bone so the
            // panel follows the head.
            Some(in_root) => Transform::from_matrix(head_from_root * in_root.to_matrix()),
            None => {
                let (position, size) = offset(panel.0, c);
                Transform {
                    translation: to_head * position / scale,
                    rotation: to_head,
                    scale: Vec3::splat(size.max(0.001) / scale),
                }
            }
        };
        let vis = if c.enabled && part_on && face_seen {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != vis {
            *visibility = vis;
        }
        if *transform != placed {
            *transform = placed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((
            setup_cutouts,
            find_avatar_face,
            place_cutouts,
            hide_avatar_features,
        ));
    }

    /// On the project's own avatar: hides exactly its two eyes and its mouth.
    #[test]
    fn hides_the_project_avatar_features() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/avatar.vrm");
        let Some((json, bin)) = crate::avatar::read_glb(&path) else {
            return;
        };
        let json: serde_json::Value = serde_json::from_slice(&json).expect("json");
        let facing = Quat::from_rotation_y(std::f32::consts::PI);
        let face = faceanchor::find(&json, &bin, facing);
        let prim = &json["meshes"][0]["primitives"][0];
        let pos_acc =
            &json["accessors"][prim["attributes"]["POSITION"].as_u64().expect("pos") as usize];
        let idx_acc = &json["accessors"][prim["indices"].as_u64().expect("idx") as usize];
        let view = |acc: &serde_json::Value| {
            let v = &json["bufferViews"][acc["bufferView"].as_u64().expect("view") as usize];
            v["byteOffset"].as_u64().unwrap_or(0) as usize
                + acc["byteOffset"].as_u64().unwrap_or(0) as usize
        };
        let count = pos_acc["count"].as_u64().expect("count") as usize;
        let start = view(pos_acc);
        let positions: Vec<[f32; 3]> = (0..count)
            .map(|i| {
                let f = |k: usize| {
                    let at = start + i * 12 + k * 4;
                    f32::from_le_bytes(bin[at..at + 4].try_into().expect("4 bytes"))
                };
                [f(0), f(1), f(2)]
            })
            .collect();
        let start = view(idx_acc);
        let n = idx_acc["count"].as_u64().expect("count") as usize;
        let wide = idx_acc["componentType"].as_u64() == Some(5125);
        let indices: Vec<u32> = (0..n)
            .map(|i| {
                if wide {
                    u32::from_le_bytes(bin[start + i * 4..start + i * 4 + 4].try_into().expect("4"))
                } else {
                    u32::from(u16::from_le_bytes(
                        bin[start + i * 2..start + i * 2 + 2].try_into().expect("2"),
                    ))
                }
            })
            .collect();
        let targets: Vec<(Vec3, f32)> = [face.eye_left, face.eye_right, face.mouth]
            .into_iter()
            .flatten()
            .map(|a| (a.center, a.width * 0.9))
            .collect();
        let keep = keep_triangles(&positions, &indices, &targets);
        let hidden = keep.iter().filter(|k| !**k).count();
        println!("hidden {hidden} of {} triangles", keep.len());
        // Two eyes and a mouth: some triangles, far fewer than the whole mesh.
        assert!(hidden > 0 && hidden < keep.len() / 5, "{hidden}");
    }

    #[test]
    fn hides_only_small_pieces_near_the_targets() {
        // A big "body" quad (4 vertices) and two small "eye" triangles, one
        // near the target and one far away.
        let mut positions = vec![
            [-1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 2.0, 0.0],
            [-1.0, 2.0, 0.0],
        ];
        // Pad the body so the eye pieces count as small.
        for i in 0..20 {
            positions.push([-1.0 + i as f32 * 0.1, 0.0, 0.0]);
        }
        let eye = positions.len() as u32;
        positions.extend([[0.3, 1.5, 0.1], [0.35, 1.5, 0.1], [0.32, 1.55, 0.1]]);
        let far = positions.len() as u32;
        positions.extend([[0.0, 0.5, 0.1], [0.05, 0.5, 0.1], [0.02, 0.55, 0.1]]);
        let mut indices = vec![0, 1, 2, 0, 2, 3];
        // Connect the padding to the body.
        for i in 0..20u32 {
            indices.extend([0, 1, 4 + i]);
        }
        indices.extend([eye, eye + 1, eye + 2, far, far + 1, far + 2]);
        let keep = keep_triangles(&positions, &indices, &[(Vec3::new(0.32, 1.52, 0.1), 0.1)]);
        let n = keep.len();
        assert!(keep[..n - 2].iter().all(|k| *k), "body kept");
        assert!(!keep[n - 2], "eye near the target hidden");
        assert!(keep[n - 1], "piece far from the target kept");
    }

    /// A 4x2 frame: left half red, right half blue.
    fn two_color_frame() -> Vec<u8> {
        let mut rgba = vec![0u8; 4 * 2 * 4];
        for y in 0..2 {
            for x in 0..4 {
                let i = (y * 4 + x) * 4;
                if x < 2 {
                    rgba[i] = 255;
                } else {
                    rgba[i + 2] = 255;
                }
                rgba[i + 3] = 255;
            }
        }
        rgba
    }

    #[test]
    fn crop_mirrors_and_masks() {
        let rgba = two_color_frame();
        let region = Region {
            cx: 2.0,
            cy: 1.0,
            width: 4.0,
            height: 2.0,
            angle: 0.0,
        };
        let mut out = vec![0u8; 8 * 4 * 4];
        crop(&rgba, 4, 2, &region, true, 0.3, 1.0, &mut out, 8, 4);
        let px = |x: usize, y: usize| &out[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4];
        // Mirrored: the left of the cutout shows the right (blue) side.
        assert!(px(2, 2)[2] > px(2, 2)[0]);
        assert!(px(5, 2)[0] > px(5, 2)[2]);
        // Corners are outside the oval, so transparent; the middle is solid.
        assert_eq!(px(0, 0)[3], 0);
        assert!(px(3, 2)[3] > 200);
        // Outside the oval it's clear, but still has its color: black there
        // would show as a dark rim.
        let blue = [20u8, 40, 220, 255].repeat(40 * 20);
        let inside = Region { cx: 20.0, cy: 10.0, width: 8.0, height: 5.0, angle: 0.2 };
        crop(&blue, 40, 20, &inside, true, 0.05, 1.0, &mut out, 8, 4);
        assert_eq!(out[..4], [20, 40, 220, 0]);
        // Past the edge of the picture there's nothing to show.
        crop(&blue, 40, 20, &Region { cx: -20.0, ..inside }, true, 0.05, 1.0, &mut out, 8, 4);
        assert!(out.iter().all(|b| *b == 0));
    }

    #[test]
    fn eyes_sit_on_the_correct_side() {
        let c = CutoutSettings::default();
        assert!(offset(Part::EyeLeft, &c).0.x > 0.0);
        assert!(offset(Part::EyeRight, &c).0.x < 0.0);
        assert!(offset(Part::Mouth, &c).0.y < offset(Part::EyeLeft, &c).0.y);
    }

    #[test]
    fn calibration_levels_the_eyes_and_centres_the_mouth() {
        let region = |cx: f32, cy: f32, width: f32| Region { cx, cy, width, height: width / CUTOUT_ASPECT, angle: 0.0 };
        // Your right eye a little lower and smaller; the mouth off to one side.
        let r = FaceRegions {
            eye_right: region(100.0, 104.0, 36.0),
            eye_left: region(200.0, 100.0, 44.0),
            mouth: region(160.0, 200.0, 80.0),
        };
        let c = CutoutSettings { fit: fit_from(face_shape(&r)), ..CutoutSettings::default() };
        let after = fitted(&r, &c);
        assert!((after.eye_right.cy - after.eye_left.cy).abs() < 1e-3, "{after:?}");
        assert!((after.eye_right.width - after.eye_left.width).abs() < 1e-3);
        assert!((after.mouth.cx - 150.0).abs() < 1e-3, "{}", after.mouth.cx);
        // Measured again, it needs nothing more.
        let again = fit_from(face_shape(&after));
        for v in [again.eye_right, again.eye_left, again.mouth] {
            assert!(v[0].abs() < 1e-4 && v[1].abs() < 1e-4 && (v[2] - 1.0).abs() < 1e-4, "{again:?}");
        }
        // Moving the eyes toward the nose moves each toward the other; the
        // same holds turned upside down.
        let c = CutoutSettings { eye_shift: [0.1, 0.0], ..CutoutSettings::default() };
        let moved = fitted(&r, &c);
        // (The eye span here is a hair over 100: the eyes aren't level.)
        assert!((moved.eye_right.cx - 110.0).abs() < 0.02 && (moved.eye_left.cx - 190.0).abs() < 0.02, "{moved:?}");
        // Nothing set: nothing changes.
        assert_eq!(fitted(&r, &CutoutSettings::default()), r);
    }
}
