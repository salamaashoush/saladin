//! Small scenes stamped into the cover.

use super::climate::Climate;
use super::cover::{Cover, Scene};
use super::grid::*;
use super::noise::Noise;
use super::theatre::Dice;
use crate::fx;
use crate::math::{Fx, V2};
use crate::rng::Rng;

pub struct Stamp<'a> {
    pub cover: &'a mut [Cover],
    pub z: &'a [Fx],
    pub climate: &'a Climate,
    /// Cells a scene may repaint.
    pub free: &'a [bool],
}

impl Stamp<'_> {
    pub fn press(&mut self, at: usize, scene: Scene, seed: u32) {
        let mut dice = Dice(Rng::new(seed));
        let turn = super::line::heading(dice.up_to(Fx::ONE));
        let (edge, grain, patch) = (Noise::new(fx!("0.13"), seed, 3), Noise::new(fx!("0.28"), seed.wrapping_add(7), 2), Noise::new(fx!("0.18"), seed.wrapping_add(3), 3));
        let rain = self.climate.rain[at];
        for (i, d2) in disc(at, 11) {
            if !self.free[i] {
                continue;
            }
            let p = place(i);
            let d = p.sub(place(at));
            let local = V2::new(d.x * turn.x + d.y * turn.y, d.y * turn.x - d.x * turn.y);
            let far = root(d2);
            // Ragged distance: scenes are never plain discs.
            let r = far * (Fx::ONE + edge.at(p) * fx!("0.42")) + grain.at(p) * fx!("1.6");
            if let Some(c) = self.paint(scene, i, r, local, patch.at(p), rain) {
                self.cover[i] = c;
            }
        }
    }

    fn paint(&self, scene: Scene, i: usize, r: Fx, q: V2, patch: Fx, rain: Fx) -> Option<Cover> {
        use Cover::*;
        let within = |a: Fx, b: Fx| q.x.abs() < a && q.y.abs() < b;
        // First match wins, from the middle out.
        let layers = |rings: &[(i32, Cover)]| rings.iter().find(|(reach, _)| r < Fx::from_num(*reach) / 10).map(|ring| ring.1);
        let strip = (q.x / 3).floor().to_num::<i32>().rem_euclid(2) == 0;
        match scene {
            Scene::Tell => layers(&[(32, Clay), (80, if strip { Wheat } else { Fallow })]),
            Scene::Mill => layers(&[(65, if q.x > 1 { Wheat } else { Garden })]),
            Scene::Orchard if within(fx!("3"), fx!("2")) => Some(Garden),
            Scene::Orchard => within(fx!("7"), fx!("5")).then_some(Cover::Orchard),
            Scene::Fold => layers(&[(30, Meadow), (70, Pasture)]),
            Scene::Copse => (r < 8 && patch > fx!("-0.05")).then_some(if rain > fx!("0.3") { Oak } else { Maquis }),
            Scene::Cove => layers(&[(60, Beach), (80, Garden)]),
            Scene::SaltPan => within(fx!("6"), fx!("4")).then_some(SaltFlat),
            Scene::Chapel if within(fx!("2"), fx!("2")) => Some(Meadow),
            Scene::Chapel => (r < 8 && q.x > -2).then_some(if rain > fx!("0.45") { Cedar } else { Maquis }),
            Scene::Press if within(fx!("2.5"), fx!("2.5")) => Some(Fallow),
            Scene::Press => layers(&[(75, Cover::Orchard)]),
            Scene::Quarry => layers(&[(34, Gravel), (60, Scree)]),
            Scene::Terrace => {
                let step = (self.z[i] * 7).floor().to_num::<i32>().rem_euclid(2) == 0;
                layers(&[(80, if step { Cover::Orchard } else { Vine })])
            }
            Scene::Clearing if q.sub(V2::new(fx!("2.2"), fx!("-1"))).len2() < 8 => Some(Meadow),
            Scene::Clearing => (r < 9 && patch > fx!("-0.12")).then_some(if rain > fx!("0.4") { Pine } else { Maquis }),
            Scene::Spring => layers(&[(30, Reeds), (60, Garden)]),
            Scene::Cistern => layers(&[(26, Palm), (60, DryGrass)]),
            Scene::Caravanserai if within(fx!("4"), fx!("3")) => Some(Garden),
            Scene::Caravanserai => layers(&[(60, DryGrass)]),
            Scene::WheatRing => layers(&[(24, BasaltTurf), (80, if q.x > Fx::ZERO { Stubble } else { Wheat })]),
            Scene::Mesa => layers(&[(45, Hamada), (80, Scree)]),
            Scene::Pan => {
                let oval = V2::new(q.x / 2, q.y).len2();
                if oval < 10 { Some(SaltFlat) } else { (oval < 22).then_some(Clay) }
            }
            Scene::RuinedFort if within(fx!("3"), fx!("3")) => Some(Chalk),
            Scene::RuinedFort => layers(&[(60, Gravel)]),
            Scene::Causeway => layers(&[(50, Meadow)]),
            Scene::Crater => layers(&[(35, Garden), (60, Basalt)]),
            Scene::Oasis => layers(&[(40, Palm), (60, Garden), (80, DryGrass)]),
        }
    }
}
