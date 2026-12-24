//! Sun or moon, sky fill, shadows and cloud cover for the match.

pub mod cascades;
pub mod clouds;
pub mod environment;
pub mod light_rig;
pub mod weather;

use bevy::prelude::*;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            light_rig::LightRigPlugin,
            weather::WeatherPlugin,
            environment::SkyFillPlugin,
            cascades::CascadePlugin,
            clouds::CloudPlugin,
        ));
    }
}
