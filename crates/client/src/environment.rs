//! Ambient life along the coast: glints on the water, shore ripples.

use bevy::prelude::*;

use crate::render::effects::particles::{Kind, Particle, Particles};

/// Shallow/deep-water tiles that border land — anchor points for shore
/// ripples and the gulls' beat. Computed once per match.
#[derive(Resource, Default)]
pub struct ShoreList(pub Vec<Vec3>);

/// A drifting glint layer over the open water (scrolling baked sparkle dots).
#[derive(Component)]
pub struct SparkleLayer {
    pub speed: Vec2,
}

/// Soft white sparkle dots on transparency, tiled across the sea.
pub fn sparkle_image() -> Image {
    use bevy::asset::RenderAssetUsages;
    use bevy::image::{ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let n = 128u32;
    let mut data = vec![0u8; (n * n * 4) as usize];
    let mut h = 0x1234_5678u32;
    let mut rnd = || {
        h ^= h << 13;
        h ^= h >> 17;
        h ^= h << 5;
        h
    };
    for _ in 0..70 {
        let cx = (rnd() % n) as i32;
        let cy = (rnd() % n) as i32;
        let bright = 190 + (rnd() % 66) as i32;
        // a 2-3px soft glint
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let (x, y) = ((cx + dx).rem_euclid(n as i32), (cy + dy).rem_euclid(n as i32));
                let fall = if dx == 0 && dy == 0 { 1.0 } else { 0.35 };
                let i = ((y as u32 * n + x as u32) * 4) as usize;
                let a = (bright as f32 * fall) as u8;
                data[i] = 255;
                data[i + 1] = 255;
                data[i + 2] = 255;
                data[i + 3] = data[i + 3].max(a);
            }
        }
    }
    let mut img = Image::new(
        Extent3d { width: n, height: n, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: bevy::image::ImageAddressMode::Repeat,
        address_mode_v: bevy::image::ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    img
}

/// Scroll the two glint layers in opposite drifts — the sea glitters.
pub fn animate_sparkle(
    time: Res<Time>,
    q: Query<(&SparkleLayer, &MeshMaterial3d<StandardMaterial>)>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let t = time.elapsed_secs();
    for (layer, handle) in &q {
        if let Some(mut mat) = mats.get_mut(&handle.0) {
            mat.uv_transform.translation = layer.speed * t;
        }
    }
}

/// Now and then a ring of foam opens on a shore tile the camera can see.
pub fn spawn_shore_ripples(
    time: Res<Time>,
    shore: Option<Res<ShoreList>>,
    camera: Res<crate::camera::CameraState>,
    mut particles: ResMut<Particles>,
) {
    let Some(shore) = shore else { return };
    let due = time.delta_secs() * 6.0;
    let rings = due as usize + usize::from(particles.roll() < due.fract());
    if rings == 0 || shore.0.is_empty() {
        return;
    }
    let reach = camera.view_size * 1.6;
    let near = |p: &&Vec3| (p.x - camera.center.x).abs() < reach && (p.z - camera.center.z).abs() < reach;
    let seen: Vec<Vec3> = shore.0.iter().filter(near).copied().collect();
    if seen.is_empty() {
        return;
    }
    for _ in 0..rings {
        let at = seen[((particles.roll() * seen.len() as f32) as usize).min(seen.len() - 1)];
        particles.add(Particle {
            kind: Kind::Foam,
            at: at + Vec3::Y * 0.04,
            velocity: Vec3::ZERO,
            seconds: 1.8,
            size: Vec2::new(0.05, 0.55),
            drag: 1.0,
            lift: 0.0,
            colour: Vec3::splat(0.8),
            floor: f32::MIN,
        });
    }
}
