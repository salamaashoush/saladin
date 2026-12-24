use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{CompressedImageFormats, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::renderer::RenderDevice;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use serde::Deserialize;

use crate::render::readiness::RenderReadiness;

/// Layers in the art, in the order `evaluate.wesl` names them.
pub const LAYERS: usize = 12;

/// BC7 array: base colour, height within the layer.
pub const ALBEDO_HEIGHT: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a20");
/// BC7 array: tangent normal x and y (y up the image), roughness, occlusion.
pub const NORMAL_ROUGH_AO: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a21");

#[derive(Deserialize)]
struct LayerFacts {
    mean: [f32; 3],
    mean_height: f32,
    height_span: f32,
    height_gamma: f32,
}

/// World units the art of a layer was sculpted across.
const SCULPTED: f32 = 8.0;

/// Mean linear colour and height of every layer; then the depth of its relief
/// as a share of its width, and the power that undoes the bend its heights were
/// stored with.
pub fn layer_facts() -> [[Vec4; LAYERS]; 2] {
    let path = crate::asset_root().join("ground/layers.json");
    let facts = std::fs::read(&path)
        .map_err(|error| error.to_string())
        .and_then(|bytes| serde_json::from_slice::<Vec<LayerFacts>>(&bytes).map_err(|error| error.to_string()));
    match facts {
        Ok(facts) if facts.len() == LAYERS => {
            [
                std::array::from_fn(|i| Vec3::from(facts[i].mean).extend(facts[i].mean_height)),
                std::array::from_fn(|i| Vec4::new(facts[i].height_span / SCULPTED, facts[i].height_gamma.recip(), 0.0, 0.0)),
            ]
        }
        Ok(facts) => {
            error!("{} lists {} layers, not {LAYERS}", path.display(), facts.len());
            [[Vec4::splat(0.5); LAYERS], [Vec4::new(0.03, 1.0, 0.0, 0.0); LAYERS]]
        }
        Err(error) => {
            error!("{}: {error}", path.display());
            [[Vec4::splat(0.5); LAYERS], [Vec4::new(0.03, 1.0, 0.0, 0.0); LAYERS]]
        }
    }
}

fn sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    })
}

/// Stands in for art that cannot be read.
fn blank(texel: [u8; 4], srgb: bool) -> Image {
    let mut image = Image::new(
        Extent3d { width: 1, height: 1, depth_or_array_layers: LAYERS as u32 },
        TextureDimension::D2,
        texel.repeat(LAYERS),
        if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm },
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor =
        Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
    image.sampler = sampler();
    image
}

fn read(name: &str, formats: CompressedImageFormats, srgb: bool) -> Result<Image, String> {
    let path = crate::asset_root().join("ground").join(name);
    let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let image = Image::from_buffer(
        &bytes,
        ImageType::Extension("ktx2"),
        formats,
        srgb,
        sampler(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .map_err(|error| format!("{}: {error}", path.display()))?;
    let layers = image.texture_descriptor.size.depth_or_array_layers;
    if layers as usize != LAYERS {
        return Err(format!("{} holds {layers} layers, not {LAYERS}", path.display()));
    }
    Ok(image)
}

#[derive(Resource)]
struct Reading(Task<[Result<Image, String>; 2]>);

/// Whether the ground art has been read, or has failed to be.
#[derive(Resource, Default)]
pub struct GroundArt {
    pub settled: bool,
}

pub struct GroundLayersPlugin;

impl Plugin for GroundLayersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GroundArt>()
            .add_systems(Startup, start)
            .add_systems(Update, finish.run_if(resource_exists::<Reading>));
    }
}

fn start(mut commands: Commands, device: Option<Res<RenderDevice>>) {
    let formats = device.map_or(CompressedImageFormats::NONE, |device| CompressedImageFormats::from_features(device.features()));
    commands.insert_resource(Reading(AsyncComputeTaskPool::get().spawn(async move {
        [read("albedo_height.ktx2", formats, true), read("normal_rough_ao.ktx2", formats, false)]
    })));
}

fn finish(
    mut commands: Commands,
    mut reading: ResMut<Reading>,
    mut art: ResMut<GroundArt>,
    mut images: ResMut<Assets<Image>>,
    readiness: Option<Res<RenderReadiness>>,
) {
    let Some(found) = block_on(poll_once(&mut reading.0)) else { return };
    // Nothing may be bound under these handles before now: a bind group keeps
    // the texture it was built with, and Bevy does not order the preparation of
    // images and materials that change in one frame.
    let stand_ins = [blank([150, 138, 100, 128], true), blank([128, 128, 230, 255], false)];
    for ((handle, image), stand_in) in [&ALBEDO_HEIGHT, &NORMAL_ROUGH_AO].into_iter().zip(found).zip(stand_ins) {
        let image = image.unwrap_or_else(|error| {
            error!("ground art: {error}");
            stand_in
        });
        images.insert(handle, image).expect("a uuid handle always has a slot");
    }
    // The ground's pipelines are only asked for once its material can be bound.
    if let Some(readiness) = readiness {
        readiness.reset();
    }
    art.settled = true;
    commands.remove_resource::<Reading>();
}

#[cfg(test)]
#[path = "../../../../../scripts/pack_ground/src/sources.rs"]
mod sources;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packed_art_was_made_from_the_layers_that_lie_there_now() {
        let Ok(now) = sources::list(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets_src/ground/layers")) else {
            return;
        };
        let packed = std::fs::read_to_string(crate::asset_root().join("ground").join(sources::LIST)).unwrap_or_default();
        assert_eq!(sources::changed(&packed, &now), Vec::<String>::new(), "run scripts/pack_ground");
    }

    #[test]
    fn an_edited_added_or_lost_layer_is_noticed() {
        let packed = "01 a.png\n02 b.png\n03 c.png\n";
        assert!(sources::changed(packed, packed).is_empty());
        assert_eq!(sources::changed(packed, "01 a.png\n09 b.png\n04 d.png\n"), ["b.png", "c.png", "d.png"]);
        assert_eq!(sources::changed("", packed).len(), 3);
    }

    #[test]
    fn the_packed_art_keeps_every_layer_and_its_mips() {
        for (name, srgb, format) in [
            ("albedo_height.ktx2", true, TextureFormat::Bc7RgbaUnormSrgb),
            ("normal_rough_ao.ktx2", false, TextureFormat::Bc7RgbaUnorm),
        ] {
            let image = read(name, CompressedImageFormats::BC, srgb).expect("the art is packed");
            assert_eq!(image.texture_descriptor.format, format);
            assert_eq!(image.texture_descriptor.mip_level_count, 11);
            assert_eq!(image.width(), 1024);
            assert_eq!(
                image.texture_view_descriptor.as_ref().and_then(|view| view.dimension),
                Some(TextureViewDimension::D2Array)
            );
        }
        assert!(read("albedo_height.ktx2", CompressedImageFormats::NONE, true).is_err());
    }

    #[test]
    fn every_layer_reports_its_own_facts() {
        let [means, relief] = layer_facts();
        assert!(relief.iter().all(|v| (0.01..0.1).contains(&v.x) && (0.4..2.5).contains(&v.y)));
        assert!(means.iter().all(|a| a.max_element() < 0.95 && a.truncate().min_element() > 0.01));
        assert!((1..LAYERS).all(|i| means[i] != means[i - 1]));
    }
}
