//! Rings on the water: over a school, and where oars go in.

use std::collections::HashMap;

use bevy::prelude::*;

use super::emit::in_view;
use crate::render::actors::ActorSystems;
use crate::render::actors::clips::{Clip, dips};
use crate::render::actors::figures::{Figure, seed};
use crate::render::actors::rig::Skeleton;
use crate::render::actors::scene::ActorId;
use crate::render::actors::view::Lens;
use crate::render::core::frame::Frame;
use crate::render::water::{WaterMark, WaterMarks};

/// Pixels per tile below which a ring is thinner than a line.
const FINE: f32 = 26.0;
/// How often a fish near the top stirs it.
const RISES: f32 = 4.5;

struct Ring {
    at: Vec2,
    born: f32,
    seconds: f32,
    wide: f32,
    strength: f32,
}

#[derive(Default)]
struct Stirred {
    rings: Vec<Ring>,
    /// The last beat of each that stirs the water.
    beats: HashMap<ActorId, f32>,
}

pub struct RipplesPlugin;

impl Plugin for RipplesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, ripple.after(ActorSystems::Draw));
    }
}

fn ripple(
    frame: Res<Frame>,
    lens: Lens,
    figures: Query<(&Figure, &Transform)>,
    mut stirred: Local<Stirred>,
    mut marks: ResMut<WaterMarks>,
) {
    let Some(eye) = lens.eye() else { return };
    let clock = frame.time.x;
    let Stirred { rings, beats } = &mut *stirred;
    let last = std::mem::take(beats);
    for (figure, place) in &figures {
        let at = place.translation;
        let beat = match figure.motion.skeleton() {
            Skeleton::Fish => clock / RISES + seed(figure.draw.id, 90),
            Skeleton::Boat if figure.clip() == Clip::Row => figure.cycle(clock),
            _ => continue,
        };
        if figure.dead() || eye.pixels(at, 1.0) < FINE || !in_view(&eye, at, 1.0) {
            continue;
        }
        beats.insert(figure.draw.id, beat);
        if last.get(&figure.draw.id).is_none_or(|before| before.floor() == beat.floor()) {
            continue;
        }
        if figure.motion.skeleton() == Skeleton::Fish {
            rings.push(Ring { at: at.xz(), born: clock, seconds: 1.8, wide: 0.55, strength: 0.55 });
        } else {
            for side in [-1.0, 1.0] {
                let blade = place.transform_point(dips(side) * figure.unit());
                rings.push(Ring { at: blade.xz(), born: clock, seconds: 1.5, wide: 0.45, strength: 0.8 });
            }
        }
    }
    // The clock goes back to nothing now and then.
    rings.retain(|ring| (0.0..ring.seconds).contains(&(clock - ring.born)));
    marks.0.extend(rings.iter().map(|ring| {
        let gone = (clock - ring.born) / ring.seconds;
        WaterMark { at: ring.at, radius: 0.05 + ring.wide * gone, strength: ring.strength * (1.0 - gone) }
    }));
}
