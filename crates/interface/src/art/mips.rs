use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

fn to_linear(v: u8) -> f32 {
    let c = f32::from(v) / 255.;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(v: f32) -> u8 {
    let c = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
    (c * 255.).round().clamp(0., 255.) as u8
}

/// Append halved copies down to 8 pixels, averaged in light and weighted by
/// cover so that no dark fringe creeps in from transparent neighbours.
pub fn add_mips(image: &mut Image) {
    if image.texture_descriptor.format != TextureFormat::Rgba8UnormSrgb || image.texture_descriptor.mip_level_count > 1 {
        return;
    }
    let Some(data) = image.data.as_mut() else { return };
    let table: Vec<f32> = (0..=255).map(to_linear).collect();
    let (mut w, mut h) = (image.texture_descriptor.size.width as usize, image.texture_descriptor.size.height as usize);
    let (mut from, mut levels) = (0, 1);
    while w >= 16 && h >= 16 && w.is_multiple_of(2) && h.is_multiple_of(2) {
        let (nw, nh) = (w / 2, h / 2);
        let start = data.len();
        for y in 0..nh {
            for x in 0..nw {
                let (mut rgb, mut cover) = ([0f32; 3], 0f32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let i = from + ((y * 2 + dy) * w + x * 2 + dx) * 4;
                    let a = f32::from(data[i + 3]) / 255.;
                    for (sum, &v) in rgb.iter_mut().zip(&data[i..i + 3]) {
                        *sum += table[usize::from(v)] * a;
                    }
                    cover += a;
                }
                let whole = cover.max(1e-4);
                data.extend(rgb.map(|v| to_srgb(v / whole)));
                data.push((cover * 63.75).round() as u8);
            }
        }
        (from, w, h, levels) = (start, nw, nh, levels + 1);
    }
    image.texture_descriptor.mip_level_count = levels;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension};

    #[test]
    fn a_shrunk_picture_keeps_its_colour_to_the_edge() {
        let size = Extent3d { width: 32, height: 32, depth_or_array_layers: 1 };
        let mut data = Vec::new();
        for i in 0..32 * 32 {
            data.extend(if i % 2 == 0 { [200, 40, 30, 255] } else { [0, 0, 0, 0] });
        }
        let mut image = Image::new(size, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
        add_mips(&mut image);
        assert_eq!(image.texture_descriptor.mip_level_count, 3);
        let data = image.data.unwrap();
        assert_eq!(data.len(), (32 * 32 + 16 * 16 + 8 * 8) * 4);
        assert_eq!(data[32 * 32 * 4..32 * 32 * 4 + 4], [200, 40, 30, 128]);
    }
}
