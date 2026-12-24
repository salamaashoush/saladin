//! Stream-power relief: uplift against rivers that cut in proportion to the
//! land they drain, solved implicitly from the outlets up.

use super::grid::{neighbours, is_diagonal, root};
use crate::math::Fx;
use crate::rng::hash2_u32;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::OnceLock;

/// Heights here are 1/65536 of a tile in an `i32`; the inner loops need the
/// small type more than the extra precision.
pub type Q = i32;
const ONE: i64 = 1 << 16;

pub fn q(v: Fx) -> Q {
    (v.to_bits() >> 16) as Q
}

pub fn unq(v: Q) -> Fx {
    Fx::from_bits(i64::from(v) << 16)
}

pub struct Terms {
    pub side: usize,
    /// Tiles across one cell.
    pub cell: i32,
    pub uplift: Vec<Q>,
    pub wear: Vec<Q>,
    /// Steepest stable slope, per tile.
    pub talus: Vec<Q>,
    /// Water keeps its height.
    pub held: Vec<Option<Q>>,
    /// Cells that drain off the lattice.
    pub outlet: Vec<bool>,
    /// Creep of the soil on slopes that carry no stream.
    pub creep: Q,
    pub seed: u32,
}

pub struct Drainage {
    /// Cells in the order water reaches them from the outlets.
    pub order: Vec<u32>,
    pub down: Vec<u32>,
    /// Upstream cells, itself included.
    pub area: Vec<u32>,
}

/// Fill every hollow to its lip and send each cell to its steepest neighbour.
/// A little noise on both keeps streams off the eight compass directions.
pub fn drain(side: usize, z: &[Q], sink: impl Fn(usize) -> bool, rough: impl Fn(usize) -> Q, seed: u32) -> Drainage {
    let n = z.len();
    let mut full = z.to_vec();
    let mut seen = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut heap: BinaryHeap<Reverse<u64>> = BinaryHeap::with_capacity(n / 8);
    let key = |h: Q, i: usize| Reverse(((i64::from(h) - i64::from(Q::MIN)) as u64) << 32 | i as u64);
    for i in 0..n {
        if sink(i) {
            seen[i] = true;
            heap.push(key(z[i], i));
        }
    }
    while let Some(Reverse(top)) = heap.pop() {
        let i = top as u32 as usize;
        order.push(i as u32);
        for (_, j) in neighbours(side, i) {
            if !seen[j] {
                seen[j] = true;
                full[j] = z[j].max(full[i] + rough(j));
                heap.push(key(full[j], j));
            }
        }
    }
    let mut down: Vec<u32> = (0..n as u32).collect();
    for i in 0..n {
        if sink(i) {
            continue;
        }
        let mut best = 0i64;
        for (k, j) in neighbours(side, i) {
            let fall = i64::from(full[i] - full[j]);
            if fall <= 0 {
                continue;
            }
            let fall = if is_diagonal(k) { fall * 181 / 256 } else { fall };
            let lean = 256 + i64::from(hash2_u32(i as i32, k as i32, seed) & 255) * 90 / 255;
            if fall * lean > best {
                best = fall * lean;
                down[i] = j as u32;
            }
        }
    }
    let mut area = vec![1u32; n];
    for &i in order.iter().rev() {
        let j = down[i as usize];
        if j != i {
            area[j as usize] += area[i as usize];
        }
    }
    Drainage { order, down, area }
}

fn roots() -> &'static [Q] {
    static TABLE: OnceLock<Vec<Q>> = OnceLock::new();
    TABLE.get_or_init(|| (0..=super::grid::CELLS as i32).map(|v| q(root(v))).collect())
}

/// Rivers are found afresh this often; between times they keep their beds.
const REROUTE: usize = 4;

pub fn erode(z: &mut [Q], t: &Terms, rounds: usize) {
    let roots = roots();
    let side = t.side;
    let mut flow: Option<Drainage> = None;
    for (i, h) in t.held.iter().enumerate() {
        if let Some(h) = h {
            z[i] = *h;
        }
    }
    let mut still = z.to_vec();
    for round in 0..rounds {
        if round % REROUTE == 0 {
            flow = Some(drain(side, z, |i| t.held[i].is_some() || t.outlet[i], |_| 1, t.seed));
        }
        let Some(d) = &flow else { return };
        for &i in &d.order {
            let (i, j) = (i as usize, d.down[i as usize] as usize);
            if i == j {
                continue;
            }
            let diagonal = i % side != j % side && i / side != j / side;
            let mut cut = (i64::from(t.wear[i]) * i64::from(roots[d.area[i] as usize])) >> 16;
            let mut run = i64::from(t.cell);
            let mut reach = i64::from(t.talus[i]) * run;
            if diagonal {
                cut = cut * 181 / 256;
                run = run * 362 / 256;
                reach = i64::from(t.talus[i]) * run.max(1);
            }
            let low = i64::from(z[j]);
            let next = (((i64::from(z[i]) + i64::from(t.uplift[i])) << 16) + cut * low) / (ONE + cut);
            z[i] = next.min(low + reach) as Q;
        }
        still.copy_from_slice(z);
        for y in 1..side - 1 {
            for x in 1..side - 1 {
                let i = y * side + x;
                if t.held[i].is_some() {
                    continue;
                }
                let a = i64::from(d.area[i].min(1 << 12));
                let weight = i64::from(t.creep) * 49 / (49 + a * a);
                if weight == 0 {
                    continue;
                }
                let sum = i64::from(still[i - 1]) + i64::from(still[i + 1]) + i64::from(still[i - side]) + i64::from(still[i + side]);
                z[i] += ((weight * (sum / 4 - i64::from(still[i]))) >> 16) as Q;
            }
        }
    }
}
