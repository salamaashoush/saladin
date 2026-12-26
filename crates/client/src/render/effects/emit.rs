//! What gives off smoke, dust and sparks, and how much.

use std::collections::HashMap;

use bevy::prelude::*;

use super::particles::{Kind, Particle, Particles};
use crate::render::actors::ActorSystems;
use crate::render::actors::catalogue::{CATALOGUE, long};
use crate::render::actors::clips::Clip;
use crate::render::actors::figures::Figure;
use crate::render::actors::props::Prop;
use crate::render::actors::rig::Skeleton;
use crate::render::actors::scene::{ActorId, ActorScene, BurstDraw, BurstLook, Stage, StructureLook};
use crate::render::actors::structures::{Falling, Structure};
use crate::render::actors::view::{Eye, Lens};
use crate::render::core::frame::Frame;
use crate::terrain::{HeightField, bed_height_at};

/// Pixels per tile below which small work effects are not worth a particle.
const SMALL_WORK: f32 = 22.0;
const DUST_TRAIL: f32 = 9.0;

/// Everything alight now: where, and how strongly.
#[derive(Resource, Default)]
pub struct Hearths(pub Vec<(Vec3, f32)>);

/// Fractions of a particle owed, and the last cycle each worker struck in.
#[derive(Resource, Default)]
struct Owed {
    strikes: HashMap<ActorId, f32>,
    steps: HashMap<ActorId, f32>,
}

pub struct EmitPlugin;

impl Plugin for EmitPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hearths>()
            .init_resource::<Owed>()
            .add_systems(Update, (burst, crumble, keep_burning, work, travel).after(ActorSystems::Draw));
    }
}

pub fn in_view(eye: &Eye, at: Vec3, reach: f32) -> bool {
    let from = at - eye.at;
    let depth = from.dot(eye.toward);
    depth > -reach && (from - eye.toward * depth).length() < depth * 0.95 + reach
}

const SOOT: Vec3 = Vec3::new(0.030, 0.027, 0.025);
const HEARTH: Vec3 = Vec3::new(0.52, 0.50, 0.48);
/// Lime and earth off a wall coming down, warm beside the smoke of a hearth.
const FALLEN_DUST: Vec3 = Vec3::new(0.50, 0.38, 0.25);
const STONE_DUST: Vec3 = Vec3::new(0.46, 0.41, 0.34);
const TIMBER: Vec3 = Vec3::new(0.48, 0.31, 0.15);
const MASONRY: Vec3 = Vec3::new(0.40, 0.36, 0.29);

fn puff(at: Vec3, colour: Vec3) -> Particle {
    Particle {
        kind: Kind::Puff,
        at,
        velocity: Vec3::ZERO,
        seconds: 1.4,
        size: Vec2::new(0.06, 0.3),
        drag: 1.8,
        lift: 0.3,
        colour,
        floor: f32::MIN,
    }
}

fn burst(mut scene: ResMut<ActorScene>, lens: Lens, mut particles: ResMut<Particles>) {
    if scene.bursts.is_empty() {
        return;
    }
    let eye = lens.eye();
    for burst in std::mem::take(&mut scene.bursts) {
        if eye.is_none_or(|eye| !in_view(&eye, burst.at, burst.force + 2.0)) {
            continue;
        }
        throw(&mut particles, burst);
    }
}

fn throw(particles: &mut Particles, burst: BurstDraw) {
    let BurstDraw { look, at, toward, force } = burst;
    let toward = toward.normalize_or(Vec3::Y);
    let scale = force.max(0.1).sqrt();
    let count = |base: f32| ((base * force.max(0.1).powf(0.8)).ceil() as usize).clamp(1, 60);
    let floor = at.y - 0.05;
    let kick = |particles: &mut Particles, spread: f32, speed: f32| {
        (toward * 0.6 + Vec3::Y * 0.5 + particles.scatter() * spread) * speed * scale * (0.5 + particles.roll())
    };
    match look {
        BurstLook::Dust => {
            for _ in 0..count(3.0) {
                let velocity = (toward * 0.35 + particles.scatter() * Vec3::new(1.0, 0.35, 1.0)) * 0.7 * scale;
                let from = at + particles.scatter() * 0.12 * scale;
                let one = Particle {
                    kind: Kind::Dust,
                    velocity,
                    seconds: 1.0 + particles.roll() * 1.0 + 0.25 * force,
                    size: Vec2::new(0.07, 0.26) * scale,
                    lift: 0.18,
                    drag: 2.6,
                    floor,
                    ..puff(from, Vec3::ONE)
                };
                particles.add(one);
            }
        }
        BurstLook::Sparks => {
            for _ in 0..count(7.0) {
                let velocity = kick(particles, 1.0, 1.9);
                let one = Particle {
                    kind: Kind::Spark,
                    velocity,
                    seconds: 0.18 + particles.roll() * 0.22,
                    size: Vec2::new(0.011, 0.004),
                    drag: 1.5,
                    lift: -5.0,
                    floor,
                    ..puff(at, Vec3::ONE)
                };
                particles.add(one);
            }
        }
        BurstLook::Splash => {
            for _ in 0..count(16.0) {
                let velocity = (Vec3::Y * 1.2 + particles.scatter() * 0.7) * 1.5 * scale;
                let one = Particle {
                    kind: Kind::Drop,
                    velocity,
                    seconds: 0.4 + particles.roll() * 0.3,
                    size: Vec2::new(0.006 + 0.008 * particles.roll(), 0.004) * scale,
                    drag: 0.7,
                    lift: -6.5,
                    ..puff(at, Vec3::new(0.62, 0.72, 0.76))
                };
                particles.add(one);
            }
            particles.add(foam(at, 0.05, 0.5 * scale, 1.4));
        }
        BurstLook::Chips | BurstLook::Debris => {
            let stone = look == BurstLook::Debris;
            for _ in 0..count(if stone { 6.0 } else { 5.0 }) {
                let velocity = kick(particles, 1.0, if stone { 1.5 } else { 1.7 });
                let tone = 0.75 + 0.5 * particles.roll();
                let size = if stone { 0.022 + 0.05 * particles.roll() * scale } else { 0.012 + 0.014 * particles.roll() };
                let from = at + particles.scatter() * 0.10 * scale;
                let one = Particle {
                    kind: Kind::Chunk,
                    velocity,
                    seconds: if stone { 1.2 + particles.roll() } else { 0.6 + 0.4 * particles.roll() },
                    size: Vec2::splat(size),
                    drag: 0.4,
                    lift: -6.0,
                    floor: if stone { at.y - 0.9 * force.min(1.5) } else { floor },
                    ..puff(from, if stone { MASONRY } else { TIMBER } * tone)
                };
                particles.add(one);
            }
            if stone {
                for _ in 0..count(2.0) {
                    let velocity = kick(particles, 0.9, 0.5);
                    let one = Particle {
                        velocity,
                        seconds: 1.4 + particles.roll() * 1.6,
                        size: Vec2::new(0.10, 0.42) * scale,
                        lift: 0.1,
                        ..puff(at, STONE_DUST)
                    };
                    particles.add(one);
                }
            }
        }
        BurstLook::Fire => {
            for _ in 0..count(11.0) {
                let velocity = particles.scatter() * Vec3::new(1.0, 0.3, 1.0) * scale;
                let from = at + particles.scatter() * Vec3::new(0.3, 0.08, 0.3) * scale;
                let one = Particle {
                    kind: Kind::Flame,
                    velocity,
                    seconds: 0.5 + particles.roll() * 0.7,
                    size: Vec2::new(0.10 + 0.16 * particles.roll(), 0.08) * scale,
                    drag: 3.0,
                    lift: 0.8,
                    ..puff(from, Vec3::ONE)
                };
                particles.add(one);
                let ember = kick(particles, 1.0, 1.4);
                let one = Particle {
                    kind: Kind::Spark,
                    velocity: ember,
                    seconds: 0.5 + particles.roll() * 0.5,
                    size: Vec2::new(0.012, 0.004),
                    drag: 1.6,
                    lift: -1.5,
                    ..puff(at, Vec3::ONE)
                };
                particles.add(one);
            }
            for _ in 0..count(4.0) {
                let velocity = (particles.scatter() * 0.6 + Vec3::Y * 0.9) * scale;
                let from = at + (particles.scatter() * 0.25 + Vec3::Y * 0.35) * scale;
                let (seconds, grown) = (1.8 + particles.roll() * 1.4, 0.35 + 0.35 * particles.roll());
                let one = Particle { velocity, seconds, size: Vec2::new(0.08, grown) * scale, ..puff(from, SOOT * (0.8 + particles.roll())) };
                particles.add(one);
            }
        }
        BurstLook::Smoke => {
            for _ in 0..count(6.0) {
                let velocity = (particles.scatter() * Vec3::new(0.8, 0.4, 0.8) + Vec3::Y * 0.35) * scale;
                let from = at + particles.scatter() * 0.2 * scale;
                let (seconds, grown) = (1.6 + particles.roll() * 1.4, 0.24 + 0.30 * particles.roll());
                let shade = 0.8 + 0.35 * particles.roll();
                let one = Particle { velocity, seconds, size: Vec2::new(0.07, grown) * scale, ..puff(from, HEARTH * shade) };
                particles.add(one);
            }
        }
        BurstLook::Blood => {
            for _ in 0..count(6.0) {
                let velocity = kick(particles, 0.8, 0.9);
                let one = Particle {
                    kind: Kind::Drop,
                    velocity,
                    seconds: 0.35 + particles.roll() * 0.25,
                    size: Vec2::new(0.016, 0.007),
                    drag: 1.0,
                    lift: -6.0,
                    ..puff(at, Vec3::new(0.20, 0.012, 0.010))
                };
                particles.add(one);
            }
        }
    }
}

fn foam(at: Vec3, from: f32, to: f32, seconds: f32) -> Particle {
    Particle {
        kind: Kind::Foam,
        seconds,
        size: Vec2::new(from, to),
        lift: 0.0,
        ..puff(at + Vec3::Y * 0.02, Vec3::splat(0.80))
    }
}

/// How many arrive this frame at `rate` a second: a fraction is a chance.
fn arrivals(particles: &mut Particles, rate: f32, dt: f32) -> usize {
    let due = rate * dt;
    due as usize + usize::from(particles.roll() < due.fract())
}

const CAMPFIRE: &str = "campfire";

/// Flames no higher than a hand.
fn small_fire(particles: &mut Particles, at: Vec3, near: f32, dt: f32) {
    for _ in 0..arrivals(particles, 9.0 * near, dt) {
        let from = at + particles.scatter() * Vec3::new(0.05, 0.01, 0.05);
        let one = Particle {
            kind: Kind::Flame,
            seconds: 0.35 + particles.roll() * 0.3,
            size: Vec2::new(0.075, 0.05),
            lift: 0.5,
            ..puff(from, Vec3::ONE)
        };
        particles.add(one);
    }
}

/// Stones and dust off whatever is coming down, for as long as it does.
fn crumble(frame: Res<Frame>, lens: Lens, mut particles: ResMut<Particles>, falling: Query<(&Structure, &Falling)>) {
    let (clock, dt) = (frame.time.x, frame.time.z.min(0.1));
    let Some(eye) = lens.eye() else { return };
    let particles = &mut *particles;
    for (structure, fall) in &falling {
        let draw = &structure.draw;
        let spec = CATALOGUE.structure(draw.look);
        if !in_view(&eye, draw.at, spec.size + 3.0) {
            continue;
        }
        let turn = Quat::from_rotation_y(draw.facing);
        let half = Vec3::new(spec.size, 0.0, spec.depth.unwrap_or(spec.size)) * 0.5;
        let tiles = (half.x * half.z * 4.0).clamp(1.0, 9.0);
        let (down, top) = (fall.down(clock), fall.standing(clock));
        let stone = !matches!(draw.look, StructureLook::Palisade | StructureLook::Stakes);
        let (solid, dust) = if stone { (MASONRY, FALLEN_DUST) } else { (TIMBER, FALLEN_DUST * 0.8) };
        for _ in 0..arrivals(particles, 150.0 * tiles.sqrt() * (0.25 + down.sqrt()), dt) {
            let within = particles.scatter();
            let from = draw.at + turn * (within * half) + Vec3::Y * top * (0.45 + 0.6 * particles.roll());
            let size = long("stone") * (0.12 + 0.38 * particles.roll().powi(2));
            let velocity = turn * within * Vec3::new(1.5, 0.0, 1.5) + Vec3::Y * (0.4 + particles.roll());
            let tone = 0.75 + 0.5 * particles.roll();
            let one = Particle {
                kind: Kind::Chunk,
                velocity,
                seconds: 1.8 + 1.4 * particles.roll(),
                size: Vec2::splat(size),
                drag: 0.3,
                lift: -long("gravity"),
                floor: draw.at.y + size * 0.4,
                ..puff(from, solid * tone)
            };
            particles.add(one);
        }
        for _ in 0..arrivals(particles, 110.0 * tiles.sqrt() * (0.3 + down), dt) {
            let within = particles.scatter() * Vec3::new(1.0, 0.0, 1.0);
            let away = within.normalize_or(Vec3::X);
            let high = particles.roll() * top;
            let velocity = turn * away * (0.5 + 1.6 * down) * (0.6 + particles.roll()) + Vec3::Y * 0.35;
            let tone = 0.85 + 0.3 * particles.roll();
            let one = Particle {
                velocity,
                seconds: 2.2 + 2.2 * particles.roll(),
                size: Vec2::new(0.16, 0.55 + 0.45 * particles.roll()),
                drag: 1.5,
                lift: 0.12,
                ..puff(draw.at + turn * (within * half) + Vec3::Y * high, dust * tone)
            };
            particles.add(one);
        }
    }
}

/// One seat of a great fire: flames, soot and sparks.
fn blaze(particles: &mut Particles, at: Vec3, heat: f32, strength: f32, near: f32, dt: f32) {
    for _ in 0..arrivals(particles, 22.0 * heat * near, dt) {
        let from = at + particles.scatter() * Vec3::new(0.34, 0.06, 0.34);
        let size = 0.15 + 0.30 * particles.roll().powi(2) * strength;
        let one = Particle {
            kind: Kind::Flame,
            velocity: Vec3::Y * 0.5,
            seconds: 0.45 + particles.roll() * 0.55,
            size: Vec2::new(size, size * 0.55),
            lift: 1.1,
            ..puff(from, Vec3::ONE)
        };
        particles.add(one);
    }
    for _ in 0..arrivals(particles, 2.6 * heat * near, dt) {
        let velocity = particles.scatter() * 0.18 + Vec3::Y * 0.9;
        let shade = 0.7 + 1.2 * particles.roll();
        let one = Particle {
            velocity,
            seconds: 4.5 + particles.roll() * 2.5,
            size: Vec2::new(0.20, 0.85 + 0.5 * particles.roll()),
            drag: 0.7,
            lift: 0.55,
            ..puff(at + Vec3::Y * 0.3, SOOT * shade)
        };
        particles.add(one);
    }
    for _ in 0..arrivals(particles, 2.0 * heat * near, dt) {
        let velocity = particles.scatter() * 0.5 + Vec3::Y * 1.3;
        let one = Particle {
            kind: Kind::Spark,
            velocity,
            seconds: 0.9 + particles.roll() * 0.9,
            size: Vec2::new(0.010, 0.004),
            drag: 0.8,
            lift: 0.5,
            ..puff(at, Vec3::ONE)
        };
        particles.add(one);
    }
}

pub fn keep_burning(
    frame: Res<Frame>,
    lens: Lens,
    mut particles: ResMut<Particles>,
    mut hearths: ResMut<Hearths>,
    (scene, field): (Res<ActorScene>, Option<Res<HeightField>>),
    structures: Query<(&Structure, &Transform)>,
    props: Query<&Prop>,
) {
    hearths.0.clear();
    let dt = frame.time.z.min(0.1);
    let Some(eye) = lens.eye() else { return };
    let particles = &mut *particles;
    for prop in props.iter().filter(|p| p.draw.look == CAMPFIRE && in_view(&eye, p.draw.at, 6.0)) {
        let at = prop.draw.at;
        let near = (eye.pixels(at, 1.0) / 60.0).clamp(0.25, 1.0);
        hearths.0.push((at + Vec3::Y * 0.3, 0.6));
        small_fire(particles, at + Vec3::Y * 0.12, near * 1.6, dt);
        for _ in 0..arrivals(particles, 2.2 * near, dt) {
            let one = Particle {
                velocity: particles.scatter() * 0.06 + Vec3::Y * 0.5,
                seconds: 3.0 + particles.roll() * 1.6,
                size: Vec2::new(0.05, 0.26 + 0.14 * particles.roll()),
                drag: 1.1,
                lift: 0.30,
                ..puff(at + Vec3::Y * 0.5, HEARTH * (0.8 + 0.3 * particles.roll()))
            };
            particles.add(one);
        }
    }
    for trench in scene.grounds.iter().filter(|g| g.fire) {
        let Some(field) = &field else { break };
        let lip = |away: Vec2| {
            let at = trench.at + away;
            Vec3::new(at.x, bed_height_at(field, at.x, at.y), at.y)
        };
        if !in_view(&eye, lip(Vec2::ZERO), 4.0) {
            continue;
        }
        let near = (eye.pixels(lip(Vec2::ZERO), 1.0) / 60.0).clamp(0.25, 1.0);
        let own = trench.at.x * 1.7 + trench.at.y * 2.9;
        for (seat, away) in [Vec2::new(-0.22, 0.12), Vec2::new(0.24, -0.10)].into_iter().enumerate() {
            let heat = 0.7 + 0.3 * (frame.time.x * 0.9 + own + seat as f32 * 2.4).sin();
            blaze(particles, lip(away) + Vec3::Y * 0.1, heat, 0.8, near, dt);
        }
        if (trench.at.x + trench.at.y) as i32 % 2 == 0 {
            hearths.0.push((lip(Vec2::ZERO) + Vec3::Y * 0.4, 0.9));
        }
    }
    for (structure, place) in &structures {
        let draw = structure.draw;
        let spec = CATALOGUE.structure(draw.look);
        if !in_view(&eye, draw.at, spec.size + 6.0) {
            continue;
        }
        let working = draw.busy && draw.stage == Stage::Standing;
        // From far off a chimney is a few big puffs rather than many small.
        let near = (eye.pixels(draw.at, 1.0) / 60.0).clamp(0.25, 1.0);
        if working && draw.fire < 0.3 {
            for site in &structure.sites.smoke {
                let at = place.transform_point(*site);
                for _ in 0..arrivals(particles, 3.4 * spec.smoke.max(0.5) * near, dt) {
                    let pitch = matches!(draw.look, StructureLook::PitchWorks);
                    let velocity = particles.scatter() * 0.07 + Vec3::Y * 0.42;
                    let shade = 0.8 + 0.3 * particles.roll();
                    let one = Particle {
                        velocity,
                        seconds: 3.4 + particles.roll() * 2.0,
                        size: Vec2::new(0.055, 0.30 + 0.16 * particles.roll()) * if pitch { 1.5 } else { 1.0 },
                        drag: 1.1,
                        lift: 0.30,
                        ..puff(at, if pitch { SOOT * 3.0 } else { HEARTH } * shade)
                    };
                    particles.add(one);
                }
            }
            for site in &structure.sites.fire {
                let at = place.transform_point(*site);
                hearths.0.push((at, 0.42));
                small_fire(particles, at, near, dt);
            }
        }
        if draw.fire > 0.01 {
            let seats = 2 + (draw.fire * spec.size * 2.6) as usize;
            // Seats of fire stay put and take turns flaring up.
            for (seat, spot) in structure.sites.roof.iter().take(seats).enumerate() {
                let at = place.transform_point(*spot);
                let heat = draw.fire * (0.65 + 0.35 * (frame.time.x * 0.7 + seat as f32 * 2.4).sin());
                if seat % 3 == 0 {
                    hearths.0.push((at + Vec3::Y * 0.2, heat));
                }
                blaze(particles, at, heat, draw.fire, near, dt);
            }
        } else if draw.stage == Stage::Standing && draw.health < 0.4 {
            for _ in 0..arrivals(particles, 1.6 * near, dt) {
                let at = draw.at + Vec3::Y * spec.height() * 0.7;
                let velocity = particles.scatter() * 0.12 + Vec3::Y * 0.5;
                let one = Particle {
                    velocity,
                    seconds: 3.5,
                    size: Vec2::new(0.12, 0.55),
                    lift: 0.4,
                    ..puff(at, SOOT * 2.5)
                };
                particles.add(one);
            }
        }
    }
}

/// Chips and sparks at the moment a tool comes down.
fn work(
    frame: Res<Frame>,
    lens: Lens,
    mut owed: ResMut<Owed>,
    mut particles: ResMut<Particles>,
    figures: Query<(&Figure, &Transform)>,
) {
    let Some(eye) = lens.eye() else { return };
    let mut strikes = std::mem::take(&mut owed.strikes);
    let last = std::mem::take(&mut strikes);
    for (figure, place) in &figures {
        let look = match figure.clip() {
            Clip::Chop => BurstLook::Chips,
            Clip::Dig => BurstLook::Debris,
            Clip::Hammer => BurstLook::Sparks,
            Clip::Build => BurstLook::Dust,
            _ => continue,
        };
        if eye.pixels(place.translation, 1.0) < SMALL_WORK || !in_view(&eye, place.translation, 1.0) {
            continue;
        }
        let cycle = figure.cycle(frame.time.x);
        let struck = last.get(&figure.draw.id).is_some_and(|before| cycle.floor() > before.floor());
        strikes.insert(figure.draw.id, cycle);
        if struck {
            let reach = Vec3::new(-0.10, 0.36, 0.42) * figure.unit;
            let back = place.rotation * Vec3::NEG_Z;
            throw(&mut particles, BurstDraw { look, at: place.transform_point(reach), toward: back, force: 0.35 });
        }
    }
    owed.strikes = strikes;
}

/// Dust behind hooves, wheels and running men; foam behind hulls.
fn travel(
    frame: Res<Frame>,
    lens: Lens,
    mut owed: ResMut<Owed>,
    mut particles: ResMut<Particles>,
    figures: Query<(&Figure, &Transform)>,
) {
    let Some(eye) = lens.eye() else { return };
    let dt = frame.time.z.min(0.1);
    let dry = 1.0 - frame.weather.x;
    let last = std::mem::take(&mut owed.steps);
    let mut steps = HashMap::new();
    for (figure, place) in &figures {
        let speed = figure.speed();
        let skeleton = figure.motion.skeleton();
        let every = match skeleton {
            Skeleton::Hull => 0.30,
            Skeleton::Boat => 0.45,
            Skeleton::Mounted => 0.75,
            Skeleton::Cart => 0.6,
            Skeleton::Foot if speed > 1.5 => 1.1,
            _ => continue,
        };
        if figure.dead() || speed < 0.2 || eye.pixels(place.translation, 1.0) < DUST_TRAIL {
            continue;
        }
        let gone = last.get(&figure.draw.id).copied().unwrap_or(figure.draw.id as f32 % 7.0 * 0.1) + speed * dt / every;
        steps.insert(figure.draw.id, gone.fract());
        if gone < 1.0 || !in_view(&eye, place.translation, 1.0) {
            continue;
        }
        let back = place.rotation * Vec3::NEG_Z;
        if matches!(skeleton, Skeleton::Hull | Skeleton::Boat) {
            let small = if skeleton == Skeleton::Boat { 0.45 } else { 1.0 };
            let stern = place.translation + back * figure.radius() * 0.7;
            for side in [-1.0, 1.0] {
                let out = place.rotation * Vec3::X * side;
                for _ in 0..2 {
                    let at = stern + out * (0.05 + 0.18 * particles.roll()) + back * 0.4 * particles.roll();
                    let wide = small * (0.25 + 0.5 * particles.roll());
                    let seconds = 1.6 + 1.8 * particles.roll();
                    let velocity = out * (0.10 + 0.18 * particles.roll()) + back * 0.1;
                    particles.add(Particle { velocity, ..foam(at, 0.10 * small, wide, seconds) });
                }
            }
            continue;
        }
        if dry < 0.25 {
            continue;
        }
        let hard = (speed / 3.0).clamp(0.35, 1.4);
        let at = place.translation + back * figure.radius() * 0.6 + particles.scatter() * Vec3::new(0.12, 0.0, 0.12);
        let velocity = back * 0.25 + particles.scatter() * 0.22 + Vec3::Y * 0.14;
        let one = Particle {
            kind: Kind::Dust,
            velocity,
            seconds: 0.9 + 1.4 * hard * particles.roll().max(0.3),
            size: Vec2::new(0.07, 0.20 + 0.22 * hard),
            drag: 1.8,
            lift: 0.16,
            floor: place.translation.y,
            ..puff(at + Vec3::Y * 0.05, Vec3::ONE)
        };
        particles.add(one);
    }
    owed.steps = steps;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_is_met_on_average_at_any_frame_rate() {
        for fps in [20.0, 60.0, 144.0] {
            let mut particles = Particles::default();
            let total: usize = (0..(fps as usize * 100)).map(|_| arrivals(&mut particles, 5.0, 1.0 / fps)).sum();
            assert!((420..580).contains(&total), "{total} in 100 s at {fps} fps");
        }
    }

    #[test]
    fn every_burst_leaves_something_and_none_floods_the_ring() {
        for look in [
            BurstLook::Dust,
            BurstLook::Sparks,
            BurstLook::Splash,
            BurstLook::Chips,
            BurstLook::Debris,
            BurstLook::Fire,
            BurstLook::Smoke,
            BurstLook::Blood,
        ] {
            let mut particles = Particles::default();
            throw(&mut particles, BurstDraw { look, at: Vec3::ZERO, toward: Vec3::Y, force: 10.0 });
            assert!((1..=190).contains(&particles.alive()), "{look:?}: {}", particles.alive());
        }
    }
}
