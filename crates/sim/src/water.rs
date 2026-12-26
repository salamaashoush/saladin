use crate::biomes::{Biome, biome_is_fresh_water};
use crate::map::{GameMap, Tile};
use crate::math::{Fx, V2};

pub const THIRST_MAX: Fx = crate::fx!("100");
pub const THIRSTY: Fx = crate::fx!("60");
/// Within this of fresh water, a seat, a camp or a well a company drinks.
pub const DRINK_REACH: Fx = crate::fx!("10");
/// Thirst quenched in a second of drinking.
pub const DRINK: Fx = crate::fx!("10");

/// How hard the country dries men out: 0 wet, 1 steppe, 2 desert.
pub fn aridity(cover: Biome) -> i32 {
    match cover {
        Biome::Desert | Biome::Dunes | Biome::Hammada | Biome::SaltFlat | Biome::Wadi => 2,
        Biome::Steppe | Biome::Savanna | Biome::Scrub => 1,
        _ => 0,
    }
}

/// Thirst gained in a second on the march or standing, away from water.
/// `hard` is running or charging.
pub fn thirst_rate(aridity: i32, hard: bool, frugal: bool) -> Fx {
    let mut rate = Fx::from_num(aridity) / 2;
    if hard {
        rate = rate * 3 / 2;
    }
    if frugal { rate * 3 / 4 } else { rate }
}

/// Speed left to a company this thirsty.
pub fn pace(thirst: Fx) -> Fx {
    if thirst >= THIRSTY { crate::fx!("0.9") } else { Fx::ONE }
}

pub fn parched(thirst: Fx) -> bool {
    thirst >= THIRST_MAX
}

/// Where the ground itself gives water, tile by tile.
pub struct Springs {
    size: i32,
    /// Square of the way to the water, `DRY` where it is out of reach.
    far: Vec<u8>,
}

const DRY: u8 = u8::MAX;

impl Springs {
    pub fn of(map: &GameMap) -> Springs {
        let size = map.size();
        let mut far = vec![DRY; (size * size) as usize];
        let reach: i32 = DRINK_REACH.to_num();
        let disc: Vec<(i32, i32)> = (-reach..=reach)
            .flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)))
            .filter(|(dx, dy)| dx * dx + dy * dy <= reach * reach)
            .collect();
        for i in 0..size * size {
            let t = Tile::new(i % size, i / size);
            let cover = map.tile(t).cover;
            if !biome_is_fresh_water(cover) && !matches!(cover, Biome::Ford | Biome::Oasis) {
                continue;
            }
            for &(dx, dy) in &disc {
                if let Some(j) = map.index(t.step(dx, dy)) {
                    far[j] = far[j].min((dx * dx + dy * dy) as u8);
                }
            }
        }
        Springs { size, far }
    }

    pub fn near(&self, at: V2) -> bool {
        self.off(Tile::under(at)).is_some()
    }

    /// How far a tile is from the water it is within reach of, squared.
    pub fn off(&self, t: Tile) -> Option<u8> {
        let inside = t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size;
        inside.then(|| self.far[(t.ty * self.size + t.tx) as usize]).filter(|&far| far != DRY)
    }
}

/// Thirst a company will arrive with if it walks `points` at `speed`, passing no
/// water but the ground's own. For the preview under the cursor and for the bot.
pub fn thirst_after(map: &GameMap, springs: &Springs, start: Fx, points: &[V2], speed: Fx, frugal: bool) -> Fx {
    let mut thirst = start;
    for leg in points.windows(2) {
        let way = leg[1].sub(leg[0]);
        let steps = (way.len() / 2).ceil().max(Fx::ONE);
        let secs = way.len() / steps / speed;
        for n in 0..steps.to_num::<i32>() {
            let at = leg[0].add(way.scale(Fx::from_num(n) / steps));
            let rate = if springs.near(at) { -DRINK } else { thirst_rate(aridity(map.tile(Tile::under(at)).cover), false, frugal) };
            thirst = (thirst + rate * secs).clamp(Fx::ZERO, THIRST_MAX);
        }
    }
    thirst
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(middle: &str) -> GameMap {
        GameMap::from_ascii(&format!("dd{middle}dd\n").repeat(8))
    }

    #[test]
    fn a_desert_can_be_crossed_only_so_far() {
        let map = strip(&"d".repeat(236));
        let springs = Springs::of(&map);
        let at = |x: i32| Tile::new(x, 4).centre();
        let after = |to| thirst_after(&map, &springs, Fx::ZERO, &[at(1), at(to)], crate::fx!("2.2"), false);
        assert!(after(60) < THIRSTY, "a day's march is no hardship");
        assert!(after(150) >= THIRSTY && !parched(after(150)));
        assert!(parched(after(236)));
    }

    #[test]
    fn a_road_by_the_water_is_worth_a_detour() {
        let dry = strip(&"d".repeat(156));
        let oasis = strip(&format!("{}=={}", "d".repeat(76), "d".repeat(78)));
        let at = |x: i32| Tile::new(x, 4).centre();
        let walk = |m: &GameMap| thirst_after(m, &Springs::of(m), Fx::ZERO, &[at(1), at(158)], crate::fx!("2.2"), false);
        assert!(walk(&oasis) + crate::fx!("20") < walk(&dry));
    }

    #[test]
    fn the_sea_quenches_nobody() {
        let map = GameMap::from_ascii(&"~~~~dddddddddd\n".repeat(14));
        let springs = Springs::of(&map);
        assert!((0..14).all(|x| !springs.near(Tile::new(x, 7).centre())));
    }
}
