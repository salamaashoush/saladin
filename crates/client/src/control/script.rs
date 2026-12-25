//! Lets a script press keys and buttons inside this program, so a test takes the
//! very road a player's hand does. Nothing outside the window is touched.

use std::collections::VecDeque;

use bevy::camera::{NormalizedRenderTarget, RenderTarget};
use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKeyCode};
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::picking::pointer::{Location, PointerAction, PointerButton, PointerId, PointerInput};
use bevy::prelude::*;
use bevy::ui::{InteractionDisabled, UiGlobalTransform};
use bevy::window::PrimaryWindow;
use saladin_interface::mount::Acts;
use serde_json::{Value, json};

use super::pointer::Pointer;
use crate::camera::GameCamera;
use crate::terrain::{HeightField, height_at};

#[derive(Clone, Debug)]
enum Beat {
    Point(Vec2),
    /// A place on the ground, found on the screen when its turn comes.
    PointAt(Vec2),
    Button(MouseButton, bool),
    Key(KeyCode, bool),
    /// One letter, into whatever field has the keyboard.
    Letter(char),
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
            b'[' => Some(BracketLeft),
            b']' => Some(BracketRight),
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
        "backspace" => Backspace,
        "up" => ArrowUp,
        "down" => ArrowDown,
        "left" => ArrowLeft,
        "right" => ArrowRight,
        "f1" => F1,
        "f2" => F2,
        "f3" => F3,
        "f4" => F4,
        "f5" => F5,
        "f6" => F6,
        "f11" => F11,
        "f12" => F12,
        _ => return None,
    })
}

/// `do` is a list of steps, one a frame: `{"at": [x, z]}` or `{"screen": [x, y]}`
/// moves the pointer, `{"down": "left"}` and `{"up": "left"}` work a button,
/// `{"key": "z"}` taps a key, `{"hold": "shift"}` and `{"release": "shift"}` keep
/// one down, `{"type": "text"}` writes, `{"wheel": 1}` turns the wheel, `{"wait": 3}` waits.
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
            "type" => beats.extend(value.as_str().ok_or_else(bad)?.chars().flat_map(|letter| match letter {
                '\n' => vec![Beat::Key(KeyCode::Enter, true), Beat::Key(KeyCode::Enter, false)],
                letter => vec![Beat::Letter(letter)],
            })),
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

/// Every button of the panels that can be seen: its words, its place on the
/// screen, what it does, and whether it is shut.
pub fn panels(world: &mut World) -> Value {
    let mut query =
        world.query::<(Entity, &Acts, &ComputedNode, &UiGlobalTransform, &InheritedVisibility, Has<InteractionDisabled>)>();
    let found: Vec<_> = query
        .iter(world)
        .filter(|(_, _, node, _, shown, _)| shown.get() && node.size().min_element() > 0.0)
        .map(|(entity, acts, node, at, _, shut)| (entity, acts.left.clone(), node.size(), at.translation, shut))
        .collect();
    let words = |entity: Entity| -> String {
        let mut words = Vec::new();
        let mut open = vec![entity];
        while let Some(entity) = open.pop() {
            words.extend(world.get::<Text>(entity).map(|text| text.0.clone()));
            words.extend(world.get::<TextSpan>(entity).map(|text| text.0.clone()));
            if let Some(kids) = world.get::<Children>(entity) {
                open.extend(kids.iter().rev());
            }
        }
        words.join(" ")
    };
    let rows: Vec<Value> = found
        .into_iter()
        .map(|(entity, left, size, at, shut)| {
            json!({
                "words": words(entity),
                "does": left.map(|action| format!("{action:?}")),
                "at": [at.x, at.y],
                "size": [size.x, size.y],
                "shut": shut,
            })
        })
        .collect();
    json!({ "buttons": rows })
}

/// Input as the window would report it.
#[derive(SystemParam)]
pub struct Desk<'w, 's> {
    window: Query<'w, 's, Entity, With<PrimaryWindow>>,
    camera: Query<'w, 's, (&'static Camera, &'static GlobalTransform, &'static RenderTarget), With<GameCamera>>,
    pointers: MessageWriter<'w, PointerInput>,
    buttons: MessageWriter<'w, MouseButtonInput>,
    keys: MessageWriter<'w, KeyboardInput>,
    wheel: MessageWriter<'w, MouseWheel>,
}

impl Desk<'_, '_> {
    fn point(&mut self, at: Vec2, action: PointerAction) {
        let Ok((_, _, target)) = self.camera.single() else { return };
        let target: Option<NormalizedRenderTarget> = target.normalize(self.window.single().ok());
        let Some(target) = target else { return };
        self.pointers.write(PointerInput::new(PointerId::Mouse, Location { target, position: at }, action));
    }

    fn key(&mut self, key_code: KeyCode, letter: Option<char>, down: bool) {
        let Ok(window) = self.window.single() else { return };
        let text = letter.map(|c| c.to_string().into());
        let logical_key = match key_code {
            _ if letter.is_some() => Key::Character(letter.expect("checked").to_string().into()),
            KeyCode::Enter => Key::Enter,
            KeyCode::Escape => Key::Escape,
            KeyCode::ShiftLeft => Key::Shift,
            KeyCode::ControlLeft => Key::Control,
            KeyCode::AltLeft => Key::Alt,
            KeyCode::Tab => Key::Tab,
            KeyCode::Space => Key::Space,
            KeyCode::Backspace => Key::Backspace,
            KeyCode::Delete => Key::Delete,
            KeyCode::ArrowUp => Key::ArrowUp,
            KeyCode::ArrowDown => Key::ArrowDown,
            KeyCode::ArrowLeft => Key::ArrowLeft,
            KeyCode::ArrowRight => Key::ArrowRight,
            _ => Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
        };
        let state = if down { ButtonState::Pressed } else { ButtonState::Released };
        self.keys.write(KeyboardInput { key_code, logical_key, state, text, repeat: false, window });
    }
}

pub fn play(mut script: ResMut<Script>, mut pointer: ResMut<Pointer>, mut desk: Desk, field: Option<Res<HeightField>>) {
    let Some(beat) = script.0.pop_front() else { return };
    let held = pointer.forced.unwrap_or_default();
    match beat {
        Beat::Point(at) => {
            desk.point(at, PointerAction::Move { delta: at - held });
            pointer.forced = Some(at);
        }
        Beat::PointAt(at) => {
            let y = field.map_or(0.0, |field| height_at(&field, at.x, at.y));
            let shown = desk
                .camera
                .single()
                .ok()
                .and_then(|(camera, pose, _)| camera.world_to_viewport(pose, Vec3::new(at.x, y, at.y)).ok());
            match shown {
                Some(at) => {
                    desk.point(at, PointerAction::Move { delta: at - held });
                    pointer.forced = Some(at);
                }
                None => warn!("the script points at {at}, which is out of view"),
            }
        }
        Beat::Button(button, down) => {
            let picked = match button {
                MouseButton::Right => PointerButton::Secondary,
                MouseButton::Middle => PointerButton::Middle,
                _ => PointerButton::Primary,
            };
            desk.point(held, if down { PointerAction::Press(picked) } else { PointerAction::Release(picked) });
            if let Ok(window) = desk.window.single() {
                let state = if down { ButtonState::Pressed } else { ButtonState::Released };
                desk.buttons.write(MouseButtonInput { button, state, window });
            }
        }
        Beat::Key(code, down) => desk.key(code, None, down),
        Beat::Letter(letter) => {
            let code = key(&letter.to_string()).unwrap_or(KeyCode::Unidentified(NativeKeyCode::Unidentified));
            desk.key(code, Some(letter), true);
            desk.key(code, Some(letter), false);
        }
        Beat::Wheel(y) => {
            let (unit, phase) = (MouseScrollUnit::Line, TouchPhase::Moved);
            desk.point(held, PointerAction::Scroll { unit, x: 0.0, y, phase });
            if let Ok(window) = desk.window.single() {
                desk.wheel.write(MouseWheel { unit, x: 0.0, y, window, phase });
            }
        }
        Beat::Wait => {}
    }
}
