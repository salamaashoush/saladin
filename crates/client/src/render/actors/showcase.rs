//! Scenes made of descriptions alone. They prove the renderer needs nothing
//! from the simulation, and they are what screenshots and timings are taken
//! of. `SALADIN_SHOW=town` picks one; `crowd:2000` sets a head count.

use bevy::prelude::*;

use super::ActorSystems;
use super::catalogue::CATALOGUE;
use super::clips::THROWN_SECS;
use super::figures::seed;
use super::scene::*;
use crate::control::ghost;
use saladin_sim::CompanyKind;
use saladin_sim::battle_line::{Muster, Station};
use saladin_sim::rules::PLAYER_COLORS;
use crate::terrain::{HeightField, height_at, normal_at};

const RED: u32 = 0xA82A22;
const BLUE: u32 = 0x1F5FA8;
const GREEN: u32 = 0x2E7A46;
const GOLD: u32 = 0xD09A22;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Show {
    Lineup,
    Poses(FigureLook),
    Buildings,
    Town,
    Wall,
    Battle,
    /// Men ridden down, each at another moment of it.
    Thrown,
    Fire,
    Crowd(usize),
    /// The same companies on every kind of ground.
    Grounds,
    /// Plans, sites, ruins and gates.
    Works,
}

/// Ground a company has to stand out from.
const GROUNDS: [&str; 5] = ["turf", "straw", "rock", "sand", "forest"];

fn is_ground(name: &str, cover: saladin_sim::Biome) -> bool {
    use saladin_sim::Biome::*;
    match name {
        "turf" | "forest" => matches!(cover, Grassland | OliveGrove),
        "straw" => matches!(cover, Steppe | Savanna | Scrub),
        "rock" => matches!(cover, Hammada | Hills | Mountain),
        _ => matches!(cover, Sand | Desert | Dunes),
    }
}

/// The flattest place whose ground is all of one kind, or, for the forest
/// edge, a clearing with trees at its back.
fn find_ground(name: &str, map: &saladin_sim::map::GameMap, field: &HeightField) -> Option<Vec2> {
    let cover = |x: i32, z: i32| map.tile(saladin_sim::Tile::new(x, z)).cover;
    let firm = |x: i32, z: i32| map.passable(saladin_sim::Domain::Land, saladin_sim::Tile::new(x, z));
    let wood = |x: i32, z: i32| matches!(cover(x, z), saladin_sim::Biome::Forest | saladin_sim::Biome::Pine);
    let reach = if name == "forest" { 5 } else { 7 };
    let score = |x: i32, z: i32| {
        let (mut low, mut high, mut other) = (f32::MAX, f32::MIN, 0);
        for (dx, dz) in (-reach..=reach).flat_map(|dz| (-reach..=reach).map(move |dx| (dx, dz))) {
            if !firm(x + dx, z + dz) {
                return f32::MAX;
            }
            let y = height_at(field, (x + dx) as f32, (z + dz) as f32);
            (low, high) = (low.min(y), high.max(y));
            other += i32::from(!is_ground(name, cover(x + dx, z + dz)));
        }
        if name == "forest" {
            let behind = (-6..=6).flat_map(|dz| (-11..-5).map(move |dx| (dx, dz)));
            other += 78 - behind.filter(|(dx, dz)| wood(x + dx, z + dz)).count() as i32;
        }
        // The higher the hill, the barer.
        let bare = if name == "rock" { low * 1.5 } else { 0.0 };
        high - low + other as f32 * 0.15 - bare
    };
    let spots = (30..354).step_by(4).flat_map(|z| (30..354).step_by(4).map(move |x| (x, z)));
    let (best, x, z) = spots.map(|(x, z)| (score(x, z), x, z)).min_by(|a, b| a.0.total_cmp(&b.0))?;
    (best < 20.0).then_some(Vec2::new(x as f32, z as f32))
}

impl Show {
    fn parse(name: &str) -> Option<Self> {
        let (name, detail) = name.split_once(':').unwrap_or((name, ""));
        Some(match name {
            "lineup" => Self::Lineup,
            "poses" => {
                let look = if detail.is_empty() { "spear_guard" } else { detail };
                Self::Poses(serde_json::from_value(serde_json::Value::String(look.into())).ok()?)
            }
            "buildings" => Self::Buildings,
            "town" => Self::Town,
            "wall" => Self::Wall,
            "battle" => Self::Battle,
            "thrown" => Self::Thrown,
            "fire" => Self::Fire,
            "crowd" => Self::Crowd(detail.parse().unwrap_or(2000)),
            "grounds" => Self::Grounds,
            "works" => Self::Works,
            _ => return None,
        })
    }

    /// Half the side of the flat ground it wants.
    fn reach(self) -> i32 {
        match self {
            Self::Crowd(_) => 16,
            Self::Battle | Self::Town | Self::Works => 12,
            _ => 9,
        }
    }
}

#[derive(Resource)]
pub struct Showcase {
    show: Show,
    origin: Option<Vec2>,
    seconds: f32,
    grounds: Vec<Vec2>,
}

impl Showcase {
    /// Nothing of its own to show: something else fills the scene.
    pub fn aside() -> Showcase {
        Showcase { show: Show::Lineup, origin: None, seconds: 0.0, grounds: Vec::new() }
    }
}

/// The game's own actors stand aside while a scene is up.
pub fn off(showcase: Option<Res<Showcase>>) -> bool {
    showcase.is_none()
}

pub struct ShowcasePlugin;

impl Plugin for ShowcasePlugin {
    fn build(&self, app: &mut App) {
        let Ok(name) = std::env::var("SALADIN_SHOW") else { return };
        if name == super::gallery::NAME {
            return;
        }
        let Some(show) = Show::parse(&name) else {
            error!("SALADIN_SHOW={name} is not a scene");
            return;
        };
        app.insert_resource(Showcase { show, origin: None, seconds: 0.0, grounds: Vec::new() })
            .add_systems(
                Update,
                (settle, describe)
                    .chain()
                    .in_set(ActorSystems::Describe)
                    .run_if(in_state(saladin_bridge::Screen::Playing)),
            )
            .add_systems(PostUpdate, hide_interface);
    }
}

pub(super) fn hide_interface(mut roots: Query<&mut Visibility, (With<bevy::ui::Node>, Without<ChildOf>)>) {
    for mut root in &mut roots {
        root.set_if_neq(Visibility::Hidden);
    }
}

/// Finds open ground and points the camera at it.
fn settle(
    mut showcase: ResMut<Showcase>,
    field: Option<Res<HeightField>>,
    map: Res<saladin_protocol::Map>,
    mut built: ResMut<crate::render::flora::plants::BuiltOver>,
    mut camera: ResMut<crate::camera::CameraState>,
    mut lens: Query<(&mut Transform, &mut Projection), With<crate::camera::GameCamera>>,
) {
    let Some(field) = field else { return };
    if showcase.origin.is_some() && showcase.seconds > 2.0 {
        return;
    }
    if showcase.show == Show::Grounds {
        if showcase.origin.is_none() {
            showcase.origin = Some(Vec2::ZERO);
            for name in GROUNDS {
                let Some(at) = find_ground(name, &map, &field) else { continue };
                let cover = map.tile(saladin_sim::Tile::new(at.x as i32, at.y as i32)).cover;
                info!("ground {name} at {},{} on {cover:?}", at.x, at.y);
                built.0.extend((-5..=6).flat_map(|dz| (-3..=6).map(move |dx| (at.x as i32 + dx, at.y as i32 + dz))));
                showcase.grounds.push(at);
            }
        }
        return;
    }
    let reach = showcase.show.reach();
    let cover = |x: i32, z: i32| map.tile(saladin_sim::Tile::new(x, z)).cover;
    let firm = |x: i32, z: i32| {
        map.passable(saladin_sim::Domain::Land, saladin_sim::Tile::new(x, z)) && cover(x, z) != saladin_sim::Biome::Marsh
    };
    let green = |x: i32, z: i32| {
        use saladin_sim::Biome::{Grassland, OliveGrove, Savanna, Scrub, Steppe};
        matches!(cover(x, z), Grassland | OliveGrove | Savanna | Scrub | Steppe)
    };
    let rough = |x: i32, z: i32| {
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        let mut bare = 0;
        for dz in (-reach..=reach).step_by(2) {
            for dx in (-reach..=reach).step_by(2) {
                if !firm(x + dx, z + dz) {
                    return f32::MAX;
                }
                bare += i32::from(!green(x + dx, z + dz));
                let y = height_at(&field, (x + dx) as f32, (z + dz) as f32);
                (low, high) = (low.min(y), high.max(y));
            }
        }
        // Give up a little flatness to stand on grass.
        high - low + 2.5 * bare as f32 / ((reach + 1) * (reach + 1)) as f32
    };
    let origin = *showcase.origin.get_or_insert_with(|| {
        let spots = (30..354).step_by(4).flat_map(|z| (30..354).step_by(4).map(move |x| (x, z)));
        let (x, z) = spots.min_by(|a, b| rough(a.0, a.1).total_cmp(&rough(b.0, b.1))).unwrap_or((192, 192));
        info!("showcase at {x},{z}, relief {}", rough(x, z));
        let reach = reach + 4;
        built.0.extend((-reach..=reach).flat_map(|dz| (-reach..=reach).map(move |dx| (x + dx, z + dz))));
        Vec2::new(x as f32, z as f32)
    });
    let aim = std::env::var("SALADIN_AIM").ok().and_then(|s| {
        let (x, z) = s.split_once(',')?;
        Some(Vec2::new(x.parse().ok()?, z.parse().ok()?))
    });
    let at = origin + aim.unwrap_or_default();
    camera.framed = true;
    camera.snap_center(Vec3::new(at.x, height_at(&field, at.x, at.y), at.y));
    if let Ok((mut transform, mut projection)) = lens.single_mut() {
        crate::camera::snap_to_targets(&mut camera, &mut transform, &mut projection);
    }
}

fn describe(
    mut showcase: ResMut<Showcase>,
    field: Option<Res<HeightField>>,
    time: Res<Time>,
    mut scene: ResMut<ActorScene>,
) {
    let (Some(field), Some(origin)) = (field, showcase.origin) else { return };
    let before = showcase.seconds;
    showcase.seconds += time.delta_secs();
    scene.begin(0.0);
    scene.plan_rings.clear();
    scene.plan_lines.clear();
    let grounds = showcase.grounds.clone();
    let mut set = Set { field: &field, origin, t: showcase.seconds, before, next: 1, scene: &mut scene };
    match showcase.show {
        Show::Lineup => lineup(&mut set),
        Show::Poses(look) => poses(&mut set, look),
        Show::Buildings => buildings(&mut set),
        Show::Town => town(&mut set),
        Show::Wall => wall(&mut set),
        Show::Battle => battle(&mut set),
        Show::Thrown => thrown(&mut set),
        Show::Fire => fire(&mut set),
        Show::Crowd(count) => crowd(&mut set, count),
        Show::Works => works(&mut set),
        Show::Grounds => grounds.into_iter().for_each(|at| company(&mut set, at)),
    }
}

/// Every state a building passes through, a row for each.
fn works(set: &mut Set) {
    let own = livery(Side::Ayyubid, PLAYER_COLORS[0]);
    let tint = |colour| Livery { colour, ..own };
    let looks = [StructureLook::House, StructureLook::Barracks, StructureLook::Smithy, StructureLook::Keep, StructureLook::Tower];
    let across = |i: usize| i as f32 * 4.4 - 8.8;
    for (i, look) in looks.into_iter().enumerate() {
        let whose = [own, tint(ghost::ALLOWED), own, tint(ghost::REFUSED), own][i];
        set.structure(look, whose, Vec2::new(across(i), -8.0), 0.0).stage = Stage::Plan;
        set.structure(look, own, Vec2::new(across(i), -2.6), 0.0).stage = Stage::Rising([0.55, 0.3, 0.08, 0.45, 0.85][i]);
        set.structure(look, own, Vec2::new(across(i), 2.6), 0.0).stage = Stage::Rubble;
    }
    for (i, x) in [-6.0, 0.0, 6.0].into_iter().enumerate() {
        let open = [true, ((set.t / 3.0) as u32).is_multiple_of(2), false][i];
        set.structure(StructureLook::Gatehouse, own, Vec2::new(x, 7.5), 0.0).open = open;
    }
    let goods = [Good::Wood, Good::Stone, Good::Iron, Good::Gold, Good::Grain, Good::Flour, Good::Food, Good::Arms, Good::Pitch];
    for (n, good) in goods.into_iter().enumerate() {
        set.figure(FigureLook::Settler, own, Vec2::new(n as f32 * 1.1 - 4.4, 10.5), 0.4).load = Some(good);
    }
    train(set, Vec2::new(-4.0, 16.0));
    under(set, Vec2::new(8.0, 13.0));
}

/// What shows of work under the ground: a sally port, and a wall being mined.
fn under(set: &mut Set, at: Vec2) {
    let (own, foe) = (livery(Side::Ayyubid, PLAYER_COLORS[0]), livery(Side::Crusader, PLAYER_COLORS[1]));
    set.structure(StructureLook::Postern, own, at - Vec2::X * 2.5, 0.0);
    set.structure(StructureLook::Postern, foe, at - Vec2::X * 4.0, 0.0);
    for x in 0..4 {
        set.structure(StructureLook::Wall, own, at + Vec2::new(x as f32, 0.0), 0.0).links = if x == 0 { 4 } else if x == 3 { 64 } else { 68 };
    }
    set.structure(StructureLook::Gallery, foe, at + Vec2::new(1.0, 1.0), std::f32::consts::PI);
    for (n, off) in [Vec2::new(1.98, 0.94), Vec2::new(0.02, 0.98), Vec2::new(2.82, 0.9)].into_iter().enumerate() {
        set.structure(StructureLook::Spoil, foe, at + off, n as f32 * 2.1);
    }
}

/// Beasts, carts and the great engine, walking on the spot every other while.
fn train(set: &mut Set, at: Vec2) {
    let (own, foe) = (livery(Side::Ayyubid, PLAYER_COLORS[0]), livery(Side::Crusader, PLAYER_COLORS[1]));
    let gone = (set.t * 0.6) % 6.0;
    for n in 0..4 {
        set.figure(FigureLook::Camel, own, at + Vec2::new(gone + n as f32 * 2.2 - 4.0, 0.0), std::f32::consts::FRAC_PI_2);
    }
    for (n, whose) in [own, foe].into_iter().enumerate() {
        let lane = at + Vec2::new(gone + n as f32 * 4.0 - 2.0, 2.4);
        set.figure(FigureLook::Ox, whose, lane + Vec2::X * 1.25, std::f32::consts::FRAC_PI_2);
        set.figure(FigureLook::Cart, whose, lane, std::f32::consts::FRAC_PI_2);
        set.figure(FigureLook::Commander, whose, at + Vec2::new(n as f32 * 2.4 - 3.0, 4.8), 0.4).standard = true;
        set.figure(FigureLook::Trebuchet, whose, at + Vec2::new(n as f32 * 4.0 + 4.0, 5.6), 0.5).activity = Activity::Fight;
    }
}

/// One company in hand, another at ease, a third of the enemy, and a front
/// being drawn.
fn company(set: &mut Set, at: Vec2) {
    let own = livery(Side::Ayyubid, PLAYER_COLORS[0]);
    let foe = livery(Side::Crusader, PLAYER_COLORS[1]);
    for (look, whose, corner, facing, selected) in [
        (FigureLook::SpearGuard, own, Vec2::new(-1.8, 1.4), 0.0, true),
        (FigureLook::Archer, own, Vec2::new(-1.8, -2.2), 0.0, false),
        (FigureLook::Sergeant, foe, Vec2::new(4.2, 1.4), -std::f32::consts::FRAC_PI_2, false),
    ] {
        for n in 0..24u64 {
            let jitter = Vec2::new(seed(n, 3) - 0.5, seed(n, 4) - 0.5) * 0.12;
            let place = Vec2::new((n % 8) as f32 * 0.55, (n / 8) as f32 * -0.62);
            let place = if facing == 0.0 { place } else { place.perp() + Vec2::new(0.0, -2.0) };
            let look = match n {
                3 => FigureLook::Bearer,
                4 if look != FigureLook::Archer => FigureLook::Captain,
                _ => look,
            };
            let man = set.figure(look, whose, at + corner + place + jitter, facing + (seed(n, 9) - 0.5) * 0.12);
            man.standard = n == 3;
            man.selected = selected;
        }
    }
    let muster = Muster { id: 1, kind: CompanyKind::SpearGuard, men: 24, pos: point(at) };
    let station = Station { id: 1, at: point(at + Vec2::new(0.2, 5.2)), facing: 4, files: 8 };
    let front = ghost::front(set.field, &[(muster, station)], saladin_sim::Shape::Line, ghost::MARCHING);
    set.scene.plan_rings.extend(front.rings);
    set.scene.plan_lines.extend(front.lines);
}

fn point(at: Vec2) -> saladin_sim::V2 {
    saladin_sim::V2::new(saladin_sim::Fx::from_num(at.x), saladin_sim::Fx::from_num(at.y))
}

struct Set<'a> {
    field: &'a HeightField,
    origin: Vec2,
    t: f32,
    before: f32,
    next: ActorId,
    scene: &'a mut ActorScene,
}

fn livery(side: Side, colour: u32) -> Livery {
    Livery { side, colour }
}

impl Set<'_> {
    fn ground(&self, at: Vec2) -> Vec3 {
        let p = self.origin + at;
        Vec3::new(p.x, height_at(self.field, p.x, p.y), p.y)
    }

    fn id(&mut self) -> ActorId {
        self.next += 1;
        self.next - 1
    }

    fn figure(&mut self, look: FigureLook, own: Livery, at: Vec2, facing: f32) -> &mut FigureDraw {
        let id = self.id();
        let place = self.ground(at);
        let mut draw = FigureDraw::new(id, look, own, place, facing);
        draw.up = normal_at(self.field, place.x, place.z);
        self.scene.figures.push(draw);
        self.scene.figures.last_mut().expect("just pushed")
    }

    fn structure(&mut self, look: StructureLook, own: Livery, at: Vec2, facing: f32) -> &mut StructureDraw {
        let id = self.id();
        let place = self.ground(at);
        self.scene.structures.push(StructureDraw::new(id, look, own, place, facing));
        self.scene.structures.last_mut().expect("just pushed")
    }

    fn prop(&mut self, look: &'static str, at: Vec2, turn: f32, scale: f32) {
        let id = self.id();
        let at = self.ground(at);
        let turn = Quat::from_rotation_y(turn);
        self.scene.standing.set(PropDraw { id, look, at, turn, scale: Vec3::splat(scale), tint: Vec3::ONE });
    }

    /// True on the frame a repeating moment comes round.
    fn strikes(&self, every: f32, offset: f32) -> bool {
        ((self.t + offset) / every).floor() > ((self.before + offset) / every).floor()
    }

    /// A walk along a closed path at a steady pace: place, heading, and the
    /// leg it is on.
    fn stroll(&self, path: &[Vec2], pace: f32, offset: f32) -> (Vec2, f32, usize) {
        let legs: Vec<f32> = (0..path.len()).map(|i| path[i].distance(path[(i + 1) % path.len()])).collect();
        let total: f32 = legs.iter().sum();
        let mut left = (self.t * pace + offset * total).rem_euclid(total);
        for (i, leg) in legs.iter().enumerate() {
            if left <= *leg {
                let (a, b) = (path[i], path[(i + 1) % path.len()]);
                let way = b - a;
                return (a.lerp(b, left / leg.max(1e-3)), way.x.atan2(way.y), i);
            }
            left -= leg;
        }
        (path[0], 0.0, 0)
    }
}

const CRUSADERS: [FigureLook; 5] =
    [FigureLook::Levy, FigureLook::Sergeant, FigureLook::Crossbowman, FigureLook::Knight, FigureLook::Turcopole];
const AYYUBIDS: [FigureLook; 5] =
    [FigureLook::SpearGuard, FigureLook::Archer, FigureLook::Naffatun, FigureLook::Mamluk, FigureLook::Turkmen];

fn mounted(look: FigureLook) -> bool {
    matches!(look, FigureLook::Knight | FigureLook::Turcopole | FigureLook::Turkmen | FigureLook::Mamluk)
}

fn lineup(set: &mut Set) {
    for (row, (side, colour, looks)) in
        [(Side::Crusader, RED, CRUSADERS), (Side::Ayyubid, GREEN, AYYUBIDS)].into_iter().enumerate()
    {
        let mut x = -8.0;
        for (i, look) in looks.into_iter().enumerate() {
            let (gap, files) = if mounted(look) { (0.95, 4) } else { (0.52, 6) };
            for n in 0..12 {
                let jitter = Vec2::new(seed(n, 3) - 0.5, seed(n, 4) - 0.5) * 0.10;
                let place = Vec2::new((n % files) as f32 * gap, (n / files) as f32 * -gap * 1.25) + jitter;
                let at = Vec2::new(x, row as f32 * 5.0 - 2.0) + place;
                let man = set.figure(look, livery(side, colour), at, (seed(n, 9) - 0.5) * 0.12);
                man.standard = n == 1;
                man.activity = if i % 2 == 1 { Activity::Brace } else { Activity::Idle };
            }
            x += files as f32 * gap + 0.7;
        }
    }
}

fn poses(set: &mut Set, look: FigureLook) {
    let acts = [
        (Activity::Idle, 0.0),
        (Activity::Idle, 1.1),
        (Activity::Idle, 2.6),
        (Activity::Brace, 0.0),
        (Activity::Fight, 0.0),
        (Activity::Charge, 3.0),
        (Activity::Rout, 3.0),
        (Activity::Build, 0.0),
        (Activity::Chop, 0.0),
        (Activity::Dig, 0.0),
        (Activity::Reap, 0.0),
        (Activity::Watch, 0.0),
    ];
    for (n, (activity, pace)) in acts.into_iter().enumerate() {
        let lane = Vec2::new((n % 6) as f32 * 1.25 - 3.1, (n / 6) as f32 * 1.6 - 0.8);
        // Walks on the spot of a small ring, so the camera keeps him.
        let turn = set.t * pace / 0.45;
        let ring = if pace > 0.0 { Vec2::new(turn.sin(), turn.cos()) * 0.45 } else { Vec2::ZERO };
        let facing = if pace > 0.0 { turn + std::f32::consts::FRAC_PI_2 } else { 0.35 };
        let side = if n % 2 == 0 { Side::Crusader } else { Side::Ayyubid };
        let colour = [RED, GREEN, BLUE, GOLD][n % 4];
        let man = set.figure(look, livery(side, colour), lane + ring, facing);
        man.activity = activity;
        if n == 1 && look == FigureLook::Settler {
            man.load = Some(Good::Grain);
        }
    }
}

const TOWN: [(StructureLook, f32, f32, f32); 16] = [
    (StructureLook::Keep, 0.0, -1.0, 0.0),
    (StructureLook::Market, 0.4, 3.4, 0.0),
    (StructureLook::Shrine, 4.2, 1.0, -0.2),
    (StructureLook::House, -3.9, 3.2, 0.3),
    (StructureLook::House, -4.4, 0.4, 0.1),
    (StructureLook::House, 3.6, 4.6, -0.4),
    (StructureLook::House, -3.4, -3.8, 1.6),
    (StructureLook::Bakery, -6.8, 2.2, 0.25),
    (StructureLook::Mill, -8.0, -1.6, 0.5),
    (StructureLook::Farm, -8.6, 5.4, 0.0),
    (StructureLook::Smithy, 6.6, -2.2, -0.5),
    (StructureLook::Barracks, 3.8, -4.6, -0.1),
    (StructureLook::Store, 0.6, -5.4, 0.0),
    (StructureLook::Stable, 7.4, 3.6, -1.2),
    (StructureLook::PitchWorks, 9.2, -5.0, -0.6),
    (StructureLook::Workshop, 9.4, 0.8, -1.57),
];

fn town_buildings(set: &mut Set, own: Livery) {
    for (look, x, z, facing) in TOWN {
        set.structure(look, own, Vec2::new(x, z), facing).busy = true;
    }
}

fn buildings(set: &mut Set) {
    let looks = [
        StructureLook::Keep,
        StructureLook::House,
        StructureLook::Bakery,
        StructureLook::Mill,
        StructureLook::Shrine,
        StructureLook::Smithy,
        StructureLook::Barracks,
        StructureLook::Tower,
        StructureLook::GreatTower,
    ];
    for (row, (side, colour)) in [(Side::Crusader, RED), (Side::Ayyubid, GREEN)].into_iter().enumerate() {
        for (i, look) in looks.into_iter().enumerate() {
            let at = Vec2::new((i % 5) as f32 * 3.4 - 6.8, row as f32 * 7.0 - 5.0 + (i / 5) as f32 * 3.2);
            let building = set.structure(look, livery(side, colour), at, 0.0);
            building.busy = true;
            if row == 1 {
                building.stage = match i % 5 {
                    0 => Stage::Rising(0.1),
                    1 => Stage::Rising(0.35),
                    3 => Stage::Rising(0.7),
                    4 => Stage::Rubble,
                    _ => Stage::Standing,
                };
                building.health = [1.0, 1.0, 0.45, 1.0, 0.18][i % 5];
            }
        }
    }
}

fn town(set: &mut Set) {
    let own = livery(Side::Ayyubid, BLUE);
    town_buildings(set, own);
    let routes: [(&[(f32, f32)], Good); 7] = [
        (&[(-8.6, 4.0), (-7.0, 3.6), (-7.6, 0.2)], Good::Grain),
        (&[(-7.2, -0.6), (-6.0, 1.0)], Good::Flour),
        (&[(-6.0, 3.6), (-2.0, 5.2), (-0.4, 4.8)], Good::Food),
        (&[(-10.6, -4.6), (-5.0, -5.8), (-1.0, -6.4)], Good::Wood),
        (&[(10.4, 6.8), (6.0, 6.0), (2.2, -3.2)], Good::Stone),
        (&[(6.0, -0.8), (5.2, -3.0)], Good::Arms),
        (&[(8.0, -4.2), (3.0, -6.6), (1.4, -6.6)], Good::Pitch),
    ];
    for (r, (path, good)) in routes.into_iter().enumerate() {
        let there: Vec<Vec2> = path.iter().map(|&(x, z)| Vec2::new(x, z)).collect();
        // Out with the load and back beside it.
        let mut circuit = there.clone();
        circuit.extend(there.iter().rev().map(|p| *p + Vec2::new(0.28, 0.28)));
        for n in 0..4 {
            let (at, facing, leg) = set.stroll(&circuit, 1.15, n as f32 / 4.0 + r as f32 * 0.13);
            let man = set.figure(FigureLook::Settler, own, at, facing);
            man.load = (leg < there.len()).then_some(good);
        }
    }
    for i in 0..14 {
        let at = Vec2::new(-11.4 + (i % 5) as f32 * 1.05 + seed(i, 1) * 0.6, -8.2 + (i / 5) as f32 * 1.0 + seed(i, 2) * 0.6);
        let look = ["tree_broadleaf", "tree_olive", "tree_conifer", "tree_broadleaf_tall"][i as usize % 4];
        set.prop(look, at, seed(i, 3) * 6.0, 0.8 + 0.4 * seed(i, 4));
        if i % 4 == 0 {
            set.figure(FigureLook::Settler, own, at + Vec2::new(0.1, 0.62), std::f32::consts::PI).activity = Activity::Chop;
        }
    }
    for i in 0..5 {
        let at = Vec2::new(10.6 + seed(i, 5) * 1.6, 7.0 + i as f32 * 0.9);
        set.prop(["lode_stone_1", "lode_stone_2", "lode_stone_3"][i as usize % 3], at, seed(i, 6) * 6.0, 1.0);
        set.figure(FigureLook::Settler, own, at + Vec2::new(-0.8, 0.0), std::f32::consts::FRAC_PI_2).activity = Activity::Dig;
    }
    for i in 0..6 {
        let at = Vec2::new(-9.8 + (i % 3) as f32 * 0.9, 7.6 + (i / 3) as f32 * 0.9);
        if i % 2 == 0 {
            set.prop("crop_ripe", at, 0.0, 1.0);
        }
        set.figure(FigureLook::Settler, own, at + Vec2::new(0.4, 0.3), seed(i, 7) * 6.0).activity = Activity::Reap;
    }
    let rise = (set.t / 40.0).fract();
    let site = set.structure(StructureLook::House, own, Vec2::new(-1.4, 7.6), 0.2);
    site.stage = Stage::Rising(0.25 + 0.6 * rise);
    for i in 0..3 {
        let round = i as f32 * 2.1;
        let at = Vec2::new(-1.4 + round.sin() * 1.3, 7.6 + round.cos() * 1.3);
        set.figure(FigureLook::Settler, own, at, round + std::f32::consts::PI).activity = Activity::Build;
    }
    set.figure(FigureLook::Settler, own, Vec2::new(5.9, -0.9), std::f32::consts::PI).activity = Activity::Hammer;
    for n in 0..12 {
        let at = Vec2::new(2.6 + (n % 6) as f32 * 0.5, -7.6 - (n / 6) as f32 * 0.6);
        let man = set.figure(FigureLook::SpearGuard, own, at, 0.0);
        man.standard = n == 2;
        man.selected = true;
    }
    for n in 0..5 {
        let path = [Vec2::new(-1.6, 1.9), Vec2::new(1.9, 1.7), Vec2::new(2.0, 5.2), Vec2::new(-1.9, 5.4)];
        let (at, facing, _) = set.stroll(&path, 0.55, n as f32 * 0.21);
        set.figure([FigureLook::Settler, FigureLook::Priest][n % 2], own, at, facing);
    }
}

fn curtain(set: &mut Set, own: Livery) {
    for (x, look) in [(-7.5, StructureLook::Tower), (-3.5, StructureLook::Tower), (0.5, StructureLook::Gatehouse), (3.5, StructureLook::Tower), (7.5, StructureLook::Tower)] {
        let z = if look == StructureLook::Tower { -0.5 } else { 0.0 };
        set.structure(look, own, Vec2::new(x, z), 0.0);
    }
    for x in [-6i32, -5, -2, -1, 2, 5, 6] {
        let cell = set.structure(StructureLook::Wall, own, Vec2::new(x as f32, 0.0), 0.0);
        cell.links = 1 << 2 | 1 << 6;
        if x == 5 {
            cell.health = 0.35;
        }
    }
    for z in 2..5 {
        for x in [-7.0, 7.0] {
            set.structure(StructureLook::Wall, own, Vec2::new(x, -z as f32), 0.0).links = 1 | 1 << 4;
        }
    }
}

fn wall(set: &mut Set) {
    let own = livery(Side::Crusader, RED);
    let foe = livery(Side::Ayyubid, GREEN);
    curtain(set, own);
    let walk = CATALOGUE.structure(StructureLook::Wall).deck();
    let t = set.t;
    for x in -6i32..=6 {
        if !matches!(x, -6 | -5 | -2 | -1 | 2 | 5 | 6) {
            continue;
        }
        for side in [-0.24f32, 0.24] {
            let period = 3.4 + seed((x + 20) as u64, 8) * 0.8;
            let offset = seed((x * 2 + 40) as u64, side.to_bits() as u64) * period;
            let at = Vec2::new(x as f32 + side, 0.02);
            let archer = set.figure(FigureLook::Archer, own, at, 0.0);
            archer.at.y += walk;
            archer.activity = if x % 4 == 1 { Activity::Watch } else { Activity::Fight };
            let phase = (set.t + offset) / period;
            let from = set.scene.figures.last().expect("just added").at + Vec3::new(0.0, 0.72, 0.35);
            let man = set.scene.figures.last_mut().expect("just added");
            if man.activity == Activity::Fight {
                man.beat = Some(Beat { phase: phase.fract(), seconds: period });
                if set.strikes(period, offset) {
                    let to = set.ground(Vec2::new(x as f32 * 0.9 + seed(phase as u64, 3) * 2.0 - 1.0, 5.2 + seed(phase as u64, 4) * 2.4));
                    set.scene.shots.push(ShotDraw { look: ShotLook::Arrow, from, to, seconds: 0.55 });
                }
            }
        }
    }
    for n in 0..24 {
        let at = Vec2::new(-4.6 + (n % 8) as f32 * 0.55, 5.4 + (n / 8) as f32 * 0.6);
        let man = set.figure(FigureLook::SpearGuard, foe, at, std::f32::consts::PI);
        man.activity = Activity::Brace;
        man.standard = n == 3;
    }
    for n in 0..12 {
        let period = 3.8 + seed(n, 8);
        let offset = seed(n, 9) * period;
        let at = Vec2::new(1.4 + (n % 6) as f32 * 0.6, 6.0 + (n / 6) as f32 * 0.7);
        let phase = (set.t + offset) / period;
        let man = set.figure(FigureLook::Archer, foe, at, std::f32::consts::PI);
        man.activity = Activity::Fight;
        man.beat = Some(Beat { phase: phase.fract(), seconds: period });
        let from = man.at + Vec3::new(0.0, 0.72, -0.3);
        if set.strikes(period, offset) {
            let to = set.ground(Vec2::new(at.x + seed(phase as u64, n) * 2.0 - 1.0, 0.1)) + Vec3::Y * (walk + 0.3);
            set.scene.shots.push(ShotDraw { look: ShotLook::Arrow, from, to, seconds: 0.6 });
        }
    }
    let ram = set.figure(FigureLook::Ram, foe, Vec2::new(0.0, 1.55), std::f32::consts::PI);
    ram.activity = Activity::Fight;
    ram.beat = Some(Beat { phase: (t / 3.2).fract(), seconds: 3.2 });
    if set.strikes(3.2, 0.0) {
        let at = set.ground(Vec2::new(0.0, 0.5)) + Vec3::Y * 0.5;
        set.scene.bursts.push(BurstDraw { look: BurstLook::Chips, at, toward: Vec3::Z, force: 2.0 });
    }
    let period = 5.0;
    let engine = set.figure(FigureLook::Mangonel, foe, Vec2::new(5.4, 8.2), std::f32::consts::PI);
    engine.activity = Activity::Fight;
    engine.beat = Some(Beat { phase: (t / period).fract(), seconds: period });
    let from = engine.at + Vec3::new(0.0, 1.5, 0.0);
    let to = set.ground(Vec2::new(5.0, 0.3)) + Vec3::Y * 0.8;
    if set.strikes(period, 0.0) {
        set.scene.shots.push(ShotDraw { look: ShotLook::Stone, from, to, seconds: 1.1 });
    }
}

fn battle(set: &mut Set) {
    let red = livery(Side::Crusader, RED);
    let green = livery(Side::Ayyubid, GREEN);
    for (own, face, z, front, back) in [
        (red, 0.0, -0.42f32, FigureLook::Sergeant, FigureLook::Crossbowman),
        (green, std::f32::consts::PI, 0.42, FigureLook::SpearGuard, FigureLook::Archer),
    ] {
        let away = z.signum();
        for n in 0..60u64 {
            let (file, rank) = ((n % 20) as f32, (n / 20) as f32);
            let sway = (file * 0.55).sin() * 0.5 + (file * 1.7).cos() * 0.15;
            let key = n + if away > 0.0 { 500 } else { 0 };
            let at = Vec2::new(
                -5.4 + file * 0.56 + (seed(key, 1) - 0.5) * 0.24,
                z + away * rank * 0.62 + sway + (seed(key, 2) - 0.5) * 0.22,
            );
            // Some of the front has been cut down by now.
            let falls = 5.0 + seed(key, 3) * 60.0;
            if rank < 1.0 && set.t > falls {
                let id = set.id();
                if set.before <= falls {
                    set.scene.fallen.push(id);
                    let at = set.ground(at) + Vec3::Y * 0.5;
                    set.scene.bursts.push(BurstDraw { look: BurstLook::Blood, at, toward: Vec3::Y, force: 1.0 });
                }
                continue;
            }
            let period = 1.15 + seed(key, 4) * 0.7;
            let phase = (set.t + seed(key, 5) * 3.0) / period;
            let man = set.figure(front, own, at, face + (seed(key, 6) - 0.5) * 0.5);
            man.health = 0.35 + 0.65 * seed(key, 7);
            man.standard = n == 30;
            if rank < 1.0 {
                man.activity = if seed(key, phase as u64) < 0.14 { Activity::Stagger } else { Activity::Fight };
                man.beat = Some(Beat { phase: phase.fract(), seconds: period });
                let spark = man.at + Vec3::new(0.0, 0.62, -away * 0.35);
                if set.strikes(period, seed(key, 5) * 3.0) {
                    let look = if seed(key, phase as u64 + 9) < 0.5 { BurstLook::Sparks } else { BurstLook::Dust };
                    set.scene.bursts.push(BurstDraw { look, at: spark, toward: Vec3::Y, force: 0.6 });
                }
            } else {
                man.activity = Activity::Brace;
            }
        }
        for n in 0..24u64 {
            let key = n + if away > 0.0 { 900 } else { 700 };
            let at = Vec2::new(-4.2 + (n % 12) as f32 * 0.72 + seed(key, 1) * 0.2, z + away * (3.6 + (n / 12) as f32 * 0.8));
            let period = 3.6 + seed(key, 2);
            let offset = seed(key, 3) * period;
            let phase = (set.t + offset) / period;
            let man = set.figure(back, own, at, face);
            man.activity = Activity::Fight;
            man.beat = Some(Beat { phase: phase.fract(), seconds: period });
            let from = man.at + Vec3::new(0.0, 0.74, -away * 0.3);
            if set.strikes(period, offset) {
                let to = set.ground(Vec2::new(at.x + seed(phase as u64, key) * 2.0 - 1.0, -away * (1.6 + seed(key, phase as u64) * 2.4)));
                let look = if back == FigureLook::Archer { ShotLook::Arrow } else { ShotLook::Bolt };
                set.scene.shots.push(ShotDraw { look, from, to, seconds: if back == FigureLook::Archer { 0.8 } else { 0.4 } });
            }
        }
    }
    for n in 0..16u64 {
        // The charge comes round again so that any moment shows it.
        let run = ((set.t * 4.2 + 3.0) % 22.0) - 14.0;
        let at = Vec2::new(8.6 + (n % 4) as f32 * 0.95 + seed(n, 4) * 0.3, run - (n / 4) as f32 * 1.35 - seed(n, 5) * 0.4);
        let rider = set.figure(FigureLook::Knight, red, at, 0.0);
        rider.activity = Activity::Charge;
        rider.standard = n == 1;
        let hooves = rider.at;
        if set.strikes(0.16 + seed(n, 6) * 0.05, seed(n, 7)) {
            set.scene.bursts.push(BurstDraw { look: BurstLook::Dust, at: hooves, toward: Vec3::NEG_Z, force: 0.9 });
        }
    }
    for n in 0..10u64 {
        let turn = set.t * 0.62 + n as f32 * 0.34;
        let at = Vec2::new(-9.4 + turn.sin() * 2.6, 2.0 + turn.cos() * 2.6);
        let rider = set.figure(FigureLook::Turkmen, green, at, turn + std::f32::consts::FRAC_PI_2);
        if n % 3 == 0 {
            rider.activity = Activity::Fight;
        }
    }
    for n in 0..9u64 {
        let at = Vec2::new(-3.0 + n as f32 * 0.8 + seed(n, 2), 7.0 + ((set.t * 2.6 + seed(n, 3) * 5.0) % 9.0));
        set.figure(FigureLook::SpearGuard, green, at, (seed(n, 5) - 0.5) * 0.8).activity = Activity::Rout;
    }
}

fn thrown(set: &mut Set) {
    const AGAIN: f32 = 2.4;
    for n in 0..16u64 {
        let moment = (set.t + n as f32 * 0.20) % AGAIN;
        let down = moment < THROWN_SECS;
        let stood = Vec2::new((n % 8) as f32 * 1.0 - 3.5, (n / 8) as f32 * 2.2 - 1.0);
        let at = if down { stood + Vec2::Y * 0.8 } else { stood };
        let look = if n < 8 { FigureLook::SpearGuard } else { FigureLook::Crossbowman };
        let man = set.figure(look, livery(Side::Ayyubid, GREEN), at, std::f32::consts::PI);
        if down {
            man.activity = Activity::Down;
            man.beat = Some(Beat { phase: moment / THROWN_SECS, seconds: THROWN_SECS });
        }
        let blow = set.ground(stood) + Vec3::Y * 0.4;
        if set.strikes(AGAIN, n as f32 * 0.20) {
            set.scene.bursts.push(BurstDraw { look: BurstLook::Dust, at: blow, toward: Vec3::Y, force: 2.4 });
        }
    }
}

fn fire(set: &mut Set) {
    let own = livery(Side::Crusader, BLUE);
    for (i, (x, z)) in [(-3.0, 0.0), (0.2, -0.6), (3.2, 0.4), (-1.6, 3.4), (2.0, 3.6)].into_iter().enumerate() {
        let look = [StructureLook::House, StructureLook::Bakery, StructureLook::House, StructureLook::Barracks, StructureLook::Store][i];
        let house = set.structure(look, own, Vec2::new(x, z), 0.2 * i as f32);
        house.busy = true;
        house.fire = [1.0, 0.7, 0.35, 0.0, 0.0][i];
        house.health = [0.25, 0.5, 0.75, 1.0, 1.0][i];
    }
    set.structure(StructureLook::House, own, Vec2::new(-5.8, 2.6), 0.4).stage = Stage::Rubble;
    for n in 0..10u64 {
        let path = [Vec2::new(-4.6, 1.8), Vec2::new(4.6, 2.0), Vec2::new(4.2, 5.6), Vec2::new(-4.0, 5.4)];
        let (at, facing, _) = set.stroll(&path, 1.9 + seed(n, 2) * 0.4, n as f32 * 0.1);
        set.figure(FigureLook::Settler, own, at, facing).activity = Activity::Rout;
    }
    for n in 0..6u64 {
        let period = 3.0 + seed(n, 3);
        let offset = seed(n, 4) * period;
        let at = Vec2::new(-3.4 + n as f32 * 0.8, 7.6);
        let beat = Beat { phase: ((set.t + offset) / period).fract(), seconds: period };
        let man = set.figure(FigureLook::Naffatun, livery(Side::Ayyubid, GREEN), at, std::f32::consts::PI);
        man.activity = Activity::Fight;
        man.beat = Some(beat);
        let from = man.at + Vec3::Y * 0.85;
        if set.strikes(period, offset) {
            let to = set.ground(Vec2::new(at.x * 0.8, 0.9)) + Vec3::Y * 0.5;
            set.scene.shots.push(ShotDraw { look: ShotLook::FirePot, from, to, seconds: 0.9 });
        }
    }
}

/// Two hosts drawn up in blocks, some marching, some fighting, some waiting.
fn crowd(set: &mut Set, count: usize) {
    let per = 50;
    let blocks = count.div_ceil(per);
    let across = (blocks as f32 * 1.6).sqrt().ceil() as usize;
    for block in 0..blocks {
        let green = block % 2 == 0;
        let (side, colour, looks) =
            if green { (Side::Ayyubid, GREEN, AYYUBIDS) } else { (Side::Crusader, RED, CRUSADERS) };
        let look = looks[block / 2 % 5];
        let gap = if mounted(look) { 0.62 } else { 0.46 };
        let corner = Vec2::new((block % across) as f32 * 5.0, (block / across) as f32 * 3.4)
            - Vec2::new(across as f32 * 2.5, blocks as f32 / across as f32 * 1.7);
        let drill = block % 3;
        let march = if drill == 0 { ((set.t * 0.5).sin() * 0.9, (set.t * 0.5).cos().signum()) } else { (0.0, 1.0) };
        for n in 0..per.min(count - block * per) {
            let key = (block * per + n) as u64;
            let place = Vec2::new((n % 10) as f32 * gap, (n / 10) as f32 * gap * 1.2);
            let loose = Vec2::new(seed(key, 1) - 0.5, seed(key, 2) - 0.5) * 0.12;
            let facing = if march.1 < 0.0 { std::f32::consts::PI } else { 0.0 };
            let man = set.figure(look, livery(side, colour), corner + place + loose + Vec2::Y * march.0, facing);
            man.activity = match drill {
                1 => Activity::Fight,
                _ => Activity::Idle,
            };
            man.standard = n == 4;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_name_the_harness_uses_is_understood() {
        for name in ["lineup", "poses", "poses:knight", "buildings", "town", "wall", "battle", "thrown", "fire", "crowd:500", "grounds", "works"] {
            assert!(Show::parse(name).is_some(), "{name}");
        }
        assert_eq!(Show::parse("crowd:500"), Some(Show::Crowd(500)));
        assert_eq!(Show::parse("nothing"), None);
    }
}
