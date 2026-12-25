//! Who the bot is and how well it sees. Character changes what it likes; skill
//! changes how soon it notices, how well it counts and how far it thinks. Neither
//! changes a rule or shows it anything a player would not see.

use crate::enums::{Difficulty, Faction, Persona};
use crate::math::Fx;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Character {
    pub name: &'static str,
    /// Chance of winning, in hundredths, below which he will not offer battle.
    pub nerve: u8,
    /// Seconds he keeps to a plan nothing has upset.
    pub patience: u64,
    /// Out of a hundred: how readily he lays a trap, feints or rides round.
    pub guile: u8,
    /// Out of a hundred: weight on coin, bread and people.
    pub thrift: u8,
    /// Out of a hundred: weight on caravans, farms and distant sites.
    pub reach: u8,
    /// Out of a hundred: how much of his stone goes into walls.
    pub stone: u8,
    /// Out of a hundred: how he takes terms and withdrawal.
    pub pride: u8,
}

pub fn character(side: Faction, persona: Persona) -> &'static Character {
    match (side, persona) {
        (Faction::Crusader, Persona::Raider) => {
            &Character { name: "Reynald", nerve: 42, patience: 45, guile: 70, thrift: 25, reach: 90, stone: 30, pride: 85 }
        }
        (Faction::Ayyubid, Persona::Raider) => {
            &Character { name: "Taqi al-Din", nerve: 46, patience: 50, guile: 90, thrift: 30, reach: 85, stone: 20, pride: 60 }
        }
        (Faction::Crusader, Persona::Besieger) => {
            &Character { name: "Conrad", nerve: 55, patience: 110, guile: 55, thrift: 50, reach: 25, stone: 80, pride: 70 }
        }
        (Faction::Ayyubid, Persona::Besieger) => {
            &Character { name: "Al-Adil", nerve: 57, patience: 120, guile: 60, thrift: 55, reach: 35, stone: 65, pride: 40 }
        }
        (Faction::Crusader, Persona::Steward) => {
            &Character { name: "Raymond", nerve: 62, patience: 100, guile: 45, thrift: 90, reach: 30, stone: 90, pride: 25 }
        }
        (Faction::Ayyubid, Persona::Steward) => {
            &Character { name: "Al-Afdal", nerve: 60, patience: 90, guile: 40, thrift: 85, reach: 35, stone: 75, pride: 30 }
        }
        (Faction::Crusader, Persona::Zealot) => {
            &Character { name: "Gerard", nerve: 36, patience: 70, guile: 15, thrift: 35, reach: 45, stone: 35, pride: 100 }
        }
        (Faction::Ayyubid, Persona::Zealot) => {
            &Character { name: "Gokbori", nerve: 38, patience: 70, guile: 35, thrift: 35, reach: 55, stone: 25, pride: 90 }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skill {
    /// Ticks between two looks at what its people report.
    pub look: u64,
    /// Ticks between two decisions of the general, and of a captain in contact.
    pub think: u64,
    pub act: u64,
    /// Most it misjudges a strength by, in hundredths.
    pub blur: u8,
    /// Turns it thinks ahead.
    pub depth: u8,
    /// Things it can keep going at once, the plan included.
    pub hands: u8,
    /// Ticks it leaves a beaten enemy in peace.
    pub mercy: u64,
    /// Seconds between two things it orders in its town.
    pub town: u64,
    /// Seconds before the City begins to count at which it sets out for it;
    /// below zero for one who has to be shown first.
    pub foresight: i32,
    /// Out of a hundred: how much of its character's guile it can carry off.
    pub craft: u8,
    /// How much of running a town it has learned: bread and yards; wells,
    /// shrines and roomier houses too; or feasts, mail and great works as well.
    pub arts: u8,
    /// Out of a hundred: how much better than its nerve asks for the odds must be
    /// before it goes and attacks.
    pub care: u8,
    /// People it wants at work for every company it raises. A beginner looks after
    /// his houses and finds out late how few soldiers he has.
    pub hands_each: i32,
    /// Whether it keeps its army together where the war is decided.
    pub gathers: bool,
}

pub fn skill(level: Difficulty) -> &'static Skill {
    match level {
        Difficulty::Easy => {
            &Skill { look: 80, think: 200, act: 48, blur: 40, depth: 1, hands: 1, mercy: 900, town: 20, foresight: -120, craft: 25, arts: 0, care: 0, hands_each: 17, gathers: false }
        }
        Difficulty::Normal => {
            &Skill { look: 40, think: 140, act: 24, blur: 20, depth: 2, hands: 2, mercy: 500, town: 8, foresight: 0, craft: 65, arts: 1, care: 6, hands_each: 13, gathers: false }
        }
        Difficulty::Hard => {
            &Skill { look: 10, think: 100, act: 8, blur: 5, depth: 3, hands: 3, mercy: 0, town: 3, foresight: 75, craft: 100, arts: 2, care: 14, hands_each: 10, gathers: true }
        }
    }
}

/// What it takes a strength to be: wrong by up to `blur`, the same way for the
/// same thing while `salt` holds, so its mistakes are steady and can be read.
pub fn misjudge(strength: Fx, blur: u8, salt: u32) -> Fx {
    let roll = crate::rng::hash2_u32(salt as i32, 0x3f1, 0xb10c) % 201;
    let off = Fx::from_num(roll as i32 - 100) / 100 * i64::from(blur) / 100;
    strength * (Fx::ONE + off)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_commanders_and_no_two_alike() {
        let mut seen = std::collections::BTreeSet::new();
        for &side in Faction::ALL {
            for &p in Persona::ALL {
                let c = character(side, p);
                assert!(seen.insert(c.name) && (30..70).contains(&c.nerve));
            }
        }
        assert_eq!(seen.len(), 8);
    }

    #[test]
    fn a_harder_bot_only_sees_sooner_and_thinks_further() {
        let [e, n, h] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard].map(skill);
        for (a, b) in [(e, n), (n, h)] {
            assert!(a.look > b.look && a.act > b.act && a.blur > b.blur && a.depth < b.depth && a.arts < b.arts);
        }
    }

    #[test]
    fn a_misjudgement_is_steady_and_bounded() {
        for salt in 0..200 {
            let v = misjudge(Fx::from_num(10), 40, salt);
            assert!((6..=14).contains(&v) && v == misjudge(Fx::from_num(10), 40, salt));
        }
    }
}
