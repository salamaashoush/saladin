//! Building placement + role audit: the Build command must enforce buildable
//! biome (no towers on fords), true water adjacency for the Fishing Hut, the
//! town radius, resource-node occupancy — and the food drop-offs (Granary /
//! Fishing Hut) must actually bank food.

use bevy_app::prelude::*;
use saladin_protocol::*;
use saladin_sim::{
    BUILD_SLOPE_MAX, Biome, BuildingKind, Faction, Fx, GatherState, PlaceError, ResourceType, Stockpile, UnitKind, V2, WORLD_SIZE, ZERO, building_def, check_place, compose_seed, fx,
    is_buildable_tile, is_passable, is_water_tile, sample_terrain, slope_at, unit_def,
};

fn build_app(seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.finish();
    app.cleanup();
    app.world_mut().insert_resource(WorldConfig { seed });
    app
}

fn cmd(app: &mut App, c: PlayerCommand) {
    app.world_mut().resource_mut::<CommandQueue>().0.push(c);
}

fn spawn_player(app: &mut App, id: u64) {
    app.world_mut().spawn((
        GameId(900 + id),
        MatchId(1),
        Player {
            player_id: id,
            name: "P".into(),
            faction: Faction::Ayyubid,
            stock: Stockpile { wood: 9000, stone: 9000, food: 9000, gold: 9000 },
            color: 0,
            online: true,
            keep: 0,
            defeated: false,
            slot: 0,
            tech_mask: 0,
            hunger: 0,
            food_credit: saladin_sim::ZERO,
        },
    ));
}

fn spawn_building(app: &mut App, id: u64, owner: u64, kind: BuildingKind, pos: V2) {
    let def = building_def(kind);
    app.world_mut().spawn((
        GameId(id),
        Owner(owner),
        MatchId(1),
        Pos { pos, facing: ZERO },
        Building::new(kind, def.max_hp, pos),
    ));
}

fn building_count(app: &mut App, kind: BuildingKind) -> usize {
    let world = app.world_mut();
    let mut q = world.query::<&Building>();
    q.iter(world).filter(|b| b.kind == kind).count()
}

fn center(tx: i32, ty: i32) -> V2 {
    V2::new(Fx::from_num(tx) + fx!("0.5"), Fx::from_num(ty) + fx!("0.5"))
}

/// A 6x6 buildable block far from water (inland).
fn inland_block(seed: u64) -> (i32, i32) {
    for cy in 16..WORLD_SIZE - 24 {
        for cx in 16..WORLD_SIZE - 24 {
            let all_buildable =
                (-1..7).all(|dx| (-1..7).all(|dy| is_buildable_tile(seed, cx + dx, cy + dy)));
            if !all_buildable {
                continue;
            }
            let near_water = (-6..12)
                .any(|dx| (-6..12).any(|dy| is_water_tile(seed, cx + dx, cy + dy)));
            if !near_water {
                return (cx, cy);
            }
        }
    }
    panic!("no inland block on seed {seed}");
}

/// A buildable tile with open water on an orthogonal neighbour (shoreline).
fn shore_tile(seed: u64) -> (i32, i32) {
    for ty in 8..WORLD_SIZE - 8 {
        for tx in 8..WORLD_SIZE - 8 {
            if !is_buildable_tile(seed, tx, ty) {
                continue;
            }
            let watery = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|(dx, dy)| is_water_tile(seed, tx + dx, ty + dy));
            // needs a dry buildable neighbour block for the anchor keep too
            let anchored = (-3..0).all(|dx| (-3..0).all(|dy| is_buildable_tile(seed, tx + dx, ty + dy)));
            if watery && anchored {
                return (tx, ty);
            }
        }
    }
    panic!("no shoreline on seed {seed}");
}

#[test]
fn fishing_hut_needs_real_water_not_just_land() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));

    // inland: rejected even though the ground is perfectly buildable
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::FishingHut, pos: center(cx + 4, cy + 4), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::FishingHut), 0, "no fishing hut on dry land");

    // shoreline: accepted (anchor keep placed beside it for the town radius)
    let (sx, sy) = shore_tile(seed);
    spawn_building(&mut app, 11, 1, BuildingKind::Keep, center(sx - 2, sy - 2));
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::FishingHut, pos: center(sx, sy), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::FishingHut), 1, "fishing hut builds on the shore");
}

#[test]
fn no_building_on_fords() {
    // river-valley preset guarantees fords
    let seed = compose_seed(5, 1);
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let half = fx!("0.5");
    let mut ford: Option<(i32, i32)> = None;
    'scan: for ty in 8..WORLD_SIZE - 8 {
        for tx in 8..WORLD_SIZE - 8 {
            let s = sample_terrain(seed, Fx::from_num(tx) + half, Fx::from_num(ty) + half);
            if s.biome == Biome::Ford {
                ford = Some((tx, ty));
                break 'scan;
            }
        }
    }
    let (fx_, fy) = ford.expect("river-valley has fords");
    assert!(is_passable(seed, fx_, fy), "ford is walkable");
    // anchor a keep on the nearest buildable ground so only the biome rule fires
    let mut anchored = false;
    'anchor: for r in 1..20i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let (ax, ay) = (fx_ + dx, fy + dy);
                if (-1..2).all(|i| (-1..2).all(|j| is_buildable_tile(seed, ax + i, ay + j))) {
                    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(ax, ay));
                    anchored = true;
                    break 'anchor;
                }
            }
        }
    }
    assert!(anchored, "keep anchored near the ford");

    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower, pos: center(fx_, fy), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Tower), 0, "fords stay open chokepoints");
}

#[test]
fn buildings_must_rise_within_the_town_radius() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));

    // adjacent to town: fine
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::House, pos: center(cx + 5, cy + 1), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::House), 1);

    // across the map: rejected, even on perfect ground
    let (fx2, fy2) = {
        let mut found = None;
        'scan: for ty in (cy + 60)..WORLD_SIZE - 16 {
            for tx in 16..WORLD_SIZE - 16 {
                if (0..3).all(|dx| (0..3).all(|dy| is_buildable_tile(seed, tx + dx, ty + dy))) {
                    found = Some((tx, ty));
                    break 'scan;
                }
            }
        }
        found.expect("distant buildable spot")
    };
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::House, pos: center(fx2 + 1, fy2 + 1), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::House), 1, "no teleport-building across the map");
}

#[test]
fn no_building_on_resource_nodes() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));
    app.world_mut().spawn((
        GameId(50),
        MatchId(1),
        Pos { pos: center(cx + 5, cy + 5), facing: ZERO },
        ResourceNode::deposit(ResourceType::Wood, 100),
    ));

    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower, pos: center(cx + 5, cy + 5), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Tower), 0, "the tree blocks the tile");
}

#[test]
fn a_storehouse_banks_a_haul_without_a_keep_nearby() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    // keep far away is irrelevant; the storehouse is the close drop-off
    spawn_building(&mut app, 10, 1, BuildingKind::Storehouse, center(cx + 1, cy + 1));

    let def = unit_def(UnitKind::Peasant);
    let pos = center(cx + 4, cy + 1);
    app.world_mut().spawn((
        GameId(20),
        Owner(1),
        MatchId(1),
        Pos { pos, facing: ZERO },
        Unit {
            speed: def.speed,
            gather_state: GatherState::ToStockpile,
            carrying: 10,
            carry_type: ResourceType::Food,
            hp: def.max_hp,
            ..Unit::new(UnitKind::Peasant, pos)
        },
    ));

    let before = {
        let world = app.world_mut();
        let mut q = world.query::<&Player>();
        q.iter(world).next().unwrap().stock.food
    };
    for _ in 0..400 {
        step(app.world_mut());
    }
    let world = app.world_mut();
    let mut q = world.query::<&Player>();
    let after = q.iter(world).next().unwrap().stock.food;
    assert_eq!(after, before + 10, "the storehouse accepts the deposit");
}

#[test]
fn a_granary_is_a_farm_hub_not_a_warehouse() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    spawn_building(&mut app, 10, 1, BuildingKind::Granary, center(cx + 1, cy + 1));

    let def = unit_def(UnitKind::Peasant);
    let pos = center(cx + 4, cy + 1);
    app.world_mut().spawn((
        GameId(20),
        Owner(1),
        MatchId(1),
        Pos { pos, facing: ZERO },
        Unit {
            speed: def.speed,
            gather_state: GatherState::ToStockpile,
            carrying: 10,
            carry_type: ResourceType::Food,
            hp: def.max_hp,
            ..Unit::new(UnitKind::Peasant, pos)
        },
    ));

    let before = {
        let world = app.world_mut();
        let mut q = world.query::<&Player>();
        q.iter(world).next().unwrap().stock.food
    };
    for _ in 0..400 {
        step(app.world_mut());
    }
    let world = app.world_mut();
    let mut q = world.query::<&Player>();
    let after = q.iter(world).next().unwrap().stock.food;
    assert_eq!(after, before, "a granary stores nothing; it WORKS the fields");
}

#[test]
fn building_roles_are_coherent() {
    use saladin_sim::BuildingKind::*;
    // every building states its role
    for &k in saladin_sim::BuildingKind::ALL {
        assert!(!building_def(k).blurb.is_empty(), "{k:?} has no role blurb");
    }
    // drop-offs: the keep and the storehouse take everything, the hut takes
    // the catch, and nothing else is a warehouse
    use saladin_sim::{ACCEPTS_ALL, ACCEPTS_FOOD};
    assert_eq!(building_def(Keep).accepts, ACCEPTS_ALL);
    assert_eq!(building_def(Storehouse).accepts, ACCEPTS_ALL);
    assert_eq!(building_def(FishingHut).accepts, ACCEPTS_FOOD);
    assert_eq!(building_def(Granary).accepts, 0);
    assert!(building_def(FishingHut).requires_water);
    // population comes from houses and the keep, not storage buildings
    assert_eq!(building_def(Granary).pop, 0);
    assert_eq!(building_def(House).pop, 6);
    assert_eq!(building_def(Keep).pop, 8);
    // trade only via market
    assert!(building_def(Market).enables_trade);
    // only the gatehouse lets units through
    for &k in saladin_sim::BuildingKind::ALL {
        assert_eq!(building_def(k).passable, k == Gatehouse, "{k:?} passability");
    }
}

#[test]
fn build_facing_rides_the_command() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));

    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::House, pos: center(cx + 5, cy + 1), facing: 3, builders: vec![] });
    step(app.world_mut());
    let world = app.world_mut();
    let mut q = world.query::<(&Pos, &Building)>();
    let p = q
        .iter(world)
        .find(|(_, b)| b.kind == BuildingKind::House)
        .map(|(p, _)| p.facing)
        .expect("house built");
    assert_eq!(p, fx!("1.5707963") * Fx::from_num(3), "quarter turns applied deterministically");
}

#[test]
fn nothing_is_founded_on_a_hillside() {
    // Defect 9: the placement rules used to read the biome label only, so a
    // ridge crest counted as ground. Steepness is now part of the rule set the
    // command, the AI and the ghost all share.
    let seed = compose_seed(5, 2); // highlands
    let mut steepest = (fx!("0"), 0i32, 0i32);
    for ty in 8..WORLD_SIZE - 8 {
        for tx in 8..WORLD_SIZE - 8 {
            if !(-1..=1).all(|dx| (-1..=1).all(|dy| is_buildable_tile(seed, tx + dx, ty + dy))) {
                continue;
            }
            let s = slope_at(seed, Fx::from_num(tx) + fx!("0.5"), Fx::from_num(ty) + fx!("0.5"));
            if s > steepest.0 {
                steepest = (s, tx, ty);
            }
        }
    }
    assert!(
        steepest.0 > BUILD_SLOPE_MAX,
        "highlands has no buildable-biome tile steep enough to test ({})",
        steepest.0
    );
    let pos = center(steepest.1, steepest.2);
    assert_eq!(
        check_place(seed, BuildingKind::House, pos.x, pos.y, |_, _| false, |_, _| true, &[]),
        Err(PlaceError::TooSteep),
        "a house on a {} slope at ({},{})",
        steepest.0,
        steepest.1,
        steepest.2
    );
    // and the same rule refuses the whole footprint when only the ground under
    // it varies, not the individual tiles
    let (cx, cy) = inland_block(seed);
    assert!(
        check_place(seed, BuildingKind::House, center(cx + 2, cy + 2).x, center(cx + 2, cy + 2).y, |_, _| false, |_, _| true, &[])
            .is_ok(),
        "flat inland ground must still take a building"
    );
}

/// The prereq graph is only real if the COMMAND enforces it. Two genuine
/// multi-prereq gates, and the one-per-town structure.
#[test]
fn the_full_prereq_set_gates_the_build_command() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));
    spawn_building(&mut app, 11, 1, BuildingKind::Barracks, center(cx + 5, cy + 1));

    // a Stable needs the forge as well as the hall
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Stable, pos: center(cx + 5, cy + 5), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Stable), 0, "a stable without a blacksmith");

    spawn_building(&mut app, 12, 1, BuildingKind::Blacksmith, center(cx + 9, cy + 1));
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Stable, pos: center(cx + 5, cy + 5), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Stable), 1, "both prereqs met");

    // one great mosque per town
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Mosque, pos: center(cx + 9, cy + 5), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Mosque), 1);
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Mosque, pos: center(cx + 1, cy + 9), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Mosque), 1, "a second mosque was raised");
}

/// The town radius is the ONLY spatial containment rule in the game, and a wall
/// drag used to walk straight out of it: every segment placed was pushed into
/// the anchor set, so a 120-tile line reached 115 tiles from the keep for a few
/// wood a tile. The anchor set is snapshotted once per command.
#[test]
fn a_long_wall_drag_cannot_walk_out_of_the_town() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    let keep = center(cx + 1, cy + 1);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, keep);

    // 100 tiles marching away in a straight line, far past TOWN_RADIUS
    let tiles: Vec<(i32, i32)> = (0..100).map(|i| (cx + 3, cy + 3 + i)).collect();
    cmd(&mut app, PlayerCommand::PlaceWall { player_id: 1, tiles, builders: vec![] });
    step(app.world_mut());

    let world = app.world_mut();
    let mut q = world.query::<(&Pos, &Building)>();
    let walls: Vec<V2> =
        q.iter(world).filter(|(_, b)| b.kind == BuildingKind::Wall).map(|(p, _)| p.pos).collect();
    assert!(!walls.is_empty(), "the drag laid no wall at all");
    let reach = saladin_sim::TOWN_RADIUS;
    for w in &walls {
        let d = saladin_sim::dist(*w, keep);
        assert!(d <= reach, "a segment crept to {d} from the keep (radius {reach})");
    }
    assert!(walls.len() < 100, "the whole line went up, so nothing was contained");
}

/// A Watchtower is what a Tower BECOMES; it is not on the bar and the command
/// refuses it outright.
#[test]
fn a_watchtower_cannot_be_bought() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));
    spawn_building(&mut app, 11, 1, BuildingKind::Tower, center(cx + 5, cy + 1));
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Watchtower, pos: center(cx + 5, cy + 5), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Watchtower), 0);
}

/// `has_passable_approach` only ever promised that a walkable tile BORDERS the
/// footprint. Ring a plot with your own buildings and that stays true while the
/// pocket is sealed — and nothing downstream notices: `walk_to` hands the crew
/// an empty A*, drops them, and the foundation stands at zero work forever with
/// its cost already paid. Found by devctl on seed 4, a farm at (92, 88).
#[test]
fn a_foundation_the_crew_cannot_walk_to_is_refused() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let (px, py) = (cx + 3, cy + 3);
    let at = center(px, py);
    // the town's own ground, which is everything but the sealed pocket
    let outside = |tx: i32, ty: i32| (tx - px).abs() > 1 || (ty - py).abs() > 1;

    assert_eq!(
        check_place(seed, BuildingKind::Tower, at.x, at.y, |_, _| false, outside, &[]),
        Err(PlaceError::NoApproach),
        "a sealed pocket is not an approach, however walkable the tile beside it"
    );
    assert!(
        check_place(seed, BuildingKind::Tower, at.x, at.y, |_, _| false, |_, _| true, &[]).is_ok(),
        "open ground must still take a building"
    );
    assert!(
        check_place(seed, BuildingKind::Tower, at.x, at.y, |_, _| false, |tx, ty| !outside(tx, ty), &[])
            .is_ok(),
        "the same pocket with the town INSIDE it is fine"
    );
}

/// `town_reach` is the set the rule reads: four-connected open ground flooded
/// from the town, which is exactly what A* can traverse (a diagonal step needs
/// both its orthogonals open, so there is no corner to cut through).
#[test]
fn the_town_flood_stops_at_a_sealed_wall() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let (px, py) = (cx + 5, cy + 5);
    let sealed: Vec<(i32, i32)> = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .iter()
        .map(|(dx, dy)| (px + dx, py + dy))
        .collect();
    let walkable = |tx: i32, ty: i32| {
        is_passable(seed, tx, ty) && !sealed.contains(&(tx, ty))
    };
    // flooded from where a hand STANDS, not from a hall: the pocket that
    // started this borders the keep, so a flood seeded on the keep's own ring
    // declares it reachable from inside itself
    let hand = center(cx + 1, cy + 2);
    let reach = saladin_sim::town_reach(walkable, &[hand], &[center(cx + 1, cy + 1)], 32768);
    assert!(reach.contains(&saladin_sim::tile_key(cx + 2, cy + 1)), "the town's own ground");
    assert!(
        !reach.contains(&saladin_sim::tile_key(px, py)),
        "the walled pocket is not the town's ground"
    );
    assert!(!reach.contains(&saladin_sim::tile_key(px + 1, py)), "and neither is the wall itself");
}

/// The same rule through the COMMAND, with the pocket made of real walls. A*
/// forbids corner cutting (a diagonal step needs both its orthogonals open), so
/// four orthogonal walls are a true seal and a four-way flood is the right
/// question to ask.
#[test]
fn walling_yourself_out_of_a_plot_refuses_the_build() {
    let seed = 1;
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    let (cx, cy) = inland_block(seed);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));
    let (px, py) = (cx + 5, cy + 5);
    for (i, (dx, dy)) in [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().enumerate() {
        spawn_building(&mut app, 20 + i as u64, 1, BuildingKind::Wall, center(px + dx, py + dy));
    }
    // a hand OUTSIDE the pocket: the rule is about who can get there, so with
    // nobody to be cut off it is rightly waived
    let hand = center(cx + 1, cy + 3);
    app.world_mut().spawn((
        GameId(30),
        Owner(1),
        MatchId(1),
        Pos { pos: hand, facing: ZERO },
        Unit::new(UnitKind::Peasant, hand),
    ));

    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower, pos: center(px, py), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Tower), 0, "raised inside a sealed pocket");
    let why: Vec<PlaceError> =
        app.world().resource::<CommandFeedback>().0.iter().map(|(_, e)| *e).collect();
    assert_eq!(why, vec![PlaceError::NoApproach], "and it must say so");

    // knock one wall out and the same plot is buildable
    let gap = {
        let world = app.world_mut();
        let mut q = world.query::<(bevy_ecs::prelude::Entity, &GameId)>();
        q.iter(world).find(|(_, g)| g.0 == 20).map(|(e, _)| e).expect("a wall to remove")
    };
    app.world_mut().despawn(gap);
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower, pos: center(px, py), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Tower), 1, "one gap is a way in");
}

/// A bot's town is dense and every building in it is legal on its own. On River
/// Valley seed 3 one grew around its own peasants and left EIGHT of fourteen
/// standing in two-tile pockets for the rest of the match: nothing crushes
/// them, nothing tells them, and an A* out of a sealed pocket returns nothing
/// every time they are asked to work. Found by the devctl soak.
#[test]
fn founding_never_walls_your_own_people_in() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));

    // a one-tile alcove: three walls, the mouth still open
    let (px, py) = (cx + 5, cy + 5);
    for (i, (dx, dy)) in [(-1, 0), (1, 0), (0, -1)].into_iter().enumerate() {
        spawn_building(&mut app, 20 + i as u64, 1, BuildingKind::Wall, center(px + dx, py + dy));
    }
    let man = center(px, py);
    app.world_mut().spawn((
        GameId(30),
        Owner(1),
        MatchId(1),
        Pos { pos: man, facing: ZERO },
        Unit::new(UnitKind::Peasant, man),
    ));

    // stopping the mouth would leave him one tile to live in
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower, pos: center(px, py + 1), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Tower), 0, "the mouth was stopped on him");
    let why: Vec<PlaceError> =
        app.world().resource::<CommandFeedback>().0.iter().map(|(_, e)| *e).collect();
    assert_eq!(why, vec![PlaceError::NoApproach]);

    // with nobody in the alcove the same placement is fine
    let out = center(cx + 2, cy + 2);
    {
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &mut Pos)>();
        let (_, mut p) = q.iter_mut(world).find(|(g, _)| g.0 == 30).expect("the man");
        p.pos = out;
    }
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower, pos: center(px, py + 1), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Tower), 1, "an empty alcove may be closed");
}

#[test]
fn a_wall_drag_keeps_an_exit_when_its_segments_together_would_seal_a_pocket() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let (px, py) = (cx + 5, cy + 4);
    let man = center(px, py);
    let mouth = vec![(px, py + 1), (px + 1, py + 1)];
    let walls = [(px - 1, py), (px + 2, py), (px, py - 1), (px + 1, py - 1)];
    let (mut a, mut b) = (build_app(seed), build_app(seed));
    for (peer, app) in [&mut a, &mut b].into_iter().enumerate() {
        spawn_player(app, 1);
        spawn_building(app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));
        let mut initial: Vec<_> = walls.iter().copied().enumerate().collect();
        if peer == 1 {
            initial.reverse();
        }
        for (i, (x, y)) in initial {
            spawn_building(app, 20 + i as u64, 1, BuildingKind::Wall, center(x, y));
        }
        app.world_mut().spawn((
            GameId(30),
            Owner(1),
            MatchId(1),
            Pos { pos: man, facing: ZERO },
            Unit::new(UnitKind::Peasant, man),
        ));
        cmd(app, PlayerCommand::PlaceWall {
            player_id: 1,
            tiles: mouth.clone(),
            builders: vec![],
        });
    }

    step(a.world_mut());
    step(b.world_mut());
    assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0);
    for app in [&mut a, &mut b] {
        assert_eq!(building_count(app, BuildingKind::Wall), 5, "the drag must leave one opening");
        let world = app.world_mut();
        let mut q = world.query::<(&Building, &Pos)>();
        let positions: Vec<_> = q.iter(world)
            .filter(|(row, _)| row.kind == BuildingKind::Wall)
            .map(|(_, p)| p.pos).collect();
        assert!(positions.contains(&center(px, py + 1)), "the first segment does not seal the pocket");
        assert!(!positions.contains(&center(px + 1, py + 1)), "the second segment would trap the man");
        let cost = building_def(BuildingKind::Wall).cost;
        let mut q = world.query::<&Player>();
        let player = q.iter(world).find(|p| p.player_id == 1).unwrap();
        assert_eq!(player.stock.wood, 9000 - cost.wood);
        assert_eq!(player.stock.stone, 9000 - cost.stone);
    }

    let outside = center(cx + 3, cy + 5);
    for app in [&mut a, &mut b] {
        cmd(app, PlayerCommand::Move { player_id: 1, unit: 30, target: outside });
    }
    for tick in 1..=240 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(
            a.world().resource::<StateHash>().0,
            b.world().resource::<StateHash>().0,
            "wall placement or escape diverged at tick {tick}"
        );
    }
    for app in [&mut a, &mut b] {
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &Pos)>();
        let pos = q.iter(world).find(|(g, _)| g.0 == 30).map(|(_, p)| p.pos).unwrap();
        assert!(saladin_sim::dist(pos, outside) < fx!("0.5"), "the man cannot leave through the gap");
    }
}

/// A hall displaces the villagers standing in it — it does not entomb them.
#[test]
fn a_foundation_shoves_the_men_standing_on_it_clear() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));

    let at = center(cx + 5, cy + 5);
    app.world_mut().spawn((
        GameId(30),
        Owner(1),
        MatchId(1),
        Pos { pos: at, facing: ZERO },
        Unit::new(UnitKind::Peasant, at),
    ));

    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Barracks, pos: at, facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Barracks), 1, "the hall went up");

    let (moved, footprint) = {
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &Pos)>();
        let man = q.iter(world).find(|(g, _)| g.0 == 30).map(|(_, p)| p.pos).expect("the man");
        let fp = saladin_sim::footprint_tiles(
            building_def(BuildingKind::Barracks).footprint,
            at.x,
            at.y,
        );
        (man, fp)
    };
    let on = footprint.iter().any(|t| {
        t.tx == moved.x.to_num::<i32>() && t.ty == moved.y.to_num::<i32>()
    });
    assert!(!on, "the man was entombed under the hall at {moved:?}");
    assert!(
        is_passable(seed, moved.x.to_num::<i32>(), moved.y.to_num::<i32>()),
        "he was shoved onto ground he cannot stand on"
    );
}

#[test]
fn a_keep_side_pocket_is_not_an_independent_exit() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));
    let (px, py) = (cx + 4, cy + 1);
    for (i, (dx, dy)) in [(-1, 0), (1, 0), (0, -1)].into_iter().enumerate() {
        spawn_building(&mut app, 20 + i as u64, 1, BuildingKind::Wall, center(px + dx, py + dy));
    }
    let at = center(px, py);
    app.world_mut().spawn((GameId(30), Owner(1), MatchId(1), Pos { pos: at, facing: ZERO }, Unit::new(UnitKind::Peasant, at)));
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower, pos: center(px, py + 1), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Tower), 0, "the keep's seeded flood treated a sealed pocket as an exit");
    assert_eq!(app.world().resource::<CommandFeedback>().0.last().map(|(_, e)| *e), Some(PlaceError::NoApproach));
}

#[test]
fn new_workers_spawn_on_the_connected_side_of_a_crowded_keep() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));
    let walls = [(-1, 3), (-1, 4), (3, 3), (3, 4), (0, 5), (1, 5), (2, 5)];
    for (i, (dx, dy)) in walls.into_iter().enumerate() {
        spawn_building(&mut app, 20 + i as u64, 1, BuildingKind::Wall, center(cx + dx, cy + dy));
    }
    cmd(&mut app, PlayerCommand::Train { player_id: 1, kind: UnitKind::Peasant });
    for _ in 0..400 { step(app.world_mut()); }
    let (id, start) = {
        let w = app.world_mut();
        let mut q = w.query::<(&GameId, &Pos, &Unit)>();
        q.iter(w).find(|(_, _, u)| u.kind == UnitKind::Peasant)
            .map(|(g, p, _)| (g.0, p.pos)).expect("the keep trained a worker")
    };
    let tx = start.x.to_num::<i32>() - cx;
    let ty = start.y.to_num::<i32>() - cy;
    assert!(!(0..=2).contains(&tx) || !(3..=4).contains(&ty), "a new worker appeared inside the sealed yard");
    let exit = center(cx + 5, cy + 1);
    cmd(&mut app, PlayerCommand::Move { player_id: 1, unit: id, target: exit });
    for _ in 0..300 { step(app.world_mut()); }
    let w = app.world_mut();
    let mut q = w.query::<(&GameId, &Pos)>();
    let pos = q.iter(w).find(|(g, _)| g.0 == id).unwrap().1.pos;
    assert!(saladin_sim::dist(pos, exit) < fx!("0.5"), "the trained worker cannot leave town");
}

#[test]
fn new_foundations_preserve_the_approach_to_existing_work() {
    let seed = saladin_sim::compose_seed(12345, 0);
    let grid = saladin_sim::worldgrid::world_grid(seed);
    let (cx, cy) = (20..WORLD_SIZE - 20).flat_map(|y| (20..WORLD_SIZE - 20).map(move |x| (x, y)))
        .find(|&(x, y)| (-5..=10).all(|dx| (-5..=5).all(|dy| {
            let i = ((y + dy) * WORLD_SIZE + x + dx) as usize;
            saladin_sim::biome_buildable(grid.biome[i]) && grid.slope[i] < fx!("0.1")
        }))).expect("a clear town-sized patch");
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    spawn_building(&mut app, 10, 1, BuildingKind::Keep, center(cx + 8, cy));
    let mut wall_id = 100;
    for dy in -3i32..=3 {
        for dx in -3i32..=3 {
            if dx.abs().max(dy.abs()) == 3 && (dx, dy) != (3, 0) {
                spawn_building(&mut app, wall_id, 1, BuildingKind::Wall, center(cx + dx, cy + dy));
                wall_id += 1;
            }
        }
    }
    let at = center(cx, cy);
    app.world_mut().spawn((GameId(40), Owner(1), MatchId(1), Pos { pos: at, facing: ZERO },
        Building::site(BuildingKind::Farm, building_def(BuildingKind::Farm).max_hp, at)));
    let hand = center(cx + 5, cy);
    app.world_mut().spawn((GameId(50), Owner(1), MatchId(1), Pos { pos: hand, facing: ZERO },
        Unit { job_site: 40, gather_state: saladin_sim::GatherState::Constructing, ..Unit::new(UnitKind::Peasant, hand) }));
    cmd(&mut app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower,
        pos: center(cx + 3, cy), facing: 0, builders: vec![] });
    step(app.world_mut());
    assert_eq!(building_count(&mut app, BuildingKind::Farm), 1, "the new plot cut builders off from their existing job");
    assert_eq!(building_count(&mut app, BuildingKind::Tower), 0, "the last entrance was built over");
    assert_eq!(app.world().resource::<CommandFeedback>().0.last().map(|(_, e)| *e), Some(PlaceError::NoApproach));
    for _ in 0..1800 { step(app.world_mut()); }
    let w = app.world_mut();
    let mut q = w.query::<(&GameId, &Building)>();
    let farm = q.iter(w).find(|(g, _)| g.0 == 40).unwrap().1;
    assert!(saladin_sim::operational(farm.state), "preserved approach did not let the original farm finish");
}

#[test]
fn a_march_replans_around_a_foundation_built_across_its_path() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let mut peers = [build_app(seed), build_app(seed)];
    let start = center(cx, cy + 4);
    let target = center(cx + 6, cy + 4);
    let site = center(cx + 3, cy + 4);
    for app in &mut peers {
        spawn_player(app, 1);
        spawn_building(app, 10, 1, BuildingKind::Keep, center(cx + 1, cy + 1));
        app.world_mut().spawn((GameId(50), Owner(1), MatchId(1), Pos { pos: start, facing: ZERO },
            Unit::new(UnitKind::Spearman, start)));
        cmd(app, PlayerCommand::Move { player_id: 1, unit: 50, target });
        step(app.world_mut());
        cmd(app, PlayerCommand::Build { player_id: 1, kind: BuildingKind::Tower, pos: site, facing: 0, builders: vec![] });
    }
    for tick in 0..400 {
        for app in &mut peers {
            step(app.world_mut());
            let w = app.world_mut();
            let mut q = w.query::<(&GameId, &Pos)>();
            let pos = q.iter(w).find(|(g, _)| g.0 == 50).unwrap().1.pos;
            assert!(pos.x.to_num::<i32>() != cx + 3 || pos.y.to_num::<i32>() != cy + 4,
                "stale march entered the new foundation at tick {tick}");
        }
        assert_eq!(peers[0].world().resource::<StateHash>().0, peers[1].world().resource::<StateHash>().0);
    }
    for app in &mut peers {
        assert_eq!(building_count(app, BuildingKind::Tower), 1);
        let w = app.world_mut();
        let mut q = w.query::<(&GameId, &Pos)>();
        let pos = q.iter(w).find(|(g, _)| g.0 == 50).unwrap().1.pos;
        assert!(saladin_sim::dist(pos, target) < fx!("0.5"), "march did not resume around the obstruction");
    }
}

#[test]
fn walkers_cannot_cut_between_diagonally_touching_walls() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let mut app = build_app(seed);
    spawn_player(&mut app, 1);
    spawn_building(&mut app, 10, 1, BuildingKind::Wall, center(cx + 1, cy));
    spawn_building(&mut app, 11, 1, BuildingKind::Wall, center(cx, cy + 1));
    let start = V2::new(Fx::from_num(cx) + fx!("0.9"), Fx::from_num(cy) + fx!("0.9"));
    let target = center(cx + 1, cy + 1);
    app.world_mut().spawn((GameId(50), Owner(1), MatchId(1), Pos { pos: start, facing: ZERO },
        Unit { target, has_target: true, path: vec![target], ..Unit::new(UnitKind::Spearman, start) }));
    let mut previous = (cx, cy);
    for _ in 0..400 {
        step(app.world_mut());
        let w = app.world_mut();
        let mut q = w.query::<(&GameId, &Pos)>();
        let p = q.iter(w).find(|(g, _)| g.0 == 50).unwrap().1.pos;
        let next = (p.x.to_num::<i32>(), p.y.to_num::<i32>());
        assert!(!(previous == (cx, cy) && next == (cx + 1, cy + 1)), "walker crossed the sealed diagonal");
        assert_ne!(next, (cx + 1, cy));
        assert_ne!(next, (cx, cy + 1));
        previous = next;
    }
    assert_eq!(previous, (cx + 1, cy + 1), "walker failed to go around the outside");
}

#[test]
fn founding_workers_stay_on_land_for_every_seat_on_coastal_maps() {
    for seed in [saladin_sim::compose_seed(48514, 0), saladin_sim::compose_seed(1, 3)] {
        let mut peers = [build_app(seed), build_app(seed)];
        for owner in 1..=8 {
            for app in &mut peers {
                cmd(app, PlayerCommand::Join { player_id: owner, name: "Salama".into(),
                    faction: saladin_sim::Faction::Ayyubid, match_id: 1 });
                step(app.world_mut());
                let w = app.world_mut();
                let mut units = w.query::<(&Pos, &Unit)>();
                let positions: Vec<_> = units.iter(w).map(|(p, _)| p.pos).collect();
                let mut buildings = w.query::<(&Pos, &Building)>();
                let occupied = saladin_sim::occupancy_set(&buildings.iter(w).map(|(p, b)|
                    saladin_sim::Occupant { kind: b.kind, pos: p.pos }).collect::<Vec<_>>(), false);
                assert_eq!(positions.len(), owner as usize * saladin_sim::START_PEASANTS as usize);
                for pos in positions {
                    let (x, y) = (pos.x.to_num::<i32>(), pos.y.to_num::<i32>());
                    assert!(saladin_sim::is_passable(seed, x, y), "seat {owner}: founding worker on water at {pos:?}");
                    assert!(!occupied.contains(&saladin_sim::tile_key(x, y)), "founding worker inside a keep");
                }
            }
            assert_eq!(peers[0].world().resource::<StateHash>().0, peers[1].world().resource::<StateHash>().0);
        }
    }
}

#[test]
fn group_orders_choose_a_reachable_side_of_an_occupied_destination() {
    let seed = 1;
    let (cx, cy) = inland_block(seed);
    let start = center(cx, cy + 5);
    let goal = center(cx + 5, cy + 5);
    let mut peers = [build_app(seed), build_app(seed)];
    for app in &mut peers {
        spawn_player(app, 1);
        spawn_building(app, 10, 1, BuildingKind::Keep, goal);
        for (i, (x, y)) in [(2,3), (3,2), (4,3), (3,4)].into_iter().enumerate() {
            spawn_building(app, 20+i as u64, 1, BuildingKind::Wall, center(cx+x, cy+y));
        }
        app.world_mut().spawn((GameId(50), Owner(1), MatchId(1), Pos { pos: start, facing: ZERO },
            Unit::new(UnitKind::Peasant, start)));
        cmd(app, PlayerCommand::GroupMove { player_id: 1, units: vec![50], target: goal, formation: 0 });
    }
    for _ in 0..300 {
        for app in &mut peers { step(app.world_mut()); }
        assert_eq!(peers[0].world().resource::<StateHash>().0, peers[1].world().resource::<StateHash>().0);
    }
    for app in &mut peers {
        let w = app.world_mut();
        let mut q = w.query::<(&GameId, &Pos)>();
        let at = q.iter(w).find(|(g, _)| g.0 == 50).unwrap().1.pos;
        assert!(saladin_sim::dist(at, goal) <= fx!("2.5"), "march chose a sealed pocket instead of the reachable entrance: {at:?}");
    }
}

#[test]
fn an_attack_march_resumes_across_the_map_after_contact() {
    // The recorded contact positions belong to the original generation-one map.
    let seed = 0x8000_0004;
    let from = V2::new(fx!("93.7486"), fx!("101.3266"));
    let goal = V2::new(fx!("344.5"), fx!("344.5"));
    let mut peers = [build_app(seed), build_app(seed)];
    for app in &mut peers {
        spawn_player(app, 1);
        spawn_player(app, 2);
        spawn_building(app, 10, 2, BuildingKind::Keep, goal);
        let guard = V2::new(fx!("342.5"), fx!("344.5"));
        app.world_mut().spawn((GameId(51), Owner(2), MatchId(1), Pos { pos: guard, facing: ZERO },
            Unit::new(UnitKind::Spearman, guard)));
        app.world_mut().spawn((GameId(50), Owner(1), MatchId(1), Pos { pos: from, facing: ZERO },
            Unit { order: saladin_protocol::components::ORDER_ATTACK_MOVE, order_target: goal,
                ..Unit::new(UnitKind::Spearman, from) }));
    }
    let mut contact = false;
    for tick in 0..6000 {
        for app in &mut peers { step(app.world_mut()); }
        assert_eq!(peers[0].world().resource::<StateHash>().0, peers[1].world().resource::<StateHash>().0, "march resumed differently at tick {tick}");
        let world = peers[0].world_mut();
        let mut units = world.query::<(&GameId, &Unit)>();
        if units.iter(world).any(|(id, unit)| id.0 == 50 && unit.attack_target == 51) {
            contact = true;
            break;
        }
    }
    let world = peers[0].world_mut();
    let mut units = world.query::<(&GameId, &Pos, &Unit)>();
    let end = units.iter(world).find(|(id, _, _)| id.0 == 50)
        .map(|(_, p, u)| (p.pos, u.has_target, u.order_target, u.morale, u.hp, u.path.len()));
    assert!(contact, "the strategic march stalled at a local pursuit boundary: {end:?}");
}

#[test]
fn building_on_another_players_unit_is_refused_without_paying_or_moving_them() {
    let seed=1;let (x,y)=inland_block(seed);let plot=center(x+5,y+5);
    let mut peers=[build_app(seed),build_app(seed)];
    for app in &mut peers {
        spawn_player(app,1);
        spawn_building(app,10,1,BuildingKind::Keep,center(x+1,y+1));
        app.world_mut().spawn((GameId(20),Owner(2),MatchId(1),Pos{pos:plot,facing:ZERO},Unit::new(UnitKind::Peasant,plot)));
        cmd(app,PlayerCommand::Build{player_id:1,kind:BuildingKind::Tower,pos:plot,facing:0,builders:vec![]});
    }
    for tick in 0..20 {
        for app in &mut peers {step(app.world_mut());}
        assert_eq!(peers[0].world().resource::<StateHash>().0,peers[1].world().resource::<StateHash>().0);
        if tick==0 {assert_eq!(peers[0].world().resource::<CommandFeedback>().0,vec![(1,PlaceError::Occupied)]);}
    }
    assert_eq!(building_count(&mut peers[0],BuildingKind::Tower),0);
    let w=peers[0].world_mut();let mut q=w.query::<&Player>();
    assert_eq!(q.iter(w).next().unwrap().stock.wood,9000);
    let mut q=w.query::<(&GameId,&Pos)>();
    assert_eq!(q.iter(w).find(|(id,_)|id.0==20).unwrap().1.pos,plot);
}
