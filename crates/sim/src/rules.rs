use serde::{Deserialize, Serialize};

pub const MAX_PLAYERS: usize = 8;
pub const MAX_TEAMS: u8 = 4;

/// One colour per seat, spaced around the wheel.
pub const PLAYER_COLORS: [u32; MAX_PLAYERS] = [
    0x2e7d32, 0xb71c1c, 0x1565c0, 0x6a1b9a, 0xef6c00, 0x00838f, 0xf9a825, 0xad1457,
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
