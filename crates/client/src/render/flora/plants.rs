//! Trees, bushes and stones, placed from what kind of country a tile is.

use std::collections::{HashMap, HashSet};

use bevy::camera::visibility::{NoCpuCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::bounds;
use super::models::baked;
use super::thin::{blot, clustered, cored, thinned, trimmed};
use crate::camera::CameraState;
use crate::render::core::crags;
use crate::render::core::frame::FRAME_PARAMS;
use crate::render::core::noise::{draw, noise, ramp};
use crate::render::core::sim_source::{APRON, GroundKind, LATTICE, PLAY, TILES, WorldFields, lattice_at};
use crate::render::ground::beyond;
use crate::render::sky::light_rig::SHADOW_STAND_INS;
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Plant {
    Oak,
    TallOak,
    Conifer,
    Olive,
    DatePalm,
    Pine,
    Acacia,
    Sapling,
    Shrub,
    Fern,
    Reeds,
    DuneGrass,
    Tussock,
    Deadfall,
    Rock,
    Boulder,
    Pebbles,
    Hedge,
    DryWall,
}

use Plant::*;

struct Habitus {
    model: &'static str,
    scale: f32,
    habit: Habit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Habit {
    Tree,
    Brush,
    Stone,
}

/// The shadow of something too low to cast one worth drawing from high up.
#[derive(Component)]
struct LowShadow;

impl Plant {
    pub const ALL: [Self; 19] = [
        Oak, TallOak, Conifer, Olive, DatePalm, Pine, Acacia, Sapling, Shrub, Fern, Reeds, DuneGrass, Tussock, Deadfall,
        Rock, Boulder, Pebbles, Hedge, DryWall,
    ];

    fn growth(self) -> Habitus {
        let tree = |model, scale| Habitus { model, scale, habit: Habit::Tree };
        let brush = |model, scale| Habitus { model, scale, habit: Habit::Brush };
        let stone = |model, scale| Habitus { model, scale, habit: Habit::Stone };
        match self {
            Oak => tree("tree_broadleaf", 0.92),
            TallOak => tree("tree_broadleaf_tall", 0.88),
            Conifer => tree("tree_conifer", 0.95),
            Olive => tree("tree_olive", 0.80),
            DatePalm => tree("tree_palm", 0.95),
            Pine => tree("prop_pine", 1.25),
            Acacia => tree("prop_acacia", 1.1),
            Sapling => brush("prop_sapling", 1.0),
            Shrub => brush("prop_shrub", 0.85),
            Fern => brush("prop_fern", 0.9),
            Reeds => brush("prop_reeds", 0.85),
            DuneGrass => brush("prop_dune_grass", 0.8),
            Tussock => brush("prop_tussock", 0.8),
            Deadfall => stone("prop_deadfall", 1.0),
            Rock => stone("prop_rock", 1.1),
            Boulder => stone("prop_boulder", 1.1),
            Pebbles => stone("prop_pebbles", 1.0),
            Hedge => brush("prop_shrub", 1.0),
            DryWall => stone("prop_rock", 1.0),
        }
    }

    /// The whole model, before any level of detail.
    fn body(self) -> Option<Mesh> {
        let model = trimmed(baked(self.growth().model)?);
        let spin = |k: usize| Quat::from_rotation_y(k as f32 * 2.4);
        match self {
            // The baked bush is one sprig. A bush is a handful of them.
            Shrub => {
                let sprigs = [(0.0, 0.0, 1.0), (0.26, 0.10, 0.82), (-0.20, 0.18, 0.88), (0.02, -0.27, 0.78)];
                clustered(&cored(&model, 1), sprigs.into_iter().enumerate().map(|(k, (x, z, size))| {
                    Transform::from_xyz(x, 0.0, z).with_rotation(spin(k)).with_scale(Vec3::splat(size))
                }))
            }
            Hedge => {
                let count = 6;
                clustered(&cored(&model, 1), (0..count).map(|k| {
                    let along = ((k as f32 + 0.5) / count as f32 - 0.5) * bounds::PIECE;
                    let size = 0.78 + draw(k, 0, 0x4ed) * 0.42;
                    Transform::from_xyz(along, 0.0, (draw(k, 1, 0x4ed) - 0.5) * 0.12)
                        .with_rotation(spin(k as usize))
                        .with_scale(Vec3::new(size * 0.8, size * 1.05, size * 0.8))
                }))
            }
            DryWall => {
                let courses = [(6, 0.10), (5, 0.27), (6, 0.42)];
                clustered(&model, courses.into_iter().enumerate().flat_map(|(row, (count, height))| {
                    (0..count).map(move |k| {
                        let roll = |n: i32| draw(k, row as i32 * 8 + n, 0xd57);
                        let along = ((k as f32 + 0.5 + (roll(0) - 0.5) * 0.4) / count as f32 - 0.5) * bounds::PIECE;
                        Transform::from_xyz(along, height * 0.72 - 0.08, (roll(1) - 0.5) * 0.07)
                            .with_rotation(Quat::from_rotation_y((roll(2) - 0.5) * 0.7))
                            .with_scale(Vec3::new(0.62 + roll(3) * 0.2, 0.42 + roll(4) * 0.12, 0.44 + roll(5) * 0.1))
                    })
                }))
            }
            _ => Some(model),
        }
    }

    /// Whether its leaves close into a mass rather than stand as single blades.
    fn dense(self) -> bool {
        matches!(self, Oak | TallOak | Conifer | Olive | Pine | Sapling | Shrub | Hedge)
    }

    fn budget(self) -> [usize; 3] {
        match (self, self.growth().habit) {
            // Every frond of a palm is part of its outline.
            (DatePalm, _) => [4500, 1300, 1300],
            (Shrub, _) => [900, 420, 180],
            (Hedge, _) => [1500, 700, 300],
            (DryWall, _) => [1100, 1100, 1100],
            (_, Habit::Tree) => TREE_BUDGET,
            _ => BRUSH_BUDGET,
        }
    }

    fn casts(self) -> bool {
        !matches!(self, Pebbles | Tussock | DuneGrass | Fern)
    }
}

/// Plants to expect on one tile of each kind of country.
fn stock(kind: GroundKind) -> &'static [(Plant, f32)] {
    use GroundKind as G;
    match kind {
        G::OakWood => &[(Oak, 0.23), (TallOak, 0.17), (Shrub, 0.10), (Fern, 0.14), (Sapling, 0.05), (Deadfall, 0.012)],
        G::PineWood => &[(Conifer, 0.19), (Pine, 0.27), (Fern, 0.07), (Rock, 0.03), (Deadfall, 0.012)],
        G::CedarWood => &[(Conifer, 0.34), (TallOak, 0.04), (Fern, 0.08), (Boulder, 0.015), (Deadfall, 0.012)],
        G::PalmGrove => &[(DatePalm, 0.15), (Shrub, 0.06), (Reeds, 0.04), (Tussock, 0.05)],
        G::Maquis => &[(Shrub, 0.42), (Olive, 0.05), (Sapling, 0.06), (Rock, 0.04), (Tussock, 0.08)],
        G::Garigue => &[(Shrub, 0.12), (Tussock, 0.16), (Rock, 0.07), (Olive, 0.008)],
        G::Meadow => &[(Shrub, 0.012), (Oak, 0.004)],
        G::Pasture => &[(Shrub, 0.018), (TallOak, 0.005), (Rock, 0.006)],
        G::Garden => &[(Shrub, 0.05), (Olive, 0.02), (DatePalm, 0.012)],
        G::Steppe => &[(Tussock, 0.10), (Shrub, 0.025), (Rock, 0.012), (Acacia, 0.003)],
        G::DryGrass => &[(Tussock, 0.09), (Acacia, 0.010), (Shrub, 0.012)],
        G::Marsh => &[(Reeds, 0.30), (Tussock, 0.10)],
        G::Reeds => &[(Reeds, 0.75)],
        G::Stream => &[(Shrub, 0.10), (Reeds, 0.10), (Rock, 0.05), (Sapling, 0.03)],
        G::Wadi => &[(Pebbles, 0.12), (Rock, 0.06), (Shrub, 0.05), (Acacia, 0.008), (Boulder, 0.012)],
        G::Beach => &[(Pebbles, 0.03), (DuneGrass, 0.035), (Rock, 0.006)],
        G::Sand => &[(DuneGrass, 0.05), (Rock, 0.012), (Acacia, 0.002)],
        G::Dune => &[(DuneGrass, 0.04)],
        G::Gravel => &[(Pebbles, 0.16), (Rock, 0.06), (Shrub, 0.02)],
        G::Hammada => &[(Pebbles, 0.20), (Rock, 0.14), (Boulder, 0.03)],
        G::Clay => &[(Shrub, 0.02), (Rock, 0.02), (Tussock, 0.02)],
        G::Chalk => &[(Rock, 0.05), (Shrub, 0.02), (Tussock, 0.03)],
        G::Basalt => &[(Boulder, 0.10), (Rock, 0.14), (Pebbles, 0.1)],
        G::BasaltTurf => &[(Boulder, 0.05), (Rock, 0.07), (Tussock, 0.06), (Shrub, 0.04)],
        G::Rock => &[(Boulder, 0.07), (Rock, 0.09), (Pebbles, 0.08), (Shrub, 0.02)],
        G::Scree => &[(Rock, 0.20), (Boulder, 0.08), (Pebbles, 0.20)],
        G::Alpine => &[(Rock, 0.05), (Boulder, 0.02), (Tussock, 0.06), (Pine, 0.012)],
        G::Snow => &[(Boulder, 0.015), (Pine, 0.004)],
        G::Fallow | G::Stubble => &[(Rock, 0.004), (Tussock, 0.02)],
        G::Orchard | G::Vineyard | G::Wheat | G::Seabed | G::Riverbed | G::Ford | G::Cliff | G::SaltFlat => &[],
    }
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
            let upright = matches!(plant.growth().habit, Habit::Tree | Habit::Brush);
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
                put(Shrub, row, 0.42 + draw(x, z, salt ^ 11) * 0.1, half as u32 + 2);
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
            (true, 0..4) => &[(Shrub, 0.45), (Sapling, 0.24)],
            (false, 1..) if kind.sward().thick > 0.0 && !crags::farmed(kind) => &[(Shrub, 0.26), (Sapling, 0.12)],
            _ => &[],
        };
        for (k, (plant, chance)) in stock(kind).iter().chain(skirt).enumerate() {
            let k = k as u32 + 1;
            if draw(x, z, salt ^ (k * 131)) < chance * clump {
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
    out.extend(bounds::placed(fields, &roads).into_iter().filter(|placed| open(placed.at)));
    out.extend(waterside(field, salt).into_iter().filter(|placed| open(placed.at)));
    out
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
                    put(if roll(5) < 0.7 { Shrub } else { Sapling }, bank(0.5 + roll(1)), 0.6 + roll(2) * 0.4, roll(3));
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

/// Meshes for near, middling and far views, of a plant or of its shadow.
#[derive(Component, Clone)]
pub struct PlantLevels {
    views: [Handle<Mesh>; 3],
    shadows: [Handle<Mesh>; 2],
}

/// Triangles a plant may spend in middling views, in far ones and on its
/// shadow in either.
pub const TREE_BUDGET: [usize; 3] = [4500, 800, 600];
const BRUSH_BUDGET: [usize; 3] = [900, 180, 180];

impl PlantLevels {
    pub fn of(full: Mesh, budget: [usize; 3], dense: bool, meshes: &mut Assets<Mesh>) -> Self {
        let [middling, far] = [budget[0], budget[1]].map(|triangles| {
            let thin = thinned(&full, triangles);
            if dense { cored(&thin, 2) } else { thin }
        });
        let near_shadow = thinned(&full, budget[2]);
        let far_shadow = blot(&full).filter(|_| dense).unwrap_or_else(|| near_shadow.clone());
        Self {
            views: [full, middling, far].map(|mesh| meshes.add(mesh)),
            shadows: [near_shadow, far_shadow].map(|mesh| meshes.add(mesh)),
        }
    }
}

/// The body that stands in for a plant where the sun looks.
pub fn shadow_of(plant: &PlantLevels, material: &Handle<PlantMaterial>, transform: Transform) -> impl Bundle + use<> {
    let [near, far] = plant.shadows.clone();
    (
        Mesh3d(far.clone()),
        PlantLevels { views: [near.clone(), near.clone(), far.clone()], shadows: [near, far] },
        NoCpuCulling,
        MeshMaterial3d(material.clone()),
        transform,
        RenderLayers::layer(SHADOW_STAND_INS),
    )
}

/// What grows, by tile, so that it can be cleared from under a building.
#[derive(Resource, Default)]
pub struct Growth(HashMap<(i32, i32), Grown>);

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

/// Tiles a plan in the hand covers. Trees step aside while it is held there.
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
    for tile in &built.0 {
        for plant in growth.0.get_mut(tile).map(|grown| std::mem::take(&mut grown.low)).unwrap_or_default() {
            commands.entity(plant).despawn();
        }
    }
    for tile in around(&built.0) {
        for tree in growth.0.get_mut(&tile).map(|grown| std::mem::take(&mut grown.trees)).unwrap_or_default() {
            commands.entity(tree).despawn();
        }
    }
}

fn step_aside(
    planned: Res<PlannedOver>,
    growth: Res<Growth>,
    mut aside: Local<HashSet<(i32, i32)>>,
    mut trees: Query<&mut Visibility>,
) {
    let now = around(&planned.0);
    for tile in now.symmetric_difference(&aside) {
        let shown = if now.contains(tile) { Visibility::Hidden } else { Visibility::Inherited };
        for tree in growth.0.get(tile).into_iter().flat_map(|grown| &grown.trees) {
            if let Ok(mut visibility) = trees.get_mut(*tree) {
                visibility.set_if_neq(shown);
            }
        }
    }
    *aside = now;
}

/// Leaves that sway in the wind and let the sun through.
pub fn tree_material() -> PlantMaterial {
    material(1.0, 0.34, 2.1, 0.7)
}

fn material(sway: f32, spread: f32, light: f32, round: f32) -> PlantMaterial {
    PlantMaterial {
        base: StandardMaterial { perceptual_roughness: 0.9, reflectance: 0.3, ..default() },
        extension: PlantExtension { frame: FRAME_PARAMS, habit: Vec4::new(sway, spread, light, round) },
    }
}

/// Tiles from the middle of the world out to the last far tree.
const FARTHEST: f32 = (PLAY / 2 + APRON) as f32 + 72.0;

/// View sizes at which plants lose leaves.
const MIDDLING: f32 = 21.0;
const FAR: f32 = 42.0;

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
    let models = Plant::ALL.map(|plant| {
        plant.body().map(|full| PlantLevels::of(full, plant.budget(), plant.dense(), meshes))
    });
    let tree = materials.add(tree_material());
    let brush = materials.add(material(1.5, 0.30, 1.5, 0.45));
    let stone = materials.add(material(0.0, 0.18, 1.0, 0.0));
    let mut grid = Growth::default();
    let fields = field.fields();
    for p in placed(field, taken) {
        let Some(levels) = &models[p.plant as usize] else { continue };
        let growth = p.plant.growth();
        let scale = p.scale * growth.scale;
        let (settle, sink, material) = match growth.habit {
            Habit::Tree => (0.1, 0.03, &tree),
            Habit::Brush => (0.35, 0.01, &brush),
            Habit::Stone => (0.85, 0.05, &stone),
        };
        let normal = bed_normal_at(field, p.at.x, p.at.y);
        let transform = Transform::from_xyz(p.at.x, bed_height_at(field, p.at.x, p.at.y) - sink * scale, p.at.y)
            .with_rotation(
                Quat::from_rotation_arc(Vec3::Y, Vec3::Y.lerp(normal, settle).normalize()) * Quat::from_rotation_y(p.turn),
            )
            .with_scale(Vec3::splat(scale));
        let drawn = commands
            .spawn((
                Mesh3d(levels.views[2].clone()),
                levels.clone(),
                MeshMaterial3d(material.clone()),
                transform,
                NotShadowCaster,
                NoCpuCulling,
                MatchScoped,
            ))
            .id();
        let mut standing = vec![drawn];
        if p.plant.casts() {
            let mut shadow = commands.spawn((shadow_of(levels, material, transform), MatchScoped));
            if growth.habit != Habit::Tree {
                shadow.insert((LowShadow, Visibility::Hidden));
            }
            standing.push(shadow.id());
        }
        if growth.habit == Habit::Tree {
            for (at, lift) in beyond::double(fields, p.at).into_iter().filter(|(at, _)| (at - PLAY as f32 * 0.5).abs().max_element() < FARTHEST) {
                let far = transform.with_translation(Vec3::new(at.x, transform.translation.y + lift, at.y));
                commands.spawn((
                    Mesh3d(levels.views[2].clone()),
                    levels.clone(),
                    MeshMaterial3d(material.clone()),
                    far,
                    NotShadowCaster,
                    NoCpuCulling,
                    MatchScoped,
                ));
            }
        }
        let (x, z) = (p.at.x.floor() as i32, p.at.y.floor() as i32);
        if (0..PLAY as i32).contains(&x) && (0..PLAY as i32).contains(&z) {
            let grown = grid.0.entry((x, z)).or_default();
            if growth.habit == Habit::Tree { &mut grown.trees } else { &mut grown.low }.extend(standing);
        }
    }
    grid
}

fn choose_level(
    camera: Res<CameraState>,
    mut shown: Local<Option<usize>>,
    mut plants: ParamSet<(
        Query<(&PlantLevels, &mut Mesh3d), Added<PlantLevels>>,
        Query<(&PlantLevels, &mut Mesh3d)>,
    )>,
    mut low: Query<(&mut Visibility, Ref<LowShadow>)>,
) {
    let level = usize::from(camera.view_size > MIDDLING) + usize::from(camera.view_size > FAR);
    let moved = *shown != Some(level);
    *shown = Some(level);
    let low_shadows = if level == 2 { Visibility::Hidden } else { Visibility::Inherited };
    for (mut visibility, shadow) in &mut low {
        if moved || shadow.is_added() {
            visibility.set_if_neq(low_shadows);
        }
    }
    if moved {
        for (levels, mut mesh) in &mut plants.p1() {
            mesh.set_if_neq(Mesh3d(levels.views[level].clone()));
        }
    } else {
        for (levels, mut mesh) in &mut plants.p0() {
            mesh.set_if_neq(Mesh3d(levels.views[level].clone()));
        }
    }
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
                assert!(p.at.distance(seat) >= CLEARING);
            }
        }
    }

    #[test]
    fn every_plant_keeps_near_its_budget() {
        let mut meshes = Assets::<Mesh>::default();
        for plant in Plant::ALL {
            let levels = PlantLevels::of(plant.body().unwrap(), plant.budget(), plant.dense(), &mut meshes);
            let [_, middling, far] = &levels.views;
            for (mesh, budget) in [middling, far, &levels.shadows[0]].into_iter().zip(plant.budget()) {
                let spent = meshes.get(mesh).unwrap().indices().unwrap().len() / 3;
                assert!(spent <= budget * 3 / 2 + 180, "{plant:?} spends {spent} triangles of {budget}");
            }
        }
    }

    #[test]
    fn every_plant_has_its_model_baked() {
        for (i, plant) in Plant::ALL.into_iter().enumerate() {
            assert_eq!(plant as usize, i);
            assert!(baked(plant.growth().model).is_some(), "{plant:?}");
        }
    }
}
