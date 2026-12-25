//! Solves the starting places on a coarse graph of the plan, before any ground
//! is raised. A plan that cannot seat its players fairly dies here.

use super::crew::Crew;
use super::grid::*;
use super::layout::{Gate, Layout, can_open};
use super::theatre::{Dice, On, Opening};
use crate::fx;
use crate::math::Fx;

const BLOCK: usize = 4;
const COARSE: usize = SIDE / BLOCK;

#[derive(Clone, Default)]
pub struct Seating {
    /// In order round the city, so any run of neighbours can be one team.
    pub seats: Vec<usize>,
    pub city: usize,
}

struct Graph {
    step: Vec<u32>,
    /// The barrier that shuts each block, or the river.
    shut_by: Vec<Option<On>>,
}

fn middle(block: usize) -> usize {
    let (x, y) = (block % COARSE, block / COARSE);
    (y * BLOCK + BLOCK / 2) * SIDE + x * BLOCK + BLOCK / 2
}

fn graph(crew: Crew, l: &Layout) -> Graph {
    let afloat = !l.plan.isles.is_empty();
    let cells = crew.grid(COARSE, |bx, by| {
        let block = by * COARSE + bx;
        let centre = middle(block);
        if !in_play(centre, 0) {
            return (SHUT, None);
        }
        let mut wet = 0;
        let mut shut = None;
        for (dx, dy) in (0..BLOCK).flat_map(|dy| (0..BLOCK).map(move |dx| (dx, dy))) {
            let i = (by * BLOCK + dy) * SIDE + bx * BLOCK + dx;
            wet += u32::from(l.sea[i]);
            if l.sea[i] {
                continue;
            }
            if l.lake[i] {
                return (SHUT, None);
            }
            for (k, r) in l.ramparts.iter().enumerate() {
                if !r.plan.open && r.runs(i) && r.off(i) < fx!("1.6") {
                    shut = Some(On::Barrier(k));
                }
            }
            if l.river[i] {
                shut = Some(On::River);
            }
        }
        if wet > 8 {
            return (if afloat { TILE * 4 / 5 } else { SHUT }, None);
        }
        let hills: Fx = l
            .ramparts
            .iter()
            .filter(|r| r.is_range())
            .map(|r| super::noise::hump(r.off(centre) / r.plan.width) * r.plan.lift)
            .sum();
        let ground = TILE + (hills * 300).to_num::<u32>();
        // Boarding and landing take time.
        let ground = if wet > 0 && afloat { ground + 3 * TILE } else { ground };
        (if shut.is_some() { SHUT } else { ground }, shut)
    });
    Graph { step: cells.iter().map(|c| c.0).collect(), shut_by: cells.iter().map(|c| c.1).collect() }
}

fn open_gate(step: &mut [u32], cell: usize) {
    let (x, y) = xy(cell);
    let (bx, by) = ((x / BLOCK) as i32, (y / BLOCK) as i32);
    for (dx, dy) in (-2..=2).flat_map(|dy| (-2i32..=2).map(move |dx| (dx, dy))) {
        let (nx, ny) = (bx + dx, by + dy);
        if nx < 0 || ny < 0 || nx >= COARSE as i32 || ny >= COARSE as i32 {
            continue;
        }
        let block = ny as usize * COARSE + nx as usize;
        if gap2(middle(block), cell) <= 49 && in_play(middle(block), 0) {
            step[block] = step[block].min(TILE * 3 / 2);
        }
    }
}

pub fn solve(crew: Crew, l: &mut Layout, dry: &[bool], isle: &[u8], players: usize, dice: &mut Dice) -> Option<Seating> {
    let Graph { mut step, shut_by } = graph(crew, l);
    for g in &l.gates {
        open_gate(&mut step, g.cell);
    }
    if l.plan.isles.is_empty() {
        join_up(l, &mut step, &shut_by)?;
    }
    let field = field(crew, l, dry, isle, &step, players, dice)?;
    let costs: Vec<Vec<u32>> = crew.map(&field.blocks, |&b| {
        let w = walk(COARSE, &step, &[b], None);
        field.blocks.iter().map(|&t| if w.cost[t] == SHUT { SHUT } else { w.cost[t] * BLOCK as u32 / TILE }).collect()
    });
    let cities = cities(&field, &costs);
    let hunt = Hunt { costs: &costs, group_of: &field.group_of, shares: &field.shares, players };
    let starts: Vec<(usize, u32)> =
        cities.iter().flat_map(|&c| (0..5).map(move |_| c)).map(|c| (c, dice.0.next_u32())).collect();
    let best = crew
        .map(&starts, |&(city, seed)| hunt.climb(city, &mut Dice(crate::rng::Rng::new(seed))))
        .into_iter()
        .zip(&starts)
        .filter_map(|(got, start)| got.map(|(score, set)| (score, start.0, set)))
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)).then_with(|| b.2.cmp(&a.2)))?;
    let (_, city, set) = best;
    if !hunt.fair(city, &set) {
        return None;
    }
    let hub = middle(field.blocks[city]);
    let mut seats: Vec<usize> = set.iter().map(|&k| middle(field.blocks[k])).collect();
    seats.sort_by_key(|&s| bearing(hub, s));
    let turn = dice.below(players);
    seats.rotate_left(turn);
    Some(Seating { seats, city: hub })
}

/// Order round a point: grows with the angle, without computing one.
pub fn bearing(from: usize, to: usize) -> Fx {
    let ((ax, ay), (bx, by)) = (xy(from), xy(to));
    let (dx, dy) = (Fx::from_num(bx as i32 - ax as i32), Fx::from_num(by as i32 - ay as i32));
    let span = dx.abs() + dy.abs();
    if span == Fx::ZERO {
        return Fx::ZERO;
    }
    let t = dy / span;
    if dx < Fx::ZERO { Fx::from_num(2) - t } else if t < Fx::ZERO { Fx::from_num(4) + t } else { t }
}

/// Add a crossing wherever a large piece of country is still cut off.
fn join_up(l: &mut Layout, step: &mut [u32], shut_by: &[Option<On>]) -> Option<()> {
    const LARGE: u32 = 56;
    for _ in 0..12 {
        let open: Vec<bool> = step.iter().map(|s| *s != SHUT).collect();
        let (id, sizes) = pieces(COARSE, &open);
        if sizes.iter().filter(|&&n| n >= LARGE).count() <= 1 {
            return Some(());
        }
        let mut best: Option<(i32, usize, On)> = None;
        for (block, on) in shut_by.iter().enumerate() {
            let Some(on) = *on else { continue };
            let cell = middle(block);
            if !in_play(cell, 14) {
                continue;
            }
            let mut seen = 0;
            let two = disc_blocks(block, 2).any(|b| {
                let k = id[b];
                if k == 0 || sizes[k as usize] < LARGE {
                    return false;
                }
                let other = seen != 0 && seen != k;
                seen = k;
                other
            });
            let Some(at) = two.then(|| disc(cell, 4).filter(|(i, _)| can_open(l, on, *i)).min_by_key(|(i, d)| (*d, *i))).flatten() else {
                continue;
            };
            let clear = l.gates.iter().map(|g| gap2(g.cell, at.0)).min().unwrap_or(i32::MAX);
            if clear > 14 * 14 && best.is_none_or(|b| clear > b.0) {
                best = Some((clear, at.0, on));
            }
        }
        let (_, cell, on) = best?;
        let opening = if on == On::River { Opening::Ford } else { Opening::Pass };
        l.gates.push(Gate { on, opening, cell });
        open_gate(step, cell);
    }
    None
}

fn disc_blocks(block: usize, r: i32) -> impl Iterator<Item = usize> {
    let (x, y) = ((block % COARSE) as i32, (block / COARSE) as i32);
    (-r..=r).flat_map(move |dy| (-r..=r).map(move |dx| (x + dx, y + dy))).filter(|&(x, y)| x >= 0 && y >= 0 && x < COARSE as i32 && y < COARSE as i32).map(|(x, y)| y as usize * COARSE + x as usize)
}

/// Well-spread blocks with room for a town.
struct Field {
    blocks: Vec<usize>,
    /// The home each block belongs to; `NEUTRAL` blocks only suit the city.
    group_of: Vec<usize>,
    /// Seats every home must hold.
    shares: Vec<usize>,
}

const NEUTRAL: usize = usize::MAX;
/// Tiles from the sea within which an islander settles.
const COASTAL: Fx = fx!("19");

fn field(crew: Crew, l: &Layout, dry: &[bool], isle: &[u8], step: &[u32], players: usize, dice: &mut Dice) -> Option<Field> {
    let lake = distance(crew, &l.lake);
    let afloat = !l.plan.isles.is_empty();
    let roomy = |block: usize, coast: Fx, ease: Fx| {
        let i = middle(block);
        step[block] != SHUT
            && dry[i]
            && in_play(i, 24)
            && l.shore[i] > coast
            && lake.at(i) > 10
            && l.courses.iter().all(|c| c.off(i) > c.half[i] + fx!("8"))
            && l.ramparts.iter().all(|r| {
                let clear = match (r.is_range(), r.plan.open) {
                    (true, false) => (r.plan.width * fx!("0.72")).max(fx!("17")),
                    (true, true) => r.plan.width * fx!("0.55") * ease,
                    (false, _) => fx!("15"),
                };
                r.off(i) > clear
            })
            && l.regions.iter().all(|r| l.warp[i].sub(r.at).len() > (r.radius + fx!("9")) * ease)
    };
    let mut homes: Vec<(usize, Option<u8>, usize)> = if afloat {
        let settled = l.plan.isles.iter().enumerate().filter(|(_, i)| i.seats > 0);
        settled.enumerate().map(|(g, (k, i))| (g, Some(k as u8), i.seats)).collect()
    } else {
        vec![(0, None, players)]
    };
    let shares: Vec<usize> = homes.iter().map(|h| h.2).collect();
    if afloat {
        let spare = l.plan.isles.iter().enumerate().filter(|(_, i)| i.seats == 0);
        homes.extend(spare.map(|(k, _)| (NEUTRAL, Some(k as u8), 0)));
    }
    let mut out = Field { blocks: Vec::new(), group_of: Vec::new(), shares };
    let coast = if afloat { fx!("11") } else { fx!("13") };
    for (group, home, share) in homes {
        let (coast, ease) = if group == NEUTRAL { (fx!("7"), Fx::ZERO) } else { (coast, Fx::ONE) };
        let room: Vec<usize> = (0..COARSE * COARSE)
            .filter(|&b| home.is_none_or(|h| isle[middle(b)] == h) && roomy(b, coast, ease))
            // Whoever lives on an isle needs a harbour, and that beside his town.
            .filter(|&b| !afloat || group == NEUTRAL || l.shore[middle(b)] < COASTAL)
            .collect();
        if room.len() < share.max(1) {
            if share > 0 {
                return None;
            }
            continue;
        }
        let want = match (group, home) {
            (NEUTRAL, _) => 4,
            (_, None) => 48 + 6 * players,
            _ => (6 * share + 6).min(40),
        };
        let mut gap = vec![i32::MAX; room.len()];
        let mut next = dice.below(room.len());
        for _ in 0..want.min(room.len()) {
            out.blocks.push(room[next]);
            out.group_of.push(group);
            for (k, &b) in room.iter().enumerate() {
                gap[k] = gap[k].min(gap2(middle(b), middle(room[next])));
            }
            next = (0..room.len()).max_by_key(|&k| (gap[k], std::cmp::Reverse(k)))?;
            if gap[next] == 0 {
                break;
            }
        }
    }
    Some(out)
}

/// Candidate middles for the map: neutral isles when there are any, else the
/// blocks whose farthest corner is closest.
fn cities(field: &Field, costs: &[Vec<u32>]) -> Vec<usize> {
    let neutral = field.shares.len() > 1 && field.group_of.contains(&NEUTRAL);
    let mut by_reach: Vec<(u32, usize)> = (0..field.blocks.len())
        .filter(|&k| !neutral || field.group_of[k] == NEUTRAL)
        .map(|k| (costs[k].iter().copied().filter(|c| *c != SHUT).max().unwrap_or(SHUT), k))
        .collect();
    by_reach.sort_unstable();
    by_reach.into_iter().take(14).map(|(_, k)| k).collect()
}

/// How unlike the ways to the nearest enemy and to the city may be, in percent.
const ENEMY_SPREAD: i64 = 14;
const CITY_SPREAD: i64 = 26;

/// Distance to an enemy that feels comfortable, by number of players.
const ROOMY: [u32; super::MOST_PLAYERS + 1] = [220, 220, 220, 180, 155, 135, 120, 108, 98];

struct Hunt<'a> {
    costs: &'a [Vec<u32>],
    group_of: &'a [usize],
    shares: &'a [usize],
    players: usize,
}

impl Hunt<'_> {
    /// Nearest-enemy cost of every seat. A lone player has all the room he wants.
    fn nearest(&self, set: &[usize]) -> impl Iterator<Item = u32> {
        set.iter().map(move |&a| set.iter().filter(|&&b| b != a).map(|&b| self.costs[a][b]).min().unwrap_or(ROOMY[1]))
    }

    fn spread(values: impl Iterator<Item = u32>) -> (u32, u32) {
        values.fold((u32::MAX, 0), |(lo, hi), v| (lo.min(v), hi.max(v)))
    }

    fn score(&self, city: usize, set: &[usize]) -> i64 {
        let (near, far) = Self::spread(self.nearest(set));
        let (close, wide) = Self::spread(set.iter().map(|&s| self.costs[city][s]));
        if far == SHUT || wide == SHUT || set.contains(&city) {
            return i64::MIN;
        }
        let mean = Self::spread(set.iter().map(|&a| set.iter().map(|&b| self.costs[a][b]).sum::<u32>() / self.players as u32));
        let (near, far, close, wide) = (i64::from(near), i64::from(far), i64::from(close), i64::from(wide));
        // Past a comfortable distance only evenness counts.
        let roomy = [220, 220, 220, 180, 155, 135, 120, 108, 98][self.players.min(8)];
        // What `fair` turns down is worth any other virtue.
        let over = |gap: i64, of: i64, percent: i64| (gap * 100 - of * percent).max(0);
        let unfair = over(far - near, far, ENEMY_SPREAD) + over(wide - close, wide, CITY_SPREAD);
        near.min(roomy) * 20 - unfair * 4 - (far - near) * 16 - (wide - close) * 14 - i64::from(mean.1 - mean.0) * 4 + close.min(60) * 8
    }

    fn climb(&self, city: usize, dice: &mut Dice) -> Option<(i64, Vec<usize>)> {
        let mut set = Vec::with_capacity(self.players);
        for (g, share) in self.shares.iter().enumerate() {
            let mut own: Vec<usize> = (0..self.costs.len()).filter(|&k| self.group_of[k] == g && k != city).collect();
            dice.shuffle(&mut own);
            set.extend(own.into_iter().take(*share));
        }
        if set.len() != self.players {
            return None;
        }
        let mut now = self.score(city, &set);
        loop {
            let mut best = (now, 0, set[0]);
            for slot in 0..set.len() {
                let old = set[slot];
                for k in 0..self.costs.len() {
                    if self.group_of[k] == self.group_of[old] && !set.contains(&k) {
                        set[slot] = k;
                        let s = self.score(city, &set);
                        if s > best.0 {
                            best = (s, slot, k);
                        }
                    }
                }
                set[slot] = old;
            }
            if best.0 <= now {
                break;
            }
            now = best.0;
            set[best.1] = best.2;
        }
        (now > i64::MIN).then_some((now, set))
    }

    fn fair(&self, city: usize, set: &[usize]) -> bool {
        let (near, far) = Self::spread(self.nearest(set));
        let (close, wide) = Self::spread(set.iter().map(|&s| self.costs[city][s]));
        near >= 44 && close >= 34 && i64::from(far - near) * 100 <= i64::from(far) * ENEMY_SPREAD && i64::from(wide - close) * 100 <= i64::from(wide) * CITY_SPREAD
    }
}
