//! Trees, bushes and stones, placed from what kind of country a tile is.

use std::collections::{HashMap, HashSet};

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::models::baked;
use super::thin::{thinned, trimmed};
use crate::camera::CameraState;
use crate::render::core::frame::FRAME_PARAMS;
use crate::render::core::sim_source::{APRON, GroundKind, PLAY, TILES, WorldFields};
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
    pub const ALL: [Self; 17] = [
        Oak, TallOak, Conifer, Olive, DatePalm, Pine, Acacia, Sapling, Shrub, Fern, Reeds, DuneGrass, Tussock, Deadfall,
        Rock, Boulder, Pebbles,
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
        }
    }

    fn budget(self) -> [usize; 3] {
        match (self, self.growth().habit) {
            // Every frond of a palm is part of its outline.
            (DatePalm, _) => [4500, 1300, 1300],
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
        G::OakWood => &[(Oak, 0.17), (TallOak, 0.13), (Shrub, 0.12), (Fern, 0.14), (Sapling, 0.05), (Deadfall, 0.012)],
        G::PineWood => &[(Conifer, 0.15), (Pine, 0.20), (Fern, 0.07), (Rock, 0.03), (Deadfall, 0.012)],
        G::CedarWood => &[(Conifer, 0.26), (TallOak, 0.03), (Fern, 0.08), (Boulder, 0.015), (Deadfall, 0.012)],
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

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub plant: Plant,
    pub at: Vec2,
    pub scale: f32,
    pub turn: f32,
}

pub fn draw(x: i32, z: i32, salt: u32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9e37_79b1) ^ (z as u32).wrapping_mul(0x85eb_ca77) ^ salt.wrapping_mul(0xc2b2_ae3d);
    v = (v ^ (v >> 15)).wrapping_mul(0x2c1b_3c6d);
    v = (v ^ (v >> 12)).wrapping_mul(0x297a_2d39);
    (v ^ (v >> 15)) as f32 / u32::MAX as f32
}

/// Open ground kept around every home, so a town is never founded in a thicket.
const CLEARING: f32 = 6.5;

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
            if tree && fields.seats.iter().any(|seat| seat.distance(at) < CLEARING) {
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
        for (k, (plant, chance)) in stock(kind).iter().enumerate() {
            let k = k as u32 + 1;
            if draw(x, z, salt ^ (k * 131)) < chance * clump {
                let at = Vec2::new(x as f32 + draw(x, z, salt ^ (k * 7 + 1)), z as f32 + draw(x, z, salt ^ (k * 7 + 2)));
                put(*plant, at, 0.72 + draw(x, z, salt ^ (k * 7 + 3)) * 0.5, k);
            }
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
    shadow: Handle<Mesh>,
}

/// Triangles a plant may spend in middling views, in far ones and on its
/// shadow in either.
pub const TREE_BUDGET: [usize; 3] = [4500, 1000, 600];
const BRUSH_BUDGET: [usize; 3] = [900, 180, 180];

impl PlantLevels {
    pub fn of(full: Mesh, budget: [usize; 3], meshes: &mut Assets<Mesh>) -> Self {
        let [middling, far, shadow] = budget.map(|triangles| thinned(&full, triangles));
        Self { views: [full, middling, far].map(|mesh| meshes.add(mesh)), shadow: meshes.add(shadow) }
    }
}

/// The body that stands in for a plant where the sun looks.
pub fn shadow_of(plant: &PlantLevels, material: &Handle<PlantMaterial>, transform: Transform) -> impl Bundle + use<> {
    let shadow = plant.shadow.clone();
    (
        Mesh3d(shadow.clone()),
        PlantLevels { views: [plant.views[1].clone(), shadow.clone(), shadow.clone()], shadow },
        MeshMaterial3d(material.clone()),
        transform,
        RenderLayers::layer(SHADOW_STAND_INS),
    )
}

/// What grows, by tile, so that it can be cleared from under a building.
#[derive(Resource, Default)]
pub struct Growth(HashMap<(i32, i32), Vec<Entity>>);

/// Tiles somebody has built on. What grew there is gone for good.
#[derive(Resource, Default, PartialEq, Eq)]
pub struct BuiltOver(pub HashSet<(i32, i32)>);

fn grub_out(mut commands: Commands, built: Res<BuiltOver>, mut growth: ResMut<Growth>) {
    for tile in &built.0 {
        for plant in growth.0.remove(tile).into_iter().flatten() {
            commands.entity(plant).despawn();
        }
    }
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

/// View sizes at which plants lose leaves.
const MIDDLING: f32 = 21.0;
const FAR: f32 = 42.0;

pub struct PlantPlugin;

impl Plugin for PlantPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "plant.wesl");
        app.init_resource::<Growth>()
            .init_resource::<BuiltOver>()
            .add_plugins(MaterialPlugin::<PlantMaterial>::default())
            .add_systems(
                Update,
                (super::timber::grow, choose_level, grub_out.run_if(resource_changed::<BuiltOver>))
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
        let growth = plant.growth();
        baked(growth.model).map(|full| PlantLevels::of(trimmed(full), plant.budget(), meshes))
    });
    let tree = materials.add(tree_material());
    let brush = materials.add(material(1.5, 0.30, 1.5, 0.45));
    let stone = materials.add(material(0.0, 0.18, 1.0, 0.0));
    let mut grid = Growth::default();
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
                MatchScoped,
            ))
            .id();
        let mut standing = vec![drawn];
        if p.plant.casts() {
            let mut shadow = commands.spawn((shadow_of(levels, material, transform), MatchScoped));
            if growth.habit != Habit::Tree {
                shadow.insert(LowShadow);
            }
            standing.push(shadow.id());
        }
        let (x, z) = (p.at.x.floor() as i32, p.at.y.floor() as i32);
        if (0..PLAY as i32).contains(&x) && (0..PLAY as i32).contains(&z) {
            grid.0.entry((x, z)).or_default().extend(standing);
        }
    }
    grid
}

fn choose_level(
    camera: Res<CameraState>,
    mut shown: Local<Option<usize>>,
    mut plants: Query<(Ref<PlantLevels>, &mut Mesh3d)>,
    mut low: Query<&mut Visibility, With<LowShadow>>,
) {
    let level = usize::from(camera.view_size > MIDDLING) + usize::from(camera.view_size > FAR);
    let moved = *shown != Some(level);
    *shown = Some(level);
    if moved {
        for mut visibility in &mut low {
            *visibility = if level == 2 { Visibility::Hidden } else { Visibility::Inherited };
        }
    }
    for (levels, mut mesh) in &mut plants {
        if moved || levels.is_added() {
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
            let levels = PlantLevels::of(trimmed(baked(plant.growth().model).unwrap()), plant.budget(), &mut meshes);
            let [_, middling, far] = &levels.views;
            for (mesh, budget) in [middling, far, &levels.shadow].into_iter().zip(plant.budget()) {
                let spent = meshes.get(mesh).unwrap().indices().unwrap().len() / 3;
                assert!(spent <= budget * 3 / 2, "{plant:?} spends {spent} triangles of {budget}");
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
