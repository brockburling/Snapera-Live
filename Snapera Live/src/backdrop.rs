//! A picture behind the avatar (Camera & output, "Background").
//!
//! The picture is a flat, unlit panel far behind the avatar, kept square to
//! the camera and sized to fill its view (cropped at the sides or top and
//! bottom when its shape isn't the output's). Being part of the scene, it
//! goes through whatever draws the avatar (anti-aliasing, FSR, DLSS) with
//! no work of its own. It isn't shown while the background is see-through
//! (Spout), where what's behind the avatar is the other program's.
//!
//! The picture is copied into the library (`backgrounds/`), so it's still
//! there when the file it came from has gone.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::persist::AppSettings;

/// How far behind the camera's target the panel stands (meters).
const DISTANCE: f32 = 40.0;
/// Pictures are shrunk to this at most, across.
const MOST: u32 = 4096;
const PICTURE_EXT: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];

/// A picture picked in the file dialog, waiting to be taken in.
#[derive(Resource, Default, Clone)]
pub struct BackdropPick {
    picked: Arc<Mutex<Option<PathBuf>>>,
    open: Arc<Mutex<bool>>,
}

impl BackdropPick {
    /// Opens the file dialog on its own thread. Ignored while one is open.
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
            let picked = rfd::FileDialog::new().set_title("Pick a background picture").add_filter("Picture", &PICTURE_EXT).pick_file();
            if let Some(path) = picked {
                *this.picked.lock().unwrap_or_else(|p| p.into_inner()) = Some(path);
            }
            *this.open.lock().unwrap_or_else(|p| p.into_inner()) = false;
        });
    }
}

/// What went wrong with the picture last picked, for the panel.
#[derive(Resource, Default)]
pub struct BackdropProblem(pub Option<String>);

#[derive(Component)]
struct Backdrop;

/// Copies a picked picture into the library and makes it the background.
fn take_pick(pick: Res<BackdropPick>, mut settings: ResMut<AppSettings>, mut problem: ResMut<BackdropProblem>) {
    let Some(path) = pick.picked.lock().unwrap_or_else(|p| p.into_inner()).take() else { return };
    let copied = (|| -> std::io::Result<String> {
        let dir = snapera_shared::paths::library_dir().join("backgrounds");
        std::fs::create_dir_all(&dir)?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| std::io::Error::other("no file name"))?;
        let name = crate::library::free_name(&dir, &name);
        std::fs::copy(&path, dir.join(&name))?;
        Ok(format!("backgrounds/{name}"))
    })();
    match copied {
        Ok(file) => {
            settings.background_image = file;
            problem.0 = None;
        }
        Err(e) => problem.0 = Some(format!("Couldn't take that picture: {e}")),
    }
}

/// The panel's size at `DISTANCE` for it to cover the camera's view:
/// (width, height), with a picture of this shape (width over height).
pub(crate) fn cover(fov_degrees: f32, output_shape: f32, picture_shape: f32) -> (f32, f32) {
    let height = 2.0 * DISTANCE * (fov_degrees.clamp(5.0, 120.0).to_radians() / 2.0).tan();
    let width = height * output_shape;
    if picture_shape > output_shape { (height * picture_shape, height) } else { (width, width / picture_shape) }
}

fn load(file: &str) -> Result<Image, String> {
    let path = snapera_shared::paths::library_dir().join(file);
    let picture = image::open(&path).map_err(|e| format!("Couldn't open the background picture: {e}"))?;
    let picture = if picture.width() > MOST || picture.height() > MOST {
        picture.resize(MOST, MOST, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let rgba = picture.to_rgba8();
    Ok(Image::new(
        Extent3d { width: rgba.width(), height: rgba.height(), depth_or_array_layers: 1 },
        TextureDimension::D2,
        rgba.into_raw(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

/// Shows the settings' picture behind the avatar, square to the camera.
#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    settings: Res<AppSettings>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut problem: ResMut<BackdropProblem>,
    mut panel: Query<(Entity, &mut Transform, &mut Visibility), With<Backdrop>>,
    // The file shown, and its shape (width over height).
    mut shown: Local<(String, f32)>,
) {
    let o = &settings.output;
    let file = &settings.background_image;
    if *file != shown.0 {
        for (entity, ..) in &panel {
            commands.entity(entity).despawn();
        }
        *shown = (file.clone(), 1.0);
        if file.is_empty() {
            return;
        }
        match load(file) {
            Ok(image) => {
                shown.1 = image.width() as f32 / image.height().max(1) as f32;
                let material = materials.add(StandardMaterial { base_color_texture: Some(images.add(image)), unlit: true, ..default() });
                commands.spawn((
                    Backdrop,
                    Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
                    MeshMaterial3d(material),
                    Transform::default(),
                    Visibility::Hidden,
                    NotShadowCaster,
                    NotShadowReceiver,
                ));
            }
            Err(why) => {
                warn!("{why}");
                problem.0 = Some(why);
            }
        }
        return;
    }
    let Ok((_, mut transform, mut visibility)) = panel.single_mut() else { return };
    let wanted = if o.transparent { Visibility::Hidden } else { Visibility::Visible };
    if *visibility != wanted {
        *visibility = wanted;
    }
    let (width, height) = cover(o.camera_fov, o.width.max(1) as f32 / o.height.max(1) as f32, shown.1);
    let camera = crate::output::camera_transform(o);
    let placed = Transform {
        translation: camera.translation + camera.forward() * (DISTANCE + o.camera_distance.max(0.1)),
        rotation: camera.rotation,
        scale: Vec3::new(width, height, 1.0) * (1.0 + o.camera_distance.max(0.1) / DISTANCE),
    };
    if *transform != placed {
        *transform = placed;
    }
}

pub struct BackdropPlugin;

impl Plugin for BackdropPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BackdropPick>().init_resource::<BackdropProblem>().add_systems(Update, (take_pick, show).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_covers_the_view_whatever_its_shape() {
        let wide_output = 16.0 / 9.0;
        // The same shape: it fits exactly.
        let (w, h) = cover(35.0, wide_output, wide_output);
        assert!((w / h - wide_output).abs() < 1e-4);
        let view_h = 2.0 * DISTANCE * (35f32.to_radians() / 2.0).tan();
        assert!((h - view_h).abs() < 1e-3);
        // A square picture: as wide as the view, taller than it.
        let (w, h) = cover(35.0, wide_output, 1.0);
        assert!((w - view_h * wide_output).abs() < 1e-3 && h > view_h && (w - h).abs() < 1e-3);
        // A panorama: as tall as the view, wider than it.
        let (w, h) = cover(35.0, wide_output, 4.0);
        assert!((h - view_h).abs() < 1e-3 && w > view_h * wide_output);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((take_pick, show));
    }
}
