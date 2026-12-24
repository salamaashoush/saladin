use serde::{Deserialize, Serialize};

pub const MAX_PLAYERS: usize = 8;
pub const MAX_TEAMS: u8 = 4;

/// One colour per seat, spaced around the wheel.
/// Colours no country wears: each has to stand out on turf, straw, sand and rock.
pub const PLAYER_COLORS: [u32; MAX_PLAYERS] = [
    0x1a63d8, 0xc41e1a, 0xf2b705, 0x7a2bc4, 0x00a39b, 0xee6a08, 0xe8e2d0, 0xd83a8c,
];

/// Systems a match may switch off: scenarios teach with them, and a season
/// played without one shows whether it matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rules(pub u32);

impl Rules {
    pub const FOG: Rules = Rules(1);
    pub const CAMPAIGN: Rules = Rules(1 << 1);
    pub const WATER: Rules = Rules(1 << 2);
    pub const COUNCIL: Rules = Rules(1 << 3);
    pub const CALLS: Rules = Rules(1 << 4);
    pub const MOOD: Rules = Rules(1 << 5);
    pub const ALL: Rules = Rules((1 << 6) - 1);

    pub fn has(self, rule: Rules) -> bool {
        self.0 & rule.0 == rule.0
    }

    pub fn without(self, rule: Rules) -> Rules {
        Rules(self.0 & !rule.0)
    }
}

impl Default for Rules {
    fn default() -> Rules {
        Rules::ALL
    }
}

/// The single answer to who may be fought. Teams are zero-based.
pub fn hostile(team_a: u8, team_b: u8) -> bool {
    team_a != team_b
}

/// Share of a gift that arrives.
pub const TRIBUTE_PCT: i32 = 90;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_can_be_switched_off_alone() {
        let r = Rules::ALL.without(Rules::WATER);
        assert!(!r.has(Rules::WATER) && r.has(Rules::FOG) && r.has(Rules::CAMPAIGN));
    }
}
