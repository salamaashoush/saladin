//! Laying out buildings: one at a time, or walls and ditches in drawn lines.

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use saladin_bridge::{BuildHint, Mode, Notice, Plan};
use saladin_protocol::commands::{check_build, check_line, prospect};
use saladin_protocol::{PlayerCommand, Tick, Treasury, Why, Works};
use saladin_sim::placement::{self, Fault, LINE_CORNERS, LINE_THICK, LINE_TILES, covered, line_tiles};
use saladin_sim::structures::{Pen as PenKind, price_at, structure_def};
use saladin_sim::{BuildingKind, Goods, Tile, V2};

use super::feedback::Echo;
use super::pointer::{Pointer, to_sim};
use super::{me, orders, row, send};

/// How near its own work a line's end is drawn to it, in tiles.
const SNAP: i32 = 1;

/// The line being drawn and what may stand where.
#[derive(Resource, Default)]
pub struct Pen {
    /// Corners put down so far.
    pub corners: Vec<Tile>,
    /// Where the button went down, until it comes up.
    pressed: Option<Tile>,
    /// The tiles under the hand and why each is refused.
    pub tiles: Vec<(Tile, Option<Fault>)>,
    asked: Option<(Plan, Vec<Tile>, u64, u32)>,
    /// Everything laid out, latest last: one tile of each, to take it back by.
    laid: Vec<Tile>,
}

#[derive(Clone, Copy)]
pub struct Presses {
    pub down: bool,
    pub up: bool,
    pub back: bool,
    pub twice: bool,
}

fn is_line(kind: BuildingKind) -> bool {
    structure_def(kind).pen == PenKind::Line
}

/// The footprint's corner tile when the pointer holds its middle.
fn corner_under(plan: Plan, at: V2) -> Tile {
    let middle = placement::centre(plan.kind, Tile::new(0, 0), plan.facing);
    let half = saladin_sim::fx!("0.5");
    Tile::under(V2::new(at.x - middle.x + half, at.y - middle.y + half))
}

/// The tile the pointer means. A line's end jumps to a neighbouring end or
/// tower of the player's own, so walls close without a gap.
fn aim(world: &World, plan: Plan) -> Option<Tile> {
    let ground = to_sim(world.resource::<Pointer>().ground?);
    if !is_line(plan.kind) {
        return Some(corner_under(plan, ground));
    }
    let here = Tile::under(ground);
    if !matches!(plan.kind, BuildingKind::Wall | BuildingKind::Palisade) {
        return Some(here);
    }
    let works = world.resource::<Works>();
    let mine = me(world);
    let piece = |t: Tile| {
        works.cell(t).filter(|c| c.owner == mine).map(|c| c.kind).or_else(|| {
            let id = works.plan(mine, t)?;
            row::<saladin_protocol::Building>(world, id).map(|b| b.kind)
        })
    };
    let walls = |t: Tile| {
        piece(t).is_some_and(|k| {
            matches!(k, BuildingKind::Wall | BuildingKind::Palisade | BuildingKind::Tower | BuildingKind::GreatTower | BuildingKind::Gatehouse)
        })
    };
    let ends = |t: Tile| walls(t) && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().filter(|(x, y)| walls(t.step(*x, *y))).count() < 2;
    if walls(here) {
        return Some(here);
    }
    let around = (-SNAP..=SNAP).flat_map(|y| (-SNAP..=SNAP).map(move |x| (x, y)));
    around.map(|(x, y)| (x * x + y * y, here.step(x, y))).filter(|(_, t)| ends(*t)).min_by_key(|(far, t)| (*far, *t)).map(|(_, t)| t).or(Some(here))
}

fn line(pen: &Pen, end: Tile) -> Vec<Tile> {
    let mut corners = pen.corners.clone();
    corners.extend(pen.pressed.filter(|t| corners.last() != Some(t)));
    if corners.last() != Some(&end) {
        corners.push(end);
    }
    corners.truncate(LINE_CORNERS);
    corners
}

pub fn pointer(world: &mut World, plan: Plan, presses: Presses) {
    if presses.back {
        let mut pen = world.resource_mut::<Pen>();
        pen.pressed = None;
        if pen.corners.pop().is_none() {
            world.insert_resource(Mode::Select);
        }
        return;
    }
    let Some(at) = aim(world, plan) else { return };
    if !is_line(plan.kind) {
        if presses.down {
            place(world, plan, at);
        }
        return;
    }
    if presses.twice {
        let corners = world.resource::<Pen>().corners.clone();
        return draw(world, plan, corners);
    }
    if presses.down {
        world.resource_mut::<Pen>().pressed = Some(at);
    }
    if presses.up
        && let Some(from) = world.resource_mut::<Pen>().pressed.take()
    {
        let mut pen = world.resource_mut::<Pen>();
        if from == at {
            // Clicked: one more corner, and the pen stays down.
            if pen.corners.last() != Some(&at) && pen.corners.len() < LINE_CORNERS {
                pen.corners.push(at);
            }
        } else {
            pen.pressed = Some(from);
            let corners = line(&pen, at);
            pen.pressed = None;
            draw(world, plan, corners);
        }
    }
}

/// Keys while a plan is in hand.
pub fn key(world: &mut World, plan: Plan, key: KeyCode) {
    match key {
        KeyCode::Enter if is_line(plan.kind) => {
            let corners = world.resource::<Pen>().corners.clone();
            draw(world, plan, corners);
        }
        KeyCode::Backspace => {
            world.resource_mut::<Pen>().corners.pop();
        }
        KeyCode::KeyR => {
            world.insert_resource(Mode::Build(Plan { facing: (plan.facing + 1) % 4, ..plan }));
        }
        KeyCode::Digit1 | KeyCode::Digit2 => {
            let level = if key == KeyCode::Digit1 { 1 } else { 2 };
            if level <= structure_def(plan.kind).levels {
                world.insert_resource(Mode::Build(Plan { level, ..plan }));
            }
        }
        _ => {}
    }
}

fn draw(world: &mut World, plan: Plan, corners: Vec<Tile>) {
    world.resource_mut::<Pen>().corners.clear();
    if corners.is_empty() {
        return;
    }
    let tiles = line_tiles(&corners, plan.thick);
    let verdicts = check_line(world, me(world), plan.kind, &tiles);
    let good: Vec<Tile> = tiles.iter().zip(&verdicts).filter(|(_, v)| v.is_ok()).map(|(t, _)| *t).collect();
    let Some(&first) = good.first() else {
        let why = verdicts.iter().find_map(|v| v.err()).map_or(Why::Nothing, Why::Place);
        world.write_message(Notice::Refused { why, at: corners.last().map(|t| t.centre()) });
        return;
    };
    world.resource_mut::<Pen>().laid.push(first);
    world.resource_mut::<Echo>().lay(plan, &good);
    send(world, PlayerCommand::Draw { kind: plan.kind, corners, thick: plan.thick, level: plan.level });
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
    if !orders::queueing(world) {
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

/// The wheel sets how thick a line is drawn.
fn wheel(world: &mut World, plan: Plan, read: &mut bevy::ecs::message::MessageCursor<MouseWheel>) -> Plan {
    let turned: f32 = read
        .read(world.resource::<Messages<MouseWheel>>())
        .map(|e| if e.unit == MouseScrollUnit::Line { e.y } else { e.y / 40.0 })
        .sum();
    if turned == 0.0 || !thickens(plan) {
        return plan;
    }
    let thick = (i32::from(plan.thick) + turned.signum() as i32).clamp(1, i32::from(LINE_THICK)) as u8;
    let plan = Plan { thick, ..plan };
    world.insert_resource(Mode::Build(plan));
    plan
}

/// Whether the wheel belongs to this plan and not to the camera.
pub fn thickens(plan: Plan) -> bool {
    is_line(plan.kind)
}

/// Asks the rules about every tile under the hand, and prices them.
pub fn measure(world: &mut World, mut read: Local<bevy::ecs::message::MessageCursor<MouseWheel>>) {
    let Mode::Build(plan) = world.resource::<Mode>().clone() else {
        read.clear(world.resource::<Messages<MouseWheel>>());
        if !world.resource::<Pen>().tiles.is_empty() {
            let mut pen = world.resource_mut::<Pen>();
            (pen.asked, pen.tiles) = (None, Vec::new());
            pen.corners.clear();
        }
        world.resource_mut::<BuildHint>().set_if_neq(BuildHint::default());
        return;
    };
    let plan = wheel(world, plan, &mut read);
    let covered_by_panel = world.resource::<Pointer>().covered;
    let Some(at) = aim(world, plan).filter(|_| !covered_by_panel) else {
        let mut pen = world.resource_mut::<Pen>();
        (pen.asked, pen.tiles) = (None, Vec::new());
        world.resource_mut::<BuildHint>().set_if_neq(BuildHint::default());
        return;
    };
    let lined = is_line(plan.kind);
    let corners = if lined { line(world.resource::<Pen>(), at) } else { vec![at] };
    // The ground itself changes with the town, and the town with the ticks.
    let version = world.resource::<Works>().version;
    let asked = (plan, corners, world.resource::<Tick>().0 / 10, version);
    if world.resource::<Pen>().asked.as_ref() != Some(&asked) {
        let mine = me(world);
        let tiles: Vec<(Tile, Option<Fault>)> = if lined {
            let tiles = line_tiles(&asked.1, plan.thick);
            let verdicts = check_line(world, mine, plan.kind, &tiles);
            tiles.into_iter().zip(verdicts.into_iter().map(Result::err)).collect()
        } else {
            let fault = check_build(world, mine, plan.kind, at, plan.facing).err();
            covered(plan.kind, at, plan.facing).map(|t| (t, fault)).collect()
        };
        let mut pen = world.resource_mut::<Pen>();
        (pen.asked, pen.tiles) = (Some(asked), tiles);
    }
    let tiles = &world.resource::<Pen>().tiles;
    let refused = tiles.iter().filter(|(_, fault)| fault.is_some()).count();
    let pieces = if lined { tiles.len() - refused } else { usize::from(refused == 0) };
    let cost = price_at(plan.kind, plan.level).times(pieces as i32);
    let stock = row::<Treasury>(world, me(world)).map_or(Goods::NONE, |t| t.0);
    let effects = if lined || refused > 0 { Vec::new() } else { prospect(world, me(world), plan.kind, at, plan.facing) };
    let hint = BuildHint {
        effects,
        tiles: tiles.len().min(LINE_TILES),
        refused,
        cost,
        affordable: stock.covers(&cost),
        fault: tiles.iter().find_map(|(_, fault)| *fault),
        at: Some(at),
    };
    world.resource_mut::<BuildHint>().set_if_neq(hint);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_held_by_its_middle() {
        for (kind, facing) in [(BuildingKind::Keep, 0), (BuildingKind::House, 1), (BuildingKind::Gatehouse, 1)] {
            let plan = Plan { facing, ..Plan::of(kind) };
            let corner = Tile::new(20, 30);
            assert_eq!(corner_under(plan, placement::centre(kind, corner, facing)), corner, "{kind:?}");
        }
    }

    #[test]
    fn a_dragged_line_runs_from_the_press_and_keeps_its_earlier_corners() {
        let pen = Pen { corners: vec![Tile::new(1, 1)], pressed: Some(Tile::new(4, 1)), ..default() };
        assert_eq!(line(&pen, Tile::new(4, 6)), [Tile::new(1, 1), Tile::new(4, 1), Tile::new(4, 6)]);
        assert_eq!(line(&Pen::default(), Tile::new(4, 6)), [Tile::new(4, 6)]);
    }
}
