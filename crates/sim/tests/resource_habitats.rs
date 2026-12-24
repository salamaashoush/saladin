use saladin_sim::*;
use saladin_sim::{content::*, terrain::*};

fn rows(nodes: &[ScatteredNode]) -> Vec<(V2, ResourceType, i32, i32)> {
    nodes.iter().map(|n| (n.pos, n.res_type, n.yield_, n.regen)).collect()
}

#[test]
fn local_settlement_preserves_every_legacy_resource_row() {
    let rules = node_kinds();
    let mut unsettled = rules.clone();
    for rule in &mut unsettled {
        rule.settle_on_flat_ground = false;
    }
    for base in [3, 12, 21] {
        for preset in 0..4 {
            let seed = base | (preset << 29);
            assert_eq!(seed_generation(seed), 0);
            assert_eq!(
                rows(&scatter_nodes(seed, &rules)),
                rows(&scatter_nodes(seed, &unsettled)),
                "legacy seed {seed} changed its resource scatter"
            );
        }
    }
}

#[test]
fn a_herd_finds_stable_footing_within_its_selected_pasture() {
    let mut rules = node_kinds();
    for rule in &mut rules {
        rule.count = i32::from(rule.settle_on_flat_ground);
    }
    let herd = rules.iter().position(|r| r.settle_on_flat_ground).expect("herd rule");
    let mut unsettled = rules.clone();
    unsettled[herd].settle_on_flat_ground = false;
    let mut improved = 0;
    for base in [3, 12, 21] {
        for preset in 0..4 {
            let seed = compose_seed(base, preset);
            let before = scatter_nodes(seed, &unsettled);
            let after = scatter_nodes(seed, &rules);
            assert_eq!(before.len(), 1);
            assert_eq!(after.len(), 1);
            let (from, to) = (before[0].pos, after[0].pos);
            let d = to.sub(from);
            assert!(d.x.abs() <= Fx::ONE && d.y.abs() <= Fx::ONE);
            assert_eq!(d.x, d.x.floor(), "settlement changed horizontal jitter");
            assert_eq!(d.y, d.y.floor(), "settlement changed vertical jitter");
            assert_eq!(region_at(seed, from.x, from.y), region_at(seed, to.x, to.y));
            let origin = node_site(seed, from.x, from.y);
            let settled = node_site(seed, to.x, to.y);
            assert_eq!(settled.biome, origin.biome);
            assert!(settled.slope <= origin.slope);
            if settled.slope == origin.slope {
                assert_eq!(from, to, "equal footing should keep the original site");
            } else {
                improved += 1;
            }
            assert!(
                hash2(
                    to.x.floor().to_num::<i32>(),
                    to.y.floor().to_num::<i32>(),
                    rng::mix_seed(seed as u32, herd as u32 + 1) as u64,
                ) < (rules[herd].density)(&settled),
                "settlement bypassed the pasture's density gate"
            );
        }
    }
    assert!(improved > 0, "no herd found better footing");
}

#[test]
fn settling_preserves_herd_numbers_without_relocating_other_resources() {
    let rules = node_kinds();
    let wanted: usize = rules.iter().filter(|r| r.settle_on_flat_ground).map(|r| r.count as usize).sum();
    let mut unsettled = rules.clone();
    for rule in &mut unsettled {
        rule.settle_on_flat_ground = false;
    }
    for base in [3, 12, 21] {
        for preset in 0..4 {
            let seed = compose_seed(base, preset);
            let before = scatter_nodes(seed, &unsettled);
            let after = scatter_nodes(seed, &rules);
            let is_herd = |n: &&ScatteredNode| n.res_type == ResourceType::Food && is_land(seed, n.pos.x, n.pos.y);
            let herds: Vec<_> = after.iter().filter(is_herd).collect();
            assert_eq!(herds.len(), wanted, "seed {seed} lost herds while settling");
            let tiles: std::collections::BTreeSet<_> = herds
                .iter()
                .map(|n| (n.pos.x.floor().to_num::<i32>(), n.pos.y.floor().to_num::<i32>()))
                .collect();
            assert_eq!(tiles.len(), herds.len(), "seed {seed} stacked herds on one tile");
            let other = |nodes: &[ScatteredNode]| {
                nodes.iter().filter(|n| !is_herd(n)).map(|n| (n.pos, n.res_type, n.yield_, n.regen)).collect::<Vec<_>>()
            };
            assert_eq!(other(&before), other(&after), "seed {seed} moved another resource kind");
        }
    }
}
