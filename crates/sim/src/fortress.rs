//! Walking on, under and through what people built. Two layers share one grid:
//! the ground, and the walkway along the top of walls, joined only at a climb.
//!
//! What a mover or a fighter needs to know about a castle is asked of
//! `Works` in the protocol crate, which knows where each piece stands:
//! `may_stand`, `may_step`, `pace`, `vantage`, `in_touch`. This file holds the
//! rules those answers are made of, and a search over both layers.

use crate::enums::u8_enum;
use crate::map::Tile;
use crate::math::Fx;
use crate::structures::{BuildingKind, Footing, GateStance, structure_def};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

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

/// Whether one step to a neighbouring tile is possible. Changing layer needs a
/// climb: from beside it on the ground up onto it, or down off it.
pub fn may_step(
    from: Option<Work>,
    from_layer: Layer,
    to: Option<Work>,
    to_layer: Layer,
    engine: bool,
) -> bool {
    if !may_stand(to, to_layer, engine) {
        return false;
    }
    let climb =
        |w: Option<Work>| w.is_some_and(|w| matches!(w.footing, Footing::Climb(_) | Footing::Gate(_)));
    match (from_layer, to_layer) {
        (Layer::Ground, Layer::Ground) | (Layer::Walkway, Layer::Walkway) => true,
        (Layer::Ground, Layer::Walkway) => climb(to),
        (Layer::Walkway, Layer::Ground) => climb(from),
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
        BuildingKind::Tower | BuildingKind::GreatTower => crate::fx!("0.5"),
        _ => crate::fx!("0.4"),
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
        (Tool::Ram, B::Gatehouse) => crate::fx!("0.5"),
        (Tool::Ram, B::Wall | B::Stair) => crate::fx!("0.25"),
        (Tool::Ram, B::Tower | B::Keep) => crate::fx!("0.2"),
        (Tool::Ram, B::GreatTower) => crate::fx!("0.12"),
        (Tool::Stone, B::Wall | B::Stair) => crate::fx!("0.6"),
        (Tool::Stone, B::Gatehouse | B::Keep) => crate::fx!("0.4"),
        (Tool::Stone, B::GreatTower) => crate::fx!("0.7"),
        (Tool::Axe, B::Wall | B::Stair | B::Tower | B::GreatTower) => Fx::ZERO,
        (Tool::Axe, B::Gatehouse | B::Keep) => crate::fx!("0.3"),
        (Tool::Ram | Tool::Stone | Tool::Axe, _) => Fx::ONE,
    }
}

/// Seconds a full crew needs to bring a piece down from below, or `None` when
/// there is nothing to dig under.
pub fn sap_secs(kind: BuildingKind, level: u8) -> Option<Fx> {
    let secs = match kind {
        BuildingKind::Wall => 60 + 20 * i64::from(level.saturating_sub(1)),
        BuildingKind::Stair => 60,
        BuildingKind::Gatehouse => 90,
        BuildingKind::Tower => 110,
        BuildingKind::GreatTower => 160,
        _ => return None,
    };
    Some(Fx::from_num(secs))
}

/// Men who can work at one gallery, ladder or ditch at a time.
pub const CREW: i64 = 8;

/// Seconds fire needs to eat a piece whole; stone does not burn.
pub fn burn_secs(kind: BuildingKind) -> Option<i32> {
    use BuildingKind as B;
    match kind {
        B::Palisade | B::Stakes => Some(16),
        B::Gatehouse => Some(45),
        B::Wall | B::Stair | B::Tower | B::GreatTower | B::Keep | B::Ditch | B::Road | B::PitchTrench => None,
        B::Farm | B::House | B::Store | B::Camp => Some(35),
        _ => Some(50),
    }
}

/// Whether two men can lay hands on each other. A man on a wall and one at its
/// foot stand side by side on the map and a wall apart in the world; only a way
/// up or down between their tiles brings them together.
pub fn in_touch(a: Layer, b: Layer, way_between: bool) -> bool {
    a == b || way_between
}

/// A* over both layers, for whoever must get onto a wall, along it, or off it.
/// Buffers are kept between searches; ties break by cell, the same everywhere.
#[derive(Default)]
pub struct Climber {
    side: i32,
    round: u32,
    seen: Vec<u32>,
    cost: Vec<Fx>,
    came: Vec<u32>,
    heap: BinaryHeap<Reverse<(Fx, u32)>>,
}

const DIAGONAL: Fx = crate::fx!("1.4142");

impl Climber {
    /// The way from one standing place to another as tiles with their layer,
    /// start excluded; empty when there is none within `budget` tiles looked at.
    /// `may_step` judges one step between edge neighbours, or on the spot
    /// between corner neighbours whose two shared edges are open as well.
    pub fn search(
        &mut self,
        side: i32,
        may_step: impl Fn((Tile, Layer), (Tile, Layer)) -> bool,
        cost: impl Fn(Tile, Layer) -> Fx,
        from: (Tile, Layer),
        to: (Tile, Layer),
        budget: usize,
    ) -> Vec<(Tile, Layer)> {
        let inside = |t: Tile| (0..side).contains(&t.tx) && (0..side).contains(&t.ty);
        if !inside(from.0) || !inside(to.0) || from == to {
            return Vec::new();
        }
        let n = (side * side * 2) as usize;
        if self.side != side {
            *self = Climber {
                side,
                seen: vec![0; n],
                cost: vec![Fx::ZERO; n],
                came: vec![0; n],
                ..Default::default()
            };
        }
        self.round += 1;
        self.heap.clear();
        let cell = |(t, l): (Tile, Layer)| ((t.ty * side + t.tx) * 2) as u32 + l as u32;
        let place = |c: u32| {
            let i = (c / 2) as i32;
            (Tile::new(i % side, i / side), if c % 2 == 1 { Layer::Walkway } else { Layer::Ground })
        };
        let left = |t: Tile| {
            let (dx, dy) = ((t.tx - to.0.tx).abs(), (t.ty - to.0.ty).abs());
            Fx::from_num(dx.max(dy) - dx.min(dy)) + DIAGONAL * Fx::from_num(dx.min(dy))
        };
        let (start, goal) = (cell(from), cell(to));
        self.seen[start as usize] = self.round;
        self.cost[start as usize] = Fx::ZERO;
        self.came[start as usize] = start;
        self.heap.push(Reverse((left(from.0), start)));
        let mut looked = 0;
        while let Some(Reverse((f, at))) = self.heap.pop() {
            if at == goal {
                let mut way = vec![to];
                let mut c = at;
                while self.came[c as usize] != start {
                    c = self.came[c as usize];
                    way.push(place(c));
                }
                way.reverse();
                return way;
            }
            let here = place(at);
            let spent = self.cost[at as usize];
            if f > spent + left(here.0) {
                continue;
            }
            looked += 1;
            if looked > budget {
                return Vec::new();
            }
            let offer = |next: (Tile, Layer), length: Fx, me: &mut Climber| {
                let total = spent + length * cost(next.0, next.1).max(Fx::ONE);
                let c = cell(next);
                let i = c as usize;
                if me.seen[i] != me.round || total < me.cost[i] {
                    me.seen[i] = me.round;
                    me.cost[i] = total;
                    me.came[i] = at;
                    me.heap.push(Reverse((total + left(next.0), c)));
                }
            };
            let mut open = [false; 4];
            for (i, (dx, dy)) in STAIR_FOOT.into_iter().enumerate() {
                let t = here.0.step(dx, dy);
                if !inside(t) {
                    continue;
                }
                open[i] = may_step(here, (t, here.1));
                if open[i] {
                    offer((t, here.1), Fx::ONE, self);
                }
                let other = if here.1 == Layer::Ground { Layer::Walkway } else { Layer::Ground };
                if may_step(here, (t, other)) {
                    offer((t, other), Fx::ONE, self);
                }
            }
            for i in 0..4 {
                let j = (i + 1) % 4;
                let t = here.0.step(STAIR_FOOT[i].0 + STAIR_FOOT[j].0, STAIR_FOOT[i].1 + STAIR_FOOT[j].1);
                if open[i] && open[j] && inside(t) && may_step(here, (t, here.1)) {
                    offer((t, here.1), DIAGONAL, self);
                }
            }
        }
        Vec::new()
    }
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
    fn a_wall_is_entered_only_by_a_climb() {
        let (wall, stair) = (work(Footing::Walkway(1)), work(Footing::Climb(1)));
        let (g, w) = (Layer::Ground, Layer::Walkway);
        assert!(!may_step(None, g, wall, g, false), "through the wall");
        assert!(!may_step(None, g, wall, w, false), "straight up its face");
        assert!(may_step(None, g, stair, w, false));
        assert!(may_step(stair, w, wall, w, false));
        assert!(!may_step(wall, w, None, g, false), "off the top");
        assert!(may_step(stair, w, None, g, false));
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
    fn a_way_onto_a_wall_leads_through_its_stair() {
        // A wall along x = 5 with a stair behind it at (6, 7), foot to the south.
        let stair = Tile::new(6, 7);
        let piece = |t: Tile| {
            if t == stair {
                work(Footing::Climb(1))
            } else if t.tx == 5 {
                work(Footing::Walkway(1))
            } else {
                None
            }
        };
        let step = |a: (Tile, Layer), b: (Tile, Layer)| {
            let foot = stair.step(0, 1);
            let through = |up: Tile, down: Tile| up != stair || down == foot;
            let fits = match (a.1, b.1) {
                (Layer::Ground, Layer::Walkway) => through(b.0, a.0),
                (Layer::Walkway, Layer::Ground) => through(a.0, b.0),
                _ => true,
            };
            fits && may_step(piece(a.0), a.1, piece(b.0), b.1, false)
        };
        let mut c = Climber::default();
        let mut go = |from, to| c.search(16, step, |_, _| Fx::ONE, from, to, 4000);
        let top = (Tile::new(5, 2), Layer::Walkway);
        let way = go((Tile::new(12, 2), Layer::Ground), top);
        assert_eq!(way.last(), Some(&top));
        let up = way.windows(2).find(|w| w[0].1 != w[1].1).expect("it never climbed");
        assert_eq!((up[0].0, up[1].0), (stair.step(0, 1), stair));
        assert!(go((Tile::new(2, 2), Layer::Ground), top).is_empty(), "up the outer face");
        assert!(
            go((Tile::new(2, 2), Layer::Ground), (Tile::new(12, 2), Layer::Ground)).is_empty(),
            "through it"
        );
        let along = go((Tile::new(5, 14), Layer::Walkway), top);
        assert_eq!(along.len(), 12);
        assert!(along.iter().all(|p| p.1 == Layer::Walkway));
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
    fn height_is_worth_reach_and_cover_but_ladders_reach_only_low_walls() {
        let (low, high) = (vantage(BuildingKind::Wall, 1), vantage(BuildingKind::Wall, 2));
        let tower = vantage(BuildingKind::GreatTower, 1);
        assert_eq!((low.range, high.range, tower.range), (Fx::ONE, Fx::from_num(2), Fx::from_num(4)));
        assert!(tower.height > high.height && high.height > low.height && low.cover > Fx::ZERO);
        assert!(ladders_reach(BuildingKind::Wall, 1) && !ladders_reach(BuildingKind::Wall, 2));
        assert!(!ladders_reach(BuildingKind::Tower, 1));
    }
}
