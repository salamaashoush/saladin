use bevy::light::{DirectionalLightShadowMap, ShadowFilteringMethod};
use bevy::pbr::ScreenSpaceAmbientOcclusionQualityLevel as OcclusionLevel;
use bevy::prelude::*;
use bevy::pbr::decal::clustered::clustered_decals_are_usable;
use bevy::render::renderer::{RenderAdapter, RenderDevice};
use serde::{Deserialize, Serialize};

use super::overrides::RenderOverrides;
use crate::config::UserConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GraphicsQuality {
    Low,
    Medium,
    High,
    Ultra,
}

impl GraphicsQuality {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Ultra => "Ultra",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tier| tier.label().eq_ignore_ascii_case(name))
    }

    pub fn for_adapter(kind: wgpu_types::DeviceType) -> Self {
        use wgpu_types::DeviceType;
        match kind {
            DeviceType::DiscreteGpu => Self::High,
            DeviceType::IntegratedGpu | DeviceType::VirtualGpu | DeviceType::Other => Self::Medium,
            DeviceType::Cpu => Self::Low,
        }
    }

    pub fn settings(self) -> QualitySettings {
        let medium = QualitySettings {
            shadows: ShadowSettings {
                cascades: 2,
                resolution: 2048,
                filter: ShadowFilteringMethod::Gaussian,
            },
            contact_shadow_steps: 8,
            occlusion: Some(OcclusionLevel::Low),
            cloud_shadows: true,
            antialiasing: Antialiasing::Spatial,
            screen_space_reflections: false,
            volumetric_light: false,
            grass_density: 0.5,
            particle_budget: 4096,
            fire_lights: 12,
        };
        match self {
            Self::Low => QualitySettings {
                shadows: ShadowSettings {
                    cascades: 1,
                    filter: ShadowFilteringMethod::Hardware2x2,
                    ..medium.shadows
                },
                contact_shadow_steps: 0,
                occlusion: None,
                cloud_shadows: false,
                antialiasing: Antialiasing::Fast,
                grass_density: 0.25,
                particle_budget: 2048,
                fire_lights: 4,
                ..medium
            },
            Self::Medium => medium,
            Self::High => QualitySettings {
                shadows: ShadowSettings { cascades: 3, resolution: 4096, ..medium.shadows },
                contact_shadow_steps: 16,
                occlusion: Some(OcclusionLevel::High),
                antialiasing: Antialiasing::Temporal,
                grass_density: 1.0,
                particle_budget: 8192,
                fire_lights: 24,
                ..medium
            },
            Self::Ultra => QualitySettings {
                shadows: ShadowSettings { cascades: 4, resolution: 4096, ..medium.shadows },
                contact_shadow_steps: 24,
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
    pub contact_shadow_steps: u32,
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
    pub settings: QualitySettings,
}

impl ActiveQuality {
    /// Temporal accumulation needs a running clock and the player's consent;
    /// without either the tier falls back to its spatial equivalent. The
    /// Gaussian filter needs no accumulation, the stochastic one does.
    pub fn resolve(tier: GraphicsQuality, temporal_allowed: bool, light_textures: bool) -> Self {
        let mut settings = tier.settings();
        if settings.antialiasing == Antialiasing::Temporal && !temporal_allowed {
            settings.antialiasing = Antialiasing::Spatial;
        }
        if settings.antialiasing == Antialiasing::Temporal {
            settings.shadows.filter = ShadowFilteringMethod::Temporal;
        }
        settings.cloud_shadows &= light_textures;
        Self { tier, settings }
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
        app.init_resource::<ActiveQuality>().add_systems(PreUpdate, select_quality);
    }
}

fn select_quality(
    config: Res<UserConfig>,
    overrides: Res<RenderOverrides>,
    adapter: Option<Res<RenderAdapter>>,
    device: Option<Res<RenderDevice>>,
    mut active: ResMut<ActiveQuality>,
    mut commands: Commands,
) {
    let automatic = adapter.as_ref()
        .map_or(GraphicsQuality::High, |adapter| GraphicsQuality::for_adapter(adapter.get_info().device_type));
    let wanted = ActiveQuality::resolve(
        overrides.quality.or(config.graphics).unwrap_or(automatic),
        overrides.temporal_antialiasing.unwrap_or(config.temporal_antialiasing),
        device.zip(adapter).is_some_and(|(device, adapter)| clustered_decals_are_usable(&device, &adapter)),
    );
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
        assert_eq!(GraphicsQuality::for_adapter(DiscreteGpu), GraphicsQuality::High);
        assert_eq!(GraphicsQuality::for_adapter(IntegratedGpu), GraphicsQuality::Medium);
        assert_eq!(GraphicsQuality::for_adapter(Cpu), GraphicsQuality::Low);
        for kind in [Other, IntegratedGpu, DiscreteGpu, VirtualGpu, Cpu] {
            assert!(GraphicsQuality::for_adapter(kind) < GraphicsQuality::Ultra);
        }
    }

    #[test]
    fn every_step_up_spends_at_least_as_much_on_each_feature() {
        for pair in GraphicsQuality::ALL.windows(2) {
            let (low, high) = (pair[0].settings(), pair[1].settings());
            let texels = |s: &QualitySettings| s.shadows.cascades * s.shadows.resolution * s.shadows.resolution;
            assert!(texels(&low) < texels(&high));
            assert!(low.contact_shadow_steps < high.contact_shadow_steps);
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
        app.init_resource::<UserConfig>()
            .init_resource::<RenderOverrides>()
            .add_plugins(QualityPlugin);
        app.update();
        assert_eq!(app.world().resource::<ActiveQuality>().tier, GraphicsQuality::High);
        assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 4096);
        app.world_mut().resource_mut::<UserConfig>().graphics = Some(GraphicsQuality::Low);
        app.update();
        assert_eq!(app.world().resource::<ActiveQuality>().tier, GraphicsQuality::Low);
        assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 2048);
        app.world_mut().resource_mut::<RenderOverrides>().quality = Some(GraphicsQuality::Ultra);
        app.update();
        assert_eq!(app.world().resource::<ActiveQuality>().tier, GraphicsQuality::Ultra);
    }
}
