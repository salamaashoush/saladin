use bevy::light::{DirectionalLightShadowMap, ShadowFilteringMethod};
use bevy::pbr::ScreenSpaceAmbientOcclusionQualityLevel as OcclusionLevel;
use bevy::prelude::*;
use bevy::pbr::decal::clustered::clustered_decals_are_usable;
use bevy::render::renderer::{RenderAdapter, RenderDevice};

use super::memory::MemoryCap;
use super::overrides::RenderOverrides;
use saladin_bridge::{GraphicsQuality, Settings};

pub fn tier_for(adapter: wgpu_types::DeviceType) -> GraphicsQuality {
    use wgpu_types::DeviceType;
    match adapter {
        DeviceType::DiscreteGpu => GraphicsQuality::High,
        DeviceType::IntegratedGpu | DeviceType::VirtualGpu | DeviceType::Other => GraphicsQuality::Medium,
        DeviceType::Cpu => GraphicsQuality::Low,
    }
}

pub fn settings_of(tier: GraphicsQuality) -> QualitySettings {
    let medium = QualitySettings {
        shadows: ShadowSettings {
            cascades: 2,
            resolution: 2048,
            filter: ShadowFilteringMethod::Gaussian,
        },
        occlusion: Some(OcclusionLevel::Low),
        cloud_shadows: true,
        antialiasing: Antialiasing::Spatial,
        screen_space_reflections: false,
        volumetric_light: false,
        grass_density: 0.5,
        particle_budget: 4096,
        fire_lights: 12,
    };
    match tier {
        GraphicsQuality::Low => QualitySettings {
            shadows: ShadowSettings {
                cascades: 1,
                filter: ShadowFilteringMethod::Hardware2x2,
                ..medium.shadows
            },
            occlusion: None,
            cloud_shadows: false,
            antialiasing: Antialiasing::Fast,
            grass_density: 0.25,
            particle_budget: 2048,
            fire_lights: 4,
            ..medium
        },
        GraphicsQuality::Medium => medium,
        GraphicsQuality::High => QualitySettings {
            shadows: ShadowSettings { cascades: 3, resolution: 4096, ..medium.shadows },
            occlusion: Some(OcclusionLevel::High),
            antialiasing: Antialiasing::Temporal,
            grass_density: 1.0,
            particle_budget: 8192,
            fire_lights: 24,
            ..medium
        },
        GraphicsQuality::Ultra => QualitySettings {
            shadows: ShadowSettings { cascades: 4, resolution: 4096, ..medium.shadows },
            occlusion: Some(OcclusionLevel::Ultra),
            antialiasing: Antialiasing::Temporal,
            screen_space_reflections: true,
            volumetric_light: true,
            grass_density: 1.5,
            particle_budget: 8192,
            fire_lights: 24,
            ..medium
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Antialiasing {
    Fast,
    Spatial,
    Temporal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowSettings {
    pub cascades: usize,
    pub resolution: usize,
    pub filter: ShadowFilteringMethod,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualitySettings {
    pub shadows: ShadowSettings,
    pub occlusion: Option<OcclusionLevel>,
    pub cloud_shadows: bool,
    pub antialiasing: Antialiasing,
    pub screen_space_reflections: bool,
    pub volumetric_light: bool,
    pub grass_density: f32,
    pub particle_budget: u32,
    pub fire_lights: u32,
}

/// The tier in force. Read this, not the user's preference.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct ActiveQuality {
    pub tier: GraphicsQuality,
    /// What the player or the adapter would have, were memory no object.
    pub wanted: GraphicsQuality,
    pub settings: QualitySettings,
}

impl ActiveQuality {
    /// Temporal accumulation needs a running clock and the player's consent;
    /// without either the tier falls back to its spatial equivalent. The
    /// Gaussian filter needs no accumulation, the stochastic one does.
    pub fn resolve(tier: GraphicsQuality, temporal_allowed: bool, light_textures: bool) -> Self {
        let mut settings = settings_of(tier);
        if settings.antialiasing == Antialiasing::Temporal && !temporal_allowed {
            settings.antialiasing = Antialiasing::Spatial;
        }
        if settings.antialiasing == Antialiasing::Temporal {
            settings.shadows.filter = ShadowFilteringMethod::Temporal;
        }
        settings.cloud_shadows &= light_textures;
        Self { tier, wanted: tier, settings }
    }
}

impl Default for ActiveQuality {
    fn default() -> Self {
        Self::resolve(GraphicsQuality::High, true, true)
    }
}

pub struct QualityPlugin;

impl Plugin for QualityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActiveQuality>().init_resource::<MemoryCap>().add_systems(PreUpdate, select_quality);
    }
}

pub fn select_quality(
    cap: Res<MemoryCap>,
    config: Res<Settings>,
    overrides: Res<RenderOverrides>,
    adapter: Option<Res<RenderAdapter>>,
    device: Option<Res<RenderDevice>>,
    mut active: ResMut<ActiveQuality>,
    mut commands: Commands,
) {
    let automatic = adapter.as_ref()
        .map_or(GraphicsQuality::High, |adapter| tier_for(adapter.get_info().device_type));
    let tier = overrides.quality.or(config.graphics).unwrap_or(automatic);
    let mut wanted = ActiveQuality::resolve(
        cap.hold(tier),
        overrides.temporal_antialiasing.unwrap_or(config.temporal_antialiasing),
        device.zip(adapter).is_some_and(|(device, adapter)| clustered_decals_are_usable(&device, &adapter)),
    );
    wanted.wanted = tier;
    if active.set_if_neq(wanted) || active.is_added() {
        commands.insert_resource(DirectionalLightShadowMap { size: wanted.settings.shadows.resolution });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapters_start_on_a_tier_they_can_carry_and_never_on_ultra() {
        use wgpu_types::DeviceType::*;
        assert_eq!(tier_for(DiscreteGpu), GraphicsQuality::High);
        assert_eq!(tier_for(IntegratedGpu), GraphicsQuality::Medium);
        assert_eq!(tier_for(Cpu), GraphicsQuality::Low);
        for kind in [Other, IntegratedGpu, DiscreteGpu, VirtualGpu, Cpu] {
            assert!(tier_for(kind) < GraphicsQuality::Ultra);
        }
    }

    #[test]
    fn every_step_up_spends_at_least_as_much_on_each_feature() {
        for pair in GraphicsQuality::ALL.windows(2) {
            let (low, high) = (settings_of(pair[0]), settings_of(pair[1]));
            let texels = |s: &QualitySettings| s.shadows.cascades * s.shadows.resolution * s.shadows.resolution;
            assert!(texels(&low) < texels(&high));
            assert!(low.occlusion.is_none() || high.occlusion.is_some());
            assert!(low.cloud_shadows <= high.cloud_shadows);
            assert!(low.grass_density < high.grass_density);
            assert!(low.particle_budget <= high.particle_budget);
            assert!(low.fire_lights <= high.fire_lights);
        }
    }

    #[test]
    fn a_scripted_or_declined_temporal_filter_falls_back_as_a_pair() {
        let live = ActiveQuality::resolve(GraphicsQuality::High, true, true).settings;
        assert_eq!(live.antialiasing, Antialiasing::Temporal);
        assert_eq!(live.shadows.filter, ShadowFilteringMethod::Temporal);
        let still = ActiveQuality::resolve(GraphicsQuality::High, false, true).settings;
        assert_eq!(still.antialiasing, Antialiasing::Spatial);
        assert_eq!(still.shadows.filter, ShadowFilteringMethod::Gaussian);
        assert_eq!(still.shadows.resolution, live.shadows.resolution);
        let low = ActiveQuality::resolve(GraphicsQuality::Low, true, true).settings;
        assert_eq!(low.antialiasing, Antialiasing::Fast);
        assert!(!ActiveQuality::resolve(GraphicsQuality::High, true, false).settings.cloud_shadows);
    }

    #[test]
    fn the_players_choice_outranks_the_adapter() {
        let mut app = App::new();
        app.init_resource::<Settings>()
            .init_resource::<RenderOverrides>()
            .add_plugins(QualityPlugin);
        app.update();
        assert_eq!(app.world().resource::<ActiveQuality>().tier, GraphicsQuality::High);
        assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 4096);
        app.world_mut().resource_mut::<Settings>().graphics = Some(GraphicsQuality::Low);
        app.update();
        assert_eq!(app.world().resource::<ActiveQuality>().tier, GraphicsQuality::Low);
        assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 2048);
        app.world_mut().resource_mut::<RenderOverrides>().quality = Some(GraphicsQuality::Ultra);
        app.update();
        assert_eq!(app.world().resource::<ActiveQuality>().tier, GraphicsQuality::Ultra);
    }
}
