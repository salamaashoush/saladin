//! Arrows, bolts, stones and fire pots, from the hand or the arm to where
//! they come down.

use bevy::asset::uuid_handle;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::particles::{Kind, Particle, Particles};
use crate::render::actors::ActorSystems;
use crate::render::actors::material::{ActorMaterial, SHOT_MATERIAL};
use crate::render::actors::scene::{ActorScene, BurstDraw, BurstLook, ShotDraw, ShotLook};
use crate::render::actors::shape::{Shape, class, solid};
use crate::render::actors::view::Lens;

const MAX_SHOTS: usize = 1500;
/// How long an arrow stands where it struck.
const STICK: f32 = 7.0;

const ARROW: Handle<Mesh> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a10");
const BOLT: Handle<Mesh> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a11");
const STONE: Handle<Mesh> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a12");
const POT: Handle<Mesh> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a13");

#[derive(Component)]
pub struct Shot {
    pub draw: ShotDraw,
    pub age: f32,
    seed: f32,
}

pub struct ShotsPlugin;

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
        for (handle, shape) in [(ARROW, shaft(0.52)), (BOLT, shaft(0.34)), (STONE, stone()), (POT, pot())] {
            meshes.insert(&handle, shape.to_mesh()).expect("a uuid handle always has a slot");
        }
        app.add_systems(Update, (loose, fly).chain().after(ActorSystems::Draw));
    }
}

/// Points along +z. A little stout, or it would vanish at game zoom.
fn shaft(length: f32) -> Shape {
    let (tail, head) = (-length * 0.5, length * 0.5);
    let mut out = solid::rod(Vec3::Z * tail, Vec3::Z * head, 0.008, 5, Vec3::new(0.42, 0.29, 0.15), class::TIMBER);
    let point = solid::turned(&[(0.018, 0.0), (0.0, 0.07)], 4, Vec3::splat(0.35), class::METAL);
    out.append(&point.transformed(
        Transform::from_translation(Vec3::Z * head).with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
    ));
    let feather = Vec3::new(0.78, 0.74, 0.66);
    for size in [Vec3::new(0.022, 0.0025, 0.034), Vec3::new(0.0025, 0.022, 0.034)] {
        let at = Vec3::Z * (tail + 0.045);
        out.append(&solid::block(at - size, at + size, feather, class::CLOTH));
    }
    out
}

fn stone() -> Shape {
    let profile = [(0.0, -0.13), (0.09, -0.10), (0.14, -0.01), (0.10, 0.10), (0.0, 0.13)];
    solid::turned(&profile, 7, Vec3::new(0.36, 0.34, 0.31), 0.0)
}

fn pot() -> Shape {
    let clay = Vec3::new(0.40, 0.19, 0.09);
    solid::turned(&[(0.0, -0.06), (0.05, -0.045), (0.062, 0.0), (0.03, 0.05), (0.035, 0.07), (0.0, 0.07)], 8, clay, 0.0)
}

/// Height of the arc over the straight line, as a share of the distance.
fn arc(look: ShotLook) -> f32 {
    match look {
        ShotLook::Arrow => 0.16,
        ShotLook::Bolt => 0.05,
        ShotLook::Stone => 0.34,
        ShotLook::FirePot => 0.26,
    }
}

fn along(draw: &ShotDraw, t: f32) -> (Vec3, Vec3) {
    let line = draw.to - draw.from;
    let rise = line.length() * arc(draw.look) * 4.0;
    let at = draw.from + line * t + Vec3::Y * rise * t * (1.0 - t);
    (at, line + Vec3::Y * rise * (1.0 - 2.0 * t))
}

fn loose(mut commands: Commands, mut scene: ResMut<ActorScene>, shots: Query<(), With<Shot>>, mut dice: ResMut<Particles>) {
    if scene.shots.is_empty() {
        return;
    }
    let room = MAX_SHOTS.saturating_sub(shots.iter().len());
    for draw in scene.shots.drain(..).take(room) {
        let mesh = match draw.look {
            ShotLook::Arrow => ARROW,
            ShotLook::Bolt => BOLT,
            ShotLook::Stone => STONE,
            ShotLook::FirePot => POT,
        };
        commands.spawn((
            Shot { draw, age: 0.0, seed: dice.roll() },
            Mesh3d(mesh),
            MeshMaterial3d::<ActorMaterial>(SHOT_MATERIAL),
            MeshTag::new(0),
            Transform::from_translation(draw.from),
        ));
    }
}

fn land(bursts: &mut Vec<BurstDraw>, draw: &ShotDraw) {
    let toward = draw.from - draw.to;
    let mut hit = |look, force| bursts.push(BurstDraw { look, at: draw.to, toward, force });
    match draw.look {
        ShotLook::Arrow | ShotLook::Bolt => hit(BurstLook::Dust, 0.15),
        ShotLook::Stone => {
            hit(BurstLook::Debris, 5.0);
            hit(BurstLook::Dust, 4.0);
        }
        ShotLook::FirePot => hit(BurstLook::Fire, 2.0),
    }
}

fn fly(
    mut commands: Commands,
    time: Res<Time>,
    lens: Lens,
    mut scene: ResMut<ActorScene>,
    mut particles: ResMut<Particles>,
    mut shots: Query<(Entity, &mut Shot, &mut Transform)>,
) {
    let eye = lens.eye();
    for (entity, mut shot, mut transform) in &mut shots {
        let before = shot.age / shot.draw.seconds;
        shot.age += time.delta_secs();
        let t = shot.age / shot.draw.seconds.max(0.05);
        let draw = shot.draw;
        let shaft = matches!(draw.look, ShotLook::Arrow | ShotLook::Bolt);
        if t >= 1.0 {
            if before < 1.0 {
                land(&mut scene.bursts, &draw);
            }
            if !shaft || shot.age > draw.seconds + STICK {
                commands.entity(entity).despawn();
            } else if before < 1.0 {
                let (at, way) = along(&draw, 1.0);
                let droop = way.normalize_or(Vec3::Z) + Vec3::NEG_Y * (0.25 + 0.3 * shot.seed);
                *transform = Transform::from_translation(at - droop.normalize() * 0.14).looking_to(-droop, Vec3::Y);
            }
            continue;
        }
        let (at, way) = along(&draw, t);
        transform.translation = at;
        transform.rotation = if shaft {
            Transform::default().looking_to(-way.normalize_or(Vec3::Z), Vec3::Y).rotation
        } else {
            Quat::from_euler(EulerRot::XYZ, shot.age * (7.0 + shot.seed * 5.0), shot.seed * 6.0, shot.age * 4.0)
        };
        let near = eye.is_some_and(|eye| eye.pixels(at, 1.0) > 9.0);
        if !near {
            continue;
        }
        let trail = Particle {
            kind: Kind::Drop,
            at: at - way.normalize_or(Vec3::Z) * 0.2,
            velocity: way / draw.seconds,
            seconds: 0.16,
            size: Vec2::new(0.011, 0.002),
            drag: 9.0,
            lift: 0.0,
            colour: Vec3::splat(0.8),
            floor: f32::MIN,
        };
        match draw.look {
            ShotLook::Arrow | ShotLook::Bolt => particles.add(trail),
            ShotLook::Stone => particles.add(Particle { size: Vec2::new(0.05, 0.01), ..trail }),
            ShotLook::FirePot => {
                particles.add(Particle {
                    kind: Kind::Flame,
                    velocity: Vec3::ZERO,
                    seconds: 0.3,
                    size: Vec2::new(0.10, 0.05),
                    ..trail
                });
                particles.add(Particle {
                    kind: Kind::Puff,
                    velocity: Vec3::ZERO,
                    seconds: 1.1,
                    size: Vec2::new(0.05, 0.2),
                    colour: Vec3::splat(0.07),
                    ..trail
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_leaves_the_hand_and_lands_where_it_was_aimed() {
        let draw = ShotDraw { look: ShotLook::Arrow, from: Vec3::Y, to: Vec3::new(6.0, 0.0, 2.0), seconds: 1.0 };
        assert!(along(&draw, 0.0).0.distance(draw.from) < 1e-5);
        assert!(along(&draw, 1.0).0.distance(draw.to) < 1e-5);
        assert!(along(&draw, 0.0).1.y > 0.0 && along(&draw, 1.0).1.y < 0.0);
        assert!(along(&draw, 0.5).0.y > 1.0);
    }
}
