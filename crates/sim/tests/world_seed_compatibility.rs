#[path = "common/world_digest.rs"]
mod world_digest;

#[test]
fn legacy_worlds_retain_their_complete_terrain_routes_starts_and_resources() {
    for row in include_str!("fixtures/legacy-world-digests.tsv").lines() {
        let (seed, expected) = row.split_once('\t').unwrap();
        let seed = seed.parse().unwrap();
        let expected = u64::from_str_radix(expected, 16).unwrap();
        assert_eq!(world_digest::digest(seed), expected, "world {seed} changed");
    }
}

#[test]
fn new_geography_has_a_distinct_cache_key_without_consuming_legacy_base_bits() {
    let old = u32::MAX as u64;
    let current = saladin_sim::terrain::compose_seed(saladin_sim::terrain::seed_base(old), saladin_sim::terrain::seed_preset(old));
    assert_eq!(saladin_sim::terrain::seed_generation(old), 1);
    assert_eq!(saladin_sim::terrain::seed_generation(current), 4);
    assert_eq!(saladin_sim::terrain::seed_base(old), saladin_sim::terrain::seed_base(current));
    assert_ne!(old, current);
    assert!(!std::ptr::eq(saladin_sim::worldgrid::world_grid(old), saladin_sim::worldgrid::world_grid(current)));
}
