//! What the player's side sees and has seen, handed to the last pass over the
//! picture. The simulation answers in squares four tiles wide; here they turn
//! into soft edges that move without jumping.

use bevy::prelude::*;
use saladin_bridge::Screen;
use saladin_protocol::{Tick, Vision};
use saladin_sim::sight::{SIGHT_CELL, SIGHT_SIDE};
use saladin_sim::{Fx, V2};

use super::core::sim_source::PLAY;
use super::core::world_maps::write_vision;
use super::post::composite::FogOfWar;
use crate::game::sight::Eyes;

const SIDE: usize = SIGHT_SIDE as usize;
/// Seconds between redraws while anything is still moving.
const EVERY: f32 = 1.0 / 15.0;
/// Share of the way to the truth gone each redraw.
const EASE: f32 = 0.3;

pub struct FogPlugin;

impl Plugin for FogPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            lift.after(saladin_bridge::FrameSet::Publish)
                .run_if(in_state(Screen::Playing))
                .run_if(super::actors::showcase::off)
                .run_if(resource_exists::<saladin_protocol::Map>),
        )
        .add_systems(OnExit(Screen::Playing), |mut fog: ResMut<FogOfWar>| fog.0 = 0.0);
    }
}

/// Seen now, and ever seen, 0..1 for each square.
type Square = [f32; 2];

#[derive(Default)]
struct Veil {
    squares: Vec<Square>,
    drawn: Option<u64>,
    settled: bool,
    wait: f32,
}

fn lift(
    eyes: Eyes,
    vision: Res<Vision>,
    tick: Res<Tick>,
    time: Res<Time<Real>>,
    mut veil: Local<Veil>,
    mut images: ResMut<Assets<Image>>,
    mut fog: ResMut<FogOfWar>,
) {
    fog.0 = if eyes.all() { 0.0 } else { 1.0 };
    if eyes.all() {
        *veil = Veil::default();
        return;
    }
    veil.wait -= time.delta_secs();
    // A clock that ran backwards is another match.
    let fresh = veil.squares.is_empty() || veil.drawn.is_some_and(|drawn| tick.0 < drawn);
    if !fresh && (veil.wait > 0.0 || veil.settled && !vision.is_changed()) {
        return;
    }
    veil.wait = EVERY;
    veil.drawn = Some(tick.0);
    let half = SIGHT_CELL / 2;
    let truth = |i: usize| {
        let (x, y) = ((i % SIDE) as i32 * SIGHT_CELL + half, (i / SIDE) as i32 * SIGHT_CELL + half);
        let at = V2::new(Fx::from_num(x), Fx::from_num(y));
        [f32::from(eyes.sees(at)), f32::from(eyes.knows(at))]
    };
    if fresh {
        veil.squares = (0..SIDE * SIDE).map(truth).collect();
        veil.settled = true;
    } else {
        veil.settled = true;
        for i in 0..SIDE * SIDE {
            let (now, wanted) = (veil.squares[i], truth(i));
            if now != wanted {
                veil.squares[i] = [0, 1].map(|k| ease(now[k], wanted[k]));
                veil.settled = false;
            }
        }
        if veil.settled {
            return;
        }
    }
    write_vision(&mut images, soften(&veil.squares));
}

fn ease(now: f32, wanted: f32) -> f32 {
    let next = now + (wanted - now) * EASE;
    if (wanted - next).abs() < 0.02 { wanted } else { next }
}

/// Spreads the squares over the map's tiles, blending between their middles.
fn soften(squares: &[Square]) -> Vec<u8> {
    let cell = SIGHT_CELL as f32;
    let place = |tile: usize| {
        let at = ((tile as f32 + 0.5) / cell - 0.5).clamp(0.0, (SIDE - 1) as f32);
        let low = (at as usize).min(SIDE - 2);
        let share = at - low as f32;
        (low, share * share * (3.0 - 2.0 * share))
    };
    let places: Vec<(usize, f32)> = (0..PLAY).map(place).collect();
    let mut out = Vec::with_capacity(PLAY * PLAY * 2);
    for &(y, v) in &places {
        for &(x, u) in &places {
            let at = y * SIDE + x;
            for k in 0..2 {
                let top = squares[at][k].lerp(squares[at + 1][k], u);
                let bottom = squares[at + SIDE][k].lerp(squares[at + SIDE + 1][k], u);
                out.push((top.lerp(bottom, v) * 255.0 + 0.5) as u8);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_seen_square_shines_softly_and_nowhere_else() {
        let mut squares = vec![[0.0, 0.0]; SIDE * SIDE];
        squares[10 * SIDE + 20] = [1.0, 1.0];
        let texels = soften(&squares);
        assert_eq!(texels.len(), PLAY * PLAY * 2);
        let at = |x: usize, y: usize| texels[(y * PLAY + x) * 2];
        assert!(at(81, 41) > 200, "the middle of the square is lit");
        assert!((1..200).contains(&at(84, 41)), "its edge fades");
        assert_eq!(at(90, 41), 0);
        assert_eq!(at(41, 81), 0, "rows and columns are not swapped");
    }

    #[test]
    fn easing_arrives() {
        let mut at = 0.0;
        for _ in 0..20 {
            at = ease(at, 1.0);
        }
        assert_eq!(at, 1.0);
    }
}
