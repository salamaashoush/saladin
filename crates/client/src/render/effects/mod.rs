//! Smoke, fire, dust, blows, things in flight and the light they give.

pub mod emit;
pub mod lights;
pub mod particles;
pub mod ripples;
pub mod shots;

use bevy::prelude::*;

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((particles::ParticlesPlugin, emit::EmitPlugin, shots::ShotsPlugin, lights::FireLightsPlugin, ripples::RipplesPlugin));
    }
}
