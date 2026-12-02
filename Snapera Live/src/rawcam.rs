//! "Raw camera": the output shows your webcam's own picture instead of the
//! avatar (the toggle at the top of the window). Everything that shows the
//! output follows: the Snapera Camera, the OBS window and Spout.
//!
//! A 2D camera draws the webcam's picture (the same texture as the panel's
//! preview, see `preview`) over the whole output image, after the avatar's
//! cameras and the upscaling steps. The picture fills the output: what
//! doesn't fit its shape is cut off at the edges, evenly.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, ImageRenderTarget, RenderTarget};
use bevy::prelude::*;

use crate::output::OutputImage;
use crate::persist::AppSettings;
use crate::preview::Preview;

/// Its own layer: only the raw-camera camera sees the picture.
const RAW_LAYER: usize = 8;

pub struct RawCameraPlugin;

impl Plugin for RawCameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup.after(crate::output::setup_scene)).add_systems(Update, (test_picture, follow).chain());
    }
}

#[derive(Component)]
struct RawCamera;

#[derive(Component)]
struct RawPicture;

fn setup(mut commands: Commands, output: Res<OutputImage>) {
    commands.spawn((
        RawCamera,
        Camera2d,
        // After everything else that draws into the output image.
        Camera { order: 1, is_active: false, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
        RenderTarget::Image(ImageRenderTarget { handle: output.handle.clone(), scale_factor: 1.0 }),
        Msaa::Off,
        RenderLayers::layer(RAW_LAYER),
    ));
    commands.spawn((RawPicture, Sprite::default(), Visibility::Hidden, RenderLayers::layer(RAW_LAYER)));
}

/// For render tests, with no webcam: `SNAPERA_TEST_RAW=picture.png` turns
/// raw camera on and hands that picture over as the camera's frame.
fn test_picture(mut settings: ResMut<AppSettings>, shared: Option<Res<crate::capture::SharedSlot>>, mut done: Local<bool>) {
    if *done {
        return;
    }
    *done = true;
    let Some(path) = std::env::var_os("SNAPERA_TEST_RAW") else { return };
    let (Ok(picture), Some(shared)) = (image::open(path), shared) else { return };
    let picture = picture.to_rgba8();
    settings.output.raw_camera = true;
    shared.lock().latest = Some(crate::capture::Frame { width: picture.width(), height: picture.height(), rgba: picture.into_raw(), seq: 1 });
}

/// The size a picture is drawn at to fill a frame, keeping its shape.
pub(crate) fn cover(picture: (u32, u32), frame: (u32, u32)) -> Vec2 {
    let (pw, ph) = (picture.0.max(1) as f32, picture.1.max(1) as f32);
    let scale = (frame.0 as f32 / pw).max(frame.1 as f32 / ph);
    Vec2::new(pw * scale, ph * scale)
}

fn follow(
    settings: Res<AppSettings>,
    output: Res<OutputImage>,
    preview: Option<Res<Preview>>,
    mut camera: Query<(&mut Camera, &mut RenderTarget), With<RawCamera>>,
    mut picture: Query<(&mut Sprite, &mut Visibility), With<RawPicture>>,
) {
    let (Ok((mut camera, mut target)), Ok((mut sprite, mut visibility))) = (camera.single_mut(), picture.single_mut()) else { return };
    let on = settings.output.raw_camera;
    if camera.is_active != on {
        camera.is_active = on;
    }
    let shown = if on { Visibility::Visible } else { Visibility::Hidden };
    if *visibility != shown {
        *visibility = shown;
    }
    if !on {
        return;
    }
    // (The output image is made anew when its size changes.)
    let same = matches!(&*target, RenderTarget::Image(t) if t.handle == output.handle);
    if !same {
        *target = RenderTarget::Image(ImageRenderTarget { handle: output.handle.clone(), scale_factor: 1.0 });
    }
    let Some(preview) = preview else { return };
    if sprite.image != preview.image {
        sprite.image = preview.image.clone();
    }
    // Before the first frame arrives there's nothing to show: black.
    let size = (preview.width > 0).then(|| cover((preview.width, preview.height), (output.width, output.height)));
    if sprite.custom_size != size {
        sprite.custom_size = size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_fills_the_output() {
        // The same shape: exactly the output's size.
        assert_eq!(cover((1920, 1080), (1280, 720)), Vec2::new(1280.0, 720.0));
        // A 4:3 camera in a 16:9 output: as wide, taller (cut top and bottom).
        assert_eq!(cover((640, 480), (1280, 720)), Vec2::new(1280.0, 960.0));
        // A wide camera in a tall output: as tall, wider.
        assert_eq!(cover((1280, 720), (720, 1280)).y, 1280.0);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((setup, test_picture, follow));
    }
}
