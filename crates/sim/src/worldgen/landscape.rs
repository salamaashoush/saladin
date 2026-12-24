//! The finished ground as continuous fields, apron included, for whoever draws
//! or measures it.

use super::climate::Climate;
use super::brooks::{ARID, Bed, ChannelKind, Reach, ReachPoint, bed_of, join_ends};
use super::cover::{Cover, Family, Scene};
use super::crew::Crew;
use super::grid::*;
use super::layout::Layout;
use super::noise::{Noise, smoothstep};
use super::passes::{Flaw, Terrain};
use super::parcels::{Parcel, Parcels};
use super::places::{Landmark, Places};
use super::roads::Roads;
use crate::fx;
use crate::map::{NodeKind, Theatre, Tile};
use crate::math::{Fx, V2};

/// Ground layers a renderer blends, in the order of `Landscape::weights`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Layer {
    Lush,
    Dry,
    Soil,
    Sand,
    Gravel,
    Mud,
    Salt,
    Snow,
}

pub const LAYERS: usize = 8;

/// Every field is `side * side` cells, one per tile, row by row. The playable
/// square starts `apron` cells in from each edge.
pub struct Landscape {
    pub side: usize,
    pub apron: usize,
    pub ground: Vec<Fx>,
    /// Water surface where `wet`, else the level the nearest water stands at.
    pub water: Vec<Fx>,
    pub wet: Vec<bool>,
    /// Current: direction and speed.
    pub flow: Vec<V2>,
    pub slope: Vec<Fx>,
    pub rain: Vec<Fx>,
    /// Rain plus what rivers and streams bring.
    pub moisture: Vec<Fx>,
    pub temperature: Vec<Fx>,
    pub fertility: Vec<Fx>,
    /// Tiles to the water's edge: positive on land, negative in the water.
    pub shore: Vec<Fx>,
    /// One on the middle of a made road, about a half on a footpath, zero off both.
    pub road: Vec<Fx>,
    pub cover: Vec<Cover>,
    /// Shares out of 255 per `Layer`.
    pub weights: Vec<[u8; LAYERS]>,
    /// Rock worth quarrying, one on the lode itself.
    pub ore: Vec<Fx>,
    /// What runs through a cell. `width`, `depth` and `bed` carry on a few
    /// cells past the banks so they can be sampled smoothly.
    pub channel: Vec<ChannelKind>,
    pub width: Vec<Fx>,
    pub depth: Vec<Fx>,
    pub bed: Vec<Bed>,
    /// The same water as lines, from head to mouth.
    pub reaches: Vec<Reach>,
    /// Brims of the cliffs.
    pub cliffs: Vec<Vec<V2>>,
    pub tracks: Vec<Track>,
    /// One more than the index in `parcels`, zero off the farmland.
    pub parcel: Vec<u16>,
    pub parcels: Vec<Parcel>,
    pub landmarks: Vec<(Landmark, Tile)>,
    pub scenes: Vec<(Scene, Tile)>,
    pub wind: V2,
    /// Which country's light and colours suit this ground, one of `CLIMATES`.
    pub climate: &'static str,
    /// The plan this ground was drawn from, for people.
    pub name: String,
    /// Plans turned down before this one, and why.
    pub rejected: Vec<Flaw>,
}

/// A road in world space, past the border where it goes there.
pub struct Track {
    pub points: Vec<V2>,
    pub width: Fx,
}

pub fn tile_of(i: usize) -> Tile {
    let (x, y) = xy(i);
    Tile::new(x as i32 - APRON as i32, y as i32 - APRON as i32)
}

fn layers(cover: Cover) -> [u32; LAYERS] {
    use Cover::*;
    let (a, b, share) = match cover {
        Meadow | Garden | Oak | Pine | Cedar | Palm => (Layer::Lush, Layer::Soil, 80),
        Pasture | Alpine => (Layer::Lush, Layer::Dry, 65),
        Maquis | Orchard | Vine => (Layer::Dry, Layer::Soil, 55),
        Steppe | DryGrass | Garigue | BasaltTurf => (Layer::Dry, Layer::Gravel, 75),
        Wheat | Stubble | Fallow => (Layer::Soil, Layer::Dry, 70),
        Clay | Chalk => (Layer::Soil, Layer::Gravel, 55),
        Beach | Sand | Dune | Deep | Shoal | Reef => (Layer::Sand, Layer::Gravel, 90),
        Gravel | Hamada | Basalt | Rock | Cliff | Scree => (Layer::Gravel, Layer::Dry, 90),
        Wadi | Stream | Ford | River => (Layer::Gravel, Layer::Mud, 60),
        Marsh | Reeds | Lake => (Layer::Mud, Layer::Lush, 65),
        SaltFlat | Brine => (Layer::Salt, Layer::Soil, 85),
        Snow => (Layer::Snow, Layer::Gravel, 90),
    };
    let mut out = [0; LAYERS];
    out[a as usize] = share * 255 / 100;
    out[b as usize] = 255 - share * 255 / 100;
    out
}

/// Three-by-three tent filter over anything that can be summed.
fn soften<T: Copy>(i: usize, zero: T, add: impl Fn(T, usize, u32) -> T) -> T {
    let (x, y) = xy(i);
    let mut sum = zero;
    for (dy, wy) in [(-1i32, 1), (0, 2), (1, 1)] {
        for (dx, wx) in [(-1i32, 1), (0, 2), (1, 1)] {
            let nx = (x as i32 + dx).clamp(0, SIDE as i32 - 1) as usize;
            let ny = (y as i32 + dy).clamp(0, SIDE as i32 - 1) as usize;
            sum = add(sum, ny * SIDE + nx, wx * wy);
        }
    }
    sum
}

pub struct Parts<'a> {
    pub crew: Crew,
    pub l: &'a Layout,
    pub t: &'a Terrain,
    pub c: &'a Climate,
    pub cover: Vec<Cover>,
    pub roads: &'a Roads,
    pub parcels: Parcels,
    pub places: &'a Places,
}

pub fn paint(p: Parts) -> Landscape {
    let Parts { crew, l, t, c, cover, roads, mut parcels, places } = p;
    let (road, lanes) = (&roads.on, &roads.lanes);
    let still: Vec<bool> = (0..CELLS).map(|i| l.water(i)).collect();
    let wet: Vec<bool> = (0..CELLS).map(|i| still[i] || c.stream(i)).collect();
    let level: Vec<Fx> = (0..CELLS)
        .map(|i| {
            if l.lake[i] {
                l.lake_level[i]
            } else if l.river[i] {
                l.river_level(i)
            } else if c.stream(i) {
                c.brooks.level[i]
            } else {
                Fx::ZERO
            }
        })
        .collect();
    let dry: Vec<bool> = still.iter().map(|w| !w).collect();
    let (to_still, to_dry, to_wet) = (distance(crew, &still), distance(crew, &dry), distance(crew, &wet));
    let half = fx!("0.5");
    let shore = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        if still[i] { half - to_dry.at(i) } else { to_still.at(i).min(fx!("999")) - half }
    });
    let water = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        if wet[i] {
            level[i]
        } else if to_wet.squared[i] <= 9 {
            // Never above the ground it only laps against.
            level[to_wet.to[i] as usize].min(t.z[i] - fx!("0.01"))
        } else {
            t.z[i] - Fx::ONE
        }
    });
    let flow = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        if x == 0 || y == 0 || x == SIDE - 1 || y == SIDE - 1 || l.sea[i] {
            return V2::ZERO;
        }
        if c.stream(i) {
            let (a, b) = (spot(x, y), place(c.brooks.down[i] as usize));
            return b.sub(a).scale(fx!("0.5"));
        }
        let Some(course) = l.course_at(i).filter(|k| k.off(i) < k.half[i] + fx!("2")) else { return V2::ZERO };
        let d = V2::new(course.along[i + 1] - course.along[i - 1], course.along[i + SIDE] - course.along[i - SIDE]);
        let long = d.len();
        if long < fx!("0.05") {
            return V2::ZERO;
        }
        // The same water runs faster where the bed is narrow.
        let speed = if l.lake[i] { fx!("0.12") } else { (fx!("1.9") / course.half[i]).clamp(fx!("0.4"), fx!("1.3")) };
        d.scale(speed / long)
    });
    let (warmth, base) = (Noise::new(fx!("0.012"), l.seed.wrapping_add(121), 2), if l.plan.cold { fx!("0.66") } else { fx!("0.80") });
    let moisture = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        let bank = smoothstep(fx!("9"), fx!("1"), c.fresh[i]) * smoothstep(fx!("1.5"), fx!("0.2"), c.above[i]);
        (c.rain[i] + bank * fx!("0.35")).clamp(Fx::ZERO, Fx::ONE)
    });
    let temperature = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        let v = base - t.z[i].max(Fx::ZERO) * fx!("0.085") + warmth.at(spot(x, y)) * fx!("0.07") - moisture[i] * fx!("0.10");
        v.clamp(Fx::ZERO, Fx::ONE)
    });
    let weights = crew.grid(SIDE, |x, y| {
        let sum = soften(y * SIDE + x, [0u32; LAYERS], |mut sum, j, w| {
            for (s, v) in sum.iter_mut().zip(layers(cover[j])) {
                *s += v * w;
            }
            sum
        });
        sum.map(|v| (v / 16) as u8)
    });
    let road = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        let near = soften(i, 0, |sum, j, w| sum + (u32::from(road[j]) * 2 + u32::from(lanes[j])) * w);
        if road[i] { Fx::ONE } else { Fx::from_num(near) / 32 }
    });
    let mut ore = vec![Fx::ZERO; CELLS];
    for n in places.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Stone | NodeKind::Iron | NodeKind::Gold)) {
        for (i, d2) in disc(n.cell, 5) {
            ore[i] = ore[i].max(Fx::ONE - Fx::from_num(d2) / 32);
        }
    }
    let (channel, width, depth, bed) = channels(crew, l, t, c);
    let mut reaches = c.brooks.reaches(l, &bed);
    reaches.extend(l.threads().map(|line| {
        let mut stage = Fx::MAX;
        let points = line.iter().map(|&i| {
            if still[i] {
                stage = stage.min(level[i]);
            }
            let half = l.course_at(i).map_or(Fx::ONE, |c| c.half[i]);
            let depth = (stage - t.z[i]).max(fx!("0.05"));
            ReachPoint { at: place(i), width: half * 2, depth, level: stage, bed: bed[i], discharge: Fx::ZERO, bar: Fx::ZERO, pool: Fx::ZERO }
        });
        Reach::new(ChannelKind::Trunk, false, points.collect())
    }));
    join_ends(l, &mut reaches);
    let brim: Vec<bool> = (0..CELLS)
        .map(|i| {
            let cliff = |i: usize| cover[i] == Cover::Cliff;
            cliff(i) && neighbours(SIDE, i).any(|(_, j)| !cliff(j) && t.z[j] > t.z[i])
        })
        .collect();
    let line = |cells: &Vec<usize>| cells.iter().map(|&i| place(i)).collect::<Vec<V2>>();
    for (id, cover) in parcels.of.iter_mut().zip(&cover) {
        if cover.family() != Family::Field {
            *id = 0;
        }
    }
    Landscape {
        side: SIDE,
        apron: APRON,
        ground: t.z.clone(),
        water,
        wet,
        flow,
        slope: c.slope.clone(),
        rain: c.rain.clone(),
        moisture,
        temperature,
        fertility: places.soil.clone(),
        shore,
        road,
        cover,
        weights,
        ore,
        channel,
        width,
        depth,
        bed,
        reaches,
        cliffs: threads(&brim, 4).iter().map(line).collect(),
        tracks: roads.tracks.iter().map(|t| Track { points: line(&t.cells), width: if t.made { fx!("1.3") } else { fx!("0.7") } }).collect(),
        parcel: parcels.of,
        parcels: parcels.list,
        landmarks: places.landmarks.iter().map(|&(k, i)| (k, tile_of(i))).collect(),
        scenes: places.scenes.iter().map(|&(k, i)| (k, tile_of(i))).collect(),
        wind: l.wind,
        climate: climate_of(l, c),
        name: l.plan.name.clone(),
        rejected: Vec::new(),
    }
}

/// Every climate a world may have.
pub const CLIMATES: [&str; 7] = ["levant", "arabia", "crescent", "anatolia", "caucasus", "maghreb", "aegean"];

fn climate_of(l: &Layout, c: &Climate) -> &'static str {
    let land = || (0..CELLS).filter(|&i| in_play(i, 0) && !l.sea[i]);
    let dry = land().filter(|&i| c.rain[i] < ARID).count() * 100 / land().count().max(1);
    match l.plan.theatre {
        Theatre::Outremer => if dry > 50 { "arabia" } else { "levant" },
        Theatre::Orontes => if dry > 50 { "crescent" } else { "levant" },
        Theatre::Taurus => if dry > 40 { "anatolia" } else { "caucasus" },
        Theatre::Isles => if dry > 12 { "maghreb" } else { "aegean" },
    }
}

type Channels = (Vec<ChannelKind>, Vec<Fx>, Vec<Fx>, Vec<Bed>);

fn channels(crew: Crew, l: &Layout, t: &Terrain, c: &Climate) -> Channels {
    let mut kind = c.brooks.kind.clone();
    for (i, k) in kind.iter_mut().enumerate() {
        if l.river[i] {
            *k = ChannelKind::Trunk;
        }
    }
    let marks: Vec<bool> = kind.iter().map(|k| *k != ChannelKind::None).collect();
    let near = distance(crew, &marks);
    let cells = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        if near.squared[i] > 16 {
            return (Fx::ZERO, Fx::ZERO, Bed::Mud);
        }
        let on = near.to[i] as usize;
        let bed = bed_of(kind[on], c.slope[on], c.damp[on] || l.river[on]);
        match l.course_at(on).filter(|_| l.river[on]) {
            Some(course) => (course.half[on] * 2, (l.river_level(on) - t.z[on]).max(fx!("0.05")), bed),
            None => (c.brooks.width[on], c.brooks.depth[on], bed),
        }
    });
    (kind, cells.iter().map(|c| c.0).collect(), cells.iter().map(|c| c.1).collect(), cells.iter().map(|c| c.2).collect())
}
