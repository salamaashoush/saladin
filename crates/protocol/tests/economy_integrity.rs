use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::*;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.finish();
    app.cleanup();
    app.world_mut().insert_resource(WorldConfig { seed: 1 });
    app
}

fn player(app: &mut App, id: u64, food: i32) {
    app.world_mut().spawn((
        GameId(900 + id),
        MatchId(1),
        Player {
            player_id: id,
            name: "Salama".into(),
            faction: Faction::Ayyubid,
            stock: Stockpile { wood: 500, stone: 500, food, gold: 0 },
            color: id as u8,
            online: true,
            keep: 0,
            defeated: false,
            slot: id as u8,
            tech_mask: 0,
            hunger: 0,
            food_credit: saladin_sim::ZERO,
        },
    ));
}

fn building(app: &mut App, id: u64, owner: u64, mtch: u64, kind: BuildingKind, pos: V2) {
    app.world_mut().spawn((
        GameId(id),
        Owner(owner),
        MatchId(mtch),
        Pos { pos, facing: ZERO },
        Building::new(kind, building_def(kind).max_hp, pos),
    ));
}

fn soldier(app: &mut App, id: u64, owner: u64, pos: V2) {
    app.world_mut().spawn((
        GameId(id),
        Owner(owner),
        MatchId(1),
        Pos { pos, facing: ZERO },
        Unit { stance: Stance::HoldGround, ..Unit::new(UnitKind::Spearman, pos) },
    ));
}

fn tick_pair(a: &mut App, b: &mut App) {
    step(a.world_mut());
    step(b.world_mut());
    assert_eq!(a.world().resource::<Tick>().0, b.world().resource::<Tick>().0);
    assert_eq!(
        a.world().resource::<StateHash>().0,
        b.world().resource::<StateHash>().0,
        "peers diverged at tick {}",
        a.world().resource::<Tick>().0,
    );
}

#[test]
fn contested_foraging_is_independent_of_player_insertion_order() {
    let (mut a, mut b) = (app(), app());
    let at = find_land_near(1, fx!("260"), fx!("60"));
    for (app, ids) in [(&mut a, [1, 2]), (&mut b, [2, 1])] {
        for id in ids {
            player(app, id, 0);
        }
        for id in [1, 2] {
            building(app, 10 + id, id, 1, BuildingKind::Keep, V2::new(fx!("60"), fx!("60")));
            soldier(app, 20 + id, id, V2::new(at.x + Fx::from_num(id as i32 * 4 - 6), at.y));
        }
        app.world_mut().spawn((
            GameId(30), MatchId(1), Pos { pos: at, facing: ZERO },
            ResourceNode::deposit(ResourceType::Food, 1),
        ));
        app.world_mut().resource_mut::<Tick>().0 = 39;
    }
    for _ in 0..81 {
        tick_pair(&mut a, &mut b);
    }
}

fn node_state(app: &mut App, id: u64) -> (i32, Option<Crop>) {
    let world = app.world_mut();
    let mut q = world.query::<(&GameId, &ResourceNode, Option<&Crop>)>();
    q.iter(world).find(|(g, _, _)| g.0 == id)
        .map(|(_, n, c)| (n.remaining, c.copied())).expect("node exists")
}

#[test]
fn paused_crops_and_fisheries_freeze_while_another_match_advances() {
    let (mut a, mut b) = (app(), app());
    let water = (0..WORLD_SIZE).flat_map(|y| (0..WORLD_SIZE).map(move |x| (x, y)))
        .find(|&(x, y)| is_sailable(1, x, y)).expect("water exists");
    let water = V2::new(Fx::from_num(water.0) + fx!("0.5"), Fx::from_num(water.1) + fx!("0.5"));
    for (app, matches) in [(&mut a, [1, 2]), (&mut b, [2, 1])] {
        for mtch in matches {
            app.world_mut().spawn(MatchInfo {
                match_id: mtch, name: "Salama".into(), host: mtch,
                status: if mtch == 1 { MatchStatus::Paused } else { MatchStatus::Active }, seed: 1,
            });
            for (offset, remaining, crop) in [
                (0, 20, Crop::default()),
                (1, 100, Crop { ripe: true, standing: FARM_RIPE_GRACE + 1 }),
            ] {
                let id = mtch * 100 + offset;
                let pos = V2::new(fx!("60") + Fx::from_num(offset as i32 * 5), fx!("60"));
                building(app, id, mtch, mtch, BuildingKind::Farm, pos);
                app.world_mut().spawn((
                    GameId(id + 10), MatchId(mtch), Owner(mtch), Pos { pos, facing: ZERO },
                    FieldOf(id), crop, ResourceNode::renewable(ResourceType::Food, remaining, 100, 1),
                ));
            }
            app.world_mut().spawn((
                GameId(mtch * 100 + 12), MatchId(mtch), Pos { pos: water, facing: ZERO },
                ResourceNode::renewable(ResourceType::Food, 20, 100, 3),
            ));
        }
    }
    let before: Vec<_> = [110, 111, 112].map(|id| (id, node_state(&mut a, id))).into();
    for _ in 0..80 {
        tick_pair(&mut a, &mut b);
    }
    for (id, state) in before {
        assert_eq!(node_state(&mut a, id), state, "paused node {id} changed");
    }
    assert!(node_state(&mut a, 210).0 > 20, "active crop did not grow");
    assert!(node_state(&mut a, 211).0 < 100, "active ripe crop did not lodge");
    assert_eq!(node_state(&mut a, 212).0, 26, "active fishery did not regrow");
}

#[test]
fn foraging_an_exhausted_finite_herd_frees_its_building_site() {
    let (mut a, mut b) = (app(), app());
    let at = (150..300).flat_map(|y| (150..300).map(move |x| (x, y)))
        .map(|(x, y)| V2::new(Fx::from_num(x), Fx::from_num(y)))
        .find(|p| check_place(1, BuildingKind::House, p.x, p.y, |_, _| false, |_, _| true, &[]).is_ok())
        .expect("an open house site");
    let build = PlayerCommand::Build {
        player_id: 2, kind: BuildingKind::House, pos: at, facing: 0, builders: vec![],
    };
    for app in [&mut a, &mut b] {
        player(app, 1, 0);
        player(app, 2, building_def(BuildingKind::House).cost.food);
        building(app, 10, 1, 1, BuildingKind::Keep, V2::new(fx!("60"), fx!("60")));
        soldier(app, 20, 1, at);
        app.world_mut().spawn((
            GameId(30), MatchId(1), Pos { pos: at, facing: ZERO },
            ResourceNode::deposit(ResourceType::Food, 1),
        ));
        app.world_mut().resource_mut::<CommandQueue>().0.push(build.clone());
    }
    tick_pair(&mut a, &mut b);
    assert_eq!(a.world().resource::<CommandFeedback>().0, [(2, PlaceError::Occupied)]);
    for _ in 1..40 {
        tick_pair(&mut a, &mut b);
    }
    for app in [&mut a, &mut b] {
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &ResourceNode)>();
        assert!(q.iter(world).all(|(g, _)| g.0 != 30), "foraged herd still occupies its tile");
        world.resource_mut::<CommandQueue>().0.push(build.clone());
    }
    tick_pair(&mut a, &mut b);
    assert_eq!(a.world().resource::<CommandFeedback>().0, [(2, PlaceError::Occupied)]);
    let away = (-6..=6).flat_map(|y| (-6..=6).map(move |x| (x,y)))
        .map(|(x,y)| V2::new(at.x + Fx::from_num(x), at.y + Fx::from_num(y)))
        .find(|p| dist(*p, at) >= Fx::from_num(3) && dist(*p, at) <= Fx::from_num(4)
            && is_passable(1, p.x.to_num(), p.y.to_num()) && node_reachable(1, at, *p)).unwrap();
    for app in [&mut a, &mut b] {
        app.world_mut().resource_mut::<CommandQueue>().0.push(PlayerCommand::Move {
            player_id: 1, unit: 20, target: away,
        });
    }
    for _ in 0..200 {
        tick_pair(&mut a, &mut b);
        let world = a.world_mut();
        let mut q = world.query::<(&GameId, &Pos)>();
        let pos = q.iter(world).find(|(id,_)| id.0 == 20).unwrap().1.pos;
        if !footprint_tiles(building_def(BuildingKind::House).footprint, at.x, at.y)
            .iter().any(|t| t.tx == pos.x.to_num::<i32>() && t.ty == pos.y.to_num::<i32>()) { break; }
    }
    for app in [&mut a, &mut b] {
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &Pos)>();
        let pos = q.iter(world).find(|(id,_)| id.0 == 20).unwrap().1.pos;
        assert!(!footprint_tiles(building_def(BuildingKind::House).footprint, at.x, at.y)
            .iter().any(|t| t.tx == pos.x.to_num::<i32>() && t.ty == pos.y.to_num::<i32>()));
        world.resource_mut::<CommandQueue>().0.push(build.clone());
    }
    tick_pair(&mut a, &mut b);
    assert!(a.world().resource::<CommandFeedback>().0.is_empty(), "{:?}", a.world().resource::<CommandFeedback>().0);
    let world = a.world_mut();
    let mut q = world.query::<(&Owner, &Building)>();
    assert!(q.iter(world).any(|(o, b)| o.0 == 2 && b.kind == BuildingKind::House));
}
