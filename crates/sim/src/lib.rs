//! Deterministic, engine-agnostic simulation core for Saladin. No Bevy, no
//! floats: all gameplay math is fixed-point so every client re-simulates to a
//! bit-identical state under lockstep. The Bevy client and the headless server
//! both depend on this crate.

pub mod ai;
pub mod biomes;
pub mod build_panel;
pub mod buildings;
pub mod buildings_defs;
pub mod climate;
pub mod combat;
pub mod constants;
pub mod content;
pub mod economy;
pub mod elevation;
pub mod enums;
pub mod farming;
pub mod formation;
pub mod garrison;
pub mod los;
pub mod match_state;
pub mod math;
pub mod morale;
pub mod noise;
pub mod pathfinding;
pub mod placement;
pub mod plates;
mod geography;
pub mod channels;
pub mod surface;
mod basins;
mod hydrology;
mod geomorphology;
pub use basins::WaterBalance;
pub mod presets;
pub mod research;
pub mod rng;
pub mod roster;
pub mod spatial;
pub mod supply;
pub mod tech;
pub mod terrain;
pub mod units;
pub mod worldgrid;

pub use ai::{
    AiPhase, AssaultIntel, BuildAction, BuildDecision, Census, EMPTY_CENSUS, FIELD_UNITS,
    FieldLabour, PlannerState, PlannerTuning, field_labour,
    SquadRole, TacticalTarget, TacticalTuning, ThreatState, TradeDecision, army_power,
    counter_composition, counter_score, count_own_kind, dynamic_army_target,
    dynamic_peasant_target, eats_food, food_crisis, food_cushion, mustered, next_army_kind, next_build,
    next_phase, next_trade, raid_quota, ranked_counters, recall_count, should_assault,
    should_recall, should_retreat, squad_role, target_for_role, counter_dps, unit_power,
    naval_wanted,
};
pub use content::{
    AiDifficulty, AiProfile, MATCH_PRESETS, MAX_AI_OPPONENTS, MatchPreset, PLAYER_COLORS,
    ResourceDef, TIMBER_SLOPE_MAX, ai_name, ai_profile, alloc_slot, enemy_faction, faction_label,
    node_kinds, planner_tuning, resource_def, spawn_corner, tactical_tuning,
};
pub use los::{
    GARRISON_OVERLOOK, LOS_MAX_STEPS, PARAPET_ELEV, Sight, clear_line, has_line_of_fire,
    parapet_overlook,
};
pub use match_state::{MatchStatus, match_simulates};
pub use placement::{PlacementBuilding, PlacementContext, PlacementPlan, PlacementSnapshot, PlacementUnit};
pub use biomes::{
    Biome, BiomeDef, WaterClass, biome_buildable, biome_def,
    biome_is_fresh_water, biome_is_water, biome_passable, biome_sailable, fish_density,
    game_density, gold_density, motherlode_density, move_cost_mul, rock_density, tree_density,
    water_class,
};
pub use climate::{CLIMATES, ClimateArchetype, climate_archetype, highland, whittaker};
pub use plates::{PlateSample, Plates};
pub use pathfinding::{
    AStar, Flood, MAX_EXPANSIONS, Reach, Smoothing, approach_tile, approach_tile_in,
    clear_straight_line, find_path_grid, line_of_sight, nearest_passable_grid,
    nearest_reachable_passable_grid, reach_budget,
};
pub use terrain::{
    Domain, FAIR_MIN_FOOD, FAIR_MIN_STONE, FAIR_MIN_WOOD, FAIR_RADIUS, ScatterRule, ScatteredNode,
    TerrainSample, compose_seed, fair_start_nodes, find_land_near, is_coastal, is_land,
    NodeSite, belt_at, fertility_at, is_passable, node_reachable, node_site, ore_at, passable_grid,
    region_at, slope_at,
    region_grid, surface_height, temp_at, world_climate, move_cost_at, move_cost_grid,
    dominant_region, buildable_grid, domain_passable, domain_point_passable, domain_segment_clear, find_keep_site, is_buildable_tile,
    is_sailable, is_water_tile, main_water_body, sailable_grid, sample_terrain, scatter_nodes,
    sea_reachable, seed_base, seed_bias, seed_generation, seed_preset, start_point, start_regions,
    water_region_at,
    water_region_grid,
    water_surface_at,
    ground_surface_at,
};
pub use buildings::{
    BUILD_SLOPE_MAX, FOUNDATION_RELIEF, Occupant, PlaceError, Tile, accepts, berth_is_seagoing,
    berth_of, build_rate,
    cancel_refund, check_build, check_place, composes_with_walls, demolish_refund, town_reach,
    find_buildable_near, footprint_relief, soil_quality, gate_blocks, hp_step, operational,
    place_error_text, repair_charge, repair_installment, site_start_hp, work_step,
    footprint_center, footprint_tiles, has_passable_approach, occupancy_set,
    tile_key,
};
pub use buildings_defs::{
    ACCEPTS_ALL, ACCEPTS_FOOD, BUILD_CATEGORIES, AuraTarget, BuildCategory, BuildingDef, WorkAura,
    building_def, res_bit,
};
pub use combat::{
    Attacker, CombatAct, DEFENSIVE_LEASH, SIEGE_VS_STRUCTURE, acquire_target, building_damage,
    charge_multiplier, combat_action, effective_damage, effective_damage_vs,
};
pub use constants::*;
pub use economy::{
    FOOD_RESERVE_PER_POP, GATHER_PRIORITY, ResourceCost, Stockpile, TradeResult,
    balanced_gather_types, food_low, harvest_reach, market_buy, market_sale,
};
pub use elevation::{
    ELEV_BONUS_MAX, ELEV_BONUS_SPAN, elevation, elevation_at, elevation_range_bonus, elevation_reach,
};
pub use enums::*;
pub use farming::{field_cap, field_growth, field_growth_exact, harvest_standing, lodge_loss};
pub use formation::{
    FLANK_MULT, FRONT_COS, FormationShape, HEADINGS, HEADING_DIRS, MIN_PITCH, REAR_MULT,
    assign_slots, facing_multiplier, formation_pitch, heading_axes, heading_dir, heading_of,
    is_flank, is_frontal, is_rear, rotate, slot_offset,
};
pub use garrison::{
    GarrisonOccupant, GarrisonShooter, GarrisonShot, GarrisonTarget, can_garrison,
    can_host_garrison, garrison_fire_power, garrison_free_slots, garrison_volley,
};
pub use morale::{
    BOMBARD_MORALE_WEIGHT, DISCIPLINE_BONUS, MORALE_MAX, MORALE_MIN, RALLY_THRESHOLD,
    ROUT_THRESHOLD, bombard_morale, breaking_damage,
    disciplined_resolve, has_rallied, is_routing, morale_after_hit, morale_after_hit_resolve,
    morale_recover, rally_cooldown, should_rout,
};
pub use presets::{MAP_PRESETS, MapBias, MapPreset, NEUTRAL_BIAS, bias_of, map_preset_by_id, map_preset_by_index};
pub use spatial::{CELL_COUNT, CELL_SIZE, CELLS_PER_ROW, cell_coords, cell_of, cells_in_radius, surrounding_cells};
pub use build_panel::{BuildRowState, BuildStatus, build_panel_state, build_row_state};
pub use research::{
    ALL_TECHS, building_hp_delta, ResearchProgressRow, ResearchRowState, ResearchStatus, Tech, UpgradeDef,
    effective_building_def, effective_unit_def, has_tech, research_panel_state, set_tech, tech_bit,
    techs_in_mask, upgrade_def,
};
pub use supply::{
    CAMPAIGN_TICKS, DESERT_GRIT, DESERT_RATION, FAMINE_RATION, FIELD_RATION, FORAGE_PER_TICK,
    FULL_RATION, MAX_STRAIN, SUPPLY_RADIUS, SUPPLY_SPAN, SupplyResult, apply_supply, apply_supply_with_credit,
    campaign_reserve, deserts, draws_rations, fatigue_ticks, forage_yield, man_draw, morale_ceiling,
    ration, strain, supply_bill,
};
pub use tech::{all_prereqs, has_prereq, has_prereq_all};
pub use math::{
    Fnv1a, Fx, Located, ONE, StepResult, V2, ZERO, dist, dist2, fx_sqrt, nearest_index,
    nearest_within, step_toward,
};
pub use rng::{Rng, hash2, hash2_u32};
pub use units::{UnitDef, applied_bonus, unit_def};
pub use roster::{
    FACTION_AYYUBID, FACTION_BOTH, FACTION_CRUSADER, faction_bit, faction_roster, fields_unit,
    hall_label, roster_for, trainer_of,
};
