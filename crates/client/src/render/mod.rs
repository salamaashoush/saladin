//! Everything on screen but the interface. Reads the simulation, never writes
//! it.

pub mod actors;
pub mod effects;
pub mod fog;
mod footsteps;
pub mod core;
pub mod flora;
pub mod ground;
pub mod stamps;
pub mod water;
pub mod post;
pub mod shaders;
pub mod sky;
pub mod readiness;
pub mod inspect;
pub mod landmarks;
pub mod sync;
mod town_life;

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
            .add(actors::ActorsPlugin)
            .add(effects::EffectsPlugin)
            .add(fog::FogPlugin)
            .add(readiness::RenderReadinessPlugin)
    }
}
