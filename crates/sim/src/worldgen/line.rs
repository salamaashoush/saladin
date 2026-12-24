use super::crew::Crew;
use crate::fx;
use crate::math::{Fx, V2, fx_sqrt};

/// A polyline in plan space with its arc length.
#[derive(Clone)]
pub struct Line {
    pub points: Vec<V2>,
    reach: Vec<Fx>,
    /// One over the squared length of each segment.
    over: Vec<Fx>,
}

#[derive(Clone, Copy)]
pub struct Near {
    /// Positive on the left hand of travel.
    pub side: Fx,
    pub along: Fx,
}

const BLOCK: usize = 8;

impl Line {
    pub fn new(points: Vec<V2>) -> Line {
        let mut reach = vec![Fx::ZERO; points.len()];
        for k in 1..points.len() {
            reach[k] = reach[k - 1] + points[k].sub(points[k - 1]).len();
        }
        let over = points.windows(2).map(|w| Fx::ONE / w[1].sub(w[0]).len2().max(fx!("0.0001"))).collect();
        Line { points, reach, over }
    }

    /// Corner cutting: the same course without its corners.
    pub fn smooth(points: &[V2]) -> Line {
        let mut p = points.to_vec();
        for _ in 0..2 {
            let mut q = vec![p[0]];
            for w in p.windows(2) {
                let step = w[1].sub(w[0]).scale(fx!("0.25"));
                q.extend([w[0].add(step), w[1].sub(step)]);
            }
            q.push(p[p.len() - 1]);
            p = q;
        }
        Line::new(p)
    }

    pub fn length(&self) -> Fx {
        self.reach[self.reach.len() - 1]
    }

    pub fn first(&self) -> V2 {
        self.points[0]
    }

    pub fn last(&self) -> V2 {
        self.points[self.points.len() - 1]
    }

    pub fn at(&self, s: Fx) -> V2 {
        let k = self.reach.partition_point(|r| *r < s).clamp(1, self.points.len() - 1);
        let span = self.reach[k] - self.reach[k - 1];
        let t = if span > Fx::ZERO { ((s - self.reach[k - 1]) / span).clamp(Fx::ZERO, Fx::ONE) } else { Fx::ZERO };
        self.points[k - 1].add(self.points[k].sub(self.points[k - 1]).scale(t))
    }

    /// Where the course crosses this `y`; for courses that run up the plan.
    pub fn x_at(&self, y: Fx) -> Fx {
        for w in self.points.windows(2) {
            let (a, b) = if w[0].y <= w[1].y { (w[0], w[1]) } else { (w[1], w[0]) };
            if a.y <= y && y <= b.y && b.y > a.y {
                return a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y));
            }
        }
        if (self.first().y - y).abs() < (self.last().y - y).abs() { self.first().x } else { self.last().x }
    }

    pub fn shifted(&self, by: V2) -> Vec<V2> {
        self.points.iter().map(|p| p.add(by)).collect()
    }

    fn against(&self, k: usize, p: V2) -> (Fx, Near) {
        let (a, d) = (self.points[k], self.points[k + 1].sub(self.points[k]));
        let e = p.sub(a);
        let t = ((e.x * d.x + e.y * d.y) * self.over[k]).clamp(Fx::ZERO, Fx::ONE);
        let off = e.sub(d.scale(t));
        let left = d.x * off.y - d.y * off.x >= Fx::ZERO;
        let along = self.reach[k] + (self.reach[k + 1] - self.reach[k]) * t;
        (off.len2(), Near { side: if left { Fx::ONE } else { -Fx::ONE }, along })
    }

    fn nearest(&self, p: V2, among: impl Iterator<Item = usize>) -> Near {
        let mut best = (Fx::MAX, Near { side: Fx::ONE, along: Fx::ZERO });
        for k in among {
            let got = self.against(k, p);
            if got.0 < best.0 {
                best = got;
            }
        }
        Near { side: best.1.side * fx_sqrt(best.0), along: best.1.along }
    }

    pub fn near(&self, p: V2) -> Near {
        self.nearest(p, 0..self.points.len() - 1)
    }

    /// `near` for a whole warped grid. Each block only tries the segments that
    /// can win somewhere inside it. Farther than `within` a block shares the
    /// answer of its middle.
    pub fn trace(&self, crew: Crew, side: usize, warp: &[V2], within: Fx) -> Vec<Near> {
        let zero = Near { side: Fx::ZERO, along: Fx::ZERO };
        let mut out = vec![zero; side * side];
        let segments = self.points.len() - 1;
        crew.share(out.chunks_mut(side * BLOCK).enumerate(), |(by, rows)| {
            let height = rows.len() / side;
            for bx in (0..side).step_by(BLOCK) {
                let cells = || {
                    (0..height).flat_map(move |y| (bx..(bx + BLOCK).min(side)).map(move |x| (y, x)))
                };
                let place = |y: usize, x: usize| warp[(by * BLOCK + y) * side + x];
                let middle = place(height / 2, (bx + BLOCK / 2).min(side - 1));
                let spread = cells().map(|(y, x)| place(y, x).sub(middle).len2()).max().map_or(Fx::ZERO, fx_sqrt);
                let far: Vec<Fx> = (0..segments).map(|k| fx_sqrt(self.against(k, middle).0)).collect();
                let least = far.iter().min().copied().unwrap_or(Fx::ZERO);
                if least > within + spread {
                    let shared = self.near(middle);
                    cells().for_each(|(y, x)| rows[y * side + x] = shared);
                    continue;
                }
                let limit = least + spread * 2 + fx!("0.01");
                let close: Vec<usize> = (0..segments).filter(|&k| far[k] <= limit).collect();
                for (y, x) in cells() {
                    rows[y * side + x] = self.nearest(place(y, x), close.iter().copied());
                }
            }
        });
        out
    }
}

/// A unit vector for a share of a full turn. The half-angle form keeps it
/// rational, so no table or trigonometry is involved.
pub fn heading(turn: Fx) -> V2 {
    let quarter = turn * 4;
    let whole = quarter.floor();
    let h = (quarter - whole) * fx!("0.41421356");
    let d = Fx::ONE + h * h;
    let (c, s) = ((Fx::ONE - h * h) / d, h * 2 / d);
    match whole.to_num::<i32>().rem_euclid(4) {
        0 => V2::new(c, s),
        1 => V2::new(-s, c),
        2 => V2::new(-c, -s),
        _ => V2::new(s, -c),
    }
}
