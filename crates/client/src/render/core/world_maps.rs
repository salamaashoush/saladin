use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use half::f16;
use std::sync::Arc;

use super::ground_kind::{GroundKind, SWARD_TALL, Sward};
use super::crags;
use super::noise::draw;
use super::palette::{self, Palette};
use super::streams::{self, Near};
use super::sim_source::{APRON, LATTICE, PLAY, Road, TILES, WorldFields, lattice_at};
use crate::terrain::HeightField;

/// Texels per tile edge of the water map; the shoreline is sharper than the
/// half-tile lattice it is traced from.
pub const WATER_MAP: usize = TILES * 4 + 1;
/// Distances beyond this many tiles are clamped.
pub const SHORE_REACH: f32 = 32.0;

/// The textures live under fixed handles at a fixed size. A bake overwrites
/// their contents in place, so a material binds them once and never rebuilds.
/// All but the vision map cover the playable square and its apron.
///
/// Rg32Float: ground height, water surface height. Dry land carries the level
/// of the nearest water.
pub const HEIGHT_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a11");
/// Rgba8Unorm: lush, dry, soil, sand.
pub const COVER_A: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a12");
/// Rgba8Unorm: gravel, mud, salt, snow.
pub const COVER_B: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a13");
/// Rgba8Unorm: woodland, fertility, brim (1) or foot (0) of a cliff, direction
/// of the furrows in turns of half a circle. The last wraps round, so read it
/// unfiltered.
pub const SITE_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a14");
/// Rgba16Float: signed shore distance in tiles (negative in water), depth,
/// current x, current z.
pub const WATER_FIELD: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a15");
/// Rgba16Float: ground normal x and z, openness to the sky (1 on a ridge,
/// falling in a gully), 1 where the cell above and right of the sample splits
/// from its low corner to its high corner.
pub const RELIEF_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a24");
/// Rgba8UnormSrgb: the colour the country has from far above; share of its
/// soil drawn in furrows. Its coarser levels hold the tone of whole regions.
pub const TONE_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a18");
/// Rgba8Unorm: leaf litter, signed distance into a road (0.5 on its edge, one
/// tile per `ROAD_SCALE`), fresh rather than salt water up to `FRESH` and a ford
/// above it, bare rock.
pub const LAND_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a19");
/// Rgba8Unorm: how thick and how tall (of `SWARD_TALL`) the grass stands, how
/// far it is grain, share of flowers.
pub const SWARD_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a25");
/// Rg8Unorm, one texel per playable tile: visible now, ever explored. White
/// until something writes it.
pub const VISION_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a16");

pub const ROAD_SCALE: f32 = 0.125;
const FRESH: f32 = 0.75;

/// Coarse height bounds of the playable square, for fitting shadows and culling.
#[derive(Clone, Debug)]
pub struct Relief {
    cells: Vec<(f32, f32)>,
}

const RELIEF_CELL: usize = 16;
const RELIEF_CELLS: usize = PLAY / RELIEF_CELL;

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
                        let i = (z + APRON * 2) * LATTICE + x + APRON * 2;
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
    relief_map: Vec<u8>,
    tone: Vec<u8>,
    land: Vec<u8>,
    sward: Vec<u8>,
    water: Vec<u8>,
    pub relief: Relief,
    pub snow_line: f32,
    pub palette: Palette,
    pub wind: Vec2,
    pub identity: u64,
    climate: &'static str,
}

/// Facts about the current world that the render systems read on the CPU.
#[derive(Clone, Debug)]
pub struct WorldFacts {
    pub digest: u64,
    pub relief: Relief,
    pub snow_line: f32,
    pub palette: Palette,
    pub wind: Vec2,
    pub identity: u64,
    pub climate: &'static str,
}

#[derive(Resource, Default)]
pub struct WorldMaps {
    current: Option<WorldFacts>,
    baking: Option<(u64, Task<BakedWorld>)>,
    /// The bytes of `HEIGHT_MAP`, kept because the ground may be dug.
    height: Vec<u8>,
}

impl WorldMaps {
    pub fn facts(&self) -> Option<&WorldFacts> {
        self.current.as_ref()
    }

    /// Writes the ground as it is now into `HEIGHT_MAP`.
    pub fn show_ground(&mut self, ground: &[f32], images: &mut Assets<Image>) {
        if self.current.is_none() {
            return;
        }
        for (texel, height) in self.height.as_chunks_mut::<8>().0.iter_mut().zip(ground) {
            texel[..4].copy_from_slice(&height.to_le_bytes());
        }
        images
            .insert(&HEIGHT_MAP, map_image(LATTICE, TextureFormat::Rg32Float, self.height.clone()))
            .expect("a uuid handle always has a slot");
    }

    pub fn ready(&self, digest: u64) -> bool {
        self.current.as_ref().is_some_and(|facts| facts.digest == digest)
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
            (&SITE_MAP, LATTICE, TextureFormat::Rgba8Unorm, vec![0, 128, 128, 0]),
            (&WATER_FIELD, WATER_MAP, TextureFormat::Rgba16Float, half_texel([SHORE_REACH, 0.0, 0.0, 0.0])),
            (&RELIEF_MAP, LATTICE, TextureFormat::Rgba16Float, half_texel([0.0, 0.0, 1.0, 1.0])),
            (&LAND_MAP, LATTICE, TextureFormat::Rgba8Unorm, vec![0; 4]),
            (&SWARD_MAP, LATTICE, TextureFormat::Rgba8Unorm, vec![0; 4]),
            (&VISION_MAP, PLAY, TextureFormat::Rg8Unorm, vec![255; 2]),
        ] {
            images.insert(handle, map_image(size, format, texel.repeat(size * size))).expect("a uuid handle always has a slot");
        }
        let tone = even(LATTICE, TONE_LEVELS, &[0xB8, 0xAE, 0x6C, 0]);
        images
            .insert(&TONE_MAP, layered_image(LATTICE, TONE_LEVELS, TextureFormat::Rgba8UnormSrgb, tone))
            .expect("a uuid handle always has a slot");
        app.init_resource::<WorldMaps>()
            .add_systems(Update, bake.run_if(super::land_is_drawn));
    }
}

fn half_texel(texel: [f32; 4]) -> Vec<u8> {
    texel.into_iter().flat_map(|v| f16::from_f32(v).to_le_bytes()).collect()
}

/// One texel repeated through `levels` halvings of a square.
fn even(size: usize, levels: u32, texel: &[u8]) -> Vec<u8> {
    let texels: usize = (0..levels).map(|level| (size >> level).pow(2)).sum();
    texel.repeat(texels)
}

pub fn map_image(size: usize, format: TextureFormat, data: Vec<u8>) -> Image {
    layered_image(size, 1, format, data)
}

fn layered_image(size: usize, levels: u32, format: TextureFormat, data: Vec<u8>) -> Image {
    let mut image = Image::new_uninit(
        Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    // Without COPY_DST a new upload would allocate a new texture and leave
    // every bind group pointing at the old one.
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

/// Replaces the vision map: two bytes a tile, visible now then ever explored,
/// rows running along x.
pub fn write_vision(images: &mut Assets<Image>, texels: Vec<u8>) {
    assert_eq!(texels.len(), PLAY * PLAY * 2);
    images
        .insert(&VISION_MAP, map_image(PLAY, TextureFormat::Rg8Unorm, texels))
        .expect("a uuid handle always has a slot");
}

fn bake(field: Option<Res<HeightField>>, mut maps: ResMut<WorldMaps>, mut images: ResMut<Assets<Image>>) {
    if let Some((digest, task)) = &mut maps.baking {
        let digest = *digest;
        let Some(baked) = block_on(poll_once(task)) else { return };
        maps.baking = None;
        maps.height.clone_from(&baked.height);
        for (handle, size, format, data) in [
            (&HEIGHT_MAP, LATTICE, TextureFormat::Rg32Float, baked.height),
            (&COVER_A, LATTICE, TextureFormat::Rgba8Unorm, baked.cover_a),
            (&COVER_B, LATTICE, TextureFormat::Rgba8Unorm, baked.cover_b),
            (&SITE_MAP, LATTICE, TextureFormat::Rgba8Unorm, baked.site),
            (&RELIEF_MAP, LATTICE, TextureFormat::Rgba16Float, baked.relief_map),
            (&LAND_MAP, LATTICE, TextureFormat::Rgba8Unorm, baked.land),
            (&SWARD_MAP, LATTICE, TextureFormat::Rgba8Unorm, baked.sward),
            (&WATER_FIELD, WATER_MAP, TextureFormat::Rgba16Float, baked.water),
        ] {
            images.insert(handle, map_image(size, format, data)).expect("a uuid handle always has a slot");
        }
        images
            .insert(&TONE_MAP, layered_image(LATTICE, TONE_LEVELS, TextureFormat::Rgba8UnormSrgb, baked.tone))
            .expect("a uuid handle always has a slot");
        maps.current = Some(WorldFacts {
            digest,
            relief: baked.relief,
            snow_line: baked.snow_line,
            palette: baked.palette,
            wind: baked.wind,
            identity: baked.identity,
            climate: baked.climate,
        });
    }
    let Some(fields) = field.map(|field| Arc::clone(field.fields())) else { return };
    let digest = fields.digest;
    if !maps.ready(digest) && maps.baking.is_none() {
        let task = AsyncComputeTaskPool::get().spawn(async move { bake_world(&fields) });
        maps.baking = Some((digest, task));
    }
}

pub fn bake_world(fields: &WorldFields) -> BakedWorld {
    fn drawn<T>(map: std::thread::ScopedJoinHandle<T>) -> T {
        map.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }
    let ((cover_a, cover_b), site, relief_map, tone, land, sward, (height, water)) = std::thread::scope(|crew| {
        let cover = crew.spawn(|| cover_bytes(fields));
        let site = crew.spawn(|| site_bytes(fields));
        let relief_map = crew.spawn(|| relief_bytes(fields));
        let tone = crew.spawn(|| tone_bytes(fields));
        let land = crew.spawn(|| land_bytes(fields));
        let sward = crew.spawn(|| sward_bytes(fields));
        let near = streams::chart(&fields.streams, WATER_MAP, 1.0);
        let shoreline = Shoreline::trace(&fields.banks, &near);
        let wet = (height_bytes(fields, &shoreline), water_bytes(fields, &shoreline));
        (drawn(cover), drawn(site), drawn(relief_map), drawn(tone), drawn(land), drawn(sward), wet)
    });
    BakedWorld {
        height,
        cover_a,
        cover_b,
        site,
        relief_map,
        tone,
        land,
        sward,
        water,
        relief: Relief::measure(fields),
        snow_line: fields.snow_line.unwrap_or(1e4),
        palette: Palette::for_climate(fields.climate).unwrap_or_default(),
        wind: fields.wind,
        identity: fields.identity,
        climate: fields.climate,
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
    fn trace(banks: &[f32], streams: &[Near]) -> Self {
        let n = WATER_MAP;
        let step = (LATTICE - 1) as f32 / (n - 1) as f32;
        let signed: Vec<f32> = (0..n * n)
            .map(|i| lattice(banks, (i % n) as f32 * step, (i / n) as f32 * step).min(streams[i].outside))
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

/// Every lattice sample of a set of tile fields.
fn over_lattice<const N: usize>(layers: &[Vec<f32>; N], mut texel: impl FnMut([f32; N])) {
    for z in 0..LATTICE {
        for x in 0..LATTICE {
            texel(layers.each_ref().map(|layer| tile(layer, x as f32 * 0.5, z as f32 * 0.5)));
        }
    }
}

/// Softens tile corners without spreading a label past its neighbours.
fn soften(values: &mut Vec<f32>) {
    let n = TILES;
    let mut scratch = vec![0.0; n * n];
    for stride in [1, n] {
        for (i, out) in scratch.iter_mut().enumerate() {
            let along = i / stride % n;
            let before = if along == 0 { i } else { i - stride };
            let after = if along + 1 == n { i } else { i + stride };
            *out = values[i] * 0.5 + (values[before] + values[after]) * 0.25;
        }
        std::mem::swap(values, &mut scratch);
    }
}

/// How far wild country runs into its neighbours, in tiles. Fields and beaches
/// keep the edge somebody or something cut.
const MELT: usize = 2;

/// A tile field per value of a kind, wild kinds melted together.
fn melted<const N: usize>(fields: &WorldFields, value: impl Fn(GroundKind) -> [f32; N]) -> [Vec<f32>; N] {
    use GroundKind::*;
    let crisp = |kind: GroundKind| crags::farmed(kind) || matches!(kind, Seabed | Riverbed | Ford | Stream | Beach | Cliff);
    let mut wild: Vec<f32> = fields.kind.iter().map(|kind| f32::from(!crisp(*kind))).collect();
    let held = wild.clone();
    blur(&mut wild, TILES, MELT);
    let values = GroundKind::ALL.map(value);
    std::array::from_fn(|k| {
        let sharp: Vec<f32> = fields.kind.iter().map(|kind| values[*kind as usize][k]).collect();
        // Only wild tiles spill, or a wheat field would stain the grass.
        let mut soft: Vec<f32> = sharp.iter().zip(&held).map(|(v, held)| v * held).collect();
        blur(&mut soft, TILES, MELT);
        (0..TILES * TILES).map(|i| if held[i] > 0.0 { soft[i] / wild[i].max(1e-4) } else { sharp[i] }).collect()
    })
}

/// Share of each lattice sample that is the strip of turf left unploughed
/// between one plot and the next.
fn balks(fields: &WorldFields) -> impl Iterator<Item = f32> {
    (0..LATTICE * LATTICE).map(|i| {
        let (x, z) = (i % LATTICE, i / LATTICE);
        let hold = |v: usize| v.min(TILES - 1);
        // The four tiles, some of them the same, that touch the sample.
        let around = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dz)| {
            fields.plot[hold((z.saturating_sub(1) + dz) / 2) * TILES + hold((x.saturating_sub(1) + dx) / 2)]
        });
        f32::from(around.iter().any(|plot| *plot != around[0]))
    })
}

/// Lattice steps over which a hill is measured against the country around it.
const MASSIF: usize = 14;

const BALK: GroundKind = GroundKind::Pasture;

fn cover_bytes(fields: &WorldFields) -> (Vec<u8>, Vec<u8>) {
    let layers = melted(fields, |kind| kind.look().cover.to_array());
    let (mut snow, mut balks) = (fields.snow.iter(), balks(fields));
    let balk = BALK.look().cover.to_array();
    let mut a = Vec::with_capacity(LATTICE * LATTICE * 4);
    let mut b = Vec::with_capacity(LATTICE * LATTICE * 4);
    over_lattice(&layers, |mut weights| {
        let snow = snow.next().copied().unwrap_or(0.0);
        let turf = balks.next().unwrap_or(0.0) * 0.8;
        weights.iter_mut().zip(balk).for_each(|(w, balk)| *w += (balk - *w) * turf);
        weights.iter_mut().for_each(|w| *w *= 1.0 - snow);
        weights[7] += snow;
        a.extend(weights[..4].iter().map(|w| unorm(*w)));
        b.extend(weights[4..].iter().map(|w| unorm(*w)));
    });
    (a, b)
}

fn sward_bytes(fields: &WorldFields) -> Vec<u8> {
    let swards = GroundKind::ALL.map(GroundKind::sward);
    let layers = [
        |s: Sward| s.thick,
        |s: Sward| s.tall / SWARD_TALL,
        |s: Sward| s.grain,
        |s: Sward| s.flowers,
    ]
    .map(|value| fields.kind.iter().map(|kind| value(swards[*kind as usize])).collect::<Vec<f32>>());
    let mut out = Vec::with_capacity(LATTICE * LATTICE * 4);
    let (mut balks, balk) = (balks(fields), GroundKind::sward(BALK));
    over_lattice(&layers, |sward| {
        let sward = if balks.next() == Some(1.0) { [balk.thick, balk.tall / SWARD_TALL, 0.0, balk.flowers] } else { sward };
        out.extend(sward.map(unorm));
    });
    out
}

/// Levels of the tone map. Each holds the colours of country twice as broad.
pub const TONE_LEVELS: u32 = 5;

fn tone_bytes(fields: &WorldFields) -> Vec<u8> {
    let [r, g, b, furrows] = melted(fields, |kind| {
        let look = kind.look();
        let tone = palette::linear(look.tone);
        [tone.x, tone.y, tone.z, look.furrows]
    });
    let mut moist: Vec<f32> = fields.site.iter().map(|site| site.moisture).collect();
    blur(&mut moist, TILES, 2);
    let turf = |kind: GroundKind| f32::from(kind.sward().thick > 0.0 && !crags::farmed(kind));
    let grown: Vec<f32> = fields.kind.iter().zip(moist).map(|(kind, moist)| (moist - 0.42) * turf(*kind)).collect();
    // No two fields were sown on the same day or on the same soil.
    let crop: Vec<f32> = fields.plot.iter().map(|plot| if *plot == 0 { 0.5 } else { draw(i32::from(*plot), 0, 0xc409) }).collect();
    let balk = palette::linear(BALK.look().tone);
    let mut balks = balks(fields);
    // Whole ranges stand light out of the plain, and the ways between them lie
    // dark, so a pass shows from far above.
    let mut around = fields.ground.clone();
    blur(&mut around, LATTICE, MASSIF);
    let mut standing = fields.ground.iter().zip(around).map(|(ground, around)| ((ground - around) * 0.09).clamp(-0.24, 0.20));
    let mut level: Vec<[f32; 4]> = Vec::with_capacity(LATTICE * LATTICE);
    over_lattice(&[r, g, b, furrows, grown, crop], |[r, g, b, furrows, grown, crop]| {
        // Grass is the greener the more it drinks, within every kind of it.
        let (sap, straw) = (grown.clamp(0.0, 0.3) * 1.3, (-grown).clamp(0.0, 0.3) * 1.1);
        let ripe = (crop - 0.5) * 0.34;
        let tone = Vec3::new(r, g, b)
            * Vec3::new(1.0 - sap * 0.8 + straw * 0.5, 1.0 - sap * 0.25 + straw * 0.12, 1.0 - sap * 0.4 - straw * 0.2)
            * Vec3::new(1.0 + ripe, 1.0 + ripe * 0.7, 1.0 + ripe * 0.2)
            * (1.0 + standing.next().unwrap_or(0.0));
        let turf = balks.next().unwrap_or(0.0) * 0.75;
        let tone = tone.lerp(balk.truncate(), turf);
        level.push([tone.x, tone.y, tone.z, furrows * (1.0 - turf)]);
    });
    let mut out = Vec::with_capacity(LATTICE * LATTICE * 16 / 3);
    let mut side = LATTICE;
    for step in 0..TONE_LEVELS {
        if step > 0 {
            let half = side / 2;
            level = (0..half * half)
                .map(|i| {
                    // A tent wider than the texel: a coarse level is read far
                    // enlarged, where a box would show its squares.
                    let (x, z) = (i % half * 2, i / half * 2);
                    let mut sum = [0.0; 4];
                    for (dz, wz) in [(-1isize, 1.0), (0, 3.0), (1, 3.0), (2, 1.0)] {
                        for (dx, wx) in [(-1isize, 1.0), (0, 3.0), (1, 3.0), (2, 1.0f32)] {
                            let hold = |v: usize, d: isize| (v as isize + d).clamp(0, side as isize - 1) as usize;
                            let from = level[hold(z, dz) * side + hold(x, dx)];
                            sum.iter_mut().zip(from).for_each(|(sum, v)| *sum += v * wx * wz / 64.0);
                        }
                    }
                    sum
                })
                .collect();
            side = half;
        }
        for [r, g, b, furrows] in &level {
            out.extend(Color::linear_rgb(*r, *g, *b).to_srgba().to_u8_array_no_alpha());
            out.push(unorm(*furrows));
        }
    }
    out
}

/// Tiles from every lattice sample to the edge of the nearest road, positive
/// on the road.
fn road_reach(roads: &[Road]) -> Vec<f32> {
    let reach = 0.5 / ROAD_SCALE;
    let mut inside = vec![-reach; LATTICE * LATTICE];
    for road in roads {
        for ends in road.points.windows(2) {
            let (a, b) = (ends[0], ends[1]);
            let pad = Vec2::splat(road.width * 0.5 + reach);
            let sample = |v: f32| ((v + APRON as f32) * 2.0).clamp(0.0, (LATTICE - 1) as f32) as usize;
            let (low, high) = (a.min(b) - pad, a.max(b) + pad);
            let along = b - a;
            for z in sample(low.y)..=sample(high.y) {
                for x in sample(low.x)..=sample(high.x) {
                    let p = Vec2::new(lattice_at(x), lattice_at(z)) - a;
                    let t = (p.dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
                    let here = &mut inside[z * LATTICE + x];
                    *here = here.max(road.width * 0.5 - p.distance(along * t));
                }
            }
        }
    }
    inside
}

fn land_bytes(fields: &WorldFields) -> Vec<u8> {
    let of = |value: fn(GroundKind) -> f32| -> Vec<f32> {
        let mut layer = fields.kind.iter().map(|kind| value(*kind)).collect();
        soften(&mut layer);
        layer
    };
    // Fresh and salt are told apart on wet tiles only; banks copy the water
    // they stand beside.
    let wet = |kind: GroundKind| matches!(kind, GroundKind::Seabed | GroundKind::Riverbed | GroundKind::Ford | GroundKind::Stream);
    let mut known: Vec<f32> = fields.kind.iter().map(|kind| f32::from(wet(*kind))).collect();
    let mut fresh: Vec<f32> =
        fields.kind.iter().map(|kind| f32::from(wet(*kind) && *kind != GroundKind::Seabed)).collect();
    blur(&mut known, TILES, 1);
    blur(&mut fresh, TILES, 1);
    let fresh: Vec<f32> = fresh.iter().zip(&known).map(|(fresh, known)| if *known > 1e-3 { fresh / known } else { 1.0 }).collect();
    let layers = [
        of(|kind| kind.look().litter),
        fresh,
        of(|kind| f32::from(kind == GroundKind::Ford)),
        of(|kind| f32::from(matches!(kind, GroundKind::Rock | GroundKind::Cliff | GroundKind::Scree | GroundKind::Basalt))),
    ];
    let mut roads = road_reach(&fields.roads).into_iter();
    let mut out = Vec::with_capacity(LATTICE * LATTICE * 4);
    over_lattice(&layers, |[litter, fresh, ford, rock]| {
        let road = roads.next().unwrap_or(-1.0) * ROAD_SCALE + 0.5;
        out.extend([litter, road, fresh * (FRESH + ford * (1.0 - FRESH)), rock].map(unorm));
    });
    out
}

/// Normals come from the drawn lattice. Openness compares each sample with the
/// country around it, so gullies stay dark and spurs catch light at any zoom.
fn relief_bytes(fields: &WorldFields) -> Vec<u8> {
    let ground = &fields.ground;
    let around = |radius: usize| {
        let mut mean = ground.clone();
        blur(&mut mean, LATTICE, radius);
        mean
    };
    let (near, far) = (around(1), around(5));
    let last = LATTICE - 1;
    let mut out = Vec::with_capacity(LATTICE * LATTICE * 8);
    for z in 0..LATTICE {
        for x in 0..LATTICE {
            let i = z * LATTICE + x;
            let at = |x: usize, z: usize| ground[z * LATTICE + x];
            let (x0, x1, z0, z1) = (x.saturating_sub(1), (x + 1).min(last), z.saturating_sub(1), (z + 1).min(last));
            let dx = (at(x1, z) - at(x0, z)) / ((x1 - x0) as f32 * 0.5);
            let dz = (at(x, z1) - at(x, z0)) / ((z1 - z0) as f32 * 0.5);
            let normal = Vec3::new(-dx, 1.0, -dz).normalize();
            let sunk = (near[i] - ground[i]) * 1.1 + (far[i] - ground[i]) * 0.42;
            let open = (1.0 - sunk).clamp(0.45, 1.25);
            let split = fields.split[z.min(last - 1) * last + x.min(last - 1)];
            out.extend(half_texel([normal.x, normal.z, open, f32::from(split)]));
        }
    }
    out
}

fn site_bytes(fields: &WorldFields) -> Vec<u8> {
    use GroundKind::{CedarWood, OakWood, PalmGrove, PineWood};
    let mut wood: Vec<f32> =
        fields.kind.iter().map(|kind| f32::from(matches!(kind, OakWood | PineWood | CedarWood | PalmGrove))).collect();
    soften(&mut wood);
    let layers = [wood, fields.site.iter().map(|s| s.fertility).collect()];
    let mut out = Vec::with_capacity(LATTICE * LATTICE * 4);
    let mut i = 0;
    over_lattice(&layers, |[wood, fertility]| {
        let tile = (i / LATTICE / 2).min(TILES - 1) * TILES + (i % LATTICE / 2).min(TILES - 1);
        out.extend([wood, fertility, fields.verge[i] * 0.5 + 0.5].map(unorm));
        out.push((fields.furrow[tile] * 255.0) as u8);
        i += 1;
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::sim_source::{Site, laid, natural_split, read_world};

    /// A straight coast at x = 100: water to the west, land rising eastward.
    fn coast() -> WorldFields {
        let count = LATTICE * LATTICE;
        let x = |i: usize| lattice_at(i % LATTICE);
        let ground: Vec<f32> = (0..count).map(|i| (x(i) - 100.0) * 0.1).collect();
        WorldFields {
            digest: 7,
            split: natural_split(&ground),
            ground,
            water: vec![0.0; count],
            shore: (0..count).map(|i| x(i) - 100.2).collect(),
            banks: (0..count).map(|i| x(i) - 100.2).collect(),
            streams: Vec::new(),
            flow: vec![Vec2::new(0.5, -0.25); count],
            kind: (0..TILES * TILES)
                .map(|i| if i % TILES < 100 + APRON { GroundKind::Seabed } else { GroundKind::Meadow })
                .collect(),
            snow: (0..count).map(|i| f32::from(x(i) > 300.0)).collect(),
            snow_line: Some(20.0),
            site: vec![Site { moisture: 0.5, fertility: 1.0 }; TILES * TILES],
            roads: vec![Road { points: vec![Vec2::new(200.0, 50.0), Vec2::new(200.0, 90.0)], width: 2.0 }],
            seats: Vec::new(),
            verge: vec![0.0; count],
            plot: vec![0; TILES * TILES],
            furrow: vec![0.0; TILES * TILES],
            climate: "aegean",
            wind: Vec2::X,
            identity: 7,
        }
    }

    fn half_at(bytes: &[u8], x: usize, z: usize, channel: usize) -> f32 {
        let i = ((z * WATER_MAP + x) * 4 + channel) * 2;
        f16::from_le_bytes([bytes[i], bytes[i + 1]]).to_f32()
    }

    fn texel(world: f32) -> usize {
        ((world + APRON as f32) * 4.0) as usize
    }

    #[test]
    fn shore_distance_is_metric_signed_and_finer_than_the_lattice() {
        let water = bake_world(&coast()).water;
        for tile in [70.0, 95.0, 99.75, 100.0, 100.5, 104.0, 130.0f32] {
            let measured = half_at(&water, texel(tile), 600, 0);
            assert!((measured - (tile - 100.2)).abs() < 0.03, "tile {tile}: {measured}");
        }
        assert_eq!(half_at(&water, 0, 600, 0), -SHORE_REACH);
        assert_eq!(half_at(&water, WATER_MAP - 1, 600, 0), SHORE_REACH);
        assert!((half_at(&water, texel(50.0), 600, 1) - 5.0).abs() < 0.02, "depth is water above ground");
        assert_eq!(half_at(&water, texel(50.0), 600, 2), 0.5);
        assert_eq!(half_at(&water, texel(50.0), 600, 3), -0.25);
    }

    #[test]
    fn a_diagonal_shore_measures_true_distance() {
        let shore: Vec<f32> = (0..LATTICE * LATTICE)
            .map(|i| ((i % LATTICE) as f32 + (i / LATTICE) as f32) * 0.5 - 300.0)
            .collect();
        let line = Shoreline::trace(&shore, &vec![Near::NONE; WATER_MAP * WATER_MAP]);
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
        let i = (300 * LATTICE + 260 + APRON * 2) * 8;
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
            partial += usize::from((20..205).contains(&baked.cover_a[i + 3]));
        }
        assert!((1..=4).contains(&partial), "the border spans {partial} half tiles");
        assert_eq!(baked.cover_a[(row + 500) * 4], 255);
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
        for map in [laid(11, 1), laid(1, 0)] {
            let fields = read_world(&map);
            let baked = bake_world(&fields);
            assert_eq!(baked.height.len(), LATTICE * LATTICE * 8);
            assert_eq!(baked.cover_a.len(), LATTICE * LATTICE * 4);
            assert_eq!(baked.water.len(), WATER_MAP * WATER_MAP * 8);
            assert_eq!(baked.tone.len(), even(LATTICE, TONE_LEVELS, &[0; 4]).len());
            let wet = fields.shore.iter().filter(|v| **v < 0.0).count();
            assert!(wet > LATTICE && wet < LATTICE * LATTICE / 10 * 9, "{:?}: {wet} wet samples", map.spec());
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

    #[test]
    fn a_road_measures_itself_from_its_edge() {
        let fields = coast();
        let reach = road_reach(&fields.roads);
        let at = |x: f32, z: f32| reach[((z + APRON as f32) * 2.0) as usize * LATTICE + ((x + APRON as f32) * 2.0) as usize];
        assert_eq!(at(200.0, 70.0), 1.0);
        assert_eq!(at(201.0, 70.0), 0.0);
        assert_eq!(at(203.0, 70.0), -2.0);
        assert_eq!(at(200.0, 93.0), -2.0, "the end of a road is round");
        assert_eq!(at(150.0, 70.0), -4.0);
    }

    #[test]
    fn salt_water_stays_salt_up_to_its_own_shore() {
        let land = bake_world(&coast()).land;
        let fresh = |x: f32| land[(300 * LATTICE + ((x + APRON as f32) * 2.0) as usize) * 4 + 2];
        assert_eq!(fresh(60.0), 0);
        assert_eq!(fresh(100.0), 0);
    }

    #[test]
    fn a_ford_is_told_from_the_river_it_crosses() {
        let mut fields = coast();
        for x in 10..60 {
            for z in 0..TILES {
                fields.kind[z * TILES + x] = if (100..108).contains(&z) { GroundKind::Ford } else { GroundKind::Riverbed };
            }
        }
        let land = bake_world(&fields).land;
        let fresh = |tile_z: usize| f32::from(land[((tile_z * 2 + 1) * LATTICE + 71) * 4 + 2]) / 255.0;
        assert!((fresh(80) - FRESH).abs() < 0.01 && fresh(104) > 0.99, "{} {}", fresh(80), fresh(104));
    }

    #[test]
    fn a_gully_is_less_open_than_a_spur() {
        let mut fields = coast();
        fields.ground.iter_mut().for_each(|h| *h = 2.0);
        let centre = 400 * LATTICE + 400;
        for z in 0..LATTICE {
            fields.ground[z * LATTICE + 400] = 1.5;
            fields.ground[z * LATTICE + 500] = 2.5;
        }
        let relief = relief_bytes(&fields);
        let open = |i: usize| f16::from_le_bytes([relief[i * 8 + 4], relief[i * 8 + 5]]).to_f32();
        assert!(open(centre) < 0.8 && open(centre + 100) > 1.1, "{} {}", open(centre), open(centre + 100));
    }
}
