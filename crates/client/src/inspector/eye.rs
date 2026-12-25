//! The camera in the inspector's hands: round a thing, along it, up to it, and
//! back to where the player stood when it is shut.

use bevy::input::mouse::{MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use saladin_bridge::{FrameSet, Screen};

use super::film::Film;
use super::{Found, Inspector, Subject};
use crate::camera::{self, CameraState, GameCamera, STEEPEST, pick_ground};
use crate::control::keys::Kept;
use crate::control::pointer::Pointer;
use crate::render::actors::catalogue::man;
use crate::terrain::HeightField;

/// How much of the way to a thing one notch of the wheel leaves.
const NOTCH: f32 = 0.84;
const STEP: f32 = 15.0;

/// Half the height of the picture at the nearest: a man's hand fills it.
fn nearest() -> f32 {
    man() * 0.12
}

/// What the drag took hold of.
#[derive(Clone, Copy)]
struct Hold {
    pivot: Vec3,
    along: bool,
}

fn either(keys: &ButtonInput<KeyCode>, left: KeyCode, right: KeyCode) -> bool {
    keys.any_pressed([left, right])
}

/// The left button does the middle one's work while Alt is held.
pub fn turning(keys: &ButtonInput<KeyCode>) -> bool {
    either(keys, KeyCode::AltLeft, KeyCode::AltRight)
}

/// The place in the world behind the pointer: a thing first, else the ground.
fn touched(inspector: &Inspector, camera: &Camera, pose: &GlobalTransform, cursor: Vec2, field: Option<&HeightField>) -> Option<Vec3> {
    let thing = inspector.under.iter().find(|found| !matches!(found.subject, Subject::Ui(_))).and_then(|found| found.at);
    // What was last found may lie under where the pointer was a moment ago.
    let near = |at: &Vec3| camera.world_to_viewport(pose, *at).is_ok_and(|seen| seen.distance(cursor) < 24.0);
    thing.filter(near).or_else(|| pick_ground(camera, pose, cursor, field))
}

fn hold(inspector: Res<Inspector>, film: Res<Film>, mut state: ResMut<CameraState>, mut held: Local<bool>) {
    let holds = inspector.open || film.recording;
    if holds != *held {
        *held = holds;
        if holds { state.set_free() } else { state.set_down() }
    }
}

type Eye<'w, 's> = Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<GameCamera>>;

fn drag(
    (mouse, keys): (Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>),
    mut moved: MessageReader<MouseMotion>,
    (pointer, inspector): (Res<Pointer>, Res<Inspector>),
    (eye, field): (Eye, Option<Res<HeightField>>),
    mut state: ResMut<CameraState>,
    mut last: Local<Option<Vec2>>,
    mut held: Local<Option<Hold>>,
) {
    // The pointer stops at the edge of the window and the mouse does not.
    let mut by: Vec2 = moved.read().map(|motion| motion.delta).sum();
    let before = std::mem::replace(&mut *last, pointer.screen);
    if pointer.forced.is_some() {
        by = pointer.screen.zip(before).map_or(Vec2::ZERO, |(now, before)| now - before);
    }
    let pressed = mouse.pressed(MouseButton::Middle) || mouse.pressed(MouseButton::Left) && (held.is_some() || turning(&keys));
    let (Ok((camera, pose)), true) = (eye.single(), pressed && state.free.is_some()) else {
        *held = None;
        return;
    };
    let Some(cursor) = pointer.screen else { return };
    let along = either(&keys, KeyCode::ShiftLeft, KeyCode::ShiftRight);
    let taken = *held.get_or_insert_with(|| {
        let pivot = touched(&inspector, camera, pose, cursor, field.as_deref()).unwrap_or(state.center);
        state.stay();
        Hold { pivot, along }
    });
    if held.is_some_and(|had| had.along != along) {
        *held = Some(Hold { along, ..taken });
    }
    let Some(size) = camera.logical_viewport_size().filter(|size| size.y > 0.0 && by != Vec2::ZERO) else { return };
    if along {
        let facing = state.facing();
        let from = state.center + state.rig_offset();
        let depth = (taken.pivot - from).dot(facing * Vec3::NEG_Z).max(nearest());
        let step = by * 2.0 * depth * camera::half_view() / size.y;
        let by = facing * Vec3::new(-step.x, step.y, 0.0);
        state.center += by;
        state.stay();
    } else {
        let by = by * std::f32::consts::PI / size.y;
        let (yaw, pitch) = (state.yaw + by.x, state.pitch() + by.y);
        state.turn_about(taken.pivot, yaw, pitch);
    }
}

/// Toward what is behind the pointer, which keeps its place in the picture.
fn dolly(
    mut wheel: MessageReader<MouseWheel>,
    keys: Res<ButtonInput<KeyCode>>,
    (pointer, inspector): (Res<Pointer>, Res<Inspector>),
    (eye, field): (Eye, Option<Res<HeightField>>),
    mut state: ResMut<CameraState>,
) {
    let turned: f32 = wheel
        .read()
        .map(|turn| if turn.unit == MouseScrollUnit::Line { turn.y } else { turn.y / 40.0 })
        .sum();
    // With Alt the wheel goes through what lies behind the pointer instead.
    if turned == 0.0 || state.free.is_none() || pointer.covered || inspector.open && turning(&keys) {
        return;
    }
    let Ok((camera, pose)) = eye.single() else { return };
    let at = pointer.screen.and_then(|cursor| touched(&inspector, camera, pose, cursor, field.as_deref())).unwrap_or(state.center);
    let old = state.target_view;
    let new = (old * NOTCH.powf(turned)).clamp(nearest(), camera::FARTHEST);
    state.target_center = at + (state.target_center - at) * (new / old);
    state.target_view = new;
    state.zoom_anchor = None;
}

/// The short way round to that heading.
fn toward(now: f32, heading: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    now + (heading - now + PI).rem_euclid(TAU) - PI
}

/// The views a modeller knows: 1 front, 3 side, 7 top, with Ctrl from the
/// other side; 4 6 8 2 step round; F or the point goes up to what is picked.
fn views(
    (keys, kept): (Res<ButtonInput<KeyCode>>, Res<Kept>),
    inspector: Res<Inspector>,
    eye: Eye,
    mut state: ResMut<CameraState>,
) {
    use std::f32::consts::{FRAC_PI_4, PI};
    let Some(free) = state.free.filter(|_| inspector.open && !kept.0 && keys.get_just_pressed().next().is_some()) else { return };
    let other = either(&keys, KeyCode::ControlLeft, KeyCode::ControlRight);
    let round = |to: f32| if other { to + PI } else { to };
    let mut view = (state.target_yaw, free.target_pitch);
    for key in keys.get_just_pressed() {
        match key {
            KeyCode::Numpad1 => view = (toward(view.0, round(FRAC_PI_4)), 0.0),
            KeyCode::Numpad3 => view = (toward(view.0, round(-FRAC_PI_4)), 0.0),
            KeyCode::Numpad7 => view = (toward(view.0, FRAC_PI_4), STEEPEST),
            KeyCode::Numpad4 => view.0 += STEP.to_radians(),
            KeyCode::Numpad6 => view.0 -= STEP.to_radians(),
            KeyCode::Numpad8 => view.1 += STEP.to_radians(),
            KeyCode::Numpad2 => view.1 -= STEP.to_radians(),
            KeyCode::Home => {
                let (center, size, yaw) = free.home;
                (state.target_center, state.target_view) = (center, size);
                view = (toward(view.0, yaw), camera::slope(size));
            }
            KeyCode::KeyF | KeyCode::NumpadDecimal => {
                let meant = inspector.picked.last().or_else(|| inspector.meant());
                if let (Some(found), Ok((camera, pose))) = (meant, eye.single())
                    && let Some((center, size)) = framed(camera, pose, found)
                {
                    (state.target_center, state.target_view) = (center, size);
                }
            }
            _ => continue,
        }
    }
    state.target_yaw = view.0;
    if let Some(free) = &mut state.free {
        free.target_pitch = view.1.clamp(-STEEPEST, STEEPEST);
    }
}

/// Where to stand for a thing to fill most of the picture.
fn framed(camera: &Camera, pose: &GlobalTransform, found: &Found) -> Option<(Vec3, f32)> {
    let size = camera.logical_viewport_size()?;
    let density = camera.target_scaling_factor()?;
    let frame = Rect { min: found.frame.min / density, max: found.frame.max / density }.intersect(Rect::from_corners(Vec2::ZERO, size));
    if frame.is_empty() {
        return None;
    }
    let ray = camera.viewport_to_world(pose, frame.center()).ok()?;
    let ahead = pose.forward();
    let depth = (found.at? - ray.origin).dot(*ahead);
    let center = ray.origin + *ray.direction * (depth / ray.direction.dot(*ahead));
    let share = (frame.height() / size.y).max(frame.width() / size.x);
    Some((center, (depth * camera::half_view() * share * 1.35).clamp(nearest(), camera::FARTHEST)))
}

pub fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (hold, views, dolly, drag).chain().after(camera::drag_pan).in_set(FrameSet::Control).run_if(in_state(Screen::Playing)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a place lies in the picture, right and up of its middle.
    fn seen(state: &CameraState, at: Vec3) -> Vec2 {
        let from = state.center + state.rig_offset();
        let p = state.facing().inverse() * (at - from);
        p.truncate() / -p.z
    }

    #[test]
    fn what_is_turned_about_keeps_its_place_in_the_picture() {
        let mut state = CameraState::default();
        state.set_free();
        let pivot = state.center + Vec3::new(3.0, 2.0, -1.5);
        let before = seen(&state, pivot);
        for (yaw, pitch) in [(0.4, 0.9), (2.8, 0.0), (-1.0, -0.6), (0.0, 1.5)] {
            state.turn_about(pivot, yaw, pitch);
            assert!(seen(&state, pivot).distance(before) < 1e-3, "turned {yaw}, up {pitch}");
        }
    }

    #[test]
    fn shut_it_goes_back_to_where_the_player_stood() {
        let mut state = CameraState::default();
        let (center, view, yaw) = (state.target_center, state.target_view, state.target_yaw);
        state.set_free();
        state.turn_about(center + Vec3::X * 4.0, 2.0, 0.2);
        let pitch = state.pitch();
        state.set_down();
        assert_eq!((state.target_center, state.target_view, state.target_yaw), (center, view, yaw));
        assert!((state.pitch() - pitch).abs() < 1e-5, "it glides from there and does not jump");
    }

    #[test]
    fn headings_are_reached_the_short_way() {
        use std::f32::consts::{FRAC_PI_2, PI, TAU};
        assert!((toward(TAU * 3.0, FRAC_PI_2) - (TAU * 3.0 + FRAC_PI_2)).abs() < 1e-4);
        assert!((toward(0.1, TAU - 0.1) + 0.1).abs() < 1e-5);
        assert!((toward(0.0, PI * 0.9) - PI * 0.9).abs() < 1e-5);
    }
}
