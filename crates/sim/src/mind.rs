//! What a bot believes, wants and intends. These are the words every layer of
//! the bot, the after-battle page and devctl share.

use crate::companies::CompanyKind;
use crate::enums::u8_enum;
use crate::map::Tile;
use crate::math::{Fx, V2};
use serde::{Deserialize, Serialize};

pub const PLAN_STEPS: usize = 8;
pub const SIGHTINGS: usize = 128;
pub const JOURNAL: usize = 64;
/// Ticks for confidence in something unseen to halve.
pub const DOUBT_TICKS: u64 = 1200;

/// The last a bot saw of something that is not its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sighting {
    pub id: u64,
    pub owner: u64,
    pub what: Seen,
    pub at: V2,
    pub tick: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Seen {
    Company { kind: CompanyKind, men: u8 },
    Building { kind: crate::structures::BuildingKind, hp: i32 },
    Commander,
    Caravan,
}

impl Sighting {
    /// From one when fresh, halving with every `DOUBT_TICKS`.
    pub fn confidence(&self, now: u64) -> Fx {
        let age = now.saturating_sub(self.tick);
        let halvings = age / DOUBT_TICKS;
        if halvings >= 16 {
            return Fx::ONE / 65_536;
        }
        let part = Fx::from_num(age % DOUBT_TICKS) / Fx::from_num(DOUBT_TICKS);
        let whole = Fx::ONE / Fx::from_num(1u32 << halvings);
        whole * (Fx::ONE - part / 2)
    }

    /// How far it may have gone since.
    pub fn drift(&self, now: u64) -> Fx {
        match self.what {
            Seen::Company { kind, .. } => {
                let secs = Fx::from_num(now.saturating_sub(self.tick).min(24_000)) / 20;
                crate::companies::company_def(kind).speed * secs
            }
            _ => Fx::ZERO,
        }
    }
}

u8_enum!(Goal {
    Settle = 0, Fortify = 1, Learn = 2, Claim = 3, Raid = 4, Meet = 5, Besiege = 6, Relieve = 7,
    Recover = 8,
} default Settle);

u8_enum!(Method {
    Direct = 0, FeintAndBreach = 1, Starve = 2, Escalade = 3, Mask = 4, Ambush = 5, Flank = 6,
    Ring = 7, Bastion = 8,
} default Direct);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Scout { at: Tile },
    Muster { at: Tile, strength: u8 },
    Move { to: Tile },
    Pitch { at: Tile },
    Feint { at: Tile },
    Breach { target: u64 },
    Storm { target: u64 },
    Hold { at: Tile },
    Raise { kind: CompanyKind },
    Draw { from: Tile, to: Tile },
    Offer { target: u64 },
    Withdraw,
}

/// How a step is judged, so a plan can fail for a stated cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Test {
    Arrived,
    Seen { at: Tile },
    /// At least this many enemy companies came near.
    Drawn { at: Tile, companies: u8 },
    Fallen { target: u64 },
    OddsAbove { pct: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedStep {
    pub step: Step,
    pub test: Test,
    pub deadline: u64,
}

/// Why. Every variant can be put into one spoken line and points at evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    Undefended { subject: u64, seen: u64 },
    Outnumbered { ours: u8, theirs: u8 },
    Stronger { ours: u8, theirs: u8 },
    Thirsty,
    Hungry,
    BlindSince { at: Tile, tick: u64 },
    CameThisWayBefore { at: Tile },
    AllyAsked { player: u64 },
    CauseRunningOut,
    StepFailed { step: Step },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub goal: Goal,
    pub method: Method,
    pub subject: u64,
    pub reason: Reason,
    pub steps: Vec<PlannedStep>,
    pub at: u8,
    pub made: u64,
}

/// A decision worth telling the player about after the battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thought {
    pub tick: u64,
    pub goal: Goal,
    pub method: Method,
    pub reason: Reason,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_sighting_is_doubted_and_may_have_moved() {
        let s = Sighting {
            id: 1,
            owner: 2,
            what: Seen::Company { kind: CompanyKind::Knights, men: 8 },
            at: V2::ZERO,
            tick: 100,
        };
        assert_eq!(s.confidence(100), Fx::ONE);
        assert_eq!(s.confidence(100 + DOUBT_TICKS), crate::fx!("0.5"));
        let mut last = Fx::MAX;
        for age in (0..40_000).step_by(300) {
            let c = s.confidence(100 + age);
            assert!(c <= last && c > Fx::ZERO);
            last = c;
        }
        assert!(s.drift(300) > s.drift(200));
    }
}
