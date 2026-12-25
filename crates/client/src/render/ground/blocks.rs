//! What has come down from the cliffs. The blocks wear the ground's own
//! material, so they are the rock they stand on.

use bevy::prelude::*;

use super::material::GroundMaterial;
use saladin_bridge::MatchScoped;
use crate::render::core::crags;
use crate::render::core::noise::{draw, noise};
use crate::render::core::sim_source::{APRON, GroundKind, LATTICE, TILES};
use crate::render::flora::models::Model;
use crate::render::flora::plants::road_tiles;
use crate::terrain::{HeightField, bed_height_at, height_at};

const MODELS: [&str; 4] = ["rock_fallen_1", "rock_fallen_2", "rock_fallen_3", "rock_fallen_4"];

/// The largest a fallen block may be where men walk.
const STEPPED_OVER: f32 = 0.42;

#[derive(Clone, Copy, Debug)]
pub struct Block {
    /// Picks one of the shapes, 0..1.
    shape: f32,
    pub at: Vec3,
    pub size: f32,
    /// Its length, height and breadth beside `size`.
    build: Vec3,
    pub turn: Quat,
}

/// Every block of a world.
pub fn placed(field: &HeightField) -> Vec<Block> {
    let fields = field.fields();
    let salt = fields.identity as u32 ^ 0xb10c;
    let cliff = crags::share(&fields.kind, |kind| kind == GroundKind::Cliff);
    let roads = road_tiles(fields);
    let ground = |p: Vec2| bed_height_at(field, p.x, p.y);
    let slope = |p: Vec2| Vec2::new(ground(p + Vec2::X) - ground(p - Vec2::X), ground(p + Vec2::Y) - ground(p - Vec2::Y)) / 2.0;
    let mut out = Vec::new();
    for i in 0..TILES * TILES {
        let (tx, tz) = (i % TILES, i / TILES);
        let here = cliff[(tz * 2 + 1) * LATTICE + tx * 2 + 1];
        if here < 0.03 {
            continue;
        }
        for k in 0..3u32 {
            let roll = |n: u32| draw(tx as i32, tz as i32, salt ^ (k * 32 + n));
            let mut at = Vec2::new(tx as f32 + roll(0), tz as f32 + roll(1)) - APRON as f32;
            let steep = slope(at);
            let uphill = steep.normalize_or_zero();
            let (above, below) = (ground(at + uphill * 3.0) - ground(at), ground(at) - ground(at - uphill * 3.0));
            // Falls come down in places, not evenly along the wall.
            let fallen = noise(at * 0.13, salt ^ 0x77);
            let foot = above > 1.2 && above > below * 1.6;
            let (chance, size) = if foot {
                at -= uphill * roll(2) * 2.6;
                ((fallen - 0.28).max(0.0) * 0.7, 0.16 + roll(3).powi(3) * 0.5)
            } else {
                (0.02, 0.2 + roll(3) * 0.3)
            };
            if roll(4) >= chance {
                continue;
            }
            let tile = (at + APRON as f32).floor();
            if tile.min_element() < 0.0 || tile.max_element() >= TILES as f32 {
                continue;
            }
            let tile = tile.y as usize * TILES + tile.x as usize;
            // A man must be able to walk where the ground looks open.
            let open = fields.kind[tile] != GroundKind::Cliff;
            let size = if open { size.min(STEPPED_OVER) } else { size };
            if roads[tile] || height_at(field, at.x, at.y) > ground(at) + 0.05 {
                continue;
            }
            // Slabs split off the beds: longer than high, and they come to rest
            // on an edge or half buried rather than square on the ground.
            let build = Vec3::new(0.95 + roll(12) * 0.45, 0.50 + roll(13) * 0.35, 0.70 + roll(14) * 0.35);
            let tilt = |n: u32| (roll(n) - 0.5) * 0.9;
            out.push(Block {
                shape: roll(11),
                at: Vec3::new(at.x, ground(at) - size * (0.14 + roll(15) * 0.14), at.y),
                size,
                build,
                turn: Quat::from_rotation_y(roll(8) * std::f32::consts::TAU)
                    * Quat::from_rotation_x(tilt(9))
                    * Quat::from_rotation_z(tilt(10)),
            });
        }
    }
    out
}

pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, ground: &Handle<GroundMaterial>, field: &HeightField) {
    let shapes: Vec<Model> = MODELS.iter().filter_map(|name| Model::load(name, false, meshes)).collect();
    if shapes.len() < MODELS.len() {
        warn!("only {} of {} fallen rocks were found", shapes.len(), MODELS.len());
    }
    for block in placed(field) {
        let Some(model) = shapes.get((block.shape * shapes.len() as f32 * 0.999) as usize) else { continue };
        commands.spawn((
            Mesh3d(model.drawn.0[2].clone()),
            model.drawn.clone(),
            MeshMaterial3d(ground.clone()),
            Transform::from_translation(block.at).with_rotation(block.turn).with_scale(block.build * block.size),
            MatchScoped,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rock_has_its_models_baked() {
        let mut meshes = Assets::<Mesh>::default();
        for name in MODELS {
            assert!(Model::load(name, false, &mut meshes).is_some(), "{name} is not baked");
        }
    }

    #[test]
    fn open_ground_only_collects_stones_a_man_steps_over() {
        let field = HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 2))));
        let blocks = placed(&field);
        assert!(blocks.len() > 200, "{} blocks", blocks.len());
        for block in blocks {
            let tile = (block.at.xz() + APRON as f32).floor();
            let kind = field.fields().kind[tile.y as usize * TILES + tile.x as usize];
            assert!(kind == GroundKind::Cliff || block.size <= STEPPED_OVER, "{block:?} on {kind:?}");
        }
    }
}
