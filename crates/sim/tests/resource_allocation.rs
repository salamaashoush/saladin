use saladin_sim::terrain::ScatterDomain;
use saladin_sim::*;
use saladin_sim::{content::*, terrain::*};
use std::collections::BTreeSet;

#[test]
fn quantity_is_conserved_even_when_every_eligible_cell_has_tiny_fitness() {
    let mut rule = node_kinds()[1];
    rule.count = 64;
    rule.patch = (1, 1);
    rule.density = |_| fx!("0.000001");
    let nodes = scatter_nodes(compose_seed(3, 1), &[rule]);
    assert_eq!(nodes.len(), 64);
    let cells: BTreeSet<_> = nodes
        .iter()
        .map(|n| (n.pos.x.floor(), n.pos.y.floor()))
        .collect();
    assert_eq!(cells.len(), nodes.len());
}

#[test]
fn modern_deposits_fill_each_budget_on_eligible_unique_cells_outside_keeps() {
    for (base, preset) in [(8, 3), (3, 1), (19, 2)] {
        let seed = compose_seed(base, preset);
        let rules = node_kinds();
        let nodes = scatter_nodes(seed, &rules);
        assert_eq!(
            nodes.len(),
            rules.iter().map(|r| r.count as usize).sum::<usize>()
        );
        let keep = KEEP_FOOTPRINT;
        let covered: BTreeSet<_> = (0..8)
            .flat_map(|slot| {
                let p = find_keep_site(seed, slot, keep);
                footprint_tiles(keep, p.x, p.y)
                    .into_iter()
                    .map(|t| (t.tx, t.ty))
            })
            .collect();
        let mut offset = 0;
        for rule in &rules {
            let mut cells = BTreeSet::new();
            for node in &nodes[offset..offset + rule.count as usize] {
                assert_eq!(
                    (node.res_type, node.yield_, node.regen),
                    (rule.res_type, rule.yield_, rule.regen)
                );
                let x = node.pos.x.floor().to_num::<i32>();
                let y = node.pos.y.floor().to_num::<i32>();
                assert!(cells.insert((x, y)), "duplicate deposit cell");
                assert!(
                    !covered.contains(&(x, y)),
                    "deposit consumed by a starting keep"
                );
                assert!(match rule.domain {
                    ScatterDomain::Land => is_passable(seed, x, y),
                    ScatterDomain::Water => is_sailable(seed, x, y),
                });
                assert!((rule.density)(&node_site(seed, node.pos.x, node.pos.y)) > Fx::ZERO);
            }
            offset += rule.count as usize;
        }
    }
}

#[test]
fn legacy_resource_rows_match_the_captured_generator() {
    for (base, preset, expected_count, expected_hash) in [
        (3, 1, 3356, 0x7721853d1ed4dc4c_u64),
        (8, 3, 1490, 0x0794a3e9cff46442_u64),
    ] {
        let nodes = scatter_nodes(base | (preset << 29), &node_kinds());
        let mut hash = 14695981039346656037_u64;
        for node in &nodes {
            for value in [
                node.pos.x.to_bits() as u64,
                node.pos.y.to_bits() as u64,
                node.res_type as u64,
                node.yield_ as u64,
                node.regen as u64,
            ] {
                hash = (hash ^ value).wrapping_mul(1099511628211);
            }
        }
        assert_eq!(nodes.len(), expected_count);
        assert_eq!(hash, expected_hash);
    }
}
