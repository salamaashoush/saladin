//! Laying out buildings: one at a time, or walls and ditches in drawn lines.

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use saladin_bridge::{BuildHint, Mode, Notice, Plan};
use saladin_protocol::commands::{check_build, check_line, fit, laid, prospect, ring, towers_along};
use saladin_protocol::{PlayerCommand, Tick, Treasury, Why, Works};
use saladin_sim::placement::{self, Fault, LINE_THICK, covered};
use saladin_sim::structures::{Pen as PenKind, price_at, structure_def};
use saladin_sim::{BuildState, BuildingKind, Goods, Tile, V2};

use super::feedback::Echo;
use super::pointer::{Pointer, to_sim};
use super::stroke::Stroke;
use super::{me, orders, row, select, send};

/// How near its own work a line's end is drawn to it, in tiles.
const SNAP: i32 = 2;
/// Tiles a held building's front is pulled before it turns after the hand.
const TURN: f32 = 1.8;

/// The line being drawn and what may stand where.
#[derive(Resource, Default)]
pub struct Pen {
    /// Where the next stretch of a line drawn click by click begins.
    from: Option<Tile>,
    /// The line pulled so far, while the button is down.
    stroke: Option<Stroke>,
    /// A building set down but not let go of: its middle.
    held: Option<V2>,
    /// The tiles under the hand and why each is refused.
    pub tiles: Vec<(Tile, Option<Fault>)>,
    /// Corner tiles of the towers a wall would get.
    pub towers: Vec<Tile>,
    /// The way the building in hand would look here.
    pub facing: u8,
    asked: Option<(Plan, Vec<Tile>, u64, u32)>,
    /// Everything laid out, latest last: one tile of each, to take it back by.
    laid: Vec<Tile>,
}

impl Pen {
    /// Forgets a button that is held down, but not where a line goes on from.
    pub fn lift(&mut self) {
        (self.stroke, self.held) = (None, None);
    }

    /// Empties the hand. What was laid out may still be taken back.
    pub fn put_down(&mut self) {
        *self = Pen { laid: std::mem::take(&mut self.laid), ..Pen::default() };
    }
}

#[derive(Clone, Copy)]
pub struct Presses {
    pub down: bool,
    pub up: bool,
    pub back: bool,
}

fn is_line(kind: BuildingKind) -> bool {
    structure_def(kind).pen == PenKind::Line
}

/// The footprint's corner tile when the pointer holds its middle.
fn corner_under(kind: BuildingKind, facing: u8, at: V2) -> Tile {
    let middle = placement::centre(kind, Tile::new(0, 0), facing);
    let half = saladin_sim::fx!("0.5");
    Tile::under(V2::new(at.x - middle.x + half, at.y - middle.y + half))
}

/// The way from a middle toward the hand, in quarter turns.
fn turned_to(middle: V2, hand: V2) -> Option<u8> {
    let (x, y) = ((hand.x - middle.x).to_num::<f32>(), (hand.y - middle.y).to_num::<f32>());
    let facing = if x.abs() > y.abs() { if x > 0.0 { 1 } else { 3 } } else if y > 0.0 { 0 } else { 2 };
    (x.hypot(y) > TURN).then_some(facing)
}

/// Where the building in hand would stand and which way it would look.
fn spot(world: &World, plan: Plan) -> Option<(Tile, u8)> {
    let hand = to_sim(world.resource::<Pointer>().ground?);
    let own = matches!(plan.kind, BuildingKind::Stair) || placement::is_curtain(plan.kind);
    if let Some(middle) = world.resource::<Pen>().held
        && !own
    {
        let facing = turned_to(middle, hand).unwrap_or(world.resource::<Pen>().facing);
        return Some((corner_under(plan.kind, facing, middle), facing));
    }
    let as_held = (corner_under(plan.kind, plan.facing, hand), plan.facing);
    Some(fit(world, me(world), plan.kind, hand, plan.facing).unwrap_or(as_held))
}

/// The tile a line's end means, and whether it has met the player's own work:
/// it jumps to a piece close by, so walls close without a gap.
fn aim(world: &World, plan: Plan) -> Option<(Tile, bool)> {
    let here = Tile::under(to_sim(world.resource::<Pointer>().ground?));
    if !matches!(plan.kind, BuildingKind::Wall | BuildingKind::Palisade) {
        return Some((here, false));
    }
    let near = |t: Tile| (t.tx - here.tx).abs().max((t.ty - here.ty).abs()) <= SNAP;
    // The line's own beginning calls it home once it has gone round.
    if let Some(home) = world.resource::<Pen>().stroke.as_ref().filter(|s| s.turns()).map(Stroke::start).filter(|&t| near(t)) {
        return Some((home, true));
    }
    let works = world.resource::<Works>();
    let mine = me(world);
    let walls = |t: Tile| {
        let stands = works.cell(t).filter(|c| c.owner == mine).map(|c| c.kind);
        stands.or_else(|| works.planned(mine, t)).is_some_and(placement::is_curtain)
    };
    let beside = |t: Tile| [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().filter(|(x, y)| walls(t.step(*x, *y))).count();
    let around = (-SNAP..=SNAP).flat_map(|y| (-SNAP..=SNAP).map(move |x| (x, y)));
    let met = around
        .map(|(x, y)| (x * x + y * y, here.step(x, y)))
        .filter(|(_, t)| walls(*t))
        // An open end calls from further off than the middle of a wall.
        .filter_map(|(far, t)| if beside(t) < 2 { Some((far, t)) } else { (far <= 2).then_some((far + 2, t)) })
        .min();
    Some(met.map_or((here, false), |(_, t)| (t, true)))
}

fn slanting(world: &World) -> bool {
    select::ctrl(world)
}

/// The corners of a stretch laid between two clicks. The piece's own turn says
/// which way it bends first.
fn stretch(world: &World, plan: Plan, from: Tile, to: Tile, met: bool) -> Vec<Tile> {
    if from == to {
        vec![to]
    } else if slanting(world) {
        placement::slanted(from, to, plan.facing % 2 == 0, met)
    } else {
        placement::squared(from, to, plan.facing % 2 == 1, met)
    }
}

/// The corners of the line in hand, ending at `at`.
fn corners(world: &World, plan: Plan, at: Tile, met: bool) -> Vec<Tile> {
    let pen = world.resource::<Pen>();
    match &pen.stroke {
        Some(stroke) if stroke.turns() || stroke.start() != at => {
            if slanting(world) { stroke.slanting(at, met) } else { stroke.corners(at, met) }
        }
        _ => stretch(world, plan, pen.from.unwrap_or(at), at, met),
    }
}

/// A piece of the player's own that serves this line where it is. A line drawn
/// over it leaves it alone.
fn serves(world: &World, mine: u64, kind: BuildingKind, t: Tile) -> bool {
    let works = world.resource::<Works>();
    let stands = works.cell(t).filter(|c| c.owner == mine && c.state != BuildState::Rubble).map(|c| c.kind);
    stands.or_else(|| works.planned(mine, t)).is_some_and(|there| {
        there == kind || placement::is_curtain(kind) && placement::is_curtain(there) && !placement::replaces(kind, there)
    })
}

/// The tiles a line would newly cover, why each may be refused, and how many
/// are served already.
fn survey(world: &World, mine: u64, plan: Plan, corners: &[Tile]) -> (Vec<(Tile, Option<Fault>)>, usize) {
    let all = laid(world, mine, plan.kind, corners, plan.thick);
    let fresh: Vec<Tile> = all.iter().copied().filter(|&t| !serves(world, mine, plan.kind, t)).collect();
    let verdicts = check_line(world, mine, plan.kind, &fresh);
    let kept = all.len() - fresh.len();
    (fresh.into_iter().zip(verdicts.into_iter().map(Result::err)).collect(), kept)
}

pub fn pointer(world: &mut World, plan: Plan, presses: Presses) {
    if presses.back {
        let mut pen = world.resource_mut::<Pen>();
        let busy = pen.from.take().is_some() | pen.stroke.take().is_some() | pen.held.take().is_some();
        if !busy {
            world.insert_resource(Mode::Select);
        }
        return;
    }
    if !is_line(plan.kind) {
        let Some((at, facing)) = spot(world, plan) else { return };
        if presses.down {
            let mut pen = world.resource_mut::<Pen>();
            (pen.held, pen.facing) = (Some(placement::centre(plan.kind, at, facing)), facing);
        } else if presses.up && world.resource_mut::<Pen>().held.take().is_some() {
            place(world, Plan { facing, ..plan }, at);
        }
        return;
    }
    let Some((at, met)) = aim(world, plan) else { return };
    if presses.down {
        world.resource_mut::<Pen>().stroke = Some(Stroke::begin(at));
    }
    follow(world);
    if !presses.up || world.resource::<Pen>().stroke.is_none() {
        return;
    }
    let corners = corners(world, plan, at, met);
    let mut pen = world.resource_mut::<Pen>();
    let clicked = pen.stroke.take().is_some_and(|s| !s.turns() && s.start() == at);
    match pen.from.take() {
        // The first click only says where to begin.
        None if clicked => pen.from = Some(at),
        Some(from) if clicked => {
            let there = from == at && serves(world, me(world), plan.kind, at);
            let end = corners.last().copied();
            if !there && draw(world, plan, corners) && !met && from != at {
                world.resource_mut::<Pen>().from = end;
            }
        }
        _ => {
            draw(world, plan, corners);
        }
    }
}

/// Lets the line in hand bend after it.
fn follow(world: &mut World) {
    let Some(ground) = world.resource::<Pointer>().ground else { return };
    let free = slanting(world);
    if let Some(stroke) = world.resource_mut::<Pen>().stroke.as_mut().filter(|_| !free) {
        stroke.follow(Tile::under(to_sim(ground)));
    }
}

/// Keys while a plan is in hand.
pub fn key(world: &mut World, plan: Plan, key: KeyCode) {
    if let Some(stroke) = world.resource_mut::<Pen>().stroke.as_mut().filter(|_| key == KeyCode::KeyR) {
        return stroke.flip();
    }
    let taken = match key {
        KeyCode::Enter => {
            world.resource_mut::<Pen>().from = None;
            return;
        }
        KeyCode::Backspace => return undo(world),
        KeyCode::KeyR => Plan { facing: (plan.facing + 1) % 4, ..plan },
        KeyCode::KeyT if plan.kind == BuildingKind::Wall => Plan { towers: !plan.towers, ..plan },
        KeyCode::Digit1 => Plan { level: 1, ..plan },
        KeyCode::Digit2 if structure_def(plan.kind).levels > 1 && is_line(plan.kind) => Plan { level: 2, ..plan },
        _ => return,
    };
    world.insert_resource(Mode::Build(taken));
}

/// Lays a stretch. False when none of it may stand.
fn draw(world: &mut World, plan: Plan, corners: Vec<Tile>) -> bool {
    let mine = me(world);
    let towers = if plan.towers { towers_along(world, mine, &corners) } else { Vec::new() };
    let (tiles, _) = survey(world, mine, plan, &corners);
    let good: Vec<Tile> = tiles.iter().filter(|t| t.1.is_none()).map(|t| t.0).collect();
    let Some(&first) = good.first().or(towers.first()) else {
        let why = tiles.iter().find_map(|t| t.1).map_or(Why::Nothing, Why::Place);
        world.write_message(Notice::Refused { why, at: corners.last().map(|t| t.centre()) });
        return false;
    };
    world.resource_mut::<Pen>().laid.push(first);
    let mut echo = world.resource_mut::<Echo>();
    echo.lay(plan, &good);
    echo.lay(Plan::of(BuildingKind::Tower), &towers);
    send(world, PlayerCommand::Draw { kind: plan.kind, corners, thick: plan.thick, level: plan.level, towers: plan.towers });
    true
}

fn place(world: &mut World, plan: Plan, at: Tile) {
    if let Err(fault) = check_build(world, me(world), plan.kind, at, plan.facing) {
        let middle = placement::centre(plan.kind, at, plan.facing);
        world.write_message(Notice::Refused { why: Why::Place(fault), at: Some(middle) });
        return;
    }
    world.resource_mut::<Pen>().laid.push(at);
    world.resource_mut::<Echo>().lay(plan, &[at]);
    send(world, PlayerCommand::Build { kind: plan.kind, at, facing: plan.facing });
    // A castle is given its towers and stairs by the handful.
    let many = matches!(plan.kind, BuildingKind::Tower | BuildingKind::Stair);
    if !many && !orders::queueing(world) {
        world.insert_resource(Mode::Select);
    }
}

/// Takes back the last thing laid out that is still unfinished.
pub fn undo(world: &mut World) {
    let mine = me(world);
    while let Some(at) = world.resource_mut::<Pen>().laid.pop() {
        let works = world.resource::<Works>();
        let id = works.plan(mine, at).or_else(|| works.cell(at).filter(|c| c.owner == mine).map(|c| c.id));
        let Some(building) = id.filter(|id| row::<saladin_protocol::Raising>(world, *id).is_some()) else { continue };
        send(world, PlayerCommand::Cancel { building, whole: true });
        return;
    }
    world.write_message(Notice::Refused { why: Why::Nothing, at: None });
}

/// With Alt held the wheel sets how thick a wall is drawn.
fn wheel(world: &mut World, plan: Plan, read: &mut bevy::ecs::message::MessageCursor<MouseWheel>) -> Plan {
    let turned: f32 = read
        .read(world.resource::<Messages<MouseWheel>>())
        .map(|e| if e.unit == MouseScrollUnit::Line { e.y } else { e.y / 40.0 })
        .sum();
    if turned == 0.0 || !thickens(world.resource::<Mode>(), world.resource::<ButtonInput<KeyCode>>()) {
        return plan;
    }
    let thick = (i32::from(plan.thick) + turned.signum() as i32).clamp(1, i32::from(LINE_THICK)) as u8;
    let plan = Plan { thick, ..plan };
    world.insert_resource(Mode::Build(plan));
    plan
}

/// Whether the wheel belongs to the plan in hand and not to the camera.
pub fn thickens(mode: &Mode, keys: &ButtonInput<KeyCode>) -> bool {
    matches!(mode, Mode::Build(plan) if is_line(plan.kind)) && keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
}

fn put_by(world: &mut World) {
    let mut pen = world.resource_mut::<Pen>();
    (pen.asked, pen.tiles, pen.towers) = (None, Vec::new(), Vec::new());
    world.resource_mut::<BuildHint>().set_if_neq(BuildHint::default());
}

/// Asks the rules about every tile under the hand, and prices them.
pub fn measure(world: &mut World, mut read: Local<bevy::ecs::message::MessageCursor<MouseWheel>>) {
    let Mode::Build(plan) = world.resource::<Mode>().clone() else {
        read.clear(world.resource::<Messages<MouseWheel>>());
        if !world.resource::<Pen>().tiles.is_empty() {
            put_by(world);
        }
        let mut pen = world.resource_mut::<Pen>();
        (pen.from, pen.stroke, pen.held) = (None, None, None);
        return;
    };
    let plan = wheel(world, plan, &mut read);
    let lined = is_line(plan.kind);
    let held = {
        let pen = world.resource::<Pen>();
        pen.stroke.is_some() || pen.held.is_some()
    };
    let under = if world.resource::<Pointer>().covered && !held {
        None
    } else if lined {
        aim(world, plan).map(|(at, met)| {
            (at, plan.facing, corners(world, plan, at, met))
        })
    } else {
        spot(world, plan).map(|(at, facing)| (at, facing, vec![at]))
    };
    let Some((at, facing, corners)) = under else { return put_by(world) };
    let plan = Plan { facing, ..plan };
    let mine = me(world);
    // The ground itself changes with the town, and the town with the ticks.
    let version = world.resource::<Works>().version;
    let asked = (plan, corners, world.resource::<Tick>().0 / 10, version);
    if world.resource::<Pen>().asked.as_ref() == Some(&asked) {
        return;
    }
    let towers = if plan.towers { towers_along(world, mine, &asked.1) } else { Vec::new() };
    let joins = lined && asked.1.iter().all(|&corner| corner == at) && serves(world, mine, plan.kind, at);
    let (tiles, kept) = if joins {
        (Vec::new(), 0)
    } else if lined {
        survey(world, mine, plan, &asked.1)
    } else {
        let fault = check_build(world, mine, plan.kind, at, facing).err();
        (covered(plan.kind, at, facing).map(|t| (t, fault)).collect(), 0)
    };
    let under_tower = |t: Tile| towers.iter().any(|&at| covered(BuildingKind::Tower, at, 0).any(|c| c == t));
    let refused = tiles.iter().filter(|(_, fault)| fault.is_some()).count();
    let good: Vec<Tile> = tiles.iter().filter(|t| t.1.is_none()).map(|t| t.0).collect();
    let pieces = if lined { good.iter().filter(|&&t| !under_tower(t)).count() } else { usize::from(refused == 0) };
    let mut cost = price_at(plan.kind, plan.level).times(pieces as i32);
    cost.add_all(&price_at(BuildingKind::Tower, 1).times(towers.len() as i32));
    let stock = row::<Treasury>(world, mine).map_or(Goods::NONE, |t| t.0);
    let effects = if lined || refused > 0 { Vec::new() } else { prospect(world, mine, plan.kind, at, facing) };
    let closes = placement::is_curtain(plan.kind) && !good.is_empty() && ring(world, mine, &[]).is_none();
    let closed = closes.then(|| ring(world, mine, &good)).flatten();
    let hint = BuildHint {
        effects,
        tiles: tiles.len(),
        joins,
        kept,
        refused,
        cost,
        affordable: stock.covers(&cost),
        fault: tiles.iter().find_map(|(_, fault)| *fault),
        at: Some(at),
        towers: towers.len(),
        ring: closed.map(|gates| gates + usize::from(plan.kind == BuildingKind::Gatehouse)),
    };
    world.resource_mut::<BuildHint>().set_if_neq(hint);
    let mut pen = world.resource_mut::<Pen>();
    if pen.held.is_none() {
        pen.facing = facing;
    }
    (pen.asked, pen.tiles, pen.towers) = (Some(asked), tiles, towers);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_held_by_its_middle() {
        for (kind, facing) in [(BuildingKind::Keep, 0), (BuildingKind::House, 1), (BuildingKind::Gatehouse, 1)] {
            let corner = Tile::new(20, 30);
            assert_eq!(corner_under(kind, facing, placement::centre(kind, corner, facing)), corner, "{kind:?}");
        }
    }

    #[test]
    fn a_held_building_looks_where_the_hand_pulls_it() {
        let at = |x: i32, y: i32| V2::new(saladin_sim::Fx::from_num(x), saladin_sim::Fx::from_num(y));
        let turned = |x, y| turned_to(at(10, 10), at(x, y));
        assert_eq!([turned(10, 14), turned(14, 11), turned(9, 6), turned(5, 10)], [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!(turned(11, 10), None, "a tremble turns nothing");
    }
}
