//! Who does what in a town, how much a person carries, and what he says when he
//! has nothing to do.

use crate::companies::{CompanyKind, company_def};
use crate::enums::u8_enum;
use crate::goods::{Good, Goods};
use crate::map::NodeKind;
use crate::math::Fx;
use crate::structures::{BuildingKind, price_at, structure_def};
use serde::{Deserialize, Serialize};

u8_enum!(Calling { Farming = 0, Wood = 1, Rock = 2, Craft = 3, Building = 4 } default Farming);

pub const CALLINGS: usize = Calling::ALL.len();
/// Shares of the labour board before anybody touches it.
pub const LABOUR_START: [u8; CALLINGS] = [3, 3, 2, 2, 2];

/// Tiles a second on plain ground.
pub const SETTLER_SPEED: Fx = crate::fx!("2.2");
/// A cart between two buildings carries more than a back from the woods.
pub const CART: i32 = 20;
pub const NODE_HANDS: u8 = 2;
pub const SHOP_HANDS: u8 = 2;
/// Builders who find elbow room at a house, a hall, and a work for the whole town.
const SITE_HANDS: u8 = 4;
const HALL_HANDS: u8 = 8;
const GREAT_HANDS: u8 = 12;
/// Merchants and porters at one market.
pub const MARKET_HANDS: u8 = 4;

/// People a workshop has places for.
pub fn shop_hands(kind: BuildingKind) -> u8 {
    match kind {
        BuildingKind::Market => MARKET_HANDS,
        BuildingKind::Fishery => crate::fishing::BOATS,
        _ => SHOP_HANDS,
    }
}
/// Turns of work a workshop keeps material for, and finished loads it may stack.
pub const SHOP_TURNS: i32 = 3;
pub const SHOP_STACK: i32 = 40;
/// Deposits this near a store are worth walking to.
pub const GATHER_REACH: Fx = crate::fx!("45");
/// One townsman enlists for this many men of a company; the rest are retainers.
pub const MEN_PER_RECRUIT: i32 = 4;
/// A town never enlists its last hands.
pub const LAST_HANDS: i32 = 4;

/// How many of `people` each calling should have, by largest remainder. Ties go
/// to the earlier calling, so every peer agrees.
pub fn quotas(shares: [u8; CALLINGS], people: i32) -> [i32; CALLINGS] {
    let total: i32 = shares.iter().map(|&s| i32::from(s)).sum();
    if total == 0 || people <= 0 {
        return [0; CALLINGS];
    }
    let mut out = shares.map(|s| i32::from(s) * people / total);
    let mut order = [0, 1, 2, 3, 4];
    order.sort_by_key(|&i| (-(i32::from(shares[i]) * people % total), i));
    let short = people - out.iter().sum::<i32>();
    for &i in order.iter().take(short as usize) {
        out[i] += 1;
    }
    out
}

/// The same shares where each calling has only so many places. Whoever finds no
/// place in his own calling is offered to the others, never to one the player
/// has set to nothing. Sites come and go, and are wanted soon: while there is
/// something to raise, twice the usual share goes to it.
pub fn placed(mut shares: [u8; CALLINGS], room: [i32; CALLINGS], people: i32) -> [i32; CALLINGS] {
    let mut out = [0; CALLINGS];
    shares[Calling::Building as usize] *= 2;
    for _ in 0..CALLINGS {
        let left = people - out.iter().sum::<i32>();
        for i in 0..CALLINGS {
            if out[i] >= room[i] {
                shares[i] = 0;
            }
        }
        if left <= 0 || shares == [0; CALLINGS] {
            break;
        }
        let more = quotas(shares, left);
        for i in 0..CALLINGS {
            out[i] = (out[i] + more[i]).min(room[i]);
        }
    }
    out
}

pub fn calling_at(kind: BuildingKind) -> Calling {
    match kind {
        BuildingKind::Farm | BuildingKind::Orchard | BuildingKind::Fishery => Calling::Farming,
        _ => Calling::Craft,
    }
}

pub fn calling_for(kind: NodeKind) -> Calling {
    match kind {
        NodeKind::Timber => Calling::Wood,
        NodeKind::Stone | NodeKind::Iron | NodeKind::Gold => Calling::Rock,
        NodeKind::Herd | NodeKind::Fish => Calling::Farming,
        NodeKind::Pitch => Calling::Craft,
    }
}

/// One trip to a deposit: what comes home, how much, and seconds of work for it.
pub fn haul(kind: NodeKind) -> (Good, i32, Fx) {
    match kind {
        NodeKind::Timber => (Good::Wood, 6, crate::fx!("9")),
        NodeKind::Stone => (Good::Stone, 5, crate::fx!("10")),
        NodeKind::Iron => (Good::Iron, 4, crate::fx!("10")),
        NodeKind::Gold => (Good::Gold, 3, crate::fx!("10")),
        NodeKind::Herd => (Good::Food, 6, crate::fx!("12")),
        NodeKind::Fish => (Good::Food, crate::fishing::FULL_NET, crate::fishing::NET_SECS),
        NodeKind::Pitch => (Good::Pitch, 4, crate::fx!("12")),
    }
}

/// Room one standing store adds for each good. Coin takes no room.
pub fn room_in(kind: BuildingKind, level: u8) -> i32 {
    match kind {
        BuildingKind::Keep => 300 + 100 * i32::from(level),
        BuildingKind::Store => 300 * i32::from(level.max(1)),
        BuildingKind::Harbour | BuildingKind::Camp => 150,
        _ => 0,
    }
}

/// People a standing house gives room to. The second storey is of stone.
pub fn beds(kind: BuildingKind, level: u8) -> i32 {
    let more = if kind == BuildingKind::House { 4 * (i32::from(level) - 1) } else { 0 };
    structure_def(kind).houses + more
}

/// Goods and one builder's seconds for raising a piece from nothing to `level`.
pub fn work_of(kind: BuildingKind, level: u8) -> (Goods, Fx) {
    let level_up = Fx::from_num(1 + 3 * i32::from(level.max(1))) / 4;
    (price_at(kind, level), structure_def(kind).labour * level_up)
}

/// Builders who can work at one site together.
pub fn elbow_room(kind: BuildingKind) -> u8 {
    let def = structure_def(kind);
    match kind {
        BuildingKind::GreatWork => GREAT_HANDS,
        // A plot is wide and the byre on it small.
        BuildingKind::Farm | BuildingKind::Orchard => SITE_HANDS,
        _ if def.pen == crate::structures::Pen::Line => 1,
        _ if def.size.0 > 2 => HALL_HANDS,
        _ => SITE_HANDS,
    }
}

/// Goods and labour for lifting a standing piece to `level`.
pub fn work_to_raise(kind: BuildingKind, level: u8) -> (Goods, Fx) {
    match (kind, level) {
        (BuildingKind::House, _) => (Goods::of(&[(Good::Wood, 20), (Good::Stone, 30)]), crate::fx!("24")),
        (BuildingKind::Store, _) => (Goods::of(&[(Good::Wood, 40), (Good::Stone, 60)]), crate::fx!("40")),
        (BuildingKind::Smithy, _) => (Goods::of(&[(Good::Stone, 80), (Good::Iron, 40), (Good::Gold, 60)]), crate::fx!("60")),
        (BuildingKind::Barracks, _) => {
            (Goods::of(&[(Good::Wood, 250), (Good::Stone, 300), (Good::Gold, 200), (Good::Iron, 40)]), crate::fx!("180"))
        }
        (BuildingKind::GreatWork, 2) => {
            (Goods::of(&[(Good::Wood, 200), (Good::Stone, 400), (Good::Gold, 200)]), crate::fx!("900"))
        }
        (BuildingKind::GreatWork, _) => {
            (Goods::of(&[(Good::Stone, 400), (Good::Iron, 100), (Good::Gold, 400)]), crate::fx!("1200"))
        }
        (BuildingKind::Keep, 2) => (Goods::of(&[(Good::Wood, 200), (Good::Stone, 200)]), crate::fx!("120")),
        (BuildingKind::Keep, _) => (Goods::of(&[(Good::Stone, 300), (Good::Gold, 150)]), crate::fx!("180")),
        _ => {
            let ((new, secs), (old, spent)) = (work_of(kind, level), work_of(kind, level - 1));
            let mut more = new;
            for (n, o) in more.0.iter_mut().zip(old.0) {
                *n -= o;
            }
            (more, secs - spent)
        }
    }
}

/// Townsmen who must come to the hall before this many men have walked out.
pub fn recruits_for(kind: CompanyKind, men: i32) -> i32 {
    let def = company_def(kind);
    if def.men == 1 {
        return men;
    }
    // The rest are kin, squires and clients. A company of many light men asks no
    // more of the town than one of few heavy ones; levies are the townsmen.
    let full = i32::from(def.men);
    let counted = Fx::from_num(full).min(if kind == CompanyKind::Levy { Fx::from_num(full) } else { def.weight * 12 });
    let whole: i32 = (counted / i64::from(MEN_PER_RECRUIT)).round().to_num();
    (men * whole + full - 1) / full
}

/// Why a person stands still, or a building does. Everybody at rest has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wait {
    /// Every place his calling offers is taken.
    NoPlace,
    NoDeposit(NodeKind),
    /// There is some, but walls, water or cliffs make it no walk to take.
    CutOff(NodeKind),
    /// The town is short of this many more.
    Needs(Good, i32),
    /// The stores hold all they can of it.
    Full(Good),
    /// What this workshop makes is of no use until one of these stands.
    NeedsWorks(BuildingKind),
    /// Nothing lies in such plenty that a merchant should have it.
    NoSurplus,
    NoStore,
    NoWay,
    Halted,
    /// A workshop, field or site with nobody at it.
    NoHands,
    /// A hall short of townsmen.
    NeedsPeople(i32),
    Enemy,
}

impl std::fmt::Display for Wait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let low = |v: &dyn std::fmt::Debug| format!("{v:?}").to_lowercase();
        match self {
            Wait::NoPlace => write!(f, "No work left in the callings you allow"),
            Wait::NoDeposit(kind) => write!(f, "No {} within reach of a store", low(kind)),
            Wait::CutOff(kind) => write!(f, "The way to the {} is shut or too long", low(kind)),
            Wait::Needs(good, n) => write!(f, "Waiting for {n} {}", low(good)),
            Wait::Full(good) => write!(f, "The stores are full of {}", low(good)),
            Wait::NeedsWorks(kind) => write!(f, "Of no use without a {}", structure_def(*kind).label),
            Wait::NoSurplus => write!(f, "Nothing to spare for the merchants"),
            Wait::NoStore => write!(f, "No store to carry it to"),
            Wait::NoWay => write!(f, "No way to get there"),
            Wait::Halted => write!(f, "The work is halted"),
            Wait::NoHands => write!(f, "Nobody is working here"),
            Wait::NeedsPeople(n) => write!(f, "Waiting for {n} townsmen to enlist"),
            Wait::Enemy => write!(f, "The enemy is too close"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structures::Pen;

    #[test]
    fn quotas_place_everyone_and_respect_a_zero() {
        for people in 0..60 {
            assert_eq!(quotas(LABOUR_START, people).iter().sum::<i32>(), people);
            assert_eq!(quotas([1, 0, 1, 0, 3], people)[1], 0);
        }
        assert_eq!(quotas([0; CALLINGS], 9), [0; CALLINGS]);
    }

    #[test]
    fn nobody_is_left_over_while_any_allowed_calling_has_a_place() {
        for people in 0..50 {
            for room in [[3, 40, 4, 0, 1], [0, 2, 0, 0, 0], [60; 5], [9, 0, 0, 2, 0], [0; 5]] {
                for shares in [LABOUR_START, [1, 0, 5, 0, 1], [0, 0, 0, 7, 0]] {
                    let got = placed(shares, room, people);
                    let open: i32 = (0..CALLINGS).filter(|&i| shares[i] > 0).map(|i| room[i]).sum();
                    assert_eq!(got.iter().sum::<i32>(), people.min(open), "{shares:?} {room:?} {people}");
                    assert!((0..CALLINGS).all(|i| got[i] <= room[i] && (shares[i] > 0 || got[i] == 0)));
                }
            }
        }
    }

    #[test]
    fn a_bare_keep_can_hold_the_price_of_anything() {
        let room = room_in(BuildingKind::Keep, 1);
        let fits = |g: Goods| Good::ALL.iter().all(|&good| good == Good::Gold || g.get(good) <= room);
        for &kind in BuildingKind::ALL {
            for level in 1..=structure_def(kind).levels {
                // Only a line is ever drawn at a higher level from the start.
                let drawn = level == 1 || structure_def(kind).pen == Pen::Line;
                assert!(!drawn || fits(work_of(kind, level).0), "{kind:?} {level}");
                assert!(level == 1 || fits(work_to_raise(kind, level).0), "{kind:?} to {level}");
            }
        }
        for &kind in CompanyKind::ALL {
            assert!(fits(company_def(kind).price), "{kind:?}");
        }
    }

    #[test]
    fn the_same_strength_takes_the_same_people_from_either_town() {
        let whole = |kind| recruits_for(kind, i32::from(company_def(kind).men));
        assert_eq!(whole(CompanyKind::Levy), 4);
        let foot = [(CompanyKind::Sergeants, 3), (CompanyKind::Crossbows, 3), (CompanyKind::SpearGuard, 2), (CompanyKind::Archers, 3)];
        let horse = [(CompanyKind::Turcopoles, 2), (CompanyKind::Turkmens, 2), (CompanyKind::Knights, 2), (CompanyKind::Mamluks, 2)];
        for (kind, people) in foot.into_iter().chain(horse) {
            assert_eq!(whole(kind), people, "{kind:?}");
        }
    }
}
