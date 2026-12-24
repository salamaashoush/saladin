//! What each theatre is made of, drawn as lines in a plan square before any
//! ground exists. The square is later turned, mirrored and warped onto the map.

mod isles;
mod orontes;
mod outremer;
mod taurus;

use super::line::Line;
use crate::fx;
use crate::map::Theatre;
use crate::math::{Fx, V2, dist};
use crate::rng::Rng;

/// Courses run this far past the plan square so a turned square is still full.
const START: Fx = fx!("-140");
const END: Fx = fx!("524");
const MIDDLE: V2 = V2::new(fx!("192"), fx!("192"));

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wall {
    /// A mountain range with foothills on both sides.
    Range,
    /// The edge of a tableland.
    Scarp,
}

#[derive(Clone)]
pub struct Barrier {
    pub line: Line,
    pub wall: Wall,
    pub width: Fx,
    /// Share of the theatre's crest height it reaches.
    pub lift: Fx,
    /// Starts on another barrier rather than at the edge.
    pub rooted: bool,
    /// May be walked around, so it is never sealed.
    pub open: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opening {
    Gap,
    Pass,
    High,
    Ramp,
    Gorge,
    Ford,
    Bridge,
    Causeway,
}

impl Opening {
    pub fn width(self) -> i32 {
        match self {
            Opening::Gap => 9,
            Opening::Pass | Opening::Ramp | Opening::Gorge | Opening::Ford => 4,
            Opening::High | Opening::Causeway => 3,
            Opening::Bridge => 2,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum On {
    Barrier(usize),
    River,
}

#[derive(Clone, Copy)]
pub struct GatePlan {
    pub on: On,
    pub at: V2,
    pub opening: Opening,
}

#[derive(Clone)]
pub struct Trunk {
    pub line: Line,
    pub width: Fx,
    /// Water height by share of the course.
    pub fall: Vec<(Fx, Fx)>,
}

#[derive(Clone, Copy)]
pub struct Basin {
    pub at: V2,
    pub radius: V2,
    /// `None` takes the height of the river that feeds it.
    pub level: Option<Fx>,
    pub salt: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Country {
    LavaField,
    SandSea,
    Marsh,
    Cones,
}

#[derive(Clone, Copy)]
pub struct Feature {
    pub country: Country,
    pub at: V2,
    pub radius: Fx,
}

#[derive(Clone)]
pub struct Isle {
    pub line: Line,
    pub radius: Fx,
    pub seats: usize,
}

/// Ground on one side of a barrier stands higher.
#[derive(Clone, Copy)]
pub struct Rise {
    pub barrier: usize,
    pub left: bool,
    pub by: Fx,
}

pub struct Bay {
    pub at: Fx,
    pub width: Fx,
    /// Negative for a headland.
    pub depth: Fx,
}

pub struct Plan {
    pub theatre: Theatre,
    pub name: String,
    pub crest: Fx,
    pub rain: Fx,
    /// Rain lost per tile the wind has crossed over land.
    pub drying: Fx,
    pub cold: bool,
    pub barriers: Vec<Barrier>,
    pub gates: Vec<GatePlan>,
    pub trunks: Vec<Trunk>,
    pub basins: Vec<Basin>,
    pub coast: Option<Line>,
    pub bays: Vec<Bay>,
    pub arms: Vec<(Line, Fx)>,
    pub isles: Vec<Isle>,
    pub rises: Vec<Rise>,
    /// A long even slope: where it starts, how wide, how high.
    pub ramp: Option<(Fx, Fx, Fx)>,
    pub features: Vec<Feature>,
}

impl Plan {
    fn new(theatre: Theatre, crest: Fx, rain: Fx, drying: Fx) -> Plan {
        Plan {
            theatre,
            name: String::new(),
            crest,
            rain,
            drying,
            cold: false,
            barriers: Vec::new(),
            gates: Vec::new(),
            trunks: Vec::new(),
            basins: Vec::new(),
            coast: None,
            bays: Vec::new(),
            arms: Vec::new(),
            isles: Vec::new(),
            rises: Vec::new(),
            ramp: None,
            features: Vec::new(),
        }
    }

    pub fn has_sea(&self) -> bool {
        self.coast.is_some() || !self.isles.is_empty() || !self.arms.is_empty()
    }

    fn range(&mut self, line: Line, width: Fx, lift: Fx) -> usize {
        self.barriers.push(Barrier { line, wall: Wall::Range, width, lift, rooted: false, open: false });
        self.barriers.len() - 1
    }

    fn spur(&mut self, points: &[V2], width: Fx, lift: Fx) -> usize {
        let k = self.range(Line::smooth(points), width, lift);
        self.barriers[k].rooted = true;
        k
    }

    fn hill(&mut self, line: Line, width: Fx, lift: Fx) {
        let k = self.range(line, width, lift);
        self.barriers[k].open = true;
    }

    fn scarp(&mut self, line: Line) -> usize {
        self.barriers.push(Barrier { line, wall: Wall::Scarp, width: fx!("30"), lift: Fx::ZERO, rooted: false, open: false });
        self.barriers.len() - 1
    }

    fn gate(&mut self, on: On, at: V2, opening: Opening) {
        self.gates.push(GatePlan { on, at, opening });
    }

    fn lake_on(&mut self, course: &Line, y: Fx, rx: Fx, ry: Fx) {
        self.basins.push(Basin { at: V2::new(course.x_at(y), y), radius: V2::new(rx, ry), level: None, salt: false });
    }

    /// Spread `count` openings along a course, clear of each other and of the
    /// gates already on it.
    fn open_up(&mut self, dice: &mut Dice, on: On, line: &Line, count: usize, kinds: &[Opening], apart: Fx) {
        let mut mine: Vec<V2> = Vec::new();
        let others: Vec<V2> = self.gates.iter().filter(|g| g.on == on).map(|g| g.at).collect();
        for _ in 0..400 {
            if mine.len() >= count {
                break;
            }
            let at = line.at(dice.up_to(line.length()));
            if dist(at, MIDDLE) > fx!("158")
                || mine.iter().any(|m| dist(*m, at) < apart)
                || others.iter().any(|m| dist(*m, at) < apart * fx!("0.8"))
            {
                continue;
            }
            self.gate(on, at, kinds[mine.len() % kinds.len()]);
            mine.push(at);
        }
    }
}

pub struct Dice(pub Rng);

impl Dice {
    pub fn up_to(&mut self, most: Fx) -> Fx {
        self.0.next_fx() * most
    }

    pub fn between(&mut self, lo: Fx, hi: Fx) -> Fx {
        lo + self.0.next_fx() * (hi - lo)
    }

    /// Within `reach` either side of zero.
    pub fn about(&mut self, reach: Fx) -> Fx {
        self.between(-reach, reach)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.0.next_u32() as usize) % n.max(1)
    }

    pub fn chance(&mut self, percent: u32) -> bool {
        self.0.next_u32() % 100 < percent
    }

    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for k in (1..items.len()).rev() {
            items.swap(k, self.below(k + 1));
        }
    }

    /// A wandering course up the plan, near `x`.
    fn wander(&mut self, x: Fx, reach: Fx) -> Line {
        const STEPS: i64 = 9;
        let mut off = self.about(reach / 2);
        let points: Vec<V2> = (0..STEPS)
            .map(|k| {
                off = (off + self.about(reach * fx!("0.7"))).clamp(-reach, reach);
                V2::new(x + off, START + (END - START) * k / (STEPS - 1))
            })
            .collect();
        Line::smooth(&points)
    }
}

pub fn draw(theatre: Theatre, players: usize, dice: &mut Dice) -> Plan {
    match theatre {
        Theatre::Outremer => outremer::draw(players, dice),
        Theatre::Orontes => orontes::draw(players, dice),
        Theatre::Taurus => taurus::draw(players, dice),
        Theatre::Isles => isles::draw(players, dice),
    }
}

/// The part of a course below `y`, for one that starts at the bottom.
fn until(line: &Line, y: Fx) -> Vec<V2> {
    line.points.iter().copied().filter(|p| p.y < y).collect()
}

fn v(x: Fx, y: Fx) -> V2 {
    V2::new(x, y)
}
