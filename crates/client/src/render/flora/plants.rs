//! Trees, bushes and stones, placed from what kind of country a tile is.

use std::collections::{HashMap, HashSet};

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::models::{Model, UpTo, choose_level};
use super::bounds;
use crate::render::actors::catalogue::drawn;
use crate::render::actors::scene::ActorId;
use crate::render::core::crags;
use crate::render::core::frame::FRAME_PARAMS;
use crate::render::core::noise::{draw, noise, ramp};
use crate::render::core::sim_source::{APRON, GroundKind, LATTICE, PLAY, TILES, WorldFields, lattice_at};
use crate::render::ground::beyond;
use crate::render::stamps::crowd::CROWD_MAP;
use crate::terrain::{HeightField, bed_height_at, bed_normal_at};
use saladin_bridge::MatchScoped;

pub type PlantMaterial = ExtendedMaterial<StandardMaterial, PlantExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[reflect(opaque)]
pub struct PlantExtension {
    #[storage(100, read_only)]
    frame: Handle<ShaderBuffer>,
    /// Sway of the top, spread of colour between neighbours, gain of the
    /// leaves for the sun shining through them, roundness of a crown's light.
    #[uniform(118)]
    habit: Vec4,
    #[texture(119)]
    #[sampler(120)]
    crowd: Handle<Image>,
}

impl MaterialExtension for PlantExtension {
    fn vertex_shader() -> ShaderRef {
        "embedded://saladin_client/render/flora/plant.wesl".into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn deferred_vertex_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        "embedded://saladin_client/render/flora/plant.wesl".into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Plant {
    Oak,
    Plane,
    Cedar,
    Pine,
    Cypress,
    Olive,
    DatePalm,
    Acacia,
    Sapling,
    KermesOak,
    Sage,
    Broom,
    Oleander,
    Reeds,
    Rock,
    Boulder,
    Pebbles,
    GravelBar,
    Hedge,
    PricklyPear,
    DryWall,
}

use Plant::*;

struct Habitus {
    /// Baked models it is drawn with, one picked for each place.
    models: &'static [&'static str],
    /// Real height when grown. What is laid along the ground keeps the size it
    /// was made in, for that has to fit the ground.
    metres: Option<f32>,
    habit: Habit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Habit {
    Tree,
    Brush,
    Stone,
}

impl Plant {
    /// Real height when grown, for what has one of its own.
    pub fn metres(self) -> Option<f32> {
        self.growth().metres
    }

    pub const ALL: [Self; 21] = [
        Oak, Plane, Cedar, Pine, Cypress, Olive, DatePalm, Acacia, Sapling, KermesOak, Sage, Broom, Oleander, Reeds, Rock,
        Boulder, Pebbles, GravelBar, Hedge, PricklyPear, DryWall,
    ];

    fn growth(self) -> Habitus {
        let (habit, metres, models): (_, _, &'static [&'static str]) = match self {
            Oak => (Habit::Tree, Some(7.0), &["tree_broadleaf_1", "tree_broadleaf_2", "tree_broadleaf_3"]),
            Plane => (Habit::Tree, Some(11.0), &["tree_broadleaf_tall_1", "tree_broadleaf_tall_2", "tree_broadleaf_tall_3"]),
            Cedar => (Habit::Tree, Some(12.0), &["tree_cedar_1", "tree_cedar_2", "tree_cedar_3"]),
            Pine => (Habit::Tree, Some(11.0), &["tree_pine_1", "tree_pine_2", "tree_pine_3"]),
            Cypress => (Habit::Tree, Some(12.0), &["tree_cypress_1", "tree_cypress_2", "tree_cypress_3"]),
            Olive => (Habit::Tree, Some(4.5), &["tree_olive_1", "tree_olive_2", "tree_olive_3"]),
            DatePalm => (Habit::Tree, Some(10.0), &["tree_palm_1", "tree_palm_2", "tree_palm_3"]),
            Acacia => (Habit::Tree, Some(5.0), &["tree_acacia_1", "tree_acacia_2", "tree_acacia_3"]),
            Sapling => (Habit::Brush, Some(2.0), &["prop_sapling_1", "prop_sapling_2"]),
            KermesOak => (Habit::Brush, Some(1.2), &["prop_shrub_1"]),
            Sage => (Habit::Brush, Some(0.7), &["prop_shrub_2"]),
            Broom => (Habit::Brush, Some(1.3), &["prop_shrub_3"]),
            Oleander => (Habit::Brush, Some(2.2), &["prop_shrub_4"]),
            Reeds => (Habit::Brush, Some(2.6), &["prop_reeds_1", "prop_reeds_2", "prop_reeds_3"]),
            Rock => (Habit::Stone, Some(0.4), &["prop_rock_1", "prop_rock_2", "prop_rock_3"]),
            Boulder => (Habit::Stone, Some(1.1), &["prop_boulder_1", "prop_boulder_2", "prop_boulder_3"]),
            Pebbles => (Habit::Stone, None, &["prop_pebbles_1", "prop_pebbles_2"]),
            GravelBar => (Habit::Stone, None, &["gravel_bar_1", "gravel_bar_2", "gravel_bar_3"]),
            Hedge => (Habit::Brush, None, &["hedge_1", "hedge_2"]),
            PricklyPear => (Habit::Brush, None, &["hedge_3"]),
            DryWall => (Habit::Stone, None, &["drywall_1", "drywall_2"]),
        };
        Habitus { models, metres, habit }
    }

    /// Whether its leaves close into one mass, which then throws one shadow.
    fn massive(self) -> bool {
        self.growth().habit != Habit::Stone && !matches!(self, DatePalm | Acacia | Reeds | PricklyPear)
    }

    /// Whether it only clutters the widest views. `lot` is any stable number
    /// of its own, which spares some of the bushes.
    fn speck(self, lot: f32) -> bool {
        match self {
            Hedge | PricklyPear | DryWall | Pebbles | GravelBar => true,
            KermesOak | Sage | Broom | Oleander => (lot * 7.0).fract().abs() < 0.65,
            _ => false,
        }
    }

    fn casts(self) -> bool {
        !matches!(self, Pebbles | GravelBar)
    }

    /// Set along a line or in the lie of a slope, so its height is its own.
    fn built(self) -> bool {
        matches!(self, Hedge | PricklyPear | DryWall)
    }
}

/// Plants to expect on one tile of each kind of country.
fn stock(kind: GroundKind) -> &'static [(Plant, f32)] {
    use GroundKind as G;
    match kind {
        G::OakWood => &[(Oak, 0.31), (Plane, 0.07), (KermesOak, 0.12), (Sapling, 0.06), (Rock, 0.01)],
        G::PineWood => &[(Pine, 0.36), (Cypress, 0.05), (Cedar, 0.04), (KermesOak, 0.08), (Rock, 0.03)],
        G::CedarWood => &[(Cedar, 0.33), (Pine, 0.05), (Sapling, 0.03), (Boulder, 0.015), (Rock, 0.02)],
        G::PalmGrove => &[(DatePalm, 0.17), (Oleander, 0.05), (Reeds, 0.05), (Sage, 0.03)],
        G::Maquis => &[(KermesOak, 0.30), (Broom, 0.12), (Sage, 0.10), (Olive, 0.05), (Cypress, 0.008), (Rock, 0.04)],
        G::Garigue => &[(Sage, 0.20), (KermesOak, 0.06), (Broom, 0.025), (Rock, 0.07), (Olive, 0.008)],
        G::Meadow => &[(KermesOak, 0.012), (Oak, 0.006), (Rock, 0.012), (Pebbles, 0.010)],
        G::Pasture => &[(KermesOak, 0.018), (Oak, 0.006), (Rock, 0.012), (Pebbles, 0.012)],
        G::Garden => &[(Oleander, 0.05), (Olive, 0.02), (Cypress, 0.02)],
        G::Steppe => &[(Sage, 0.07), (Rock, 0.012), (Acacia, 0.003)],
        G::DryGrass => &[(Sage, 0.045), (Acacia, 0.010)],
        G::Marsh => &[(Reeds, 0.30), (Sapling, 0.02)],
        G::Reeds => &[(Reeds, 0.75)],
        G::Stream => &[(Oleander, 0.12), (Reeds, 0.10), (Rock, 0.05), (Sapling, 0.03), (Plane, 0.02)],
        G::Wadi => &[(Pebbles, 0.12), (Rock, 0.06), (Oleander, 0.03), (Sage, 0.03), (Acacia, 0.010), (Boulder, 0.012)],
        G::Beach => &[(Pebbles, 0.03), (Rock, 0.006), (Sage, 0.008)],
        G::Sand => &[(Sage, 0.014), (Rock, 0.012), (Acacia, 0.002)],
        G::Dune => &[(Sage, 0.004)],
        G::Gravel => &[(Pebbles, 0.16), (Rock, 0.06), (Sage, 0.02)],
        G::Hammada => &[(Pebbles, 0.20), (Rock, 0.14), (Boulder, 0.03)],
        G::Clay => &[(Sage, 0.03), (Rock, 0.02)],
        G::Chalk => &[(Rock, 0.05), (Sage, 0.04)],
        G::Basalt => &[(Boulder, 0.10), (Rock, 0.14), (Pebbles, 0.1)],
        G::BasaltTurf => &[(Boulder, 0.05), (Rock, 0.07), (Sage, 0.05), (KermesOak, 0.03)],
        G::Rock => &[(Boulder, 0.07), (Rock, 0.09), (Pebbles, 0.08), (Sage, 0.02)],
        G::Scree => &[(Rock, 0.20), (Boulder, 0.08), (Pebbles, 0.20)],
        G::Alpine => &[(Rock, 0.05), (Boulder, 0.02), (Sage, 0.02), (Cedar, 0.012)],
        G::Snow => &[(Boulder, 0.015), (Cedar, 0.004)],
        G::Fallow | G::Stubble => &[(Rock, 0.004), (Sage, 0.006)],
        G::Orchard | G::Vineyard | G::Wheat | G::Seabed | G::Riverbed | G::Ford | G::Cliff | G::SaltFlat => &[],
    }
}

/// The tree a woodcutter finds on a kind of ground; `roll` in 0..1 picks among
/// those that grow together.
pub fn timber_of(kind: GroundKind, roll: f32) -> Plant {
    use GroundKind as G;
    let (common, rare) = match kind {
        G::CedarWood | G::Alpine | G::Snow => (Cedar, Pine),
        G::PineWood | G::Rock | G::Cliff | G::Scree => (Pine, Cypress),
        G::Maquis | G::Garigue | G::Chalk | G::Clay | G::Orchard | G::Vineyard => (Olive, Cypress),
        G::PalmGrove => (DatePalm, DatePalm),
        G::Steppe | G::DryGrass | G::Wadi | G::Hammada | G::Gravel | G::Sand | G::Dune | G::SaltFlat | G::Basalt => (Acacia, Olive),
        G::Marsh | G::Reeds | G::Stream | G::Riverbed | G::Ford => (Plane, Oak),
        _ => (Oak, Plane),
    };
    if roll < 0.82 { common } else { rare }
}

fn wooded(kind: GroundKind) -> bool {
    matches!(kind, GroundKind::OakWood | GroundKind::PineWood | GroundKind::CedarWood)
}

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub plant: Plant,
    pub at: Vec2,
    pub scale: f32,
    pub turn: f32,
}

/// What a drawn plant is, for whoever points at it later.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Sown {
    pub plant: Plant,
    pub model: &'static str,
    /// Which of the plants of its tile it is.
    pub nth: usize,
    pub seat: Seat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    /// Grows wild on this tile.
    Wild(IVec2),
    /// The same tree over again beyond the border.
    Beyond,
    /// Timber somebody can fell.
    Timber(ActorId),
}

/// Open ground kept around every home, so a town is never founded in a thicket.
const CLEARING: f32 = 11.0;

/// Every plant of a world. `taken` answers whether something the match owns
/// already stands on a tile.
pub fn placed(field: &HeightField, taken: impl Fn(i32, i32) -> bool) -> Vec<Placed> {
    let fields = field.fields();
    let roads = road_tiles(fields);
    let salt = fields.identity as u32;
    let mut out = Vec::new();
    for i in 0..TILES * TILES {
        let (x, z) = ((i % TILES) as i32 - APRON as i32, (i / TILES) as i32 - APRON as i32);
        let kind = fields.kind[i];
        if roads[i] || taken(x, z) {
            continue;
        }
        let centre = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
        let mut put = |plant: Plant, at: Vec2, scale: f32, k: u32| {
            let reedy = plant == Reeds;
            let wet = crate::terrain::height_at(field, at.x, at.y) - bed_height_at(field, at.x, at.y);
            if wet > if reedy { 0.25 } else { 0.0 } {
                return;
            }
            let upright = plant.growth().habit != Habit::Stone;
            if upright && bed_normal_at(field, at.x, at.y).y < 0.80 {
                return;
            }
            let tree = plant.growth().habit == Habit::Tree;
            // The clearing has a ragged edge, not a compass-drawn one.
            let clear = CLEARING * (0.78 + 0.44 * noise(at * 0.35, salt ^ 0xc1));
            if tree && fields.seats.iter().any(|seat| seat.distance(at) < clear) {
                return;
            }
            out.push(Placed { plant, at, scale, turn: draw(x, z, salt ^ (k * 97 + 5)) * std::f32::consts::TAU });
        };
        // People plant in rows.
        if kind == GroundKind::Orchard && x.rem_euclid(2) == 0 && z.rem_euclid(3) == 0 {
            if draw(x, z, salt ^ 0x77) < 0.88 {
                let stray = Vec2::new(draw(x, z, salt ^ 3), draw(x, z, salt ^ 4)) - 0.5;
                put(Olive, centre + stray * 0.35, 0.62 + draw(x, z, salt ^ 9) * 0.2, 1);
            }
            continue;
        }
        if kind == GroundKind::Vineyard {
            for half in [0.0, 0.5] {
                let row = Vec2::new(x as f32 + 0.25 + half, z as f32 + 0.5);
                put(KermesOak, row, 0.42 + draw(x, z, salt ^ 11) * 0.1, half as u32 + 2);
            }
            continue;
        }
        // Growth thickens and thins over a few tiles instead of speckling.
        let clump = draw(x.div_euclid(4), z.div_euclid(4), salt ^ 0x51) * 0.9 + 0.55;
        // A wood ends in a skirt of bushes and young trees, not at a wall of
        // trunks, and sends a few of them out into the open.
        let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dz)| {
            let hold = |v: i32| (v + APRON as i32).clamp(0, TILES as i32 - 1) as usize;
            wooded(fields.kind[hold(z + dz) * TILES + hold(x + dx)])
        });
        let skirt: &[(Plant, f32)] = match (wooded(kind), beside.iter().filter(|wood| **wood).count()) {
            (true, 0..4) => &[(KermesOak, 0.45), (Sapling, 0.24)],
            (false, 1..) if kind.sward().thick > 0.0 && !crags::farmed(kind) => &[(KermesOak, 0.26), (Sapling, 0.12)],
            _ => &[],
        };
        // On open turf thin soil shows its stones, and a lone tree finds water.
        let open = matches!(kind, GroundKind::Meadow | GroundKind::Pasture | GroundKind::Steppe | GroundKind::DryGrass);
        let site = fields.site[i];
        let stony = ramp(0.52, 0.72, noise(centre * 0.11, salt ^ 0x91)) * (1.4 - site.fertility).max(0.0);
        let favour = |plant: Plant| match plant.growth().habit {
            _ if !open => 1.0,
            Habit::Stone => 0.06 + 10.0 * stony,
            Habit::Tree => 0.5 + 1.8 * site.moisture.clamp(0.0, 1.0),
            Habit::Brush => 0.6 + 1.6 * stony,
        };
        for (k, (plant, chance)) in stock(kind).iter().chain(skirt).enumerate() {
            let k = k as u32 + 1;
            if draw(x, z, salt ^ (k * 131)) < chance * clump * favour(*plant) {
                let at = Vec2::new(x as f32 + draw(x, z, salt ^ (k * 7 + 1)), z as f32 + draw(x, z, salt ^ (k * 7 + 2)));
                put(*plant, at, 0.72 + draw(x, z, salt ^ (k * 7 + 3)) * 0.5, k);
            }
        }
    }
    let open = |at: Vec2| {
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
        let inside = |v: i32| (0..TILES as i32).contains(&(v + APRON as i32));
        let depth = || crate::terrain::height_at(field, at.x, at.y) - bed_height_at(field, at.x, at.y);
        inside(x) && inside(z) && !roads[tile_of(x, z)] && !taken(x, z) && depth() <= 0.25
    };
    out.extend(waterside(field, salt).into_iter().filter(|placed| open(placed.at)));
    out
}

/// What closes the precious plots. `taken` as for `placed`.
fn fences(field: &HeightField, taken: impl Fn(i32, i32) -> bool) -> (Vec<bounds::Fence>, Vec<(usize, u16)>) {
    let fields = field.fields();
    let free = |at: Vec2| {
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
        let inside = |v: i32| (0..TILES as i32).contains(&(v + APRON as i32));
        inside(x) && inside(z) && !taken(x, z) && fields.kind[tile_of(x, z)] != GroundKind::Cliff
    };
    let wet = |at: Vec2| crate::terrain::height_at(field, at.x, at.y) - bed_height_at(field, at.x, at.y) > 0.05;
    bounds::placed(fields, free, wet)
}

fn tile_of(x: i32, z: i32) -> usize {
    (z + APRON as i32) as usize * TILES + (x + APRON as i32) as usize
}

/// What crowds the edge of fresh water: reeds in the slack, bushes at the
/// springs, stones where it runs.
fn waterside(field: &HeightField, salt: u32) -> Vec<Placed> {
    let fields = field.fields();
    let mut out = Vec::new();
    let mut put = |plant: Plant, at: Vec2, scale: f32, turn: f32| out.push(Placed { plant, at, scale, turn: turn * std::f32::consts::TAU });
    for (s, stream) in fields.streams.iter().enumerate() {
        for (i, point) in stream.points.iter().enumerate() {
            let ends = &stream.points[i.saturating_sub(1)..(i + 2).min(stream.points.len())];
            let along = (ends[ends.len() - 1].at - ends[0].at).normalize_or(Vec2::X);
            let spring = i < 5;
            let slack = noise(point.at * 0.16, salt ^ 0xa1);
            for (side, hand) in [(-1.0, 0u32), (1.0, 1)] {
                let roll = |k: u32| draw(i as i32, s as i32, salt ^ (0xb00 + k * 8 + hand));
                let bank = |out: f32| point.at + along.perp() * side * (point.reach + out) + along * (roll(6) - 0.5) * 0.5;
                if roll(0) < ramp(0.42, 0.62, slack) * 0.75 + f32::from(u8::from(spring)) * 0.35 {
                    put(Reeds, bank(roll(1) * 0.45 - 0.08), 0.42 + roll(2) * 0.38, roll(3));
                } else if roll(0) > 0.88 {
                    put(Rock, bank(roll(1) * 0.5 - 0.15), 0.35 + roll(2) * 0.4, roll(3));
                } else if roll(4) < if spring { 0.35 } else { 0.07 } {
                    put(if roll(5) < 0.7 { Oleander } else { Sapling }, bank(0.5 + roll(1)), 0.6 + roll(2) * 0.4, roll(3));
                }
            }
        }
    }
    for i in 0..LATTICE * LATTICE {
        let shore = fields.banks[i];
        if !(-0.45..0.35).contains(&shore) {
            continue;
        }
        let (ix, iz) = (i % LATTICE, i / LATTICE);
        let kind = fields.kind[(iz / 2).min(TILES - 1) * TILES + (ix / 2).min(TILES - 1)];
        let tile = |dx: isize, dz: isize| {
            let hold = |v: usize, d: isize| ((v / 2) as isize + d).clamp(0, TILES as isize - 1) as usize;
            fields.kind[hold(iz, dz) * TILES + hold(ix, dx)]
        };
        let river = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| tile(*dx, *dz) == GroundKind::Riverbed);
        if !river || matches!(kind, GroundKind::Beach | GroundKind::Ford) {
            continue;
        }
        let roll = |k: u32| draw(ix as i32, iz as i32, salt ^ (0xc00 + k));
        let at = Vec2::new(lattice_at(ix), lattice_at(iz)) + (Vec2::new(roll(1), roll(2)) - 0.5) * 0.5;
        let slack = noise(at * 0.09, salt ^ 0xa2);
        if roll(0) < ramp(0.45, 0.65, slack) * 0.7 {
            put(Reeds, at, 0.6 + roll(3) * 0.45, roll(4));
        } else if roll(0) > 0.95 {
            put(if roll(5) < 0.3 { Boulder } else { Rock }, at, 0.5 + roll(3) * 0.4, roll(4));
        } else if slack < 0.45 && shore > 0.0 && roll(6) < 0.10 {
            let run = fields.flow[i];
            put(GravelBar, at, 0.7 + roll(3) * 0.5, -run.y.atan2(run.x) / std::f32::consts::TAU);
        }
    }
    out
}

pub fn road_tiles(fields: &WorldFields) -> Vec<bool> {
    let mut on = vec![false; TILES * TILES];
    for road in &fields.roads {
        let reach = road.width * 0.5 + 0.45;
        for ends in road.points.windows(2) {
            let steps = (ends[0].distance(ends[1]) * 2.0).ceil().max(1.0) as usize;
            for step in 0..=steps {
                let p = ends[0].lerp(ends[1], step as f32 / steps as f32) + APRON as f32;
                let near = |v: f32| (v - reach).max(0.0) as usize..=((v + reach) as usize).min(TILES - 1);
                for z in near(p.y) {
                    for x in near(p.x) {
                        on[z * TILES + x] = true;
                    }
                }
            }
        }
    }
    on
}

/// What grows, by tile, so that it can be cleared from under a building.
#[derive(Resource, Default)]
pub struct Growth {
    tiles: HashMap<(i32, i32), Grown>,
    /// Fences by the ground they close, and which that is for each closed tile.
    fences: Vec<(u16, Vec<Entity>)>,
    closed: HashMap<(i32, i32), u16>,
}

#[derive(Default)]
struct Grown {
    trees: Vec<Entity>,
    low: Vec<Entity>,
}

/// Tiles around a building where no tree is left to hide it.
const FELLED: i32 = 2;

/// Tiles somebody has built on. What grew there is gone for good.
#[derive(Resource, Default, PartialEq, Eq)]
pub struct BuiltOver(pub HashSet<(i32, i32)>);

/// Tiles a plan in the hand covers. What grows there steps aside while it is held there.
#[derive(Resource, Default, PartialEq, Eq)]
pub struct PlannedOver(pub HashSet<(i32, i32)>);

pub fn around(tiles: &HashSet<(i32, i32)>) -> HashSet<(i32, i32)> {
    let near = |(x, z): &(i32, i32)| {
        let (x, z) = (*x, *z);
        (-FELLED..=FELLED).flat_map(move |dx| (-FELLED..=FELLED).map(move |dz| (x + dx, z + dz)))
    };
    tiles.iter().flat_map(near).collect()
}

fn grub_out(mut commands: Commands, built: Res<BuiltOver>, mut growth: ResMut<Growth>) {
    // A plot somebody builds in is a yard now, and a fence with a hole in it is none.
    let opened: HashSet<u16> = built.0.iter().filter_map(|tile| growth.closed.get(tile).copied()).collect();
    growth.fences.retain_mut(|(closes, pieces)| {
        let needed = !opened.contains(closes);
        if !needed {
            pieces.drain(..).for_each(|piece| commands.entity(piece).despawn());
        }
        needed
    });
    for tile in &built.0 {
        for plant in growth.tiles.get_mut(tile).map(|grown| std::mem::take(&mut grown.low)).unwrap_or_default() {
            commands.entity(plant).despawn();
        }
    }
    for tile in around(&built.0) {
        for tree in growth.tiles.get_mut(&tile).map(|grown| std::mem::take(&mut grown.trees)).unwrap_or_default() {
            commands.entity(tree).despawn();
        }
    }
}

fn step_aside(
    planned: Res<PlannedOver>,
    growth: Res<Growth>,
    mut aside: Local<HashSet<(i32, i32)>>,
    mut plants: Query<&mut Visibility>,
) {
    let mut turn = |was: &HashSet<_>, now: &HashSet<_>, of: fn(&Grown) -> &Vec<Entity>| {
        for tile in now.symmetric_difference(was) {
            let shown = if now.contains(tile) { Visibility::Hidden } else { Visibility::Inherited };
            for plant in growth.tiles.get(tile).into_iter().flat_map(of) {
                if let Ok(mut visibility) = plants.get_mut(*plant) {
                    visibility.set_if_neq(shown);
                }
            }
        }
    };
    turn(&around(&aside), &around(&planned.0), |grown| &grown.trees);
    turn(&aside, &planned.0, |grown| &grown.low);
    *aside = planned.0.clone();
}

/// Every plant of the world in every shape it is baked in.
#[derive(Resource)]
pub struct Foliage {
    models: Vec<Vec<Model>>,
    pub leaves: Handle<PlantMaterial>,
}

impl Foliage {
    fn load(meshes: &mut Assets<Mesh>, leaves: Handle<PlantMaterial>) -> Self {
        let models = Plant::ALL.map(|plant| {
            let growth = plant.growth();
            let mut found: Vec<Model> = growth.models.iter().filter_map(|name| Model::load(name, plant.massive(), meshes)).collect();
            if found.len() < growth.models.len() {
                warn!("{plant:?} has only {} of its {} models", found.len(), growth.models.len());
            }
            if let Some(metres) = growth.metres.filter(|_| !found.is_empty()) {
                let usual = found.iter().map(|model| model.tall).sum::<f32>() / found.len() as f32;
                found.iter_mut().for_each(|model| model.grown = drawn(metres) / usual);
            }
            found
        });
        Self { models: models.into(), leaves }
    }

    /// `roll` in 0..1 picks one of the shapes a plant comes in.
    pub fn model(&self, plant: Plant, roll: f32) -> Option<&Model> {
        let shapes = &self.models[plant as usize];
        shapes.get(((roll * shapes.len() as f32) as usize).min(shapes.len().saturating_sub(1)))
    }
}

/// Tiles from the middle of the world out to the last far tree.
const FARTHEST: f32 = (PLAY / 2 + APRON) as f32 + 72.0;

pub struct PlantPlugin;

impl Plugin for PlantPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "plant.wesl");
        app.init_resource::<Growth>()
            .init_resource::<BuiltOver>()
            .init_resource::<PlannedOver>()
            .add_plugins(MaterialPlugin::<PlantMaterial>::default())
            .add_systems(
                Update,
                (super::timber::grow, choose_level, grub_out.run_if(resource_changed::<BuiltOver>), step_aside.run_if(resource_changed::<PlannedOver>))
                    .chain()
                    .in_set(crate::render::actors::ActorSystems::Draw),
            );
    }
}

pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<PlantMaterial>,
    field: &HeightField,
    taken: impl Fn(i32, i32) -> bool,
) -> Growth {
    let mut material = |tint: Color, habit: Vec4| {
        materials.add(PlantMaterial {
            base: StandardMaterial { base_color: tint, perceptual_roughness: 0.9, reflectance: 0.3, ..default() },
            extension: PlantExtension { frame: FRAME_PARAMS, habit, crowd: CROWD_MAP },
        })
    };
    let tree = material(Color::WHITE, Vec4::new(1.0, 0.26, 1.2, 0.4));
    let brush = material(Color::WHITE, Vec4::new(1.5, 0.26, 1.08, 0.3));
    let stone = material(Color::srgb(0.82, 0.88, 0.95), Vec4::new(0.0, 0.10, 1.0, 0.0));
    let basalt = material(Color::srgb(0.42, 0.42, 0.45), Vec4::new(0.0, 0.16, 1.0, 0.0));
    let foliage = Foliage::load(meshes, tree.clone());
    let mut grid = Growth::default();
    let (fences, closed) = fences(field, &taken);
    let mut counted: HashMap<(i32, i32), usize> = HashMap::new();
    let fields = field.fields();
    grid.closed = closed.into_iter().map(|(i, ground)| (((i % TILES) as i32 - APRON as i32, (i / TILES) as i32 - APRON as i32), ground)).collect();
    let wild = placed(field, taken).into_iter().map(|p| (p, None));
    for (p, closes) in wild.chain(fences.into_iter().map(|fence| (fence.placed, Some(fence.closes)))) {
        let growth = p.plant.growth();
        let (x, z) = (p.at.x.floor() as i32, p.at.y.floor() as i32);
        let Some(model) = foliage.model(p.plant, draw((p.at.x * 8.0) as i32, (p.at.y * 8.0) as i32, 0x5a9e)) else { continue };
        let scale = p.scale * model.grown;
        let dark = matches!(fields.kind[tile_of(x, z)], GroundKind::Basalt | GroundKind::BasaltTurf);
        let (settle, sink, material) = match growth.habit {
            Habit::Tree => (0.1, 0.03, &tree),
            Habit::Brush => (0.35, 0.01, &brush),
            Habit::Stone => (0.85, 0.05, if dark { &basalt } else { &stone }),
        };
        let normal = bed_normal_at(field, p.at.x, p.at.y);
        let settle = if p.plant.built() { 0.9 } else { settle };
        let height = bed_height_at(field, p.at.x, p.at.y) - sink * scale;
        let transform = Transform::from_xyz(p.at.x, height, p.at.y)
            .with_rotation(
                Quat::from_rotation_arc(Vec3::Y, Vec3::Y.lerp(normal, settle).normalize()) * Quat::from_rotation_y(p.turn),
            )
            .with_scale(Vec3::splat(scale));
        let nth = counted.entry((x, z)).or_default();
        let sown = Sown { plant: p.plant, model: model.name, nth: *nth, seat: Seat::Wild(IVec2::new(x, z)) };
        *nth += 1;
        let drawn = commands.spawn((model.body(material, transform), sown, MatchScoped)).id();
        if p.plant.speck(p.turn) {
            commands.entity(drawn).insert(UpTo(2));
        }
        let mut standing = vec![drawn];
        if p.plant.casts() {
            let mut shadow = commands.spawn((model.shadow(material, transform), MatchScoped));
            if growth.habit != Habit::Tree {
                shadow.insert((UpTo(1), Visibility::Hidden));
            }
            standing.push(shadow.id());
        }
        if growth.habit == Habit::Tree {
            for (at, lift) in beyond::double(fields, p.at).into_iter().filter(|(at, _)| (at - PLAY as f32 * 0.5).abs().max_element() < FARTHEST) {
                let far = transform.with_translation(Vec3::new(at.x, transform.translation.y + lift, at.y));
                commands.spawn((model.body(material, far), Sown { seat: Seat::Beyond, ..sown }, MatchScoped));
            }
        }
        if let Some(closes) = closes {
            grid.fences.push((closes, standing));
        } else if (0..PLAY as i32).contains(&x) && (0..PLAY as i32).contains(&z) {
            let grown = grid.tiles.entry((x, z)).or_default();
            if growth.habit == Habit::Tree { &mut grown.trees } else { &mut grown.low }.extend(standing);
        }
    }
    commands.insert_resource(foliage);
    grid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plants_keep_out_of_roads_homes_water_and_taken_ground() {
        let mut fields = crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 1));
        let seat = fields.seats[0];
        fields.roads.push(crate::render::core::sim_source::Road {
            points: vec![Vec2::new(60.5, 60.5), Vec2::new(120.5, 60.5)],
            width: 1.7,
        });
        let field = HeightField::new(std::sync::Arc::new(fields));
        let plants = placed(&field, |x, _| x == 90);
        assert!(plants.len() > 5_000, "{} plants", plants.len());
        for p in &plants {
            let tile = p.at.floor();
            assert!(!(tile.y == 60.0 && (60.0..120.0).contains(&tile.x)), "a {:?} in the road", p.plant);
            assert_ne!(tile.x, 90.0);
            let depth = crate::terrain::height_at(&field, p.at.x, p.at.y) - bed_height_at(&field, p.at.x, p.at.y);
            assert!(depth <= 0.25, "a {:?} under {depth} of water", p.plant);
            if p.plant.growth().habit == Habit::Tree {
                assert!(p.at.distance(seat) >= CLEARING * 0.78);
            }
        }
    }

    #[test]
    fn every_plant_has_its_models_baked_at_every_level() {
        let mut meshes = Assets::<Mesh>::default();
        for (i, plant) in Plant::ALL.into_iter().enumerate() {
            assert_eq!(plant as usize, i);
            for name in plant.growth().models {
                let model = Model::load(name, plant.massive(), &mut meshes).unwrap_or_else(|| panic!("{name} is not baked"));
                let spent = |mesh: &Handle<Mesh>| meshes.get(mesh).unwrap().indices().unwrap().len() / 3;
                let [near, middling, far] = model.drawn.0.each_ref().map(spent);
                assert!(near >= middling && middling >= far, "{name}: {near}, {middling}, {far}");
                assert!(far <= 900 || plant.speck(0.0), "{name} spends {far} triangles in the widest views");
            }
        }
    }

    #[test]
    fn timber_belongs_to_the_wood_it_is_felled_in() {
        for kind in GroundKind::ALL.into_iter().filter(|kind| wooded(*kind) || *kind == GroundKind::PalmGrove) {
            let grown: Vec<Plant> = stock(kind).iter().map(|(plant, _)| *plant).collect();
            for roll in [0.0, 0.5, 0.99] {
                let tree = timber_of(kind, roll);
                assert!(grown.contains(&tree), "{tree:?} does not grow in {kind:?}");
            }
        }
    }
}
