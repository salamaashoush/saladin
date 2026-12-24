use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::{ShaderRef, load_shader_library};

use super::layers::{ALBEDO_HEIGHT, LAYERS, NORMAL_ROUGH_AO, layer_facts};
use crate::render::core::frame::FRAME_PARAMS;
use crate::render::core::world_maps::{
    COVER_A, COVER_B, HEIGHT_MAP, LAND_MAP, RELIEF_MAP, SITE_MAP, TONE_MAP, WATER_FIELD,
};
use crate::render::stamps::STAMP_MAP;
use crate::render::stamps::crowd::CROWD_MAP;

pub type GroundMaterial = ExtendedMaterial<StandardMaterial, GroundExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[reflect(opaque)]
pub struct GroundExtension {
    #[storage(100, read_only)]
    pub frame: Handle<ShaderBuffer>,
    #[texture(101)]
    pub stamps: Handle<Image>,
    #[texture(102)]
    pub relief: Handle<Image>,
    #[texture(103, sample_type = "float", filterable = false)]
    pub height: Handle<Image>,
    #[texture(104)]
    #[sampler(108)]
    pub cover_a: Handle<Image>,
    #[texture(105)]
    pub cover_b: Handle<Image>,
    #[texture(106)]
    pub site: Handle<Image>,
    #[texture(107)]
    pub water: Handle<Image>,
    #[texture(110)]
    pub tone: Handle<Image>,
    #[texture(111)]
    pub land: Handle<Image>,
    #[texture(112, dimension = "2d_array")]
    #[sampler(114)]
    pub albedo_height: Handle<Image>,
    #[texture(113, dimension = "2d_array")]
    pub normal_rough_ao: Handle<Image>,
    #[texture(118)]
    pub crowd: Handle<Image>,
    #[uniform(115)]
    pub facts: [[Vec4; LAYERS]; 2],
}

impl Default for GroundExtension {
    fn default() -> Self {
        Self {
            frame: FRAME_PARAMS,
            stamps: STAMP_MAP,
            relief: RELIEF_MAP,
            height: HEIGHT_MAP,
            cover_a: COVER_A,
            cover_b: COVER_B,
            site: SITE_MAP,
            water: WATER_FIELD,
            tone: TONE_MAP,
            land: LAND_MAP,
            albedo_height: ALBEDO_HEIGHT,
            normal_rough_ao: NORMAL_ROUGH_AO,
            crowd: CROWD_MAP,
            facts: layer_facts(),
        }
    }
}

impl MaterialExtension for GroundExtension {
    fn fragment_shader() -> ShaderRef {
        "embedded://saladin_client/render/ground/ground.wesl".into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        Self::fragment_shader()
    }
}

pub fn ground_material() -> GroundMaterial {
    GroundMaterial {
        base: StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, reflectance: 0.35, ..default() },
        extension: default(),
    }
}

pub struct GroundMaterialPlugin;

impl Plugin for GroundMaterialPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "tone.wesl");
        load_shader_library!(app, "evaluate.wesl");
        bevy::asset::embedded_asset!(app, "ground.wesl");
        app.add_plugins(MaterialPlugin::<GroundMaterial>::default());
    }
}
