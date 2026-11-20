//! Small webcam preview in the corner of the window (toggle with P).
//!
//! Copies the newest camera frame into a texture shown by a UI image node.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::capture::SharedSlot;

const PREVIEW_WIDTH: f32 = 320.0;

pub struct PreviewPlugin;

impl Plugin for PreviewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_preview)
            .add_systems(Update, (upload_latest_frame, toggle_preview));
    }
}

#[derive(Resource)]
struct Preview {
    image: Handle<Image>,
    /// Size of the frame currently in the texture. 0 means no frame has arrived yet.
    width: u32,
    height: u32,
}

#[derive(Component)]
struct PreviewNode;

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
    let handle = images.add(blank_image(1, 1));

    commands.spawn((
        PreviewNode,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(12.0),
            bottom: Val::Px(12.0),
            width: Val::Px(PREVIEW_WIDTH),
            height: Val::Px(PREVIEW_WIDTH * 9.0 / 16.0),
            ..default()
        },
        // Mirror the preview, like a selfie camera.
        ImageNode {
            flip_x: true,
            ..ImageNode::new(handle.clone())
        },
    ));

    commands.insert_resource(Preview {
        image: handle,
        width: 0,
        height: 0,
    });
}

/// Copies the newest camera frame (if there is one) into the preview texture.
fn upload_latest_frame(
    shared: Res<SharedSlot>,
    mut preview: ResMut<Preview>,
    mut images: ResMut<Assets<Image>>,
    mut nodes: Query<&mut Node, With<PreviewNode>>,
) {
    let Some(frame) = shared.lock().latest.take() else {
        return;
    };
    if frame.width == 0 || frame.height == 0 {
        return;
    }

    if (frame.width, frame.height) != (preview.width, preview.height) {
        if let Some(image) = images.get_mut(&preview.image) {
            *image = blank_image(frame.width, frame.height);
        }
        preview.width = frame.width;
        preview.height = frame.height;

        let height = PREVIEW_WIDTH * frame.height as f32 / frame.width as f32;
        for mut node in &mut nodes {
            node.height = Val::Px(height);
        }
    }

    let pixels = images
        .get_mut(&preview.image)
        .and_then(|image| image.data.as_mut())
        .filter(|data| data.len() == frame.rgba.len());
    if let Some(data) = pixels {
        data.copy_from_slice(&frame.rgba);
    }

    // Hand the buffer back so the capture thread can reuse it.
    shared.lock().spare = Some(frame.rgba);
}

fn toggle_preview(
    keys: Res<ButtonInput<KeyCode>>,
    mut nodes: Query<&mut Visibility, With<PreviewNode>>,
) {
    if keys.just_pressed(KeyCode::KeyP) {
        for mut visibility in &mut nodes {
            *visibility = match *visibility {
                Visibility::Hidden => Visibility::Inherited,
                _ => Visibility::Hidden,
            };
        }
    }
}
