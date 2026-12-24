//! Rare monuments hidden in the wild: at most one to a cell of the map, on
//! open level ground, always the same for the same world.

use bevy::prelude::*;

use super::plants::road_tiles;
use crate::render::core::noise::draw;
use saladin_bridge::MatchScoped;
use crate::render::core::sim_source::{APRON, GroundKind, PLAY, TILES};
use crate::terrain::{HeightField, bed_height_at, bed_normal_at, height_at};

const MODELS: [&str; 3] = ["ruin_columns", "ruin_arch", "ruin_circle"];
const CELL: usize = 48;
const CHANCE: f32 = 0.45;
/// Homes are not founded beside a ruin.
const FROM_HOME: f32 = 16.0;

struct Ruin {
    which: usize,
    at: Vec2,
    turn: f32,
    scale: f32,
}

fn wild(kind: GroundKind) -> bool {
    use GroundKind::*;
    matches!(kind, Meadow | Pasture | Steppe | DryGrass | Maquis | Garigue | Gravel | Hammada | Clay | Chalk | Sand | BasaltTurf | Alpine)
}

fn placed(field: &HeightField, variants: usize) -> Vec<Ruin> {
    let fields = field.fields();
    let roads = road_tiles(fields);
    let salt = fields.identity as u32;
    let stands_open = |x: i32, z: i32| {
        (-1..=1).all(|dz| {
            (-1..=1).all(|dx| {
                let i = (z + dz + APRON as i32) as usize * TILES + (x + dx + APRON as i32) as usize;
                let (px, pz) = ((x + dx) as f32 + 0.5, (z + dz) as f32 + 0.5);
                !roads[i]
                    && wild(fields.kind[i])
                    && bed_normal_at(field, px, pz).y > 0.93
                    && height_at(field, px, pz) <= bed_height_at(field, px, pz)
            })
        })
    };
    let cells = (PLAY / CELL) as i32;
    (0..cells * cells)
        .map(|i| (i % cells, i / cells))
        .filter(|(cx, cz)| variants > 0 && draw(*cx, *cz, salt ^ 0x4a15) < CHANCE)
        .filter_map(|(cx, cz)| {
            let within = (CELL - 8) as f32;
            (0..12).find_map(|probe| {
                let x = cx * CELL as i32 + 4 + (draw(cx, cz, salt ^ (0xa11c + probe)) * within) as i32;
                let z = cz * CELL as i32 + 4 + (draw(cx, cz, salt ^ (0x5eec + probe)) * within) as i32;
                let at = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
                (stands_open(x, z) && fields.seats.iter().all(|seat| seat.distance(at) > FROM_HOME)).then(|| Ruin {
                    which: ((draw(x, z, salt ^ 0x1dc) * variants as f32) as usize).min(variants - 1),
                    at,
                    turn: draw(x, z, salt ^ 0x707) * std::f32::consts::TAU,
                    scale: 0.95 + draw(x, z, salt ^ 0x33) * 0.25,
                })
            })
        })
        .collect()
}

pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, stone: Handle<StandardMaterial>, field: &HeightField) {
    let models: Vec<Handle<Mesh>> =
        MODELS.into_iter().filter_map(super::models::baked).map(|mesh| meshes.add(mesh)).collect();
    for ruin in placed(field, models.len()) {
        let normal = bed_normal_at(field, ruin.at.x, ruin.at.y);
        commands.spawn((
            Mesh3d(models[ruin.which].clone()),
            MeshMaterial3d(stone.clone()),
            Transform::from_xyz(ruin.at.x, bed_height_at(field, ruin.at.x, ruin.at.y) - 0.05, ruin.at.y)
                .with_rotation(
                    Quat::from_rotation_arc(Vec3::Y, Vec3::Y.lerp(normal, 0.6).normalize())
                        * Quat::from_rotation_y(ruin.turn),
                )
                .with_scale(Vec3::splat(ruin.scale)),
            MatchScoped,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruins_stand_dry_and_away_from_every_home() {
        let fields = crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 1));
        let seats = fields.seats.clone();
        let field = HeightField::new(std::sync::Arc::new(fields));
        let ruins = placed(&field, 6);
        assert!(!ruins.is_empty());
        for ruin in ruins {
            assert!(ruin.which < 6);
            assert!(height_at(&field, ruin.at.x, ruin.at.y) <= bed_height_at(&field, ruin.at.x, ruin.at.y));
            assert!(seats.iter().all(|seat| seat.distance(ruin.at) > FROM_HOME));
        }
    }
}
