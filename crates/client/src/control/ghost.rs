//! What the hand is about to do, drawn before it is done: the building or line
//! about to be laid out, and every man's place in the line about to be ordered.

use bevy::prelude::*;
use saladin_bridge::Mode;
use saladin_protocol::commands::stations;
use saladin_protocol::{Building, Owner, Realm};
use saladin_sim::battle_line::{Muster, Station, pitch, slot_at};
use saladin_sim::companies::company_def;
use saladin_sim::formation::heading_dir;
use saladin_sim::placement::{centre, covered, is_curtain};
use saladin_sim::structures::{Pen as PenKind, structure_def};
use saladin_sim::{BuildState, BuildingKind, Shape, Tile};

use super::build::Pen;
use super::feedback::{ATTACK, Echo, MARCH, MARK_SECONDS, STAND_SECONDS};
use super::pointer::Hand;
use super::{me, orders, row, team_of};
use crate::render::actors::scene::{ActorScene, LineDraw, Livery, RingDraw, Stage, StructureDraw};
use crate::render::core::sim_source::flat;
use crate::render::flora::plants::PlannedOver;
use crate::render::sync::{drawn_centre, links, livery_of, slant, structure_look, structure_yaw, top};
use crate::terrain::{HeightField, height_at};

pub const ALLOWED: u32 = 0x4FBF6A;
pub const REFUSED: u32 = 0xD8432E;
const DRAFTED: u32 = 0xE9DFC2;
const FRONT: u32 = 0xF2E6B8;
/// Above every id the simulation or the map hands out for a building.
const FIRST_PLAN: u64 = 1 << 60;

fn outline(tile: Tile) -> [[Vec2; 2]; 4] {
    let low = Vec2::new(tile.tx as f32, tile.ty as f32) + 0.06;
    let high = low + 0.88;
    let (b, d) = (Vec2::new(high.x, low.y), Vec2::new(low.x, high.y));
    [[low, b], [b, high], [high, d], [d, low]]
}

/// An arrow from the middle of the front, the way it will face.
fn arrow(front: &[(Muster, Station)]) -> Vec<[Vec2; 2]> {
    let Some((_, first)) = front.first() else { return Vec::new() };
    let ahead = flat(heading_dir(first.facing));
    let across = Vec2::new(-ahead.y, ahead.x);
    let along = |s: &Station| flat(s.at).dot(across);
    let half = |m: &Muster, s: &Station| pitch(m.kind).to_num::<f32>() * f32::from(s.files.max(1)) * 0.5;
    let left = front.iter().map(|(m, s)| along(s) - half(m, s)).fold(f32::MAX, f32::min);
    let right = front.iter().map(|(m, s)| along(s) + half(m, s)).fold(f32::MIN, f32::max);
    let foremost = front.iter().map(|(_, s)| flat(s.at).dot(ahead)).fold(f32::MIN, f32::max) + 0.8;
    let place = |a: f32, f: f32| across * a + ahead * f;
    let middle = (left + right) * 0.5;
    let tip = place(middle, foremost + 1.5);
    let wing = |side: f32| place(middle + side * 0.45, foremost + 0.95);
    vec![
        [place(left, foremost), place(right, foremost)],
        [place(middle, foremost), tip],
        [wing(-1.0), tip],
        [wing(1.0), tip],
    ]
}

/// The ground a company will cover.
fn plate(muster: &Muster, station: &Station, shape: Shape, colour: u32) -> LineDraw {
    let ahead = flat(heading_dir(station.facing));
    let across = Vec2::new(-ahead.y, ahead.x);
    let gap = pitch(muster.kind);
    let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
    for slot in 0..muster.men {
        let at = flat(slot_at(station.at, station.facing, shape, slot, muster.men, station.files, gap));
        let own = Vec2::new(at.dot(across), at.dot(ahead));
        (low, high) = (low.min(own), high.max(own));
    }
    let margin = gap.to_num::<f32>() * 0.62;
    let middle = ahead * (low.y + high.y) * 0.5;
    LineDraw {
        from: across * (low.x - margin) + middle,
        to: across * (high.x + margin) + middle,
        wide: high.y - low.y + margin * 2.0,
        colour,
        plate: true,
    }
}

#[derive(Default)]
pub struct Sketch {
    plans: Vec<StructureDraw>,
    pub rings: Vec<RingDraw>,
    pub lines: Vec<LineDraw>,
}

/// Companies about to be drawn up: every man's place, and the way they face.
pub fn front(field: &HeightField, line: &[(Muster, Station)], shape: Shape, colour: u32) -> Sketch {
    let mut sketch = Sketch::default();
    sketch.line(field, line, shape, colour, 1.0);
    sketch.stroke(FRONT, arrow(line));
    sketch
}

pub const MARCHING: u32 = MARCH;

impl Sketch {
    fn stroke(&mut self, colour: u32, strokes: impl IntoIterator<Item = [Vec2; 2]>) {
        let wide = if colour == FRONT { 0.26 } else { 0.07 };
        self.lines.extend(strokes.into_iter().map(|[from, to]| LineDraw { from, to, wide, colour, plate: false }));
    }

    /// One piece as a plan, coloured by whether it may stand.
    fn piece(&mut self, map: &saladin_sim::GameMap, field: &HeightField, plan: saladin_bridge::Plan, at: Tile, livery: Livery, (neighbours, slant): (u8, Option<u8>)) {
        let Some(look) = structure_look(plan.kind, plan.level) else { return };
        let facing = saladin_sim::placement::fronting(map, plan.kind, at, plan.facing);
        let middle = drawn_centre(plan.kind, at, facing);
        let foot = Vec3::new(middle.x, height_at(field, middle.x, middle.y), middle.y);
        let id = FIRST_PLAN + self.plans.len() as u64;
        let draw = StructureDraw::new(id, look, livery, foot, structure_yaw(plan.kind, facing));
        self.plans.push(StructureDraw { stage: Stage::Plan, links: neighbours, slant, ..draw });
    }

    fn line(&mut self, field: &HeightField, line: &[(Muster, Station)], shape: Shape, colour: u32, fade: f32) {
        for (muster, station) in line {
            self.lines.push(plate(muster, station, shape, colour));
            let radius = company_def(muster.kind).radius.to_num::<f32>().max(0.25) * 0.85 * fade;
            for slot in 0..muster.men {
                let at = slot_at(station.at, station.facing, shape, slot, muster.men, station.files, pitch(muster.kind));
                let at = flat(at);
                let at = Vec3::new(at.x, height_at(field, at.x, at.y), at.y);
                self.rings.push(RingDraw { at, radius, colour, dashed: false });
            }
        }
    }
}

pub fn draw(world: &mut World) {
    if world.get_resource::<HeightField>().is_none() {
        return;
    }
    let drafts = drafts(world);
    let mut sketch = Sketch::default();
    sketch.stroke(DRAFTED, drafts.into_iter().flat_map(outline));
    let field = world.resource::<HeightField>();
    let map: &saladin_sim::GameMap = world.resource::<saladin_protocol::Map>();
    let mine = me(world);
    let side = row::<Realm>(world, mine).map(livery_of).unwrap_or_default();
    let tint = |good: bool| Livery { colour: if good { ALLOWED } else { REFUSED }, ..side };

    if let Mode::Build(plan) = *world.resource::<Mode>() {
        let pen = world.resource::<Pen>();
        let (tiles, plan) = (&pen.tiles, saladin_bridge::Plan { facing: pen.facing, ..plan });
        let tower = saladin_bridge::Plan::of(BuildingKind::Tower);
        for at in &pen.towers {
            sketch.piece(map, field, tower, *at, tint(true), (0, None));
        }
        let hidden = |t: Tile| pen.towers.iter().any(|at| covered(BuildingKind::Tower, *at, 0).any(|c| c == t));
        for (tile, fault) in tiles {
            sketch.stroke(if fault.is_none() { ALLOWED } else { REFUSED }, outline(*tile));
        }
        if structure_def(plan.kind).pen == PenKind::Line {
            let line: std::collections::HashSet<Tile> = tiles.iter().filter(|t| t.1.is_none()).map(|t| t.0).collect();
            let line = |t: Tile| line.contains(&t) || hidden(t) || curtain(world, mine, t) >= Some(top(plan.kind, plan.level));
            let palisade = plan.kind == BuildingKind::Palisade;
            for (tile, fault) in tiles.iter().filter(|t| !hidden(t.0)) {
                let own = Some(top(plan.kind, plan.level));
                let height = |t: Tile| if line(t) && !hidden(t) && curtain(world, mine, t).is_none() { own } else { curtain(world, mine, t) };
                let aslant = slant(*tile, |t| !hidden(t) && height(t) == own, |t| hidden(t) || height(t).is_some_and(|h| Some(h) != own));
                sketch.piece(map, field, plan, *tile, tint(fault.is_none()), (links(*tile, palisade, line), aslant));
            }
        } else if let Some((corner, fault)) = tiles.first() {
            sketch.piece(map, field, plan, *corner, tint(fault.is_none()), (0, None));
            for (radius, colour) in reaches(plan.kind) {
                let at = flat(centre(plan.kind, *corner, plan.facing));
                let at = Vec3::new(at.x, height_at(field, at.x, at.y), at.y);
                sketch.rings.push(RingDraw { at, radius, colour, dashed: true });
            }
        }
    }

    let mut planned: std::collections::HashSet<(i32, i32)> = match world.resource::<Mode>() {
        Mode::Build(plan) => {
            let pen = world.resource::<Pen>();
            let lined = structure_def(plan.kind).pen == PenKind::Line;
            let under = pen.tiles.iter().take(if lined { usize::MAX } else { 1 });
            let towers = pen.towers.iter().flat_map(|at| covered(BuildingKind::Tower, *at, 0));
            under.flat_map(|(tile, _)| covered(plan.kind, *tile, pen.facing)).chain(towers).map(|t| (t.tx, t.ty)).collect()
        }
        _ => Default::default(),
    };
    planned.extend(world.resource::<saladin_protocol::Works>().plans_of(mine).map(|t| (t.tx, t.ty)));

    if *world.resource::<Mode>() == Mode::Raze {
        sketch.stroke(REFUSED, world.resource::<super::strike::Strike>().tiles.iter().flat_map(|t| outline(*t)));
    }

    let echo = world.resource::<Echo>();
    let laid = echo.laid.iter().filter(|laid| is_curtain(laid.plan.kind));
    let laid: std::collections::HashMap<Tile, u8> = laid
        .flat_map(|laid| covered(laid.plan.kind, laid.at, laid.plan.facing).map(|t| (t, top(laid.plan.kind, laid.plan.level))))
        .collect();
    let first = sketch.plans.len();
    for piece in &echo.laid {
        let palisade = piece.plan.kind == BuildingKind::Palisade;
        let own = Some(top(piece.plan.kind, piece.plan.level));
        let joined = links(piece.at, palisade, |t| laid.contains_key(&t) || curtain(world, mine, t) >= own);
        let height = |t: Tile| laid.get(&t).copied().or_else(|| curtain(world, mine, t));
        let aslant = slant(piece.at, |t| height(t) == own, |t| height(t).is_some_and(|h| Some(h) != own));
        sketch.piece(map, field, piece.plan, piece.at, side, (joined, aslant));
        let laid = piece;
        if structure_look(laid.plan.kind, 1).is_none() {
            sketch.stroke(DRAFTED, outline(laid.at));
        }
    }
    sketch.plans[first..].iter_mut().for_each(|draw| draw.stage = Stage::Laid);
    for (at, colour, age) in &echo.marks {
        let at = flat(*at);
        let gone = age / MARK_SECONDS;
        let foot = Vec3::new(at.x, height_at(field, at.x, at.y), at.y);
        for ripple in [0.9, 0.55] {
            let radius = ripple * (1.0 - gone).max(0.05);
            sketch.rings.push(RingDraw { at: foot, radius, colour: *colour, dashed: false });
        }
    }
    let front = world.resource::<Hand>().front;
    let asked = front.and_then(|front| Some((front, orders::preview(world, &front)?)));
    if let Some((front, (companies, intent))) = asked.filter(|(front, _)| front.drawn().is_some()) {
        if let Ok(line) = stations(world, mine, companies, &intent) {
            let colour = if front.verb == Some(saladin_bridge::Verb::Advance) { ATTACK } else { MARCH };
            sketch.line(field, &line, intent.shape, colour, 1.0);
            sketch.stroke(FRONT, arrow(&line));
        }
    } else if let Some((line, shape, age)) = &echo.line {
        let fade = (1.0 - age / STAND_SECONDS).max(0.05).sqrt();
        sketch.line(field, line, *shape, FRONT, fade);
    }

    world.resource_mut::<PlannedOver>().set_if_neq(PlannedOver(planned));
    let mut scene = world.resource_mut::<ActorScene>();
    if scene.plans != sketch.plans {
        scene.plans = sketch.plans;
    }
    scene.plan_rings = sketch.rings;
    scene.plan_lines = sketch.lines;
}

/// How high a line of his runs on here, raised or only drawn.
fn curtain(world: &World, mine: u64, t: Tile) -> Option<u8> {
    let works = world.resource::<saladin_protocol::Works>();
    let stands = works.cell(t).filter(|c| c.owner == mine && c.state != BuildState::Rubble).map(|c| c.id);
    let piece = row::<Building>(world, stands.or_else(|| works.plan(mine, t))?)?;
    is_curtain(piece.kind).then(|| top(piece.kind, piece.level))
}

/// How far the building would reach once it stands.
fn reaches(kind: BuildingKind) -> Vec<(f32, u32)> {
    let def = structure_def(kind);
    let mut out = Vec::new();
    if def.store {
        out.push((saladin_sim::supply::SUPPLY_RADIUS.to_num(), 0xCFE3EA));
    }
    out
}

/// Tiles of earthworks laid out by this side and not begun. They have no model,
/// so their outline is all there is to see.
fn drafts(world: &mut World) -> Vec<Tile> {
    let team = team_of(world, me(world));
    let mut all = world.query::<(&Owner, &Building)>();
    let mut out: Vec<(u64, Tile)> = all
        .iter(world)
        .filter(|(_, b)| b.state == BuildState::Blueprint && structure_look(b.kind, b.level).is_none())
        .map(|(o, b)| (o.0, b.at))
        .collect();
    out.retain(|(owner, _)| team_of(world, *owner) == team);
    out.sort_unstable_by_key(|(_, t)| *t);
    out.into_iter().map(|(_, t)| t).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use saladin_sim::{CompanyKind, Fx, V2};

    #[test]
    fn an_outline_closes_inside_its_own_tile() {
        let strokes = outline(Tile::new(42, 57));
        for (n, [from, to]) in strokes.iter().enumerate() {
            assert_eq!(strokes[(n + 1) % 4][0], *to);
            assert!((42.0..=43.0).contains(&from.x) && (57.0..=58.0).contains(&from.y));
        }
    }

    #[test]
    fn the_arrow_points_the_way_the_line_faces() {
        let at = V2::new(Fx::from_num(50), Fx::from_num(60));
        let muster = Muster { id: 1, kind: CompanyKind::Levy, men: 12, pos: at };
        for facing in 0..16 {
            let strokes = arrow(&[(muster, Station { id: 1, at, facing, files: 6 })]);
            let [foot, tip] = strokes[1];
            assert!((tip - foot).normalize().dot(flat(heading_dir(facing))) > 0.999);
            let [left, right] = strokes[0];
            assert!(((left + right) * 0.5).distance(foot) < 1e-3);
        }
    }
}
