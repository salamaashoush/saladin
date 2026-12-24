//! Render layer: procedural model meshes, instanced drawing of sim entities,
//! LOD, and visual effects. Pure render — never writes sim state.

pub mod ghost;
pub mod core;
pub mod flora;
pub mod ground;
pub mod stamps;
pub mod water;
pub mod post;
pub mod shaders;
pub mod sky;
pub mod animal_render;
pub mod humanoid;
pub mod launch;
pub mod deform;
pub mod mounted;
pub mod picking;
pub mod readiness;
pub mod models;
pub mod inspect;
pub mod sync;
pub mod surface_material;

use bevy::app::{PluginGroup, PluginGroupBuilder};

pub struct SaladinRenderPlugins;

impl PluginGroup for SaladinRenderPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(shaders::ShaderLibraryPlugin)
            .add(core::RenderCorePlugin)
            .add(sky::SkyPlugin)
            .add(post::PostPlugin)
            .add(stamps::StampPlugin)
            .add(ground::GroundPlugin)
            .add(water::WaterPlugin)
            .add(flora::FloraPlugin)
            .add(surface_material::SurfaceMaterialPlugin)
            .add(deform::DeformationPlugin)
            .add(readiness::RenderReadinessPlugin)
    }
}
