//! Turns the simulation's rows into the plain descriptions in
//! [`super::actors::scene`]. This is the only place the two meet; nothing here
//! draws, and nothing that draws reads a row. What the player's side cannot see
//! is left out, so it can be neither drawn nor picked.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use saladin_bridge::Selection;
use saladin_protocol::{
    Body, Building, Burning, Caravan, Commander, Company, DrillState, Errand, Event, Fate, Field, GameId, Gate, Health, Housed, Ladder, Leg, Map, Mine,
    Member, Nerve, Node, Orders, Owner, Raising, Realm, Route, Settler, Site, Soldier, TICKS_PER_SECOND, Tick, Works, Workshop,
    Yard, systems::LADDER_SECS,
};
use saladin_sim::biomes::biome_sailable;
use saladin_sim::combat::THROWN;
use saladin_sim::companies::Role;
use saladin_sim::farming::{WHEAT, husbandry};
use saladin_sim::formation::HEADINGS;
use saladin_sim::fishing::NET_SECS;
use saladin_sim::fortress::STAIR_FOOT;
use saladin_sim::rules::PLAYER_COLORS;
use saladin_sim::sight::Memory;
use saladin_sim::structures::hp_at;
use saladin_sim::{
    ArmorClass, Biome, BuildState, BuildingKind, Calling, CompanyKind, Domain, Drill, Faction, GameMap, Layer, NodeKind,
    Tile, V2, company_def, hash2_u32,
};

use super::actors::catalogue::{CATALOGUE, long};
use super::actors::clips::{PULL, STROKE, THROWN_FLIGHT, THROWN_SECS};
use super::actors::figures::seed;
use super::actors::scene::*;
use super::actors::structures::{LIP, aslant};
use super::flora::plants::BuiltOver;
use super::footsteps::{LEVEL, Step, Walker, Way};
use super::landmarks;
use super::town_life;
use crate::camera::CameraState;
use crate::environment::{self, Flock};
use crate::game::sight::Eyes;
use crate::game::{Happenings, Pace};
use crate::render::core::sim_source::flat;
use crate::terrain::{HeightField, bed_height_at, height_at, normal_at, water_height_at};

const TICK: f32 = 1.0 / TICKS_PER_SECOND as f32;
/// Combat thinks once every this many ticks, and townsfolk walk as often.
const FIGHT_TICKS: u64 = 4;
const WORK_TICKS: f32 = 4.0;
const NEUTRAL: u32 = 0x9C958A;
const ROUTE: u32 = 0xE8C46A;
/// How long a ruin lies before the ground is clear again.
const RUIN_TICKS: u64 = 600;
const STAGGER_TICKS: u64 = 7;
/// How far out from the middle of a wall a ladder touches it, and how far out
/// it stands.
pub const LADDER_HEAD: f32 = LIP + 0.035;
const LADDER_FOOT: f32 = 0.95;

/// From the walk of a wall up to where a ladder leans on it and a man steps over.
pub fn sill() -> f32 {
    long("sill")
}

/// How far along a wall a man goes to a ladder, and how much farther he goes
/// rather than wait behind one more man.
const LADDER_REACH: f32 = 2.5;
const LADDER_TURN: f32 = 0.3;
/// Ticks it takes to let a ladder down over the wall.
const LET_DOWN: f32 = 12.0;

const STRAIGHT: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
/// Ids the renderer needs for things the simulation keeps in one row, held
/// clear of the simulation's own small, sequential ones.
const EXTRA: u32 = 56;
/// The first of what stands about a gallery, among what one building draws.
const GALLERY: u64 = 0x40;
const RALLY: u64 = 1 << 62;
const CARCASS: u64 = 1 << 61;

/// The row a drawn thing belongs to, or zero, which no row has, for what
/// belongs to the map alone.
pub fn row_of(id: ActorId) -> u64 {
    if id >= environment::FIRST { 0 } else { id & ((1 << EXTRA) - 1) }
}

#[derive(Clone)]
struct Man {
    hp: i32,
    cooldown: u8,
    reels_until: u64,
    down: u8,
    at: Vec2,
    walker: Walker,
}

/// A ladder let down on another side of the wall by those who came up one.
#[derive(Clone, Copy)]
struct Hung {
    draw: LadderDraw,
    /// The ladder they came up by.
    of: ActorId,
    since: u64,
}

impl Hung {
    /// It slides down from the walk until its foot is on the ground.
    fn now(&self, tick: u64) -> LadderDraw {
        let left = 1.0 - ((tick - self.since) as f32 / LET_DOWN).min(1.0);
        let over = Vec3::Y * (self.draw.head.y - self.draw.foot.y) * left;
        LadderDraw { foot: self.draw.foot + over, head: self.draw.head + over, ..self.draw }
    }
}

/// Where somebody who moves in long steps is drawn between two of them.
#[derive(Clone, Copy)]
struct Stride {
    from: Vec2,
    to: Vec2,
    since: u64,
}

impl Stride {
    fn at(&self, tick: u64) -> Vec2 {
        self.from.lerp(self.to, ((tick - self.since + 1) as f32 / WORK_TICKS).min(1.0))
    }
}

#[derive(Clone, Copy)]
struct Ruin {
    draw: StructureDraw,
    until: u64,
}

/// A deposit as the player last saw it.
#[derive(Clone, Copy)]
struct Deposit {
    look: Find,
    draw: PropDraw,
    kind: NodeKind,
    share: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Life {
    look: StructureLook,
    side: Side,
    homes: usize,
    works: u32,
    found: usize,
}

/// The country in view, in steps, so that looking about does not mean telling
/// everything anew.
#[derive(Clone, Copy, Default, PartialEq)]
struct Watched {
    middle: Vec2,
    reach: f32,
}

impl Watched {
    const STEP: f32 = 12.0;
    /// Views from higher up than this show no fish.
    const FAR: f32 = 48.0;

    fn by(camera: &CameraState) -> Self {
        let reach = if camera.view_size > Self::FAR { 0.0 } else { ((camera.view_size * 2.4 / Self::STEP).ceil() + 1.0) * Self::STEP };
        Self { middle: (camera.center.xz() / Self::STEP).round() * Self::STEP, reach }
    }

    fn has(&self, at: Vec2) -> bool {
        at.distance_squared(self.middle) < self.reach * self.reach
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Survey {
    sight: bevy::ecs::change_detection::Tick,
    team: u8,
    all: bool,
    nodes: usize,
}

/// What one description has to remember about the last.
#[derive(Resource, Default)]
pub struct SyncMemory {
    tick: Option<u64>,
    watched: Watched,
    men: HashMap<u64, Man>,
    hung: HashMap<ActorId, Hung>,
    strides: HashMap<u64, Stride>,
    standing: HashMap<u64, StructureDraw>,
    ruins: Vec<Ruin>,
    deposits: HashMap<u64, Deposit>,
    /// Those that move or breathe, and are told anew every tick.
    restless: Vec<Entity>,
    /// Whose eyes looked over all the deposits last, when, and how many there were.
    surveyed: Option<Survey>,
    crops: HashMap<u64, (usize, f32)>,
    /// What each building had about it, and what that followed from.
    lives: HashMap<u64, Life>,
}

type Piece = (
    &'static GameId,
    &'static Owner,
    &'static Building,
    &'static Health,
    Option<&'static Raising>,
    Option<&'static Gate>,
    Option<&'static Field>,
    Has<Burning>,
    Option<&'static Yard>,
    Option<&'static Workshop>,
);

#[derive(SystemParam)]
pub struct SimRows<'w, 's> {
    realms: Query<'w, 's, (&'static GameId, &'static Realm)>,
    companies: Query<
        'w,
        's,
        (
            &'static GameId,
            &'static Owner,
            &'static Company,
            &'static Orders,
            &'static Route,
            &'static DrillState,
            &'static Nerve,
        ),
    >,
    men: Query<
        'w,
        's,
        (&'static GameId, &'static Owner, &'static Body, &'static Health, &'static Soldier, &'static Member),
        Without<Housed>,
    >,
    leaders: Query<
        'w,
        's,
        (&'static GameId, &'static Owner, &'static Body, &'static Health, &'static Commander),
        Without<Housed>,
    >,
    caravans: Query<'w, 's, (&'static GameId, &'static Owner, &'static Body, &'static Caravan)>,
    settlers: Query<
        'w,
        's,
        (&'static GameId, &'static Owner, &'static Body, &'static Health, &'static Settler),
        Without<Housed>,
    >,
    buildings: Query<'w, 's, Piece>,
    ladders: Query<'w, 's, (&'static GameId, &'static Building, &'static Ladder)>,
    mines: Query<'w, 's, (&'static GameId, &'static Building, &'static Mine)>,
    nodes: Query<'w, 's, (Entity, &'static GameId, &'static Node)>,
    dug: Query<'w, 's, Entity, Changed<Node>>,
    sites: Query<'w, 's, (&'static GameId, &'static Owner, &'static Site)>,
}

fn tile(at: Vec2) -> Tile {
    Tile::new(at.x.floor() as i32, at.y.floor() as i32)
}

pub fn side(faction: Faction) -> Side {
    match faction {
        Faction::Ayyubid => Side::Ayyubid,
        Faction::Crusader => Side::Crusader,
    }
}

pub fn livery_of(realm: &Realm) -> Livery {
    Livery { side: side(realm.faction), colour: PLAYER_COLORS[usize::from(realm.colour) % PLAYER_COLORS.len()] }
}

fn yaw_toward(way: Vec2) -> f32 {
    way.x.atan2(way.y)
}

/// The simulation counts sixteenths of a turn from +x; a figure faces +z.
pub fn heading_yaw(heading: u8) -> f32 {
    use std::f32::consts::{FRAC_PI_2, TAU};
    FRAC_PI_2 - (heading % HEADINGS as u8) as f32 * TAU / HEADINGS as f32
}

pub fn figure_look(kind: CompanyKind) -> FigureLook {
    match kind {
        CompanyKind::Levy => FigureLook::Levy,
        CompanyKind::Sergeants => FigureLook::Sergeant,
        CompanyKind::Crossbows => FigureLook::Crossbowman,
        CompanyKind::Knights => FigureLook::Knight,
        CompanyKind::Turcopoles => FigureLook::Turcopole,
        CompanyKind::SpearGuard => FigureLook::SpearGuard,
        CompanyKind::Archers => FigureLook::Archer,
        CompanyKind::Turkmens => FigureLook::Turkmen,
        CompanyKind::Mamluks => FigureLook::Mamluk,
        CompanyKind::Naffatun => FigureLook::Naffatun,
        CompanyKind::Ram => FigureLook::Ram,
        CompanyKind::Mangonel => FigureLook::Mangonel,
        CompanyKind::Barge => FigureLook::Barge,
        CompanyKind::Galley => FigureLook::Galley,
        CompanyKind::RoundShip => FigureLook::RoundShip,
        CompanyKind::FireGalley => FigureLook::FireGalley,
    }
}

/// How a building looks, or `None` for what is dug into the ground.
pub fn structure_look(kind: BuildingKind, level: u8) -> Option<StructureLook> {
    Some(match kind {
        BuildingKind::Keep if level > 2 => StructureLook::HighKeep,
        BuildingKind::Keep if level < 2 => StructureLook::LowKeep,
        BuildingKind::Keep => StructureLook::Keep,
        BuildingKind::House if level > 1 => StructureLook::TallHouse,
        BuildingKind::House => StructureLook::House,
        BuildingKind::Store if level > 1 => StructureLook::LargeStore,
        BuildingKind::Store => StructureLook::Store,
        BuildingKind::Market => StructureLook::Market,
        BuildingKind::Shrine => StructureLook::Shrine,
        BuildingKind::Farm => StructureLook::Farm,
        BuildingKind::Mill => StructureLook::Mill,
        BuildingKind::Bakery => StructureLook::Bakery,
        BuildingKind::Fishery => StructureLook::Fishery,
        BuildingKind::Smithy if level > 1 => StructureLook::LargeSmithy,
        BuildingKind::Smithy => StructureLook::Smithy,
        BuildingKind::PitchWorks => StructureLook::PitchWorks,
        BuildingKind::Barracks if level > 1 => StructureLook::HallOfArms,
        BuildingKind::Barracks => StructureLook::Barracks,
        BuildingKind::Stable => StructureLook::Stable,
        BuildingKind::Workshop => StructureLook::Workshop,
        BuildingKind::Harbour => StructureLook::Harbour,
        BuildingKind::Camp => StructureLook::Camp,
        BuildingKind::Palisade => StructureLook::Palisade,
        BuildingKind::Wall if level > 1 => StructureLook::HighWall,
        BuildingKind::Wall => StructureLook::Wall,
        BuildingKind::Stair if level > 1 => StructureLook::HighStair,
        BuildingKind::Stair => StructureLook::Stair,
        BuildingKind::Tower => StructureLook::Tower,
        BuildingKind::GreatTower => StructureLook::GreatTower,
        BuildingKind::Gatehouse => StructureLook::Gatehouse,
        BuildingKind::Stakes => StructureLook::Stakes,
        BuildingKind::Well => StructureLook::Well,
        BuildingKind::Postern => StructureLook::Postern,
        BuildingKind::Orchard => StructureLook::Orchard,
        BuildingKind::Noria => StructureLook::Noria,
        BuildingKind::GreatWork if level > 2 => StructureLook::GreatWork,
        BuildingKind::GreatWork if level == 2 => StructureLook::GreatWorkWalls,
        BuildingKind::GreatWork => StructureLook::GreatWorkFootings,
        BuildingKind::Road | BuildingKind::Ditch | BuildingKind::PitchTrench => return None,
    })
}

/// Fetches the player's own buildings one after another while nothing else is
/// loading, so a plan shows its building the moment he picks it.
pub fn foresee(
    mut done: Local<(Option<Side>, usize)>,
    local: Res<saladin_bridge::LocalPlayer>,
    presented: Res<super::readiness::MatchPresentation>,
    realms: Query<(&GameId, &Realm)>,
    mut models: ResMut<super::actors::structures::StructureModels>,
) {
    if !presented.ready || !models.settled() {
        return;
    }
    let Some((_, realm)) = realms.iter().find(|(id, _)| id.0 == local.id) else { return };
    let side = side(realm.faction);
    if done.0 != Some(side) {
        *done = (Some(side), 0);
    }
    let count = BuildingKind::ALL.len();
    if done.1 >= count * 2 {
        return;
    }
    if let Some(look) = structure_look(BuildingKind::ALL[done.1 % count], 1 + (done.1 / count) as u8) {
        let livery = Livery { side, colour: 0 };
        let whole = StructureDraw::new(0, look, livery, Vec3::ZERO, 0.0);
        for stage in [Stage::Standing, Stage::Rising(0.0)] {
            for piece in super::actors::structures::pieces(&StructureDraw { stage, ..whole }).0 {
                models.get(&piece.file, side);
            }
        }
    }
    done.1 += 1;
}

fn ground_look(kind: BuildingKind) -> GroundLook {
    match kind {
        BuildingKind::Ditch => GroundLook::Ditch,
        BuildingKind::PitchTrench => GroundLook::Pitch,
        _ => GroundLook::Road,
    }
}

/// Pieces a wall runs on into.
fn joins(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Wall
            | BuildingKind::Gatehouse
            | BuildingKind::Tower
            | BuildingKind::GreatTower
            | BuildingKind::Keep
            | BuildingKind::Palisade
    )
}

/// Where the drawn middle of a building lies. A farm's yard keeps one corner of
/// its plot and leaves the rest to the crop.
pub fn drawn_centre(kind: BuildingKind, at: Tile, facing: u8) -> Vec2 {
    let middle = flat(saladin_sim::placement::centre(kind, at, facing));
    if husbandry(kind).is_some() { middle - Vec2::ONE } else { middle }
}

pub fn structure_yaw(kind: BuildingKind, facing: u8) -> f32 {
    if joins(kind) && !matches!(kind, BuildingKind::Gatehouse) { 0.0 } else { f32::from(facing % 4) * std::f32::consts::FRAC_PI_2 }
}

/// How high a piece of a curtain is among the others. A piece runs on only into
/// one at least as high: beside a lower one its own end is in plain sight.
pub fn top(kind: BuildingKind, level: u8) -> u8 {
    match kind {
        BuildingKind::Palisade => 0,
        BuildingKind::Wall => level,
        _ => u8::MAX,
    }
}

/// A step between two walks too low for grass to show through.
const SEAM: f32 = 0.002;

/// Which neighbours a piece runs on to. A wall takes every one, corners too,
/// since what it draws there depends on them. Posts reach across a corner only
/// where no straight neighbour closes the gap.
pub fn links(at: Tile, posts: bool, joined: impl Fn(Tile) -> bool) -> u8 {
    const AROUND: [(i32, i32); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];
    let there = |bit: usize| {
        let (x, z) = AROUND[bit % 8];
        joined(at.step(x, z))
    };
    (0..8)
        .filter(|&bit| there(bit) && (!posts || bit % 2 == 0 || (!there(bit + 7) && !there(bit + 1))))
        .fold(0, |mask, bit| mask | 1 << bit)
}

/// Whether the piece here is a step in a line that runs aslant, one tile across
/// and one down, and where that line bends: the `links` by which it goes on to
/// something else. `same` tells which tiles hold a piece like it, `other` which
/// hold what it has to meet squarely.
pub fn slant(at: Tile, same: impl Fn(Tile) -> bool, other: impl Fn(Tile) -> bool) -> Option<u8> {
    // The two neighbours of a piece that turns there and does nothing else.
    let turns = |t: Tile| -> Option<[usize; 2]> {
        if !same(t) || STRAIGHT.iter().any(|&(x, z)| other(t.step(x, z))) {
            return None;
        }
        let mut ways = (0..4).filter(|&n| same(t.step(STRAIGHT[n].0, STRAIGHT[n].1)));
        let (a, b) = (ways.next()?, ways.next()?);
        let within = t.step(STRAIGHT[a].0 + STRAIGHT[b].0, STRAIGHT[a].1 + STRAIGHT[b].1);
        (ways.next().is_none() && (b - a) % 2 == 1 && !same(within) && !other(within)).then_some([a, b])
    };
    let [a, b] = turns(at)?;
    // The next one goes on aslant if it turns back the way this one came.
    let goes_on = |by: usize, from: usize| {
        let next = turns(at.step(STRAIGHT[by].0, STRAIGHT[by].1));
        next.is_some_and(|n| n.contains(&((from + 2) % 4)) && n.contains(&((by + 2) % 4)))
    };
    let bends: u8 = [(a, b), (b, a)].into_iter().filter(|&(by, from)| !goes_on(by, from)).fold(0, |mask, (by, _)| mask | 1 << (by * 2));
    (bends.count_ones() < 2).then_some(bends)
}

/// What the lengths of wall join that a wall runs on by into whatever is higher
/// than any wall and stands north, east, south and west of it. Of several walls
/// that meet in one tile of a tower the first alone goes on in there.
pub fn roots(at: Tile, tower: impl Fn(Tile) -> bool, wall: impl Fn(Tile) -> bool) -> [u8; 4] {
    let beside = |t: Tile| STRAIGHT.map(|(x, z)| t.step(x, z)).into_iter().filter(|&n| wall(n)).min();
    STRAIGHT.map(|(x, z)| {
        let t = at.step(x, z);
        if !tower(t) || beside(t) != Some(at) {
            return 0;
        }
        links(t, false, |n| wall(n) || tower(n) && beside(n).is_some())
    })
}

/// How high a man on top of this piece stands. A stair climbs from its foot.
fn deck(kind: BuildingKind, level: u8, facing: u8, at: Tile, man: Vec2) -> f32 {
    let Some(look) = structure_look(kind, level) else { return 0.0 };
    let deck = CATALOGUE.structure(look).deck();
    if kind != BuildingKind::Stair {
        return deck;
    }
    let (x, z) = STAIR_FOOT[usize::from(facing % 4)];
    let along = (man - flat(at.centre())).dot(Vec2::new(x as f32, z as f32));
    deck * (0.5 - along).clamp(0.0, 1.0)
}

fn man_activity(soldier: &Soldier, company: Option<&(&Orders, &Route, &DrillState, &Nerve)>, still: bool, aloft: bool, tick: u64) -> Activity {
    if soldier.down > 0 {
        return Activity::Down;
    }
    let drill = company.map_or(Drill::None, |(_, _, d, _)| if d.until > tick { d.drill } else { Drill::None });
    if company.is_some_and(|(.., nerve)| nerve.broken) || drill == Drill::Feign {
        return Activity::Rout;
    }
    if drill == Drill::Charge && !still {
        return Activity::Charge;
    }
    if soldier.target != 0 && still {
        return Activity::Fight;
    }
    match () {
        () if !still => Activity::Idle,
        () if drill == Drill::Brace => Activity::Brace,
        () if aloft => Activity::Watch,
        () => Activity::Idle,
    }
}

fn labour(s: &Settler, id: u64) -> Activity {
    if s.errand != Errand::Working {
        return Activity::Idle;
    }
    match s.calling {
        Calling::Farming => Activity::Reap,
        Calling::Wood => Activity::Chop,
        Calling::Rock => Activity::Dig,
        Calling::Craft => Activity::Hammer,
        Calling::Building if id.is_multiple_of(2) => Activity::Build,
        Calling::Building => Activity::Hammer,
    }
}

fn load(good: saladin_sim::Good) -> Good {
    match good {
        saladin_sim::Good::Wood => Good::Wood,
        saladin_sim::Good::Stone => Good::Stone,
        saladin_sim::Good::Iron => Good::Iron,
        saladin_sim::Good::Gold => Good::Gold,
        saladin_sim::Good::Grain => Good::Grain,
        saladin_sim::Good::Flour => Good::Flour,
        saladin_sim::Good::Food => Good::Food,
        saladin_sim::Good::Arms => Good::Arms,
        saladin_sim::Good::Pitch => Good::Pitch,
    }
}

/// The blow lands as the cooldown is set anew, so the cooldown is what is
/// left of the swing.
fn beat(kind: CompanyKind, cooldown: u8, tick: u64) -> Option<Beat> {
    let ticks = company_def(kind).strike_ticks;
    if ticks == 0 {
        return None;
    }
    let step = TICK * FIGHT_TICKS as f32;
    let seconds = ticks as f32 * step;
    let left = f32::from(cooldown) * step - (tick % FIGHT_TICKS) as f32 * TICK;
    Some(Beat { phase: (1.0 - left / seconds).clamp(0.0, 1.0).fract(), seconds })
}

const CROP_STAGES: [&str; 5] = ["crop_stubble", "crop_shoots", "crop_green", "crop_ripe", "crop_lodged"];
const GROVE_STAGES: [&str; 3] = ["grove_leaf", "grove_blossom", "grove_fruit"];
const GREEN: usize = 2;
const RIPE: usize = 3;
const LODGED: usize = 4;

/// Which stage a field wears. `before` widens each border, so a crop resting
/// on one does not flicker.
fn crop_stage(grown: f32, field: &Field, before: usize) -> usize {
    if i32::from(field.standing) > WHEAT.grace {
        return LODGED;
    }
    if field.ripe {
        return RIPE;
    }
    [0.06, 0.34, 0.72].iter().enumerate().filter(|(i, edge)| grown >= **edge + if before > *i { -0.04 } else { 0.04 }).count()
}

/// Trees stand whatever the season: in leaf, in blossom, or full of fruit. Young
/// ones have to grow up first.
fn grove(field: &Field, grown: f32, before: usize) -> (usize, f32) {
    let blossom = [0.12, 0.45].map(|edge| edge + if before == 1 { 0.0 } else { 0.03 });
    let stage = match () {
        () if field.ripe => 2,
        () if !field.young && (blossom[0]..blossom[1]).contains(&grown) => 1,
        () => 0,
    };
    (stage, if field.young && !field.ripe { 0.35 + 0.65 * grown } else { 1.0 })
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
    School(FigureLook),
}

/// What a deposit looks like in the country it lies in.
fn find(kind: NodeKind, biome: Biome, roll: usize) -> Find {
    const BROAD: &str = "tree_broadleaf";
    const TALL: &str = "tree_broadleaf_tall";
    const CONIFER: &str = "tree_conifer";
    const OLIVE: &str = "tree_olive";
    let of = |names: &[&'static str]| Find::Prop(names[roll % names.len()]);
    match kind {
        NodeKind::Timber => match biome {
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
        NodeKind::Herd => Find::Herd(match biome {
            Biome::Forest | Biome::Pine | Biome::Marsh => FigureLook::Boar,
            _ if roll % 4 == 3 => FigureLook::Boar,
            _ => FigureLook::Deer,
        }),
        NodeKind::Fish if biome_sailable(biome) => Find::School(FigureLook::Tunny),
        NodeKind::Fish => Find::School(FigureLook::Carp),
        NodeKind::Stone => of(&["lode_stone_1", "lode_stone_2", "lode_stone_3"]),
        NodeKind::Iron => of(&["lode_iron_1", "lode_iron_2"]),
        NodeKind::Gold => of(&["lode_gold_1", "lode_gold_2"]),
        NodeKind::Pitch => of(&["lode_pitch_1", "lode_pitch_2"]),
    }
}

/// How far game strays from where it is hunted; a gatherer can reach that far.
const ROAM: f32 = 1.15;
const SPELL: f32 = 10.0;
const AMBLE: f32 = 0.45;

/// Where each beast of a herd is at home, and which way is outward from there:
/// all round the middle, or crowded to the open side of a wall.
fn lairs(id: u64, at: Vec2, many: u64, clear: impl Fn(Vec2) -> bool) -> Vec<(Vec2, f32)> {
    const SIDES: u64 = 12;
    const APART: f32 = 0.55;
    let first = seed(id, 2) * 6.0;
    let open: Vec<(Vec2, f32)> = (0..SIDES)
        .map(|k| first + k as f32 * std::f32::consts::TAU / SIDES as f32)
        .map(|round| (at + Vec2::new(round.sin(), round.cos()) * APART, round))
        .filter(|(spot, _)| clear(*spot))
        .collect();
    if open.is_empty() {
        return vec![(at, first)];
    }
    let mut out: Vec<(Vec2, f32)> = vec![open[0]];
    while (out.len() as u64) < many {
        let room = |spot: Vec2| out.iter().map(|o| o.0.distance(spot)).fold(f32::INFINITY, f32::min);
        let next = open.iter().copied().max_by(|a, b| room(a.0).total_cmp(&room(b.0)));
        // Those with no room of their own lie somewhere out of sight.
        let Some(next) = next.filter(|n| room(n.0) > APART * 0.9) else { break };
        out.push(next);
    }
    out
}

/// Where a beast is at a moment, a pure function of the clock: it wanders out
/// from its patch to somewhere clear, grazes, and wanders home. Every leg runs
/// through the middle, so none can cross ground that was not checked. `out` is
/// the side of the herd it keeps to, so that none walks through another.
fn amble(id: ActorId, home: Vec2, out: f32, clock: f32, clear: impl Fn(Vec2) -> bool) -> (Vec2, f32, bool) {
    let own = clock / SPELL + seed(id, 21) * 40.0;
    let spell = own.floor();
    let spot = |n: f32| {
        if n as i64 % 2 == 0 {
            return home;
        }
        let round = out + (seed(id, n as u64 * 2 + 30) - 0.5) * std::f32::consts::FRAC_PI_6;
        let away = Vec2::new(round.sin(), round.cos()) * ROAM * (0.45 + 0.55 * seed(id, n as u64 * 2 + 31));
        if clear(home + away) && clear(home + away * 0.5) { home + away } else { home }
    };
    let (from, to) = (spot(spell - 1.0), spot(spell));
    let leg = to - from;
    let gone = own.fract() * SPELL * AMBLE;
    let walking = gone < leg.length();
    let at = if walking { from + leg.normalize_or_zero() * gone } else { to };
    let facing = if leg.length() > 0.05 { yaw_toward(leg) } else { seed(id, spell as u64 + 7) * std::f32::consts::TAU };
    (at, facing, walking)
}

/// How far down a school swims, how far round, and how high one leaps out of it.
const DEEP: f32 = 0.13;
const ROUND: f32 = 1.25;
const LEAP: f32 = 0.42;
const LEAP_SECS: f32 = 0.9;
const LEAP_EVERY: f32 = 11.0;

struct Swim {
    at: Vec2,
    way: Vec2,
    /// Over the water, or under it.
    lift: f32,
    /// How steeply it rises.
    climb: f32,
}

/// Where a fish is at a moment, a pure function of the clock: round its school
/// with the others, and now and then out of the water.
fn swim(id: ActorId, school: u64, home: Vec2, clock: f32, room: f32, place: f32) -> Swim {
    let turning = if seed(school, 8) < 0.5 { 1.0 } else { -1.0 };
    // Laid out like seeds in a sunflower, so that none swims through another.
    const GOLDEN: f32 = 2.399_963;
    let reach = ROUND * room * place.sqrt();
    let phase = seed(school, 62) * std::f32::consts::TAU;
    let own = ((id >> EXTRA) as f32) * GOLDEN + 0.35 * (clock * 0.21 + seed(id, 61) * 40.0).sin();
    let turn = 0.62;
    let pace = turn * reach;
    let angle = turning * (turn * clock + own) + phase;
    let drift = Vec2::new((clock * 0.13 + phase).sin(), (clock * 0.17 + phase).cos()) * 0.16 * room;
    let (sin, cos) = angle.sin_cos();
    let spell = clock / LEAP_EVERY + seed(id, 64) * 7.0;
    let gone = spell.fract() * LEAP_EVERY / LEAP_SECS;
    let leaps = gone < 1.0 && seed(id, spell as u64 + 70) < 0.35;
    let (up, climb) =
        if leaps { (4.0 * gone * (1.0 - gone) * (LEAP + DEEP), 4.0 * (1.0 - 2.0 * gone) * (LEAP + DEEP) / LEAP_SECS / pace.max(0.3)) } else { (0.0, 0.0) };
    Swim { at: home + drift + Vec2::new(cos, sin) * reach, way: Vec2::new(-sin, cos) * turning, lift: up - DEEP, climb }
}

/// Camels in a caravan.
const STRING: u64 = 3;

/// How far behind the driver a camel walks.
fn strung(n: u64) -> f32 {
    long("driver") + n as f32 * long("string")
}

/// From the driver of a caravan to the last of his camels.
pub fn train() -> f32 {
    strung(STRING - 1)
}

/// The place this far back along a way walked, newest point first, and which way
/// it was walked there. Before its beginning the way runs on straight.
fn back_along(way: &[Vec2], straight: Vec2, mut behind: f32) -> (Vec2, Vec2) {
    let mut ahead = straight;
    for leg in way.windows(2) {
        let walked = leg[0] - leg[1];
        let long = walked.length();
        if long < 1e-3 {
            continue;
        }
        ahead = walked / long;
        if behind <= long {
            return (leg[0] - ahead * behind, ahead);
        }
        behind -= long;
    }
    (way[way.len() - 1] - ahead * behind, ahead)
}

/// One pass over the simulation's rows.
struct Describer<'a> {
    tick: u64,
    map: &'a GameMap,
    works: &'a Works,
    field: &'a HeightField,
    eyes: &'a Eyes<'a, 'a>,
    selection: &'a Selection,
    realms: HashMap<u64, (Livery, u8)>,
    places: HashMap<u64, Vec2>,
    /// Tiles nothing may grow on any more.
    built: std::collections::HashSet<(i32, i32)>,
    memory: &'a mut SyncMemory,
    scene: &'a mut ActorScene,
}

/// A building as this side knows it, whichever way it came to know.
struct Known {
    id: u64,
    owner: u64,
    kind: BuildingKind,
    at: Tile,
    facing: u8,
    level: u8,
    state: BuildState,
    health: f32,
    risen: f32,
    open: bool,
    fire: bool,
    busy: bool,
}

impl From<&Memory> for Known {
    fn from(m: &Memory) -> Self {
        let health = (m.hp as f32 / hp_at(m.kind, m.level).max(1) as f32).clamp(0.0, 1.0);
        Self {
            id: m.id,
            owner: m.owner,
            kind: m.kind,
            at: m.at,
            facing: m.facing,
            level: m.level,
            state: m.state,
            health,
            risen: health,
            open: m.open,
            fire: false,
            busy: false,
        }
    }
}

impl Describer<'_> {
    fn livery(&self, owner: u64) -> (Livery, u8) {
        self.realms
            .get(&owner)
            .copied()
            .unwrap_or((Livery { side: Side::Ayyubid, colour: NEUTRAL }, saladin_protocol::works::NEUTRAL))
    }

    fn own(&self, owner: u64) -> bool {
        self.eyes.all() || self.livery(owner).1 == self.eyes.team()
    }

    fn ground(&self, at: Vec2) -> Vec3 {
        Vec3::new(at.x, bed_height_at(self.field, at.x, at.y), at.y)
    }

    fn afloat(&self, at: Vec2) -> Vec3 {
        Vec3::new(at.x, water_height_at(self.field, at.x, at.y), at.y)
    }

    /// Whether water stands here or within half a tile: a cart needs that much room.
    fn wet(&self, at: Vec2) -> bool {
        const ROUND: [Vec2; 5] = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y];
        ROUND.map(|to| at + to * 0.5).into_iter().any(|p| height_at(self.field, p.x, p.y) - bed_height_at(self.field, p.x, p.y) > 0.02)
    }

    fn burst(&mut self, look: BurstLook, at: Vec3, toward: Vec3, force: f32) {
        self.scene.bursts.push(BurstDraw { look, at, toward, force });
    }

    /// Where the ground, a wall walk or a deck holds a body, and how high.
    fn stand(&self, body: &Body) -> Step {
        let at = flat(body.pos);
        let t = tile(at);
        let Some(cell) = self.works.cell(t).filter(|_| body.layer != Layer::Ground) else { return Step { at, lift: 0.0 } };
        let height = |c: &saladin_protocol::works::Cell, t: Tile| deck(c.kind, c.level, c.facing, t, at);
        let lift = height(cell, t);
        let walk = structure_look(cell.kind, cell.level).and_then(|look| CATALOGUE.structure(look).walk());
        let Some(walk) = walk else { return Step { at, lift } };
        if saladin_sim::structure_def(cell.kind).size != (1, 1) {
            let middle = self.places.get(&cell.id).copied().unwrap_or(at);
            return Step { at: middle + (at - middle).clamp_length_max(walk), lift };
        }
        let mut stands = at - flat(t.centre());
        let runs = self.memory.standing.get(&cell.id).filter(|draw| draw.slant.is_some()).and_then(|draw| aslant(draw.links));
        if let Some((middle, out)) = runs {
            // His row goes from tile to tile. He goes along the line.
            let off = (stands - middle).dot(out);
            return Step { at: flat(t.centre()) + stands - out * off * (1.0 - walk), lift };
        }
        // Along the walk he may go, and not over its sides.
        for (x, z) in STRAIGHT {
            let next = t.step(x, z);
            if self.works.cell(next).is_some_and(|c| c.kind == BuildingKind::Stair || height(c, next) > lift - LEVEL) {
                continue;
            }
            let out = Vec2::new(x as f32, z as f32);
            stands -= out * (stands.dot(out) - walk).max(0.0);
        }
        Step { at: flat(t.centre()) + stands, lift }
    }

    /// Where the steps are inside what stands here.
    fn stairs(&self, at: Vec2) -> Vec2 {
        let t = tile(at);
        let inside = self.works.cell(t).filter(|c| saladin_sim::structure_def(c.kind).size != (1, 1));
        inside.and_then(|c| self.places.get(&c.id).copied()).unwrap_or(flat(t.centre()))
    }

    /// How little a man likes to go to this ladder: how far off it is, and how many
    /// are on it.
    fn burden(&self, ladder: ActorId, off: f32) -> f32 {
        let on = self.memory.men.values().filter(|m| m.walker.ladder().is_some_and(|l| l.id == ladder));
        off + on.count() as f32 * LADDER_TURN
    }

    /// The ladder by which a man gets from one level to another.
    fn ladder(&mut self, from: Step, to: Step) -> Option<LadderDraw> {
        const GROUND: f32 = 0.05;
        if from.lift < GROUND {
            let near = self.scene.ladders.iter().filter(|l| l.up >= 1.0 && l.head.xz().distance(to.at) < LADDER_REACH);
            let burden = |l: &LadderDraw| self.burden(l.id, l.foot.xz().distance(from.at) + l.head.xz().distance(to.at));
            return near.map(|l| (burden(l), *l)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, l)| l);
        }
        if to.lift > GROUND {
            return None;
        }
        // One stands on that side already, or they let one down there.
        let edge = to.at - from.at.floor() - Vec2::splat(0.5);
        let mut best: Option<(f32, LadderDraw, ActorId)> = None;
        for l in self.scene.ladders.iter().filter(|l| l.up >= 1.0 && row_of(l.id) == l.id) {
            let there = (l.foot - l.head).xz().normalize_or_zero();
            let sides = [there, there.perp(), -there, -there.perp()].into_iter().enumerate();
            let Some((side, out)) = sides.max_by(|a, b| a.1.dot(edge).total_cmp(&b.1.dot(edge))) else { continue };
            let wall = l.head.xz() - there * LADDER_HEAD;
            let walk = l.head.y - sill() - self.ground(l.head.xz()).y;
            // The next tile that way, whether the wall runs straight or aslant.
            let foot = wall + out * 1.3;
            let clear = self.works.cell(Tile::new(foot.x as i32, foot.y as i32)).is_none();
            if wall.distance(from.at) > LADDER_REACH || (walk - from.lift).abs() > LEVEL || !clear {
                continue;
            }
            let draw = if side == 0 {
                *l
            } else {
                LadderDraw {
                    id: l.id | (side as u64) << EXTRA,
                    foot: self.ground(wall + out * LADDER_FOOT),
                    head: self.ground(wall + out * LADDER_HEAD) + Vec3::Y * (walk + sill()),
                    up: 1.0,
                }
            };
            let burden = self.burden(draw.id, draw.head.xz().distance(from.at) + draw.foot.xz().distance(to.at));
            if best.is_none_or(|b| burden < b.0) {
                best = Some((burden, draw, l.id));
            }
        }
        let (_, draw, of) = best?;
        if draw.id != of && !self.memory.hung.contains_key(&draw.id) {
            let hung = Hung { draw, of, since: self.tick };
            self.memory.hung.insert(draw.id, hung);
            self.scene.ladders.push(hung.now(self.tick));
        }
        Some(draw)
    }

    /// Takes a man on after his row, which stands here now.
    fn follow(&mut self, id: u64, before: Option<&Man>, now: Step) -> Walker {
        let Some(mut walker) = before.map(|b| b.walker.clone()) else { return Walker::new(now.at, now.lift) };
        if self.scene.again {
            return walker;
        }
        if walker.ladder().is_some_and(|l| !self.scene.ladders.iter().any(|s| s.id == l.id)) {
            walker.fall();
        }
        walker.hear(now);
        for _ in 0..(self.scene.step / TICK).round() as usize {
            let waits = walker.ladder().is_some()
                && self.memory.men.iter().any(|(other, man)| walker.waits_for(id, *other, &man.walker));
            if let Some((from, to)) = walker.go(waits) {
                let above = if to.lift > from.lift { to.at } else { from.at };
                let way = self.ladder(from, to).map_or_else(|| Way::Stairs(self.stairs(above)), Way::Ladder);
                walker.pass(from, to, way);
            }
        }
        walker
    }

    fn men(&mut self, rows: &SimRows, happened: &Happenings) {
        let companies: HashMap<u64, _> =
            rows.companies.iter().map(|(id, _, _, o, r, d, n)| (id.0, (o, r, d, n))).collect();
        let diggers = self.diggers(rows);
        let mut men = HashMap::with_capacity(self.memory.men.len());
        for (id, owner, body, health, soldier, member) in &rows.men {
            if !(self.own(owner.0) || self.eyes.spots(member.0) && self.eyes.sees(body.pos)) {
                continue;
            }
            let def = company_def(soldier.kind);
            let at = flat(body.pos);
            let before = self.memory.men.get(&id.0).cloned();
            let still = before.as_ref().is_none_or(|b| b.at.distance_squared(at) < 1e-5);
            let walker = self.follow(id.0, before.as_ref(), self.stand(body));
            let (stands, lift) = (walker.on.at, walker.on.lift);
            let mut foot = self.ground(stands);
            if def.domain == Domain::Sea {
                foot.y = water_height_at(self.field, at.x, at.y);
            }
            foot.y += lift;
            let bearer = soldier.slot == 0 && matches!(def.role, Role::Foot | Role::Missile);
            let look = match soldier.kind {
                _ if bearer => FigureLook::Bearer,
                CompanyKind::Sergeants | CompanyKind::SpearGuard if soldier.slot == 1 => FigureLook::Captain,
                kind => figure_look(kind),
            };
            let mouth = diggers.get(&id.0).filter(|_| still && soldier.target == 0 && soldier.down == 0).copied();
            // He has laid down his arms for a pick, or for a basket of earth.
            let look = if mouth.is_some() { FigureLook::Settler } else { look };
            let mut draw =
                FigureDraw::new(id.0, look, self.livery(owner.0).0, foot, heading_yaw(body.heading));
            if lift < 0.05 {
                draw.up = normal_at(self.field, at.x, at.y);
            }
            draw.activity = man_activity(soldier, companies.get(&member.0), still, lift > 0.5, self.tick);
            if let Some(mouth) = mouth.filter(|_| draw.activity == Activity::Idle) {
                draw.activity = Activity::Dig;
                draw.facing = yaw_toward(mouth - at);
            }
            draw.health = (health.hp as f32 / health.max.max(1) as f32).clamp(0.0, 1.0);
            draw.selected = self.selection.companies.contains(&member.0) || self.selection.other == Some(member.0);
            draw.standard = bearer || soldier.slot == 0 && def.role == Role::Horse;
            if draw.activity == Activity::Fight {
                draw.beat = beat(soldier.kind, soldier.cooldown, self.tick);
                if let Some(target) = self.places.get(&soldier.target)
                    && target.distance_squared(at) > 0.01
                {
                    draw.facing = yaw_toward(*target - at);
                }
            }
            if draw.activity == Activity::Down {
                draw.beat = Some(Beat { phase: 1.0 - f32::from(soldier.down) / f32::from(THROWN), seconds: THROWN_SECS });
            }
            draw.late = stands.distance(at);
            if let Some(l) = walker.rungs() {
                draw.activity = Activity::Climb;
                draw.selected = false;
                draw.facing = yaw_toward((l.head - l.foot).xz());
            } else if walker.late() {
                let way = before.as_ref().map_or(Vec2::ZERO, |b| stands - b.walker.on.at);
                if way.length_squared() > 1e-4 {
                    draw.facing = yaw_toward(way);
                }
            }
            let mut man = Man {
                hp: health.hp,
                cooldown: soldier.cooldown,
                reels_until: before.as_ref().map_or(0, |b| b.reels_until),
                down: soldier.down,
                at,
                walker,
            };
            if let Some(before) = before {
                if health.hp < before.hp {
                    let look = match def.role {
                        Role::Engine | Role::Hull => BurstLook::Chips,
                        _ if matches!(def.armor, ArmorClass::Mail | ArmorClass::Stone) && (health.hp + self.tick as i32) % 2 == 0 => {
                            BurstLook::Sparks
                        }
                        _ => BurstLook::Blood,
                    };
                    self.burst(look, foot + Vec3::Y * 0.6, Vec3::Y, 0.7);
                    man.reels_until = self.tick + STAGGER_TICKS;
                }
                let landed = |down: u8| down > 0 && f32::from(THROWN - down) >= f32::from(THROWN) * THROWN_FLIGHT;
                if landed(soldier.down) && !landed(before.down) {
                    self.burst(BurstLook::Dust, foot + Vec3::Y * 0.1, Vec3::Y, 1.4);
                }
                if soldier.cooldown > before.cooldown && draw.activity == Activity::Fight {
                    self.blow(soldier, &draw);
                }
            }
            // A ship half beaten to pieces burns until she is mended or goes down.
            if def.role == Role::Hull && draw.health < 0.45 && (self.tick + id.0).is_multiple_of(7) {
                let amid = foot + Vec3::new(0.0, 0.7, 0.0);
                self.burst(BurstLook::Smoke, amid, Vec3::Y, 1.6);
                self.burst(BurstLook::Fire, amid, Vec3::Y, 0.8);
            }
            if self.tick < man.reels_until && draw.activity == Activity::Idle && still {
                draw.activity = Activity::Stagger;
            }
            men.insert(id.0, man);
            self.scene.figures.push(draw);
        }
        for event in &happened.events {
            if let Event::Fell { soldier, .. } = event
                && self.memory.men.contains_key(soldier)
            {
                self.scene.fallen.push(*soldier);
            }
            if let Event::Thrown { soldier, at, .. } = event
                && men.contains_key(soldier)
                && self.eyes.sees(*at)
            {
                let at = self.ground(flat(*at));
                self.burst(BurstLook::Dust, at + Vec3::Y * 0.4, Vec3::Y, 2.4);
            }
            if let Event::Rammed { at, .. } = event
                && self.eyes.sees(*at)
            {
                let at = flat(*at);
                let at = Vec3::new(at.x, water_height_at(self.field, at.x, at.y), at.y);
                self.burst(BurstLook::Splash, at, Vec3::Y, 3.0);
                self.burst(BurstLook::Chips, at + Vec3::Y * 0.4, Vec3::Y, 3.0);
            }
        }
        self.memory.men = men;
    }

    /// The moment a weapon that throws nothing comes down.
    fn blow(&mut self, soldier: &Soldier, draw: &FigureDraw) {
        let Some(target) = self.places.get(&soldier.target).copied() else { return };
        let there = self.ground(target) + Vec3::Y * 0.5;
        let short = there + (draw.at - there).normalize_or_zero() * 0.45;
        if soldier.kind == CompanyKind::Ram {
            self.burst(BurstLook::Debris, short, draw.at - there, 2.0);
            self.burst(BurstLook::Dust, short, draw.at - there, 2.0);
        }
    }

    fn ladders(&mut self, rows: &SimRows) {
        for (id, building, ladder) in &rows.ladders {
            let (wall, foot) = (flat(building.at.centre()), flat(ladder.foot.centre()));
            let out = (foot - wall).normalize_or_zero();
            if !self.eyes.sees(ladder.foot.centre()) {
                continue;
            }
            let walk = deck(building.kind, building.level, building.facing, building.at, wall);
            let runs = self.memory.standing.get(&id.0).filter(|draw| draw.slant.is_some()).and_then(|draw| aslant(draw.links));
            let (wall, out) = match runs {
                Some((middle, face)) => (wall + middle, face * face.dot(out).signum()),
                None => (wall, out),
            };
            self.scene.ladders.push(LadderDraw {
                id: id.0,
                foot: self.ground(wall + out * LADDER_FOOT),
                head: self.ground(wall + out * LADDER_HEAD) + Vec3::Y * (walk + sill()),
                up: (ladder.done / LADDER_SECS).to_num(),
            });
        }
        let raised = &self.scene.ladders;
        self.memory.hung.retain(|_, hung| raised.iter().any(|l| l.id == hung.of));
        self.scene.ladders.extend(self.memory.hung.values().map(|hung| hung.now(self.tick)));
    }

    /// The men nearest the mouth of each gallery, who take their turn in it, and
    /// where that mouth is.
    fn diggers(&self, rows: &SimRows) -> HashMap<u64, Vec2> {
        const SHIFT: usize = 5;
        const REACH: f32 = 2.4;
        let mut out = HashMap::new();
        for (_, _, mine) in rows.mines.iter().filter(|(_, b, _)| b.kind != BuildingKind::Keep) {
            let mouth = flat(mine.mouth.centre());
            let mut near: Vec<(f32, u64)> = rows
                .men
                .iter()
                .filter(|(_, owner, _, _, s, _)| {
                    owner.0 == mine.by && s.slot != 0 && matches!(company_def(s.kind).role, Role::Foot)
                })
                .map(|(id, _, body, ..)| (flat(body.pos).distance(mouth), id.0))
                .filter(|(far, _)| *far < REACH)
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            out.extend(near.into_iter().take(SHIFT).map(|(_, id)| (id, mouth)));
        }
        out
    }

    /// A shed over the mouth of every gallery, and more earth beside it the
    /// further in the diggers are.
    fn galleries(&mut self, rows: &SimRows) {
        for (id, b, mine) in rows.mines.iter().filter(|(_, b, _)| b.kind != BuildingKind::Keep) {
            if !self.eyes.sees(mine.mouth.centre()) {
                continue;
            }
            let Some(secs) = saladin_sim::fortress::sap_secs(b.kind, b.level) else { continue };
            let done: f32 = (mine.done / secs).to_num();
            let mouth = flat(mine.mouth.centre());
            let near = |v: f32, lo: i32, len: i32| v.clamp(lo as f32, (lo + len) as f32);
            let (wide, deep) = saladin_sim::placement::turned(b.def().size, b.facing);
            let wall = Vec2::new(near(mouth.x, b.at.tx, wide), near(mouth.y, b.at.ty, deep));
            let inward = (wall - mouth).normalize_or(Vec2::Y);
            let (livery, _) = self.livery(mine.by);
            let shed = StructureDraw::new(id.0 | GALLERY << EXTRA, StructureLook::Gallery, livery, self.ground(mouth), yaw_toward(inward));
            self.scene.structures.push(shed);
            let along = inward.perp();
            // Along the foot of the wall, out of the way of whoever digs.
            let heaps = [along * 0.98 + inward * 0.06, -along * 0.98 + inward * 0.02, along * 1.82 + inward * 0.1];
            for (n, off) in heaps.into_iter().enumerate().take(1 + (done * 3.0) as usize) {
                let foot = self.ground(mouth + off);
                let id = id.0 | (GALLERY + 1 + n as u64) << EXTRA;
                self.scene.structures.push(StructureDraw::new(id, StructureLook::Spoil, livery, foot, n as f32 * 2.1));
            }
            if (self.tick + id.0).is_multiple_of(24) {
                self.burst(BurstLook::Dust, shed.at + Vec3::Y * 0.2, Vec3::new(-inward.x, 0.4, -inward.y), 1.0);
            }
        }
    }

    fn leaders(&mut self, rows: &SimRows) {
        for (id, owner, body, health, leader) in &rows.leaders {
            let seen = self.own(owner.0) || self.eyes.spots(id.0) && self.eyes.sees(body.pos);
            if !seen || leader.fate != Fate::Free {
                continue;
            }
            let (livery, _) = self.livery(owner.0);
            let stands = self.stand(body);
            let mut draw =
                FigureDraw::new(id.0, FigureLook::Commander, livery, self.ground(stands.at) + Vec3::Y * stands.lift, heading_yaw(body.heading));
            draw.up = normal_at(self.field, stands.at.x, stands.at.y);
            draw.health = (health.hp as f32 / health.max.max(1) as f32).clamp(0.0, 1.0);
            draw.standard = true;
            draw.selected = self.selection.commander && self.own(owner.0) || self.selection.other == Some(id.0);
            self.scene.figures.push(draw);
        }
    }

    /// A driver, and his camels strung out behind him along the way they came.
    fn caravans(&mut self, rows: &SimRows) {
        for (id, owner, body, caravan) in &rows.caravans {
            if !(self.own(owner.0) || self.eyes.spots(id.0) && self.eyes.sees(body.pos)) {
                continue;
            }
            let livery = self.livery(owner.0).0;
            let head = flat(body.pos);
            let come = caravan.route[..usize::from(caravan.next).min(caravan.route.len())].iter().rev().map(|&p| flat(p));
            let way: Vec<Vec2> = std::iter::once(head).chain(come).collect();
            let straight = (Quat::from_rotation_y(heading_yaw(body.heading)) * Vec3::Z).xz();
            let mut walks = |n: u64, look: FigureLook, behind: f32| {
                let (at, ahead) = back_along(&way, straight, behind);
                let mut draw = FigureDraw::new(id.0 | n << EXTRA, look, livery, self.ground(at), yaw_toward(ahead));
                draw.up = normal_at(self.field, at.x, at.y);
                draw.selected = self.selection.other == Some(id.0);
                self.scene.figures.push(draw);
            };
            walks(0, FigureLook::Settler, 0.0);
            for n in 0..STRING {
                walks(n + 1, FigureLook::Camel, strung(n));
            }
        }
    }

    fn settlers(&mut self, rows: &SimRows) {
        let mut strides = HashMap::with_capacity(self.memory.strides.len());
        for (id, owner, body, health, settler) in &rows.settlers {
            if !(self.own(owner.0) || self.eyes.spots(id.0) && self.eyes.sees(body.pos)) {
                continue;
            }
            let to = flat(body.pos);
            let mut stride =
                self.memory.strides.get(&id.0).copied().unwrap_or(Stride { from: to, to, since: self.tick });
            if stride.to != to {
                let from = stride.at(self.tick - 1);
                // Coming out of a door is not a walk through the wall.
                let from = if from.distance(to) > 2.5 { to } else { from };
                stride = Stride { from, to, since: self.tick };
            }
            strides.insert(id.0, stride);
            let at = stride.at(self.tick);
            let walking = at != to;
            let mut draw =
                FigureDraw::new(id.0, FigureLook::Settler, self.livery(owner.0).0, self.ground(at), heading_yaw(body.heading));
            draw.up = normal_at(self.field, at.x, at.y);
            if walking && stride.from != to {
                draw.facing = yaw_toward(to - stride.from);
            } else {
                draw.activity = labour(settler, id.0);
                let ground = || self.memory.deposits.get(&settler.work).map(|d| d.draw.at.xz());
                let subject = self.places.get(&settler.work).copied().or_else(ground).filter(|_| draw.activity != Activity::Idle);
                if let Some(subject) = subject
                    && settler.calling != Calling::Farming
                    && subject.distance_squared(at) > 0.04
                {
                    draw.facing = yaw_toward(subject - at);
                }
            }
            draw.load = settler.load.filter(|(_, n)| *n > 0).map(|(good, _)| load(good));
            draw.health = (health.hp as f32 / health.max.max(1) as f32).clamp(0.0, 1.0);
            draw.selected = self.selection.settlers.contains(&id.0) || self.selection.other == Some(id.0);
            if let Errand::Afloat(trip) = settler.errand {
                self.boat(draw, trip.leg, settler.timer);
                continue;
            }
            self.scene.figures.push(draw);
        }
        self.memory.strides = strides;
    }

    /// A fisher in his boat, and his net when it is out.
    fn boat(&mut self, mut man: FigureDraw, leg: Leg, timer: u16) {
        use std::f32::consts::{FRAC_PI_2, PI};
        let id = man.id;
        man.at = self.afloat(man.at.xz());
        man.up = Vec3::Y;
        man.load = None;
        let mut boat = FigureDraw::new(id | 1 << EXTRA, FigureLook::Skiff, man.livery, man.at, man.facing);
        // The ring goes round the boat, where it can be seen.
        boat.selected = std::mem::take(&mut man.selected);
        let seconds = if leg == Leg::Netting { PULL } else { STROKE };
        let phase = (self.tick as f32 * TICK / seconds + seed(id, 9)).fract();
        (boat.beat, man.beat) = (Some(Beat { phase, seconds }), Some(Beat { phase, seconds }));
        if leg == Leg::Netting {
            (boat.activity, man.activity) = (Activity::Haul, Activity::Haul);
            // Over whichever side the fish are.
            let schools = self.memory.deposits.values().filter(|d| d.kind == NodeKind::Fish).map(|d| d.draw.at.xz() - man.at.xz());
            let fish = schools.min_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or_default();
            let left = Vec2::new(boat.facing.cos(), -boat.facing.sin());
            man.facing = boat.facing + if fish.dot(left) < 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 };
            let left = (f32::from(timer) * WORK_TICKS * TICK / NET_SECS.to_num::<f32>()).clamp(0.0, 1.0);
            // Thrown wide, then drawn in to the side.
            let wide = long("net") * 0.5 * ((1.0 - left) * 12.0).clamp(0.2, 1.0) * (0.3 + 0.7 * (left * 1.2).min(1.0));
            let beam = FigureLook::Skiff.hull().unwrap_or_default().0.x;
            let over = Vec2::new(man.facing.sin(), man.facing.cos()) * (beam + wide);
            self.scene.props.push(PropDraw {
                id: id | 2 << EXTRA,
                look: "cast_net",
                at: self.afloat(man.at.xz() + over),
                turn: Quat::from_rotation_y(seed(id, 10) * PI),
                scale: Vec3::new(wide, 1.0, wide),
                tint: Vec3::ONE,
            });
        } else {
            (boat.activity, man.activity) = (Activity::Row, Activity::Row);
            man.facing = boat.facing + PI;
        }
        self.scene.figures.extend([boat, man]);
    }

    /// A school going round, with gulls over it where it is in the sea.
    fn school(&mut self, id: u64, look: FigureLook, home: Vec2, share: f32, seen: bool) {
        let whole = if look == FigureLook::Carp { 12.0 } else { 9.0 };
        let clock = self.tick as f32 * TICK;
        // Beside a beach they keep to the deeper side.
        let around = (0..8).map(|n| home + Vec2::from_angle(n as f32 * std::f32::consts::FRAC_PI_4) * ROUND);
        let shallow = around.clone().any(|at| self.draught(at) < DEEP * 2.5);
        let deepest = around.max_by(|a, b| self.draught(*a).total_cmp(&self.draught(*b)));
        let (home, room) = if shallow { (deepest.unwrap_or(home), 0.6) } else { (home, 1.0) };
        let alive = (whole * share * room).ceil() as u64;
        for n in 0..alive {
            let own = id | (n + 1) << EXTRA;
            let place = (n as f32 + 0.5) / alive as f32;
            let now = swim(own, id, home, clock, room, place);
            if self.draught(now.at) < DEEP * 1.6 {
                continue;
            }
            let mut at = self.afloat(now.at);
            if seen && (now.lift > 0.0) != (swim(own, id, home, clock - TICK, room, place).lift > 0.0) {
                self.burst(BurstLook::Splash, at, Vec3::Y, 0.3);
            }
            at.y += now.lift;
            let mut draw = FigureDraw::new(own, look, Livery::default(), at, yaw_toward(now.way));
            let back = Vec3::new(-now.way.x, 0.0, -now.way.y);
            draw.up = (Vec3::Y + back * now.climb.clamp(-1.4, 1.4)).normalize();
            self.scene.figures.push(draw);
        }
        if look == FigureLook::Tunny && share > 0.4 {
            for n in 0..2 {
                let own = id | (whole as u64 + n + 1) << EXTRA;
                let way = if n == 0 { 1.0 } else { -1.0 };
                let round = clock * way * (0.5 + 0.15 * seed(own, 1)) + seed(own, 2) * std::f32::consts::TAU;
                let reach = 1.0 + 0.7 * seed(own, 3);
                let out = Vec2::from_angle(round);
                let mut at = self.afloat(home + out * reach);
                at.y += 1.7 + 0.8 * seed(own, 4) + 0.35 * (clock * 0.6 + n as f32).sin();
                let mut draw = FigureDraw::new(own, FigureLook::Gull, Livery::default(), at, yaw_toward(out.perp() * way));
                draw.up = Vec3::new(-out.x * 0.35, 1.0, -out.y * 0.35).normalize();
                self.scene.figures.push(draw);
            }
        }
    }

    fn structures(&mut self, rows: &SimRows) {
        let at_work: HashSet<u64> = rows
            .settlers
            .iter()
            .filter(|(.., s)| s.errand == Errand::Working && s.calling == Calling::Craft)
            .map(|(.., s)| s.work)
            .collect();
        let mut known: Vec<Known> = Vec::new();
        for (id, owner, b, health, raising, gate, _, fire, yard, shop) in &rows.buildings {
            if !self.own(owner.0) || (b.state == BuildState::Blueprint && !self.eyes.mine(self.livery(owner.0).1)) {
                continue;
            }
            let labour = b.def().labour.to_num::<f32>().max(0.1);
            known.push(Known {
                id: id.0,
                owner: owner.0,
                kind: b.kind,
                at: b.at,
                facing: b.facing,
                level: b.level,
                state: b.state,
                health: (health.hp as f32 / health.max.max(1) as f32).clamp(0.0, 1.0),
                risen: raising.map_or(1.0, |r| r.done.to_num::<f32>() / labour),
                open: gate.is_some_and(|g| g.open),
                fire,
                busy: match (yard, shop) {
                    (Some(yard), _) => !yard.queue.is_empty(),
                    (None, Some(shop)) => !shop.paused && at_work.contains(&id.0),
                    (None, None) => true,
                },
            });
        }
        if !self.eyes.all() {
            known.extend(self.eyes.memory().iter().filter(|m| !self.own(m.owner)).map(Known::from));
        }
        let tops = |of: &dyn Fn(BuildState) -> bool| -> HashMap<Tile, u8> {
            let pieces = known.iter().filter(|k| joins(k.kind) && of(k.state));
            pieces.flat_map(|k| saladin_sim::placement::covered(k.kind, k.at, k.facing).map(|t| (t, top(k.kind, k.level)))).collect()
        };
        let raised = |state| matches!(state, BuildState::Standing | BuildState::Rising);
        let joined = tops(&raised);
        // A drawing runs on to what stands; what stands waits for the drawing.
        let drawn = tops(&|state| raised(state) || state == BuildState::Blueprint);
        let walled = |t: Tile, of: &HashMap<Tile, u8>| of.get(&t).is_some_and(|&h| h != u8::MAX && h > 0);
        let fallen = known.iter().filter(|k| joins(k.kind) && k.state == BuildState::Rubble);
        let fallen: HashSet<Tile> = fallen.flat_map(|k| saladin_sim::placement::covered(k.kind, k.at, k.facing)).collect();
        let stairs = known.iter().filter(|k| k.kind == BuildingKind::Stair && k.state != BuildState::Rubble);
        let stairs: HashSet<Tile> = stairs.map(|k| k.at).collect();
        let mut homes: HashMap<u64, usize> = HashMap::new();
        for k in known.iter().filter(|k| k.kind == BuildingKind::House && k.state == BuildState::Standing) {
            *homes.entry(k.owner).or_default() += 1;
        }
        let mut standing = HashMap::with_capacity(self.memory.standing.len());
        let mut built = std::collections::HashSet::new();
        for k in known {
            let at = drawn_centre(k.kind, k.at, k.facing);
            if k.state != BuildState::Blueprint {
                // Models overhang their plot, so growth keeps a tile off them.
                let around = match k.kind {
                    BuildingKind::Noria => 2,
                    // A bush over its hatch hides it from its own lord too.
                    BuildingKind::Postern => 1,
                    kind => i32::from(husbandry(kind).is_none() && saladin_sim::structure_def(kind).size.0 > 1),
                };
                for t in saladin_sim::placement::covered(k.kind, k.at, k.facing) {
                    for (dx, dz) in (-around..=around).flat_map(|dx| (-around..=around).map(move |dz| (dx, dz))) {
                        built.insert(t.step(dx, dz));
                    }
                }
            }
            let Some(look) = structure_look(k.kind, k.level) else {
                if matches!(k.state, BuildState::Standing | BuildState::Rising) {
                    let done = if k.state == BuildState::Standing { 1.0 } else { k.risen.clamp(0.0, 1.0) };
                    let wet = self.works.cell(k.at).is_some_and(|c| c.flooded);
                    self.scene.grounds.push(GroundDraw { look: ground_look(k.kind), at, slant: None, done, wet, fire: k.fire });
                }
                continue;
            };
            let (livery, _) = self.livery(k.owner);
            let mut draw = StructureDraw::new(k.id, look, livery, self.ground(at), structure_yaw(k.kind, k.facing));
            draw.selected = self.selection.building == Some(k.id) || self.selection.other == Some(k.id);
            draw.stage = match k.state {
                BuildState::Blueprint => Stage::Laid,
                BuildState::Rising => Stage::Rising(k.risen.clamp(0.02, 1.0)),
                BuildState::Standing => Stage::Standing,
                BuildState::Rubble => Stage::Rubble,
            };
            if k.state == BuildState::Standing {
                draw.health = k.health;
                draw.busy = k.busy;
            }
            draw.fire = f32::from(k.fire);
            draw.open = k.open;
            if matches!(k.kind, BuildingKind::Wall | BuildingKind::Palisade) {
                let along = if k.state == BuildState::Blueprint { &drawn } else { &joined };
                draw.links = links(k.at, k.kind == BuildingKind::Palisade, |t| along.get(&t).is_some_and(|&t| t >= top(k.kind, k.level)));
                draw.torn = links(k.at, false, |t| fallen.contains(&t));
                let mine = Some(top(k.kind, k.level));
                draw.slant = slant(
                    k.at,
                    |t| along.get(&t).copied() == mine,
                    |t| along.get(&t).is_some_and(|&h| Some(h) != mine) || fallen.contains(&t) || stairs.contains(&t),
                );
                if k.kind == BuildingKind::Wall {
                    let lower = |t: Tile| walled(t, along) && self.ground(flat(t.centre())).y < draw.at.y - SEAM;
                    draw.drops = links(k.at, true, lower) & draw.links;
                    draw.roots = roots(k.at, |t| along.get(&t) == Some(&u8::MAX), |t| walled(t, along));
                }
            }
            standing.insert(k.id, draw);
            self.scene.structures.push(draw);
            if draw.stage == Stage::Standing && !k.fire {
                self.live(&draw, homes.get(&k.owner).copied().unwrap_or(0));
            }
        }
        let dug: HashMap<Tile, GroundLook> = self.scene.grounds.iter().map(|g| (tile(g.at), g.look)).collect();
        for ground in &mut self.scene.grounds {
            let (t, like) = (tile(ground.at), |n: Tile| dug.get(&n) == Some(&ground.look));
            if slant(t, like, |_| false).is_some() {
                ground.slant = aslant(links(t, true, like)).map(|(middle, _)| middle);
                ground.at += ground.slant.unwrap_or_default();
            }
        }
        for (id, draw) in std::mem::replace(&mut self.memory.standing, standing) {
            if self.memory.standing.contains_key(&id) || matches!(draw.stage, Stage::Laid | Stage::Rubble) {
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
        let deserted: Vec<u64> = self.memory.lives.keys().copied().filter(|id| {
            self.memory.standing.get(id).is_none_or(|draw| draw.stage != Stage::Standing || draw.fire > 0.0)
        }).collect();
        for id in deserted {
            self.memory.lives.remove(&id);
            (0..town_life::MOST as u64).for_each(|n| self.scene.standing.take(id | (town_life::FIRST + n) << EXTRA));
        }
        let (tick, works) = (self.tick, self.works);
        self.memory.ruins.retain(|ruin| ruin.until > tick && works.cell(tile(ruin.draw.at.xz())).is_none());
        // What was alight when it fell smoulders on.
        for n in 0..self.memory.ruins.len() {
            let Ruin { draw, until } = self.memory.ruins[n];
            if draw.health < 0.42 && until > tick + RUIN_TICKS / 2 && (tick + draw.id) % 16 == 0 {
                self.burst(BurstLook::Smoke, draw.at + Vec3::Y * 0.4, Vec3::Y, 2.0);
            }
        }
        self.scene.structures.extend(self.memory.ruins.iter().map(|ruin| ruin.draw));
        self.built = built.into_iter().map(|t| (t.tx, t.ty)).collect();
    }

    /// Fires, carts, washing, fowls and idlers about a building, wherever nothing
    /// else is in their way.
    fn live(&mut self, draw: &StructureDraw, homes: usize) {
        let side = draw.livery.side;
        let life = Life { look: draw.look, side, homes, works: self.works.version, found: self.memory.deposits.len() };
        if self.memory.lives.insert(draw.id, life) == Some(life) {
            return;
        }
        let turn = Quat::from_rotation_y(draw.facing);
        // Nobody spreads a rug on a pool of pitch or strings washing over a quarry.
        let taken: Vec<(Vec2, f32)> = self.memory.deposits.values().filter_map(|d| {
            let room = match d.kind {
                NodeKind::Stone | NodeKind::Iron | NodeKind::Gold | NodeKind::Pitch => 1.6,
                NodeKind::Timber => 0.7,
                NodeKind::Fish | NodeKind::Herd => return None,
            };
            let at = d.draw.at.xz();
            (at.distance(draw.at.xz()) < 8.0).then_some((at, room))
        }).collect();
        let mut pieces = town_life::about(draw.look, side, draw.id).iter();
        for n in 0..town_life::MOST as u64 {
            let id = draw.id | (town_life::FIRST + n) << EXTRA;
            let piece = pieces.next().filter(|p| p.homes <= homes).and_then(|p| {
                let at = draw.at.xz() + (turn * p.place(draw.look).extend(0.0).xzy()).xz();
                let t = tile(at);
                // Its own yard may hold it, but nobody else's.
                let free = self.works.cell(t).is_none_or(|c| c.id == draw.id) && self.map.passable(Domain::Land, t) && !self.wet(at)
                    && taken.iter().all(|(there, room)| there.distance(at) > *room);
                free.then(|| PropDraw {
                    id,
                    look: p.look(side),
                    at: self.ground(at),
                    turn: turn * Quat::from_rotation_y(p.turn),
                    scale: Vec3::ONE,
                    tint: Vec3::ONE,
                })
            });
            match piece {
                Some(piece) => self.scene.standing.set(piece),
                None => self.scene.standing.take(id),
            }
        }
    }

    /// Places everybody knows of from the start; the marches name them.
    fn sites(&mut self, rows: &SimRows) {
        for (id, owner, site) in &rows.sites {
            let middle = flat(site.at.centre());
            let (livery, _) = self.livery(owner.0);
            for (n, part) in (0u64..).zip(landmarks::parts(site.kind, id.0, owner.0 != 0)) {
                let foot = self.ground(middle + part.at);
                let mut draw = StructureDraw::new(id.0 | n << EXTRA, part.look, livery, foot, part.yaw);
                draw.busy = true;
                draw.selected = self.selection.other == Some(id.0);
                self.scene.structures.push(draw);
            }
            let clear = landmarks::clearing(site.kind);
            for (x, z) in (-clear..=clear).flat_map(|x| (-clear..=clear).map(move |z| (x, z))) {
                if x * x + z * z <= clear * clear {
                    self.built.insert((site.at.tx + x, site.at.ty + z));
                }
            }
        }
    }

    fn crops(&mut self, rows: &SimRows) {
        for (id, owner, b, .., field, _, _, _) in &rows.buildings {
            let Some(field) = field.filter(|_| b.standing()) else { continue };
            let live = self.own(owner.0) || self.eyes.sees(b.centre());
            let before = self.memory.crops.get(&id.0).copied();
            let (stage, grown) = if live {
                let grown = (field.crop as f32 / field.cap.max(1) as f32).clamp(0.0, 1.0);
                let before = before.map_or(0, |b| b.0);
                if b.kind == BuildingKind::Orchard { grove(field, grown, before) } else { (crop_stage(grown, field, before), grown) }
            } else if let Some(before) = before {
                before
            } else if self.eyes.memory().iter().any(|m| m.id == id.0 && m.state == BuildState::Standing) {
                // Known to stand there, its crop never seen: in leaf, for all anyone knows.
                (if b.kind == BuildingKind::Orchard { 0 } else { GREEN }, 1.0)
            } else {
                continue;
            };
            if live {
                self.memory.crops.insert(id.0, (stage, grown));
            }
            let middle = flat(b.centre());
            for (n, (x, z)) in (0u64..).zip([(1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]) {
                let trees = b.kind == BuildingKind::Orchard;
                self.scene.props.push(PropDraw {
                    id: id.0 | (n + 1) << EXTRA,
                    look: if trees { GROVE_STAGES[stage] } else { CROP_STAGES[stage] },
                    at: self.ground(middle + Vec2::new(x, z)),
                    turn: if trees { Quat::from_rotation_y((id.0 + n) as f32 * std::f32::consts::FRAC_PI_2) } else { Quat::IDENTITY },
                    scale: if trees { Vec3::new(0.6 + 0.4 * grown, grown, 0.6 + 0.4 * grown) } else { Vec3::new(1.0, crop_rise(stage, grown), 1.0) },
                    tint: Vec3::ONE,
                });
            }
        }
    }

    /// A deposit never seen before, dressed for the ground it lies on.
    fn deposit(&self, id: u64, node: &Node) -> Deposit {
        let at = flat(node.at);
        let salt = |n: u64| seed(id, 40 + n);
        let roll = (salt(0) * 997.0) as usize;
        let look = find(node.kind, self.map.tile(tile(at)).cover, roll);
        let mut foot = self.ground(at);
        let mut turn = Quat::from_rotation_y(salt(1) * std::f32::consts::TAU);
        match node.kind {
            NodeKind::Fish => foot = self.afloat(at),
            NodeKind::Stone | NodeKind::Iron | NodeKind::Gold | NodeKind::Pitch => {
                // Outcrops settle into a slope rather than perch on it.
                let lean = Vec3::Y.lerp(normal_at(self.field, at.x, at.y), 0.75).normalize();
                turn = Quat::from_rotation_arc(Vec3::Y, lean) * turn;
                foot.y -= 0.04;
            }
            NodeKind::Timber | NodeKind::Herd => {}
        }
        let wood = node.kind == NodeKind::Timber;
        let spread = if wood { 0.45 } else { 0.18 };
        let girth = 1.0 + (salt(2) - 0.5) * spread * 1.2;
        let tall = 1.0 + (salt(3) - 0.5) * spread * 2.0;
        let warm = (salt(4) - 0.5) * if wood { 0.22 } else { 0.08 };
        let tint = Vec3::new(1.0 + warm, 1.0 + warm * 0.3, 1.0 - warm * 0.5);
        let name = if let Find::Prop(name) = look { name } else { "carcass_deer" };
        let draw = PropDraw { id, look: name, at: foot, turn, scale: Vec3::new(girth, tall, girth), tint };
        Deposit { look, draw, kind: node.kind, share: 1.0 }
    }

    fn deposits(&mut self, rows: &SimRows) {
        let hunted: HashSet<u64> =
            rows.settlers.iter().filter(|(.., s)| s.errand != Errand::Idle).map(|(.., s)| s.work).collect();
        let nodes = rows.nodes.iter().len();
        let survey = Survey { sight: self.eyes.looked(), team: self.eyes.team(), all: self.eyes.all(), nodes };
        if self.memory.surveyed.replace(survey) == Some(survey) {
            for (_, id, node) in rows.dug.iter().filter_map(|e| rows.nodes.get(e).ok()) {
                self.look_at(id.0, node);
            }
        } else {
            self.survey(rows);
        }
        for e in std::mem::take(&mut self.memory.restless) {
            let Ok((_, id, node)) = rows.nodes.get(e) else { continue };
            self.memory.restless.push(e);
            let Some(known) = self.memory.deposits.get(&id.0).copied() else { continue };
            let seen = self.eyes.sees(node.at);
            match known.look {
                Find::Herd(look) if seen => self.herd(id.0, look, flat(node.at), known.share, hunted.contains(&id.0)),
                Find::School(look) if self.memory.watched.has(flat(node.at)) => self.school(id.0, look, flat(node.at), known.share, seen),
                _ => {}
            }
        }
    }

    /// What there is of a deposit, as far as this side can tell.
    fn look_at(&mut self, id: u64, node: &Node) {
        let known = match self.memory.deposits.get(&id) {
            Some(known) => *known,
            None if node.kind == NodeKind::Timber || self.eyes.knows(node.at) => self.deposit(id, node),
            None => return,
        };
        let share = if self.eyes.sees(node.at) { (node.left as f32 / node.cap.max(1) as f32).clamp(0.0, 1.0) } else { known.share };
        let known = Deposit { share, ..known };
        self.memory.deposits.insert(id, known);
        if !matches!(node.kind, NodeKind::Herd | NodeKind::Fish) {
            self.scene.standing.set(self.lying(&known));
        }
    }

    /// Looks at every deposit there is, and at the places of those that are gone.
    fn survey(&mut self, rows: &SimRows) {
        let mut present = HashSet::with_capacity(self.memory.deposits.len());
        self.memory.restless.clear();
        for (e, id, node) in &rows.nodes {
            present.insert(id.0);
            self.look_at(id.0, node);
            if matches!(node.kind, NodeKind::Herd | NodeKind::Fish) {
                self.memory.restless.push(e);
            }
        }
        let gone: Vec<Deposit> =
            self.memory.deposits.iter().filter(|(id, _)| !present.contains(*id)).map(|(_, d)| *d).collect();
        for deposit in gone {
            let at = deposit.draw.at;
            let spot = V2::new(saladin_sim::Fx::from_num(at.x), saladin_sim::Fx::from_num(at.z));
            if self.eyes.sees(spot) {
                self.memory.deposits.remove(&deposit.draw.id);
                self.scene.standing.take(deposit.draw.id);
                self.burst(BurstLook::Dust, at + Vec3::Y * 0.2, Vec3::Y, 1.5);
            } else if let Find::Prop(_) = deposit.look {
                self.scene.standing.set(self.lying(&deposit));
            }
        }
        let SyncMemory { deposits, standing, .. } = &*self.memory;
        let astray = |id: &u64| if row_of(*id) == *id { !deposits.contains_key(id) } else { !standing.contains_key(&row_of(*id)) };
        let strays: Vec<u64> = self.scene.standing.iter().map(|d| d.id).filter(astray).collect();
        strays.into_iter().for_each(|id| self.scene.standing.take(id));
    }

    fn lying(&self, deposit: &Deposit) -> PropDraw {
        let base = deposit.draw;
        PropDraw { scale: base.scale * (0.5 + 0.5 * deposit.share), ..base }
    }

    fn herd(&mut self, id: u64, look: FigureLook, at: Vec2, share: f32, hunted: bool) {
        let whole = if look == FigureLook::Boar { 2 } else { 3 };
        let felled = share < 1.0;
        let alive = if felled { ((whole - 1) as f32 * share) as u64 } else { whole };
        let clock = self.tick as f32 * TICK;
        let (map, works) = (self.map, self.works);
        let muzzle = long("muzzle");
        let clear = |spot: Vec2| {
            [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y].into_iter().all(|side| {
                let t = tile(spot + side * muzzle);
                map.passable(Domain::Land, t) && works.cell(t).is_none()
            })
        };
        for (n, (home, out)) in (0..alive).zip(lairs(id, at, whole, clear)) {
            let own = id | (n + 1) << EXTRA;
            let (spot, facing, walking) = amble(own, home, out, clock, clear);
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
                look: if look == FigureLook::Boar { "carcass_boar" } else { "carcass_deer" },
                at: self.ground(at),
                turn: Quat::from_rotation_y(seed(id, 5) * std::f32::consts::TAU),
                scale: Vec3::splat(0.7 + 0.3 * share),
                tint: Vec3::ONE,
            });
        }
    }

    /// Where the companies in hand are bound, and where a building sends its men.
    fn marks(&mut self, rows: &SimRows) {
        for (id, owner, _, orders, route, ..) in &rows.companies {
            if !self.own(owner.0) || !self.selection.companies.contains(&id.0) {
                continue;
            }
            let bound = (!route.arrived).then_some(&orders.now);
            for order in bound.into_iter().chain(&orders.queue) {
                let at = self.ground(flat(order.at));
                self.scene.rings.push(RingDraw { at, radius: 0.55, colour: ROUTE, dashed: true });
            }
        }
        let Some((id, owner, b, .., yard, _)) =
            self.selection.building.and_then(|id| rows.buildings.iter().find(|row| row.0.0 == id))
        else {
            return;
        };
        if let Some(rally) = yard.and_then(|yard| yard.rally)
            && flat(rally).distance(flat(b.centre())) > 1.0
        {
            let (livery, _) = self.livery(owner.0);
            self.scene.banners.push(BannerDraw { id: id.0 | RALLY, livery, at: self.ground(flat(rally)), height: 1.5 });
        }
    }

    /// How far the water stands over the bed at a place.
    fn draught(&self, at: Vec2) -> f32 {
        (water_height_at(self.field, at.x, at.y) - self.ground(at).y).max(0.0)
    }

    fn shots(&mut self, rows: &SimRows, happened: &Happenings) {
        for event in &happened.events {
            let Event::Shot { by, from, to, engine } = *event else { continue };
            if !(self.eyes.sees(from) || self.eyes.sees(to)) {
                continue;
            }
            let ends = [from, to].map(flat);
            let way = (ends[1] - ends[0]).normalize_or_zero();
            let reach = |out: f32, up: f32| Vec3::new(way.x * out, up, way.y * out);
            let kind = rows.men.iter().find(|row| row.0.0 == by).map(|row| row.4.kind);
            let lift = self.memory.men.get(&by).map_or(0.0, |man| man.walker.on.lift);
            let from = self.ground(ends[0])
                + match (kind, self.memory.standing.get(&by)) {
                    (Some(CompanyKind::Turcopoles | CompanyKind::Turkmens), _) => reach(0.3, 1.15),
                    (Some(CompanyKind::Mangonel), _) => reach(0.1, 1.5),
                    (Some(CompanyKind::Galley), _) => reach(0.9, 0.9 + self.draught(ends[0])),
                    (Some(CompanyKind::RoundShip), _) => reach(0.8, 1.7 + self.draught(ends[0])),
                    (Some(CompanyKind::FireGalley), _) => reach(1.7, 0.8 + self.draught(ends[0])),
                    (None, Some(tower)) => {
                        let spec = CATALOGUE.structure(tower.look);
                        reach(spec.size * 0.45, spec.deck().max(spec.height() * 0.5) + 0.6)
                    }
                    _ => reach(0.25, 0.72 + lift),
                };
            let (look, pace) = match kind {
                _ if engine => (ShotLook::Stone, 9.0),
                Some(CompanyKind::Naffatun | CompanyKind::FireGalley) => (ShotLook::FirePot, 8.0),
                Some(CompanyKind::Crossbows | CompanyKind::RoundShip) => (ShotLook::Bolt, 24.0),
                _ => (ShotLook::Arrow, 15.0),
            };
            let to = self.ground(ends[1]) + Vec3::Y * (0.45 + self.draught(ends[1]));
            let deck = match kind {
                Some(CompanyKind::Galley | CompanyKind::RoundShip) => 6,
                Some(CompanyKind::FireGalley) => 3,
                _ => 1,
            };
            for n in 0..deck {
                // A deck of bowmen looses along her whole side and not as one man.
                let part = |salt: u32| hash2_u32(by as i32, self.tick as i32, salt * 7 + n) as f32 / u32::MAX as f32 - 0.5;
                let wide = if deck > 1 { 1.0 } else { 0.0 };
                let from = from + Vec3::new(part(1), 0.0, part(2)) * wide;
                let to = to + Vec3::new(part(3), 0.0, part(4)) * 2.4 * wide;
                let seconds = 0.12 + from.distance(to) / pace * (1.0 + part(5) * 0.3 * wide);
                self.scene.shots.push(ShotDraw { look, from, to, seconds });
            }
        }
    }
}

/// The map as it stands, and the moment being described.
#[derive(SystemParam)]
pub struct Setting<'w> {
    map: Res<'w, Map>,
    field: Res<'w, HeightField>,
    tick: Res<'w, Tick>,
    pace: Res<'w, Pace>,
    works: Res<'w, Works>,
    happened: Res<'w, Happenings>,
    flock: Option<Res<'w, Flock>>,
    camera: Res<'w, CameraState>,
}

pub fn describe(
    setting: Setting,
    eyes: Eyes,
    selection: Res<Selection>,
    rows: SimRows,
    mut memory: ResMut<SyncMemory>,
    mut built: ResMut<BuiltOver>,
    mut scene: ResMut<ActorScene>,
) {
    let Setting { map, field, tick, pace, works, happened, flock, camera } = setting;
    let watched = Watched::by(&camera);
    if memory.tick == Some(tick.0) && !selection.is_changed() && memory.watched == watched {
        return;
    }
    memory.watched = watched;
    let again = memory.tick == Some(tick.0);
    let gone = match memory.tick {
        // The same moment, told again with something else in hand.
        Some(before) if before == tick.0 => scene.step / TICK,
        Some(before) => tick.0.saturating_sub(before).clamp(1, 6) as f32,
        None => 1.0,
    };
    memory.tick = Some(tick.0);
    scene.begin(gone * TICK);
    scene.sides = [Side::Ayyubid, Side::Crusader].into_iter().filter(|side| rows.realms.iter().any(|(_, r)| livery_of(r).side == *side)).collect();
    // What is shown is always one tick old, however many went by since the last look.
    scene.ahead = pace.overstep + (gone - 1.0) * TICK;
    scene.again = again;
    let men = rows.men.iter().map(|row| (row.0.0, flat(row.2.pos)));
    let folk = rows.settlers.iter().map(|row| (row.0.0, flat(row.2.pos)));
    let trains = rows.caravans.iter().map(|row| (row.0.0, flat(row.2.pos)));
    let leaders = rows.leaders.iter().map(|row| (row.0.0, flat(row.2.pos)));
    let buildings = rows.buildings.iter().map(|row| (row.0.0, flat(row.2.centre())));
    let mut describer = Describer {
        tick: tick.0,
        map: &map,
        works: &works,
        field: &field,
        eyes: &eyes,
        selection: &selection,
        realms: rows.realms.iter().map(|(id, r)| (id.0, (livery_of(r), r.team))).collect(),
        places: men.chain(folk).chain(leaders).chain(trains).chain(buildings).collect(),
        built: Default::default(),
        memory: &mut memory,
        scene: &mut scene,
    };
    describer.ladders(&rows);
    describer.galleries(&rows);
    describer.men(&rows, &happened);
    describer.leaders(&rows);
    describer.caravans(&rows);
    describer.settlers(&rows);
    describer.structures(&rows);
    describer.sites(&rows);
    describer.crops(&rows);
    describer.deposits(&rows);
    describer.marks(&rows);
    describer.shots(&rows, &happened);
    built.set_if_neq(BuiltOver(describer.built));
    if let Some(flock) = flock {
        scene.figures.extend(flock.draws(tick.0 as f32 * TICK));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::height_at;

    #[test]
    fn facing_agrees_with_the_simulations_compass() {
        for heading in 0..HEADINGS as u8 {
            let turn = heading as f32 * std::f32::consts::TAU / HEADINGS as f32;
            let forward = Quat::from_rotation_y(heading_yaw(heading)) * Vec3::Z;
            assert!(forward.distance(Vec3::new(turn.cos(), 0.0, turn.sin())) < 1e-4, "heading {heading}");
        }
    }

    #[test]
    fn a_hull_rides_the_water_instead_of_climbing_the_beach() {
        let map = crate::render::core::sim_source::laid(11, 3);
        let field = HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&map)));
        let mut afloat = 0;
        for z in (4..map.size() - 4).step_by(3) {
            for x in (4..map.size() - 4).step_by(3) {
                let t = Tile::new(x, z);
                if !map.passable(Domain::Sea, t) {
                    continue;
                }
                let at = flat(t.centre());
                let level = water_height_at(&field, at.x, at.y);
                assert!(level <= height_at(&field, at.x, at.y) + 1e-3, "a hull flies at {at}");
                assert!(level > bed_height_at(&field, at.x, at.y), "a hull lies on the bed at {at}");
                afloat += 1;
            }
        }
        assert!(afloat > 100);
    }

    #[test]
    fn posts_join_corners_only_across_a_gap_and_walls_know_every_neighbour() {
        let joined = |t: Tile| [(5, 4), (6, 5), (6, 4), (4, 6)].contains(&(t.tx, t.ty));
        // North and east are joined, so the north-east corner needs no stub;
        // the south-west one is alone.
        assert_eq!(links(Tile::new(5, 5), true, joined), 1 | 1 << 2 | 1 << 5);
        assert_eq!(links(Tile::new(5, 5), false, joined), 0b111 | 1 << 5);
        assert_eq!(links(Tile::new(50, 50), false, joined), 0);
    }

    #[test]
    fn a_wall_runs_on_into_a_tower_and_only_one_does_into_a_tile() {
        let tower = |t: Tile| (5..8).contains(&t.tx) && (5..8).contains(&t.ty);
        let wall = |t: Tile| t.ty == 6 && !tower(t) || (t.tx, t.ty) == (5, 4) || (t.tx, t.ty) == (4, 5);
        let (north, east, south, west) = (1, 1 << 2, 1 << 4, 1 << 6);
        assert_eq!(roots(Tile::new(8, 6), tower, wall), [0, 0, 0, east]);
        assert_eq!(roots(Tile::new(9, 6), tower, wall), [0; 4]);
        // A corner two walls come to: one goes in, and joins the other and its neighbour.
        let corner = roots(Tile::new(5, 4), tower, wall)[2];
        let other = roots(Tile::new(4, 5), tower, wall)[1];
        assert!((corner == 0) != (other == 0));
        assert_eq!((corner | other) & (north | east | south | west), north | south | west);
    }

    #[test]
    fn camels_follow_the_bends_their_driver_took() {
        let way = [Vec2::new(3.0, 2.0), Vec2::new(3.0, 0.0), Vec2::ZERO];
        assert_eq!(back_along(&way, Vec2::Y, 1.0), (Vec2::new(3.0, 1.0), Vec2::Y));
        assert_eq!(back_along(&way, Vec2::Y, 3.0), (Vec2::new(2.0, 0.0), Vec2::X));
        assert_eq!(back_along(&way, Vec2::Y, 6.0), (Vec2::new(-1.0, 0.0), Vec2::X));
        assert_eq!(back_along(&way[..1], Vec2::Y, 1.0), (Vec2::new(3.0, 1.0), Vec2::Y));
    }

    #[test]
    fn a_wall_that_goes_down_in_steps_is_one_slanting_line() {
        let of = |tiles: &'static [(i32, i32)]| move |t: Tile| tiles.contains(&(i32::from(t.tx), i32::from(t.ty)));
        let run = |tiles: &'static [(i32, i32)], other: &'static [(i32, i32)]| -> Vec<Option<u8>> {
            tiles.iter().map(|&(x, z)| slant(Tile::new(x, z), of(tiles), of(other))).collect()
        };
        let (east, west) = (1 << 2, 1 << 6);
        const STEPS: &[(i32, i32)] = &[(1, 5), (2, 5), (2, 6), (3, 6), (3, 7), (4, 7)];
        // It bends only where it leaves the straight piece at each end.
        assert_eq!(run(STEPS, &[]), [None, Some(west), Some(0), Some(0), Some(east), None]);
        // A tower at the second step is met squarely by both beside it.
        assert_eq!(run(STEPS, &[(2, 4)]), [None, None, Some(1), Some(0), Some(east), None]);
        // A plain corner stays a corner, and so does the bulge of a ring.
        assert_eq!(run(&[(1, 5), (2, 5), (2, 6), (2, 7)], &[]), [None; 4]);
        assert_eq!(run(&[(1, 5), (2, 5), (2, 6), (1, 6)], &[]), [None; 4]);
        // Two tiles thick is no line.
        assert_eq!(run(&[(1, 5), (2, 5), (2, 6), (3, 6), (1, 6), (3, 5)], &[]), [None; 6]);
        assert_eq!(run(&[(1, 5), (2, 5), (2, 6), (3, 6)], &[])[1..3], [Some(west), Some(east)]);
    }

    #[test]
    fn a_wall_shows_its_end_beside_anything_lower() {
        let (fence, low, high) = (top(BuildingKind::Palisade, 1), top(BuildingKind::Wall, 1), top(BuildingKind::Wall, 2));
        assert!(fence < low && low < high && high < top(BuildingKind::Gatehouse, 1));
    }

    #[test]
    fn a_stair_climbs_from_its_foot_to_the_walk() {
        let at = Tile::new(10, 10);
        let middle = flat(at.centre());
        for (facing, (x, z)) in STAIR_FOOT.into_iter().enumerate() {
            let foot = Vec2::new(x as f32, z as f32) * 0.49;
            let low = deck(BuildingKind::Stair, 1, facing as u8, at, middle + foot);
            let high = deck(BuildingKind::Stair, 1, facing as u8, at, middle - foot);
            assert!(low < 0.05 && high > 1.0, "facing {facing}: {low} to {high}");
            let drawn = Quat::from_rotation_y(structure_yaw(BuildingKind::Stair, facing as u8)) * Vec3::Z;
            assert!(drawn.xz().distance(Vec2::new(x as f32, z as f32)) < 1e-4, "the model turns another way");
        }
    }

    #[test]
    fn a_crop_on_the_edge_of_a_stage_does_not_flicker_and_the_latches_win() {
        let green = Field { crop: 0, cap: 100, ripe: false, standing: 0, young: false };
        assert_eq!(crop_stage(0.34, &green, 1), 1);
        assert_eq!(crop_stage(0.34, &green, 2), 2);
        assert_eq!(crop_stage(0.0, &green, 0), 0);
        let ripe = Field { ripe: true, ..green };
        assert_eq!(crop_stage(0.2, &ripe, 1), RIPE);
        assert_eq!(crop_stage(0.9, &Field { standing: WHEAT.grace as u16 + 1, ..ripe }, RIPE), LODGED);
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
            let mut last = amble(id, home, id as f32, 0.0, clear).0;
            for step in 1..4000 {
                let (at, _, walking) = amble(id, home, id as f32, step as f32 * TICK, clear);
                assert!(at.distance(home) <= ROAM + 1e-3);
                assert!(at.distance(last) <= AMBLE * TICK + 1e-3, "beast {id} jumped at {step}");
                assert!(walking || clear(at));
                last = at;
            }
        }
    }

    #[test]
    fn beasts_of_a_herd_never_stand_in_one_another() {
        let at = Vec2::new(40.5, 40.5);
        for id in 0..40 {
            for wall in [f32::INFINITY, 40.6] {
                let clear = |spot: Vec2| spot.x < wall;
                let herd = lairs(id, at, 3, clear);
                assert_eq!(herd.len(), 3);
                for step in 0..2000 {
                    let now = step as f32 * TICK * 4.0;
                    let spots: Vec<Vec2> =
                        herd.iter().zip(1..).map(|((home, out), n)| amble(id | n << EXTRA, *home, *out, now, clear).0).collect();
                    for (n, a) in spots.iter().enumerate() {
                        assert!(spots[n + 1..].iter().all(|b| a.distance(*b) > 0.4), "herd {id} at {now}: {spots:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_blow_is_timed_by_the_cooldown() {
        let ticks = company_def(CompanyKind::Sergeants).strike_ticks as u8;
        assert_eq!(beat(CompanyKind::Sergeants, ticks, 0).unwrap().phase, 0.0);
        let mut last = 0.0;
        for tick in 1..u64::from(ticks) * FIGHT_TICKS {
            let now = beat(CompanyKind::Sergeants, ticks - (tick / FIGHT_TICKS) as u8, tick).unwrap().phase;
            assert!(now > last, "the swing runs forward between combat ticks");
            last = now;
        }
    }

    #[test]
    fn a_townsman_walks_evenly_between_two_steps_of_the_sim() {
        let mut stride = Stride { from: Vec2::ZERO, to: Vec2::X, since: 20 };
        let places: Vec<f32> = (20..26).map(|tick| stride.at(tick).x).collect();
        assert_eq!(places, [0.25, 0.5, 0.75, 1.0, 1.0, 1.0]);
        let from = stride.at(23);
        stride = Stride { from, to: Vec2::X * 2.0, since: 24 };
        assert_eq!(stride.at(24).x, 1.25);
    }

    #[test]
    fn what_the_renderer_adds_still_answers_to_its_row() {
        for extra in [RALLY, CARCASS, 1 << EXTRA, 3 << EXTRA] {
            assert_eq!(row_of(4711 | extra), 4711);
            assert_eq!(row_of(environment::FIRST | extra | 4711), 0);
        }
    }
}
