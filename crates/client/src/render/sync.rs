//! Turns the simulation's rows into the plain descriptions in
//! [`super::actors::scene`]. This is the only place the two meet; nothing here
//! draws, and nothing that draws reads a row.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use saladin_protocol::{
    Building, Crop, FieldOf, GameId, ORDER_ATTACK, ORDER_ATTACK_MOVE, Owner, Player, Pos, ResourceNode, ShotEvents, Tick,
    Unit, WorldConfig,
};
use saladin_sim::rng::mix_seed;
use saladin_sim::{
    ArmorClass, Biome, BuildingKind, FARM_RIPE_GRACE, Faction, Fx, GatherState, PLAYER_COLORS, ResourceType,
    UnitKind, UnitRole, WORLD_SIZE, building_def, effective_building_def, footprint_tiles, hash2, is_passable, is_sailable,
    sample_terrain, unit_def, water_surface_at,
};

use super::actors::catalogue::CATALOGUE;
use super::actors::figures::seed;
use super::actors::props::Wilds;
use super::actors::scene::*;
use crate::environment::{self, Flock};
use crate::selection::{SelectedBuilding, Selection};
use crate::terrain::{HeightField, bed_height_at, height_at, normal_at};

const TICK: f32 = 0.05;
/// Combat thinks once every this many ticks.
const COMBAT_TICKS: u64 = 4;
const NEUTRAL: u32 = 0x9C958A;
const WORK_AREA: u32 = 0xE8C46A;
/// How long a ruin lies before the ground is clear again.
const RUIN_TICKS: u64 = 600;
const STAGGER_TICKS: u64 = 7;

/// Ids the renderer needs for things the simulation keeps in one row, held
/// clear of the simulation's own small, sequential ones.
const EXTRA: u32 = 56;
const RALLY: u64 = 1 << 62;
const CARCASS: u64 = 1 << 61;

/// The row a drawn thing belongs to, or zero, which no row has, for what
/// belongs to the map alone.
pub fn row_of(id: ActorId) -> u64 {
    if id >= environment::FIRST { 0 } else { id & ((1 << EXTRA) - 1) }
}

/// Tiles under a building, which growth keeps off.
#[derive(Resource, Default)]
pub struct OccupiedTiles(pub std::collections::HashSet<i32>);

pub fn rebuild_occupancy(mut occupied: ResMut<OccupiedTiles>, buildings: Query<(&Pos, &Building)>) {
    occupied.0.clear();
    for (pos, building) in &buildings {
        for tile in footprint_tiles(building_def(building.kind).footprint, pos.pos.x, pos.pos.y) {
            occupied.0.insert(tile.ty * WORLD_SIZE + tile.tx);
        }
    }
}

#[derive(Clone, Copy)]
struct Man {
    hp: i32,
    cooldown: i32,
    reels_until: u64,
}

#[derive(Clone, Copy)]
struct Ruin {
    draw: StructureDraw,
    until: u64,
}

/// What one description has to remember about the last.
#[derive(Resource, Default)]
pub struct SyncMemory {
    tick: Option<u64>,
    men: HashMap<u64, Man>,
    standing: HashMap<u64, StructureDraw>,
    ruins: Vec<Ruin>,
    deposits: HashMap<u64, PropDraw>,
    crops: HashMap<u64, usize>,
}

#[derive(SystemParam)]
pub struct SimRows<'w, 's> {
    players: Query<'w, 's, &'static Player>,
    units: Query<'w, 's, (&'static GameId, &'static Pos, &'static Unit, Option<&'static Owner>)>,
    buildings: Query<'w, 's, (&'static GameId, &'static Pos, &'static Building, Option<&'static Owner>)>,
    nodes: Query<
        'w,
        's,
        (&'static GameId, &'static Pos, &'static ResourceNode, Option<&'static FieldOf>, Option<&'static Crop>),
    >,
}

fn flat(pos: &Pos) -> Vec2 {
    Vec2::new(pos.pos.x.to_num(), pos.pos.y.to_num())
}

fn tile(at: Vec2) -> (i32, i32) {
    (at.x.floor() as i32, at.y.floor() as i32)
}

fn side(faction: Faction) -> Side {
    match faction {
        Faction::Ayyubid => Side::Ayyubid,
        Faction::Crusader => Side::Crusader,
    }
}

fn yaw_toward(way: Vec2) -> f32 {
    way.x.atan2(way.y)
}

/// The simulation counts sixteenths of a turn from +x; a figure faces +z.
pub fn heading_yaw(heading: u8) -> f32 {
    use std::f32::consts::{FRAC_PI_2, TAU};
    FRAC_PI_2 - (heading % saladin_sim::HEADINGS as u8) as f32 * TAU / saladin_sim::HEADINGS as f32
}

/// Where a hull floats.
pub fn float_y(field: &HeightField, world: u64, x: f32, z: f32) -> f32 {
    let ground = height_at(field, x, z);
    water_surface_at(world, Fx::from_num(x), Fx::from_num(z)).map_or(ground, |level| ground.min(level.to_num::<f32>()))
}

pub fn figure_look(kind: UnitKind, faction: Faction) -> FigureLook {
    match kind {
        UnitKind::Peasant => FigureLook::Settler,
        UnitKind::Spearman => FigureLook::SpearGuard,
        UnitKind::Archer => FigureLook::Archer,
        UnitKind::Knight => FigureLook::Knight,
        UnitKind::HorseArcher if faction == Faction::Crusader => FigureLook::Turcopole,
        UnitKind::HorseArcher => FigureLook::Turkmen,
        UnitKind::Mamluk => FigureLook::Mamluk,
        UnitKind::Crossbowman => FigureLook::Crossbowman,
        UnitKind::Ram => FigureLook::Ram,
        UnitKind::Mangonel => FigureLook::Mangonel,
        UnitKind::Imam | UnitKind::Chaplain => FigureLook::Priest,
        UnitKind::Sergeant => FigureLook::Sergeant,
        UnitKind::Naffatun => FigureLook::Naffatun,
        UnitKind::FishingSkiff => FigureLook::Skiff,
        UnitKind::Barge => FigureLook::Barge,
    }
}

pub fn structure_look(kind: BuildingKind) -> StructureLook {
    match kind {
        BuildingKind::Keep => StructureLook::Keep,
        BuildingKind::Barracks => StructureLook::Barracks,
        BuildingKind::Tower => StructureLook::Tower,
        BuildingKind::Wall => StructureLook::Wall,
        BuildingKind::Gatehouse => StructureLook::Gatehouse,
        BuildingKind::House => StructureLook::House,
        BuildingKind::Stable => StructureLook::Stable,
        BuildingKind::Blacksmith => StructureLook::Smithy,
        BuildingKind::Market => StructureLook::Market,
        BuildingKind::Granary => StructureLook::Granary,
        BuildingKind::FishingHut => StructureLook::Fishery,
        BuildingKind::SiegeWorkshop => StructureLook::Workshop,
        BuildingKind::Watchtower => StructureLook::Watchtower,
        BuildingKind::Farm => StructureLook::Farm,
        BuildingKind::Storehouse => StructureLook::Store,
        BuildingKind::Mosque => StructureLook::Shrine,
        BuildingKind::Harbour => StructureLook::Harbour,
    }
}

/// Whether a building wears its owner's trade on its sleeve only while it has
/// an order to fill.
fn trains(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Barracks | BuildingKind::Stable | BuildingKind::SiegeWorkshop | BuildingKind::Harbour
    )
}

/// Stone does not burn; what stands on timber and thatch does once it is
/// nearly down.
fn blaze(kind: BuildingKind, health: f32) -> f32 {
    if matches!(kind, BuildingKind::Wall | BuildingKind::Tower | BuildingKind::Gatehouse) {
        return 0.0;
    }
    let fuel = if kind == BuildingKind::Keep { 0.5 } else { 1.0 };
    fuel * ((0.42 - health) / 0.42).clamp(0.0, 1.0)
}

fn activity(unit: &Unit, plots: &HashSet<u64>, id: u64, threatened: bool) -> Activity {
    let def = unit_def(unit.kind);
    let still = !unit.has_target;
    if unit.routing {
        return Activity::Rout;
    }
    let hunting = unit.attack_target != 0 || unit.order == ORDER_ATTACK || unit.order == ORDER_ATTACK_MOVE;
    if def.charge_mult > Fx::ONE && unit.charge_cd == 0 && !still && hunting {
        return Activity::Charge;
    }
    if unit.attack_target != 0 && still && def.attack > 0 {
        return Activity::Fight;
    }
    match unit.gather_state {
        GatherState::Harvesting if still && !def.afloat() => {
            return match unit.carry_type {
                ResourceType::Wood => Activity::Chop,
                ResourceType::Stone | ResourceType::Gold => Activity::Dig,
                ResourceType::Food => Activity::Reap,
            };
        }
        GatherState::Constructing if still => {
            return match () {
                () if plots.contains(&unit.job_site) => Activity::Reap,
                () if id % 2 == 0 => Activity::Build,
                () => Activity::Hammer,
            };
        }
        _ => {}
    }
    if still && threatened && def.brace {
        return Activity::Brace;
    }
    Activity::Idle
}

fn load(unit: &Unit, sown: &HashSet<u64>) -> Option<Good> {
    (unit.carrying > 0 && !unit_def(unit.kind).afloat()).then_some(match unit.carry_type {
        ResourceType::Wood => Good::Wood,
        ResourceType::Stone => Good::Stone,
        ResourceType::Gold => Good::Gold,
        ResourceType::Food if sown.contains(&unit.target_node) => Good::Grain,
        ResourceType::Food => Good::Food,
    })
}

/// The blow lands as the cooldown is set anew, so the cooldown is what is
/// left of the swing.
fn beat(unit: &Unit, tick: u64) -> Option<Beat> {
    let ticks = unit_def(unit.kind).attack_ticks;
    if ticks <= 0 {
        return None;
    }
    let step = TICK * COMBAT_TICKS as f32;
    let seconds = ticks as f32 * step;
    let left = unit.attack_cd as f32 * step - (tick % COMBAT_TICKS) as f32 * TICK;
    Some(Beat { phase: (1.0 - left / seconds).clamp(0.0, 1.0).fract(), seconds })
}

/// Which neighbours a wall runs on to. A corner link is drawn only where no
/// straight one already closes the gap.
fn links(at: (i32, i32), joins: &HashSet<(i32, i32)>) -> u8 {
    const AROUND: [(i32, i32); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];
    let there = |bit: usize| {
        let (x, z) = AROUND[bit % 8];
        joins.contains(&(at.0 + x, at.1 + z))
    };
    (0..8)
        .filter(|&bit| there(bit) && (bit % 2 == 0 || (!there(bit + 7) && !there(bit + 1))))
        .fold(0, |mask, bit| mask | 1 << bit)
}

const CROP_STAGES: [&str; 5] = ["crop_stubble", "crop_shoots", "crop_green", "crop_ripe", "crop_lodged"];
const RIPE: usize = 3;
const LODGED: usize = 4;

/// Which stage a field wears. `before` widens each border, so a crop resting
/// on one does not flicker.
fn crop_stage(grown: f32, crop: Crop, before: usize) -> usize {
    if crop.standing > FARM_RIPE_GRACE {
        return LODGED;
    }
    if crop.ripe {
        return RIPE;
    }
    [0.06, 0.34, 0.72].iter().enumerate().filter(|(i, edge)| grown >= **edge + if before > *i { -0.04 } else { 0.04 }).count()
}

fn crop_rise(stage: usize, grown: f32) -> f32 {
    match stage {
        1 => 0.55 + 0.45 * (grown / 0.38).clamp(0.0, 1.0),
        2 => 0.6 + 0.4 * ((grown - 0.3) / 0.46).clamp(0.0, 1.0),
        LODGED => 0.45 + 0.55 * grown,
        _ => 1.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Find {
    Prop(&'static str),
    Herd(FigureLook),
}

/// What a deposit looks like in the country it lies in.
fn find(kind: ResourceType, biome: Biome, roll: usize) -> Find {
    const BROAD: &str = "tree_broadleaf";
    const TALL: &str = "tree_broadleaf_tall";
    const CONIFER: &str = "tree_conifer";
    const OLIVE: &str = "tree_olive";
    const DEER: Find = Find::Herd(FigureLook::Deer);
    const BOAR: Find = Find::Herd(FigureLook::Boar);
    const BERRY: Find = Find::Prop("food_berry");
    let of = |names: &[&'static str]| Find::Prop(names[roll % names.len()]);
    match kind {
        ResourceType::Wood => match biome {
            Biome::Oasis => Find::Prop("tree_palm"),
            Biome::Pine | Biome::Alpine => of(&[CONIFER, CONIFER, TALL, CONIFER]),
            Biome::OliveGrove | Biome::Scrub => of(&[OLIVE, OLIVE, BROAD]),
            Biome::Savanna => of(&[OLIVE, BROAD, OLIVE]),
            Biome::Marsh => of(&[BROAD, TALL]),
            Biome::Steppe | Biome::Desert | Biome::Dunes | Biome::Sand | Biome::Hills | Biome::Hammada | Biome::Wadi => {
                Find::Prop(OLIVE)
            }
            _ => of(&[BROAD, TALL, BROAD, CONIFER]),
        },
        ResourceType::Food => match biome {
            Biome::Forest | Biome::Pine => [BOAR, BERRY, BOAR, DEER][roll % 4],
            Biome::Oasis => [BERRY, DEER][roll % 2],
            Biome::Scrub => [BERRY, BERRY, DEER][roll % 3],
            Biome::Marsh => [BOAR, BERRY][roll % 2],
            Biome::Savanna => [DEER, DEER, DEER, BOAR][roll % 4],
            _ => [DEER, DEER, BOAR, BERRY][roll % 4],
        },
        ResourceType::Stone => of(&["stone_a", "stone_b", "stone_c"]),
        ResourceType::Gold => of(&["gold_a", "gold_b"]),
    }
}

/// How far game strays from where it is hunted; a gatherer can reach that far.
const ROAM: f32 = 1.15;
const SPELL: f32 = 10.0;
const AMBLE: f32 = 0.45;

/// Where a beast is at a moment, a pure function of the clock: it wanders out
/// from its patch to somewhere clear, grazes, and wanders home. Every leg runs
/// through the middle, so none can cross ground that was not checked.
fn amble(id: ActorId, home: Vec2, clock: f32, clear: impl Fn(Vec2) -> bool) -> (Vec2, f32, bool) {
    let own = clock / SPELL + seed(id, 21) * 40.0;
    let spell = own.floor();
    let spot = |n: f32| {
        if n as i64 % 2 == 0 {
            return home;
        }
        let round = seed(id, n as u64 * 2 + 30) * std::f32::consts::TAU;
        let away = Vec2::new(round.sin(), round.cos()) * ROAM * (0.45 + 0.55 * seed(id, n as u64 * 2 + 31));
        if clear(home + away) { home + away } else { home }
    };
    let (from, to) = (spot(spell - 1.0), spot(spell));
    let leg = to - from;
    let gone = own.fract() * SPELL * AMBLE;
    let walking = gone < leg.length();
    let at = if walking { from + leg.normalize_or_zero() * gone } else { to };
    let facing = if leg.length() > 0.05 { yaw_toward(leg) } else { seed(id, spell as u64 + 7) * std::f32::consts::TAU };
    (at, facing, walking)
}

/// One pass over the simulation's rows.
struct Describer<'a> {
    world: u64,
    tick: u64,
    field: &'a HeightField,
    occupied: &'a OccupiedTiles,
    selection: &'a Selection,
    players: HashMap<u64, (Livery, Faction, u64)>,
    places: HashMap<u64, Vec2>,
    /// Ground sown, and the farms it belongs to.
    sown: HashSet<u64>,
    plots: HashSet<u64>,
    memory: &'a mut SyncMemory,
    scene: &'a mut ActorScene,
}

impl Describer<'_> {
    fn livery(&self, owner: Option<&Owner>) -> (Livery, Faction, u64) {
        owner.and_then(|o| self.players.get(&o.0)).copied().unwrap_or((
            Livery { side: Side::Ayyubid, colour: NEUTRAL },
            Faction::Ayyubid,
            0,
        ))
    }

    fn ground(&self, at: Vec2) -> Vec3 {
        Vec3::new(at.x, bed_height_at(self.field, at.x, at.y), at.y)
    }

    fn burst(&mut self, look: BurstLook, at: Vec3, toward: Vec3, force: f32) {
        self.scene.bursts.push(BurstDraw { look, at, toward, force });
    }

    fn units(&mut self, rows: &SimRows) {
        // Coarse squares each side's fighting men stand in, to tell a guard
        // from a man expecting company.
        const SQUARE: f32 = 7.0;
        let square = |at: Vec2| ((at.x / SQUARE) as i32, (at.y / SQUARE) as i32);
        let mut hosts: HashSet<((i32, i32), u64)> = HashSet::default();
        for (_, pos, unit, owner) in &rows.units {
            if unit.garrisoned_in == 0 && unit_def(unit.kind).attack > 0 {
                hosts.insert((square(flat(pos)), owner.map_or(0, |o| o.0)));
            }
        }
        let owners: HashSet<u64> = hosts.iter().map(|h| h.1).collect();
        let mut men = HashMap::with_capacity(self.memory.men.len());
        for (id, pos, unit, owner) in &rows.units {
            if unit.garrisoned_in != 0 {
                continue;
            }
            let def = unit_def(unit.kind);
            let at = flat(pos);
            let (mut livery, faction, _) = self.livery(owner);
            livery.side = match unit.kind {
                UnitKind::Imam => Side::Ayyubid,
                UnitKind::Chaplain => Side::Crusader,
                _ => livery.side,
            };
            let mut foot = self.ground(at);
            if def.afloat() {
                foot.y = float_y(self.field, self.world, at.x, at.y);
            }
            let mine = owner.map_or(0, |o| o.0);
            let threatened = def.brace && !unit.has_target && {
                let (x, z) = square(at);
                (-1..=1).any(|dx| {
                    (-1..=1).any(|dz| owners.iter().any(|o| *o != mine && hosts.contains(&((x + dx, z + dz), *o))))
                })
            };
            let mut draw = FigureDraw::new(id.0, figure_look(unit.kind, faction), livery, foot, heading_yaw(unit.heading));
            draw.up = normal_at(self.field, at.x, at.y);
            draw.activity = activity(unit, &self.plots, id.0, threatened);
            draw.load = load(unit, &self.sown);
            draw.health = (unit.hp as f32 / def.max_hp.max(1) as f32).clamp(0.0, 1.0);
            draw.selected = self.selection.contains(&id.0);
            if draw.activity == Activity::Fight {
                draw.beat = beat(unit, self.tick);
            }
            let subject = match draw.activity {
                Activity::Fight => unit.attack_target,
                Activity::Build | Activity::Hammer => unit.job_site,
                Activity::Chop | Activity::Dig => unit.target_node,
                _ => 0,
            };
            if let Some(target) = self.places.get(&subject)
                && target.distance_squared(at) > 0.01
            {
                draw.facing = yaw_toward(*target - at);
            }
            let before = self.memory.men.get(&id.0).copied();
            let mut man = Man { hp: unit.hp, cooldown: unit.attack_cd, reels_until: before.map_or(0, |b| b.reels_until) };
            if let Some(before) = before {
                if unit.hp < before.hp && def.role != UnitRole::Boat {
                    let armoured = matches!(def.armor_class, ArmorClass::Mail | ArmorClass::Stone);
                    let look = match def.role {
                        UnitRole::Siege => BurstLook::Chips,
                        _ if armoured && (unit.hp + unit.attack_cd) % 2 == 0 => BurstLook::Sparks,
                        _ => BurstLook::Blood,
                    };
                    self.burst(look, foot + Vec3::Y * 0.6, Vec3::Y, 0.7);
                    man.reels_until = self.tick + STAGGER_TICKS;
                }
                if unit.attack_cd > before.cooldown && draw.activity == Activity::Fight {
                    self.blow(unit, &draw);
                }
            }
            if self.tick < man.reels_until && draw.activity == Activity::Idle && !unit.has_target {
                draw.activity = Activity::Stagger;
            }
            men.insert(id.0, man);
            self.scene.figures.push(draw);
        }
        let living: HashSet<u64> = rows.units.iter().map(|row| row.0.0).collect();
        self.scene.fallen.extend(self.memory.men.keys().filter(|id| !living.contains(*id)));
        self.memory.men = men;
    }

    /// The moment a weapon that throws nothing comes down.
    fn blow(&mut self, unit: &Unit, draw: &FigureDraw) {
        let Some(target) = self.places.get(&unit.attack_target).copied() else { return };
        let there = self.ground(target) + Vec3::Y * 0.5;
        let short = there + (draw.at - there).normalize_or_zero() * 0.45;
        match unit.kind {
            UnitKind::Naffatun => {
                let from = draw.at + Vec3::Y * 0.85;
                self.scene.shots.push(ShotDraw { look: ShotLook::FirePot, from, to: there, seconds: 0.35 });
            }
            UnitKind::Ram => {
                self.burst(BurstLook::Debris, short, draw.at - there, 2.0);
                self.burst(BurstLook::Dust, short, draw.at - there, 2.0);
            }
            _ => {}
        }
    }

    fn structures(&mut self, rows: &SimRows) {
        let mut joins: HashSet<(i32, i32)> = HashSet::default();
        for (_, pos, building, _) in &rows.buildings {
            if matches!(
                building.kind,
                BuildingKind::Wall
                    | BuildingKind::Gatehouse
                    | BuildingKind::Tower
                    | BuildingKind::Watchtower
                    | BuildingKind::Keep
            ) {
                let tiles = footprint_tiles(building_def(building.kind).footprint, pos.pos.x, pos.pos.y);
                joins.extend(tiles.into_iter().map(|t| (t.tx, t.ty)));
            }
        }
        let mut standing = HashMap::with_capacity(self.memory.standing.len());
        for (id, pos, building, owner) in &rows.buildings {
            let at = flat(pos);
            let (livery, _, techs) = self.livery(owner);
            let kind = building.kind;
            let wall = kind == BuildingKind::Wall;
            let facing = if wall { 0.0 } else { pos.facing.to_num() };
            let mut draw = StructureDraw::new(id.0, structure_look(kind), livery, self.ground(at), facing);
            draw.selected = self.selection.building == Some(id.0);
            if building.complete() {
                let whole = effective_building_def(kind, techs).max_hp.max(1);
                draw.health = (building.hp as f32 / whole as f32).clamp(0.0, 1.0);
                draw.fire = blaze(kind, draw.health);
                draw.busy = !trains(kind) || building.queue_len > 0;
            } else {
                draw.stage = Stage::Rising(building.work.to_num::<f32>().clamp(0.02, 1.0));
            }
            if wall {
                draw.links = links(tile(at), &joins);
            }
            if kind == BuildingKind::Gatehouse {
                draw.open = rows.units.iter().any(|(_, unit_pos, unit, unit_owner)| {
                    unit.garrisoned_in == 0
                        && unit_owner.map(|o| o.0) == owner.map(|o| o.0)
                        && flat(unit_pos).distance_squared(at) < 2.1 * 2.1
                });
            }
            standing.insert(id.0, draw);
            self.scene.structures.push(draw);
        }
        for (id, draw) in std::mem::replace(&mut self.memory.standing, standing) {
            if self.memory.standing.contains_key(&id) {
                continue;
            }
            let size = CATALOGUE.structure(draw.look).size;
            self.burst(BurstLook::Dust, draw.at + Vec3::Y * 0.3, Vec3::Y, 5.0 * size);
            if draw.stage == Stage::Standing {
                self.burst(BurstLook::Debris, draw.at + Vec3::Y * 0.8, Vec3::Y, 5.0 * size);
                let draw = StructureDraw { stage: Stage::Rubble, selected: false, fire: 0.0, busy: false, ..draw };
                self.memory.ruins.push(Ruin { draw, until: self.tick + RUIN_TICKS });
            }
        }
        let (tick, occupied) = (self.tick, self.occupied);
        self.memory.ruins.retain(|ruin| {
            let (x, z) = tile(ruin.draw.at.xz());
            ruin.until > tick && !occupied.0.contains(&(z * WORLD_SIZE + x))
        });
        // What was alight when it fell smoulders on.
        for n in 0..self.memory.ruins.len() {
            let Ruin { draw, until } = self.memory.ruins[n];
            if draw.health < 0.42 && until > tick + RUIN_TICKS / 2 && (tick + draw.id) % 16 == 0 {
                self.burst(BurstLook::Smoke, draw.at + Vec3::Y * 0.4, Vec3::Y, 2.0);
            }
        }
        self.scene.structures.extend(self.memory.ruins.iter().map(|ruin| ruin.draw));
    }

    fn deposits(&mut self, rows: &SimRows) {
        let hunted: HashSet<u64> =
            rows.units.iter().filter(|row| row.2.gather_state != GatherState::Idle).map(|row| row.2.target_node).collect();
        let mut present = HashSet::with_capacity(self.memory.deposits.len());
        for (id, pos, node, plot, crop) in &rows.nodes {
            let at = flat(pos);
            let share = (node.remaining as f32 / node.cap.max(1) as f32).clamp(0.0, 1.0);
            if let Some(plot) = plot {
                self.crop(id.0, plot.0, at, share, crop.copied().unwrap_or_default(), rows);
                continue;
            }
            present.insert(id.0);
            let (x, z) = tile(at);
            let salt = |salt: u32| hash2(x, z, u64::from(mix_seed(self.world as u32, salt))).to_num::<f32>();
            let afloat = node.res_type == ResourceType::Food && is_sailable(self.world, x, z);
            let biome = || sample_terrain(self.world, pos.pos.x, pos.pos.y).biome;
            let known = self.memory.deposits.get(&id.0).copied();
            if known.is_none() && !afloat {
                let roll = (salt(0x3B17) * 997.0) as usize;
                if let Find::Herd(look) = find(node.res_type, biome(), roll) {
                    self.herd(id.0, look, at, share, hunted.contains(&id.0));
                    continue;
                }
            }
            let base = known.unwrap_or_else(|| {
                let yaw = Quat::from_rotation_y(salt(0x7071) * std::f32::consts::TAU);
                let mineral = matches!(node.res_type, ResourceType::Stone | ResourceType::Gold);
                let look = match find(node.res_type, biome(), (salt(0x3B17) * 997.0) as usize) {
                    _ if afloat && biome() == Biome::DeepWater => "fish_shoal",
                    _ if afloat => "fish_school",
                    Find::Prop(look) => look,
                    Find::Herd(_) => "food_berry",
                };
                let mut foot = self.ground(at);
                let mut turn = yaw;
                if afloat {
                    foot.y = float_y(self.field, self.world, at.x, at.y);
                } else if mineral {
                    // Outcrops settle into a slope rather than perch on it.
                    let lean = Vec3::Y.lerp(normal_at(self.field, at.x, at.y), 0.75).normalize();
                    turn = Quat::from_rotation_arc(Vec3::Y, lean) * yaw;
                    foot.y -= 0.04;
                }
                let spread = if node.res_type == ResourceType::Wood { 0.45 } else { 0.18 };
                let girth = 1.0 + (salt(0x5231) - 0.5) * spread * 1.2;
                let tall = 1.0 + (salt(0x5117) - 0.5) * spread * 2.0;
                let warm = (salt(0x61C3) - 0.5) * if node.res_type == ResourceType::Wood { 0.22 } else { 0.08 };
                let tint = Vec3::new(1.0 + warm, 1.0 + warm * 0.3, 1.0 - warm * 0.5);
                PropDraw { id: id.0, look, at: foot, turn, scale: Vec3::new(girth, tall, girth), tint }
            });
            self.memory.deposits.insert(id.0, base);
            let mut draw = PropDraw { scale: base.scale * (0.5 + 0.5 * share), ..base };
            if afloat {
                let clock = self.tick as f32 * TICK;
                draw.turn = Quat::from_rotation_y(clock * 0.16) * base.turn;
                draw.at.y += 0.02 * (clock * 1.3 + seed(id.0, 3) * 6.0).sin();
                if (self.tick + id.0 * 7) % 40 == 0 && seed(id.0, self.tick) < 0.12 {
                    self.burst(BurstLook::Splash, draw.at, Vec3::Y, 0.15);
                }
            }
            self.scene.props.push(draw);
        }
        let gone: Vec<PropDraw> = self
            .memory
            .deposits
            .iter()
            .filter(|(id, _)| !present.contains(*id))
            .map(|(_, draw)| *draw)
            .collect();
        for draw in gone {
            self.memory.deposits.remove(&draw.id);
            self.burst(BurstLook::Dust, draw.at + Vec3::Y * 0.2, Vec3::Y, 1.5);
        }
    }

    fn crop(&mut self, id: u64, plot: u64, at: Vec2, grown: f32, crop: Crop, rows: &SimRows) {
        let before = self.memory.crops.get(&id).copied().unwrap_or(0);
        let stage = crop_stage(grown, crop, before);
        self.memory.crops.insert(id, stage);
        // Drilled in rows, so it lies the way its plot does.
        let yaw = rows.buildings.iter().find(|row| row.0.0 == plot).map_or(0.0, |row| row.1.facing.to_num::<f32>());
        self.scene.props.push(PropDraw {
            id,
            look: CROP_STAGES[stage],
            at: self.ground(at),
            turn: Quat::from_rotation_y(yaw),
            scale: Vec3::new(1.0, crop_rise(stage, grown), 1.0),
            tint: Vec3::ONE,
        });
    }

    fn herd(&mut self, id: u64, look: FigureLook, at: Vec2, share: f32, hunted: bool) {
        let whole = if look == FigureLook::Boar { 2 } else { 3 };
        let felled = share < 1.0;
        let alive = if felled { ((whole - 1) as f32 * share) as u64 } else { whole };
        let clock = self.tick as f32 * TICK;
        let (world, occupied) = (self.world, self.occupied);
        let clear = |spot: Vec2| {
            let (x, z) = tile(spot);
            is_passable(world, x, z) && !occupied.0.contains(&(z * WORLD_SIZE + x))
        };
        for n in 0..alive {
            let own = id | (n + 1) << EXTRA;
            let round = n as f32 * std::f32::consts::TAU / whole as f32 + seed(id, 2) * 6.0;
            let beside = at + Vec2::new(round.sin(), round.cos()) * 0.55;
            let home = if clear(beside) { beside } else { at };
            let (spot, facing, walking) = amble(own, home, clock, clear);
            let mut draw = FigureDraw::new(own, look, Livery::default(), self.ground(spot), facing);
            draw.up = normal_at(self.field, spot.x, spot.y);
            draw.activity = match () {
                () if walking => Activity::Idle,
                () if hunted => Activity::Watch,
                () => Activity::Graze,
            };
            self.scene.figures.push(draw);
        }
        if felled {
            self.scene.props.push(PropDraw {
                id: id | CARCASS,
                look: if look == FigureLook::Boar { "food_boar_carcass" } else { "food_deer_carcass" },
                at: self.ground(at),
                turn: Quat::from_rotation_y(seed(id, 5) * std::f32::consts::TAU),
                scale: Vec3::splat(0.7 + 0.3 * share),
                tint: Vec3::ONE,
            });
        }
    }

    fn marks(&mut self, rows: &SimRows, card: &SelectedBuilding) {
        let Some((id, pos, building, owner)) =
            self.selection.building.and_then(|id| rows.buildings.iter().find(|row| row.0.0 == id))
        else {
            return;
        };
        let at = flat(pos);
        // A farm shows the reach of the granary that serves it.
        let (kind, centre) = match card.hub.filter(|_| card.id == Some(id.0)) {
            Some((kind, hub)) => (kind, Vec2::new(hub.x.to_num(), hub.y.to_num())),
            None => (building.kind, at),
        };
        if let Some(aura) = building_def(kind).aura {
            let (at, radius) = (self.ground(centre), aura.radius.to_num());
            self.scene.rings.push(RingDraw { at, radius, colour: WORK_AREA, dashed: true });
        }
        let rally = Vec2::new(building.rally.x.to_num(), building.rally.y.to_num());
        if rally.distance(at) > 1.0 {
            let (livery, ..) = self.livery(owner);
            self.scene.banners.push(BannerDraw { id: id.0 | RALLY, livery, at: self.ground(rally), height: 1.5 });
        }
    }

    fn shots(&mut self, events: &mut ShotEvents, rows: &SimRows) {
        if events.0.is_empty() {
            return;
        }
        let archers: HashMap<u64, UnitKind> = rows.units.iter().map(|row| (row.0.0, row.2.kind)).collect();
        for shot in events.0.drain(..) {
            let ends = [shot.from, shot.to].map(|v| Vec2::new(v.x.to_num(), v.y.to_num()));
            let way = (ends[1] - ends[0]).normalize_or_zero();
            let reach = |out: f32, up: f32| Vec3::new(way.x * out, up, way.y * out);
            let kind = archers.get(&shot.shooter);
            let from = self.ground(ends[0])
                + match (kind, self.memory.standing.get(&shot.shooter)) {
                    (Some(UnitKind::HorseArcher), _) => reach(0.3, 1.15),
                    (Some(UnitKind::Mangonel), _) => reach(0.1, 1.5),
                    (None, Some(tower)) => {
                        let spec = CATALOGUE.structure(tower.look);
                        reach(spec.size * 0.45, spec.height * 0.85)
                    }
                    _ => reach(0.25, 0.72),
                };
            let (look, pace) = match kind {
                _ if shot.stone => (ShotLook::Stone, 9.0),
                Some(UnitKind::Crossbowman) => (ShotLook::Bolt, 24.0),
                _ => (ShotLook::Arrow, 15.0),
            };
            let to = self.ground(ends[1]) + Vec3::Y * 0.45;
            self.scene.shots.push(ShotDraw { look, from, to, seconds: 0.12 + from.distance(to) / pace });
        }
    }
}

/// The map as it stands, and the moment being described.
#[derive(SystemParam)]
pub struct Setting<'w> {
    config: Res<'w, WorldConfig>,
    field: Res<'w, HeightField>,
    tick: Res<'w, Tick>,
    fixed: Res<'w, Time<Fixed>>,
    occupied: Res<'w, OccupiedTiles>,
    flock: Option<Res<'w, Flock>>,
}

pub fn describe(
    setting: Setting,
    (selection, card): (Res<Selection>, Res<SelectedBuilding>),
    rows: SimRows,
    mut events: ResMut<ShotEvents>,
    mut memory: ResMut<SyncMemory>,
    mut wilds: ResMut<Wilds>,
    mut scene: ResMut<ActorScene>,
) {
    let Setting { config, field, tick, fixed, occupied, flock } = setting;
    if memory.tick == Some(tick.0) {
        if selection.is_changed() || card.is_changed() {
            for draw in &mut scene.figures {
                draw.selected = selection.contains(&draw.id);
            }
            for draw in &mut scene.structures {
                draw.selected = selection.building == Some(draw.id) && draw.stage != Stage::Rubble;
            }
        }
        return;
    }
    let gone = memory.tick.map_or(1, |before| tick.0.saturating_sub(before).clamp(1, 6));
    memory.tick = Some(tick.0);
    scene.begin(gone as f32 * TICK);
    scene.ahead = fixed.overstep().as_secs_f32();
    let players = rows
        .players
        .iter()
        .map(|p| {
            let colour = PLAYER_COLORS[p.color as usize % PLAYER_COLORS.len()];
            (p.player_id, (Livery { side: side(p.faction), colour }, p.faction, p.tech_mask))
        })
        .collect();
    let units = rows.units.iter().map(|row| (row.0.0, flat(row.1)));
    let buildings = rows.buildings.iter().map(|row| (row.0.0, flat(row.1)));
    let nodes = rows.nodes.iter().map(|row| (row.0.0, flat(row.1)));
    let mut describer = Describer {
        world: config.seed,
        tick: tick.0,
        field: &field,
        occupied: &occupied,
        selection: &selection,
        players,
        places: units.chain(buildings).chain(nodes).collect(),
        sown: rows.nodes.iter().filter(|row| row.3.is_some()).map(|row| row.0.0).collect(),
        plots: rows.nodes.iter().filter_map(|row| row.3.map(|plot| plot.0)).collect(),
        memory: &mut memory,
        scene: &mut scene,
    };
    describer.units(&rows);
    describer.structures(&rows);
    describer.deposits(&rows);
    describer.marks(&rows, &card);
    describer.shots(&mut events, &rows);
    if let Some(flock) = flock {
        scene.figures.extend(flock.draws(tick.0 as f32 * TICK));
    }

    // Models overhang their footprint, so anything bigger than a hut keeps the
    // tiles around it bare as well.
    let mut cleared = std::collections::HashSet::new();
    for (_, pos, building, _) in &rows.buildings {
        let footprint = building_def(building.kind).footprint;
        let reach = footprint / 2 + i32::from(footprint > 1);
        let (x, z) = tile(flat(pos));
        cleared.extend((z - reach..=z + reach).flat_map(|z| (x - reach..=x + reach).map(move |x| (x, z))));
    }
    if wilds.cleared != cleared {
        wilds.cleared = cleared;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saladin_sim::V2;

    #[test]
    fn facing_agrees_with_the_simulations_compass() {
        for heading in 0..saladin_sim::HEADINGS as u8 {
            let turn = heading as f32 * std::f32::consts::TAU / saladin_sim::HEADINGS as f32;
            let forward = Quat::from_rotation_y(heading_yaw(heading)) * Vec3::Z;
            assert!(forward.distance(Vec3::new(turn.cos(), 0.0, turn.sin())) < 1e-4, "heading {heading}");
        }
    }

    #[test]
    fn a_hull_rides_the_water_instead_of_climbing_the_beach() {
        let world = saladin_sim::compose_seed(11, 3);
        let field = crate::terrain::build_height_field(world);
        let mut afloat = 0;
        for z in (4..WORLD_SIZE - 4).step_by(3) {
            for x in (4..WORLD_SIZE - 4).step_by(3) {
                if !is_sailable(world, x, z) {
                    continue;
                }
                let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
                let Some(level) = water_surface_at(world, Fx::from_num(fx), Fx::from_num(fz)) else { continue };
                assert!(float_y(&field, world, fx, fz) <= level.to_num::<f32>() + 1e-3);
                afloat += 1;
            }
        }
        assert!(afloat > 100);
    }

    #[test]
    fn a_wall_joins_straight_neighbours_and_corners_only_across_a_gap() {
        let joins: HashSet<(i32, i32)> = [(5, 4), (6, 5), (6, 4), (4, 6)].into_iter().collect();
        // North and east are joined, so the north-east corner needs no stub;
        // the south-west one is alone.
        assert_eq!(links((5, 5), &joins), 1 | 1 << 2 | 1 << 5);
        assert_eq!(links((50, 50), &joins), 0);
    }

    #[test]
    fn a_crop_on_the_edge_of_a_stage_does_not_flicker_and_the_latches_win() {
        let crop = Crop::default();
        assert_eq!(crop_stage(0.34, crop, 1), 1);
        assert_eq!(crop_stage(0.34, crop, 2), 2);
        assert_eq!(crop_stage(0.0, crop, 0), 0);
        assert_eq!(crop_stage(0.2, Crop { ripe: true, standing: 0 }, 1), RIPE);
        assert_eq!(crop_stage(0.9, Crop { ripe: true, standing: FARM_RIPE_GRACE + 1 }, RIPE), LODGED);
        for stage in 0..CROP_STAGES.len() {
            for step in 0..=10 {
                let rise = crop_rise(stage, step as f32 / 10.0);
                assert!((0.4..=1.0).contains(&rise), "stage {stage}: {rise}");
            }
        }
    }

    #[test]
    fn a_beast_strays_no_farther_than_a_hunter_reaches_and_never_jumps() {
        let home = Vec2::new(40.0, 40.0);
        let clear = |at: Vec2| at.x > 39.7;
        for id in 0..12 {
            let mut last = amble(id, home, 0.0, clear).0;
            for step in 1..4000 {
                let (at, _, walking) = amble(id, home, step as f32 * TICK, clear);
                assert!(at.distance(home) <= ROAM + 1e-3);
                assert!(at.distance(last) <= AMBLE * TICK + 1e-3, "beast {id} jumped at {step}");
                assert!(walking || clear(at));
                last = at;
            }
        }
    }

    #[test]
    fn a_blow_is_timed_by_the_cooldown() {
        let mut unit = Unit::new(UnitKind::Spearman, V2::ZERO);
        let ticks = unit_def(UnitKind::Spearman).attack_ticks;
        unit.attack_cd = ticks;
        assert_eq!(beat(&unit, 0).unwrap().phase, 0.0);
        let mut last = 0.0;
        for tick in 1..(ticks as u64 * COMBAT_TICKS) {
            unit.attack_cd = ticks - (tick / COMBAT_TICKS) as i32;
            let now = beat(&unit, tick).unwrap().phase;
            assert!(now > last, "the swing runs forward between combat ticks");
            last = now;
        }
        assert!(beat(&Unit::new(UnitKind::Imam, V2::ZERO), 0).is_none());
    }

    #[test]
    fn a_man_shows_the_work_he_is_doing() {
        let (sown, plots) = (HashSet::from_iter([7]), HashSet::from_iter([8]));
        let mut man = Unit::new(UnitKind::Peasant, V2::ZERO);
        let shown = |man: &Unit| activity(man, &plots, 2, false);
        assert_eq!(shown(&man), Activity::Idle);
        man.gather_state = GatherState::Harvesting;
        for (kind, wanted) in [
            (ResourceType::Wood, Activity::Chop),
            (ResourceType::Stone, Activity::Dig),
            (ResourceType::Gold, Activity::Dig),
            (ResourceType::Food, Activity::Reap),
        ] {
            man.carry_type = kind;
            assert_eq!(shown(&man), wanted);
        }
        man.gather_state = GatherState::Constructing;
        man.job_site = 8;
        assert_eq!(shown(&man), Activity::Reap);
        man.job_site = 9;
        assert_eq!(shown(&man), Activity::Build);
        man.routing = true;
        assert_eq!(shown(&man), Activity::Rout);
        man.carrying = 5;
        man.carry_type = ResourceType::Food;
        man.target_node = 7;
        assert_eq!(load(&man, &sown), Some(Good::Grain));
    }

    #[test]
    fn what_the_renderer_adds_still_answers_to_its_row() {
        for extra in [RALLY, CARCASS, 1 << EXTRA, 3 << EXTRA] {
            assert_eq!(row_of(4711 | extra), 4711);
            assert_eq!(row_of(environment::FIRST | extra | 4711), 0);
        }
    }
}
