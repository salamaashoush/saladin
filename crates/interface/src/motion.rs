//! Small movements: arrivals, a pulse on what waits, a stamp on what changed.

use crate::el::Motion;
use crate::mount::Moves;
use crate::state::Preferences;
use crate::theme::pace;
use bevy::prelude::*;

fn settle(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

fn pose(m: Motion, t: f32) -> UiTransform {
    match m {
        Motion::Slide(from) => {
            let d = from * (1. - settle(t / pace::CALM));
            UiTransform::from_translation(Val2::px(d.x, d.y))
        }
        Motion::Rise(from, wait) => {
            let left = 1. - settle((t - wait) / pace::STATELY);
            UiTransform::from_translation(Val2::px(0., from * left))
        }
        Motion::Pulse => UiTransform::from_scale(Vec2::splat(1. + 0.035 * (t * 4.4).sin().max(0.))),
        Motion::Stamp(_) => UiTransform::from_scale(Vec2::splat(1. + 0.32 * (1. - settle(t / pace::GRAND)))),
    }
}

fn run(time: Res<Time<Real>>, prefs: Res<Preferences>, mut moving: Query<(&Moves, &mut UiTransform)>) {
    let now = time.elapsed_secs();
    for (m, mut at) in &mut moving {
        let t = if prefs.motion { now - m.since } else { f32::MAX };
        let next = if t == f32::MAX { UiTransform::IDENTITY } else { pose(m.motion, t) };
        at.set_if_neq(next);
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Update, run.after(crate::Draw));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrivals_end_where_they_belong() {
        for m in [Motion::Slide(Vec2::new(40., 0.)), Motion::Stamp(3), Motion::Rise(90., 0.1)] {
            assert_eq!(pose(m, 2.), UiTransform::IDENTITY, "{m:?}");
            assert_ne!(pose(m, 0.), UiTransform::IDENTITY);
        }
    }
}
