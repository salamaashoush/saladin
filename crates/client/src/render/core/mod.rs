//! Shared renderer state: quality, per-frame shader parameters, world maps.

pub mod chart;
pub mod composition;
pub mod crags;
pub mod frame;
pub mod ground_kind;
pub mod memory;
pub mod noise;
pub mod overrides;
pub mod palette;
pub mod quality;
pub mod sim_source;
pub mod streams;
pub mod tile_world;
pub mod timings;
pub mod world_file;
pub mod world_maps;

use bevy::prelude::*;

/// Run condition: some world is on screen, in a match or behind the title.
pub fn land_is_drawn(field: Option<Res<crate::terrain::HeightField>>) -> bool {
    field.is_some()
}

pub struct RenderCorePlugin;

impl Plugin for RenderCorePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(overrides::RenderOverrides::from_env()).add_plugins((
            memory::VideoMemoryPlugin,
            quality::QualityPlugin,
            frame::FrameParamsPlugin,
            world_maps::WorldMapsPlugin,
            timings::GpuTimingsPlugin,
        ));
    }
}
