//! Retaining walls where farmed slopes step down a hill.

use bevy::prelude::*;

use super::bounds::{contours, paced};
use super::plants::{Placed, Plant};
use crate::render::core::crags::{self, RISER};
use crate::render::core::sim_source::{APRON, LATTICE, TILES};
use crate::terrain::{HeightField, bed_height_at};

/// Height of the soil behind the baked wall, and how far in front of the
/// model's middle its face stands.
const SOIL: f32 = 0.575;
const FACE: f32 = 0.42;
/// A step shallower than this is ploughed over.
const STEP: f32 = 0.24;
const SHORTEST: f32 = 4.5;

/// The way a wall placed at `turn` looks, which is down the slope.
fn outward(turn: f32) -> Vec2 {
    Vec2::new(turn.sin(), turn.cos())
}

pub fn placed(field: &HeightField) -> Vec<Placed> {
    let fields = field.fields();
    let farmed = crags::share(&fields.kind, crags::farmed);
    let beds: Vec<f32> = fields.ground.iter().map(|height| height / RISER - 0.5).collect();
    let (mut low, mut high) = (i32::MAX, i32::MIN);
    for (bed, _) in beds.iter().zip(&farmed).filter(|(_, farmed)| **farmed > 0.5) {
        (low, high) = (low.min(bed.floor() as i32), high.max(bed.ceil() as i32));
    }
    let ground = |p: Vec2| bed_height_at(field, p.x, p.y);
    let mut out = Vec::new();
    for bed in low..high {
        let share: Vec<f32> =
            beds.iter().zip(&farmed).map(|(b, farmed)| if *farmed > 0.5 { (b - bed as f32).clamp(-1.0, 1.0) * 0.5 + 0.5 } else { 0.0 }).collect();
        for line in contours(&share) {
            for (at, along) in paced(&line, SHORTEST) {
                let across = along.perp();
                let rise = ground(at + across * 0.55) - ground(at - across * 0.55);
                let down = if rise > 0.0 { -across } else { across };
                let tile = |p: Vec2| {
                    let hold = |v: f32| ((v + APRON as f32).max(0.0) as usize).min(TILES - 1);
                    hold(p.y) * TILES + hold(p.x)
                };
                // A river cuts its own steps, and no one builds on those.
                let shore = fields.shore[((at.y + APRON as f32) * 2.0) as usize * LATTICE + ((at.x + APRON as f32) * 2.0) as usize];
                if shore < 2.0 || rise.abs() < STEP || !crags::farmed(fields.kind[tile(at)]) || !crags::farmed(fields.kind[tile(at + down)]) {
                    continue;
                }
                let wall = Placed { plant: Plant::Terrace, at: at - down * (FACE - 0.12), scale: 1.0, turn: down.x.atan2(down.y) };
                if base(field, &wall) + SOIL - ground(at + down * 0.4) > STEP * 0.6 {
                    out.push(wall);
                }
            }
        }
    }
    out
}

/// Where the model's foot goes, for its soil to lie just under the field.
pub fn base(field: &HeightField, wall: &Placed) -> f32 {
    let along = outward(wall.turn).perp();
    let tread = [(0.05, 0.0), (0.45, -0.7), (0.45, 0.7), (0.85, 0.0)].map(|(back, side)| {
        let p = wall.at - outward(wall.turn) * back + along * side;
        bed_height_at(field, p.x, p.y)
    });
    tread.into_iter().fold(f32::MAX, f32::min) - SOIL - 0.04
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::core::sim_source::{GroundKind, lattice_at, read_world};

    #[test]
    fn walls_hold_up_a_farmed_slope_and_look_down_it() {
        let mut fields = read_world(&crate::render::core::sim_source::laid(11, 1));
        fields.kind.fill(GroundKind::Fallow);
        fields.split.fill(false);
        fields.shore.fill(9.0);
        // Broad treads and short risers climbing toward +x.
        for (i, height) in fields.ground.iter_mut().enumerate() {
            let x = lattice_at(i % LATTICE) / 4.0;
            *height = 5.0 + (x.floor() + crate::render::core::noise::ramp(0.75, 1.0, x - x.floor())) * RISER;
        }
        let field = HeightField::new(std::sync::Arc::new(fields));
        let walls = placed(&field);
        assert!(walls.len() > 5_000, "{} walls", walls.len());
        for wall in &walls {
            assert!(outward(wall.turn).x < -0.99, "a wall looks {}", outward(wall.turn));
            let top = base(&field, wall) + SOIL;
            assert!(top < bed_height_at(&field, wall.at.x + 0.35, wall.at.y));
            assert!(top > bed_height_at(&field, wall.at.x - 1.2, wall.at.y) + 0.1);
        }
    }
}
