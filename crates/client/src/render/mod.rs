//! Everything on screen but the interface. Reads the simulation, never writes
//! it.

pub mod actors;
pub mod effects;
pub mod ghost;
pub mod growth;
pub mod core;
pub mod post;
pub mod shaders;
pub mod sky;
pub mod groundcover;
pub mod groundcover_material;
pub mod readiness;
pub mod inspect;
pub mod sync;
pub mod terrain_material;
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
            .add(groundcover_material::GroundCoverMaterialPlugin)
            .add(actors::ActorsPlugin)
            .add(effects::EffectsPlugin)
            .add(trails::TrailPlugin)
            .add(readiness::RenderReadinessPlugin)
    }
}
