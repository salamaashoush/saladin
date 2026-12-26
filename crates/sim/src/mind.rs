//! What a bot believes, wants and intends. These are the words every layer of
//! the bot, the after-battle page and devctl share.

use crate::companies::CompanyKind;
use crate::enums::{Persona, u8_enum};
use crate::goods::Good;
use crate::planner::castle::Line;
use crate::map::{SiteKind, Tile};
use crate::math::{Fx, V2};
use serde::{Deserialize, Serialize};

pub const PLAN_STEPS: usize = 8;
pub const SIGHTINGS: usize = 96;
pub const JOURNAL: usize = 80;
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
    /// Tiles it covered in a second when last watched, for guessing where next.
    pub going: V2,
    /// Somebody looked where it stood and it was not there.
    pub lost: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Seen {
    Company { kind: CompanyKind, men: u8 },
    Building { kind: crate::structures::BuildingKind, hp: i32 },
    Commander,
    Caravan,
}

impl Sighting {
    /// From one when fresh, halving with every `DOUBT_TICKS`, and halved at once
    /// when it was looked for in vain.
    pub fn confidence(&self, now: u64) -> Fx {
        let age = now.saturating_sub(self.tick) + if self.lost { DOUBT_TICKS } else { 0 };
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
    /// Undermine a wall by hand.
    Sap = 9,
    /// Stand on chosen ground and let him come.
    Stand = 10,
} default Direct);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Look at a place and come back.
    Scout { at: Tile },
    /// Gather until this many companies stand there.
    Muster { at: Tile, strength: u8 },
    /// March as one body.
    Move { to: Tile },
    /// Plant a camp.
    Pitch { at: Tile },
    /// Horse makes a noise here to draw him off, and never commits.
    Feint { at: Tile },
    /// Ride round to his flank before the line closes.
    Turn { at: Tile },
    /// Lie hidden until he is in reach.
    Lurk { at: Tile, watch: Tile },
    /// Bring down this piece.
    Breach { target: u64 },
    /// Go in and take the place itself.
    Storm { target: u64 },
    /// Fight whatever stands here.
    Strike { at: Tile },
    Hold { at: Tile },
    Raise { kind: CompanyKind },
    Draw { from: Tile, to: Tile },
    Offer { target: u64 },
    /// Halt at water until the men have drunk.
    Drink { at: Tile },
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
    Taken { site: u64 },
    OddsAbove { pct: u8 },
    /// The enemy that was here is beaten or gone.
    Cleared { at: Tile },
    /// No other test than time.
    Elapsed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedStep {
    pub step: Step,
    pub test: Test,
    /// Ticks it may take from the moment it begins.
    pub patience: u64,
}

/// Something named in a reason: where it is, whose, and what.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spot {
    #[default]
    Field,
    Site(SiteKind),
    Seat,
    Camp,
    /// The narrow place on a road.
    Pass,
    Ford,
    Home,
}

/// Why. Every variant can be put into one spoken line and points at evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    Undefended { subject: u64, seen: u64 },
    Outnumbered { ours: u8, theirs: u8 },
    Stronger { ours: u8, theirs: u8 },
    /// His companies are too far apart to help each other.
    Divided { near: u8, far: u8 },
    /// He is far from this place and cannot come back in time.
    Away { secs: u16 },
    WeakGate,
    WeakWall,
    NoWall,
    TooStrong,
    Thirsty,
    Hungry,
    BlindSince { at: Tile, tick: u64 },
    CameThisWayBefore { at: Tile },
    AllyAsked { player: u64 },
    AllyPressed { player: u64 },
    HomeThreatened { theirs: u8 },
    CauseRunningOut,
    /// He holds the City and wears us down.
    CityBleeds,
    /// Whoever holds the City wears the others down, and it is free to take.
    CityOpen,
    /// A better road for coin, bread or men.
    Riches,
    WaterOnTheWay,
    NarrowGround { width: u8 },
    Bait,
    Weary { lost: u8 },
    /// It holds the City and need only keep it.
    CityOurs,
    Growing,
    /// Something else promises more.
    Better,
    StepFailed { step: Step },
    /// His ships would sink ours on the way over.
    SeaHeld,
}

/// What would change its mind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Doubt {
    /// Our chance at the goal falls below this many in a hundred.
    OddsBelow { pct: u8 },
    /// More than this many companies come near home.
    HomeUnder { companies: u8 },
    /// The men are this thirsty.
    ThirstOver { thirst: u8 },
    /// What we set out for is no longer worth it: gone, taken, or ours.
    Pointless,
    /// It takes longer than this tick.
    After { tick: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub goal: Goal,
    pub method: Method,
    pub subject: u64,
    /// Whom it is aimed at, or zero.
    pub against: u64,
    pub spot: Spot,
    pub place: Tile,
    pub reason: Reason,
    pub doubts: Vec<Doubt>,
    pub steps: Vec<PlannedStep>,
    pub at: u8,
    pub made: u64,
    /// When the present step began.
    pub since: u64,
    /// Chance of success it was made with, in hundredths.
    pub hope: u8,
    /// Worth of the line it was chosen for, to be beaten by a change of mind.
    pub worth: Fx,
}

impl Plan {
    pub fn step(&self) -> Option<&PlannedStep> {
        self.steps.get(usize::from(self.at))
    }
}

u8_enum!(Turn {
    Began = 0,
    /// A step was done and the next one started.
    Went = 1,
    Won = 2,
    Failed = 3,
    /// Given up before it failed.
    Dropped = 4,
    Noted = 5,
} default Began);

/// A decision worth telling the player about after the battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thought {
    pub tick: u64,
    pub goal: Goal,
    pub method: Method,
    pub reason: Reason,
    pub turn: Turn,
    pub spot: Spot,
    pub place: Tile,
    pub against: u64,
    pub hope: u8,
}

/// What a bot thinks of one player it fights.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rival {
    pub player: u64,
    /// Where it believes his seat to be.
    pub seat: Tile,
    /// It has seen his Keep with its own eyes, and when it last looked there.
    pub sure: bool,
    pub seen: u64,
    /// Strength it has seen fall or knows of, for doubting what it has not seen.
    pub slain: Fx,
    /// Where he came from last time.
    pub came_by: Option<Tile>,
}

/// What a bot last knew of a place worth holding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holding {
    pub site: u64,
    pub kind: SiteKind,
    pub at: Tile,
    pub owner: u64,
    /// Last look, or zero.
    pub seen: u64,
}

u8_enum!(Post {
    /// Kept at home, ready.
    Reserve = 0,
    /// Marches with the plan.
    Host = 1,
    Scout = 2,
    /// Takes or holds a site.
    Site = 3,
    Raid = 4,
    /// Screens and feints for the host.
    Screen = 5,
    /// Mends and refills at a store.
    Refit = 6,
    /// Holds the City.
    Wall = 7,
    /// Sent against a few of them near home while the host goes on.
    Guard = 8,
    /// Shoots down from the walls at home.
    Parapet = 9,
    /// Digs to meet whoever digs under the walls.
    Countermine = 10,
    /// Goes out by the sally port at the engines before the walls, and home.
    Sally = 11,
} default Reserve);

/// Where a company belongs in the present scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Duty {
    pub company: u64,
    pub post: Post,
    pub at: V2,
    pub subject: u64,
    pub since: u64,
    /// When the captain last had a word for it.
    pub led: u64,
    /// Where it was found standing, and for how many looks in a row.
    pub stood: (V2, u8),
}

/// A way of doing something that failed, so that it is not tried again at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lesson {
    pub goal: Goal,
    pub method: Method,
    pub place: Tile,
    pub tick: u64,
}

u8_enum!(Want { Attack = 0, Help = 1, Look = 2, Need = 3 } default Look);

/// Something an ally asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub player: u64,
    pub want: Want,
    pub good: Option<Good>,
    pub at: V2,
    pub tick: u64,
    pub answered: bool,
}

/// The lie of its town, decided once and built out over the match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TownPlan {
    /// Quarter turn the high street runs out from the Keep; also the way the
    /// main gate looks.
    pub front: u8,
    pub laid: bool,
    /// The Keep it was drawn round.
    pub keep: Option<Tile>,
    /// The wall round the town, empty where the ground allows none, and a second
    /// one close about the Keep.
    pub line: Line,
    pub inner: Line,
    /// Stretches of wall already asked for.
    pub drawn: u32,
    /// The stretch asked for last and how often in a row, and those given up
    /// because the ground would not take them.
    pub asked: Option<(Tile, u8)>,
    pub snags: Vec<Tile>,
    /// Kinds that found no place, and when to look again.
    pub refused: Vec<(u8, u64)>,
    pub road: u8,
}

/// Working memory beside the sightings and the plan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wits {
    pub persona: Persona,
    pub looked: u64,
    pub rivals: Vec<Rival>,
    pub holdings: Vec<Holding>,
    pub duties: Vec<Duty>,
    pub lessons: Vec<Lesson>,
    pub asks: Vec<Ask>,
    pub town: TownPlan,
    /// No new offensive before this tick.
    pub rest_until: u64,
    /// Something was seen that the plan did not reckon with.
    pub surprised: bool,
    /// Last fighting it saw, and last word it sent its allies.
    pub fought: u64,
    pub spoke: u64,
    /// Strength it led when the plan was made.
    pub set_out: Fx,
    /// Companies of his it reckoned with near home at its last look.
    pub near: Fx,
    /// When it last traded, gave, or raised a levy.
    pub traded: u64,
    pub gave: u64,
    pub levied: u64,
    /// When the bell was last rung to call the people in.
    pub rung: u64,
    pub scouted: u64,
    /// Corner of the road the host is gathering at now.
    pub leg: Option<Tile>,
    /// The place it gave up for a better one last, and when.
    pub left: Option<(Tile, u64)>,
    /// Tick it last weighed the whole war.
    pub thought: u64,
    /// The place its scouts are to look at before any other.
    pub question: Option<Tile>,
    pub passages: Vec<Passage>,
}

/// A crossing its ships are working: from which land to which, the shore and the
/// ship's place on either side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Passage {
    pub from: u16,
    pub to: u16,
    pub quay: Tile,
    pub berth: Tile,
    pub off: Tile,
    pub beach: Tile,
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
            going: V2::ZERO,
            lost: false,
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
        assert!(Sighting { lost: true, ..s }.confidence(100) < Fx::ONE);
    }
}
