//! Walking on, under and through what people built. Two layers share one grid:
//! the ground, and the walkway along the top of walls, joined only at a climb.
//!
//! What a mover or a fighter needs to know about a castle is asked of
//! `Works` in the protocol crate, which knows where each piece stands:
//! `may_stand`, `may_step`, `pace`, `vantage`, `in_touch`. This file holds the
//! rules those answers are made of.

use crate::enums::u8_enum;
use crate::math::Fx;
use crate::structures::{BuildingKind, Footing, GateStance, structure_def};

u8_enum!(Layer { Ground = 0, Walkway = 1 } default Ground);

/// A built tile as one side meets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Work {
    pub footing: Footing,
    /// The mover's own side built it.
    pub friendly: bool,
    /// Gates only: standing open at this moment.
    pub open: bool,
}

/// Whether a man may stand on this layer of a tile. `None` is bare ground.
pub fn may_stand(work: Option<Work>, layer: Layer, engine: bool) -> bool {
    match (layer, work.map(|w| w.footing)) {
        (Layer::Ground, None | Some(Footing::Open)) => true,
        (Layer::Ground, Some(Footing::Trench)) => !engine,
        (Layer::Ground, Some(Footing::Gate(_))) => work.is_some_and(|w| w.open),
        (Layer::Ground, Some(_)) => false,
        (Layer::Walkway, Some(Footing::Walkway(_) | Footing::Climb(_) | Footing::Gate(_))) => !engine,
        (Layer::Walkway, _) => false,
    }
}

/// An automatic gate stands open while friends are near and no enemy is.
pub fn gate_open(stance: GateStance, friend_near: bool, enemy_near: bool) -> bool {
    match stance {
        GateStance::Open => true,
        GateStance::Shut => false,
        GateStance::Auto => friend_near && !enemy_near,
    }
}

/// Where the foot of a stair lies, by its quarter turns.
pub const STAIR_FOOT: [(i32, i32); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];

/// How high the walkway of a piece runs, in men; zero when it has none.
pub fn height(kind: BuildingKind, level: u8) -> u8 {
    match structure_def(kind).footing {
        Footing::Walkway(h) => h + level.saturating_sub(1),
        Footing::Climb(h) | Footing::Gate(h) => h,
        Footing::Open | Footing::Solid | Footing::Trench => 0,
    }
}

/// Seconds four men take to cut a ladder, carry it up and set it.
pub const LADDER_SECS: Fx = crate::fx!("120");

/// Ladders reach a low wall and nothing taller. Towers are all taller.
pub fn ladders_reach(kind: BuildingKind, level: u8) -> bool {
    matches!(kind, BuildingKind::Wall) && height(kind, level) == 1
}

/// What a place gives the man who fights from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vantage {
    pub height: u8,
    /// Added to the reach of missile troops.
    pub range: Fx,
    /// Share of missile damage that never reaches him.
    pub cover: Fx,
}

impl Vantage {
    pub const FLAT: Vantage = Vantage { height: 0, range: Fx::ZERO, cover: Fx::ZERO };
    /// Broken stone hides a man but lifts him nowhere.
    pub const RUBBLE: Vantage = Vantage { height: 0, range: Fx::ZERO, cover: crate::fx!("0.25") };
}

pub fn vantage(kind: BuildingKind, level: u8) -> Vantage {
    let height = height(kind, level);
    if height == 0 {
        return Vantage::FLAT;
    }
    let taller = if kind == BuildingKind::Wall { i32::from(level.saturating_sub(1)) } else { 0 };
    let cover = match kind {
        BuildingKind::Stair => Fx::ZERO,
        BuildingKind::Tower | BuildingKind::GreatTower => crate::fx!("0.65"),
        _ => crate::fx!("0.6"),
    };
    Vantage { height, range: structure_def(kind).height_range + Fx::from_num(taller), cover }
}

/// How near the foot of a wall the men on top must lean out to shoot.
pub const DEAD_GROUND: Fx = crate::fx!("2.7");

/// Share of missile damage that ground spares a man from bows on this piece.
/// Towers stand forward of the wall and sweep its foot, which is what they are for.
pub fn dead_ground(shooter_on: BuildingKind, gap: Fx) -> Fx {
    let flat = matches!(shooter_on, BuildingKind::Wall | BuildingKind::Gatehouse | BuildingKind::Stair);
    if flat && gap <= DEAD_GROUND { crate::fx!("0.6") } else { Fx::ZERO }
}

/// Share of his speed a man keeps crossing broken stone, a ditch, stakes, or
/// going up and down.
pub const RUBBLE_PACE: Fx = crate::fx!("0.35");
pub const DITCH_PACE: Fx = crate::fx!("0.25");
pub const STAKES_PACE: Fx = crate::fx!("0.5");
pub const CLIMB_PACE: Fx = crate::fx!("0.5");
/// Bent double, in single file and in the dark.
pub const PASSAGE_PACE: Fx = crate::fx!("0.6");

/// Seconds a company of this speed takes under the ground.
pub fn passage_secs(far: Fx, speed: Fx) -> Fx {
    far / (speed * PASSAGE_PACE)
}

/// What a piece is attacked with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Ram,
    /// Stones thrown by an engine.
    Stone,
    /// Axes, swords and bars in the hands of a crowd.
    Axe,
}

/// Share of a blow a piece takes from each tool. Rams are for gates, stones for
/// towers, and steel does nothing to a stone wall.
pub fn bite(tool: Tool, kind: BuildingKind) -> Fx {
    use BuildingKind as B;
    match (tool, kind) {
        (Tool::Ram, B::Gatehouse) => crate::fx!("0.17"),
        (Tool::Ram, B::Wall | B::Stair) => crate::fx!("0.05"),
        (Tool::Ram, B::Tower | B::Keep) => crate::fx!("0.05"),
        (Tool::Ram, B::GreatTower) => crate::fx!("0.03"),
        (Tool::Stone, B::Wall | B::Stair) => crate::fx!("0.3"),
        (Tool::Stone, B::Gatehouse) => crate::fx!("0.05"),
        (Tool::Stone, B::Keep) => crate::fx!("0.1"),
        (Tool::Stone, B::Tower) => crate::fx!("0.45"),
        (Tool::Stone, B::GreatTower) => crate::fx!("0.2"),
        (Tool::Axe, B::Wall | B::Stair | B::Tower | B::GreatTower | B::Keep) => Fx::ZERO,
        (Tool::Axe, B::Gatehouse) => crate::fx!("0.1"),
        (Tool::Ram | Tool::Stone | Tool::Axe, _) => Fx::ONE,
    }
}

/// Seconds a full crew needs to bring a piece down from below, or `None` when
/// there is nothing to dig under.
pub fn sap_secs(kind: BuildingKind, level: u8) -> Option<Fx> {
    let secs = match kind {
        BuildingKind::Wall => 90 + 40 * i64::from(level.saturating_sub(1)),
        BuildingKind::Stair => 90,
        BuildingKind::Gatehouse => 130,
        BuildingKind::Tower => 160,
        BuildingKind::GreatTower => 240,
        _ => return None,
    };
    Some(Fx::from_num(secs))
}

/// Men who can work at one gallery, ladder or ditch at a time.
pub const CREW: i64 = 8;

/// Men who find room before the doors of a Keep.
pub const STORMERS: i64 = 20;

/// Seconds so many of them need to be masters of a Keep that nobody defends.
pub fn door_secs(level: u8) -> Fx {
    Fx::from_num(75 + 30 * i64::from(level.saturating_sub(1)))
}

/// Seconds fire needs to eat a piece whole; stone does not burn.
pub fn burn_secs(kind: BuildingKind) -> Option<i32> {
    use BuildingKind as B;
    match kind {
        B::Palisade | B::Stakes => Some(16),
        B::Gatehouse => Some(170),
        // Its roof goes; the masons' years in the walls do not go in a minute.
        B::GreatWork => Some(240),
        B::Wall | B::Stair | B::Tower | B::GreatTower | B::Keep | B::Ditch | B::Road | B::PitchTrench | B::Well | B::Postern => None,
        B::Farm | B::Orchard | B::House | B::Store | B::Camp => Some(35),
        _ => Some(50),
    }
}

/// Under this much rain a fire leaps from one roof to the next.
pub const TINDER: Fx = crate::fx!("0.3");
/// How many tiles it leaps.
pub const FIRE_REACH: i32 = 2;

/// Whether a piece of this kind burns, and in such dry country that fire leaps
/// to it.
pub fn catches(kind: BuildingKind, rain: Fx) -> bool {
    burn_secs(kind).is_some() && rain < TINDER
}

/// Whether two men can lay hands on each other. A man on a wall and one at its
/// foot stand side by side on the map and a wall apart in the world; only a way
/// up or down between their tiles brings them together.
pub fn in_touch(a: Layer, b: Layer, way_between: bool) -> bool {
    a == b || way_between
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(footing: Footing) -> Option<Work> {
        Some(Work { footing, friendly: true, open: false })
    }

    #[test]
    fn the_foot_of_a_wall_is_blind_and_a_tower_sees_it() {
        let near = DEAD_GROUND - Fx::ONE;
        assert!(dead_ground(BuildingKind::Wall, near) > Fx::ZERO);
        assert_eq!(dead_ground(BuildingKind::Wall, DEAD_GROUND + Fx::ONE), Fx::ZERO);
        for tall in [BuildingKind::Tower, BuildingKind::GreatTower] {
            assert_eq!(dead_ground(tall, near), Fx::ZERO);
        }
    }

    #[test]
    fn a_ditch_stops_engines_and_a_shut_gate_stops_everyone() {
        let g = Layer::Ground;
        assert!(may_stand(work(Footing::Trench), g, false));
        assert!(!may_stand(work(Footing::Trench), g, true));
        let gate = |open| Some(Work { footing: Footing::Gate(1), friendly: true, open });
        assert!(may_stand(gate(true), g, true) && !may_stand(gate(false), g, false));
        assert!(!gate_open(GateStance::Auto, true, true), "an automatic gate opened on an enemy");
    }

    #[test]
    fn no_tool_is_best_against_everything() {
        use BuildingKind as B;
        let worth = |t| [B::Gatehouse, B::Wall, B::Tower, B::Palisade].map(|k| bite(t, k));
        let (ram, stone, axe) = (worth(Tool::Ram), worth(Tool::Stone), worth(Tool::Axe));
        assert!(ram[0] > stone[0] && stone[2] > ram[2] && axe[1] == Fx::ZERO);
        assert!(burn_secs(B::Tower).is_none() && burn_secs(B::Palisade) < burn_secs(B::Gatehouse));
    }

    #[test]
    fn fire_leaps_to_timber_in_dry_country_only() {
        use BuildingKind as B;
        assert!(catches(B::House, Fx::ZERO) && !catches(B::Tower, Fx::ZERO) && !catches(B::House, TINDER));
    }

    #[test]
    fn height_is_worth_reach_and_cover_but_ladders_reach_only_low_walls() {
        let (low, high) = (vantage(BuildingKind::Wall, 1), vantage(BuildingKind::Wall, 2));
        let tower = vantage(BuildingKind::GreatTower, 1);
        assert_eq!((low.range, high.range, tower.range), (Fx::ONE, Fx::from_num(2), Fx::from_num(4)));
        assert!(tower.height > high.height && high.height > low.height && low.cover > Fx::ZERO);
        assert!(ladders_reach(BuildingKind::Wall, 1) && !ladders_reach(BuildingKind::Wall, 2));
        assert!(!ladders_reach(BuildingKind::Tower, 1));
    }
}
