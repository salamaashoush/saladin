//! The season a sown field runs through. Soil decides how big the harvest is,
//! hands decide how soon it ripens, and then it has to be carried home before it
//! falls. Trees ask for poorer ground and nobody's care, and make him wait.

use crate::constants::{BUILDER_RATE, MAX_BUILDERS};
use crate::goods::Good;
use crate::math::{Fx, V2, dist2};
use crate::structures::BuildingKind;

pub const REAP_SECS: Fx = crate::fx!("5");
/// Soil at or above this carries a full harvest. Measured p99 fertility is
/// 0.44-0.56 and the world maximum 0.60-0.74, so pinning higher would spend most
/// of the range on ground no seed grows.
const RICH: Fx = crate::fx!("0.60");
/// Crop a field nobody has cut loses in an economy tick once it lodges, as a
/// share of a full one.
const LODGE_DIVISOR: i32 = 50;
/// How far a water wheel's channels run, and hundredths a watered crop hastens.
pub const WATER_REACH: Fx = crate::fx!("11");
pub const WATERED: i32 = 40;

/// What a crop asks of the ground and of people, and what it gives.
#[derive(Debug)]
pub struct Husbandry {
    /// The poorest soil it takes to, and what that and the richest bear.
    pub poorest: Fx,
    pub bears: (i32, i32),
    /// Share of a full harvest that rain alone brings in one economy tick, and
    /// what the first pair of hands adds to it.
    rain: Fx,
    tended: Fx,
    /// People it can use while it grows and while it is brought in.
    pub tenders: u8,
    pub reapers: u8,
    /// Loads in a full harvest, whatever its size: a thick stand fills a
    /// reaper's arms where a thin one does not.
    loads: i32,
    pub gives: Good,
    /// Economy ticks a ripe crop stands before it starts to fall.
    pub grace: i32,
    /// What is in the ground on the first day, in hundredths of a full crop.
    sown: i32,
    /// Hundredths of its pace a crop that has never borne keeps.
    young: i32,
}

pub const WHEAT: Husbandry = Husbandry {
    poorest: crate::fx!("0.11"),
    bears: (55, 190),
    rain: crate::fx!("0.01"),
    tended: crate::fx!("0.008"),
    tenders: 3,
    reapers: 3,
    loads: 12,
    gives: Good::Grain,
    grace: 30,
    sown: 25,
    young: 100,
};

pub const TREES: Husbandry = Husbandry {
    poorest: crate::fx!("0.045"),
    bears: (70, 110),
    rain: crate::fx!("0.0145"),
    tended: Fx::ZERO,
    tenders: 0,
    reapers: 2,
    loads: 9,
    gives: Good::Food,
    grace: 90,
    sown: 0,
    young: 60,
};

/// What grows on a plot of this kind.
pub fn husbandry(kind: BuildingKind) -> Option<&'static Husbandry> {
    match kind {
        BuildingKind::Farm => Some(&WHEAT),
        BuildingKind::Orchard => Some(&TREES),
        _ => None,
    }
}

/// Work per second from `hands` together, with diminishing returns.
pub fn build_rate(hands: i32) -> Fx {
    Fx::from_num(BUILDER_RATE[hands.clamp(0, MAX_BUILDERS) as usize]) / 100
}

/// Whether channels from one of these wheels reach a plot.
pub fn watered(plot: V2, mut wheels: impl Iterator<Item = V2>) -> bool {
    wheels.any(|w| dist2(w, plot) <= WATER_REACH * WATER_REACH)
}

impl Husbandry {
    /// How much standing crop ground of this fertility carries at harvest.
    pub fn cap(&self, soil: Fx) -> i32 {
        let t = ((soil - self.poorest) / (RICH - self.poorest)).clamp(Fx::ZERO, Fx::ONE);
        self.bears.0 + (t * Fx::from_num(self.bears.1 - self.bears.0)).round().to_num::<i32>()
    }

    pub fn first_day(&self, cap: i32) -> i32 {
        cap * self.sown / 100
    }

    /// What one reaper cuts and carries at a time.
    pub fn sheaf(&self, cap: i32) -> i32 {
        (cap / self.loads).max(1)
    }

    /// People a plot can use now.
    pub fn hands(&self, ripe: bool) -> u8 {
        if ripe { self.reapers } else { self.tenders }
    }

    /// Crop gained in economy tick `n`. The whole numbers of successive ticks
    /// add up to the exact rate, so a slightly better soil is a slightly better
    /// farm.
    pub fn growth(&self, hands: i32, cap: i32, n: u64, watered: bool, young: bool) -> i32 {
        let pace = (if watered { 100 + WATERED } else { 100 }) * (if young { self.young } else { 100 });
        let rate = Fx::from_num(cap.max(0)) * (self.rain + self.tended * build_rate(hands)) * i64::from(pace) / 10_000;
        let n = Fx::from_num(n % 1000);
        ((rate * (n + Fx::ONE)).floor() - (rate * n).floor()).to_num()
    }
}

/// Crop a field nobody has cut loses in economy tick `n` once it lodges, adding
/// up exactly as growth does.
pub fn lodge_loss(cap: i32, n: u64) -> i32 {
    let (cap, n) = (i64::from(cap.max(0)), (n % 1000) as i64);
    let by = |n: i64| cap * n / i64::from(LODGE_DIVISOR);
    (by(n + 1) - by(n)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds from bare earth to ripe.
    fn season(of: &Husbandry, hands: i32, cap: i32, watered: bool, young: bool) -> i32 {
        let mut crop = 0;
        let mut n = 0;
        while crop < cap {
            crop += of.growth(hands, cap, n, watered, young);
            n += 1;
        }
        n as i32 * 2
    }

    #[test]
    fn richer_soil_carries_a_bigger_harvest_in_the_same_season() {
        for of in [&WHEAT, &TREES] {
            let caps: Vec<i32> = (0..=40).map(|n| of.cap(of.poorest + (RICH - of.poorest) * n / 40)).collect();
            assert_eq!((caps[0], *caps.last().unwrap()), of.bears);
            assert!(caps.windows(2).all(|w| w[0] <= w[1]) && caps[0] < caps[4], "two soils are the same farm: {caps:?}");
            for h in 0..=3 {
                let of_cap = |cap| season(of, h, cap, false, false);
                let (poor, rich) = (of_cap(of.bears.0), of_cap(of.bears.1));
                assert!((poor - rich).abs() <= 4, "{h} hands: {poor} s and {rich} s");
            }
        }
    }

    #[test]
    fn every_hand_hastens_the_season_and_each_a_little_less() {
        for cap in WHEAT.bears.0..=WHEAT.bears.1 {
            let s: Vec<i32> = (0..=3).map(|h| season(&WHEAT, h, cap, false, false)).collect();
            assert!((190..=210).contains(&s[0]), "rain alone takes {} s", s[0]);
            assert!((60..=80).contains(&s[3]), "three hands take {} s", s[3]);
            assert!(s.windows(2).all(|w| w[1] < w[0]), "{s:?}");
            assert!(s[0] - s[1] > s[1] - s[2], "{s:?}");
        }
    }

    #[test]
    fn water_brings_every_crop_on_sooner_and_young_trees_make_him_wait() {
        for of in [&WHEAT, &TREES] {
            let (dry, wet) = (season(of, 0, 90, false, false), season(of, 0, 90, true, false));
            assert!((65..=78).contains(&(wet * 100 / dry)), "{wet} s watered, {dry} s dry");
        }
        let (first, later) = (season(&TREES, 0, 90, false, true), season(&TREES, 0, 90, false, false));
        assert!(first > 200 && first * 10 > later * 15, "{first} s, then {later} s");
    }

    #[test]
    fn a_fallen_crop_can_still_be_saved_in_part() {
        for cap in WHEAT.bears.0..=WHEAT.bears.1 {
            let mut crop = cap;
            let ticks = (0..).take_while(|&n| {
                crop -= lodge_loss(cap, n);
                crop > 0
            });
            let ticks = ticks.count();
            assert!((30..=50).contains(&ticks), "{cap} is gone in {ticks} ticks");
        }
    }
}
