use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use half::f16;
use saladin_protocol::WorldConfig;

use super::palette::Palette;
use super::sim_source::{self, LATTICE, TILES, WorldFields};

/// Texels per tile edge of the water map; the shoreline is sharper than the
/// half-tile lattice it is traced from.
pub const WATER_MAP: usize = TILES * 4 + 1;
/// Distances beyond this many tiles are clamped.
pub const SHORE_REACH: f32 = 32.0;

/// The textures live under fixed handles at a fixed size. A bake overwrites
/// their contents in place, so a material binds them once and never rebuilds.
///
/// Rg32Float: ground height, water surface height. Dry land carries the level
/// of the nearest water.
pub const HEIGHT_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a11");
/// Rgba8Unorm: lush, dry, soil, sand.
pub const COVER_A: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a12");
/// Rgba8Unorm: gravel, mud, salt, snow.
pub const COVER_B: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a13");
/// Rgba8Unorm: moisture, fertility, slope / `SLOPE_SCALE`, ore.
pub const SITE_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a14");
/// Rgba16Float: signed shore distance in tiles (negative in water), depth,
/// current x, current z.
pub const WATER_FIELD: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a15");
/// Rg8Unorm, one texel per tile: visible now, ever explored. White until
/// something writes it.
pub const VISION_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a16");

pub const SLOPE_SCALE: f32 = 2.0;

/// Coarse height bounds for fitting shadows and culling.
#[derive(Clone, Debug)]
pub struct Relief {
    cells: Vec<(f32, f32)>,
}

const RELIEF_CELL: usize = 16;
const RELIEF_CELLS: usize = TILES / RELIEF_CELL;

impl Relief {
    pub fn flat(low: f32, high: f32) -> Self {
        Self { cells: vec![(low, high); RELIEF_CELLS * RELIEF_CELLS] }
    }

    fn measure(fields: &WorldFields) -> Self {
        let mut cells = Vec::with_capacity(RELIEF_CELLS * RELIEF_CELLS);
        for cz in 0..RELIEF_CELLS {
            for cx in 0..RELIEF_CELLS {
                let mut bounds = (f32::MAX, f32::MIN);
                for z in cz * RELIEF_CELL * 2..=(cz + 1) * RELIEF_CELL * 2 {
                    for x in cx * RELIEF_CELL * 2..=(cx + 1) * RELIEF_CELL * 2 {
                        let i = z * LATTICE + x;
                        let top = if fields.shore[i] < 0.0 { fields.water[i] } else { fields.ground[i] };
                        bounds = (bounds.0.min(top), bounds.1.max(top));
                    }
                }
                cells.push(bounds);
            }
        }
        Self { cells }
    }

    /// Lowest and highest drawn surface inside a ground rectangle. Outside the
    /// map the nearest edge cells answer.
    pub fn bounds(&self, min: Vec2, max: Vec2) -> (f32, f32) {
        let cell = |v: f32| ((v / RELIEF_CELL as f32).floor().max(0.0) as usize).min(RELIEF_CELLS - 1);
        let mut out = (f32::MAX, f32::MIN);
        for z in cell(min.y)..=cell(max.y) {
            for x in cell(min.x)..=cell(max.x) {
                let (low, high) = self.cells[z * RELIEF_CELLS + x];
                out = (out.0.min(low), out.1.max(high));
            }
        }
        out
    }
}

pub struct BakedWorld {
    height: Vec<u8>,
    cover_a: Vec<u8>,
    cover_b: Vec<u8>,
    site: Vec<u8>,
    water: Vec<u8>,
    pub relief: Relief,
    pub snow_line: f32,
    pub palette: Palette,
    pub wind: Vec2,
    pub identity: u64,
}

/// Facts about the current world that the render systems read on the CPU.
#[derive(Clone, Debug)]
pub struct WorldFacts {
    pub seed: u64,
    pub relief: Relief,
    pub snow_line: f32,
    pub palette: Palette,
    pub wind: Vec2,
    pub identity: u64,
}

#[derive(Resource, Default)]
pub struct WorldMaps {
    current: Option<WorldFacts>,
    baking: Option<(u64, Task<BakedWorld>)>,
}

impl WorldMaps {
    pub fn facts(&self) -> Option<&WorldFacts> {
        self.current.as_ref()
    }

    pub fn ready(&self, seed: u64) -> bool {
        self.current.as_ref().is_some_and(|facts| facts.seed == seed)
    }
}

pub struct WorldMapsPlugin;

impl Plugin for WorldMapsPlugin {
    fn build(&self, app: &mut App) {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        for (handle, size, format, texel) in [
            (&HEIGHT_MAP, LATTICE, TextureFormat::Rg32Float, vec![0u8; 8]),
            (&COVER_A, LATTICE, TextureFormat::Rgba8Unorm, vec![0, 255, 0, 0]),
            (&COVER_B, LATTICE, TextureFormat::Rgba8Unorm, vec![0; 4]),
            (&SITE_MAP, LATTICE, TextureFormat::Rgba8Unorm, vec![128, 128, 0, 0]),
            (&WATER_FIELD, WATER_MAP, TextureFormat::Rgba16Float, dry_texel()),
            (&VISION_MAP, TILES, TextureFormat::Rg8Unorm, vec![255; 2]),
        ] {
            images.insert(handle, map_image(size, format, texel.repeat(size * size))).expect("a uuid handle always has a slot");
        }
        app.init_resource::<WorldMaps>()
            .add_systems(Update, bake.run_if(in_state(crate::GameState::Playing)));
    }
}

fn dry_texel() -> Vec<u8> {
    [SHORE_REACH, 0.0, 0.0, 0.0].into_iter().flat_map(|v| f16::from_f32(v).to_le_bytes()).collect()
}

pub fn map_image(size: usize, format: TextureFormat, data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    // Without COPY_DST a new upload would allocate a new texture and leave
    // every bind group pointing at the old one.
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

/// Replaces the vision map: two bytes a tile, visible now then ever explored,
/// rows running along x.
pub fn write_vision(images: &mut Assets<Image>, texels: Vec<u8>) {
    assert_eq!(texels.len(), TILES * TILES * 2);
    images
        .insert(&VISION_MAP, map_image(TILES, TextureFormat::Rg8Unorm, texels))
        .expect("a uuid handle always has a slot");
}

fn bake(config: Res<WorldConfig>, mut maps: ResMut<WorldMaps>, mut images: ResMut<Assets<Image>>) {
    if let Some((seed, task)) = &mut maps.baking {
        let seed = *seed;
        let Some(baked) = block_on(poll_once(task)) else { return };
        maps.baking = None;
        for (handle, size, format, data) in [
            (&HEIGHT_MAP, LATTICE, TextureFormat::Rg32Float, baked.height),
            (&COVER_A, LATTICE, TextureFormat::Rgba8Unorm, baked.cover_a),
            (&COVER_B, LATTICE, TextureFormat::Rgba8Unorm, baked.cover_b),
            (&SITE_MAP, LATTICE, TextureFormat::Rgba8Unorm, baked.site),
            (&WATER_FIELD, WATER_MAP, TextureFormat::Rgba16Float, baked.water),
        ] {
            images.insert(handle, map_image(size, format, data)).expect("a uuid handle always has a slot");
        }
        maps.current = Some(WorldFacts {
            seed,
            relief: baked.relief,
            snow_line: baked.snow_line,
            palette: baked.palette,
            wind: baked.wind,
            identity: baked.identity,
        });
    }
    let seed = config.seed;
    if !maps.ready(seed) && maps.baking.is_none() {
        let task = AsyncComputeTaskPool::get().spawn(async move { bake_world(&sim_source::read_world(seed)) });
        maps.baking = Some((seed, task));
    }
}

pub fn bake_world(fields: &WorldFields) -> BakedWorld {
    let shoreline = Shoreline::trace(&fields.shore);
    let (cover_a, cover_b) = cover_bytes(fields);
    BakedWorld {
        height: height_bytes(fields, &shoreline),
        cover_a,
        cover_b,
        site: site_bytes(fields),
        water: water_bytes(fields, &shoreline),
        relief: Relief::measure(fields),
        snow_line: snow_line(fields),
        palette: Palette::for_climate(fields.climate).unwrap_or_default(),
        wind: fields.wind,
        identity: fields.identity,
    }
}

/// Bilinear read of a lattice field at `scale` samples per lattice step.
fn lattice(values: &[f32], x: f32, z: f32) -> f32 {
    let last = (LATTICE - 1) as f32;
    let (x, z) = (x.clamp(0.0, last), z.clamp(0.0, last));
    let (x0, z0) = (x as usize, z as usize);
    let (x1, z1) = ((x0 + 1).min(LATTICE - 1), (z0 + 1).min(LATTICE - 1));
    let (tx, tz) = (x - x0 as f32, z - z0 as f32);
    let row = |z: usize| values[z * LATTICE + x0] * (1.0 - tx) + values[z * LATTICE + x1] * tx;
    row(z0) * (1.0 - tz) + row(z1) * tz
}

/// Offset from every water-map texel to the closest point of the shoreline,
/// in texels, plus the sign of the side it lies on.
struct Shoreline {
    offset: Vec<Vec2>,
    wet: Vec<bool>,
}

const FAR: Vec2 = Vec2::splat(1e6);

impl Shoreline {
    fn trace(shore: &[f32]) -> Self {
        let n = WATER_MAP;
        let step = (LATTICE - 1) as f32 / (n - 1) as f32;
        let signed: Vec<f32> = (0..n * n)
            .map(|i| lattice(shore, (i % n) as f32 * step, (i / n) as f32 * step))
            .collect();
        let mut offset = vec![FAR; n * n];
        let mut seed = |i: usize, v: Vec2| {
            if v.length_squared() < offset[i].length_squared() {
                offset[i] = v;
            }
        };
        for z in 0..n {
            for x in 0..n {
                let i = z * n + x;
                for (j, axis) in [(i + 1, Vec2::X), (i + n, Vec2::Y)] {
                    if (axis.x > 0.0 && x + 1 == n) || (axis.y > 0.0 && z + 1 == n) {
                        continue;
                    }
                    let (a, b) = (signed[i], signed[j]);
                    if (a < 0.0) != (b < 0.0) {
                        let t = a / (a - b);
                        seed(i, axis * t);
                        seed(j, axis * (t - 1.0));
                    }
                }
            }
        }
        sweep(&mut offset, n);
        Self { offset, wet: signed.iter().map(|v| *v < 0.0).collect() }
    }

    /// Tiles, negative in water.
    fn distance(&self, i: usize) -> f32 {
        let tiles = self.offset[i].length() * TILES as f32 / (WATER_MAP - 1) as f32;
        tiles.min(SHORE_REACH) * if self.wet[i] { -1.0 } else { 1.0 }
    }
}

/// Eight-neighbour vector distance sweep: each texel adopts the closest point
/// a neighbour already knows.
fn sweep(offset: &mut [Vec2], n: usize) {
    let relax = |offset: &mut [Vec2], x: usize, z: usize, dx: isize, dz: isize| {
        let (nx, nz) = (x.wrapping_add_signed(dx), z.wrapping_add_signed(dz));
        if nx >= n || nz >= n {
            return;
        }
        let candidate = offset[nz * n + nx] + Vec2::new(dx as f32, dz as f32);
        let here = &mut offset[z * n + x];
        if candidate.length_squared() < here.length_squared() {
            *here = candidate;
        }
    };
    for z in 0..n {
        for x in 0..n {
            for (dx, dz) in [(-1, 0), (-1, -1), (0, -1), (1, -1)] {
                relax(offset, x, z, dx, dz);
            }
        }
        for x in (0..n).rev() {
            relax(offset, x, z, 1, 0);
        }
    }
    for z in (0..n).rev() {
        for x in (0..n).rev() {
            for (dx, dz) in [(1, 0), (1, 1), (0, 1), (-1, 1)] {
                relax(offset, x, z, dx, dz);
            }
        }
        for x in 0..n {
            relax(offset, x, z, -1, 0);
        }
    }
}

/// Level of the closest wet lattice sample to a point on the shoreline.
fn level_near(fields: &WorldFields, at: Vec2) -> Option<f32> {
    let base = at.floor().max(Vec2::ZERO).as_uvec2().min(UVec2::splat(LATTICE as u32 - 1));
    let mut best = None::<(f32, f32)>;
    for dz in 0..=1 {
        for dx in 0..=1 {
            let (x, z) = ((base.x as usize + dx).min(LATTICE - 1), (base.y as usize + dz).min(LATTICE - 1));
            let i = z * LATTICE + x;
            let distance = at.distance_squared(Vec2::new(x as f32, z as f32));
            if fields.shore[i] < 0.0 && best.is_none_or(|(d, _)| distance < d) {
                best = Some((distance, fields.water[i]));
            }
        }
    }
    best.map(|(_, level)| level)
}

fn height_bytes(fields: &WorldFields, shoreline: &Shoreline) -> Vec<u8> {
    let ratio = (WATER_MAP - 1) / (LATTICE - 1);
    let mut out = Vec::with_capacity(LATTICE * LATTICE * 8);
    for z in 0..LATTICE {
        for x in 0..LATTICE {
            let i = z * LATTICE + x;
            let level = if fields.shore[i] < 0.0 {
                fields.water[i]
            } else {
                let offset = shoreline.offset[z * ratio * WATER_MAP + x * ratio] / ratio as f32;
                let at = Vec2::new(x as f32, z as f32) + offset;
                if offset.length_squared() < 1e9 { level_near(fields, at) } else { None }.unwrap_or(fields.ground[i])
            };
            out.extend_from_slice(&fields.ground[i].to_le_bytes());
            out.extend_from_slice(&level.to_le_bytes());
        }
    }
    out
}

fn water_bytes(fields: &WorldFields, shoreline: &Shoreline) -> Vec<u8> {
    let depth: Vec<f32> = (0..LATTICE * LATTICE)
        .map(|i| if fields.shore[i] < 0.0 { (fields.water[i] - fields.ground[i]).max(0.0) } else { 0.0 })
        .collect();
    let flow_x: Vec<f32> = fields.flow.iter().map(|v| v.x).collect();
    let flow_z: Vec<f32> = fields.flow.iter().map(|v| v.y).collect();
    let step = (LATTICE - 1) as f32 / (WATER_MAP - 1) as f32;
    let mut out = Vec::with_capacity(WATER_MAP * WATER_MAP * 8);
    for z in 0..WATER_MAP {
        for x in 0..WATER_MAP {
            let (lx, lz) = (x as f32 * step, z as f32 * step);
            for value in [
                shoreline.distance(z * WATER_MAP + x),
                lattice(&depth, lx, lz),
                lattice(&flow_x, lx, lz),
                lattice(&flow_z, lx, lz),
            ] {
                out.extend_from_slice(&f16::from_f32(value).to_le_bytes());
            }
        }
    }
    out
}

/// Three box passes approximate a Gaussian whose edges no longer show tiles.
fn blur(values: &mut Vec<f32>, n: usize, radius: usize) {
    let mut scratch = vec![0.0; n * n];
    let width = (2 * radius + 1) as f32;
    for _ in 0..3 {
        for (stride, line) in [(1, n), (n, 1)] {
            for start in 0..n {
                let at = |i: isize| start * line + i.clamp(0, n as isize - 1) as usize * stride;
                let mut sum: f32 = (-(radius as isize)..=radius as isize).map(|i| values[at(i)]).sum();
                for i in 0..n as isize {
                    scratch[at(i)] = sum / width;
                    sum += values[at(i + radius as isize + 1)] - values[at(i - radius as isize)];
                }
            }
            std::mem::swap(values, &mut scratch);
        }
    }
}

/// Bilinear read of a tile field, whose samples sit at tile centres.
fn tile(values: &[f32], x: f32, z: f32) -> f32 {
    let last = (TILES - 1) as f32;
    let (x, z) = ((x - 0.5).clamp(0.0, last), (z - 0.5).clamp(0.0, last));
    let (x0, z0) = (x as usize, z as usize);
    let (x1, z1) = ((x0 + 1).min(TILES - 1), (z0 + 1).min(TILES - 1));
    let (tx, tz) = (x - x0 as f32, z - z0 as f32);
    let row = |z: usize| values[z * TILES + x0] * (1.0 - tx) + values[z * TILES + x1] * tx;
    row(z0) * (1.0 - tz) + row(z1) * tz
}

fn unorm(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn cover_bytes(fields: &WorldFields) -> (Vec<u8>, Vec<u8>) {
    let layers: [Vec<f32>; 8] = std::array::from_fn(|k| {
        let mut layer: Vec<f32> = fields.cover.iter().map(|cover| cover.to_array()[k]).collect();
        blur(&mut layer, TILES, 1);
        layer
    });
    let mut a = Vec::with_capacity(LATTICE * LATTICE * 4);
    let mut b = Vec::with_capacity(LATTICE * LATTICE * 4);
    for z in 0..LATTICE {
        for x in 0..LATTICE {
            let weights = layers.each_ref().map(|layer| tile(layer, x as f32 * 0.5, z as f32 * 0.5));
            a.extend(weights[..4].iter().map(|w| unorm(*w)));
            b.extend(weights[4..].iter().map(|w| unorm(*w)));
        }
    }
    (a, b)
}

fn site_bytes(fields: &WorldFields) -> Vec<u8> {
    let layers = [
        fields.site.iter().map(|s| s.moisture).collect::<Vec<_>>(),
        fields.site.iter().map(|s| s.fertility).collect(),
        fields.site.iter().map(|s| s.slope / SLOPE_SCALE).collect(),
        fields.site.iter().map(|s| s.ore).collect(),
    ];
    let mut out = Vec::with_capacity(LATTICE * LATTICE * 4);
    for z in 0..LATTICE {
        for x in 0..LATTICE {
            out.extend(layers.iter().map(|layer| unorm(tile(layer, x as f32 * 0.5, z as f32 * 0.5))));
        }
    }
    out
}

/// Height above which most ground is snow; far above the world where none is.
fn snow_line(fields: &WorldFields) -> f32 {
    let mut heights: Vec<f32> = (0..TILES * TILES)
        .filter(|&i| fields.cover[i].snow > 0.5)
        .map(|i| fields.ground[(i / TILES * 2 + 1) * LATTICE + i % TILES * 2 + 1])
        .collect();
    if heights.len() < 16 {
        return 1e4;
    }
    heights.sort_by(f32::total_cmp);
    heights[heights.len() / 10]
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::sim_source::{Cover, Site};

    /// A straight coast at x = 100: water to the west, land rising eastward.
    fn coast() -> WorldFields {
        let count = LATTICE * LATTICE;
        let x = |i: usize| (i % LATTICE) as f32 * 0.5;
        WorldFields {
            ground: (0..count).map(|i| (x(i) - 100.0) * 0.1).collect(),
            water: vec![0.0; count],
            shore: (0..count).map(|i| x(i) - 100.2).collect(),
            flow: vec![Vec2::new(0.5, -0.25); count],
            cover: (0..TILES * TILES)
                .map(|i| {
                    if i % TILES < 100 { Cover { sand: 1.0, ..default() } } else { Cover { snow: 1.0, ..default() } }
                })
                .collect(),
            site: vec![Site { moisture: 0.5, fertility: 1.0, slope: 1.0, ore: 0.0 }; TILES * TILES],
            climate: "aegean",
            wind: Vec2::X,
            identity: 7,
        }
    }

    fn half_at(bytes: &[u8], x: usize, z: usize, channel: usize) -> f32 {
        let i = ((z * WATER_MAP + x) * 4 + channel) * 2;
        f16::from_le_bytes([bytes[i], bytes[i + 1]]).to_f32()
    }

    #[test]
    fn shore_distance_is_metric_signed_and_finer_than_the_lattice() {
        let water = bake_world(&coast()).water;
        for tile in [70.0, 95.0, 99.75, 100.0, 100.5, 104.0, 130.0f32] {
            let measured = half_at(&water, (tile * 4.0) as usize, 600, 0);
            assert!((measured - (tile - 100.2)).abs() < 0.03, "tile {tile}: {measured}");
        }
        assert_eq!(half_at(&water, 0, 600, 0), -SHORE_REACH);
        assert_eq!(half_at(&water, WATER_MAP - 1, 600, 0), SHORE_REACH);
        assert!((half_at(&water, 200, 600, 1) - 5.0).abs() < 0.02, "depth is water above ground");
        assert_eq!(half_at(&water, 200, 600, 2), 0.5);
        assert_eq!(half_at(&water, 200, 600, 3), -0.25);
    }

    #[test]
    fn a_diagonal_shore_measures_true_distance() {
        let shore: Vec<f32> = (0..LATTICE * LATTICE)
            .map(|i| ((i % LATTICE) as f32 + (i / LATTICE) as f32) * 0.5 - 300.0)
            .collect();
        let line = Shoreline::trace(&shore);
        for (x, z) in [(100.0, 180.0), (140.0, 150.0), (160.0, 150.0), (170.0, 150.0f32)] {
            let i = (z * 4.0) as usize * WATER_MAP + (x * 4.0) as usize;
            let truth = (x + z - 300.0) / std::f32::consts::SQRT_2;
            assert!((line.distance(i) - truth).abs() < 0.2, "{x},{z}: {} vs {truth}", line.distance(i));
        }
    }

    #[test]
    fn dry_land_carries_the_level_of_its_nearest_water() {
        let mut fields = coast();
        fields.water.fill(3.0);
        for (i, level) in fields.water.iter_mut().enumerate() {
            if fields.shore[i] >= 0.0 {
                *level = -99.0;
            }
        }
        let height = bake_world(&fields).height;
        let i = (300 * LATTICE + 260) * 8;
        assert_eq!(f32::from_le_bytes(height[i + 4..i + 8].try_into().unwrap()), 3.0);
        assert!((f32::from_le_bytes(height[i..i + 4].try_into().unwrap()) - 3.0).abs() < 1e-4);
    }

    #[test]
    fn cover_blends_across_a_border_without_losing_weight() {
        let baked = bake_world(&coast());
        let row = 300 * LATTICE;
        let mut partial = 0;
        for x in 0..LATTICE {
            let i = (row + x) * 4;
            let sum: u32 = baked.cover_a[i..i + 4].iter().chain(&baked.cover_b[i..i + 4]).map(|v| u32::from(*v)).sum();
            assert!((253..=257).contains(&sum), "weights at {x} sum to {sum}");
            partial += usize::from((20..235).contains(&baked.cover_a[i + 3]));
        }
        assert!((3..=14).contains(&partial), "the border spans {partial} half tiles");
        assert_eq!(baked.cover_b[(row + 700) * 4 + 3], 255);
    }

    #[test]
    fn relief_bounds_hold_every_surface_height_they_cover() {
        let fields = coast();
        let relief = Relief::measure(&fields);
        let (low, high) = relief.bounds(Vec2::new(150.0, 10.0), Vec2::new(200.0, 60.0));
        assert!(low <= 5.0 && high >= 10.0);
        assert!(low > 3.0 && high < 11.5, "the bounds stay local: {low}..{high}");
        assert_eq!(relief.bounds(Vec2::splat(-500.0), Vec2::splat(-400.0)), relief.bounds(Vec2::ZERO, Vec2::ZERO));
    }

    #[test]
    fn a_real_world_bakes_to_the_sizes_the_shaders_expect() {
        for seed in [saladin_sim::compose_seed(11, 1), 1] {
            let fields = sim_source::read_world(seed);
            let baked = bake_world(&fields);
            assert_eq!(baked.height.len(), LATTICE * LATTICE * 8);
            assert_eq!(baked.cover_a.len(), LATTICE * LATTICE * 4);
            assert_eq!(baked.water.len(), WATER_MAP * WATER_MAP * 8);
            let wet = fields.shore.iter().filter(|v| **v < 0.0).count();
            assert!(wet > LATTICE && wet < LATTICE * LATTICE / 10 * 9, "seed {seed}: {wet} wet samples");
            let stray = (0..WATER_MAP * WATER_MAP)
                .filter(|&i| {
                    let (x, z) = (i % WATER_MAP, i / WATER_MAP);
                    let v = half_at(&baked.water, x, z, 0);
                    !(v.is_finite() && v.abs() <= SHORE_REACH)
                })
                .count();
            assert_eq!(stray, 0);
        }
    }
}
