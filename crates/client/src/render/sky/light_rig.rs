use bevy::camera::Exposure;
use bevy::camera::visibility::RenderLayers;
use bevy::light::ShadowFilteringMethod;
use bevy::prelude::*;

use crate::camera::GameCamera;
use crate::render::core::frame::{Frame, FrameSystems};
use crate::render::core::overrides::RenderOverrides;
use crate::render::core::palette::linear;
use crate::render::core::quality::ActiveQuality;
use crate::render::core::land_is_drawn;
use crate::render::core::noise::ramp;
use crate::render::core::world_maps::WorldMaps;
use saladin_bridge::MatchScoped;
use saladin_protocol::Tick;

use super::weather::{Held, Weather, match_seconds};

#[derive(Component)]
pub struct SunLight;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LightKey {
    Dawn,
    Day,
    Golden,
    Dusk,
    Night,
}

/// One time of day. Colours are sRGB hex, `fill` is the sky radiance in cd/m2
/// that ground facing straight up receives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSetup {
    pub elevation: f32,
    pub color: u32,
    pub illuminance: f32,
    pub fill: f32,
    pub zenith: u32,
    pub horizon: u32,
    /// Exposed luminance of a white, sunlit, level surface.
    pub key_value: f32,
    pub mist: f32,
}

impl LightKey {
    pub const ALL: [Self; 5] = [Self::Dawn, Self::Day, Self::Golden, Self::Dusk, Self::Night];

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| format!("{key:?}").eq_ignore_ascii_case(name))
    }

    pub fn setup(self) -> LightSetup {
        match self {
            Self::Dawn => LightSetup {
                elevation: 13.0, color: 0xFFAC92, illuminance: 5600.0, fill: 460.0,
                zenith: 0x708CC6, horizon: 0xF0B6B0, key_value: 1.30, mist: 0.9,
            },
            Self::Day => LightSetup {
                elevation: 36.0, color: 0xFFE9C8, illuminance: 11_000.0, fill: 580.0,
                zenith: 0x84A4CE, horizon: 0xB4C4D2, key_value: 1.75, mist: 0.0,
            },
            Self::Golden => LightSetup {
                elevation: 17.0, color: 0xFFAC54, illuminance: 9000.0, fill: 400.0,
                zenith: 0x6E8CAA, horizon: 0xF6B468, key_value: 1.45, mist: 0.0,
            },
            Self::Dusk => LightSetup {
                elevation: 8.0, color: 0xFF8850, illuminance: 5200.0, fill: 270.0,
                zenith: 0x64749E, horizon: 0xD08A80, key_value: 0.88, mist: 0.3,
            },
            Self::Night => LightSetup {
                elevation: 42.0, color: 0x86A8FF, illuminance: 1500.0, fill: 150.0,
                zenith: 0x20387C, horizon: 0x34508C, key_value: 0.46, mist: 0.25,
            },
        }
    }

    /// Chosen from the world alone, so every peer and every reload agrees.
    /// Night is never drawn at random: it costs readability the player did not
    /// ask to spend.
    pub fn for_world(identity: u64) -> Self {
        match mix(identity ^ 0x5175_6e6c_6967_6874) % 100 {
            0..50 => Self::Day,
            50..75 => Self::Golden,
            75..95 => Self::Dawn,
            _ => Self::Dusk,
        }
    }
}

/// SplitMix64 finaliser: neighbouring seeds land far apart.
pub fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn blend_hex(a: u32, b: u32, t: f32) -> u32 {
    let c = linear(a).lerp(linear(b), t);
    let [r, g, b, _] = Color::linear_rgb(c.x, c.y, c.z).to_srgba().to_u8_array();
    u32::from_be_bytes([0, r, g, b])
}

impl LightSetup {
    pub fn toward(&self, other: &Self, t: f32) -> Self {
        let blend = |a: f32, b: f32| a + (b - a) * t;
        Self {
            // In steps too small to see: shadows that creep every frame shimmer.
            elevation: (blend(self.elevation, other.elevation) * 5.0).round() / 5.0,
            color: blend_hex(self.color, other.color, t),
            illuminance: blend(self.illuminance, other.illuminance),
            fill: blend(self.fill, other.fill),
            zenith: blend_hex(self.zenith, other.zenith, t),
            horizon: blend_hex(self.horizon, other.horizon, t),
            key_value: blend(self.key_value, other.key_value),
            mist: blend(self.mist, other.mist),
        }
    }

    /// The same hour through cloud, rain or dust.
    pub fn under(&self, weather: &Weather) -> Self {
        let (cloud, dust) = (weather.cloud, weather.dust);
        Self {
            color: blend_hex(blend_hex(self.color, 0xE4E6E4, cloud * 0.7), 0xF0BE82, dust * 0.65),
            illuminance: self.illuminance * (1.0 - cloud * 0.50) * (1.0 - dust * 0.35),
            fill: self.fill * (1.0 + cloud * 0.10 + dust * 0.15),
            zenith: blend_hex(blend_hex(self.zenith, 0x8E9BA6, cloud * 0.8), 0xB79A74, dust * 0.7),
            horizon: blend_hex(blend_hex(self.horizon, 0xA7B0B4, cloud * 0.8), 0xD6B283, dust * 0.85),
            key_value: self.key_value * (1.0 - cloud * 0.22) * (1.0 - dust * 0.08),
            ..*self
        }
    }

    /// How far the lamps are lit: none by day, all of them once dusk has come.
    pub fn lamps(&self) -> f32 {
        ramp(LightKey::Dawn.setup().key_value, LightKey::Dusk.setup().key_value, self.key_value)
    }

    /// Unit vector toward the light. At the default heading it stands left of
    /// the view and slightly behind it, so shadows fall right and away and
    /// both visible walls of a building differ in tone.
    pub fn direction(&self, identity: u64) -> Vec3 {
        let wander = ((mix(identity) >> 16) as u16) as f32 / f32::from(u16::MAX) - 0.5;
        let behind = (18.0 + wander * 16.0).to_radians();
        let left = Vec3::new(-1.0, 0.0, 1.0).normalize();
        let back = Vec3::new(1.0, 0.0, 1.0).normalize();
        let flat = left * behind.cos() + back * behind.sin();
        let elevation = self.elevation.to_radians();
        flat * elevation.cos() + Vec3::Y * elevation.sin()
    }

    /// Radiance leaving a white Lambertian level surface under direct light.
    pub fn direct_radiance(&self) -> f32 {
        self.illuminance * self.elevation.to_radians().sin() / std::f32::consts::PI
    }

    /// Eyes adapt to a coloured light, but not fully: a sunset still looks warm
    /// while grass stays green and stone stays grey.
    pub fn white_balance(&self) -> Vec3 {
        const ADAPTATION: f32 = 0.33;
        let light = linear(self.color).truncate() / relative_luminance(self.color);
        let gain = light.powf(-ADAPTATION);
        gain / gain.dot(light * Vec3::new(0.2126, 0.7152, 0.0722))
    }

    /// Exposure that puts a white, sunlit, level surface at `key_value`.
    pub fn exposure(&self) -> f32 {
        let luminance = self.direct_radiance() * relative_luminance(self.color) + self.fill;
        (luminance / (1.2 * self.key_value)).log2()
    }
}

fn relative_luminance(hex: u32) -> f32 {
    linear(hex).truncate().dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// The light in force this match.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct LightRig {
    pub setup: LightSetup,
    pub direction: Vec3,
}

impl LightRig {
    #[cfg(test)]
    pub fn new(key: LightKey, identity: u64) -> Self {
        Self::of(key.setup(), identity)
    }

    pub fn of(setup: LightSetup, identity: u64) -> Self {
        Self { setup, direction: setup.direction(identity) }
    }

    pub fn rotation(&self) -> Quat {
        Transform::IDENTITY.looking_to(-self.direction, Vec3::Y).rotation
    }
}

impl Default for LightRig {
    fn default() -> Self {
        Self::of(LightKey::Day.setup(), 0)
    }
}

type WorldExposure<'w, 's> = Query<'w, 's, &'static mut Exposure, With<GameCamera>>;

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LightSystems;

pub struct LightRigPlugin;

impl Plugin for LightRigPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LightRig>()
            .add_systems(
                Update,
                (spawn_sun.run_if(not(any_with_component::<SunLight>)), choose_light, light_scene)
                    .chain()
                    .in_set(LightSystems)
                    .run_if(land_is_drawn),
            )
            .add_systems(Update, set_shadow_filter)
            .add_systems(PostUpdate, publish.in_set(FrameSystems::Write));
    }
}

/// Meshes on this render layer throw shadows and are never seen.
pub const SHADOW_STAND_INS: usize = 5;

fn spawn_sun(mut commands: Commands, rig: Res<LightRig>) {
    commands.spawn((
        SunLight,
        MatchScoped,
        sun_light(&rig.setup),
        RenderLayers::from_layers(&[0, SHADOW_STAND_INS]),
        Transform::from_rotation(rig.rotation()),
    ));
}

fn sun_light(setup: &LightSetup) -> DirectionalLight {
    let c = linear(setup.color);
    DirectionalLight {
        color: Color::linear_rgb(c.x, c.y, c.z),
        illuminance: setup.illuminance,
        shadow_maps_enabled: true,
        ..default()
    }
}

fn choose_light(
    tick: Option<Res<Tick>>,
    maps: Res<WorldMaps>,
    overrides: Res<RenderOverrides>,
    held: Res<Held>,
    weather: Res<Weather>,
    mut rig: ResMut<LightRig>,
) {
    let Some(identity) = maps.facts().map(|facts| facts.identity) else { return };
    let setup = match overrides.light.or(held.0.map(|(key, _)| key)) {
        Some(key) => key.setup(),
        None => hour(LightKey::for_world(identity), match_seconds(tick.as_deref())),
    };
    rig.set_if_neq(LightRig::of(setup.under(&weather), identity));
}

/// Seconds between one key and the next, and how long the passage takes.
const HOUR: f32 = 330.0;
const PASSAGE: f32 = 210.0;

/// The light `seconds` into a match that opened under `first`. Days follow one
/// another; the night between them is only told by its dusk and its dawn.
pub fn hour(first: LightKey, seconds: f32) -> LightSetup {
    use LightKey::*;
    const ROUND: [LightKey; 5] = [Dawn, Day, Day, Golden, Dusk];
    let start = ROUND.iter().position(|key| *key == first).unwrap_or(1);
    let index = (seconds / HOUR).max(0.0) as usize;
    let into = seconds - index as f32 * HOUR;
    let key = |n: usize| ROUND[(start + n) % ROUND.len()].setup();
    key(index).toward(&key(index + 1), ramp(HOUR - PASSAGE, HOUR, into))
}

fn light_scene(
    rig: Res<LightRig>,
    mut suns: Query<(Ref<SunLight>, &mut DirectionalLight, &mut Transform)>,
    cameras: WorldExposure,
) {
    for (marker, mut light, mut transform) in &mut suns {
        if rig.is_changed() || marker.is_added() {
            *light = sun_light(&rig.setup);
            transform.rotation = rig.rotation();
        }
    }
    if rig.is_changed() {
        expose(cameras, rig.setup.exposure());
    }
}

fn expose(mut cameras: WorldExposure, ev100: f32) {
    for mut exposure in &mut cameras {
        exposure.ev100 = ev100;
    }
}

fn set_shadow_filter(
    mut commands: Commands,
    quality: Res<ActiveQuality>,
    cameras: Query<(Entity, Option<&ShadowFilteringMethod>), With<GameCamera>>,
) {
    for (entity, current) in &cameras {
        if current != Some(&quality.settings.shadows.filter) {
            commands.entity(entity).insert(quality.settings.shadows.filter);
        }
    }
}

pub fn publish(rig: Res<LightRig>, mut frame: ResMut<Frame>) {
    let setup = &rig.setup;
    frame.balance = setup.white_balance().extend(1.0);
    frame.sun_direction = rig.direction.extend(rig.direction.y);
    frame.sun_color = linear(setup.color).truncate().extend(setup.illuminance);
    let scale = setup.fill / relative_luminance(setup.zenith);
    frame.sky_zenith = (linear(setup.zenith).truncate() * scale).extend(0.0);
    frame.sky_horizon = (linear(setup.horizon).truncate() * scale).extend(0.0);
    if rig.is_changed() {
        frame.fill = super::environment::fill(setup, rig.direction).map(|light| light.extend(0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_world_always_draws_the_same_light_and_never_night() {
        let mut seen = std::collections::HashMap::new();
        for seed in 0..4000u64 {
            let key = LightKey::for_world(seed);
            assert_eq!(key, LightKey::for_world(seed));
            *seen.entry(key).or_insert(0) += 1;
        }
        assert!(!seen.contains_key(&LightKey::Night));
        assert_eq!(seen.len(), 4);
        assert!((1800..2200).contains(&seen[&LightKey::Day]), "{seen:?}");
        assert!((900..1100).contains(&seen[&LightKey::Golden]), "{seen:?}");
    }

    #[test]
    fn lamps_burn_from_dusk_till_dawn() {
        use LightKey::*;
        assert_eq!([Dawn, Day, Golden].map(|key| key.setup().lamps()), [0.0; 3]);
        assert_eq!([Dusk, Night].map(|key| key.setup().lamps()), [1.0; 2]);
    }

    /// Sunlit over shadowed for level ground of any albedo.
    fn sun_to_shade(setup: LightSetup) -> f32 {
        1.0 + setup.direct_radiance() / setup.fill
    }

    #[test]
    fn daylight_separates_sun_from_shade_by_about_five_to_one() {
        let contrast = sun_to_shade(LightKey::Day.setup());
        assert!((4.5..5.6).contains(&contrast), "{contrast}");
        for key in LightKey::ALL {
            let contrast = sun_to_shade(key.setup());
            assert!((1.6..6.0).contains(&contrast), "{key:?}: {contrast}");
        }
    }

    #[test]
    fn shade_is_always_bluer_than_the_light_that_misses_it() {
        for key in LightKey::ALL {
            let setup = key.setup();
            let (sun, sky) = (linear(setup.color), linear(setup.zenith));
            assert!(sky.z / sky.x > sun.z / sun.x * 1.5, "{key:?}");
        }
    }

    #[test]
    fn the_sun_stands_left_of_and_behind_the_default_view() {
        let view = crate::camera::CameraState::default().forward_h();
        let right = Vec2::new(-view.y, view.x);
        for key in LightKey::ALL {
            for identity in 0..200 {
                let to_sun = key.setup().direction(identity);
                assert!((to_sun.length() - 1.0).abs() < 1e-5);
                let flat = Vec2::new(to_sun.x, to_sun.z).normalize();
                assert!(flat.dot(right) < -0.85, "{key:?}");
                assert!((-0.5..-0.1).contains(&flat.dot(view)), "{key:?}");
                assert!((to_sun.y.asin().to_degrees() - key.setup().elevation).abs() < 0.01);
            }
        }
    }

    #[test]
    fn a_match_passes_through_the_day_without_a_jump() {
        for first in [LightKey::Dawn, LightKey::Day, LightKey::Golden, LightKey::Dusk] {
            assert_eq!(hour(first, 0.0), first.setup());
            let mut last = hour(first, 0.0);
            for second in 1..3000 {
                let now = hour(first, second as f32);
                assert!((now.illuminance / last.illuminance - 1.0).abs() < 0.02, "{first:?} at {second}");
                assert!((now.elevation - last.elevation).abs() < 0.41);
                assert!(now.illuminance >= LightKey::Dusk.setup().illuminance * 0.99);
                last = now;
            }
        }
    }

    #[test]
    fn rain_flattens_the_light_and_dust_yellows_it() {
        use crate::render::sky::weather::{Sky, forecast};
        let clear = LightKey::Day.setup();
        assert_eq!(clear.under(&Weather::default()), clear);
        assert_eq!(forecast(1, "levant", 0.0), Weather::default());
        let rain = clear.under(&Sky::Rain.weather());
        assert!(sun_to_shade(rain) < sun_to_shade(clear) * 0.65);
        let dust = clear.under(&Sky::Dust.weather());
        let warmth = |hex: u32| linear(hex).x / linear(hex).z;
        assert!(warmth(dust.horizon) > warmth(clear.horizon) * 1.5);
    }

    #[test]
    fn exposure_follows_the_light_and_orders_the_day() {
        let exposed = |key: LightKey| {
            let setup = key.setup();
            (setup.direct_radiance() * relative_luminance(setup.color) + setup.fill) / (1.2 * setup.exposure().exp2())
        };
        for key in LightKey::ALL {
            assert!((exposed(key) - key.setup().key_value).abs() < 1e-3);
        }
        assert!(exposed(LightKey::Day) > exposed(LightKey::Golden));
        assert!(exposed(LightKey::Dusk) > exposed(LightKey::Night));
    }

    #[test]
    fn adaptation_keeps_brightness_and_leaves_some_of_the_warmth() {
        for key in LightKey::ALL {
            let setup = key.setup();
            let light = linear(setup.color).truncate();
            let seen = light * setup.white_balance();
            let luma = Vec3::new(0.2126, 0.7152, 0.0722);
            assert!((seen.dot(luma) / light.dot(luma) - 1.0).abs() < 1e-4);
            let (before, after) = ((light.x / light.z).ln(), (seen.x / seen.z).ln());
            assert!(before * after > 0.0 && after.abs() < before.abs() * 0.7, "{key:?}: {before} to {after}");
        }
    }

    #[test]
    fn the_light_transform_points_away_from_the_sun() {
        let rig = LightRig::new(LightKey::Golden, 11);
        assert!((rig.rotation() * Vec3::NEG_Z + rig.direction).length() < 1e-5);
    }
}
