//! The world as a map: the ground's own colours under a raking light.

use bevy::prelude::*;

use super::ground_kind::GroundKind;
use super::palette::{self, Palette};
use super::sim_source::{APRON, LATTICE, PLAY, TILES, WorldFields};

/// The playable square, `size` pixels to a side, sRGB with alpha, rows along x.
pub fn chart(fields: &WorldFields, size: usize) -> Vec<u8> {
    let palette = Palette::for_climate(fields.climate).unwrap_or_default().linear();
    let (shallow, deep) = (palette[5].truncate(), palette[6].truncate());
    let tones = GroundKind::ALL.map(|kind| palette::linear(kind.look().tone).truncate());
    let ink = palette::linear(0x3A4048).truncate();
    let road = palette::linear(0xC9A878).truncate();
    let wood = palette::linear(0x46603A).truncate();
    let light = Vec3::new(-0.62, 0.55, -0.56).normalize();
    let step = PLAY as f32 / size as f32;
    let mut pixels: Vec<Vec3> = Vec::with_capacity(size * size);
    for z in 0..size {
        for x in 0..size {
            let p = (Vec2::new(x as f32, z as f32) + 0.5) * step + APRON as f32;
            let i = (p.y * 2.0).round() as usize * LATTICE + (p.x * 2.0).round() as usize;
            if fields.shore[i] < 0.0 {
                let depth = fields.water[i] - fields.ground[i];
                let sea = shallow.lerp(deep, (depth * 0.34).clamp(0.0, 1.0));
                pixels.push(sea * if fields.shore[i] > -0.8 { 0.72 } else { 1.0 });
                continue;
            }
            // Labels are averaged over a tile's neighbours; a map has no use
            // for the jagged line between two kinds of grass.
            let (cx, cz) = (p.x as usize, p.y as usize);
            let mut tone = Vec3::ZERO;
            for dz in 0..3 {
                for dx in 0..3 {
                    let tile = (cz + dz - 1).min(TILES - 1) * TILES + (cx + dx - 1).min(TILES - 1);
                    let kind = fields.kind[tile];
                    let trees = matches!(kind, GroundKind::OakWood | GroundKind::PineWood | GroundKind::CedarWood);
                    tone += if trees { wood } else { tones[kind as usize] };
                }
            }
            tone /= 9.0;
            let rise = |d: usize| (fields.ground[i + 2 * d] - fields.ground[i - 2 * d]) * 0.5;
            let normal = Vec3::new(-rise(1), 1.0, -rise(LATTICE)).normalize();
            let shade = 0.42 + normal.dot(light).max(0.0) * 1.05;
            let steep = ((0.72 - normal.y) * 4.0).clamp(0.0, 0.6);
            let snow = palette[7].truncate();
            pixels.push(tone.lerp(ink, steep).lerp(snow, fields.snow[i]) * shade);
        }
    }
    for line in &fields.roads {
        for ends in line.points.windows(2) {
            let count = (ends[0].distance(ends[1]) / step * 2.0).ceil() as usize;
            for k in 0..=count {
                let p = ends[0].lerp(ends[1], k as f32 / count.max(1) as f32) / step;
                if p.min_element() >= 0.0 && p.max_element() < size as f32 {
                    let pixel = &mut pixels[p.y as usize * size + p.x as usize];
                    *pixel = pixel.lerp(road, 0.4);
                }
            }
        }
    }
    pixels.into_iter().flat_map(|c| Color::linear_rgb(c.x, c.y, c.z).to_srgba().to_u8_array()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_reads_as_water_and_land_as_land() {
        let field = crate::terrain::HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 1))));
        let fields = field.fields();
        let pixels = chart(fields, 192);
        assert_eq!(pixels.len(), 192 * 192 * 4);
        let (mut right, mut all) = (0, 0);
        for z in 0..192usize {
            for x in 0..192usize {
                let i = ((z * 2 + 1 + APRON) * 2) * LATTICE + (x * 2 + 1 + APRON) * 2;
                let [r, _, b, _] = pixels[(z * 192 + x) * 4..][..4] else { unreachable!() };
                right += usize::from((b > r) == (fields.shore[i] < 0.0));
                all += 1;
            }
        }
        assert!(right * 100 > all * 88, "{right} of {all} pixels tell land from water");
    }
}
