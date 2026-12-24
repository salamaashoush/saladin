//! Farmed ground divided into fields that lie along roads and contours.

use super::climate::Climate;
use super::cover::{Cover, Family};
use super::crew::Crew;
use super::grid::*;
use super::line::heading;
use super::mosaic::Mosaic;
use crate::fx;
use crate::math::{Fx, V2, fx_sqrt};
use crate::rng::hash2_u32;

/// Tiles between the middles of neighbouring fields.
const PITCH: usize = 9;

#[derive(Clone, Copy, Debug)]
pub struct Parcel {
    pub middle: V2,
    /// Unit direction the furrows run.
    pub along: V2,
    /// Half length and half breadth.
    pub reach: V2,
}

#[derive(Default)]
pub struct Parcels {
    /// One more than the index of the field each cell belongs to.
    pub of: Vec<u16>,
    pub list: Vec<Parcel>,
}

fn unit(d: V2) -> Option<V2> {
    let long = fx_sqrt(d.len2());
    (long > fx!("0.01")).then(|| d.scale(Fx::ONE / long))
}

/// The way a road runs past a point.
fn beside_road(at: usize, road: &[bool], near: &Distance) -> Option<V2> {
    if near.squared[at] > 64 {
        return None;
    }
    let on = near.to[at] as usize;
    let far = |from: usize| disc(on, 5).filter(|&(i, _)| road[i]).map(|(i, _)| i).max_by_key(|&i| (gap2(from, i), i));
    let a = far(on)?;
    unit(place(far(a)?).sub(place(a)))
}

pub fn divide(crew: Crew, seed: u32, c: &Climate, m: &mut Mosaic, road: &[bool], kept: &[bool]) -> Parcels {
    let farmed = |i: usize, cover: &[Cover]| cover[i].family() == Family::Field && !road[i];
    let near = distance(crew, road);
    let boxes = SIDE.div_ceil(PITCH);
    let mut list = Vec::new();
    let mut home = vec![0u16; boxes * boxes];
    let mut crop = Vec::new();
    for (b, home) in home.iter_mut().enumerate() {
        let (bx, by) = (b % boxes, b / boxes);
        let spot_at = |salt: u32| {
            let h = hash2_u32(bx as i32, by as i32, seed.wrapping_add(salt));
            let (x, y) = (bx * PITCH + (h % PITCH as u32) as usize, by * PITCH + (h >> 8) as usize % PITCH);
            (x < SIDE && y < SIDE && farmed(y * SIDE + x, &m.cover)).then_some((h, y * SIDE + x))
        };
        let Some((h, i)) = (400..408).find_map(spot_at) else { continue };
        let fall = c.tilt[i];
        let by_slope = (fall.len2() > fx!("0.0016")).then(|| unit(V2::new(-fall.y, fall.x))).flatten();
        // Flat open ground keeps one grain for a whole province.
        let grain = heading(Fx::from_num(hash2_u32(i32::from(m.province[i]), 0, seed) >> 16) / 65536);
        let draw = |shift: u32| Fx::from_num(h >> shift & 15) / 15;
        list.push(Parcel {
            middle: place(i),
            along: beside_road(i, road, &near).or(by_slope).unwrap_or(grain),
            reach: V2::new(fx!("5.5") + draw(16) * 3, fx!("3.2") + draw(20) * 2),
        });
        // Neighbours differ, as they do on a rotation.
        let rotated = match (m.cover[i], h >> 24 & 7) {
            (Cover::Wheat | Cover::Stubble | Cover::Fallow, 0..=1) => Cover::Stubble,
            (Cover::Wheat | Cover::Stubble | Cover::Fallow, 2) => Cover::Fallow,
            (Cover::Wheat, 3) if c.rain[i] > fx!("0.33") => Cover::Orchard,
            (as_is, _) => as_is,
        };
        crop.push(rotated);
        *home = list.len() as u16;
    }
    let of = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        if !farmed(i, &m.cover) {
            return 0;
        }
        let p = spot(x, y);
        let (bx, by) = (x / PITCH, y / PITCH);
        let mut best = (Fx::MAX, 0);
        for ny in by.saturating_sub(2)..(by + 3).min(boxes) {
            for nx in bx.saturating_sub(2)..(bx + 3).min(boxes) {
                let id = home[ny * boxes + nx];
                if id == 0 {
                    continue;
                }
                let q = &list[id as usize - 1];
                let d = p.sub(q.middle);
                let u = (d.x * q.along.x + d.y * q.along.y).abs() / q.reach.x;
                let v = (d.y * q.along.x - d.x * q.along.y).abs() / q.reach.y;
                best = best.min((u.max(v), id));
            }
        }
        if best.0 < fx!("2.2") { best.1 } else { 0 }
    });
    for ((cover, id), kept) in m.cover.iter_mut().zip(&of).zip(kept) {
        if *id != 0 && !kept {
            *cover = crop[usize::from(*id) - 1];
        }
    }
    Parcels { of, list }
}
