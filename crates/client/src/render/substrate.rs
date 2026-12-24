use super::terrain_material::TerrainExtension;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDataOrder, TextureDimension, TextureFormat};
use saladin_sim::{Biome, WORLD_SIZE};

const SIZE: usize = 256;
const PERIOD: f32 = 2.0;

fn hash(x: i32, y: i32, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e3779b9) ^ (y as u32).wrapping_mul(0x85ebca6b) ^ salt;
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb352d);
    h ^= h >> 15;
    (h >> 8) as f32 / 16777216.0
}

fn noise(p: Vec2, cells: i32, salt: u32) -> f32 {
    let q = p * cells as f32;
    let at = q.floor().as_ivec2();
    let t = q.fract();
    let t = t * t * (Vec2::splat(3.0) - t * 2.0);
    let value = |x: i32, y: i32| hash(x.rem_euclid(cells), y.rem_euclid(cells), salt);
    let a = value(at.x, at.y);
    let b = value(at.x + 1, at.y);
    let c = value(at.x, at.y + 1);
    let d = value(at.x + 1, at.y + 1);
    (a + (b - a) * t.x) * (1.0 - t.y) + (c + (d - c) * t.x) * t.y
}

fn cells(p: Vec2, count: i32, salt: u32) -> (f32, f32, f32) {
    let q = p * count as f32;
    let at = q.floor().as_ivec2();
    let mut first = f32::INFINITY;
    let mut second = f32::INFINITY;
    let mut tone = 0.0;
    for y in -1..=1 {
        for x in -1..=1 {
            let a = at + IVec2::new(x, y);
            let sx = a.x.rem_euclid(count);
            let sy = a.y.rem_euclid(count);
            let center = a.as_vec2() + Vec2::new(hash(sx, sy, salt), hash(sx, sy, salt + 71));
            let d = center.distance_squared(q);
            if d < first {
                second = first;
                first = d;
                tone = hash(sx, sy, salt + 173);
            } else if d < second {
                second = d;
            }
        }
    }
    (first.sqrt(), second.sqrt(), tone)
}

fn sample(layer: usize, p: Vec2) -> (Vec3, f32, f32) {
    let fine = noise(p, 97, 163);
    match layer {
        0 => {
            let warped = p + Vec2::new(noise(p, 11, 19), noise(p, 11, 23)) * 0.025;
            let (d, second, tone) = cells(warped, 17, 73);
            let edge = ((second - d) / 0.12).clamp(0.0, 1.0);
            let clod = edge * edge * (3.0 - 2.0 * edge);
            let gravel = (1.0 - d / 0.13).max(0.0) * f32::from(tone > 0.97);
            let h = clod * 0.002 + gravel * 0.003 + fine * 0.0003;
            let color = Vec3::new(0.22, 0.158, 0.097)
                * (0.80 + clod * 0.10 + tone * 0.16 + fine * 0.05);
            (
                color.lerp(Vec3::new(0.32, 0.29, 0.23), gravel * 0.55),
                h,
                0.92 - gravel * 0.10,
            )
        }
        1 => {
            let phase = p.x * std::f32::consts::TAU * 19.0 + noise(p, 5, 211) * 3.0;
            let ripple = (phase.sin() * 0.5 + 0.5).powi(3);
            let h = ripple * 0.004 + fine * 0.0004;
            (
                Vec3::new(0.48, 0.385, 0.235) * (0.94 + fine * 0.09 + ripple * 0.035),
                h,
                0.94,
            )
        }
        2 => {
            let q = p * 25.0;
            let at = q.floor().as_ivec2();
            let mut leaf = 0.0f32;
            let mut hue = 0.0;
            for y in -1..=1 {
                for x in -1..=1 {
                    let a = at + IVec2::new(x, y);
                    let sx = a.x.rem_euclid(25);
                    let sy = a.y.rem_euclid(25);
                    let angle = hash(sx, sy, 411) * std::f32::consts::TAU;
                    let direction = Vec2::new(angle.cos(), angle.sin());
                    let offset = q - a.as_vec2() - Vec2::new(hash(sx, sy, 991), hash(sx, sy, 997));
                    let along = offset.dot(direction);
                    let across = offset.perp_dot(direction) + along * along * 0.35;
                    let blade = (1.0 - (across / 0.085).abs()).clamp(0.0, 1.0)
                        * (1.0 - (along / 0.75).abs()).clamp(0.0, 1.0);
                    if blade > leaf {
                        leaf = blade;
                        hue = hash(sx, sy, 999);
                    }
                }
            }
            let soil = Vec3::new(0.14, 0.17, 0.065) * (0.90 + fine * 0.17);
            let grass = Vec3::new(0.20, 0.245, 0.085).lerp(Vec3::new(0.31, 0.27, 0.14), hue * 0.65);
            (
                soil.lerp(grass, leaf.sqrt()),
                leaf * 0.008 + fine * 0.0008,
                0.91 - leaf * 0.06,
            )
        }
        _ => {
            let (d, second, tone) = cells(p, 7, 571);
            let crack = ((second - d) / 0.08).clamp(0.0, 1.0);
            let phase = p.y * std::f32::consts::TAU * 13.0 + noise(p, 4, 133) * 2.0;
            let seam = (phase.sin().abs() / 0.2).clamp(0.0, 1.0);
            let h = crack * 0.017 + seam * 0.006 + noise(p, 41, 13) * 0.0015;
            let color = Vec3::new(0.34, 0.31, 0.255)
                * (0.75 + tone * 0.35)
                * (0.75 + crack * 0.25)
                * (0.87 + seam * 0.13);
            (color, h, 0.79 + tone * 0.10)
        }
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn material_images() -> (Image, Image) {
    let mut colors = Vec::new();
    let mut normals = Vec::new();
    for layer in 0..4 {
        let mut pixels = Vec::with_capacity(SIZE * SIZE);
        let mut heights = Vec::with_capacity(SIZE * SIZE);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (color, height, roughness) =
                    sample(layer, Vec2::new(x as f32, y as f32) / SIZE as f32);
                pixels.push([color.x, color.y, color.z, roughness]);
                heights.push(height);
            }
        }
        let mut shape = Vec::with_capacity(SIZE * SIZE);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = (heights[y * SIZE + (x + 1) % SIZE]
                    - heights[y * SIZE + (x + SIZE - 1) % SIZE])
                    * SIZE as f32
                    / (2.0 * PERIOD);
                let dy = (heights[((y + 1) % SIZE) * SIZE + x]
                    - heights[((y + SIZE - 1) % SIZE) * SIZE + x])
                    * SIZE as f32
                    / (2.0 * PERIOD);
                let n = Vec3::new(-dx, -dy, 1.0).normalize();
                shape.push([
                    n.x * 0.5 + 0.5,
                    n.y * 0.5 + 0.5,
                    n.z * 0.5 + 0.5,
                    heights[y * SIZE + x] / 0.03,
                ]);
            }
        }
        for (target, destination) in [(&mut pixels, &mut colors), (&mut shape, &mut normals)] {
            let mut size = SIZE;
            loop {
                destination.extend(target.iter().flat_map(|pixel| pixel.map(byte)));
                if size == 1 {
                    break;
                }
                let next = size / 2;
                let mut reduced = vec![[0.0; 4]; next * next];
                for y in 0..next {
                    for x in 0..next {
                        for dy in 0..2 {
                            for dx in 0..2 {
                                for c in 0..4 {
                                    reduced[y * next + x][c] +=
                                        target[(y * 2 + dy) * size + x * 2 + dx][c] * 0.25;
                                }
                            }
                        }
                    }
                }
                *target = reduced;
                size = next;
            }
        }
    }
    let image = |data: Vec<u8>| {
        let mut image = Image::new(
            Extent3d {
                width: SIZE as u32,
                height: SIZE as u32,
                depth_or_array_layers: 4,
            },
            TextureDimension::D2,
            vec![0; SIZE * SIZE * 4 * 4],
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.data = Some(data);
        image.data_order = TextureDataOrder::LayerMajor;
        image.texture_descriptor.mip_level_count = SIZE.ilog2() + 1;
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            anisotropy_clamp: 4,
            ..ImageSamplerDescriptor::linear()
        });
        image
    };
    (image(colors), image(normals))
}

fn weights(b: Biome, fertility: f32, moisture: f32, slope: f32) -> [f32; 4] {
    let sand = match b {
        Biome::Sand | Biome::Desert | Biome::Dunes => 1.0,
        Biome::Wadi => 0.3,
        _ => 0.0,
    };
    let vegetation = match b {
        Biome::Grassland | Biome::Forest | Biome::Oasis | Biome::Marsh | Biome::Pine => 0.85,
        Biome::Steppe | Biome::Savanna | Biome::Scrub | Biome::OliveGrove => 0.55,
        Biome::Hills | Biome::Alpine => 0.35,
        _ => 0.0,
    } * (0.75 + fertility * 0.25)
        * (0.8 + moisture * 0.2)
        * (1.0 - slope * 1.2).clamp(0.0, 1.0);
    let stone = match b {
        Biome::Hammada => 0.72,
        Biome::Mountain | Biome::Cliff => 0.6,
        _ => 0.0,
    };
    [sand, vegetation, stone, f32::from(matches!(b, Biome::Snow | Biome::SaltFlat))]
}

fn substrate_image(seed: u64) -> Image {
    let grid = saladin_sim::worldgrid::world_grid(seed);
    let size = WORLD_SIZE as usize;
    let original: Vec<_> = (0..size * size)
        .map(|i| {
            weights(
                grid.biome[i],
                grid.fertility[i].to_num::<f32>(),
                grid.hydrology.as_ref().map_or(grid.moisture[i], |hydrology| hydrology.available_moisture[i]).to_num::<f32>(),
                grid.slope[i].to_num::<f32>(),
            )
        })
        .collect();
    let mut data = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut value = [0.0; 4];
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let tx = (x as i32 + dx).clamp(0, size as i32 - 1) as usize;
                    let ty = (y as i32 + dy).clamp(0, size as i32 - 1) as usize;
                    let w = if dx == 0 { 2.0 } else { 1.0 } * if dy == 0 { 2.0 } else { 1.0 };
                    for c in 0..4 {
                        value[c] += original[ty * size + tx][c] * w / 16.0;
                    }
                }
            }
            data.extend(value.map(byte));
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size as u32,
            height: size as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

pub fn material(seed: u64, images: &mut Assets<Image>) -> TerrainExtension {
    let (albedo, normal) = material_images();
    TerrainExtension {
        substrate_map: Some(images.add(substrate_image(seed))),
        surface_albedo: Some(images.add(albedo)),
        surface_normal: Some(images.add(normal)),
        surface: Vec4::new(1.0 / WORLD_SIZE as f32, 1.0 / PERIOD, 1.0, 0.0),
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeating_materials_join_without_a_height_or_color_seam() {
        for layer in 0..4 {
            for i in 0..64 {
                let t = i as f32 / 64.0;
                for (a, b) in [(Vec2::new(0.0, t), Vec2::new(1.0, t)),
                    (Vec2::new(t, 0.0), Vec2::new(t, 1.0))] {
                    let (ca, ha, ra) = sample(layer, a);
                    let (cb, hb, rb) = sample(layer, b);
                    assert!(ca.distance(cb) < 0.0001, "layer {layer} color seam at {t}");
                    assert!((ha - hb).abs() < 0.00001, "layer {layer} height seam at {t}");
                    assert!((ra - rb).abs() < 0.0001, "layer {layer} roughness seam at {t}");
                }
            }
        }
    }

    #[test]
    fn texture_arrays_have_complete_mip_chains_for_all_four_materials() {
        let bytes_per_layer: usize = (0..=SIZE.ilog2()).map(|mip| (SIZE >> mip).pow(2) * 4).sum();
        let (albedo, normal) = material_images();
        for image in [albedo, normal] {
            assert_eq!(image.texture_descriptor.size.depth_or_array_layers, 4);
            assert_eq!(image.texture_descriptor.mip_level_count, SIZE.ilog2() + 1);
            assert_eq!(image.data.as_ref().unwrap().len(), bytes_per_layer * 4);
        }
    }
}
