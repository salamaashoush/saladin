//! A look ahead. The whole war is boiled down to a dozen places, one host of our
//! own and a few of theirs; every move of ours is tried against what the enemy
//! could answer, and that again, as deep as the commander can think. Strengths
//! are in whole companies, so one is a company and a score can be read.

use super::odds::{aftermath, chance};
use crate::cause::{BESET_LEAST, CAUSE_START, HAIL_KEEP};
use crate::map::SiteKind;
use crate::math::Fx;

/// Seconds before anybody's hold on the City counts.
pub const CITY_FROM: i32 = 480;
pub const NO_WAY: u16 = u16::MAX;
/// Seconds of standing on a site that make it ours.
const CLAIM: i32 = 30;
/// A look at a stalemate: how long doing nothing lasts.
const PAUSE: i32 = 45;
/// Seconds from now to which every line is carried on as it stands at its end, so
/// that a long march is not blamed for time that would have passed anyway.
pub const HORIZON: i32 = 540;
/// Worth of a seat, in companies.
const SEAT: i64 = 18;
/// Companies a whole Cause is worth.
const CAUSE: i64 = 26;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Seat,
    Site(SiteKind),
    /// Just somewhere on the map: where a host stands.
    Open,
}

#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub ground: Ground,
    /// One when ours, minus one when theirs, and in between when in doubt.
    pub hold: Fx,
    /// Companies a minute it is worth to whoever holds it.
    pub yields: Fx,
    /// What walls multiply its defenders by, and the seconds it takes to get
    /// through them to his Keep.
    pub fort: Fx,
    pub siege: u16,
    /// Seconds a host inside needs to carry the Keep itself.
    pub hew: u16,
    /// Defenders nobody has to send: guards, militia, men in training.
    pub guard: Fx,
    /// Its lord has the City, and it wears nobody down while he is shut up here.
    pub crowned: bool,
    /// Share of our strength that is spent by the road alone.
    pub toil: Fx,
}

#[derive(Clone, Copy, Debug)]
pub struct Host {
    pub at: u8,
    pub power: Fx,
}

pub const HOSTS: usize = 4;

#[derive(Clone, Debug)]
pub struct War {
    pub clock: i32,
    /// Second of the clock up to which positions are compared.
    pub until: i32,
    pub places: Vec<Place>,
    pub ours: Host,
    pub theirs: [Host; HOSTS],
    /// Companies raised in a minute on either side.
    pub grow: [Fx; 2],
    /// Shares of a whole Cause left, ours and the enemy's we are fighting.
    pub cause: [Fx; 2],
    pub home: u8,
    /// Worth of one of our own companies: less when another is easily raised.
    pub dear: Fx,
    /// Gained along the way so far.
    pub banked: Fx,
}

/// The roads between the places, in seconds at a foot's pace.
pub struct Roads {
    n: usize,
    secs: Vec<u16>,
}

impl Roads {
    pub fn new(n: usize) -> Roads {
        Roads { n, secs: vec![NO_WAY; n * n] }
    }

    pub fn set(&mut self, a: usize, b: usize, secs: u16) {
        self.secs[a * self.n + b] = secs;
        self.secs[b * self.n + a] = secs;
    }

    pub fn secs(&self, a: u8, b: u8) -> i32 {
        if a == b { 0 } else { i32::from(self.secs[usize::from(a) * self.n + usize::from(b)]) }
    }

    fn open(&self, a: u8, b: u8) -> bool {
        a == b || self.secs[usize::from(a) * self.n + usize::from(b)] != NO_WAY
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Stay and grow.
    Wait,
    Go(u8),
}

/// What the enemy may do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Stay,
    /// Whoever can be there in time comes to stand against us.
    Meet,
    /// The strongest goes for our home while we are out.
    Strike,
    /// The strongest goes for the City.
    City,
}

const REPLIES: [Reply; 4] = [Reply::Stay, Reply::Meet, Reply::Strike, Reply::City];

/// One first move, judged.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub act: Act,
    pub worth: Fx,
    /// Chance of carrying the first move through if he stays where he is.
    pub chance: Fx,
    /// What we would least like him to do.
    pub fear: Reply,
}

pub struct Mind<'a> {
    pub roads: &'a Roads,
    /// Out of a hundred: how far it trusts to luck rather than to the worst case.
    pub boldness: u8,
}

/// First moves that are thought through at each further turn ahead.
const WIDTH: [usize; 2] = [5, 3];
/// Moves kept in mind for the turns after the first.
const CHOICE: usize = 5;

impl Mind<'_> {
    /// Every move open to us, best first. Worth is counted from staying put, so
    /// that moves thought through further can be set beside the others.
    pub fn weigh(&self, war: &War, depth: u8) -> Vec<Line> {
        let mut out: Vec<Line> = self
            .moves(war)
            .into_iter()
            .map(|act| {
                let (worth, fear) = self.judge(war, act, 1, &REPLIES, &[]);
                Line { act, worth, chance: self.play(war, act, Reply::Stay).1, fear }
            })
            .collect();
        let base = out.iter().find(|l| l.act == Act::Wait).map_or(Fx::ZERO, |l| l.worth);
        out.iter_mut().for_each(|l| l.worth -= base);
        let rank = |l: &Line| (std::cmp::Reverse(l.worth), order(l.act));
        out.sort_by_key(rank);
        for (turns, width) in (2..=depth).zip(WIDTH) {
            // Later moves are chosen from those that look well now.
            let mut next: Vec<Act> = out.iter().map(|l| l.act).filter(|a| *a != Act::Wait).take(CHOICE).collect();
            next.push(Act::Wait);
            next.push(Act::Go(war.home));
            let base = self.judge(war, Act::Wait, turns, &REPLIES, &next).0;
            for l in out.iter_mut().filter(|l| l.act != Act::Wait).take(width) {
                let (worth, fear) = self.judge(war, l.act, turns, &REPLIES, &next);
                (l.worth, l.fear) = (worth - base, fear);
            }
            out.sort_by_key(rank);
        }
        out
    }

    fn open_to(&self, war: &War, act: Act) -> bool {
        let Act::Go(i) = act else { return true };
        let (p, here) = (&war.places[usize::from(i)], war.ours.at);
        let idle = p.ground == Ground::Open && !war.theirs.iter().any(|h| h.at == i && h.power > Fx::ZERO);
        i != here && self.roads.open(here, i) && (i == war.home || !idle && p.hold < crate::fx!("0.9"))
    }

    fn moves(&self, war: &War) -> Vec<Act> {
        let all = std::iter::once(Act::Wait).chain((0..war.places.len()).map(|i| Act::Go(i as u8)));
        all.filter(|&a| self.open_to(war, a)).collect()
    }

    fn judge(&self, war: &War, act: Act, depth: u8, replies: &[Reply], next: &[Act]) -> (Fx, Reply) {
        let (mut sum, mut worst, mut fear) = (Fx::ZERO, Fx::MAX, Reply::Stay);
        for &reply in replies {
            let (then, _) = self.play(war, act, reply);
            let now = score(&then);
            // What is gained soon is worth more than the same gained later.
            let worth = if depth > 1 {
                now + (self.best(&then, depth - 1, next) - now) * crate::fx!("0.75")
            } else {
                now
            };
            sum += worth;
            if worth < worst {
                (worst, fear) = (worth, reply);
            }
        }
        let trust = Fx::from_num(self.boldness) / 100;
        (sum / replies.len() as i64 * trust + worst * (Fx::ONE - trust), fear)
    }

    /// The best we can make of a position, looking on only at the two moves that
    /// promise most at a glance and at the two answers that hurt most.
    fn best(&self, war: &War, depth: u8, next: &[Act]) -> Fx {
        let glance = next.iter().filter(|&&a| self.open_to(war, a)).map(|&a| (score(&self.play(war, a, Reply::Stay).0), a));
        let mut two: [Option<(Fx, Act)>; 2] = [None; 2];
        for g in glance {
            if two[0].is_none_or(|t| g.0 > t.0) {
                two = [Some(g), two[0]];
            } else if two[1].is_none_or(|t| g.0 > t.0) {
                two[1] = Some(g);
            }
        }
        let hurt = [Reply::Meet, Reply::Strike];
        two.into_iter().flatten().map(|(_, a)| self.judge(war, a, depth, &hurt, next).0).max().unwrap_or(Fx::MIN)
    }

    /// One move and its answer, and the chance ours came off.
    fn play(&self, war: &War, act: Act, reply: Reply) -> (War, Fx) {
        let mut w = war.clone();
        let (to, road) = match act {
            Act::Wait => (w.ours.at, 0),
            Act::Go(to) => (to, self.roads.secs(w.ours.at, to)),
        };
        let place = w.places[usize::from(to)];
        let ours = place.hold > crate::fx!("0.5");
        let work = match (act, place.ground) {
            (Act::Wait, _) => PAUSE,
            (_, Ground::Site(_)) if !ours => CLAIM,
            (_, Ground::Seat) if place.hold < Fx::ZERO => i32::from(place.siege.min(600) + place.hew.min(300)),
            _ => 10,
        };
        let mut span = road + work;
        w.ours.power *= Fx::ONE - place.toil;

        // Where each of theirs ends up, and whether in time to meet us.
        let strongest = (0..HOSTS).max_by_key(|&i| (w.theirs[i].power, std::cmp::Reverse(i))).unwrap_or(0);
        let city = w.places.iter().position(|p| p.ground == Ground::Site(SiteKind::City));
        let home = w.home;
        let mut against = Fx::ZERO;
        let mut late = Fx::ZERO;
        let (mut struck, mut blow) = (Fx::ZERO, 0);
        for i in 0..HOSTS {
            let h = w.theirs[i];
            if h.power <= Fx::ZERO {
                continue;
            }
            let goes = match reply {
                Reply::Meet if self.roads.open(h.at, to) && self.roads.secs(h.at, to) < span => Some(to),
                Reply::Strike if i == strongest && self.roads.open(h.at, home) => Some(home),
                Reply::City if i == strongest => city.map(|c| c as u8).filter(|&c| self.roads.open(h.at, c)),
                _ => None,
            };
            let goal = goes.unwrap_or(h.at);
            let secs = self.roads.secs(h.at, goal);
            if goal == to && secs <= road + 5 {
                against += h.power;
            } else if goal == to {
                late += h.power;
            } else if goal == home && goes.is_some() {
                (struck, blow) = (h.power, secs);
                span = span.max(secs.min(span + 60));
            } else if goes.is_some() && city == Some(usize::from(goal)) {
                let free = w.places[usize::from(goal)];
                let c = if free.hold < Fx::ZERO { Fx::ONE } else { chance(h.power, free.guard * free.fort) };
                let taken = c * Fx::from_num((span - secs).clamp(0, 60)) / 60;
                let p = &mut w.places[usize::from(goal)];
                p.hold = p.hold * (Fx::ONE - taken) - taken;
            }
            w.theirs[i].at = goal;
        }

        // The clash where we go.
        let mut won = Fx::ONE;
        let friendly = to == home || ours;
        let defended = if friendly { Fx::ZERO } else { place.guard };
        let host = against + defended;
        let backing = if to == home { w.places[usize::from(home)].guard } else { Fx::ZERO };
        if act != Act::Wait || against > Fx::ZERO {
            w.ours.at = to;
            let fort = if friendly { Fx::ONE } else { place.fort };
            let mine = w.ours.power + backing;
            for foe in [host * fort, late] {
                if foe <= Fx::ZERO {
                    continue;
                }
                let me = (w.ours.power + backing) * if friendly { place.fort } else { Fx::ONE };
                let c = chance(me, foe);
                let (good, bad) = (aftermath(me.max(foe), me.min(foe)), aftermath(me.min(foe), me.max(foe)));
                let kept = c * good.0 + (Fx::ONE - c) * bad.0;
                let left = c * good.1 + (Fx::ONE - c) * bad.1;
                w.ours.power *= kept;
                for h in w.theirs.iter_mut().filter(|h| h.at == to) {
                    h.power *= left;
                }
                if !friendly {
                    w.places[usize::from(to)].guard *= left;
                }
                won *= c;
            }
            debug_assert!(w.ours.power <= mine);
            if !friendly && place.ground != Ground::Open {
                // A place is not carried by luck in one clash.
                let taken = ((won - crate::fx!("0.2")) / crate::fx!("0.8")).max(Fx::ZERO);
                let p = &mut w.places[usize::from(to)];
                if p.ground == Ground::Seat {
                    // A town without its Keep raises nobody to win it back.
                    p.hold = (p.hold + taken * 2).min(Fx::ONE);
                    w.grow[1] *= Fx::ONE - taken;
                    w.cause[0] += taken * i64::from(HAIL_KEEP) / i64::from(CAUSE_START);
                } else {
                    p.hold = p.hold * (Fx::ONE - taken) + taken;
                }
            }
        }

        // The blow at home while we are away.
        if struck > Fx::ZERO {
            let seat = w.places[usize::from(home)];
            let c = chance(struck, seat.guard * seat.fort);
            let (a, b) = aftermath(struck.max(seat.guard), struck.min(seat.guard));
            let p = &mut w.places[usize::from(home)];
            // We hear of it when he is half way and turn back. Only the time until
            // we are home counts: walls buy it, and the town burns meanwhile.
            let alone = Fx::from_num((self.roads.secs(w.ours.at, home) - blow / 2).max(0));
            // Burning a town takes more than a patrol.
            let c = c * (struck / 2).min(Fx::ONE);
            let falls = c * alone / (Fx::from_num(seat.siege.max(60) + seat.hew) + alone);
            p.hold = (p.hold - falls * 2).max(-Fx::ONE);
            p.guard *= c * b + (Fx::ONE - c) * a;
            w.banked -= c * 2 * alone / (alone + Fx::from_num(60));
        }

        // Time passes for everyone.
        let minutes = Fx::from_num(span) / 60;
        w.places[usize::from(home)].guard += w.grow[0] * minutes;
        if let Some(seat) = w.places.iter_mut().find(|p| p.ground == Ground::Seat && p.hold < Fx::ZERO) {
            seat.guard += w.grow[1] * minutes;
        }
        let before = w.clock;
        w.clock += span;
        // A host before his Keep bleeds his Cause whether or not it gets in.
        // Walls do not help against that: only men who come out do.
        let shut = place.ground == Ground::Seat && place.hold < Fx::ZERO && w.ours.power >= BESET_LEAST;
        let lain = if shut { chance(war.ours.power, against + defended) * i64::from((span - road).max(0)) } else { Fx::ZERO };
        w.cause[1] -= lain / 2000;
        for p in &w.places {
            w.banked += p.hold * p.yields * minutes;
            if p.ground == Ground::Site(SiteKind::City) {
                let counted = (w.clock - before.max(CITY_FROM)).max(0);
                let drained = Fx::from_num(counted) / 1000;
                let spared = if place.crowned { lain / 1000 } else { Fx::ZERO };
                w.cause[1] -= drained * p.hold.max(Fx::ZERO);
                w.cause[0] -= (drained - spared).max(Fx::ZERO) * (-p.hold).max(Fx::ZERO);
            }
        }
        (w, won)
    }
}

fn order(act: Act) -> u8 {
    match act {
        Act::Wait => 0,
        Act::Go(n) => n + 1,
    }
}

/// How a position looks: men, places and time left on either side, if things go
/// on as they are for the rest of the time that is looked at.
pub fn score(w: &War) -> Fx {
    let men = w.ours.power * w.dear + w.places[usize::from(w.home)].guard - w.theirs.iter().map(|h| h.power).sum::<Fx>();
    let rest = (w.until - w.clock).max(0);
    let mut land = Fx::ZERO;
    let mut cause = w.cause;
    for p in &w.places {
        land += p.hold * p.yields * i64::from(rest) / 60;
        match p.ground {
            Ground::Seat => {
                land += p.hold * SEAT;
                if p.hold < Fx::ZERO {
                    land -= p.guard;
                }
            }
            Ground::Site(SiteKind::City) => {
                // Nobody counts on holding it to the last minute.
                let drained = Fx::from_num((w.until - w.clock.max(CITY_FROM)).max(0)) / 2000;
                cause[1] -= drained * p.hold.max(Fx::ZERO);
                cause[0] -= drained * (-p.hold).max(Fx::ZERO);
            }
            _ => {}
        }
    }
    // The last of a Cause is dearer than the first.
    let dear = |c: Fx| {
        let gone = Fx::ONE - c.clamp(Fx::ZERO, Fx::ONE);
        gone * (Fx::ONE + gone)
    };
    men + land + w.banked + (dear(cause[1]) - dear(cause[0])) * CAUSE / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOBODY: Host = Host { at: 0, power: Fx::ZERO };

    fn place(ground: Ground, hold: i32) -> Place {
        Place {
            ground,
            hold: Fx::from_num(hold),
            yields: if matches!(ground, Ground::Site(_)) { crate::fx!("0.3") } else { Fx::ZERO },
            fort: Fx::ONE,
            siege: 120,
            hew: 100,
            guard: Fx::ZERO,
            crowned: false,
            toil: Fx::ZERO,
        }
    }

    /// Our seat at 0, his at 1, a village at 2 near us, an open field at 3.
    fn war(ours: &str, theirs: &str, his_place: u8) -> (War, Roads) {
        let mut roads = Roads::new(4);
        for (a, b, s) in [(0, 1, 120), (0, 2, 30), (1, 2, 100), (0, 3, 60), (1, 3, 60), (2, 3, 50)] {
            roads.set(a, b, s);
        }
        let places = vec![
            Place { guard: crate::fx!("0.5"), fort: Fx::from_num(2), ..place(Ground::Seat, 1) },
            Place { guard: Fx::ONE, fort: Fx::from_num(2), ..place(Ground::Seat, -1) },
            place(Ground::Site(SiteKind::Village), 0),
            place(Ground::Open, 0),
        ];
        let f = |s: &str| Fx::from_str(s).unwrap();
        let w = War {
            clock: 200,
            until: 200 + HORIZON,
            places,
            ours: Host { at: 0, power: f(ours) },
            theirs: [Host { at: his_place, power: f(theirs) }, NOBODY, NOBODY, NOBODY],
            grow: [crate::fx!("0.5"); 2],
            cause: [Fx::ONE; 2],
            home: 0,
            dear: Fx::ONE,
            banked: Fx::ZERO,
        };
        (w, roads)
    }

    fn choose(ours: &str, theirs: &str, at: u8, depth: u8) -> Act {
        let (w, roads) = war(ours, theirs, at);
        Mind { roads: &roads, boldness: 40 }.weigh(&w, depth)[0].act
    }

    #[test]
    fn an_empty_village_is_taken_before_a_seat_is_stormed() {
        for depth in 1..=3 {
            assert_eq!(choose("2", "2", 1, depth), Act::Go(2), "at depth {depth}");
        }
    }

    #[test]
    fn a_far_stronger_host_goes_for_the_seat() {
        assert_eq!(choose("9", "0.5", 1, 3), Act::Go(1));
    }

    #[test]
    fn a_weak_party_in_the_open_is_caught_and_a_strong_one_is_not_sought() {
        let (w, roads) = war("4", "1", 3);
        let m = Mind { roads: &roads, boldness: 40 };
        let lines = m.weigh(&w, 2);
        let meet = lines.iter().find(|l| l.act == Act::Go(3)).unwrap();
        assert!(meet.chance > crate::fx!("0.9"));
        let (w, _) = war("1", "4", 3);
        let lines = m.weigh(&w, 2);
        assert_ne!(lines[0].act, Act::Go(3));
        assert_ne!(lines[0].act, Act::Go(1));
    }

    #[test]
    fn the_city_is_worth_more_once_it_counts() {
        let (mut w, roads) = war("5", "3", 1);
        w.places[3] = Place { yields: Fx::ZERO, ..place(Ground::Site(SiteKind::City), 0) };
        let worth = |w: &War| {
            let lines = Mind { roads: &roads, boldness: 40 }.weigh(w, 2);
            let of = |a| lines.iter().find(|l| l.act == a).unwrap().worth;
            of(Act::Go(3)) - of(Act::Wait)
        };
        let early = worth(&w);
        (w.clock, w.until) = (700, 700 + HORIZON);
        assert!(worth(&w) > early + crate::fx!("0.5"));
    }

    #[test]
    fn looking_ahead_stays_within_its_allowance() {
        let mut roads = Roads::new(20);
        for a in 0..20 {
            for b in 0..a {
                roads.set(a, b, 30 + (a * 7 + b * 13) as u16 % 90);
            }
        }
        let mut places = vec![place(Ground::Site(SiteKind::Well), 0); 20];
        places[0] = place(Ground::Seat, 1);
        places[1] = place(Ground::Seat, -1);
        let (w, _) = war("6", "4", 1);
        let m = Mind { roads: &roads, boldness: 40 };
        assert_eq!(m.weigh(&War { places, ..w }, 3).len(), 20);
    }
}
