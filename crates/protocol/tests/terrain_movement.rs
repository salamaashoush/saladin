use bevy_app::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;

const SEED: u64 = 4 | (1 << 29);

fn terrain_pair(fast: impl Fn(Biome) -> bool, slow: impl Fn(Biome) -> bool) -> [(i32, i32); 2] {
    let mut least = (Fx::MAX, (0, 0));
    let mut most = (Fx::ZERO, (0, 0));
    let grid = worldgrid::world_grid(SEED);
    for y in 3..WORLD_SIZE - 3 {
        for x in 3..WORLD_SIZE - 3 {
            let biome = grid.biome[(y * WORLD_SIZE + x) as usize];
            if !fast(biome) && !slow(biome) {
                continue;
            }
            let cost = move_cost_at(SEED, x, y);
            if fast(biome) && cost < least.0 {
                least = (cost, (x, y));
            }
            if slow(biome) && cost > most.0 {
                most = (cost, (x, y));
            }
        }
    }
    assert!(most.0 > least.0, "no terrain contrast: {least:?}, {most:?}");
    [least.1, most.1]
}

fn travel_ticks(kind: UnitKind, sites: [(i32, i32); 2], pace: Fx) -> [usize; 2] {
    let starts = sites.map(|(x, y)| V2::new(Fx::from_num(x) + fx!("0.1"), Fx::from_num(y) + fx!("0.5")));
    let targets = starts.map(|p| p.add(V2::new(fx!("0.8"), Fx::ZERO)));
    let mut peers = [App::new(), App::new()];
    for (peer, app) in peers.iter_mut().enumerate() {
        app.add_plugins(SimPlugin);
        app.finish();
        app.cleanup();
        app.world_mut().insert_resource(WorldConfig { seed: SEED });
        for i in if peer == 0 { [0, 1] } else { [1, 0] } {
            let mut unit = Unit::new(kind, starts[i]);
            unit.speed = pace;
            app.world_mut().spawn((
                GameId(i as u64 + 1),
                Owner(1),
                MatchId(1),
                Pos { pos: starts[i], facing: Fx::ZERO },
                unit,
            ));
        }
        for (i, target) in targets.iter().enumerate() {
            app.world_mut().resource_mut::<CommandQueue>().0.push(PlayerCommand::Move {
                player_id: 1,
                unit: i as u64 + 1,
                target: *target,
            });
        }
    }
    let mut arrived = [0; 2];
    for tick in 1..=256 {
        for app in &mut peers {
            step(app.world_mut());
        }
        assert_eq!(
            peers[0].world().resource::<StateHash>().0,
            peers[1].world().resource::<StateHash>().0,
            "peer divergence at tick {tick}"
        );
        let world = peers[0].world_mut();
        let mut query = world.query::<(&GameId, &Pos, &Unit)>();
        for (id, pos, unit) in query.iter(world) {
            let i = id.0 as usize - 1;
            assert_eq!(pos.pos.x.floor(), starts[i].x.floor());
            assert_eq!(pos.pos.y.floor(), starts[i].y.floor());
            if arrived[i] == 0 {
                assert_eq!(unit.speed, pace, "terrain changed the column pace");
                if !unit.has_target {
                    assert_eq!(pos.pos, targets[i], "move order failed before arrival");
                    arrived[i] = tick;
                }
            }
        }
        if arrived.iter().all(|&t| t != 0) {
            return arrived;
        }
    }
    panic!("move orders did not finish: {arrived:?}");
}

#[test]
fn difficult_ground_slows_real_move_orders_without_changing_column_pace() {
    let sites = terrain_pair(
        |b| matches!(b, Biome::Grassland | Biome::Steppe),
        |b| matches!(b, Biome::Marsh | Biome::Dunes),
    );
    let ticks = travel_ticks(UnitKind::Peasant, sites, unit_def(UnitKind::Peasant).speed * fx!("0.75"));
    assert!(ticks[1] > ticks[0], "higher-cost ground took the same travel time: {ticks:?}");
}

#[test]
fn boats_ignore_the_land_terrain_cost_grid() {
    let sites = terrain_pair(biome_sailable, biome_sailable);
    let ticks = travel_ticks(UnitKind::Barge, sites, unit_def(UnitKind::Barge).speed);
    assert_eq!(ticks[0], ticks[1], "land terrain costs slowed a boat");
}

#[test]
fn escaping_an_old_blocked_origin_cannot_step_into_water() {
    // Keep the terrain under the recorded blocked-origin trajectory unchanged.
    let seed = 0xe000_0006;
    let from = V2::new(fx!("61.5"),fx!("195.5"));
    let to = V2::new(fx!("60.9866015161"),fx!("194.4772034218"));
    assert!(is_passable(seed,from.x.to_num(),from.y.to_num()));
    assert!(is_passable(seed,to.x.to_num(),to.y.to_num()));
    let mut peers = [App::new(),App::new()];
    for app in &mut peers {
        app.add_plugins(SimPlugin); app.finish(); app.cleanup();
        app.world_mut().insert_resource(WorldConfig{seed});
        let store = V2::new(Fx::from_num(61),Fx::from_num(196));
        app.world_mut().spawn((GameId(2),Owner(2),MatchId(1),Pos{pos:store,facing:ZERO},
            Building::new(BuildingKind::Storehouse,building_def(BuildingKind::Storehouse).max_hp,store)));
        app.world_mut().spawn((GameId(1),Owner(1),MatchId(1),Pos{pos:from,facing:ZERO},
            Unit{target:to,has_target:true,path:vec![to],stance:Stance::HoldGround,
                ..Unit::new(UnitKind::Mamluk,from)}));
    }
    for tick in 0..40 {
        for app in &mut peers {step(app.world_mut());}
        assert_eq!(peers[0].world().resource::<StateHash>().0,peers[1].world().resource::<StateHash>().0);
        let world=peers[0].world_mut();let mut q=world.query::<(&Unit,&Pos)>();
        let (_,pos)=q.iter(world).next().unwrap();
        assert!(is_passable(seed,pos.pos.x.to_num(),pos.pos.y.to_num()),"escape entered water at{tick}: {:?}",pos.pos);
    }
}

#[test]
fn separated_engines_pass_a_shared_intermediate_waypoint() {
    let seed = 0xe000_0002;
    let corner = V2::new(fx!("155.5"), fx!("205.5"));
    let starts = [V2::new(fx!("155.7850886295"), fx!("205.1396264655")),
        V2::new(fx!("155.2158337554"), fx!("205.8588448768"))];
    let goals = [V2::new(fx!("158.5"), fx!("202.5")), V2::new(fx!("156.5"), fx!("200.5"))];
    for goal in goals {
        assert!(clear_straight_line(&|x,y|is_passable(seed,x,y), corner, goal));
    }
    let mut peers = [App::new(), App::new()];
    for (peer, app) in peers.iter_mut().enumerate() {
        app.add_plugins(SimPlugin); app.finish(); app.cleanup();
        app.world_mut().insert_resource(WorldConfig { seed });
        for i in if peer == 0 { [0, 1] } else { [1, 0] } {
            app.world_mut().spawn((GameId(3575 + i as u64 * 13), Owner(1), MatchId(1),
                Pos { pos: starts[i], facing: ZERO }, Unit {
                    target: corner, has_target: true, path: vec![corner, goals[i]],
                    order: ORDER_MOVE, order_target: goals[i], stance: Stance::HoldGround,
                    ..Unit::new(UnitKind::Ram, starts[i])
                }));
        }
    }
    let mut arrived = [false; 2];
    for tick in 0..600 {
        for app in &mut peers { step(app.world_mut()); }
        assert_eq!(peers[0].world().resource::<StateHash>().0, peers[1].world().resource::<StateHash>().0);
        let w = peers[0].world_mut(); let mut q = w.query::<(&GameId, &Pos, &Unit)>();
        for (id, pos, unit) in q.iter(w) {
            assert!(is_passable(seed, pos.pos.x.to_num(), pos.pos.y.to_num()), "water at{tick}");
            let i = usize::from(id.0 != 3575);
            if !unit.has_target { assert_eq!(pos.pos, goals[i]); arrived[i] = true; }
        }
        if arrived.iter().all(|a|*a) { break; }
    }
    assert!(arrived.iter().all(|a|*a), "separation held both engines at their shared corner: {arrived:?}");
}

#[test]
fn a_nearby_corner_cannot_be_skipped_through_a_building() {
    let seed = compose_seed(2, 3);
    let from = V2::new(fx!("155.65"), fx!("205.85"));
    let corner = V2::new(fx!("155.95"), fx!("206.05"));
    let goal = V2::new(fx!("158.5"), fx!("206.05"));
    let wall = V2::new(fx!("156.5"), fx!("205.5"));
    let clear = |x,y|is_passable(seed,x,y) && (x,y) != (156,205);
    assert!(clear_straight_line(&clear, from, corner));
    assert!(clear_straight_line(&clear, corner, goal));
    assert!(!clear_straight_line(&clear, from, goal));
    let mut peers = [App::new(), App::new()];
    for app in &mut peers {
        app.add_plugins(SimPlugin); app.finish(); app.cleanup();
        app.world_mut().insert_resource(WorldConfig { seed });
        app.world_mut().spawn((GameId(1), Owner(1), MatchId(1), Pos { pos: from, facing: ZERO },
            Unit { target: corner, has_target: true, path: vec![corner, goal],
                order: ORDER_MOVE, order_target: goal, stance: Stance::HoldGround,
                ..Unit::new(UnitKind::Ram, from) }));
        app.world_mut().spawn((GameId(2), Owner(1), MatchId(1), Pos { pos: wall, facing: ZERO },
            Building::new(BuildingKind::Wall, building_def(BuildingKind::Wall).max_hp, wall)));
    }
    for tick in 0..300 {
        for app in &mut peers { step(app.world_mut()); }
        assert_eq!(peers[0].world().resource::<StateHash>().0, peers[1].world().resource::<StateHash>().0);
        let w = peers[0].world_mut(); let mut q = w.query::<(&Pos, &Unit)>();
        let (pos, unit) = q.iter(w).next().unwrap();
        assert!(clear(pos.pos.x.to_num(), pos.pos.y.to_num()));
        if tick == 0 { assert_eq!(unit.path_idx, 0, "the next leg cuts through the wall"); }
        if !unit.has_target { assert_eq!(pos.pos, goal); return; }
    }
    panic!("the guarded corner did not finish");
}
