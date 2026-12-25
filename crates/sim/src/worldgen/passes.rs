//! Rivers cut their beds, gates are carved through the ranges, and every other
//! way across a barrier is closed by real crags.

use super::crew::Crew;
use super::grid::*;
use super::layout::{Gate, Layout};
use super::line::Line;
use super::noise::{Noise, smoothstep};
use super::relief::{CLIFF, Relief};
use super::theatre::{On, Opening};
use crate::fx;
use crate::map::{NodeKind, SiteKind};
use crate::math::{Fx, V2};

const FAR: Fx = fx!("99");

struct Axis {
    line: Line,
    /// Height of the track along the line.
    floor: Vec<(Fx, Fx)>,
}

pub struct Passage {
    pub gate: Gate,
    /// Cells that would shut it.
    pub closing: Vec<usize>,
    /// Distance outside the track, negative on it.
    off: Vec<Fx>,
    axis: Option<Axis>,
    extra: Fx,
    pub knoll: Option<usize>,
}

pub struct Terrain {
    pub z: Vec<Fx>,
    pub ford: Vec<bool>,
    pub walkable: Vec<bool>,
    pub passages: Vec<Passage>,
    /// Cells along which every barrier is blocked or gated.
    pub divide: Vec<bool>,
    /// Pieces of country between the barriers.
    pub faces: Vec<u32>,
    pub face_sizes: Vec<u32>,
    pub crags: Vec<bool>,
}

struct Works<'a> {
    crew: Crew,
    l: &'a Layout,
    ground: Terrain,
    town: &'a [Fx],
    on_scarp: Vec<bool>,
    /// The barrier each cell of the divide belongs to.
    owner: Vec<u8>,
    /// Which side of each barrier is the high one.
    uphill: Vec<Fx>,
}

/// Why finished ground was turned down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flaw {
    /// No fair seats on the graph.
    Unseatable,
    /// No room for a town round a keep.
    Cramped,
    /// A home with no room for water of its own.
    Parched,
    /// Seats of one isle outnumber those of another.
    Uneven,
    /// Seats cut off on the finished ground.
    CutOff,
    /// An islander's Keep has no shore near it to build a harbour on.
    Landlocked,
    /// A barrier that lets people through.
    Leak,
    /// A gate nobody can walk through.
    ShutGate,
    /// No level ground for the city.
    NoCity,
    /// No equal places of this kind.
    Unequal(SiteKind),
    NoLode,
    /// A home without room for its share of a resource.
    Short(NodeKind),
    /// A site painted into ground that will not carry it.
    Undermined,
    /// The finished map breaks a promise about distance.
    Unfair(SiteKind),
    UnfairLode,
    UnfairEnemy,
    UnfairCity,
    /// An earlier plan was sound already.
    Beaten,
}

const LEAST_FACE: u32 = 60;
/// Largest shelf that may hang over the far side of a divide.
const LEDGE: u32 = 24;

pub fn open_and_seal(crew: Crew, l: &Layout, relief: Relief, town: &[Fx]) -> Result<Terrain, Flaw> {
    let passages = l
        .gates
        .iter()
        .map(|&gate| Passage { gate, closing: Vec::new(), off: Vec::new(), axis: None, extra: Fx::ZERO, knoll: None })
        .collect();
    let Relief { z, .. } = relief;
    let ground = Terrain {
        z,
        ford: vec![false; CELLS],
        walkable: Vec::new(),
        passages,
        divide: Vec::new(),
        faces: Vec::new(),
        face_sizes: Vec::new(),
        crags: vec![false; CELLS],
    };
    let on_scarp = (0..CELLS).map(|i| l.ramparts.iter().any(|r| !r.is_range() && r.runs(i) && r.off(i) < 9)).collect();
    let mut w = Works { crew, l, ground, town, on_scarp, owner: vec![0; CELLS], uphill: Vec::new() };
    w.cut_rivers();
    w.uphill = (0..l.ramparts.len()).map(|k| w.high_side(k)).collect();
    let axes = {
        let slope = drop(crew, &w.ground.z);
        crew.map(&w.ground.passages, |p| w.survey(p, &slope))
    };
    for (p, axis) in w.ground.passages.iter_mut().zip(axes) {
        p.axis = axis;
    }
    for k in 0..w.ground.passages.len() {
        w.carve(k);
    }
    let nowhere = |p: &Passage| if p.gate.on == On::River { p.closing.is_empty() } else { p.off.is_empty() };
    if w.ground.passages.iter().any(nowhere) {
        return Err(Flaw::ShutGate);
    }
    for k in 0..w.ground.passages.len() {
        w.raise_knoll(k);
    }
    let mut bare = w.ground.z.clone();
    let mut sound = w.seal();
    for extra in [fx!("1"), fx!("2"), fx!("3"), fx!("3.6"), fx!("4.2")] {
        let shut = w.shut_gates();
        if shut.is_empty() {
            return if sound { Ok(w.ground) } else { Err(Flaw::Leak) };
        }
        // Rock is piled afresh on the wider track, never on older rock.
        w.ground.z = bare;
        w.ground.crags.fill(false);
        for k in shut {
            w.ground.passages[k].extra = extra;
            w.carve(k);
        }
        bare = w.ground.z.clone();
        sound = w.seal();
    }
    match (w.shut_gates().is_empty(), sound) {
        (_, false) => Err(Flaw::Leak),
        (false, true) => Err(Flaw::ShutGate),
        (true, true) => Ok(w.ground),
    }
}

impl Works<'_> {
    fn noise(&self, freq: Fx, salt: u32, octaves: u32) -> Noise {
        Noise::new(freq, self.l.seed.wrapping_add(salt), octaves)
    }

    fn cut_rivers(&mut self) {
        let l = self.l;
        self.crew.rows(&mut self.ground.z, SIDE, |y, row| {
            for (x, z) in row.iter_mut().enumerate() {
                let i = y * SIDE + x;
                if l.sea[i] {
                    continue;
                }
                if l.lake[i] {
                    *z = l.lake_level[i] - fx!("0.35");
                    continue;
                }
                for c in &l.courses {
                    let off = c.off(i);
                    if off >= 40 {
                        continue;
                    }
                    if off < c.half[i] || (l.river[i] && off < c.half[i] + fx!("4")) {
                        // Deepest under the thread of the current.
                        let t = (off / c.half[i]).min(Fx::ONE);
                        *z = c.level[i] - fx!("0.16") - fx!("0.34") * (Fx::ONE - t * t);
                    } else {
                        let bank = (off - c.half[i] - fx!("1")).max(Fx::ZERO) * fx!("0.5");
                        // Ground beside a river never lies below it.
                        let foot = c.level[i] + fx!("0.05") - (off - fx!("12")).max(Fx::ZERO) * fx!("0.07");
                        *z = (*z).min(c.level[i] + fx!("0.06") + bank).max(foot);
                    }
                }
                if !l.river[i] {
                    *z = (*z).max(fx!("0.05"));
                }
            }
        });
    }

    fn reach(&self, gate: &Gate) -> i32 {
        self.l.rampart_of(gate).filter(|r| r.is_range()).map_or(6, |r| r.plan.width.to_num())
    }

    /// The easiest track over a barrier through its gate.
    fn survey(&self, p: &Passage, slope: &[Fx]) -> Option<Axis> {
        let (g, l, z) = (&p.gate, self.l, &self.ground.z);
        let wall = l.rampart_of(g)?;
        if g.opening == Opening::Gorge {
            return None;
        }
        let limit = if wall.is_range() { wall.plan.width * fx!("1.05") + fx!("6") } else { fx!("9") };
        let far = limit.to_num::<i32>() + 38;
        let mut track: Vec<usize> = Vec::new();
        for left in [true, false] {
            let mut step = vec![SHUT; CELLS];
            for (i, _) in disc(g.cell, far) {
                if ((wall.side[i] > Fx::ZERO) == left || wall.off(i) < fx!("2.2")) && !l.water(i) {
                    let toil = Fx::ONE + slope[i] * 9 + z[i].max(Fx::ZERO) * fx!("0.36");
                    step[i] = toll(toil);
                }
            }
            step[g.cell] = TILE;
            let w = walk(SIDE, &step, &[g.cell], None);
            // Beside water there may be no room to come down all the way.
            let goal = [fx!("1"), fx!("0.7"), fx!("0.45"), fx!("0.25")].iter().find_map(|ease| {
                let reached = |i: &usize| wall.off(*i) > limit * *ease && w.cost[*i] != SHUT;
                disc(g.cell, far).map(|(i, _)| i).filter(reached).min_by_key(|&i| (w.cost[i], i))
            })?;
            let mut path = w.path(goal);
            if track.is_empty() {
                track = path;
            } else {
                path.reverse();
                track.extend_from_slice(&path[1..]);
            }
        }
        let rough: Vec<V2> = track.iter().map(|&i| place(i)).collect();
        let points: Vec<V2> = ease(&ease(&rough, 4), 4).into_iter().step_by(2).collect();
        let line = Line::new(points);
        let heights: Vec<(Fx, Fx)> = line
            .points
            .iter()
            .scan((Fx::ZERO, line.first()), |(s, last), q| {
                *s += q.sub(*last).len();
                *last = *q;
                Some((*s, z[cell_under(*q)]))
            })
            .collect();
        let floor = heights
            .iter()
            .map(|(s, _)| {
                let low = heights.iter().map(|(t, h)| *h + fx!("0.24") * (*s - *t).abs()).min().unwrap_or(Fx::ZERO);
                (*s, low)
            })
            .collect();
        Some(Axis { line, floor })
    }

    fn carve(&mut self, k: usize) {
        let l = self.l;
        let ragged = self.noise(fx!("0.15"), 63 + k as u32, 3);
        let Terrain { z, ford, passages, .. } = &mut self.ground;
        let p = &mut passages[k];
        let (g, extra) = (p.gate, p.extra);
        let half = Fx::from_num(g.opening.width()) / 2 - fx!("0.4") + extra;
        let Some(wall) = l.rampart_of(&g) else {
            let Some(c) = l.course_at(g.cell) else { return };
            let reach = Fx::from_num(g.opening.width()) / 2 + extra;
            let mut wading = Vec::new();
            for (i, d2) in disc(g.cell, 20) {
                let along = (c.along[i] - c.along[g.cell]).abs();
                if along > reach + fx!("3") || l.sea[i] || l.lake[i] {
                    continue;
                }
                if l.river[i] && along < reach + fx!("0.8") && d2 < 14 * 14 {
                    wading.push(i);
                    ford[i] = true;
                    z[i] = c.level[i] - fx!("0.10");
                } else if !l.river[i] {
                    z[i] = z[i].min(c.level[i] + fx!("0.05") + fx!("0.2") * (c.off(i) - c.half[i]).max(Fx::ZERO));
                }
            }
            p.closing = wading;
            return;
        };
        let mut off = vec![FAR; CELLS];
        if g.opening == Opening::Gorge {
            let Some(c) = l.course_at(g.cell) else { return };
            let bank = if c.side[g.cell] < Fx::ZERO { -Fx::ONE } else { Fx::ONE };
            let half = fx!("1.9") + extra / 2;
            for (i, _) in disc(g.cell, wall.plan.width.to_num::<i32>() + 22) {
                let side = c.side[i] * bank;
                if side <= Fx::ZERO || l.water(i) {
                    continue;
                }
                let d = (side - (c.half[i] + fx!("2.6") + extra / 2)).abs() - half;
                let floor = c.level[i] + fx!("0.12");
                if d < 7 {
                    z[i] = z[i].min(floor + fx!("0.95") * d.max(Fx::ZERO));
                }
                if d < Fx::ZERO {
                    z[i] = z[i].max(floor - fx!("0.02"));
                }
                off[i] = d;
            }
            p.off = off;
            return;
        }
        let Some(axis) = &p.axis else { return };
        let mut near = vec![false; CELLS];
        for q in &axis.line.points {
            for (i, _) in disc(cell_under(*q), 15) {
                near[i] = true;
            }
        }
        for i in (0..CELLS).filter(|&i| near[i] && !l.water(i)) {
            let at = axis.line.near(place(i));
            let far = at.side.abs() - half;
            let d = if far > Fx::ONE { far + ragged.at(place(i)) * fx!("0.9") } else { far };
            let floor = crate::math::spline(&axis.floor, at.along);
            if d < 13 {
                z[i] = z[i].min(floor + fx!("0.85") * d.max(Fx::ZERO));
            }
            if d < 4 {
                z[i] = z[i].max(floor - fx!("0.30") * d.max(Fx::ZERO) - fx!("0.02"));
            }
            off[i] = d;
        }
        p.off = off;
    }

    /// A hillock that looks down on the gate, with a level top for a castle.
    fn raise_knoll(&mut self, k: usize) {
        let l = self.l;
        let g = self.ground.passages[k].gate;
        let Some(wall) = l.rampart_of(&g) else { return };
        let p = &self.ground.passages[k];
        if p.off.is_empty() {
            return;
        }
        let z = &self.ground.z;
        let clear = |i: usize| {
            in_play(i, 5)
                && !l.water(i)
                && p.off[i] > fx!("4.2")
                && wall.off(i) > 6
                && self.town[i] > 16
                && disc(i, 4).all(|(j, _)| !l.water(j))
                && self.ground.passages.iter().all(|o| gap2(o.gate.cell, i) > 36)
                && l.ramparts.iter().all(|r| r.plan.open || r.off(i) > 6)
        };
        let best = disc(g.cell, 14).filter(|&(i, d2)| d2 >= 25 && clear(i)).min_by_key(|&(i, d2)| {
            let (lo, hi) = disc(i, 3).map(|(j, _)| z[j]).fold((Fx::MAX, Fx::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
            (hi - lo + root(d2) * fx!("0.09"), i)
        });
        let Some((at, _)) = best else { return };
        let level = disc(at, 3).map(|(j, _)| z[j]).sum::<Fx>() / disc(at, 3).count() as i64 + fx!("0.75");
        let off = self.ground.passages[k].off.clone();
        for (i, d2) in disc(at, 7) {
            if l.water(i) || self.ground.ford[i] {
                continue;
            }
            let z = &mut self.ground.z[i];
            let mound = smoothstep(fx!("7"), fx!("2.9"), root(d2)) * smoothstep(Fx::ZERO, fx!("2.5"), off[i].min(FAR));
            *z += (level - *z) * mound;
        }
        self.ground.passages[k].knoll = Some(at);
    }

    /// A barrier is the edge of higher country on this side of it.
    fn high_side(&self, k: usize) -> Fx {
        let (l, r) = (self.l, &self.l.ramparts[k]);
        if let Some(rise) = l.plan.rises.iter().find(|rise| rise.barrier == k) {
            return if rise.left { Fx::ONE } else { -Fx::ONE };
        }
        let mean = |left: bool| {
            let band = || (0..CELLS).filter(|&i| r.runs(i) && !l.water(i) && r.off(i) > 6 && r.off(i) < 26 && (r.side[i] > Fx::ZERO) == left);
            band().map(|i| self.ground.z[i]).sum::<Fx>() / band().count().max(1) as i64
        };
        if mean(true) >= mean(false) { Fx::ONE } else { -Fx::ONE }
    }

    /// For each piece of country, the barriers it lies on the high side of, as bits.
    fn high_faces(&self) -> Vec<u32> {
        let mut high = vec![0; self.ground.face_sizes.len()];
        for (k, r) in self.l.ramparts.iter().enumerate() {
            let mut votes = vec![0i32; high.len()];
            for i in (0..CELLS).filter(|&i| self.ground.faces[i] != 0 && r.off(i) < 40 && r.runs(i)) {
                votes[self.ground.faces[i] as usize] += if r.side[i] * self.uphill[k] > Fx::ZERO { 1 } else { -1 };
            }
            for (bits, vote) in high.iter_mut().zip(votes) {
                *bits |= u32::from(vote > 0) << k;
            }
        }
        high
    }

    fn look(&mut self) {
        let slope = drop(self.crew, &self.ground.z);
        let (l, ford) = (self.l, &self.ground.ford);
        self.ground.walkable = (0..CELLS)
            .map(|i| slope[i] <= CLIFF && !l.sea[i] && !l.lake[i] && (!l.river[i] || ford[i]))
            .collect();
    }

    /// For each barrier, the cheapest unbroken chain of cells from end to end.
    /// Crag costs almost nothing, open ground a lot, so the chain follows the
    /// rock that is already there.
    fn trace_divide(&mut self) {
        let l = self.l;
        let bent = self.noise(fx!("0.10"), 68, 3);
        let Terrain { z, walkable, passages, .. } = &self.ground;
        let (mut all, mut owner) = (vec![false; CELLS], self.owner.clone());
        let mut order: Vec<usize> = (0..l.ramparts.len()).filter(|&k| !l.ramparts[k].plan.open).collect();
        order.sort_by_key(|&k| (std::cmp::Reverse(l.ramparts[k].length), k));
        let mut chains: Vec<(usize, Vec<usize>)> = Vec::new();
        for k in order {
            let r = &l.ramparts[k];
            let gates: Vec<&Passage> = passages.iter().filter(|p| p.gate.on == On::Barrier(k) && !p.off.is_empty()).collect();
            let half = if r.is_range() { r.plan.width * fx!("0.55") + fx!("5") } else { fx!("6") };
            let root_at = r.plan.line.first();
            let band = |i: usize| {
                (r.off(i) < half && (r.along[i] > Fx::ONE || r.off(i) < 6))
                    || (r.plan.rooted && l.warp[i].sub(root_at).len2() < 44 * 44)
            };
            let step = self.crew.grid(SIDE, |x, y| {
                let i = y * SIDE + x;
                if !band(i) {
                    return SHUT;
                }
                let base = if walkable[i] {
                    fx!("1.3") + fx!("0.55") * (l.plan.crest * fx!("0.9") - z[i]).max(Fx::ZERO)
                } else {
                    fx!("0.16")
                };
                let wild = Fx::ONE + fx!("1.5") * (bent.at(spot(x, y)) + fx!("0.35")).clamp(Fx::ZERO, fx!("1.4"));
                let mut c = base * wild + r.off(i) * fx!("0.02");
                for p in &gates {
                    if p.off[i] < fx!("1.2") {
                        let near = gap2(i, p.gate.cell) < (p.gate.opening.width() + 5).pow(2);
                        c = if near { fx!("0.5") } else { fx!("14") };
                    }
                }
                toll(c)
            });
            // A barrier may leave the lattice and come back; each stretch has
            // to end on water, on the rim or on another barrier.
            let (stretch, sizes) = pieces(SIDE, &step.iter().map(|s| *s != SHUT).collect::<Vec<bool>>());
            let mut chain: Vec<usize> = Vec::new();
            for id in 1..sizes.len() as u32 {
                let own: Vec<usize> = (0..CELLS).filter(|&i| stretch[i] == id).collect();
                if !own.iter().any(|&i| in_play(i, 0)) {
                    continue;
                }
                let stops = |start: bool| -> Vec<usize> {
                    let rooted = r.plan.rooted && start;
                    let found: Vec<usize> = own
                        .iter()
                        .copied()
                        .filter(|&i| {
                            let (x, y) = xy(i);
                            let rim = x == 0 || y == 0 || x == SIDE - 1 || y == SIDE - 1;
                            all[i] || (!rooted && (l.water(i) || rim))
                        })
                        .collect();
                    let rank = |i: usize| if start { r.along[i] } else { r.length - r.along[i] };
                    let least = found.iter().map(|&i| rank(i)).min().unwrap_or(Fx::ZERO);
                    found.into_iter().filter(|&i| rank(i) <= least + fx!("5")).collect()
                };
                let (from, to) = (stops(true), stops(false));
                let w = walk(SIDE, &step, &from, None);
                if let Some(end) = to.into_iter().filter(|&i| w.cost[i] != SHUT).min_by_key(|&i| (w.cost[i], i)) {
                    chain.extend(w.path(end));
                }
            }
            for &i in &chain {
                owner[i] = k as u8;
                all[i] = true;
            }
            chains.push((k, chain));
        }
        for p in &mut self.ground.passages {
            let On::Barrier(k) = p.gate.on else { continue };
            p.closing.clear();
            let Some((_, chain)) = chains.iter().find(|c| c.0 == k) else { continue };
            if p.off.is_empty() {
                continue;
            }
            let near = (p.gate.opening.width() + 16).pow(2);
            let mut found: Vec<usize> = chain
                .iter()
                .filter(|&&i| gap2(i, p.gate.cell) < near + 60)
                .flat_map(|&i| beside(SIDE, i).chain([i]))
                .filter(|&i| p.off[i] <= fx!("1.1") && gap2(i, p.gate.cell) < near && !l.water(i))
                .collect();
            found.sort_unstable();
            found.dedup();
            p.closing = found;
        }
        let country: Vec<bool> = (0..CELLS).map(|i| !all[i] && !l.water(i) && in_play(i, 0)).collect();
        (self.ground.faces, self.ground.face_sizes) = pieces(SIDE, &country);
        self.ground.divide = all;
        self.owner = owner;
    }

    fn shut(&self) -> Vec<bool> {
        let mut shut = vec![false; CELLS];
        for p in &self.ground.passages {
            p.closing.iter().for_each(|&i| shut[i] = true);
        }
        shut
    }

    /// With every gate closed, the ground from which a walker could still reach
    /// two different countries.
    fn leaks(&self, shut: &[bool]) -> Option<Vec<bool>> {
        let g = &self.ground;
        let open: Vec<bool> = (0..CELLS).map(|i| g.walkable[i] && !shut[i] && in_play(i, 0)).collect();
        let (id, sizes) = pieces(SIDE, &open);
        // A brim that laps a tile or two over the divide is not a way down.
        let within: Vec<bool> = (0..CELLS).map(|i| open[i] && g.faces[i] != 0).collect();
        let (ground, extents) = pieces(SIDE, &within);
        let mut face = vec![0u32; sizes.len()];
        let mut leaky = vec![false; sizes.len()];
        for i in 0..CELLS {
            let f = g.faces[i];
            if within[i] && g.face_sizes[f as usize] >= LEAST_FACE && extents[ground[i] as usize] >= LEDGE {
                let k = id[i] as usize;
                leaky[k] |= face[k] != 0 && face[k] != f;
                face[k] = f;
            }
        }
        leaky.contains(&true).then(|| id.iter().map(|&k| leaky[k as usize]).collect())
    }

    /// Raise crags where the divide still lets people through. Returns whether
    /// it now holds.
    fn seal(&mut self) -> bool {
        const ROUNDS: usize = 14;
        self.look();
        self.trace_divide();
        let shut = self.shut();
        let before = self.ground.z.clone();
        let (height, girth) = (self.noise(fx!("0.07"), 64, 3), self.noise(fx!("0.09"), 67, 4));
        let l = self.l;
        let mut spare = vec![FAR; CELLS];
        for p in self.ground.passages.iter().filter(|p| !p.off.is_empty()) {
            for (i, _) in disc(p.gate.cell, self.reach(&p.gate) + 38) {
                spare[i] = spare[i].min(p.off[i]);
            }
        }
        let water: Vec<bool> = (0..CELLS).map(|i| l.water(i)).collect();
        let to_water = distance(self.crew, &water);
        let (owner, uphill, town) = (self.owner.clone(), self.uphill.clone(), self.town);
        // How high rock stands, and how far the land falls away behind it.
        let rock: Vec<(Fx, Fx)> = self.crew.grid(SIDE, |x, y| {
            let p = spot(x, y);
            (fx!("0.7") * height.at(p).abs(), fx!("24") + fx!("6") * height.at(p))
        });
        let foot: Vec<Fx> = {
            let near = distance(self.crew, &self.ground.divide);
            self.crew.grid(SIDE, |x, y| if near.squared[y * SIDE + x] <= 40 { girth.at(spot(x, y)).abs() } else { Fx::ZERO })
        };
        let above = self.high_faces();
        let faces = self.ground.faces.clone();
        for round in 0..ROUNDS {
            let Some(leaky) = self.leaks(&shut) else { return true };
            // Only the holes themselves at first, so that a range which already
            // stands is left as it is.
            let wide = round as i32 / 4;
            let near = grow(self.crew, &leaky, wide * wide);
            let beside = grow(self.crew, &leaky, 1);
            for i in 0..CELLS {
                // A scarp is one unbroken face; crags dotted along it would be teeth.
                let marked = near[i] || (beside[i] && self.on_scarp[i] && spare[i] > fx!("3"));
                if marked && self.ground.divide[i] && !shut[i] && !l.water(i) {
                    self.ground.crags[i] = true;
                }
            }
            let to = distance(self.crew, &self.ground.crags);
            let ford = &self.ground.ford;
            self.crew.rows(&mut self.ground.z, SIDE, |y, row| {
                for (x, z) in row.iter_mut().enumerate() {
                    let i = y * SIDE + x;
                    if to.squared[i] > 32 * 32 || l.water(i) || ford[i] {
                        continue;
                    }
                    let c = to.to[i] as usize;
                    let push = fx!("1.15") + rock[c].0 + fx!("0.13") * round as i64 + fx!("0.2") * (round as i64 - 5).max(0);
                    let k = usize::from(owner[c]);
                    let side = &l.ramparts[k].side;
                    let behind = match faces[i] {
                        0 => (side[i] - side[c]) * uphill[k] > Fx::ZERO,
                        f => above[f as usize] >> k & 1 == 1,
                    };
                    if behind && to.squared[i] > 1 {
                        // Behind the lip the ground stays high and falls away slowly.
                        let push = push - rock[c].0 + rock[i].0;
                        let run = rock[i].1;
                        let far = (to.at(i) - Fx::ONE).max(Fx::ZERO) / run;
                        if far >= Fx::ONE {
                            continue;
                        }
                        let clear = (spare[i] / 6).min((to_water.at(i) - Fx::ONE) / 8).min((town[i] - fx!("8")) / 9).clamp(Fx::ZERO, Fx::ONE);
                        *z = (*z).max(before[i] + push * clear * smoothstep(Fx::ONE, Fx::ZERO, far));
                        continue;
                    }
                    let width = (fx!("2.3") + fx!("3.4") * foot[i]).min(push * 2);
                    let d = to.at(i) / width;
                    if d >= Fx::ONE {
                        continue;
                    }
                    // Broad on top and steep at the foot: a crag, not a blade.
                    let t = Fx::ONE - d * d;
                    let mut keep = spare[c] / fx!("1.4") + fx!("0.3");
                    if round > 5 && spare[c] > fx!("0.2") {
                        keep += fx!("0.8");
                    }
                    *z = (*z).max(before[i] + push * keep.clamp(Fx::ZERO, Fx::ONE) * t);
                }
            });
            self.look();
        }
        self.leaks(&shut).is_none()
    }

    /// Gates nobody could walk through.
    fn shut_gates(&self) -> Vec<usize> {
        (0..self.ground.passages.len()).filter(|&k| !self.lets_through(&self.ground.passages[k])).collect()
    }

    fn lets_through(&self, p: &Passage) -> bool {
        let g = p.gate;
        let (reach, enough): (i32, usize) = if g.on == On::River { (22, 25) } else { (self.reach(&g) + 13, 40) };
        let side = |i: usize| -> Fx {
            match self.l.rampart_of(&g) {
                Some(r) => {
                    if r.off(i) > 4 { r.side[i] } else { Fx::ZERO }
                }
                None => self.l.course_at(g.cell).map_or(Fx::ZERO, |c| if c.off(i) > c.half[i] + fx!("1") { c.side[i] } else { Fx::ZERO }),
            }
        };
        let mut seen = vec![false; CELLS];
        for &start in &p.closing {
            if seen[start] || !self.ground.walkable[start] {
                continue;
            }
            let (mut left, mut right) = (0, 0);
            let mut stack = vec![start];
            seen[start] = true;
            while let Some(i) = stack.pop() {
                left += usize::from(side(i) > Fx::ZERO);
                right += usize::from(side(i) < Fx::ZERO);
                for j in beside(SIDE, i) {
                    if !seen[j] && self.ground.walkable[j] && gap2(j, g.cell) < reach * reach {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            if left > enough && right > enough {
                return true;
            }
        }
        false
    }
}

pub fn cell_under(p: V2) -> usize {
    let at = |v: Fx| (v.floor().to_num::<i32>() + APRON as i32).clamp(0, SIDE as i32 - 1) as usize;
    at(p.y) * SIDE + at(p.x)
}

/// Moving average that keeps the ends where they are.
fn ease(points: &[V2], reach: usize) -> Vec<V2> {
    (0..points.len())
        .map(|k| {
            let r = reach.min(k).min(points.len() - 1 - k);
            let span = &points[k - r..=k + r];
            span.iter().fold(V2::ZERO, |a, p| a.add(*p)).scale(Fx::ONE / span.len() as i64)
        })
        .collect()
}
