//! Browse's preview: the item clicked, in 3D, turnable.
//!
//! The model is downloaded into `assets/.preview/<n>/` (cleared each time
//! and at start), loaded as plain glTF (a VRM is glTF too), and drawn by a
//! camera of its own into a picture the panel shows where the output
//! usually is. Everything is on its own render layer, so neither the output
//! nor OBS ever sees it, and the camera only runs while something is shown.
//! Sites whose downloads need a sign-in (Sketchfab, VRoid Hub) show their
//! picture only.

use std::sync::{Arc, Mutex};

use bevy::app::Propagate;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::camera::primitives::Aabb;
use bevy::gltf::Gltf;
use bevy::prelude::*;

use crate::browse::Browse;
use crate::browse_api::{Item, Site};

/// The layer only the preview camera draws.
pub const PREVIEW_LAYER: usize = 7;
/// The picture's size (square).
const SIZE: u32 = 768;

/// Where the preview stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PreviewState {
    #[default]
    None,
    /// Downloading (0 to 1).
    Fetching(f32),
    Loading,
    Ready,
    /// No 3D for this one (why); its picture shows.
    PictureOnly(String),
    Failed(String),
}

#[derive(Default)]
struct Shared {
    /// What's shown (site, id).
    key: Option<(Site, String)>,
    state: PreviewState,
    /// The model's asset path, once downloaded; a new number each time.
    file: Option<(u64, String)>,
    count: u64,
    yaw: f32,
    pitch: f32,
    /// Turned by hand: no turning by itself.
    held: bool,
}

#[derive(Resource, Clone, Default)]
pub struct BrowsePreview(Arc<Mutex<Shared>>);

/// Whether a site's downloads can be previewed (no sign-in needed).
pub fn has_3d(site: Site) -> bool {
    matches!(site, Site::OpenAvatars | Site::PolyPizza | Site::PolyHaven | Site::Smithsonian)
}

impl BrowsePreview {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Shows an item (downloads it on a thread). The same item again: nothing.
    pub fn show(&self, browse: &Browse, item: &Item) {
        let key = (item.site, item.id.clone());
        let count = {
            let mut s = self.lock();
            if s.key.as_ref() == Some(&key) {
                return;
            }
            s.key = Some(key.clone());
            s.file = None;
            s.yaw = 0.0;
            s.pitch = 0.15;
            s.held = false;
            if !has_3d(item.site) {
                s.state = PreviewState::PictureOnly(format!(
                    "No 3D preview for {}: its downloads need a sign-in.",
                    item.site.name()
                ));
                return;
            }
            s.state = PreviewState::Fetching(0.0);
            s.count += 1;
            s.count
        };
        let (this, browse, item) = (self.clone(), browse.clone(), item.clone());
        let _ = std::thread::Builder::new().name("browse-preview".into()).spawn(move || {
            let still = |s: &Shared| s.key.as_ref() == Some(&(item.site, item.id.clone())) && s.count == count;
            let result = browse.fetch_preview(&item, count, &mut |done| {
                let mut s = this.lock();
                if still(&s) {
                    s.state = PreviewState::Fetching(done.clamp(0.0, 1.0));
                }
            });
            let mut s = this.lock();
            if !still(&s) {
                return;
            }
            match result {
                Ok(file) => {
                    s.file = Some((count, file));
                    s.state = PreviewState::Loading;
                }
                Err(why) => s.state = PreviewState::Failed(why),
            }
        });
    }

    /// Developer check (`SNAPERA_PREVIEW_FILE=<asset path>` with
    /// `SNAPERA_SECTION=browse`): shows a file already in the assets folder.
    pub fn show_file(&self, item: &Item, path: &str) {
        let mut s = self.lock();
        s.count += 1;
        s.key = Some((item.site, item.id.clone()));
        s.file = Some((s.count, path.to_owned()));
        s.state = PreviewState::Loading;
        s.pitch = 0.15;
    }

    /// Nothing shown (left Browse): the model goes.
    pub fn close(&self) {
        let mut s = self.lock();
        if s.key.is_some() {
            *s = Shared { count: s.count, ..Shared::default() };
        }
    }

    pub fn is_open(&self) -> bool {
        self.lock().key.is_some()
    }

    /// Turns the view (by a drag).
    pub fn turn(&self, across: f32, up: f32) {
        let mut s = self.lock();
        s.yaw -= across * 0.01;
        s.pitch = (s.pitch + up * 0.01).clamp(-1.2, 1.2);
        s.held = true;
    }

    /// What the panel shows: the item's key and the state.
    pub fn state(&self) -> (Option<(Site, String)>, PreviewState) {
        let s = self.lock();
        (s.key.clone(), s.state.clone())
    }

    fn set_state(&self, count: u64, state: PreviewState) {
        let mut s = self.lock();
        if s.file.as_ref().is_some_and(|(c, _)| *c == count) {
            s.state = state;
        }
    }
}

/// The preview's camera, light and picture.
#[derive(Resource)]
pub struct PreviewView {
    pub image: Handle<Image>,
    camera: Entity,
    root: Option<Entity>,
    /// Which download the root shows.
    shown: u64,
    fitted: bool,
    pending: Option<Handle<Gltf>>,
}

#[derive(Component)]
struct PreviewRoot;

/// Between the root and the model: centers it and sizes it to fit.
#[derive(Component)]
struct PreviewFit;

fn set_up(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let _ = std::fs::remove_dir_all(crate::browse::preview_dir());
    let image = images.add(crate::output::target_image(SIZE, SIZE));
    let layer = RenderLayers::layer(PREVIEW_LAYER);
    let camera = commands
        .spawn((
            Camera3d::default(),
            Camera {
                order: -20,
                is_active: false,
                clear_color: ClearColorConfig::Custom(Color::srgb(0.10, 0.10, 0.13)),
                ..default()
            },
            RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 }),
            Msaa::Sample4,
            layer.clone(),
            Transform::from_xyz(0.0, 0.2, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
        ))
        .id();
    commands.spawn((
        DirectionalLight { illuminance: 9_000.0, shadows_enabled: false, ..default() },
        Transform::from_xyz(1.0, 2.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
        layer.clone(),
    ));
    commands.spawn((
        DirectionalLight { illuminance: 3_000.0, shadows_enabled: false, ..default() },
        Transform::from_xyz(-2.0, 0.5, -1.5).looking_at(Vec3::ZERO, Vec3::Y),
        layer,
    ));
    commands.insert_resource(PreviewView { image, camera, root: None, shown: 0, fitted: false, pending: None });
}

/// Follows what's to be shown: loads the model, adds its scene once
/// loaded, takes it away when it changes or the preview closes.
fn follow(
    mut commands: Commands,
    preview: Res<BrowsePreview>,
    mut view: ResMut<PreviewView>,
    asset_server: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    mut cameras: Query<&mut Camera>,
) {
    let (file, open) = {
        let s = preview.lock();
        (s.file.clone(), s.key.is_some())
    };
    let wanted = file.as_ref().map_or(0, |(c, _)| *c);
    if wanted != view.shown {
        if let Some(root) = view.root.take() {
            commands.entity(root).despawn();
        }
        view.pending = None;
        view.fitted = false;
        view.shown = wanted;
        if let Some((_, path)) = file {
            view.pending = Some(asset_server.load::<Gltf>(path));
            let root = commands
                .spawn((PreviewRoot, Transform::default(), Visibility::default(), Propagate(RenderLayers::layer(PREVIEW_LAYER))))
                .with_child((PreviewFit, Transform::default(), Visibility::Hidden))
                .id();
            view.root = Some(root);
        }
    }
    if let Some(handle) = view.pending.clone() {
        if let Some(gltf) = gltfs.get(&handle) {
            view.pending = None;
            match gltf.default_scene.clone().or_else(|| gltf.scenes.first().cloned()) {
                Some(scene) => {
                    if let Some(root) = view.root {
                        commands.entity(root).with_child((SceneRoot(scene), RenderLayers::layer(PREVIEW_LAYER)));
                    }
                }
                None => preview.set_state(view.shown, PreviewState::Failed("The file has no model to show.".into())),
            }
        } else if asset_server.load_state(handle.id()).is_failed() {
            view.pending = None;
            preview.set_state(view.shown, PreviewState::Failed("Snapera couldn't read this model.".into()));
        }
    }
    if let Ok(mut camera) = cameras.get_mut(view.camera) {
        let active = open && view.root.is_some();
        if camera.is_active != active {
            camera.is_active = active;
        }
    }
    if !open && view.root.is_some() {
        if let Some(root) = view.root.take() {
            commands.entity(root).despawn();
        }
        view.shown = 0;
        let _ = std::fs::remove_dir_all(crate::browse::preview_dir());
    }
}

#[allow(clippy::too_many_arguments)]
/// Once the model's meshes are placed: centered and sized to fill the view.
/// (The scene goes under the fit node after measuring.)
fn fit(
    mut view: ResMut<PreviewView>,
    preview: Res<BrowsePreview>,
    roots: Query<&Children, With<PreviewRoot>>,
    children: Query<&Children>,
    meshes: Query<(&Aabb, &GlobalTransform)>,
    mut fits: Query<(&mut Transform, &mut Visibility), With<PreviewFit>>,
    mut commands: Commands,
    mut tries: Local<u32>,
) {
    let Some(root) = view.root else {
        *tries = 0;
        return;
    };
    if view.fitted || view.pending.is_some() {
        return;
    }
    let Ok(kids) = roots.get(root) else { return };
    let (mut fit_node, mut scene) = (None, None);
    for &kid in kids {
        if fits.contains(kid) {
            fit_node = Some(kid);
        } else {
            scene = Some(kid);
        }
    }
    let (Some(fit_node), Some(scene)) = (fit_node, scene) else { return };
    let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    let mut stack = vec![scene];
    while let Some(e) = stack.pop() {
        if let Ok((aabb, at)) = meshes.get(e) {
            let (c, h) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
            for corner in [-1.0f32, 1.0].iter().flat_map(|x| [-1.0f32, 1.0].map(move |y| (*x, y))).flat_map(|(x, y)| [-1.0f32, 1.0].map(move |z| Vec3::new(x, y, z))) {
                let p = at.transform_point(c + h * corner);
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        if let Ok(c) = children.get(e) {
            stack.extend(c.iter());
        }
    }
    if !lo.is_finite() {
        // Not placed yet; give up after a few seconds' worth of frames.
        *tries += 1;
        if *tries > 600 {
            view.fitted = true;
            preview.set_state(view.shown, PreviewState::Failed("The model has nothing to show.".into()));
        }
        return;
    }
    let size = (hi - lo).max_element().max(1e-4);
    let scale = 1.8 / size;
    let center = (lo + hi) / 2.0;
    if let Ok((mut t, mut v)) = fits.get_mut(fit_node) {
        *t = Transform::from_scale(Vec3::splat(scale)).with_translation(-center * scale);
        *v = Visibility::Inherited;
    }
    commands.entity(scene).insert(ChildOf(fit_node));
    view.fitted = true;
    *tries = 0;
    preview.set_state(view.shown, PreviewState::Ready);
}

/// The camera goes round the model: by hand, or slowly by itself.
fn orbit(time: Res<Time>, preview: Res<BrowsePreview>, view: Res<PreviewView>, mut cameras: Query<&mut Transform>) {
    if view.root.is_none() {
        return;
    }
    let (yaw, pitch) = {
        let mut s = preview.lock();
        if !s.held {
            s.yaw += time.delta_secs() * 0.4;
        }
        (s.yaw, s.pitch)
    };
    if let Ok(mut t) = cameras.get_mut(view.camera) {
        let at = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()) * 3.0;
        *t = Transform::from_translation(at).looking_at(Vec3::ZERO, Vec3::Y);
    }
}

pub struct BrowsePreviewPlugin;

impl Plugin for BrowsePreviewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BrowsePreview>()
            // (RenderLayers' propagation is added by `avatar`.)
            .add_systems(Startup, set_up)
            .add_systems(Update, (follow, orbit))
            .add_systems(PostUpdate, fit.after(bevy::transform::TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_only_what_downloads_without_a_sign_in() {
        assert!(has_3d(Site::OpenAvatars) && has_3d(Site::PolyPizza) && has_3d(Site::PolyHaven));
        assert!(!has_3d(Site::Sketchfab) && !has_3d(Site::VroidHub));
    }

    #[test]
    fn closing_forgets_the_item() {
        let p = BrowsePreview::default();
        {
            let mut s = p.lock();
            s.key = Some((Site::PolyPizza, "a".into()));
            s.file = Some((3, "x".into()));
            s.count = 3;
        }
        assert!(p.is_open());
        p.close();
        assert!(!p.is_open());
        assert_eq!(p.lock().count, 3, "the count goes on, so an old download can't come back");
        assert_eq!(p.state().1, PreviewState::None);
    }
}
