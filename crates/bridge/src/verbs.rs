use bevy::input::keyboard::KeyCode;

/// What a player can tell his selection to do from the keyboard or a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verb {
    /// March, fighting whatever shows itself. Waits for a place.
    Advance,
    Hold,
    Charge,
    Brace,
    Patrol,
    Guard,
    Feign,
    Withdraw,
    Split,
    Merge,
    Detach,
    Refill,
    /// Line, column, wedge, square, and round again.
    NextShape,
    /// Take down the selected building, or disband the selected companies.
    Dismantle,
    /// Everyone inside comes out.
    Unload,
    Alarm,
    IdleSettlers,
    Home,
    LastAlert,
}

impl Verb {
    pub const ALL: [Self; 19] = [
        Self::Advance,
        Self::Hold,
        Self::Charge,
        Self::Brace,
        Self::Patrol,
        Self::Guard,
        Self::Feign,
        Self::Withdraw,
        Self::Split,
        Self::Merge,
        Self::Detach,
        Self::Refill,
        Self::NextShape,
        Self::Dismantle,
        Self::Unload,
        Self::Alarm,
        Self::IdleSettlers,
        Self::Home,
        Self::LastAlert,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Advance => "Advance",
            Self::Hold => "Hold",
            Self::Charge => "Charge",
            Self::Brace => "Brace",
            Self::Patrol => "Patrol",
            Self::Guard => "Guard",
            Self::Feign => "Feign flight",
            Self::Withdraw => "Withdraw",
            Self::Split => "Split",
            Self::Merge => "Merge",
            Self::Detach => "Detach",
            Self::Refill => "Refill",
            Self::NextShape => "Formation",
            Self::Dismantle => "Dismantle",
            Self::Unload => "Unload",
            Self::Alarm => "Sound the alarm",
            Self::IdleSettlers => "Idle settlers",
            Self::Home => "Go to the keep",
            Self::LastAlert => "Go to the last alert",
        }
    }

    /// The camera holds W, A, S, D, Q and E.
    pub fn key(self) -> KeyCode {
        match self {
            Self::Advance => KeyCode::KeyZ,
            Self::Hold => KeyCode::KeyX,
            Self::Charge => KeyCode::KeyC,
            Self::Brace => KeyCode::KeyV,
            Self::Patrol => KeyCode::KeyP,
            Self::Guard => KeyCode::KeyG,
            Self::Feign => KeyCode::KeyF,
            Self::Withdraw => KeyCode::KeyY,
            Self::Split => KeyCode::KeyK,
            Self::Merge => KeyCode::KeyJ,
            Self::Detach => KeyCode::KeyL,
            Self::Refill => KeyCode::KeyR,
            Self::NextShape => KeyCode::KeyT,
            Self::Dismantle => KeyCode::Delete,
            Self::Unload => KeyCode::KeyU,
            Self::Alarm => KeyCode::KeyN,
            Self::IdleSettlers => KeyCode::Tab,
            Self::Home => KeyCode::KeyH,
            Self::LastAlert => KeyCode::Space,
        }
    }

    /// Whether it waits for a press on the map.
    pub fn wants_target(self) -> bool {
        matches!(self, Self::Advance | Self::Patrol | Self::Guard | Self::Withdraw | Self::Unload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn no_two_verbs_share_a_key_or_take_one_from_the_camera() {
        let keys: HashSet<_> = Verb::ALL.map(Verb::key).into_iter().collect();
        assert_eq!(keys.len(), Verb::ALL.len());
        use KeyCode::*;
        for camera in [KeyW, KeyA, KeyS, KeyD, KeyQ, KeyE, KeyB] {
            assert!(!keys.contains(&camera), "{camera:?} already moves the camera or opens the build menu");
        }
    }
}
