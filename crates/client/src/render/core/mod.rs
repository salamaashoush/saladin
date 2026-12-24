//! Shared renderer state: quality, per-frame shader parameters, world maps.

pub mod frame;
pub mod overrides;
pub mod palette;
pub mod quality;
pub mod sim_source;
pub mod timings;
pub mod world_maps;

use bevy::prelude::*;

pub struct RenderCorePlugin;

impl Plugin for RenderCorePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(overrides::RenderOverrides::from_env()).add_plugins((
            quality::QualityPlugin,
            frame::FrameParamsPlugin,
            world_maps::WorldMapsPlugin,
            timings::GpuTimingsPlugin,
        ));
    }
}
