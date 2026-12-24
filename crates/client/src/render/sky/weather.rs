use bevy::prelude::*;

use super::light_rig::LightRig;
use crate::render::core::frame::{Frame, FrameSystems};
use crate::render::core::world_maps::WorldMaps;

/// Cosmetic weather. Whatever drives it must derive from the seed and the
/// match clock, so every peer sees the same sky.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    pub wetness: f32,
    pub snow: f32,
    /// Extra valley mist on top of what the light key brings.
    pub mist: f32,
    /// Wind strength, 0 calm to 1 gale.
    pub wind: f32,
}

impl Default for Weather {
    fn default() -> Self {
        Self { wetness: 0.0, snow: 1.0, mist: 0.0, wind: 0.4 }
    }
}

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Weather>().add_systems(PostUpdate, publish.in_set(FrameSystems::Write));
    }
}

fn publish(weather: Res<Weather>, rig: Res<LightRig>, maps: Res<WorldMaps>, mut frame: ResMut<Frame>) {
    let mut snow_line = 1e4;
    if let Some(facts) = maps.facts() {
        snow_line = facts.snow_line;
        frame.palette = facts.palette.linear();
        frame.wind.x = facts.wind.x;
        frame.wind.y = facts.wind.y;
    }
    frame.wind.z = weather.wind;
    frame.weather = Vec4::new(
        weather.wetness.clamp(0.0, 1.0),
        snow_line,
        weather.snow.clamp(0.0, 1.0),
        (rig.setup.mist + weather.mist).clamp(0.0, 1.0),
    );
}
