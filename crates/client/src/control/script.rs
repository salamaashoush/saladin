//! Lets a script press keys and buttons inside this program, so a test takes the
//! very road a player's hand does. Nothing outside the window is touched.

use std::collections::VecDeque;

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use serde_json::{Value, json};

use super::pointer::Pointer;
use crate::camera::GameCamera;
use crate::terrain::{HeightField, height_at};

#[derive(Clone, Copy, Debug)]
enum Beat {
    Point(Vec2),
    /// A place on the ground, found on the screen when its turn comes.
    PointAt(Vec2),
    Button(MouseButton, bool),
    Key(KeyCode, bool),
    Wheel(f32),
    Wait,
}

#[derive(Resource, Default)]
pub struct Script(VecDeque<Beat>);

fn key(name: &str) -> Option<KeyCode> {
    use bevy::input::keyboard::KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] =
        [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    let lower = name.to_ascii_lowercase();
    if let [one] = lower.as_bytes() {
        return match one {
            b'a'..=b'z' => Some(LETTERS[usize::from(one - b'a')]),
            b'0'..=b'9' => Some(DIGITS[usize::from(one - b'0')]),
            _ => None,
        };
    }
    Some(match lower.as_str() {
        "shift" => ShiftLeft,
        "ctrl" => ControlLeft,
        "alt" => AltLeft,
        "enter" => Enter,
        "escape" => Escape,
        "tab" => Tab,
        "space" => Space,
        "delete" => Delete,
        "f1" => F1,
        "f3" => F3,
        _ => return None,
    })
}

/// `do` is a list of steps, one a frame: `{"at": [x, z]}` or `{"screen": [x, y]}`
/// moves the pointer, `{"down": "left"}` and `{"up": "left"}` work a button,
/// `{"key": "z"}` taps a key, `{"hold": "shift"}` and `{"release": "shift"}` keep
/// one down, `{"wheel": 1}` turns the wheel, `{"wait": 3}` waits.
pub fn take(world: &mut World, steps: &Value) -> Result<Value, String> {
    let steps = steps.as_array().ok_or("do wants a list of steps")?;
    let mut beats = Vec::new();
    for step in steps {
        let place = |v: &Value| -> Option<Vec2> {
            Some(Vec2::new(v.get(0)?.as_f64()? as f32, v.get(1)?.as_f64()? as f32))
        };
        let button = |v: &Value| match v.as_str() {
            Some("left") => Some(MouseButton::Left),
            Some("right") => Some(MouseButton::Right),
            Some("middle") => Some(MouseButton::Middle),
            _ => None,
        };
        let named = |v: &Value| v.as_str().and_then(key);
        let bad = || format!("cannot follow {step}");
        let (name, value) = step.as_object().and_then(|o| o.iter().next()).ok_or_else(bad)?;
        match name.as_str() {
            "at" => beats.push(Beat::PointAt(place(value).ok_or_else(bad)?)),
            "screen" => beats.push(Beat::Point(place(value).ok_or_else(bad)?)),
            "down" => beats.push(Beat::Button(button(value).ok_or_else(bad)?, true)),
            "up" => beats.push(Beat::Button(button(value).ok_or_else(bad)?, false)),
            "key" => {
                let code = named(value).ok_or_else(bad)?;
                beats.extend([Beat::Key(code, true), Beat::Key(code, false)]);
            }
            "hold" => beats.push(Beat::Key(named(value).ok_or_else(bad)?, true)),
            "release" => beats.push(Beat::Key(named(value).ok_or_else(bad)?, false)),
            "wheel" => beats.push(Beat::Wheel(value.as_f64().ok_or_else(bad)? as f32)),
            "wait" => beats.extend(std::iter::repeat_n(Beat::Wait, value.as_u64().ok_or_else(bad)?.min(600) as usize)),
            _ => return Err(bad()),
        }
    }
    let count = beats.len();
    world.resource_mut::<Script>().0.extend(beats);
    Ok(json!({ "queued": count }))
}

pub fn left(world: &World) -> usize {
    world.resource::<Script>().0.len()
}

pub fn play(
    mut script: ResMut<Script>,
    mut pointer: ResMut<Pointer>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut wheel: MessageWriter<MouseWheel>,
    windows: Query<Entity, With<Window>>,
    camera: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
) {
    let Some(beat) = script.0.pop_front() else { return };
    match beat {
        Beat::Point(at) => pointer.forced = Some(at),
        Beat::PointAt(at) => {
            let y = field.map_or(0.0, |field| height_at(&field, at.x, at.y));
            let shown = camera.single().ok().and_then(|(camera, pose)| {
                camera.world_to_viewport(pose, Vec3::new(at.x, y, at.y)).ok()
            });
            match shown {
                Some(at) => pointer.forced = Some(at),
                None => warn!("the script points at {at}, which is out of view"),
            }
        }
        Beat::Button(button, true) => buttons.press(button),
        Beat::Button(button, false) => buttons.release(button),
        Beat::Key(code, true) => keys.press(code),
        Beat::Key(code, false) => keys.release(code),
        Beat::Wheel(y) => {
            if let Some(window) = windows.iter().next() {
                let phase = bevy::input::touch::TouchPhase::Moved;
                wheel.write(MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y, window, phase });
            }
        }
        Beat::Wait => {}
    }
}
