//! Render layer: procedural model meshes, instanced drawing of sim entities,
//! LOD, and visual effects. Pure render — never writes sim state.

pub mod ghost;
pub mod core;
pub mod post;
pub mod shaders;
pub mod sky;
pub mod animal_render;
pub mod humanoid;
pub mod launch;
pub mod deform;
pub mod mounted;
pub mod picking;
pub mod groundcover;
pub mod groundcover_material;
pub mod readiness;
pub mod models;
pub mod inspect;
pub mod sync;
pub mod terrain_material;
pub mod surface_material;
pub mod trails;
pub mod terrain_chunks;
pub mod substrate;
pub mod channel_surface;
pub mod water_material;

use bevy::app::{PluginGroup, PluginGroupBuilder};

pub struct SaladinRenderPlugins;

impl PluginGroup for SaladinRenderPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(shaders::ShaderLibraryPlugin)
            .add(core::RenderCorePlugin)
            .add(sky::SkyPlugin)
            .add(post::PostPlugin)
            .add(terrain_material::TerrainMaterialPlugin)
            .add(water_material::WaterMaterialPlugin)
            .add(surface_material::SurfaceMaterialPlugin)
            .add(groundcover_material::GroundCoverMaterialPlugin)
            .add(trails::TrailPlugin)
            .add(deform::DeformationPlugin)
            .add(readiness::RenderReadinessPlugin)
    }
}
