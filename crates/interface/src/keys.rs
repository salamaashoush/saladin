//! Which key does what, and the names keys go by.

use bevy::prelude::*;
use saladin_bridge::Verb;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binding {
    Verb(Verb),
    PanUp,
    PanLeft,
    PanDown,
    PanRight,
    TurnLeft,
    TurnRight,
    Build,
    Town,
    Chronicle,
    Council,
    Allies,
    Atlas,
    Chat,
    Help,
    /// Take the keyboard into the panels.
    Reach,
    /// Look into whatever is on the screen, and report it.
    Inspect,
}

impl Binding {
    pub fn all() -> impl Iterator<Item = Binding> {
        use Binding::{
            Allies, Atlas, Build, Chat, Chronicle, Council, Help, Inspect, PanDown, PanLeft, PanRight, PanUp, Reach, Town,
            TurnLeft, TurnRight,
        };
        Verb::ALL.into_iter().map(Binding::Verb).chain([
            PanUp, PanLeft, PanDown, PanRight, TurnLeft, TurnRight, Build, Town, Chronicle, Council, Allies, Atlas,
            Chat, Help, Reach, Inspect,
        ])
    }

    pub fn usual(self) -> KeyCode {
        match self {
            Binding::Verb(v) => v.key(),
            Binding::PanUp => KeyCode::KeyW,
            Binding::PanLeft => KeyCode::KeyA,
            Binding::PanDown => KeyCode::KeyS,
            Binding::PanRight => KeyCode::KeyD,
            Binding::TurnLeft => KeyCode::KeyQ,
            Binding::TurnRight => KeyCode::KeyE,
            Binding::Build => KeyCode::KeyB,
            Binding::Town => KeyCode::F2,
            Binding::Chronicle => KeyCode::F3,
            Binding::Council => KeyCode::F4,
            Binding::Allies => KeyCode::F5,
            Binding::Atlas => KeyCode::KeyM,
            Binding::Chat => KeyCode::Enter,
            Binding::Help => KeyCode::F1,
            Binding::Reach => KeyCode::F6,
            Binding::Inspect => KeyCode::F12,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Binding::Verb(v) => v.label(),
            Binding::PanUp => "Look north",
            Binding::PanLeft => "Look west",
            Binding::PanDown => "Look south",
            Binding::PanRight => "Look east",
            Binding::TurnLeft => "Turn left",
            Binding::TurnRight => "Turn right",
            Binding::Build => "Build menu",
            Binding::Town => "Town and labour",
            Binding::Chronicle => "Chronicle",
            Binding::Council => "Council and calls",
            Binding::Allies => "Allies and gifts",
            Binding::Atlas => "Campaign map",
            Binding::Chat => "Speak",
            Binding::Help => "Help",
            Binding::Reach => "Keyboard into the panels",
            Binding::Inspect => "Inspect and report",
        }
    }

    pub fn is_battle(self) -> bool {
        use Verb::*;
        matches!(
            self,
            Binding::Verb(
                Advance | Hold | Charge | Brace | Patrol | Guard | Feign | Withdraw | Split | Merge | Detach | Refill
                    | NextShape | Unload
            )
        )
    }
}

/// The player's changes to the usual keys, by the names both sides go by, so
/// that a file from an older version still reads.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Keymap(Vec<(String, String)>);

impl Keymap {
    pub fn key(&self, b: Binding) -> KeyCode {
        let name = b.label();
        self.0
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, k)| code(k))
            .unwrap_or_else(|| b.usual())
    }

    pub fn name(&self, b: Binding) -> String {
        name(self.key(b))
    }

    /// Give `b` this key. Whatever had it takes the key `b` had, so nothing is
    /// ever left without one.
    pub fn set(&mut self, b: Binding, key: KeyCode) {
        let was = self.key(b);
        if was == key {
            return;
        }
        let other = Binding::all().find(|&o| o != b && self.key(o) == key);
        self.write(b, key);
        if let Some(o) = other {
            self.write(o, was);
        }
    }

    fn write(&mut self, b: Binding, key: KeyCode) {
        self.0.retain(|(n, _)| n != b.label());
        if key != b.usual() {
            self.0.push((b.label().into(), name(key)));
        }
    }

    pub fn reset(&mut self) {
        self.0.clear();
    }

    pub fn is_usual(&self) -> bool {
        self.0.is_empty()
    }
}

const NAMED: &[(KeyCode, &str)] = &[
    (KeyCode::Space, "Space"),
    (KeyCode::Tab, "Tab"),
    (KeyCode::Enter, "Enter"),
    (KeyCode::Backspace, "Backspace"),
    (KeyCode::Delete, "Del"),
    (KeyCode::Insert, "Ins"),
    (KeyCode::Home, "Home"),
    (KeyCode::End, "End"),
    (KeyCode::PageUp, "PgUp"),
    (KeyCode::PageDown, "PgDn"),
    (KeyCode::ArrowUp, "Up"),
    (KeyCode::ArrowDown, "Down"),
    (KeyCode::ArrowLeft, "Left"),
    (KeyCode::ArrowRight, "Right"),
    (KeyCode::Minus, "-"),
    (KeyCode::Equal, "="),
    (KeyCode::BracketLeft, "["),
    (KeyCode::BracketRight, "]"),
    (KeyCode::Semicolon, ";"),
    (KeyCode::Quote, "'"),
    (KeyCode::Backquote, "`"),
    (KeyCode::Backslash, "\\"),
    (KeyCode::Comma, ","),
    (KeyCode::Period, "."),
    (KeyCode::Slash, "/"),
    (KeyCode::CapsLock, "Caps"),
];

const LETTERS: [KeyCode; 26] = {
    use KeyCode::*;
    [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ]
};

const FUNCTION: [KeyCode; 12] = {
    use KeyCode::*;
    [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12]
};

pub fn name(key: KeyCode) -> String {
    if let Some(i) = LETTERS.iter().position(|&k| k == key) {
        return char::from(b'A' + i as u8).to_string();
    }
    if let Some(i) = FUNCTION.iter().position(|&k| k == key) {
        return format!("F{}", i + 1);
    }
    NAMED.iter().find(|(k, _)| *k == key).map_or_else(|| "?".into(), |(_, n)| (*n).into())
}

pub fn code(named: &str) -> Option<KeyCode> {
    LETTERS
        .iter()
        .chain(&FUNCTION)
        .copied()
        .chain(NAMED.iter().map(|(k, _)| *k))
        .find(|&k| name(k) == named)
}

/// Keys a binding may take. Digits belong to the groups and Escape always
/// means back.
pub fn may_bind(key: KeyCode) -> bool {
    code(&name(key)).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_things_share_a_key_however_they_are_moved() {
        let mut map = Keymap::default();
        let clash = |map: &Keymap| {
            let mut keys: Vec<String> = Binding::all().map(|b| map.name(b)).collect();
            let n = keys.len();
            keys.sort();
            keys.dedup();
            n != keys.len()
        };
        assert!(!clash(&map));
        let all: Vec<Binding> = Binding::all().collect();
        for (i, &b) in all.iter().enumerate() {
            let taken = map.key(all[(i * 7 + 3) % all.len()]);
            map.set(b, taken);
            assert_eq!(map.key(b), taken);
            assert!(!clash(&map), "after moving {b:?}");
        }
        map.reset();
        assert!(all.iter().all(|&b| map.key(b) == b.usual()));
    }

    #[test]
    fn a_key_is_found_again_by_its_name() {
        for b in Binding::all() {
            assert_eq!(code(&name(b.usual())), Some(b.usual()), "{b:?}");
            assert!(may_bind(b.usual()));
        }
        assert!(!may_bind(KeyCode::Escape) && !may_bind(KeyCode::Digit1));
    }
}
