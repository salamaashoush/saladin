use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::fxaa::Fxaa;
use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::Hdr;
use bevy::core_pipeline::prepass::{DeferredPrepass, DepthPrepass, MotionVectorPrepass, NormalPrepass};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion, ScreenSpaceReflections, ScreenSpaceTransmission};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::render::render_resource::TextureUsages;

use super::WorldView;
use crate::camera::{CameraState, GameCamera};
use crate::render::core::overrides::RenderOverrides;
use crate::render::core::quality::{ActiveQuality, Antialiasing, QualitySettings};

const SHARPENING: f32 = 0.3;

/// Everything the world camera always carries. Tier-dependent parts are added
/// by `apply_quality`.
pub fn world_camera() -> impl Bundle {
    (
        WorldView,
        // The composite reads the depth water and terrain left behind.
        Camera3d {
            depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING).into(),
            ..default()
        },
        Hdr,
        Msaa::Off,
        (DepthPrepass, NormalPrepass, DeferredPrepass),
        Bloom { intensity: 0.03, ..Bloom::NATURAL },
        Tonemapping::TonyMcMapface,
        DebandDither::Enabled,
        ScreenSpaceTransmission::default(),
    )
}

pub struct CameraStackPlugin;

impl Plugin for CameraStackPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (apply_quality, choose_tonemapping, scale_occlusion.after(apply_quality)));
    }
}

/// What a camera is currently set up for.
#[derive(Component, PartialEq)]
struct AppliedQuality(QualitySettings);

fn apply_quality(
    mut commands: Commands,
    quality: Res<ActiveQuality>,
    cameras: Query<(Entity, Option<&AppliedQuality>), With<GameCamera>>,
) {
    let settings = quality.settings;
    for (entity, applied) in &cameras {
        if applied.is_some_and(|applied| applied.0 == settings) {
            continue;
        }
        let mut camera = commands.entity(entity);
        camera.insert(AppliedQuality(settings));

        if settings.antialiasing != Antialiasing::Temporal {
            camera.remove::<(
                TemporalAntiAliasing,
                ContrastAdaptiveSharpening,
                MotionVectorPrepass,
                TemporalJitter,
                MipBias,
            )>();
        }
        match settings.antialiasing {
            Antialiasing::Fast => camera.remove::<Smaa>().insert(Fxaa::default()),
            Antialiasing::Spatial => camera.remove::<Fxaa>().insert(Smaa { preset: SmaaPreset::High }),
            Antialiasing::Temporal => camera.remove::<(Fxaa, Smaa)>().insert((
                TemporalAntiAliasing::default(),
                ContrastAdaptiveSharpening { enabled: true, sharpening_strength: SHARPENING, denoise: false },
            )),
        };
        match settings.occlusion {
            Some(quality_level) => camera.insert(ScreenSpaceAmbientOcclusion { quality_level, ..default() }),
            None => camera.remove::<ScreenSpaceAmbientOcclusion>(),
        };
        match settings.contact_shadow_steps {
            0 => camera.remove::<ContactShadows>(),
            linear_steps => camera.insert(ContactShadows { linear_steps, thickness: 0.15, length: 0.4 }),
        };
        if settings.screen_space_reflections {
            camera.insert(ScreenSpaceReflections::default());
        } else {
            camera.remove::<ScreenSpaceReflections>();
        }
    }
}

fn choose_tonemapping(overrides: Res<RenderOverrides>, mut cameras: Query<&mut Tonemapping, With<GameCamera>>) {
    let Some(wanted) = overrides.tonemapping else { return };
    for mut current in &mut cameras {
        current.set_if_neq(wanted);
    }
}

/// Occlusion that darkens a doorway up close would be a hairline from high
/// up, so its reach grows with the view.
fn occlusion_radius(view_size: f32) -> f32 {
    let t = ((view_size - 10.0) / 75.0).clamp(0.0, 1.0);
    0.8 + 1.7 * t
}

fn scale_occlusion(state: Res<CameraState>, mut cameras: Query<&mut ScreenSpaceAmbientOcclusion, With<GameCamera>>) {
    let radius = occlusion_radius(state.view_size);
    for mut occlusion in &mut cameras {
        if (occlusion.radius - radius).abs() > 0.02 {
            occlusion.radius = radius;
            occlusion.constant_object_thickness = 0.35;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::UserConfig;
    use crate::render::core::quality::{GraphicsQuality, QualityPlugin};

    fn app() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<UserConfig>()
            .init_resource::<RenderOverrides>()
            .add_plugins((QualityPlugin, CameraStackPlugin));
        crate::camera::spawn_camera(app.world_mut());
        let mut cameras = app.world_mut().query_filtered::<Entity, With<GameCamera>>();
        let camera = cameras.single(app.world()).unwrap();
        (app, camera)
    }

    #[test]
    fn switching_antialiasing_keeps_occlusion_prepasses_and_disables_msaa() {
        let (mut app, camera) = app();
        for want in [true, false, true] {
            app.world_mut().resource_mut::<UserConfig>().temporal_antialiasing = want;
            app.update();
            let world = app.world();
            assert_eq!(world.get::<TemporalAntiAliasing>(camera).is_some(), want);
            assert_eq!(world.get::<ContrastAdaptiveSharpening>(camera).is_some(), want);
            assert_eq!(world.get::<TemporalJitter>(camera).is_some(), want);
            assert_eq!(world.get::<Smaa>(camera).is_some(), !want);
            assert_eq!(world.get::<Msaa>(camera), Some(&Msaa::Off));
            assert!(world.get::<DepthPrepass>(camera).is_some());
            assert!(world.get::<NormalPrepass>(camera).is_some());
            assert!(world.get::<DeferredPrepass>(camera).is_some());
            assert!(world.get::<ScreenSpaceAmbientOcclusion>(camera).is_some());
        }
    }

    #[test]
    fn every_tier_change_leaves_exactly_one_edge_filter() {
        let (mut app, camera) = app();
        use GraphicsQuality::*;
        for tier in [Low, Ultra, Medium, High, Low, Medium] {
            app.world_mut().resource_mut::<UserConfig>().graphics = Some(tier);
            app.update();
            let world = app.world();
            let filters = [
                world.get::<Fxaa>(camera).is_some(),
                world.get::<Smaa>(camera).is_some(),
                world.get::<TemporalAntiAliasing>(camera).is_some(),
            ];
            let expected = match tier {
                Low => [true, false, false],
                Medium => [false, true, false],
                High | Ultra => [false, false, true],
            };
            assert_eq!(filters, expected, "{tier:?}");
            assert_eq!(world.get::<ContactShadows>(camera).is_some(), tier != Low);
            assert_eq!(world.get::<ScreenSpaceAmbientOcclusion>(camera).is_some(), tier != Low);
            assert_eq!(world.get::<ScreenSpaceReflections>(camera).is_some(), tier == Ultra);
            assert!(world.get::<DeferredPrepass>(camera).is_some(), "deferred materials vanish without it");
        }
    }

    #[test]
    fn occlusion_reaches_further_from_higher_up() {
        assert_eq!(occlusion_radius(4.0), 0.8);
        assert_eq!(occlusion_radius(85.0), 2.5);
        assert!(occlusion_radius(45.0) > occlusion_radius(18.0));
    }
}
