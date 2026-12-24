//! Ambient life along the coast.

use bevy::prelude::*;
use saladin_sim::start_point;

use crate::render::actors::scene::{FigureDraw, FigureLook, Livery};
use crate::render::core::sim_source::{APRON, LATTICE, PLAY, lattice_at};
use crate::terrain::HeightField;

/// Where water meets land, for gulls and the sound of waves.
#[derive(Resource, Default)]
pub struct ShoreList(pub Vec<Vec3>);

/// Birds are numbered above anything the simulation can hand out.
pub const FIRST: u64 = 1 << 63;

/// A point every couple of tiles along the edge of the water inside the
/// playable square.
pub fn shoreline(field: &HeightField) -> Vec<Vec3> {
    let fields = field.fields();
    let mut points = Vec::new();
    for z in (APRON * 2..(APRON + PLAY) * 2).step_by(2) {
        for x in (APRON * 2..(APRON + PLAY) * 2).step_by(2) {
            let i = z * LATTICE + x;
            let ashore = [i - 1, i + 1, i - LATTICE, i + LATTICE].iter().any(|j| fields.shore[*j] >= 0.0);
            if fields.shore[i] < 0.0 && ashore {
                points.push(Vec3::new(lattice_at(x), fields.water[i], lattice_at(z)));
            }
        }
    }
    points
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
