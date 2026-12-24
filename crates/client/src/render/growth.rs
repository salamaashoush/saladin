//! What the map itself puts on the ground: wild plants, loose rock, ruins, and
//! the gulls over its shores. Laid out once per map from its seed.

use bevy::prelude::*;
use saladin_sim::start_point;

use super::actors::props::Wilds;
use super::actors::scene::{FigureDraw, FigureLook, Livery, PropDraw};
use crate::terrain::{self, HeightField};
use crate::vegetation::{Placement, TINTS, landmark_placements, vegetation_placements};

pub const PROP_SHRUB: usize = 0;
pub const PROP_DUNE_GRASS: usize = 1;
pub const PROP_ROCK: usize = 2;
pub const PROP_BOULDER: usize = 3;
pub const PROP_REEDS: usize = 4;
pub const PROP_PALM: usize = 5;
pub const PROP_PINE: usize = 6;
pub const PROP_FLOWERS: usize = 7;
pub const PROP_ACACIA: usize = 8;
pub const PROP_OLIVE: usize = 9;
pub const PROP_TUSSOCK: usize = 10;
pub const PROP_FERN: usize = 11;
pub const PROP_DEADFALL: usize = 12;
pub const PROP_SAPLING: usize = 13;
pub const PROP_PEBBLES: usize = 14;

const NAMES: [&str; 15] = [
    "prop_shrub",
    "prop_dune_grass",
    "prop_rock",
    "prop_boulder",
    "prop_reeds",
    "prop_palm",
    "prop_pine",
    "prop_flowers",
    "prop_acacia",
    "prop_olive",
    "prop_tussock",
    "prop_fern",
    "prop_deadfall",
    "prop_sapling",
    "prop_pebbles",
];
const RUINS: [&str; 3] = ["ruin_arch", "ruin_circle", "ruin_columns"];

/// Lush to parched, over the authored colour.
const DRYNESS: [Vec3; TINTS] =
    [Vec3::new(0.84, 0.95, 0.80), Vec3::ONE, Vec3::new(1.16, 1.03, 0.86), Vec3::new(1.36, 1.10, 0.78)];

/// Growth is numbered above anything the simulation can hand out.
pub const FIRST: u64 = 1 << 63;

fn plant(field: &HeightField, id: u64, p: &Placement) -> PropDraw {
    let foot = terrain::bed_height_at(field, p.x, p.z);
    let normal = terrain::bed_normal_at(field, p.x, p.z);
    // Stone settles into a slope; what grows only half follows it.
    let loose = matches!(p.mesh, PROP_ROCK | PROP_BOULDER | PROP_PEBBLES | PROP_DEADFALL);
    let (follow, lean, sink) = if loose { (0.8, 0.0, 0.04) } else { (0.35, p.lean, 0.01) };
    let turn = Quat::from_rotation_arc(Vec3::Y, Vec3::Y.lerp(normal, follow).normalize())
        * Quat::from_axis_angle(Vec3::new(p.lean_dir.cos(), 0.0, p.lean_dir.sin()), lean)
        * Quat::from_rotation_y(p.rot);
    let lies = matches!(p.mesh, PROP_DEADFALL | PROP_PEBBLES);
    let girth = if lies { p.scale } else { p.scale * p.width };
    PropDraw {
        id,
        look: NAMES[p.mesh],
        at: Vec3::new(p.x, foot - sink, p.z),
        turn,
        scale: Vec3::new(girth, p.scale, girth),
        tint: if loose { Vec3::ONE } else { DRYNESS[p.tint] },
    }
}

fn ruin(field: &HeightField, id: u64, p: &Placement) -> PropDraw {
    let normal = terrain::normal_at(field, p.x, p.z);
    PropDraw {
        id,
        look: RUINS[p.mesh],
        at: Vec3::new(p.x, terrain::height_at(field, p.x, p.z) - 0.05, p.z),
        turn: Quat::from_rotation_arc(Vec3::Y, Vec3::Y.lerp(normal, 0.6).normalize()) * Quat::from_rotation_y(p.rot),
        scale: Vec3::splat(p.scale),
        tint: Vec3::ONE,
    }
}

pub fn cover(wilds: &mut Wilds, world: u64, field: &HeightField) {
    let plants = vegetation_placements(world);
    let ruins = landmark_placements(world, RUINS.len());
    wilds.revision += 1;
    wilds.cleared.clear();
    wilds.props = plants.iter().zip(FIRST..).map(|(p, id)| plant(field, id, p)).collect();
    let next = FIRST + wilds.props.len() as u64;
    wilds.props.extend(ruins.iter().zip(next..).map(|(p, id)| ruin(field, id, p)));
}

struct Gull {
    centre: Vec3,
    reach: f32,
    /// Radians a second, either way round.
    pace: f32,
    phase: f32,
}

#[derive(Resource, Default)]
pub struct Flock(Vec<Gull>);

impl Flock {
    /// Most of them wheel over the first player's own coast.
    pub fn over(shore: &[Vec3], world: u64) -> Self {
        if shore.is_empty() {
            return Self::default();
        }
        let home = start_point(world, 0);
        let home = Vec2::new(home.x.to_num(), home.y.to_num());
        let mut near = shore.to_vec();
        near.sort_by(|a, b| a.xz().distance_squared(home).total_cmp(&b.xz().distance_squared(home)));
        Self(
            (0..9)
                .map(|i| Gull {
                    centre: if i < 5 { near[(i * 13).min(near.len() - 1)] } else { shore[i * 7919 % shore.len()] },
                    reach: 2.5 + (i % 4) as f32 * 1.1,
                    pace: (0.22 + (i % 3) as f32 * 0.08) * if i % 2 == 0 { 1.0 } else { -1.0 },
                    phase: i as f32 * 0.81,
                })
                .collect(),
        )
    }

    pub fn draws(&self, clock: f32) -> impl Iterator<Item = FigureDraw> + '_ {
        self.0.iter().zip(FIRST..).map(move |(gull, id)| {
            let round = clock * gull.pace + gull.phase;
            let lift = 4.8 + (clock * 0.7 + gull.phase).sin() * 0.5;
            let at = gull.centre + Vec3::new(round.cos() * gull.reach, lift, round.sin() * gull.reach);
            let way = Vec2::new(-round.sin(), round.cos()) * gull.pace.signum();
            let mut draw = FigureDraw::new(id, FigureLook::Gull, Livery::default(), at, way.x.atan2(way.y));
            // It leans into the turn.
            draw.up = Vec3::new(-round.cos() * 0.25, 1.0, -round.sin() * 0.25).normalize();
            draw
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_the_map_grows_can_be_drawn_and_picked_apart() {
        let world = saladin_sim::compose_seed(11, 1);
        let field = terrain::build_height_field(world);
        let mut wilds = Wilds::default();
        cover(&mut wilds, world, &field);
        assert!(wilds.props.len() > 2000);
        let ids: std::collections::HashSet<_> = wilds.props.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), wilds.props.len());
        for draw in &wilds.props {
            crate::render::actors::catalogue::CATALOGUE.prop(draw.look);
            assert!(draw.at.is_finite() && draw.turn.is_normalized() && draw.scale.min_element() > 0.0);
        }
    }
}
