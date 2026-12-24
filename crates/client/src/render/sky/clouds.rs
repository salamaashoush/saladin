use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::DirectionalLightTexture;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::light_rig::{LightRig, SunLight};
use saladin_bridge::Screen;
use crate::render::core::frame::{Frame, FrameSystems};
use crate::render::core::overrides::RenderOverrides;
use crate::render::core::quality::ActiveQuality;
use crate::render::core::world_maps::WorldMaps;

/// Edge of one repeat of the cloud pattern, in world units across the light.
pub const CLOUD_CELL: f32 = 140.0;
/// Tiles per second a shadow travels over the ground.
pub const CLOUD_SPEED: f32 = 1.6;
/// Light left under the thickest cloud.
pub const CLOUD_FLOOR: f32 = 0.34;

const PATTERN: usize = 512;

/// Transmission of the cloud layer, one repeat, red channel.
pub const CLOUD_PATTERN: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a17");

pub struct CloudPlugin;

impl Plugin for CloudPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(&CLOUD_PATTERN, cookie_image())
            .expect("a fixed handle is always live");
        app.add_systems(
            PostUpdate,
            drift_clouds
                .before(TransformSystems::Propagate)
                .in_set(FrameSystems::Write)
                .run_if(in_state(Screen::Playing)),
        );
    }
}

/// Integer lattice hash; `f32` trigonometry hashes differ between CPUs.
fn lattice_value(x: i32, y: i32, period: i32, salt: u32) -> f32 {
    let (x, y) = (x.rem_euclid(period) as u32, y.rem_euclid(period) as u32);
    let mut h = x.wrapping_mul(0x9e37_79b9) ^ y.wrapping_mul(0x85eb_ca6b) ^ salt.wrapping_mul(0xc2b2_ae35);
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb_352d);
    h = (h ^ (h >> 15)).wrapping_mul(0x846c_a68b);
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn periodic_noise(p: Vec2, period: i32, salt: u32) -> f32 {
    let q = p * period as f32;
    let i = q.floor();
    let f = q - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let at = |dx: i32, dy: i32| lattice_value(i.x as i32 + dx, i.y as i32 + dy, period, salt);
    let low = at(0, 0) + (at(1, 0) - at(0, 0)) * u.x;
    let high = at(0, 1) + (at(1, 1) - at(0, 1)) * u.x;
    low + (high - low) * u.y
}

fn cloud_noise(p: Vec2) -> f32 {
    let mut total = 0.0;
    let mut weight = 0.0;
    for (octave, amplitude) in [(3, 1.0), (6, 0.55), (13, 0.3), (27, 0.15), (55, 0.07)] {
        total += periodic_noise(p, octave, octave as u32) * amplitude;
        weight += amplitude;
    }
    total / weight
}

/// Transmission of the cloud layer over one repeat, `CLOUD_FLOOR` to 1. Broad
/// clear lanes separate a few large banks: evenly spread blobs read as stains.
pub fn cloud_transmission(p: Vec2) -> f32 {
    let warp = Vec2::new(periodic_noise(p, 4, 91), periodic_noise(p, 4, 92)) - 0.5;
    let density = cloud_noise(p + warp * 0.12);
    let t = ((density - 0.525) / 0.11).clamp(0.0, 1.0);
    1.0 - (1.0 - CLOUD_FLOOR) * t * t * (3.0 - 2.0 * t)
}

fn cookie_image() -> Image {
    let mut data = Vec::with_capacity(PATTERN * PATTERN);
    for y in 0..PATTERN {
        for x in 0..PATTERN {
            let p = (Vec2::new(x as f32, y as f32) + 0.5) / PATTERN as f32;
            data.push((cloud_transmission(p) * 255.0).round() as u8);
        }
    }
    let mut image = Image::new(
        Extent3d { width: PATTERN as u32, height: PATTERN as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// Moving the light by a ground vector moves its pattern across the ground by
/// that same vector. Only the part across the beam matters, wrapped to one
/// repeat so an hour-long match loses no precision.
pub fn cloud_translation(rotation: Quat, drift: Vec2, cell: f32) -> Vec3 {
    let local = rotation.inverse() * Vec3::new(drift.x, 0.0, drift.y);
    rotation * Vec3::new(local.x.rem_euclid(cell), local.y.rem_euclid(cell), 0.0)
}

/// The light samples its texture over local -1..1, which it maps to 0..1 with
/// the horizontal axis reversed.
fn pattern_rows(rotation: Quat, drift: Vec2, cell: f32) -> [Vec4; 2] {
    let origin = cloud_translation(rotation, drift, cell);
    let (right, up) = (rotation * Vec3::X / cell, rotation * Vec3::Y / cell);
    [(-right).extend(0.5 + right.dot(origin)), up.extend(0.5 - up.dot(origin))]
}

fn drift_clouds(
    mut commands: Commands,
    time: Res<Time>,
    quality: Res<ActiveQuality>,
    overrides: Res<RenderOverrides>,
    rig: Res<LightRig>,
    maps: Res<WorldMaps>,
    mut frame: ResMut<Frame>,
    mut suns: Query<(Entity, &mut Transform, Has<DirectionalLightTexture>), With<SunLight>>,
) {
    let enabled = quality.settings.cloud_shadows && overrides.clouds != Some(0.0);
    let cell = overrides.clouds.filter(|cell| *cell > 1.0).unwrap_or(CLOUD_CELL);
    let speed = overrides.cloud_drift.unwrap_or(CLOUD_SPEED);
    let wind = maps.facts().map_or(Vec2::X, |facts| facts.wind);
    let drift = wind * (time.elapsed_secs() * speed);
    for (entity, mut transform, has_texture) in &mut suns {
        if enabled {
            // The light samples its texture over local -1..1.
            transform.scale = Vec3::splat(cell * 0.5);
            transform.translation = cloud_translation(rig.rotation(), drift, cell);
            if !has_texture {
                commands.entity(entity).insert(DirectionalLightTexture { image: CLOUD_PATTERN, tiled: true });
            }
        } else if has_texture {
            commands.entity(entity).remove::<DirectionalLightTexture>();
        }
    }
    let [u, v] = if enabled { pattern_rows(rig.rotation(), drift, cell) } else { [Vec4::ZERO; 2] };
    frame.cloud_u = u;
    frame.cloud_v = v;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::sky::light_rig::LightKey;

    #[test]
    fn the_pattern_tiles_and_keeps_most_of_the_ground_in_sun() {
        let mut sunny = 0;
        let mut shaded = 0;
        for y in 0..128 {
            for x in 0..128 {
                let v = cloud_transmission(Vec2::new(x as f32, y as f32) / 128.0);
                assert!((CLOUD_FLOOR..=1.0).contains(&v));
                sunny += usize::from(v > 0.95);
                shaded += usize::from(v < 0.6);
            }
            let y = y as f32 / 128.0;
            let seam = (cloud_transmission(Vec2::new(0.0, y)) - cloud_transmission(Vec2::new(1.0, y))).abs();
            assert!(seam < 1e-4, "seam of {seam} at {y}");
        }
        let total = 128.0 * 128.0;
        assert!((0.45..0.80).contains(&(sunny as f32 / total)), "sunny share {}", sunny as f32 / total);
        assert!((0.08..0.35).contains(&(shaded as f32 / total)), "shaded share {}", shaded as f32 / total);
    }

    #[test]
    fn shadows_cross_level_ground_at_wind_speed() {
        let rig = LightRig::new(LightKey::Golden, 3);
        let sample = |ground: Vec2, drift: Vec2| {
            let light = Transform::from_rotation(rig.rotation())
                .with_translation(cloud_translation(rig.rotation(), drift, CLOUD_CELL));
            let local = light.to_matrix().inverse().transform_point3(Vec3::new(ground.x, 0.0, ground.y));
            local.xy().rem_euclid(Vec2::splat(CLOUD_CELL))
        };
        let wind = Vec2::new(0.8, 0.6);
        for seconds in [0.0, 12.0, 700.0] {
            let drift = wind * CLOUD_SPEED * seconds;
            let moved = sample(Vec2::new(40.0, 90.0) + drift, drift);
            let start = sample(Vec2::new(40.0, 90.0), Vec2::ZERO);
            let gap = (moved - start).abs();
            let gap = gap.min(Vec2::splat(CLOUD_CELL) - gap);
            assert!(gap.length() < 0.01, "after {seconds} s the pattern slid by {gap}");
        }
    }
    #[test]
    fn shaders_read_the_pattern_where_the_light_does() {
        let rig = LightRig::new(LightKey::Day, 9);
        let drift = Vec2::new(31.0, -12.0);
        let light = Transform::from_rotation(rig.rotation())
            .with_translation(cloud_translation(rig.rotation(), drift, CLOUD_CELL))
            .with_scale(Vec3::splat(CLOUD_CELL * 0.5));
        let [u, v] = pattern_rows(rig.rotation(), drift, CLOUD_CELL);
        for point in [Vec3::ZERO, Vec3::new(120.0, 4.0, 77.0), Vec3::new(300.0, 18.0, 12.0)] {
            let local = light.to_matrix().inverse().transform_point3(point);
            let expected = local.xy() * Vec2::new(-0.5, 0.5) + 0.5;
            let actual = Vec2::new(u.dot(point.extend(1.0)), v.dot(point.extend(1.0)));
            assert!((expected - actual).length() < 1e-3, "{expected} vs {actual}");
        }
    }
}
