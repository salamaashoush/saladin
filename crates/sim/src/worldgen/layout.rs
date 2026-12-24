//! The plan square laid over the map: where the sea, rivers and barriers run,
//! which cell each crossing takes, and where the players start.

use super::crew::Crew;
use super::grid::*;
use super::line::{Near, heading};
use super::noise::{Noise, Outline, smoothstep};
use super::seating::{self, Seating};
use super::theatre::{Barrier, Country, Dice, On, Opening, Plan, Wall};
use crate::fx;
use crate::math::{Fx, V2, dist2};

pub struct Course {
    /// Signed distance from the middle of the stream, in plan units.
    pub side: Vec<Fx>,
    pub along: Vec<Fx>,
    pub level: Vec<Fx>,
    /// Half the width of the water at each cell's reach.
    pub half: Vec<Fx>,
    pub length: Fx,
    /// The deepest cells from source to mouth, once for each stretch of the
    /// course that crosses the lattice.
    pub threads: Vec<Vec<usize>>,
}

impl Course {
    /// Between the source and the mouth.
    pub fn runs(&self, i: usize) -> bool {
        self.along[i] > Fx::ONE && self.along[i] < self.length - Fx::ONE
    }

    pub fn off(&self, i: usize) -> Fx {
        if self.runs(i) { self.side[i].abs() } else { Fx::from_num(999) }
    }
}

pub struct Rampart {
    pub plan: Barrier,
    pub side: Vec<Fx>,
    pub along: Vec<Fx>,
    pub length: Fx,
}

impl Rampart {
    pub fn runs(&self, i: usize) -> bool {
        self.along[i] > fx!("0.5") && self.along[i] < self.length - fx!("0.5")
    }

    pub fn is_range(&self) -> bool {
        self.plan.wall == Wall::Range
    }

    pub fn off(&self, i: usize) -> Fx {
        self.side[i].abs()
    }
}

#[derive(Clone, Copy)]
pub struct Gate {
    pub on: On,
    pub opening: Opening,
    pub cell: usize,
}

pub struct Region {
    pub country: Country,
    pub at: V2,
    pub radius: Fx,
    /// One well inside, zero outside.
    pub share: Vec<Fx>,
}

pub struct Layout {
    pub plan: Plan,
    pub seed: u32,
    pub warp: Vec<V2>,
    /// The way the wind blows, on the map.
    pub wind: V2,
    pub sea: Vec<bool>,
    pub lake: Vec<bool>,
    pub salt: Vec<bool>,
    pub river: Vec<bool>,
    pub lake_level: Vec<Fx>,
    /// Tiles from each dry cell to the sea.
    pub shore: Vec<Fx>,
    pub courses: Vec<Course>,
    pub ramparts: Vec<Rampart>,
    /// Height of the tablelands above the plains.
    pub rise: Vec<Fx>,
    /// How easily the ground erodes, one for plain rock.
    pub soft: Vec<Fx>,
    pub regions: Vec<Region>,
    pub gates: Vec<Gate>,
    pub seating: Seating,
}

impl Layout {
    pub fn water(&self, i: usize) -> bool {
        self.sea[i] || self.lake[i] || self.river[i]
    }

    /// The trunk river closest to a cell.
    pub fn threads(&self) -> impl Iterator<Item = &Vec<usize>> {
        self.courses.iter().flat_map(|c| &c.threads)
    }

    pub fn course_at(&self, i: usize) -> Option<&Course> {
        self.courses.iter().min_by_key(|c| c.off(i))
    }

    pub fn river_level(&self, i: usize) -> Fx {
        self.course_at(i).map_or(Fx::ZERO, |c| c.level[i])
    }

    pub fn rampart_of(&self, gate: &Gate) -> Option<&Rampart> {
        match gate.on {
            On::Barrier(k) => Some(&self.ramparts[k]),
            On::River => None,
        }
    }
}

/// `None` when the plan cannot be played: the cheap place to find out.
pub fn lay(crew: Crew, plan: Plan, players: usize, seed: u32, dice: &mut Dice) -> Option<Layout> {
    let noise = |freq: Fx, salt: u32, octaves: u32| Noise::new(freq, seed.wrapping_add(salt), octaves);
    let turned = heading(dice.about(fx!("0.067")) + Fx::from_num(dice.below(4) as i32) / 4);
    let mirror = if dice.chance(50) { Fx::ONE } else { -Fx::ONE };
    let isles = !plan.isles.is_empty();
    let sway = if isles { fx!("13") } else { fx!("24") };
    let warp = {
        let (a, b) = (noise(fx!("0.011"), 1, 4), noise(fx!("0.045"), 2, 4));
        let (c, d) = (noise(fx!("0.012"), 3, 4), noise(fx!("0.05"), 4, 4));
        crew.grid(SIDE, |x, y| {
            let p = spot(x, y);
            let q = V2::new(p.x - fx!("192"), (p.y - fx!("192")) * mirror);
            V2::new(
                q.x * turned.x + q.y * turned.y + fx!("192") + a.at(p) * sway + b.at(p) * 7,
                q.y * turned.x - q.x * turned.y + fx!("192") + c.at(p) * sway * fx!("0.8") + d.at(p) * 4,
            )
        })
    };
    let wind = V2::new(turned.x, turned.y * mirror);

    let (sea, isle) = seas(crew, &plan, &warp, seed);
    let dry: Vec<bool> = sea.iter().map(|s| !s).collect();
    let shore: Vec<Fx> = if sea.contains(&true) {
        let d = distance(crew, &sea);
        crew.grid(SIDE, |x, y| d.at(y * SIDE + x))
    } else {
        vec![Fx::from_num(200); CELLS]
    };

    let mut courses: Vec<Course> = plan
        .trunks
        .iter()
        .enumerate()
        .map(|(k, trunk)| {
            let near = trunk.line.trace(crew, SIDE, &warp, Fx::MAX / 4);
            let length = trunk.line.length();
            let bank = noise(fx!("0.07"), 51 + k as u32, 4);
            let swell = noise(fx!("0.035"), 57 + k as u32, 2);
            Course {
                side: crew.grid(SIDE, |x, y| near[y * SIDE + x].side + bank.at(spot(x, y)) * fx!("3.2")),
                along: near.iter().map(|n| n.along).collect(),
                level: near.iter().map(|n| level_at(&trunk.fall, n.along / length)).collect(),
                half: crew.grid(SIDE, |x, y| {
                    let s = near[y * SIDE + x].along;
                    let grown = fx!("0.62") + fx!("0.85") * (s / length);
                    let pool = Fx::ONE + swell.xy(s, fx!("3")) * fx!("0.55");
                    (trunk.width / 2 * grown * pool).max(fx!("1.05"))
                }),
                length,
                threads: Vec::new(),
            }
        })
        .collect();

    let mut lake = vec![false; CELLS];
    let mut salt = vec![false; CELLS];
    let mut lake_level = vec![Fx::ZERO; CELLS];
    let shape = Outline(noise(fx!("0.034"), 8, 4));
    let coves = Outline(noise(fx!("0.083"), 19, 3));
    // Where each course stands still: from, to, and the point whose level holds.
    let mut pools: Vec<Vec<(Fx, Fx, Fx)>> = vec![Vec::new(); courses.len()];
    for basin in &plan.basins {
        let feeder = plan
            .trunks
            .iter()
            .enumerate()
            .map(|(k, t)| (k, t.line.near(basin.at)))
            .min_by_key(|(_, n)| n.side.abs());
        let level = basin.level.or_else(|| {
            feeder.map(|(k, n)| level_at(&plan.trunks[k].fall, n.along / plan.trunks[k].line.length()))
        })?;
        let still = |i: usize| {
            let q = warp[i].sub(basin.at);
            let (a, b) = (q.x / basin.radius.x, q.y / basin.radius.y);
            if a.abs() > 2 || b.abs() > 2 || sea[i] {
                return false;
            }
            let t = Fx::ONE - shape.at(place(i)) * fx!("0.64") - coves.at(place(i)) * fx!("0.42");
            // The valley is drowned above and below the open water, narrower
            // the farther it goes.
            let arm = feeder.is_some_and(|(k, n)| {
                let reach = basin.radius.y * fx!("1.5");
                let far = (courses[k].along[i] - n.along).abs();
                far < reach && courses[k].off(i) < basin.radius.x * fx!("0.6") * (Fx::ONE - far / reach) * t
            });
            arm || (t > Fx::ZERO && a * a + b * b < t * t)
        };
        // A bar of land between two lakes: each has its own level.
        let mut cells: Vec<bool> = (0..CELLS).map(|i| still(i) && disc(i, 3).all(|(j, _)| !lake[j])).collect();
        // One water, without the ponds and skerries its outline throws off.
        let (id, sizes) = pieces(SIDE, &cells);
        let main = (1..sizes.len()).max_by_key(|&k| (sizes[k], k)).unwrap_or(0) as u32;
        cells = id.iter().map(|&k| k != 0 && k == main).collect();
        let land: Vec<bool> = cells.iter().map(|c| !c).collect();
        let dry = sweep(&land, 24);
        let cells: Vec<usize> = (0..CELLS).filter(|&i| cells[i] || (land[i] && !dry[i])).collect();
        for &i in &cells {
            lake[i] = true;
            lake_level[i] = level;
            salt[i] |= basin.salt;
        }
        if let Some((k, n)) = feeder {
            let c = &courses[k];
            let on_course = cells.iter().filter(|&&i| c.off(i) < c.half[i]).map(|&i| c.along[i]);
            let (from, to) = on_course.fold((Fx::MAX, Fx::MIN), |(lo, hi), s| (lo.min(s), hi.max(s)));
            if from < to {
                pools[k].push((from.min(n.along) - fx!("3"), to.max(n.along) + fx!("3"), n.along));
            }
        }
    }
    for ((course, trunk), mut pools) in courses.iter_mut().zip(&plan.trunks).zip(pools) {
        if pools.is_empty() {
            continue;
        }
        pools.sort_unstable();
        // The fall is spent between the lakes, never across one.
        let mut knots = vec![(Fx::ZERO, Fx::ZERO)];
        for (from, to, still) in pools {
            let last = knots[knots.len() - 1].0;
            knots.push((from.max(last), still));
            knots.push((to.max(last), still));
        }
        let end = knots[knots.len() - 1].0;
        knots.push((course.length.max(end), course.length));
        course.level = course.along.iter().map(|&s| level_at(&trunk.fall, crate::math::spline(&knots, s) / course.length)).collect();
    }
    let mut river: Vec<bool> = (0..CELLS)
        .map(|i| !sea[i] && !lake[i] && courses.iter().any(|c| c.off(i) < c.half[i]))
        .collect();
    // Bent space can pinch a river shut; its thread stays under water.
    for course in &mut courses {
        course.threads = threads_of(course, &sea, &lake);
        // A river that reaches the sea never runs below it.
        if course.threads.iter().any(|line| sea[line[line.len() - 1]]) {
            course.level.iter_mut().for_each(|h| *h = (*h).max(Fx::ZERO));
        }
        for line in &course.threads {
            for w in line.windows(2) {
                let ((ax, ay), (bx, by)) = (xy(w[0]), xy(w[1]));
                for i in [w[0], w[1], ay * SIDE + bx, by * SIDE + ax] {
                    river[i] |= !sea[i] && !lake[i];
                }
            }
        }
    }
    // It can also cut a scrap off from the rest.
    let water: Vec<bool> = (0..CELLS).map(|i| sea[i] || lake[i] || river[i]).collect();
    let whole = sweep(&grow(crew, &water, 4), 400);
    for (r, w) in river.iter_mut().zip(whole) {
        *r &= w;
    }

    let ragged = (noise(fx!("0.024"), 14, 3), noise(fx!("0.075"), 15, 3));
    let ramparts: Vec<Rampart> = plan
        .barriers
        .iter()
        .map(|b| {
            let near: Vec<Near> = b.line.trace(crew, SIDE, &warp, fx!("100"));
            let side = crew.grid(SIDE, |x, y| {
                let n = near[y * SIDE + x];
                if b.wall == Wall::Scarp && n.side.abs() < fx!("60") {
                    let p = spot(x, y);
                    n.side + ragged.0.at(p) * 13 + ragged.1.at(p) * fx!("5.5")
                } else {
                    n.side
                }
            });
            let along = near.iter().map(|n| n.along).collect();
            Rampart { plan: b.clone(), side, along, length: b.line.length() }
        })
        .collect();

    let (rise, soft) = tablelands(crew, &plan, &ramparts, &warp);
    let edge = noise(fx!("0.05"), 90, 4);
    let regions: Vec<Region> = plan
        .features
        .iter()
        .map(|f| Region {
            country: f.country,
            at: f.at,
            radius: f.radius,
            share: crew.grid(SIDE, |x, y| {
                let q = warp[y * SIDE + x].sub(f.at);
                let far = f.radius + fx!("24");
                if q.x.abs() > far || q.y.abs() > far {
                    return Fx::ZERO;
                }
                smoothstep(f.radius + fx!("4"), f.radius - fx!("4"), q.len() + edge.at(spot(x, y)) * 10)
            }),
        })
        .collect();

    let mut layout = Layout {
        plan,
        seed,
        warp,
        wind,
        sea,
        lake,
        salt,
        river,
        lake_level,
        shore,
        courses,
        ramparts,
        rise,
        soft,
        regions,
        gates: Vec::new(),
        seating: Seating::default(),
    };
    place_gates(&mut layout);
    layout.seating = seating::solve(crew, &mut layout, &dry, &isle, players, dice)?;
    Some(layout)
}

/// The straight way off the lattice from a cell close to its rim.
fn to_rim(i: usize) -> Vec<usize> {
    let (x, y) = xy(i);
    let last = SIDE - 1;
    let ways = [(x, -1isize), (last - x, 1), (y, -(SIDE as isize)), (last - y, SIDE as isize)];
    let (far, step) = ways.into_iter().min().unwrap_or((0, 0));
    if far > 8 {
        return Vec::new();
    }
    (1..=far as isize).map(|k| (i as isize + step * k) as usize).collect()
}

fn threads_of(course: &Course, sea: &[bool], lake: &[bool]) -> Vec<Vec<usize>> {
    let bed: Vec<bool> = (0..CELLS).map(|i| course.off(i) < 10).collect();
    let (piece, sizes) = pieces(SIDE, &bed);
    let step: Vec<u32> = (0..CELLS)
        .map(|i| {
            if !bed[i] {
                return SHUT;
            }
            let bank = if course.off(i) < course.half[i] || lake[i] || sea[i] { Fx::ZERO } else { fx!("6") };
            toll(Fx::ONE + course.off(i) * course.off(i) + bank)
        })
        .collect();
    (1..sizes.len() as u32)
        .filter(|&k| sizes[k as usize] > 60)
        .filter_map(|k| {
            let own = || (0..CELLS).filter(|&i| piece[i] == k && course.off(i) < fx!("2"));
            let source = own().min_by_key(|&i| (course.along[i], course.off(i), i))?;
            let mouth = own().max_by_key(|&i| (course.along[i], std::cmp::Reverse(course.off(i)), i))?;
            let mut line = walk(SIDE, &step, &[source], Some(mouth)).path(mouth);
            line.reverse();
            let shore = line.iter().position(|&i| sea[i]).unwrap_or(line.len() - 1);
            line.truncate(shore + 1);
            let mut line = [to_rim(line[0]).into_iter().rev().collect(), line].concat();
            let end = line[line.len() - 1];
            if !sea[end] {
                line.extend(to_rim(end));
            }
            Some(line)
        })
        .filter(|line| line.len() > 4)
        .collect()
}

fn level_at(fall: &[(Fx, Fx)], t: Fx) -> Fx {
    crate::math::spline(fall, t)
}

/// The sea, and which isle each cell of land belongs to.
fn seas(crew: Crew, plan: &Plan, warp: &[V2], seed: u32) -> (Vec<bool>, Vec<u8>) {
    let noise = |freq: Fx, salt: u32, octaves: u32| Noise::new(freq, seed.wrapping_add(salt), octaves);
    if !plan.has_sea() {
        return (vec![false; CELLS], vec![0; CELLS]);
    }
    let ragged = noise(fx!("0.09"), 6, 4);
    let mut isle = vec![0u8; CELLS];
    let mut land: Vec<Fx>;
    if plan.isles.is_empty() {
        let far = Fx::from_num(200);
        let edge = plan.coast.as_ref().map(|coast| {
            // One value per plan row: every cell asks for the same few.
            (0..=900).map(|k| {
                let y = Fx::from_num(k - 258);
                let bays: Fx = plan.bays.iter().map(|b| {
                    let t = (y - b.at) / b.width;
                    b.depth * if t.abs() > 8 { Fx::ZERO } else { Fx::ONE / (Fx::ONE + t * t * t * t) }
                }).sum();
                coast.x_at(y) + bays
            }).collect::<Vec<Fx>>()
        });
        let soft = noise(fx!("0.05"), 6, 4);
        land = crew.grid(SIDE, |x, y| {
            let q = warp[y * SIDE + x];
            edge.as_ref().map_or(far, |edge| {
                let k = (q.y + fx!("258")).clamp(Fx::ZERO, fx!("899"));
                let (a, t) = (k.floor().to_num::<usize>(), k - k.floor());
                q.x - (edge[a] + (edge[a + 1] - edge[a]) * t) + soft.at(spot(x, y)) * 7
            })
        });
    } else {
        let coast = noise(fx!("0.028"), 5, 4);
        let channel = noise(fx!("0.02"), 11, 4);
        let traces: Vec<(Vec<Near>, Fx)> = plan.isles.iter().map(|i| (i.line.trace(crew, SIDE, warp, i.radius + fx!("70")), i.radius)).collect();
        let cells = crew.grid(SIDE, |x, y| {
            let (i, p) = (y * SIDE + x, spot(x, y));
            let (mut first, mut second, mut whose) = (fx!("-1000"), fx!("-1000"), 0);
            for (k, (near, radius)) in traces.iter().enumerate() {
                let v = *radius - near[i].side.abs();
                if v > first {
                    (second, first, whose) = (first, v, k as u8);
                } else {
                    second = second.max(v);
                }
            }
            // However ragged the coasts, neighbours never touch.
            let strait = (first - second) / 2 - fx!("7") + channel.at(p) * 4;
            ((first + coast.at(p) * 13).min(strait) + ragged.at(p) * 4, whose)
        });
        land = cells.iter().map(|c| c.0).collect();
        isle = cells.iter().map(|c| c.1).collect();
    }
    for (line, width) in &plan.arms {
        let near = line.trace(crew, SIDE, warp, fx!("80"));
        let bank = noise(fx!("0.06"), 12, 4);
        for (i, v) in land.iter_mut().enumerate() {
            let n = near[i];
            if n.side.abs() < fx!("60") {
                let mouth = fx!("0.75") + smoothstep(Fx::ZERO, fx!("40"), n.along) / 4;
                *v = (*v).min(n.side.abs() - *width * mouth + bank.at(place(i)) * 5);
            }
        }
    }
    let wet: Vec<bool> = land.iter().map(|v| *v <= Fx::ZERO).collect();
    let dry: Vec<bool> = sweep(&wet, 300).iter().map(|s| !s).collect();
    let least = if plan.isles.is_empty() { 200 } else { 60 };
    (sweep(&dry, least).iter().map(|d| !d).collect(), isle)
}

fn tablelands(crew: Crew, plan: &Plan, ramparts: &[Rampart], warp: &[V2]) -> (Vec<Fx>, Vec<Fx>) {
    let cells = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        let (mut high, mut soft) = (Fx::ZERO, Fx::ONE);
        for r in &plan.rises {
            let wall = &ramparts[r.barrier];
            let side = if r.left { wall.side[i] } else { -wall.side[i] };
            let reach = if wall.is_range() { fx!("9") } else { fx!("1.4") };
            high += r.by * smoothstep(-reach, reach, side);
            soft *= Fx::ONE - fx!("0.86") * smoothstep(fx!("3"), fx!("16"), side);
        }
        if let Some((from, width, by)) = plan.ramp {
            let h = smoothstep(Fx::ZERO, width, warp[i].x - from);
            high += by * h;
            soft *= Fx::ONE - fx!("0.55") * h;
        }
        (high, soft)
    });
    (cells.iter().map(|c| c.0).collect(), cells.iter().map(|c| c.1).collect())
}

/// Give each planned gate the cell on its line nearest to where it was drawn.
fn place_gates(l: &mut Layout) {
    for g in l.plan.gates.clone() {
        let at = g.at;
        let near = |i: &usize| {
            let q = l.warp[*i];
            (q.x - at.x).abs() < fx!("22") && (q.y - at.y).abs() < fx!("22") && in_play(*i, 9)
        };
        let best = (0..CELLS)
            .filter(near)
            .filter(|&i| can_open(l, g.on, i))
            .min_by_key(|&i| dist2(l.warp[i], at));
        if let Some(cell) = best
            && l.gates.iter().all(|o| gap2(o.cell, cell) >= 14 * 14)
        {
            l.gates.push(Gate { on: g.on, opening: g.opening, cell });
        }
    }
}

pub fn can_open(l: &Layout, on: On, i: usize) -> bool {
    if l.sea[i] || l.lake[i] {
        return false;
    }
    match on {
        On::River => l.courses.iter().any(|c| c.off(i) < fx!("1.2")),
        On::Barrier(k) => !l.river[i] && l.ramparts[k].runs(i) && l.ramparts[k].off(i) < fx!("1.5"),
    }
}
