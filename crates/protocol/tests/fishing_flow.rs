use bevy_app::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;

struct FishingTown {
    a: App,
    b: App,
    hut: u64,
    school: u64,
    school_pos: V2,
}

fn app(seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.finish();
    app.cleanup();
    app.world_mut().insert_resource(WorldConfig { seed });
    commands::scatter_world_nodes(app.world_mut(), 1);
    app
}

fn advance(a: &mut App, b: &mut App) {
    step(a.world_mut());
    step(b.world_mut());
    assert_eq!(
        a.world().resource::<Tick>().0,
        b.world().resource::<Tick>().0
    );
    assert_eq!(
        a.world().resource::<StateHash>().0,
        b.world().resource::<StateHash>().0,
        "fishing peers diverged at tick {}",
        a.world().resource::<Tick>().0
    );
}

fn order(a: &mut App, b: &mut App, command: PlayerCommand) {
    a.world_mut()
        .resource_mut::<CommandQueue>()
        .0
        .push(command.clone());
    b.world_mut().resource_mut::<CommandQueue>().0.push(command);
    advance(a, b);
}

fn stock(app: &mut App) -> Stockpile {
    let world = app.world_mut();
    let mut query = world.query::<&Player>();
    query.iter(world).find(|p| p.player_id == 1).unwrap().stock
}

fn units(app: &mut App, kind: UnitKind) -> Vec<(u64, V2, Unit)> {
    let world = app.world_mut();
    let mut query = world.query::<(&GameId, &Owner, &Pos, &Unit)>();
    let mut rows: Vec<_> = query
        .iter(world)
        .filter(|(_, o, _, u)| o.0 == 1 && u.kind == kind)
        .map(|(id, _, p, u)| (id.0, p.pos, u.clone()))
        .collect();
    rows.sort_by_key(|r| r.0);
    rows
}

fn placement(app: &mut App) -> (PlacementSnapshot, Vec<(u64, V2)>) {
    let world = app.world_mut();
    let seed = world.resource::<WorldConfig>().seed;
    let mut players = world.query::<&Player>();
    let player = players.iter(world).find(|p| p.player_id == 1).unwrap();
    let (stock, keep_id) = (player.stock, player.keep);
    let mut buildings = world.query::<(&GameId, &Owner, &Pos, &Building)>();
    let buildings = buildings
        .iter(world)
        .map(|(id, o, p, b)| PlacementBuilding {
            id: id.0,
            owner: o.0,
            pos: p.pos,
            kind: b.kind,
            state: b.state,
        })
        .collect();
    let mut people = world.query::<(&GameId, &Owner, &Pos, &Unit)>();
    let people = people
        .iter(world)
        .map(|(id, o, p, u)| PlacementUnit {
            id: id.0,
            owner: o.0,
            pos: p.pos,
            kind: u.kind,
            garrisoned: u.garrisoned_in != 0,
        })
        .collect();
    let mut nodes = world.query::<(&GameId, &Pos, &ResourceNode)>();
    let schools = nodes
        .iter(world)
        .filter(|(_, p, n)| {
            n.res_type == ResourceType::Food
                && n.regen > 0
                && is_sailable(seed, p.pos.x.to_num(), p.pos.y.to_num())
        })
        .map(|(id, p, _)| (id.0, p.pos))
        .collect();
    let nodes = nodes.iter(world).map(|(_, p, _)| p.pos).collect();
    (
        PlacementSnapshot {
            seed,
            owner: 1,
            keep_id,
            stock,
            buildings,
            units: people,
            nodes,
        },
        schools,
    )
}

impl FishingTown {
    fn build() -> Self {
        Self::build_with_reserve(0)
    }

    fn build_with_reserve(reserve: i32) -> Self {
        // This coast has near-town schools and a separate fishing water body.
        let seed = compose_seed(5, 0);
        let (mut a, mut b) = (app(seed), app(seed));
        order(
            &mut a,
            &mut b,
            PlayerCommand::Join {
                player_id: 1,
                name: "Salama".into(),
                faction: Faction::Ayyubid,
                match_id: 1,
            },
        );
        let required = building_def(BuildingKind::FishingHut).cost.wood
            + unit_def(UnitKind::FishingSkiff).cost.wood
            + reserve;
        for _ in 0..2400 {
            if stock(&mut a).wood >= required {
                break;
            }
            advance(&mut a, &mut b);
        }
        assert!(
            stock(&mut a).wood >= required,
            "the starting economy never funded fishing"
        );
        let (source, schools) = placement(&mut a);
        let keep = source
            .buildings
            .iter()
            .find(|p| p.id == source.keep_id)
            .unwrap()
            .pos;
        let mut planner = PlacementContext::new(source);
        let mut sites = Vec::new();
        let radius = TOWN_RADIUS.ceil().to_num::<i32>();
        for y in keep.y.to_num::<i32>() - radius..=keep.y.to_num::<i32>() + radius {
            for x in keep.x.to_num::<i32>() - radius..=keep.x.to_num::<i32>() + radius {
                let pos = V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"));
                if planner.plan(BuildingKind::FishingHut, pos, 0).is_err() {
                    continue;
                }
                let Some(berth) =
                    berth_of(seed, building_def(BuildingKind::FishingHut).footprint, pos)
                else {
                    continue;
                };
                let body = water_region_at(seed, berth.x, berth.y);
                for &(id, fish) in &schools {
                    let distance = dist2(pos, fish);
                    if distance <= FISHING_HUT_RANGE * FISHING_HUT_RANGE
                        && water_region_at(seed, fish.x, fish.y) == body
                    {
                        sites.push((distance, dist2(pos, keep), tile_key(x, y), pos, id, fish));
                    }
                }
            }
        }
        sites.sort_by_key(|s| (s.0, s.1, s.2));
        let (_, _, _, pos, school, school_pos) = sites
            .first()
            .copied()
            .expect("a legal fishing camp near the real start");
        let builders = units(&mut a, UnitKind::Peasant)
            .into_iter()
            .map(|r| r.0)
            .collect();
        order(
            &mut a,
            &mut b,
            PlayerCommand::Build {
                player_id: 1,
                kind: BuildingKind::FishingHut,
                pos,
                facing: 0,
                builders,
            },
        );
        assert!(a.world().resource::<CommandFeedback>().0.is_empty());
        let mut hut = 0;
        for _ in 0..2400 {
            let world = a.world_mut();
            let mut query = world.query::<(&GameId, &Building)>();
            if let Some((id, _)) = query.iter(world).find(|(_, building)| {
                building.kind == BuildingKind::FishingHut && operational(building.state)
            }) {
                hut = id.0;
                break;
            }
            advance(&mut a, &mut b);
        }
        assert_ne!(hut, 0, "the ordered fishing hut never completed");
        let workers = units(&mut a, UnitKind::Peasant)
            .into_iter()
            .map(|r| r.0)
            .collect();
        order(
            &mut a,
            &mut b,
            PlayerCommand::Stop {
                player_id: 1,
                units: workers,
            },
        );
        Self {
            a,
            b,
            hut,
            school,
            school_pos,
        }
    }

    fn train(&mut self) -> u64 {
        order(
            &mut self.a,
            &mut self.b,
            PlayerCommand::TrainAt {
                player_id: 1,
                building: self.hut,
                kind: UnitKind::FishingSkiff,
            },
        );
        for _ in 0..600 {
            if let Some((id, _, _)) = units(&mut self.a, UnitKind::FishingSkiff).first() {
                return *id;
            }
            advance(&mut self.a, &mut self.b);
        }
        panic!("the paid fishing skiff never launched");
    }
}

#[test]
fn a_human_built_fishing_hut_launches_a_working_skiff() {
    let mut town = FishingTown::build();
    let boat = town.train();
    let before = stock(&mut town.a).food;
    for _ in 0..1200 {
        advance(&mut town.a, &mut town.b);
    }
    let skiff = units(&mut town.a, UnitKind::FishingSkiff)
        .into_iter()
        .find(|r| r.0 == boat)
        .unwrap();
    assert_ne!(
        skiff.2.target_node, 0,
        "a newly trained skiff never discovers fishing work"
    );
    assert!(
        stock(&mut town.a).food >= before + unit_def(UnitKind::FishingSkiff).carry,
        "the fishing investment never banked one full catch: {:?}",
        skiff.2.gather_state
    );
    assert!(
        units(&mut town.a, UnitKind::Peasant)
            .iter()
            .all(|r| r.2.gather_state == GatherState::Idle),
        "launching a skiff overrode stopped land workers"
    );
}

#[test]
fn a_fishery_rally_assigns_work_instead_of_only_sailing_there() {
    let mut town = FishingTown::build();
    order(
        &mut town.a,
        &mut town.b,
        PlayerCommand::SetRally {
            player_id: 1,
            building: town.hut,
            target: town.school_pos,
        },
    );
    let boat = town.train();
    let before = stock(&mut town.a).food;
    for _ in 0..1200 {
        advance(&mut town.a, &mut town.b);
    }
    let skiff = units(&mut town.a, UnitKind::FishingSkiff)
        .into_iter()
        .find(|r| r.0 == boat)
        .unwrap();
    assert_eq!(
        skiff.2.target_node, town.school,
        "the fishery rally produced a destination, not a fishing job"
    );
    assert!(
        stock(&mut town.a).food > before,
        "the rallied skiff delivered no catch"
    );
}

impl FishingTown {
    fn skiff(&mut self, id: u64) -> (V2, Unit) {
        let (_, pos, unit) = units(&mut self.a, UnitKind::FishingSkiff)
            .into_iter()
            .find(|r| r.0 == id)
            .unwrap();
        (pos, unit)
    }

    fn loaded(&mut self, id: u64) -> i32 {
        for _ in 0..1200 {
            let (_, u) = self.skiff(id);
            if u.carrying > 0 {
                return u.carrying;
            }
            advance(&mut self.a, &mut self.b);
        }
        panic!("the skiff never caught fish");
    }

    fn raze(&mut self) -> V2 {
        let (source, _) = placement(&mut self.a);
        let pos = source
            .buildings
            .iter()
            .find(|b| b.id == self.hut)
            .unwrap()
            .pos;
        order(
            &mut self.a,
            &mut self.b,
            PlayerCommand::Demolish {
                player_id: 1,
                building: self.hut,
            },
        );
        pos
    }

    fn rebuild(&mut self, pos: V2) {
        let builders = units(&mut self.a, UnitKind::Peasant)
            .into_iter()
            .map(|r| r.0)
            .collect();
        order(
            &mut self.a,
            &mut self.b,
            PlayerCommand::Build {
                player_id: 1,
                kind: BuildingKind::FishingHut,
                pos,
                facing: 0,
                builders,
            },
        );
        assert!(self.a.world().resource::<CommandFeedback>().0.is_empty());
        for _ in 0..2400 {
            let (source, _) = placement(&mut self.a);
            if let Some(hut) = source
                .buildings
                .iter()
                .find(|b| b.kind == BuildingKind::FishingHut && operational(b.state))
            {
                self.hut = hut.id;
                let workers = units(&mut self.a, UnitKind::Peasant)
                    .into_iter()
                    .map(|r| r.0)
                    .collect();
                order(
                    &mut self.a,
                    &mut self.b,
                    PlayerCommand::Stop {
                        player_id: 1,
                        units: workers,
                    },
                );
                return;
            }
            advance(&mut self.a, &mut self.b);
        }
        panic!("the replacement hut never completed");
    }
}

#[test]
fn a_loaded_skiff_resumes_after_its_depot_is_rebuilt() {
    let mut town =
        FishingTown::build_with_reserve(building_def(BuildingKind::FishingHut).cost.wood);
    let boat = town.train();
    let cargo = town.loaded(boat);
    let school = town.skiff(boat).1.target_node;
    let pos = town.raze();
    let before = stock(&mut town.a).food;
    for _ in 0..100 {
        advance(&mut town.a, &mut town.b);
    }
    let (_, unit) = town.skiff(boat);
    assert_eq!(unit.carrying, cargo);
    assert_eq!(unit.target_node, school);
    assert_eq!(
        unit.gather_state,
        GatherState::ToStockpile,
        "losing a depot erased the haul order"
    );
    town.rebuild(pos);
    for _ in 0..600 {
        advance(&mut town.a, &mut town.b);
    }
    assert!(
        stock(&mut town.a).food >= before + cargo,
        "the saved catch was never banked"
    );
    assert_eq!(town.skiff(boat).1.target_node, school);
}

#[test]
fn stopping_a_stranded_hauler_overrides_recovery_until_gather_is_ordered() {
    let mut town =
        FishingTown::build_with_reserve(building_def(BuildingKind::FishingHut).cost.wood);
    let boat = town.train();
    let cargo = town.loaded(boat);
    let pos = town.raze();
    order(
        &mut town.a,
        &mut town.b,
        PlayerCommand::Stop {
            player_id: 1,
            units: vec![boat],
        },
    );
    town.rebuild(pos);
    let before = stock(&mut town.a).food;
    for _ in 0..100 {
        advance(&mut town.a, &mut town.b);
    }
    let (_, unit) = town.skiff(boat);
    assert_eq!(unit.gather_state, GatherState::Idle);
    assert_eq!(unit.target_node, 0);
    assert_eq!(unit.carrying, cargo);
    assert_eq!(stock(&mut town.a).food, before);
    order(
        &mut town.a,
        &mut town.b,
        PlayerCommand::Gather {
            player_id: 1,
            unit: boat,
            node: town.school,
        },
    );
    for _ in 0..600 {
        if town.skiff(boat).1.carrying == 0 {
            break;
        }
        advance(&mut town.a, &mut town.b);
    }
    assert_eq!(
        stock(&mut town.a).food,
        before + cargo,
        "retasking lost or replaced the original cargo"
    );
}

#[test]
fn a_skiff_holds_a_depleted_school_and_banks_its_regrowth() {
    let mut town = FishingTown::build();
    let boat = town.train();
    order(
        &mut town.a,
        &mut town.b,
        PlayerCommand::Gather {
            player_id: 1,
            unit: boat,
            node: town.school,
        },
    );
    let mut depleted = false;
    for _ in 0..6000 {
        let world = town.a.world_mut();
        let mut nodes = world.query::<(&GameId, &ResourceNode)>();
        if nodes
            .iter(world)
            .any(|(id, n)| id.0 == town.school && n.remaining == 0)
        {
            depleted = true;
            break;
        }
        advance(&mut town.a, &mut town.b);
    }
    assert!(depleted, "the real fishery never reached its renewal cycle");
    let before = stock(&mut town.a).food;
    for _ in 0..2400 {
        advance(&mut town.a, &mut town.b);
    }
    let (_, unit) = town.skiff(boat);
    assert_eq!(unit.target_node, town.school);
    assert_ne!(unit.gather_state, GatherState::Idle);
    assert!(
        stock(&mut town.a).food >= before + 2 * unit_def(UnitKind::FishingSkiff).carry,
        "the skiff did not turn renewed fish into banked food"
    );
}

#[test]
fn a_plain_water_rally_remains_a_move_order() {
    let mut town = FishingTown::build();
    let seed = town.a.world().resource::<WorldConfig>().seed;
    let (source, schools) = placement(&mut town.a);
    let hut = source.buildings.iter().find(|b| b.id == town.hut).unwrap();
    let berth = berth_of(seed, building_def(hut.kind).footprint, hut.pos).unwrap();
    let body = water_region_at(seed, berth.x, berth.y);
    let target = (0..WORLD_SIZE)
        .flat_map(|y| (0..WORLD_SIZE).map(move |x| (x, y)))
        .map(|(x, y)| V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5")))
        .filter(|p| {
            water_region_at(seed, p.x, p.y) == body
                && dist(*p, hut.pos) > Fx::from_num(3)
                && !schools.iter().any(|(_, school)| school == p)
        })
        .min_by_key(|p| dist2(*p, berth))
        .unwrap();
    order(
        &mut town.a,
        &mut town.b,
        PlayerCommand::SetRally {
            player_id: 1,
            building: town.hut,
            target,
        },
    );
    let boat = town.train();
    for _ in 0..400 {
        advance(&mut town.a, &mut town.b);
    }
    let (pos, unit) = town.skiff(boat);
    assert_eq!(unit.target_node, 0);
    assert_eq!(unit.gather_state, GatherState::Idle);
    assert!(dist(pos, target) < fx!("0.5"));
}

#[test]
fn an_unreachable_school_does_not_replace_a_working_skiffs_order() {
    let mut town = FishingTown::build();
    let boat = town.train();
    let (pos, unit) = town.skiff(boat);
    let seed = town.a.world().resource::<WorldConfig>().seed;
    let body = water_region_at(seed, pos.x, pos.y);
    let (_, schools) = placement(&mut town.a);
    let other = schools
        .iter()
        .find(|(_, p)| water_region_at(seed, p.x, p.y) != body)
        .expect("the generated world must exercise independent fishing waters")
        .0;
    while town.a.world().resource::<Tick>().0 % 4 != 0 {
        advance(&mut town.a, &mut town.b);
    }
    order(
        &mut town.a,
        &mut town.b,
        PlayerCommand::Gather {
            player_id: 1,
            unit: boat,
            node: other,
        },
    );
    assert_eq!(
        town.skiff(boat).1.target_node,
        unit.target_node,
        "a school on another water body erased reachable work"
    );
}

#[test]
fn a_move_order_cancels_depot_recovery_without_discarding_cargo() {
    let mut town =
        FishingTown::build_with_reserve(building_def(BuildingKind::FishingHut).cost.wood);
    let boat = town.train();
    let cargo = town.loaded(boat);
    let pos = town.raze();
    let target = town.skiff(boat).0;
    order(
        &mut town.a,
        &mut town.b,
        PlayerCommand::Move {
            player_id: 1,
            unit: boat,
            target,
        },
    );
    town.rebuild(pos);
    let before = stock(&mut town.a).food;
    for _ in 0..100 {
        advance(&mut town.a, &mut town.b);
    }
    let (_, unit) = town.skiff(boat);
    assert_eq!(unit.gather_state, GatherState::Idle);
    assert_eq!(unit.target_node, 0);
    assert_eq!(unit.carrying, cargo);
    assert_eq!(stock(&mut town.a).food, before);
}

#[test]
fn an_explicit_berth_rally_does_not_start_automatic_fishing() {
    let mut town = FishingTown::build();
    let (source, _) = placement(&mut town.a);
    let hut = source.buildings.iter().find(|b| b.id == town.hut).unwrap();
    let target = berth_of(source.seed, building_def(hut.kind).footprint, hut.pos).unwrap();
    order(
        &mut town.a,
        &mut town.b,
        PlayerCommand::SetRally {
            player_id: 1,
            building: town.hut,
            target,
        },
    );
    let boat = town.train();
    for _ in 0..100 {
        advance(&mut town.a, &mut town.b);
    }
    let (pos, unit) = town.skiff(boat);
    assert_eq!(
        unit.gather_state,
        GatherState::Idle,
        "an explicit nearby water rally became an automatic job"
    );
    assert_eq!(unit.target_node, 0);
    assert!(dist(pos, target) < fx!("0.5"));
}
