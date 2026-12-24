use crate::biomes::Biome;
use crate::biomes::{game_density, gold_density, motherlode_density, rock_density, tree_density};
use crate::constants::{
    FISH_INSHORE_CAP, FISH_INSHORE_REGEN, FISH_OFFSHORE_CAP, FISH_OFFSHORE_PCT,
    FISH_OFFSHORE_REGEN, FOOD_NODES, FOOD_YIELD, GOLD_NODES, GOLD_YIELD, MOTHERLODE_GOLD_NODES,
    MOTHERLODE_STONE_NODES, PLACER_NODES, SPAWN_MARGIN, STONE_NODES, STONE_YIELD, TREE_COUNT,
    TREE_WOOD, WORLD_SIZE,
};
use crate::math::{Fx, V2};
use crate::terrain::{NodeSite, ScatterDomain, ScatterRule};

/// The four families the present scatter deals in. `NodeKind` is what the rest
/// of the game sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceType {
    Wood,
    Stone,
    Food,
    Gold,
}

// ── where resources actually come from ───────────────────────────────────────
// A biome label alone puts gold wherever the ground is rocky. These rules read
// the geology, climate and RELIEF layers instead, so a deposit sits where its
// formation process would have put it — and, since `slope` is the same rise the
// camera draws and the pathfinder charges for, where the eye expects it.

/// Above this rise per tile topsoil creeps downhill faster than a stand can
/// root; timber fades out to nothing by `TIMBER_SLOPE_MAX`. Both track the
/// client's bare-rock ramp (`terrain::ROCK_LO/HI`, 0.26..0.75) — the last tree
/// has to be gone before the ground under it renders as a rock face.
const TIMBER_SLOPE_T: Fx = crate::fx!("0.22");
pub const TIMBER_SLOPE_MAX: Fx = crate::fx!("0.62");
/// The rise per tile that reads as a bare scarp face.
const SCARP_REF: Fx = crate::fx!("0.35");
/// Where the soil has slid off and left the bedrock quarryable whatever the
/// biome label says — this is what puts outcrops on the foothill flanks, just
/// below where the render starts stripping the ground to rock.
pub(crate) const SCREE_T: Fx = crate::fx!("0.18");
const SCREE_GAIN: Fx = crate::fx!("1.25");
/// How hard broken ground puts a herd off it.
const HERD_SLOPE_PEN: Fx = crate::fx!("2.1");
const HERD_SLOPE_FLOOR: Fx = crate::fx!("0.12");

/// Timber: the biome sets the stand, the rain sets how thick it grows, the
/// slope decides whether it grows at all.
fn timber(s: &NodeSite) -> Fx {
    let taper = ((TIMBER_SLOPE_MAX - s.slope) / (TIMBER_SLOPE_MAX - TIMBER_SLOPE_T))
        .clamp(Fx::ZERO, Fx::ONE);
    tree_density(s.biome) * (crate::fx!("0.6") + s.precip * crate::fx!("0.85")) * taper
}

/// Building stone: exposed rock. Scarps, foothills and mineralized high ground
/// quarry best; a flat meadow yields almost none.
fn exposed_rock(s: &NodeSite) -> Fx {
    if s.generation >= 2 {
        let relief = (s.slope / SCARP_REF).min(Fx::ONE);
        let soil_cover = Fx::ONE - s.fertility.clamp(Fx::ZERO, Fx::ONE) * crate::fx!("0.5");
        return relief * relief * soil_cover
            + (s.slope - SCREE_T).max(Fx::ZERO) * SCREE_GAIN;
    }
    rock_density(s.biome) * (s.slope / SCARP_REF).min(Fx::ONE)
        + (s.slope - SCREE_T).max(Fx::ZERO) * SCREE_GAIN
}

fn quarry(s: &NodeSite) -> Fx {
    if s.generation > 0 {
        return exposed_rock(s) * (Fx::ONE + s.ore);
    }
    let scarp = (s.slope / SCARP_REF).min(Fx::ONE);
    let exposed = rock_density(s.biome) + (s.slope - SCREE_T).max(Fx::ZERO) * SCREE_GAIN;
    exposed
        * (crate::fx!("0.2")
            + scarp * crate::fx!("1.05")
            + s.ore * crate::fx!("0.45")
            + s.height * crate::fx!("0.25"))
}

/// Game herds follow the grazing: fertile, watered, and flat enough to stand on.
fn herds(s: &NodeSite) -> Fx {
    let flat = (Fx::ONE - s.slope * HERD_SLOPE_PEN).max(HERD_SLOPE_FLOOR);
    game_density(s.biome)
        * (crate::fx!("0.45") + s.fertility * crate::fx!("1.15") + s.precip * crate::fx!("0.4"))
        * flat
}

/// Inshore fishing: the shelf, the river reaches and the lakes. Keyed on the
/// water the school is IN, not the beach beside it — the old rule read
/// `adjacent_water` from a LAND tile, so its Lake branch (the richest row in the
/// table, and the one the Lake biome's "inland fishery" blurb was written for)
/// could only fire on a lakeshore that also touched the sea, which is almost
/// nowhere. Both inland branches place for the first time here.
fn inshore(s: &NodeSite) -> Fx {
    match s.biome {
        Biome::Lake => crate::fx!("0.9"),
        Biome::ShallowWater => crate::fx!("0.55"),
        Biome::River => crate::fx!("0.35"),
        _ => Fx::ZERO,
    }
}

/// The offshore grounds. DeepWater is a sufficient proxy for "out to sea":
/// 99%+ of water one tile from a beach is still shelf, so the deep IS the
/// distance, and no shore-distance field is needed to find it.
fn offshore(s: &NodeSite) -> Fx {
    match s.biome {
        Biome::DeepWater => crate::fx!("0.28"),
        _ => Fx::ZERO,
    }
}

/// Gold veins live in mineralized rock — the orogenic belts and volcanic arcs
/// the plate field marks out, not any old hillside.
fn vein(s: &NodeSite) -> Fx {
    if s.generation > 0 {
        return exposed_rock(s) * s.ore;
    }
    gold_density(s.biome) * (crate::fx!("0.25") + s.ore * crate::fx!("1.8"))
}

/// Placer gold: grains weathered out of the highlands and dropped in the gravel
/// of a channel below them. Cheap, safe, early - and it runs out.
fn placer(s: &NodeSite) -> Fx {
    if !matches!(
        s.biome,
        Biome::Wadi | Biome::Sand | Biome::Marsh | Biome::Oasis
    ) && !s
        .adjacent_water
        .is_some_and(crate::biomes::biome_is_fresh_water)
    {
        return Fx::ZERO;
    }
    (s.ore * crate::fx!("1.1")).min(crate::fx!("0.7"))
}

/// Rich deposits favor mineralized exposed bedrock, including wooded scarps.
fn motherlode(s: &NodeSite) -> Fx {
    if s.generation >= 2 {
        return exposed_rock(s) * s.ore * s.ore;
    }
    let scarp = (s.slope / SCARP_REF).min(Fx::ONE);
    motherlode_density(s.biome)
        * (crate::fx!("0.15") + s.ore * crate::fx!("1.4") + scarp * crate::fx!("0.45"))
}

/// Scatter rules for all node kinds. Food splits between fisheries and herds.
pub fn node_kinds() -> Vec<ScatterRule> {
    let food_fish = (FOOD_NODES * 2 + 2) / 5;
    let food_game = FOOD_NODES - food_fish;
    let deep = food_fish * FISH_OFFSHORE_PCT / 100;
    let shelf = food_fish - deep;
    // stone/gold land as tight AoE-style deposits (4-5 / 5-7 nodes per
    // patch); trees clump via the grove mask; animals roam as singles
    let land = ScatterDomain::Land;
    let water = ScatterDomain::Water;
    vec![
        ScatterRule {
            res_type: ResourceType::Wood,
            count: TREE_COUNT,
            yield_: TREE_WOOD,
            density: timber,
            domain: land,
            regen: 0,
            clustered: true,
            settle_on_flat_ground: false,
            patch: (1, 1),
        },
        ScatterRule {
            res_type: ResourceType::Stone,
            count: STONE_NODES,
            yield_: STONE_YIELD,
            density: quarry,
            domain: land,
            regen: 0,
            clustered: false,
            settle_on_flat_ground: false,
            patch: (4, 5),
        },
        ScatterRule {
            res_type: ResourceType::Food,
            count: food_game,
            yield_: FOOD_YIELD,
            density: herds,
            domain: land,
            regen: 0,
            clustered: false,
            settle_on_flat_ground: true,
            patch: (1, 1),
        },
        ScatterRule {
            res_type: ResourceType::Food,
            count: shelf,
            yield_: FISH_INSHORE_CAP,
            density: inshore,
            domain: water,
            regen: FISH_INSHORE_REGEN,
            clustered: false,
            settle_on_flat_ground: false,
            patch: (1, 1),
        },
        ScatterRule {
            res_type: ResourceType::Food,
            count: deep,
            yield_: FISH_OFFSHORE_CAP,
            density: offshore,
            domain: water,
            regen: FISH_OFFSHORE_REGEN,
            clustered: false,
            settle_on_flat_ground: false,
            patch: (2, 3),
        },
        ScatterRule {
            res_type: ResourceType::Gold,
            count: GOLD_NODES,
            yield_: GOLD_YIELD,
            density: vein,
            domain: land,
            regen: 0,
            clustered: false,
            settle_on_flat_ground: false,
            patch: (5, 7),
        },
        ScatterRule {
            res_type: ResourceType::Gold,
            count: PLACER_NODES,
            yield_: GOLD_YIELD / 2,
            density: placer,
            domain: land,
            regen: 0,
            clustered: false,
            settle_on_flat_ground: false,
            patch: (2, 3),
        },
        ScatterRule {
            res_type: ResourceType::Gold,
            count: MOTHERLODE_GOLD_NODES,
            yield_: GOLD_YIELD * 2,
            density: motherlode,
            domain: land,
            regen: 0,
            clustered: false,
            settle_on_flat_ground: false,
            patch: (6, 8),
        },
        ScatterRule {
            res_type: ResourceType::Stone,
            count: MOTHERLODE_STONE_NODES,
            yield_: STONE_YIELD * 2,
            density: motherlode,
            domain: land,
            regen: 0,
            clustered: false,
            settle_on_flat_ground: false,
            patch: (5, 7),
        },
    ]
}

/// Deterministic spawn anchor per joining player index (8 well-spread starts:
/// four corners then four edge midpoints, interleaved so early joiners take
/// opposite corners).
pub fn spawn_corner(index: usize) -> V2 {
    let lo = Fx::from_num(SPAWN_MARGIN);
    let hi = Fx::from_num(WORLD_SIZE - SPAWN_MARGIN);
    let mid = Fx::from_num(WORLD_SIZE) / Fx::from_num(2);
    let anchors = [
        V2::new(lo, lo),
        V2::new(hi, hi),
        V2::new(hi, lo),
        V2::new(lo, hi),
        V2::new(mid, lo),
        V2::new(mid, hi),
        V2::new(lo, mid),
        V2::new(hi, mid),
    ];
    anchors[index % anchors.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_kinds_split_food() {
        let n = node_kinds();
        assert_eq!(n.len(), 9);
        let food_total: i32 =
            n.iter().filter(|r| r.res_type == ResourceType::Food).map(|r| r.count).sum();
        assert_eq!(food_total, FOOD_NODES);
    }

    #[test]
    fn spawn_corners_are_distinct_and_spread() {
        let a = spawn_corner(0);
        let b = spawn_corner(1);
        assert_ne!(a, b);
        assert!(a.x < b.x && a.y < b.y);
    }
}
