use bevy::camera::Exposure;
use bevy::camera::visibility::RenderLayers;
use bevy::light::ShadowFilteringMethod;
use bevy::prelude::*;

use crate::camera::{GameCamera, TITLE_EXPOSURE};
use crate::render::core::frame::{Frame, FrameSystems};
use crate::render::core::overrides::RenderOverrides;
use crate::render::core::palette::linear;
use crate::render::core::quality::ActiveQuality;
use crate::render::core::world_maps::WorldMaps;
use crate::{GameState, MatchScoped};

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
                elevation: 14.0, color: 0xFFC49A, illuminance: 6500.0, fill: 330.0,
                zenith: 0x7890B4, horizon: 0xE8B8A0, key_value: 1.35, mist: 0.6,
            },
            Self::Day => LightSetup {
                elevation: 36.0, color: 0xFFE9C8, illuminance: 11_000.0, fill: 480.0,
                zenith: 0x84A4CE, horizon: 0xB4C4D2, key_value: 1.75, mist: 0.0,
            },
            Self::Golden => LightSetup {
                elevation: 20.0, color: 0xFFC27C, illuminance: 8500.0, fill: 340.0,
                zenith: 0x7391B4, horizon: 0xF0C08C, key_value: 1.55, mist: 0.0,
            },
            Self::Dusk => LightSetup {
                elevation: 9.0, color: 0xFF9E6E, illuminance: 4500.0, fill: 300.0,
                zenith: 0x62789C, horizon: 0xD8A48C, key_value: 1.05, mist: 0.25,
            },
            Self::Night => LightSetup {
                elevation: 42.0, color: 0xA9C0F0, illuminance: 1500.0, fill: 200.0,
                zenith: 0x2E4068, horizon: 0x44587C, key_value: 0.50, mist: 0.2,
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
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl LightSetup {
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
        const ADAPTATION: f32 = 0.42;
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
    pub key: LightKey,
    pub setup: LightSetup,
    pub direction: Vec3,
}

impl LightRig {
    pub fn new(key: LightKey, identity: u64) -> Self {
        let setup = key.setup();
        Self { key, setup, direction: setup.direction(identity) }
    }

    pub fn rotation(&self) -> Quat {
        Transform::IDENTITY.looking_to(-self.direction, Vec3::Y).rotation
    }
}

impl Default for LightRig {
    fn default() -> Self {
        Self::new(LightKey::Day, 0)
    }
}

type WorldExposure<'w, 's> = Query<'w, 's, &'static mut Exposure, With<GameCamera>>;

pub struct LightRigPlugin;

impl Plugin for LightRigPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LightRig>()
            .add_systems(OnEnter(GameState::Playing), spawn_sun)
            .add_systems(OnEnter(GameState::Playing), |rig: Res<LightRig>, cameras: WorldExposure| {
                expose(cameras, rig.setup.exposure());
            })
            .add_systems(OnEnter(GameState::Menu), |cameras: WorldExposure| expose(cameras, TITLE_EXPOSURE))
            .add_systems(
                Update,
                (choose_light, light_scene, set_shadow_filter).chain().run_if(in_state(GameState::Playing)),
            )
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

fn choose_light(maps: Res<WorldMaps>, overrides: Res<RenderOverrides>, mut rig: ResMut<LightRig>) {
    let Some(identity) = maps.facts().map(|facts| facts.identity) else { return };
    let key = overrides.light.unwrap_or_else(|| LightKey::for_world(identity));
    rig.set_if_neq(LightRig::new(key, identity));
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
