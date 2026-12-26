//! Weather over a match. It is drawn from the world and the match clock alone,
//! so every peer and every replay sees the same sky.

use bevy::prelude::*;
use saladin_protocol::Tick;

use super::light_rig::{LightKey, LightRig, mix};
use crate::render::core::frame::{Frame, FrameSystems};
use crate::render::core::noise::ramp;
use crate::render::core::overrides::RenderOverrides;
use crate::render::core::world_maps::WorldMaps;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sky {
    Fair,
    Overcast,
    Rain,
    Dust,
}

impl Sky {
    pub const ALL: [Self; 4] = [Self::Fair, Self::Overcast, Self::Rain, Self::Dust];

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sky| format!("{sky:?}").eq_ignore_ascii_case(name))
    }

    pub fn weather(self) -> Weather {
        let fair = Weather::default();
        match self {
            Self::Fair => fair,
            Self::Overcast => Weather { cloud: 0.55, wind: 0.5, ..fair },
            Self::Rain => Weather { cloud: 0.85, rain: 1.0, wetness: 1.0, mist: 0.15, wind: 0.65, ..fair },
            Self::Dust => Weather { cloud: 0.25, dust: 1.0, wind: 0.95, ..fair },
        }
    }
}

/// Everything is 0 to 1.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    pub wetness: f32,
    pub snow: f32,
    /// Extra valley mist on top of what the light key brings.
    pub mist: f32,
    /// Wind strength, 0 calm to 1 gale.
    pub wind: f32,
    pub rain: f32,
    pub dust: f32,
    /// How much of the sun an even sheet of cloud takes.
    pub cloud: f32,
}

impl Default for Weather {
    fn default() -> Self {
        Self { wetness: 0.0, snow: 1.0, mist: 0.0, wind: 0.4, rain: 0.0, dust: 0.0, cloud: 0.0 }
    }
}

impl Weather {
    fn toward(self, other: Self, t: f32) -> Self {
        let blend = |a: f32, b: f32| a + (b - a) * t;
        Self {
            wetness: blend(self.wetness, other.wetness),
            snow: blend(self.snow, other.snow),
            mist: blend(self.mist, other.mist),
            wind: blend(self.wind, other.wind),
            rain: blend(self.rain, other.rain),
            dust: blend(self.dust, other.dust),
            cloud: blend(self.cloud, other.cloud),
        }
    }
}

/// Light and sky held still for a scene that is no match.
#[derive(Resource, Default)]
pub struct Held(pub Option<(LightKey, Sky)>);

/// Seconds one sky lasts, the change into it included.
const SPELL: f32 = 170.0;
const CHANGE: f32 = 45.0;
/// Seconds the ground takes to dry.
const DRYING: f32 = 110.0;

/// Chances in a hundred of an overcast, a wet and a dusty spell.
fn climate_odds(climate: &str) -> [u64; 3] {
    match climate {
        "caucasus" => [24, 24, 0],
        "anatolia" => [20, 16, 3],
        "aegean" | "levant" | "maghreb" => [15, 13, 3],
        "nile" | "crescent" => [10, 5, 12],
        "arabia" => [6, 2, 22],
        _ => [15, 10, 5],
    }
}

fn spell(identity: u64, climate: &str, index: u64) -> Sky {
    // Every match opens under a readable sky.
    if index == 0 {
        return Sky::Fair;
    }
    let roll = mix(identity ^ 0x776561 ^ index.wrapping_mul(0x9e37_79b9)) % 100;
    let [overcast, rain, dust] = climate_odds(climate);
    if roll < overcast {
        Sky::Overcast
    } else if roll < overcast + rain {
        Sky::Rain
    } else if roll < overcast + rain + dust {
        Sky::Dust
    } else {
        Sky::Fair
    }
}

pub fn forecast(identity: u64, climate: &str, seconds: f32) -> Weather {
    let index = (seconds / SPELL).max(0.0) as u64;
    let into = seconds - index as f32 * SPELL;
    let at = |index: u64| spell(identity, climate, index);
    let before = at(index.saturating_sub(1));
    let mut now = before.weather().toward(at(index).weather(), ramp(0.0, CHANGE, into));
    let damp = if before == Sky::Rain { 1.0 - ramp(CHANGE * 0.5, DRYING, into) } else { 0.0 };
    let soaked = if at(index) == Sky::Rain { ramp(8.0, 60.0, into) } else { 0.0 };
    now.wetness = damp.max(soaked);
    now
}

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Weather>()
            .init_resource::<Held>()
            .add_systems(Update, drive.before(super::light_rig::LightSystems))
            .add_systems(PostUpdate, publish.in_set(FrameSystems::Write));
    }
}

fn drive(
    tick: Option<Res<Tick>>,
    maps: Res<WorldMaps>,
    overrides: Res<RenderOverrides>,
    held: Res<Held>,
    mut weather: ResMut<Weather>,
) {
    let now = match (overrides.sky.or(held.0.map(|(_, sky)| sky)), maps.facts()) {
        (Some(sky), _) => sky.weather(),
        (None, Some(facts)) => forecast(facts.identity, facts.climate, match_seconds(tick.as_deref())),
        (None, None) => Weather::default(),
    };
    weather.set_if_neq(now);
}

/// Seconds of simulated time.
pub fn match_seconds(tick: Option<&Tick>) -> f32 {
    tick.map_or(0.0, |tick| tick.0 as f32 * 0.05)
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
    frame.air = Vec4::new(weather.rain, weather.dust, weather.cloud, rig.setup.lamps());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_never_jumps_and_always_opens_fair() {
        for identity in 0..20u64 {
            let mut last = forecast(identity, "levant", 0.0);
            assert_eq!(last.rain + last.dust + last.cloud, 0.0);
            for tick in 1..24_000u32 {
                let now = forecast(identity, "levant", tick as f32 * 0.05);
                for (a, b) in [(last.rain, now.rain), (last.dust, now.dust), (last.cloud, now.cloud), (last.wetness, now.wetness)] {
                    assert!((a - b).abs() < 0.01, "world {identity} jumps at tick {tick}");
                    assert!((0.0..=1.0).contains(&b));
                }
                last = now;
            }
        }
    }

    #[test]
    fn deserts_get_dust_and_the_north_gets_rain() {
        let share = |climate: &str, sky: Sky| {
            (0..200u64).flat_map(|w| (1..20).map(move |i| (w, i))).filter(|(w, i)| spell(*w, climate, *i) == sky).count()
        };
        assert!(share("arabia", Sky::Dust) > share("arabia", Sky::Rain) * 5);
        assert!(share("caucasus", Sky::Rain) > 600);
        assert_eq!(share("caucasus", Sky::Dust), 0);
        for climate in saladin_sim::worldgen::CLIMATES {
            assert!(share(climate, Sky::Fair) > 1700, "{} is mostly fair", climate);
        }
    }

    #[test]
    fn wet_ground_outlasts_the_rain() {
        let (identity, index) = (0..500u64)
            .flat_map(|w| (1..10).map(move |i| (w, i)))
            .find(|(w, i)| spell(*w, "levant", *i) == Sky::Rain && spell(*w, "levant", i + 1) == Sky::Fair)
            .unwrap();
        let after = forecast(identity, "levant", (index + 1) as f32 * SPELL + CHANGE);
        assert_eq!(after.rain, 0.0);
        assert!(after.wetness > 0.3);
    }
}
