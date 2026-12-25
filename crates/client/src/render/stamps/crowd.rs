//! Where people stand this very moment, in a window that follows the camera:
//! grass lies down around them and the ground under them darkens. Unlike the
//! stamps beside it, nothing here lasts longer than a frame.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::*;
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};

use crate::camera::CameraState;
use crate::render::actors::ActorSystems;
use crate::render::actors::figures::Figure;
use crate::render::core::frame::Frame;
use crate::render::core::land_is_drawn;

pub const CROWD_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a23");
const SIDE: usize = 512;
/// Tiles across the window. Steps rather than a slide: a window that changed
/// size with every notch of the wheel would make the grass crawl.
const SPANS: [f32; 4] = [64.0, 128.0, 256.0, 512.0];

/// Leaves give way this far around a soldier, in tiles.
const IN_SIGHT: f32 = 1.3;

#[derive(Resource)]
struct Crowd {
    /// How firmly the ground is trodden, and how near a soldier is.
    texels: Vec<[u8; 2]>,
    /// Something was drawn last time, so an empty window still has to go out.
    full: bool,
    ready: bool,
}

pub struct CrowdPlugin;

impl Plugin for CrowdPlugin {
    fn build(&self, app: &mut App) {
        let mut image = Image::new_fill(
            Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: 1 },
            TextureDimension::D2,
            &[0, 0],
            TextureFormat::Rg8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(&CROWD_MAP, image)
            .expect("a uuid handle always has a slot");
        app.insert_resource(Crowd { texels: vec![[0; 2]; SIDE * SIDE], full: false, ready: false })
            .add_systems(Update, stand.after(ActorSystems::Draw).run_if(land_is_drawn));
        let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
        render
            .init_resource::<Sheet>()
            .add_systems(ExtractSchedule, collect)
            .add_systems(Render, send.in_set(RenderSystems::PrepareResources));
    }
}

/// The corner and the span of the window for a camera, on whole texels.
fn window(centre: Vec2, view: f32) -> (Vec2, f32) {
    let span = SPANS.into_iter().find(|span| *span >= view * 4.2).unwrap_or(SPANS[3]);
    let texel = span / SIDE as f32;
    (((centre - span * 0.5) / texel).floor() * texel, span)
}

/// Presses one round footprint in, the deepest of any that overlap.
fn tread(texels: &mut [[u8; 2]], channel: usize, at: Vec2, radius: f32) {
    let reach = radius.max(0.8);
    let (low, high) = (at - reach, at + reach);
    // The rim stays empty, for whatever is read beyond it repeats it.
    if low.min_element() < 1.0 || high.max_element() > SIDE as f32 - 2.0 {
        return;
    }
    for y in low.y as usize..=high.y as usize {
        for x in low.x as usize..=high.x as usize {
            let off = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(at) / reach;
            let deep = ((1.0 - off) * 1.8).clamp(0.0, 1.0) * (radius / reach).powi(2).min(1.0);
            let texel = &mut texels[y * SIDE + x][channel];
            *texel = (*texel).max((deep * 255.0) as u8);
        }
    }
}

fn stand(
    camera: Res<CameraState>,
    figures: Query<(&Figure, &Transform)>,
    mut frame: ResMut<Frame>,
    mut crowd: ResMut<Crowd>,
) {
    let (corner, span) = window(camera.center.xz(), camera.view_size);
    frame.crowd = Vec4::new(corner.x, corner.y, 1.0 / span, 0.0);
    let scale = SIDE as f32 / span;
    let crowd = &mut *crowd;
    if crowd.full {
        crowd.texels.fill([0; 2]);
    }
    let was = crowd.full;
    crowd.full = false;
    for (figure, place) in figures.iter().filter(|(figure, _)| !Figure::afloat(figure.draw.look)) {
        let at = (place.translation.xz() - corner) * scale;
        tread(&mut crowd.texels, 0, at, figure.radius() * 1.9 * scale);
        if figure.draw.look.marches() {
            tread(&mut crowd.texels, 1, at, IN_SIGHT * scale);
        }
        crowd.full = true;
    }
    crowd.ready = was || crowd.full;
    frame.crowd.w = f32::from(crowd.full);
}

#[derive(Resource, Default)]
struct Sheet(Option<Vec<[u8; 2]>>);

fn collect(mut main: ResMut<MainWorld>, mut sheet: ResMut<Sheet>) {
    let mut crowd = main.resource_mut::<Crowd>();
    if std::mem::take(&mut crowd.ready) {
        sheet.0 = Some(crowd.texels.clone());
    }
}

/// Written in place: a new image would leave every material holding the old one.
fn send(mut sheet: ResMut<Sheet>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let Some(image) = images.get(&CROWD_MAP) else { return };
    let Some(texels) = sheet.0.take() else { return };
    queue.write_texture(
        image.texture.as_image_copy(),
        texels.as_flattened(),
        TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2 * SIDE as u32), rows_per_image: None },
        Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: 1 },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_footprint_is_deepest_in_the_middle_and_never_touches_the_rim() {
        let mut texels = vec![[0; 2]; SIDE * SIDE];
        tread(&mut texels, 0, Vec2::new(100.5, 60.5), 5.0);
        assert_eq!(texels[60 * SIDE + 100], [255, 0]);
        assert!((1..200).contains(&texels[60 * SIDE + 104][0]));
        assert_eq!(texels[60 * SIDE + 107], [0, 0]);
        tread(&mut texels, 0, Vec2::new(1.0, 300.0), 5.0);
        assert!((295..305).all(|y| texels[y * SIDE] == [0, 0]));
    }

    #[test]
    fn the_window_moves_by_whole_texels_and_holds_the_focus() {
        for view in [6.0, 18.0, 45.0, 85.0] {
            let (corner, span) = window(Vec2::new(201.37, 77.91), view);
            let texel = span / SIDE as f32;
            assert!((corner / texel).fract().abs().max_element() < 1e-3);
            assert!((corner + span * 0.5).distance(Vec2::new(201.37, 77.91)) < texel * 2.0);
        }
    }
}
