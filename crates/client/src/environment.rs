//! Ambient life along the coast.

use bevy::prelude::*;

use crate::MatchScoped;
use crate::render::core::sim_source::{APRON, LATTICE, PLAY, lattice_at};
use crate::terrain::HeightField;

/// Where water meets land, for gulls and the sound of waves.
#[derive(Resource, Default)]
pub struct ShoreList(pub Vec<Vec3>);

#[derive(Component)]
pub struct Gull {
    pub center: Vec3,
    pub r: f32,
    pub w: f32,
    pub phase: f32,
}

#[derive(Component)]
pub struct GullWing {
    pub left: bool,
    pub phase: f32,
}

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

/// Most of the flock keeps to the player's own coast.
pub fn spawn_gulls(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    shore: &[Vec3],
    seed: u64,
) {
    if shore.is_empty() {
        return;
    }
    let Some(parts) = crate::render::models::baked::gull_meshes() else { return };
    let [body, left, right] = parts.map(|mesh| meshes.add(mesh));
    let white = materials.add(StandardMaterial {
        base_color: Color::srgb(0.96, 0.96, 0.94),
        perceptual_roughness: 0.8,
        ..default()
    });
    let home = saladin_sim::start_point(seed, 0);
    let home = Vec2::new(home.x.to_num(), home.y.to_num());
    let mut near = shore.to_vec();
    near.sort_by(|a, b| a.xz().distance_squared(home).total_cmp(&b.xz().distance_squared(home)));
    for i in 0..9usize {
        let at = if i < 5 { near[(i * 13).min(near.len() - 1)] } else { shore[(i * 7919) % shore.len()] };
        let phase = i as f32 * 0.81;
        let gull = Gull {
            center: at + Vec3::Y * 3.2,
            r: 2.5 + (i % 4) as f32 * 1.1,
            w: (0.22 + (i % 3) as f32 * 0.08) * if i % 2 == 0 { 1.0 } else { -1.0 },
            phase,
        };
        commands.spawn((gull, Transform::from_translation(at), Visibility::Inherited, MatchScoped)).with_children(|p| {
            p.spawn((Mesh3d(body.clone()), MeshMaterial3d(white.clone())));
            for (side, wing) in [(true, &left), (false, &right)] {
                p.spawn((GullWing { left: side, phase }, Mesh3d(wing.clone()), MeshMaterial3d(white.clone())));
            }
        });
    }
}

/// Gulls wheel over the coast: circular soar, gentle height swell, wings
/// flapping in bursts.
pub fn animate_gulls(
    time: Res<Time>,
    mut roots: Query<(&Gull, &mut Transform)>,
    mut wings: Query<(&GullWing, &mut Transform), Without<Gull>>,
) {
    let t = time.elapsed_secs();
    for (g, mut tf) in &mut roots {
        let a = t * g.w + g.phase;
        let pos = g.center + Vec3::new(a.cos() * g.r, 1.6 + (t * 0.7 + g.phase).sin() * 0.5, a.sin() * g.r);
        tf.translation = pos;
        // face the tangent of the circle
        let tangent = Vec3::new(-a.sin(), 0.0, a.cos()) * g.w.signum();
        tf.rotation = Quat::from_rotation_y(tangent.x.atan2(tangent.z))
            * Quat::from_rotation_z(-g.w.signum() * 0.16);
    }
    for (w, mut tf) in &mut wings {
        // flap bursts: quick beats, then a glide
        let burst = ((t * 0.65 + w.phase).sin() * 2.0).clamp(0.0, 1.0);
        let beat = ((t * (6.2 + w.phase * 0.12) + w.phase).sin() * 0.48 * burst + 0.10)
            * if w.left { 1.0 } else { -1.0 };
        tf.rotation = Quat::from_rotation_z(beat);
    }
}
