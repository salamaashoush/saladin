//! The way a drawn man goes after the row he stands for.
//!
//! The simulation puts a man on top of a wall in one step. Here that step takes
//! as long as the ladder is high, and meanwhile his row walks on. So he keeps the
//! steps he has yet to take and goes them one by one, somewhat faster, until he
//! stands where it stands: he never cuts through a wall to catch up.

use std::collections::VecDeque;

use bevy::prelude::*;

use super::actors::scene::LadderDraw;

/// Tiles a tick at which he climbs a ladder, takes the stairs inside a wall or a
/// tower, and walks to the one or the other.
const CLIMB: f32 = 0.07;
const STAIRS: f32 = 0.24;
const WALK: f32 = 0.14;
/// Lift between two steps at which the second is on another level.
pub const LEVEL: f32 = 0.3;
/// Ticks between two men on the same ladder.
const APART: f32 = 5.0;
/// Steps after which he gives up on following and is simply there.
const LOST: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub at: Vec2,
    pub lift: f32,
}

/// What there is between two levels.
#[derive(Clone, Copy, Debug)]
pub enum Way {
    Ladder(LadderDraw),
    /// Steps inside whatever is the higher of the two.
    Stairs(Vec2),
}

/// From one level to another: along the first, up or down, and along the second.
#[derive(Clone, Copy, Debug)]
pub struct Passage {
    from: Step,
    /// Where he leaves the first level and where he comes to the second.
    by: [Vec2; 2],
    to: Step,
    pub ladder: Option<LadderDraw>,
    clock: f32,
}

#[derive(Clone, Debug)]
pub struct Walker {
    pub on: Step,
    trail: VecDeque<Step>,
    passage: Option<Passage>,
}

impl Passage {
    fn new(from: Step, to: Step, way: Way) -> Self {
        let up = to.lift > from.lift;
        let l = match way {
            Way::Stairs(at) => return Self { from, by: [at; 2], to, ladder: None, clock: 0.0 },
            Way::Ladder(l) => l,
        };
        let (foot, head) = (l.foot.xz(), l.head.xz());
        // A ladder ends at the head of its wall. What lies above has stairs.
        let to = Step { lift: to.lift.min(l.head.y - l.foot.y), ..to };
        Self { from, by: if up { [foot, head] } else { [head, foot] }, to, ladder: Some(l), clock: 0.0 }
    }

    /// Ticks he takes for each of the three parts.
    fn parts(&self) -> [f32; 3] {
        let pace = if self.ladder.is_some() { CLIMB } else { STAIRS };
        let rise = (self.to.lift - self.from.lift).abs();
        [self.from.at.distance(self.by[0]) / WALK, rise / pace, self.by[1].distance(self.to.at) / WALK]
    }

    fn place(&self) -> Step {
        let [near, rise, far] = self.parts();
        let part = |since: f32, long: f32| if long > 0.0 { ((self.clock - since) / long).clamp(0.0, 1.0) } else { 1.0 };
        if self.clock < near {
            return Step { at: self.from.at.lerp(self.by[0], part(0.0, near)), lift: self.from.lift };
        }
        if self.clock < near + rise {
            let done = part(near, rise);
            return Step {
                at: self.by[0].lerp(self.by[1], done),
                lift: self.from.lift + (self.to.lift - self.from.lift) * done,
            };
        }
        Step { at: self.by[1].lerp(self.to.at, part(near + rise, far)), lift: self.to.lift }
    }

    /// Ticks since he took hold of the ladder, less than nothing before that.
    fn held(&self) -> f32 {
        self.clock - self.parts()[0]
    }

    fn up(&self) -> bool {
        self.to.lift > self.from.lift
    }

    /// Whether another man is too close before him on the same ladder.
    fn behind(&self, me: u64, other: u64, his: &Passage) -> bool {
        let same = self.ladder.zip(his.ladder).is_some_and(|(a, b)| a.id == b.id) && self.up() == his.up();
        let ahead = his.held() - self.held();
        same && me != other && (ahead > 0.0 && ahead < APART || ahead == 0.0 && other < me)
    }
}

impl Walker {
    pub fn new(at: Vec2, lift: f32) -> Self {
        Self { on: Step { at, lift }, trail: VecDeque::new(), passage: None }
    }

    /// His row has gone on to here.
    pub fn hear(&mut self, step: Step) {
        if self.trail.back().unwrap_or(&self.on) != &step {
            self.trail.push_back(step);
        }
        if self.trail.len() > LOST {
            *self = Self::new(step.at, step.lift);
        }
    }

    /// One tick. Gives the two levels he has to get from and to as he comes to
    /// where one ends; `pass` says how.
    pub fn go(&mut self, waits: bool) -> Option<(Step, Step)> {
        if let Some(passage) = &mut self.passage {
            if !waits {
                passage.clock += 1.0;
            }
            self.on = passage.place();
            if passage.clock >= passage.parts().iter().sum::<f32>() {
                self.passage = None;
            }
            return None;
        }
        for _ in 0..if self.trail.len() > 1 { 2 } else { 1 } {
            let next = *self.trail.front()?;
            if (next.lift - self.on.lift).abs() > LEVEL {
                return Some((self.on, next));
            }
            self.on = next;
            self.trail.pop_front();
        }
        None
    }

    pub fn pass(&mut self, from: Step, to: Step, way: Way) {
        self.passage = Some(Passage::new(from, to, way));
    }

    /// The ladder he was on is gone, and he with it.
    pub fn fall(&mut self) {
        self.passage = None;
        if let Some(&last) = self.trail.back() {
            self.trail = [last].into();
            self.on.at = last.at;
        }
    }

    pub fn ladder(&self) -> Option<&LadderDraw> {
        self.passage.as_ref()?.ladder.as_ref()
    }

    /// The ladder he hangs on just now.
    pub fn rungs(&self) -> Option<&LadderDraw> {
        let passage = self.passage.as_ref()?;
        let held = passage.held();
        passage.ladder.as_ref().filter(|_| held >= 0.0 && held < passage.parts()[1])
    }

    pub fn waits_for(&self, me: u64, other: u64, his: &Walker) -> bool {
        self.passage.as_ref().zip(his.passage.as_ref()).is_some_and(|(mine, his)| mine.behind(me, other, his))
    }

    /// Whether he has yet to get to where his row stands.
    pub fn late(&self) -> bool {
        self.passage.is_some() || !self.trail.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALK_AT: f32 = 1.9;

    fn ladder() -> LadderDraw {
        LadderDraw { id: 1, foot: Vec3::new(5.5, 0.0, 5.05), head: Vec3::new(5.5, WALK_AT, 5.54), up: 1.0 }
    }

    /// Everywhere he is drawn as his row goes this way at this pace.
    fn film(mut man: Walker, way: &[Step], ladder: Option<LadderDraw>) -> Vec<Step> {
        let mut seen = vec![man.on];
        for n in 0..2000 {
            if let Some(step) = way.get(n) {
                man.hear(*step);
            }
            if let Some((from, to)) = man.go(false) {
                let low = from.lift.min(to.lift);
                let tower = Way::Stairs(Vec2::new(5.5, 8.5));
                man.pass(from, to, ladder.filter(|_| low < 0.05).map_or(tower, Way::Ladder));
            }
            seen.push(man.on);
            if n > way.len() && !man.late() {
                break;
            }
        }
        seen
    }

    /// Up at a wall, along its walk and into a tower twice as high.
    fn over() -> Vec<Step> {
        let lift = |z: f32| if z < 5.0 { 0.0 } else if z < 7.0 { WALK_AT } else { 3.8 };
        (0..60).map(|n| 3.05 + n as f32 * 0.1).map(|z| Step { at: Vec2::new(5.5, z), lift: lift(z) }).collect()
    }

    fn smooth(seen: &[Step]) {
        for pair in seen.windows(2) {
            assert!(pair[0].at.distance(pair[1].at) < 0.25, "he jumps from {:?} to {:?}", pair[0], pair[1]);
            assert!((pair[0].lift - pair[1].lift).abs() <= STAIRS + 1e-3, "he jumps from {:?} to {:?}", pair[0], pair[1]);
        }
    }

    #[test]
    fn he_goes_every_step_his_row_went_and_none_through_the_air() {
        let way = over();
        let seen = film(Walker::new(way[0].at, 0.0), &way, Some(ladder()));
        smooth(&seen);
        assert_eq!(seen.last(), way.last());
        for step in &seen {
            let hangs = step.at.y > 5.0 && step.at.y < 5.6;
            assert!(step.lift < 0.05 || hangs || step.at.y > 5.0, "in the air before the wall: {step:?}");
            assert!(step.lift <= WALK_AT || step.at.y > 7.0, "above the walk of the wall: {step:?}");
        }
    }

    #[test]
    fn and_the_same_way_down() {
        let way: Vec<Step> = over().into_iter().rev().collect();
        let seen = film(Walker::new(way[0].at, way[0].lift), &way, Some(ladder()));
        smooth(&seen);
        assert_eq!(seen.last(), way.last());
        assert!(seen.iter().all(|s| s.lift <= WALK_AT || s.at.y > 6.9), "he leaves the tower above the wall");
        assert!(seen.iter().all(|s| s.lift < 0.05 || s.at.y > 5.0), "he is in the air before the wall");
    }

    #[test]
    fn men_on_one_ladder_keep_apart_and_do_not_wait_for_those_who_come_down() {
        let (low, high) = (Step { at: Vec2::new(5.5, 4.9), lift: 0.0 }, Step { at: Vec2::new(5.5, 5.6), lift: WALK_AT });
        let on = |from, to, clock| Passage { clock, ..Passage::new(from, to, Way::Ladder(ladder())) };
        let (first, second) = (on(low, high, 9.0), on(low, high, 6.0));
        assert!(second.behind(1, 2, &first) && !first.behind(2, 1, &second));
        assert!(!second.behind(1, 2, &on(low, high, 20.0)));
        assert!(!second.behind(1, 2, &on(high, low, 9.0)));
        // Of two who come at once one goes first.
        assert!(first.behind(2, 1, &first) != first.behind(1, 2, &first));
    }
}
