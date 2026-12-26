use crate::rows::Rows;
use bevy_ecs::prelude::*;
use crate::TICKS_PER_SECOND;
use saladin_sim::cause::{CAUSE_START, TOLLS};
use saladin_sim::labour::{CALLINGS, LABOUR_START};
use saladin_sim::mind::{Plan, Sighting, Thought, Wits};
use saladin_sim::mood::{DISHES, DISH_SECS, Dish, MOOD_START};
use saladin_sim::market;
use saladin_sim::{Call, Choice, Faction, Goods, Moment, Ration, Tax};
use serde::{Deserialize, Serialize};

pub(super) fn rows(r: &mut Rows) {
    r.component::<Realm>();
    r.component::<Treasury>();
    r.component::<Policy>();
    r.component::<Mood>();
    r.component::<Prices>();
    r.component::<Table>();
    r.component::<Feast>();
    r.component::<Famine>();
    r.component::<Cause>();
    r.component::<Council>();
    r.component::<Tally>();
    r.component::<Mind>();
}

/// One player's side of the match. Its `GameId` is the player's id.
#[derive(Component, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[require(Policy, Mood, Prices, Table, Feast, Famine, Cause, Council, Tally)]
pub struct Realm {
    pub name: String,
    pub faction: Faction,
    pub team: u8,
    pub colour: u8,
    pub control: crate::Control,
    /// A bot is minding it while its player is away.
    pub stewarded: bool,
    /// What its player has handed to others while he is here.
    pub deputies: Deputies,
    pub fallen_at: Option<u64>,
    /// Companies raised so far, for numbering.
    pub roll: u16,
}

impl Realm {
    /// Whether a bot should think for it.
    pub fn minded(&self) -> bool {
        self.fallen_at.is_none() && (self.wholly() || self.deputies.any())
    }

    /// Whether a bot decides everything, the war included.
    pub fn wholly(&self) -> bool {
        self.stewarded || self.control != crate::Control::Human
    }

    /// What of it a bot decides, and whether that is all of it.
    pub fn duties(&self) -> (bool, Deputies) {
        let whole = self.wholly();
        (whole, if whole { Deputies { town: true, muster: true, battle: true, watch: true } } else { self.deputies })
    }
}

/// Parts of a realm that a bot runs by the orders of the player who rules it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deputies {
    /// Labour, building, walls, rations, tax and trade.
    pub town: bool,
    /// What is raised, and where it is raised.
    pub muster: bool,
    /// Companies that are face to face with the enemy.
    pub battle: bool,
    /// Idle companies near the Keep, when an enemy comes to it.
    pub watch: bool,
}

impl Deputies {
    pub fn any(self) -> bool {
        self.town || self.muster || self.battle || self.watch
    }
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Treasury(pub Goods);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub labour: [u8; CALLINGS],
    pub ration: Ration,
    pub tax: Tax,
    /// Everyone to the Keep.
    pub alarm: bool,
}

impl Default for Policy {
    fn default() -> Policy {
        Policy { labour: LABOUR_START, ration: Ration::Full, tax: Tax::Light, alarm: false }
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mood(pub i32);

impl Default for Mood {
    fn default() -> Mood {
        Mood(MOOD_START)
    }
}

/// The tick the last feast ends.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feast(pub u64);

/// Seconds the town has gone without bread, paid back twice as fast once it eats.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Famine(pub i32);

/// The tick each dish last came in, or 0 for one the town has never had.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table(pub [u64; DISHES]);

impl Table {
    pub fn has(&self, dish: Dish, tick: u64) -> bool {
        let last = self.0[dish as usize];
        last > 0 && tick < last + DISH_SECS * TICKS_PER_SECOND
    }

    pub fn dishes(&self, tick: u64) -> i32 {
        Dish::ALL.iter().filter(|&&d| self.has(d, tick)).count() as i32
    }
}

/// What the merchants who come to this realm ask and pay.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prices(pub market::Prices);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub calls: [Call; 3],
    pub until: u64,
}

#[derive(Component, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    /// In tenths.
    pub left: i32,
    pub offer: Option<Offer>,
    /// Chosen but not yet come into effect.
    pub answered: Option<Call>,
    /// Calls answered, each with what is left of it: the tick it ends or
    /// arrives, gold still owed, or companies still free.
    pub taken: Vec<(Call, u64)>,
    /// Last tick he held the City.
    pub city_at: u64,
    /// Tick a host came to lie before his Keep, or zero.
    pub besieged: u64,
    /// His hold on the City has been hailed.
    pub hailed: bool,
    /// Lost so far to each `Toll`, in tenths.
    pub tolls: [i32; TOLLS],
}

impl Cause {
    /// Whether an enemy has him shut up in his castle.
    pub fn beset(&self, tick: u64) -> bool {
        self.besieged != 0 && tick >= self.besieged + saladin_sim::cause::BESET_AFTER
    }
}

impl Default for Cause {
    fn default() -> Cause {
        Cause { left: CAUSE_START, offer: None, answered: None, taken: Vec::new(), city_at: 0, besieged: 0, hailed: false, tolls: [0; TOLLS] }
    }
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Council {
    pub open: Option<Moment>,
    pub made: Vec<(Moment, Choice)>,
}

impl Council {
    pub fn chose(&self, moment: Moment, choice: Choice) -> bool {
        self.made.contains(&(moment, choice))
    }
}

/// Totals for the page after the battle.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub raised: u32,
    pub lost: u32,
    pub slain: u32,
    /// Companies that left the field for good, and times the commander was taken.
    pub shattered: u32,
    pub captured: u32,
    pub built: u32,
    pub gathered: u64,
}

/// What a bot remembers, wants and has decided. On a realm only while a bot
/// thinks for it.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mind {
    pub sightings: Vec<Sighting>,
    pub plan: Option<Plan>,
    pub journal: Vec<Thought>,
    pub wits: Wits,
}
