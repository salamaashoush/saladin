//! Loose and standing rock where the land breaks: buttresses that stand out of
//! a cliff, ledges along its lip, and what has come down at its foot.
//! They wear the ground's own material, so they are the rock they stand on.

use bevy::prelude::*;

use super::material::GroundMaterial;
use saladin_bridge::MatchScoped;
use crate::render::core::crags;
use crate::render::core::noise::{draw, noise};
use crate::render::core::sim_source::{APRON, GroundKind, LATTICE, TILES};
use crate::render::flora::models::Model;
use crate::render::flora::plants::road_tiles;
use crate::terrain::{HeightField, bed_height_at, height_at};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Rock {
    Buttress,
    Ledge,
    Fallen,
    Talus,
}

impl Rock {
    const ALL: [Self; 4] = [Self::Buttress, Self::Ledge, Self::Fallen, Self::Talus];

    fn models(self) -> &'static [&'static str] {
        match self {
            Self::Buttress => &["cliff_buttress_1", "cliff_buttress_2", "cliff_buttress_3"],
            Self::Ledge => &["cliff_ledge_1", "cliff_ledge_2", "cliff_ledge_3"],
            Self::Fallen => &["rock_fallen_1", "rock_fallen_2", "rock_fallen_3", "rock_fallen_4"],
            Self::Talus => &["talus_1", "talus_2", "talus_3"],
        }
    }
}

/// How high the tallest buttress stands at full size.
const PILLAR: f32 = 3.1;
/// The largest a fallen block may be where men walk.
const STEPPED_OVER: f32 = 0.42;

#[derive(Clone, Copy, Debug)]
pub struct Block {
    rock: Rock,
    /// Picks one of the shapes, 0..1.
    shape: f32,
    pub at: Vec3,
    pub size: f32,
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
    // Snow lies too deep on a lip for thin beds to show through.
    let snowed = |p: Vec2| {
        let hold = |v: f32| (((v + APRON as f32) * 2.0).max(0.0) as usize).min(LATTICE - 1);
        fields.snow[hold(p.y) * LATTICE + hold(p.x)] > 0.25
    };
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
            let (rock, chance, size) = if here > 0.55 && steep.length() > 0.5 && k == 0 && roll(2) < 0.6 {
                // It stands at the foot of the face and reaches for its lip.
                let mut walked = 0.0;
                while walked < 4.0 && slope(at).length() > 0.45 {
                    at -= uphill * 0.5;
                    walked += 0.5;
                }
                at += uphill * 0.9;
                let climb = ground(at + uphill * 3.0) - ground(at);
                (Rock::Buttress, 0.34, (climb / PILLAR * (0.45 + roll(3) * 0.35)).clamp(0.35, 1.2))
            } else if foot {
                if k == 2 && here > 0.3 {
                    (Rock::Talus, (fallen - 0.3).max(0.0) * 0.6, 0.55 + roll(3) * 0.5)
                } else {
                    at -= uphill * roll(2) * 2.6;
                    (Rock::Fallen, (fallen - 0.28).max(0.0) * 1.3, 0.16 + roll(3).powi(3) * 0.8)
                }
            } else if steep.length() > 0.4 && k < 2 {
                (Rock::Ledge, if snowed(at) { 0.0 } else { 0.07 }, 0.5 + roll(3) * 0.6)
            } else {
                (Rock::Fallen, 0.03, 0.2 + roll(3) * 0.3)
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
            let size = if open && rock == Rock::Fallen { size.min(STEPPED_OVER) } else { size };
            if open && rock != Rock::Fallen || roads[tile] || height_at(field, at.x, at.y) > ground(at) + 0.05 {
                continue;
            }
            // All but the fallen stand with their backs to the hill.
            let outward = f32::atan2(-uphill.x, -uphill.y);
            let (turn, lean, sink) = match rock {
                Rock::Fallen => (roll(8) * std::f32::consts::TAU, 0.3, 0.12),
                Rock::Talus => (outward, 0.0, 0.08),
                _ => (outward + (roll(8) - 0.5) * 0.7, 0.1, 0.32),
            };
            out.push(Block {
                rock,
                shape: roll(11),
                at: Vec3::new(at.x, ground(at) - size * sink, at.y),
                size,
                turn: Quat::from_rotation_y(turn)
                    * Quat::from_rotation_x((roll(9) - 0.5) * lean)
                    * Quat::from_rotation_z((roll(10) - 0.5) * lean),
            });
        }
    }
    out
}

pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, ground: &Handle<GroundMaterial>, field: &HeightField) {
    let models = Rock::ALL.map(|rock| {
        let found: Vec<Model> = rock.models().iter().filter_map(|name| Model::load(name, false, meshes)).collect();
        if found.len() < rock.models().len() {
            warn!("{rock:?} has only {} of its {} models", found.len(), rock.models().len());
        }
        found
    });
    for block in placed(field) {
        let shapes = &models[block.rock as usize];
        let Some(model) = shapes.get((block.shape * shapes.len() as f32 * 0.999) as usize) else { continue };
        commands.spawn((
            Mesh3d(model.drawn.0[2].clone()),
            model.drawn.clone(),
            MeshMaterial3d(ground.clone()),
            Transform::from_translation(block.at).with_rotation(block.turn).with_scale(Vec3::splat(block.size)),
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
        for (i, rock) in Rock::ALL.into_iter().enumerate() {
            assert_eq!(rock as usize, i);
            for name in rock.models() {
                assert!(Model::load(name, false, &mut meshes).is_some(), "{name} is not baked");
            }
        }
    }

    #[test]
    fn open_ground_only_collects_stones_a_man_steps_over() {
        let field = HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 2))));
        let blocks = placed(&field);
        for rock in Rock::ALL {
            let count = blocks.iter().filter(|block| block.rock == rock).count();
            assert!(count > 30, "{count} of {rock:?}");
        }
        for block in blocks {
            let tile = (block.at.xz() + APRON as f32).floor();
            let kind = field.fields().kind[tile.y as usize * TILES + tile.x as usize];
            assert!(kind == GroundKind::Cliff || block.rock == Rock::Fallen && block.size <= STEPPED_OVER, "{block:?} on {kind:?}");
        }
    }

    #[test]
    fn buttresses_turn_their_backs_to_the_hill() {
        let field = HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 2))));
        let height = |p: Vec2| bed_height_at(&field, p.x, p.y);
        let pillars: Vec<Block> = placed(&field).into_iter().filter(|block| block.rock == Rock::Buttress).collect();
        let sound = pillars
            .iter()
            .filter(|block| {
                let back = (block.turn * Vec3::NEG_Z).xz().normalize();
                height(block.at.xz() + back * 1.5) > height(block.at.xz() - back * 1.5)
            })
            .count();
        assert!(sound * 10 > pillars.len() * 9, "{sound} of {}", pillars.len());
    }
}
