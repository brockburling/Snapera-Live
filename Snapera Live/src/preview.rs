//! Webcam preview for the control panel.
//!
//! Copies the newest camera frame into a texture, but only while the panel is
//! showing it. Otherwise frames are just handed back for reuse, so the preview
//! costs nothing during a stream. The output window never shows the webcam.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::capture::{Frame, SharedSlot};
use crate::cutouts::{self, CutoutTextures};
use crate::persist::AppSettings;
use crate::rig::Tracking;

pub struct PreviewPlugin;

impl Plugin for PreviewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PreviewWanted>()
            .add_systems(Startup, setup_preview)
            .add_systems(Update, upload_latest_frame);
    }
}

/// The preview texture and the size of the frame in it (0 until one arrives).
#[derive(Resource)]
pub struct Preview {
    pub image: Handle<Image>,
    pub width: u32,
    pub height: u32,
}

/// Set by the control panel each frame it shows the preview.
#[derive(Resource, Default)]
pub struct PreviewWanted(pub bool);

fn blank_image(width: u32, height: u32) -> Image {
    Image::new_fill(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        // Keep the pixel data in the main world so it can be updated every frame.
        RenderAssetUsages::default(),
    )
}

fn setup_preview(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let image = images.add(blank_image(1, 1));
    commands.insert_resource(Preview {
        image,
        width: 0,
        height: 0,
    });
}

/// The last few camera frames, so the face cutouts can be cut from the
/// exact frame the tracker measured them on. Cutting the tracker's boxes from
/// the newest frame instead (it's usually a frame or so ahead of the tracker)
/// makes the picture slide in the cutouts when you move, and jitter as that
/// gap varies.
#[derive(Default)]
struct RecentFrames {
    frames: std::collections::VecDeque<Frame>,
    /// The tracker result the cutouts were last cut for.
    cut_for: u64,
}

/// Frames kept: the tracker is rarely more than a frame or two behind.
const KEEP: usize = 4;

/// Takes the newest camera frame (if there is one): copies it into the
/// preview texture when the panel shows it, and cuts the face cutouts from
/// the frame the latest tracking result belongs to.
#[allow(clippy::too_many_arguments)]
fn upload_latest_frame(
    shared: Res<SharedSlot>,
    wanted: Res<PreviewWanted>,
    settings: Res<AppSettings>,
    tracking: Res<Tracking>,
    cutout_textures: Option<Res<CutoutTextures>>,
    mut preview: ResMut<Preview>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut recent: Local<RecentFrames>,
) {
    // (Whole pictures are only made while something shows them.)
    let newest = {
        let mut slot = shared.lock();
        slot.wanted = wanted.0 || settings.output.raw_camera || settings.cutouts.enabled;
        slot.latest.take()
    };
    if let Some(frame) = &newest
        // (Raw camera puts this same picture in the output.)
        && (wanted.0 || settings.output.raw_camera)
        && frame.width > 0
        && frame.height > 0
    {
        if (frame.width, frame.height) != (preview.width, preview.height) {
            if let Some(image) = images.get_mut(&preview.image) {
                *image = blank_image(frame.width, frame.height);
            }
            preview.width = frame.width;
            preview.height = frame.height;
        }
        let pixels = images
            .get_mut(&preview.image)
            .and_then(|image| image.data.as_mut())
            .filter(|data| data.len() == frame.rgba.len());
        if let Some(data) = pixels {
            data.copy_from_slice(&frame.rgba);
        }
    }
    if !settings.cutouts.enabled {
        // Nothing to cut: hand frames straight back for reuse.
        for old in recent.frames.drain(..).chain(newest) {
            shared.lock().spare = Some(old.rgba);
        }
        return;
    }
    if let Some(frame) = newest {
        recent.frames.push_back(frame);
        while recent.frames.len() > KEEP {
            if let Some(old) = recent.frames.pop_front() {
                // Hand the buffer back so the capture thread can reuse it.
                shared.lock().spare = Some(old.rgba);
            }
        }
    }
    let state = tracking.0.state();
    if let Some(regions) = state.regions
        && state.frame != recent.cut_for
        && let Some(textures) = cutout_textures.as_deref()
        && let Some(frame) = recent.frames.iter().find(|f| f.seq == state.frame)
    {
        cutouts::update_textures(
            frame,
            &regions,
            &settings.cutouts,
            textures,
            &mut images,
            &mut materials,
        );
        recent.cut_for = state.frame;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((setup_preview, upload_latest_frame));
    }
}
