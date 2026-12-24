//! The art ships as plain PNG. Uploading that as it is would shimmer at game
//! zoom (no mip levels) and cost four times the memory, so both are fixed
//! here, off the main thread.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// sRGB colour with an independent mask in alpha.
    Colour,
    /// Tangent-space normal; blue is rebuilt in the shader.
    Normal,
    /// Three unrelated linear channels.
    Data,
}

struct Level {
    width: usize,
    height: usize,
    texels: Vec<[f32; 4]>,
}

fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

fn halve(level: &Level, purpose: Purpose) -> Level {
    let (width, height) = ((level.width / 2).max(1), (level.height / 2).max(1));
    let mut texels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let mut sum = Vec4::ZERO;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let sx = (x * 2 + dx).min(level.width - 1);
                let sy = (y * 2 + dy).min(level.height - 1);
                sum += Vec4::from_array(level.texels[sy * level.width + sx]);
            }
            let mut mean = sum * 0.25;
            if purpose == Purpose::Normal {
                mean = mean.truncate().normalize_or(Vec3::Z).extend(1.0);
            }
            texels.push(mean.to_array());
        }
    }
    Level { width, height, texels }
}

/// Builds every mip level and, where the GPU can read it, block-compresses.
pub fn prepare(image: &Image, purpose: Purpose, compress: bool) -> Option<Image> {
    let size = image.size();
    let bytes = image.data.as_ref()?;
    let channels = bytes.len() / (size.x * size.y) as usize;
    if channels != 4 {
        return None;
    }
    let decode: Vec<f32> = (0..256)
        .map(|i| {
            let v = i as f32 / 255.0;
            match purpose {
                Purpose::Colour => to_linear(v),
                Purpose::Normal => v * 2.0 - 1.0,
                Purpose::Data => v,
            }
        })
        .collect();
    let texels = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|t| {
            let [r, g, b] = [t[0], t[1], t[2]].map(|c| decode[c as usize]);
            [r, g, b, f32::from(t[3]) / 255.0]
        })
        .collect();
    let mut level = Level { width: size.x as usize, height: size.y as usize, texels };
    let mut data = Vec::new();
    let mut mips = 0;
    loop {
        mips += 1;
        encode(&level, purpose, compress, &mut data);
        if level.width == 1 && level.height == 1 {
            break;
        }
        level = halve(&level, purpose);
    }
    let format = match (purpose, compress) {
        (Purpose::Colour, true) => TextureFormat::Bc3RgbaUnormSrgb,
        (Purpose::Colour, false) => TextureFormat::Rgba8UnormSrgb,
        (Purpose::Normal, true) => TextureFormat::Bc5RgUnorm,
        (Purpose::Normal, false) => TextureFormat::Rg8Unorm,
        (Purpose::Data, true) => TextureFormat::Bc1RgbaUnorm,
        (Purpose::Data, false) => TextureFormat::Rgba8Unorm,
    };
    let mut out = Image::new_uninit(
        Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    out.data = Some(data);
    out.texture_descriptor.mip_level_count = mips;
    out.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    Some(out)
}

fn encode(level: &Level, purpose: Purpose, compress: bool, out: &mut Vec<u8>) {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let stored = |t: [f32; 4]| match purpose {
        Purpose::Colour => [byte(to_srgb(t[0])), byte(to_srgb(t[1])), byte(to_srgb(t[2])), byte(t[3])],
        Purpose::Normal => [byte(t[0] * 0.5 + 0.5), byte(t[1] * 0.5 + 0.5), 0, 255],
        Purpose::Data => t.map(byte),
    };
    if !compress {
        for texel in &level.texels {
            let t = stored(*texel);
            out.extend_from_slice(if purpose == Purpose::Normal { &t[..2] } else { &t });
        }
        return;
    }
    for by in (0..level.height).step_by(4) {
        for bx in (0..level.width).step_by(4) {
            let block: [[u8; 4]; 16] = std::array::from_fn(|i| {
                let x = (bx + i % 4).min(level.width - 1);
                let y = (by + i / 4).min(level.height - 1);
                stored(level.texels[y * level.width + x])
            });
            match purpose {
                Purpose::Colour => {
                    out.extend(channel_block(&block, 3));
                    out.extend(colour_block(&block));
                }
                Purpose::Normal => {
                    out.extend(channel_block(&block, 0));
                    out.extend(channel_block(&block, 1));
                }
                Purpose::Data => out.extend(colour_block(&block)),
            }
        }
    }
}

/// BC4: two end points and sixteen three-bit steps between them.
fn channel_block(block: &[[u8; 4]; 16], channel: usize) -> [u8; 8] {
    let values = block.map(|t| i32::from(t[channel]));
    let (low, high) = values.iter().fold((255, 0), |(l, h), &v| (l.min(v), h.max(v)));
    let mut out = [0u8; 8];
    out[0] = high as u8;
    out[1] = low as u8;
    if high > low {
        let mut bits = 0u64;
        for (i, v) in values.iter().enumerate() {
            let step = ((high - v) * 7 + (high - low) / 2) / (high - low);
            let code = match step {
                0 => 0,
                7 => 1,
                s => s + 1,
            };
            bits |= (code as u64) << (3 * i);
        }
        out[2..].copy_from_slice(&bits.to_le_bytes()[..6]);
    }
    out
}

fn pack565(c: Vec3) -> u16 {
    let c = c.clamp(Vec3::ZERO, Vec3::splat(255.0));
    let part = |v: f32, max: f32| (v / 255.0 * max + 0.5) as u16;
    part(c.x, 31.0) << 11 | part(c.y, 63.0) << 5 | part(c.z, 31.0)
}

fn unpack565(c: u16) -> Vec3 {
    Vec3::new(f32::from(c >> 11) / 31.0, f32::from(c >> 5 & 63) / 63.0, f32::from(c & 31) / 31.0) * 255.0
}

/// BC1 in its four-colour mode: end points along the block's main axis, then
/// refitted once to the steps the texels chose.
fn colour_block(block: &[[u8; 4]; 16]) -> [u8; 8] {
    let texels = block.map(|t| Vec3::new(f32::from(t[0]), f32::from(t[1]), f32::from(t[2])));
    let mean = texels.iter().sum::<Vec3>() / 16.0;
    let mut spread = Mat3::ZERO;
    for t in &texels {
        let d = *t - mean;
        spread += Mat3::from_cols(d * d.x, d * d.y, d * d.z);
    }
    let mut axis = Vec3::new(0.6, 0.7, 0.4);
    for _ in 0..4 {
        axis = (spread * axis).normalize_or(axis);
    }
    let along = texels.map(|t| (t - mean).dot(axis));
    let (low, high) = along.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    let mut best = fit(&texels, mean + axis * high, mean + axis * low);
    // Least squares for the end points, given each texel's share of them.
    let (mut aa, mut ab, mut bb, mut ax, mut bx) = (0.0, 0.0, 0.0, Vec3::ZERO, Vec3::ZERO);
    for (i, t) in texels.iter().enumerate() {
        let a = [1.0, 0.0, 2.0 / 3.0, 1.0 / 3.0][(best.1 >> (2 * i) & 3) as usize];
        let b = 1.0 - a;
        aa += a * a;
        ab += a * b;
        bb += b * b;
        ax += *t * a;
        bx += *t * b;
    }
    let det = aa * bb - ab * ab;
    if det > 1e-3 {
        let refined = fit(&texels, (ax * bb - bx * ab) / det, (bx * aa - ax * ab) / det);
        if refined.2 < best.2 {
            best = refined;
        }
    }
    let ([a, b], codes, _) = best;
    let mut out = [0u8; 8];
    out[..2].copy_from_slice(&a.to_le_bytes());
    out[2..4].copy_from_slice(&b.to_le_bytes());
    out[4..].copy_from_slice(&codes.to_le_bytes());
    out
}

fn fit(texels: &[Vec3; 16], a: Vec3, b: Vec3) -> ([u16; 2], u32, f32) {
    let (mut a, mut b) = (pack565(a), pack565(b));
    if a < b {
        std::mem::swap(&mut a, &mut b);
    }
    let (ca, cb) = (unpack565(a), unpack565(b));
    if a == b {
        return ([a, b], 0, texels.iter().map(|t| t.distance_squared(ca)).sum());
    }
    let palette = [ca, cb, ca.lerp(cb, 1.0 / 3.0), ca.lerp(cb, 2.0 / 3.0)];
    let mut codes = 0;
    let mut error = 0.0;
    for (i, t) in texels.iter().enumerate() {
        let (code, gap) = palette
            .iter()
            .map(|p| p.distance_squared(*t))
            .enumerate()
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .expect("four colours");
        codes |= (code as u32) << (2 * i);
        error += gap;
    }
    ([a, b], codes, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_colour(block: &[u8]) -> [Vec3; 16] {
        let a = u16::from_le_bytes([block[0], block[1]]);
        let b = u16::from_le_bytes([block[2], block[3]]);
        let codes = u32::from_le_bytes(block[4..8].try_into().unwrap());
        let (ca, cb) = (unpack565(a), unpack565(b));
        assert!(a >= b, "the other mode would punch holes");
        let palette = [ca, cb, ca.lerp(cb, 1.0 / 3.0), ca.lerp(cb, 2.0 / 3.0)];
        std::array::from_fn(|i| palette[(codes >> (2 * i) & 3) as usize])
    }

    #[test]
    fn blocks_decode_close_to_what_went_in() {
        let block: [[u8; 4]; 16] = std::array::from_fn(|i| {
            let t = i as f32 / 15.0;
            [(120.0 + 90.0 * t) as u8, (100.0 + 70.0 * t) as u8, (70.0 + 40.0 * t) as u8, (i * 17) as u8]
        });
        for (out, texel) in decode_colour(&colour_block(&block)).iter().zip(&block) {
            let gap = (*out - Vec3::new(texel[0].into(), texel[1].into(), texel[2].into())).abs().max_element();
            assert!(gap < 18.0, "{gap}");
        }
        let alpha = channel_block(&block, 3);
        let bits = u64::from_le_bytes([alpha[2], alpha[3], alpha[4], alpha[5], alpha[6], alpha[7], 0, 0]);
        for (i, texel) in block.iter().enumerate() {
            let value = match bits >> (3 * i) & 7 {
                0 => i32::from(alpha[0]),
                1 => i32::from(alpha[1]),
                c => ((8 - c as i32) * i32::from(alpha[0]) + (c as i32 - 1) * i32::from(alpha[1])) / 7,
            };
            assert!((value - i32::from(texel[3])).abs() <= 19, "texel {i}: {value} for {}", texel[3]);
        }
    }

    #[test]
    fn a_prepared_texture_has_every_level_and_the_bytes_the_gpu_expects() {
        let source = Image::new_fill(
            Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
            TextureDimension::D2,
            &[180, 140, 90, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD,
        );
        let expected = |block: usize| [16, 8, 4, 2, 1, 1, 1].iter().map(|n| n * n * block).sum::<usize>();
        for (purpose, block) in [(Purpose::Colour, 16), (Purpose::Normal, 16), (Purpose::Data, 8)] {
            let image = prepare(&source, purpose, true).unwrap();
            assert_eq!(image.texture_descriptor.mip_level_count, 7);
            assert_eq!(image.data.unwrap().len(), expected(block), "{purpose:?}");
        }
        let plain = prepare(&source, Purpose::Colour, false).unwrap();
        let texels = plain.data.unwrap();
        assert_eq!(&texels[texels.len() - 4..], &[180, 140, 90, 255], "averaging a flat colour must not shift it");
    }
}
