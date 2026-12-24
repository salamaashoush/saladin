//! What the hand is about to do, drawn before it is done: the building or line
//! about to be laid out, and every man's place in the line about to be ordered.

use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use saladin_bridge::{MatchScoped, Mode};
use saladin_protocol::commands::stations;
use saladin_protocol::{Building, Owner, Realm};
use saladin_sim::battle_line::{Muster, Station, pitch, slot_at};
use saladin_sim::companies::company_def;
use saladin_sim::formation::heading_dir;
use saladin_sim::placement::centre;
use saladin_sim::structures::{Pen as PenKind, structure_def};
use saladin_sim::{BuildState, BuildingKind, Shape, Tile};

use super::build::Pen;
use super::feedback::{ATTACK, Echo, MARCH, MARK_SECONDS, STAND_SECONDS};
use super::pointer::Hand;
use super::{me, orders, row, team_of};
use crate::render::actors::scene::{ActorScene, Livery, RingDraw, Stage, StructureDraw};
use crate::render::core::sim_source::flat;
use crate::render::sync::{drawn_centre, links, livery_of, structure_look, structure_yaw};
use crate::terrain::{HeightField, height_at};

const ALLOWED: u32 = 0x4FBF6A;
const REFUSED: u32 = 0xD8432E;
const DRAFTED: u32 = 0xE9DFC2;
const FRONT: u32 = 0xF2E6B8;
/// Above every id the simulation or the map hands out for a building.
const FIRST_PLAN: u64 = 1 << 60;

/// Flat paint on the ground: tiles that may be built on, tiles that may not,
/// earthworks laid out but not begun, and the front of a line.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Paint {
    Allowed,
    Refused,
    Drafted,
    Front,
}

impl Paint {
    const ALL: [Self; 4] = [Self::Allowed, Self::Refused, Self::Drafted, Self::Front];

    fn colour(self) -> u32 {
        match self {
            Self::Allowed => ALLOWED,
            Self::Refused => REFUSED,
            Self::Drafted => DRAFTED,
            Self::Front => FRONT,
        }
    }
}

/// The strokes each paint lays down, compared so that meshes are made anew only
/// when something moved.
#[derive(Clone, Default, PartialEq)]
pub struct Strokes([Vec<[Vec2; 2]>; 4]);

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

/// Thin ribbons that follow the ground.
fn ribbons(field: &HeightField, strokes: &[[Vec2; 2]], wide: f32) -> Mesh {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for [from, to] in strokes {
        let steps = (from.distance(*to) * 2.0).ceil().max(1.0) as u32;
        let across = (*to - *from).normalize_or_zero().perp() * wide * 0.5;
        for step in 0..=steps {
            let at = from.lerp(*to, step as f32 / steps as f32);
            for side in [at - across, at + across] {
                positions.push([side.x, height_at(field, side.x, side.y) + 0.07, side.y]);
            }
            if step < steps {
                let base = positions.len() as u32 - 2;
                indices.extend([0, 1, 2, 2, 1, 3].map(|k| base + k));
            }
        }
    }
    let count = positions.len();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; count])
        .with_inserted_indices(Indices::U32(indices))
}

struct Sketch {
    plans: Vec<StructureDraw>,
    rings: Vec<RingDraw>,
    strokes: Strokes,
}

impl Sketch {
    fn stroke(&mut self, paint: Paint, strokes: impl IntoIterator<Item = [Vec2; 2]>) {
        self.strokes.0[paint as usize].extend(strokes);
    }

    /// One piece as a plan, coloured by whether it may stand.
    fn piece(&mut self, field: &HeightField, plan: saladin_bridge::Plan, at: Tile, livery: Livery, neighbours: u8) {
        let Some(look) = structure_look(plan.kind, plan.level) else { return };
        let middle = drawn_centre(plan.kind, at, plan.facing);
        let foot = Vec3::new(middle.x, height_at(field, middle.x, middle.y), middle.y);
        let id = FIRST_PLAN + self.plans.len() as u64;
        let draw = StructureDraw::new(id, look, livery, foot, structure_yaw(plan.kind, plan.facing));
        self.plans.push(StructureDraw { stage: Stage::Plan, links: neighbours, ..draw });
    }

    fn line(&mut self, field: &HeightField, line: &[(Muster, Station)], shape: Shape, colour: u32, fade: f32) {
        for (muster, station) in line {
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

pub fn draw(world: &mut World, mut painted: Local<Strokes>, mut paper: Local<Vec<Entity>>) {
    if world.get_resource::<HeightField>().is_none() {
        return;
    }
    let drafts = drafts(world);
    let mut sketch = Sketch { plans: Vec::new(), rings: Vec::new(), strokes: Strokes::default() };
    sketch.stroke(Paint::Drafted, drafts.into_iter().flat_map(outline));
    let field = world.resource::<HeightField>();
    let mine = me(world);
    let side = row::<Realm>(world, mine).map(livery_of).unwrap_or_default();
    let tint = |good: bool| Livery { colour: if good { ALLOWED } else { REFUSED }, ..side };

    if let Mode::Build(plan) = *world.resource::<Mode>() {
        let tiles = &world.resource::<Pen>().tiles;
        for (tile, fault) in tiles {
            sketch.stroke(if fault.is_none() { Paint::Allowed } else { Paint::Refused }, outline(*tile));
        }
        if structure_def(plan.kind).pen == PenKind::Line {
            let line: std::collections::HashSet<Tile> = tiles.iter().filter(|t| t.1.is_none()).map(|t| t.0).collect();
            let palisade = plan.kind == BuildingKind::Palisade;
            for (tile, fault) in tiles {
                let joined = links(*tile, palisade, |t| line.contains(&t));
                sketch.piece(field, plan, *tile, tint(fault.is_none()), joined);
            }
        } else if let Some((corner, fault)) = tiles.first() {
            sketch.piece(field, plan, *corner, tint(fault.is_none()), 0);
            for (radius, colour) in reaches(plan.kind) {
                let at = flat(centre(plan.kind, *corner, plan.facing));
                let at = Vec3::new(at.x, height_at(field, at.x, at.y), at.y);
                sketch.rings.push(RingDraw { at, radius, colour, dashed: true });
            }
        }
    }

    let echo = world.resource::<Echo>();
    for laid in &echo.laid {
        sketch.piece(field, laid.plan, laid.at, side, 0);
        if structure_look(laid.plan.kind, 1).is_none() {
            sketch.stroke(Paint::Drafted, outline(laid.at));
        }
    }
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
            sketch.stroke(Paint::Front, arrow(&line));
        }
    } else if let Some((line, shape, age)) = &echo.line {
        let fade = (1.0 - age / STAND_SECONDS).max(0.05).sqrt();
        sketch.line(field, line, *shape, FRONT, fade);
    }

    if *painted != sketch.strokes || paper.first().is_some_and(|e| world.get_entity(*e).is_err()) {
        let meshes = Paint::ALL.map(|paint| {
            let strokes = &sketch.strokes.0[paint as usize];
            let wide = if paint == Paint::Front { 0.14 } else { 0.07 };
            (!strokes.is_empty()).then(|| ribbons(field, strokes, wide))
        });
        for sheet in paper.drain(..) {
            world.despawn(sheet);
        }
        for (paint, mesh) in Paint::ALL.into_iter().zip(meshes) {
            let Some(mesh) = mesh else { continue };
            let mesh = world.resource_mut::<Assets<Mesh>>().add(mesh);
            let ink = ink(world, paint);
            paper.push(
                world
                    .spawn((
                        MatchScoped,
                        paint,
                        Mesh3d(mesh),
                        MeshMaterial3d(ink),
                        Transform::default(),
                        NotShadowCaster,
                        NotShadowReceiver,
                    ))
                    .id(),
            );
        }
        *painted = sketch.strokes;
    }
    let mut scene = world.resource_mut::<ActorScene>();
    if scene.plans != sketch.plans {
        scene.plans = sketch.plans;
    }
    scene.plan_rings = sketch.rings;
}

#[derive(Resource, Clone)]
struct Inks([Handle<StandardMaterial>; 4]);

fn ink(world: &mut World, paint: Paint) -> Handle<StandardMaterial> {
    if !world.contains_resource::<Inks>() {
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let inks = Paint::ALL.map(|paint| {
            let [_, r, g, b] = paint.colour().to_be_bytes();
            materials.add(StandardMaterial {
                base_color: Color::srgba_u8(r, g, b, 190),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                cull_mode: None,
                depth_bias: 2000.0,
                ..default()
            })
        });
        world.insert_resource(Inks(inks));
    }
    world.resource::<Inks>().0[paint as usize].clone()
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
    use crate::render::core::sim_source::{laid, read_world};

    #[test]
    fn outlines_keep_to_their_tile_and_follow_the_ground() {
        let field = HeightField::new(std::sync::Arc::new(read_world(&laid(11, 1))));
        let mesh = ribbons(&field, &outline(Tile::new(42, 57)), 0.07);
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        for [x, y, z] in positions {
            assert!((42.0..=43.0).contains(x) && (57.0..=58.0).contains(z), "{x} {z}");
            assert!((y - height_at(&field, *x, *z) - 0.07).abs() < 1e-4);
        }
        for (axis, edge) in [(0, 42.0), (0, 43.0), (2, 57.0), (2, 58.0)] {
            assert!(positions.iter().any(|p| (p[axis] - edge).abs() < 0.12));
        }
    }
}
