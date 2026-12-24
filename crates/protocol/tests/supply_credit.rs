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

fn player(app: &mut App, food: i32, credit: Fx) {
    app.world_mut().spawn((
        GameId(1), MatchId(1),
        Player {
            player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid,
            stock: Stockpile { wood: 0, stone: 0, food, gold: 0 },
            color: 0, online: true, keep: 10, defeated: false, slot: 0,
            tech_mask: 0, hunger: 0, food_credit: credit,
        },
    ));
}

fn player_state(app: &mut App) -> Player {
    let world = app.world_mut();
    let mut q = world.query::<&Player>();
    q.iter(world).next().unwrap().clone()
}

fn column(app: &mut App) -> V2 {
    let at = find_land_near(1, fx!("260"), fx!("60"));
    app.world_mut().spawn((
        GameId(10), MatchId(1), Owner(1),
        Pos { pos: V2::new(fx!("60"), fx!("60")), facing: ZERO },
        Building::new(BuildingKind::Keep, building_def(BuildingKind::Keep).max_hp, V2::ZERO),
    ));
    app.world_mut().spawn((
        GameId(20), MatchId(1), Owner(1), Pos { pos: at, facing: ZERO },
        Unit { stance: Stance::HoldGround, ..Unit::new(UnitKind::Spearman, at) },
    ));
    at
}

#[test]
fn changing_only_prepaid_credit_changes_the_state_hash() {
    let (mut a, mut b) = (app(), app());
    player(&mut a, 0, ZERO);
    player(&mut b, 0, fx!("0.5"));
    step(a.world_mut());
    step(b.world_mut());
    assert_ne!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0);
}

#[test]
fn changing_only_carried_forage_changes_the_state_hash() {
    let (mut a, mut b) = (app(), app());
    for app in [&mut a, &mut b] {
        player(app, 0, ZERO);
        column(app);
    }
    let world = b.world_mut();
    let mut q = world.query::<&mut Unit>();
    q.iter_mut(world).next().unwrap().foraged_food = fx!("0.5");
    step(a.world_mut());
    step(b.world_mut());
    assert_ne!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0);
}

#[test]
fn a_saved_fractional_meal_resumes_bit_identically() {
    let mut a = app();
    player(&mut a, 3, ZERO);
    column(&mut a);
    for _ in 0..40 {
        step(a.world_mut());
    }
    let saved = player_state(&mut a);
    assert_eq!(saved.stock.food, 2);
    assert!(saved.food_credit > ZERO && saved.food_credit < Fx::ONE);
    {
        let world = a.world_mut();
        let mut q = world.query::<&mut Unit>();
        q.iter_mut(world).next().unwrap().foraged_food = fx!("0.375");
    }
    let bytes = save::to_bytes(&save::snapshot(a.world_mut()));
    let mut b = app();
    save::restore(b.world_mut(), save::from_bytes(&bytes).unwrap());
    assert_eq!(player_state(&mut b).food_credit, saved.food_credit);
    {
        let world = b.world_mut();
        let mut q = world.query::<&Unit>();
        assert_eq!(q.iter(world).next().unwrap().foraged_food, fx!("0.375"));
    }
    for tick in 0..500 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0, "tick {tick}");
    }
}

#[test]
fn foraged_whole_food_pays_multiple_fractional_meals() {
    let (mut a, mut b) = (app(), app());
    for app in [&mut a, &mut b] {
        player(app, 0, ZERO);
        let at = column(app);
        app.world_mut().spawn((
            GameId(30), MatchId(1), Pos { pos: at, facing: ZERO },
            ResourceNode::deposit(ResourceType::Food, 1),
        ));
    }
    for tick in 1..=160 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0, "tick {tick}");
        if tick % 40 == 0 {
            let meals = tick / 40;
            let p = player_state(&mut a);
            assert_eq!(p.stock.food, 0);
            assert_eq!(p.food_credit, ZERO);
            let world = a.world_mut();
            let mut q = world.query::<&Unit>();
            let unit = q.iter(world).next().unwrap();
            assert_eq!(unit.foraged_food, (Fx::ONE - man_draw(MAX_STRAIN) * Fx::from_num(meals)).max(ZERO));
            let ration = unit.ration;
            if meals <= 3 {
                assert_eq!(ration, FULL_RATION, "unused forage was lost after meal {meals}");
            } else {
                assert!(ration > ZERO && ration < FULL_RATION, "the final fraction was not rationed");
            }
        }
    }
}

#[test]
fn a_foraged_fraction_stays_with_the_man_beside_the_herd() {
    let (mut a, mut b) = (app(), app());
    for app in [&mut a, &mut b] {
        player(app, 0, ZERO);
        let at = column(app);
        let far = find_land_near(1, fx!("260"), fx!("120"));
        assert!(dist(at, far) > fx!("10"));
        app.world_mut().spawn((
            GameId(21), MatchId(1), Owner(1), Pos { pos: far, facing: ZERO },
            Unit { stance: Stance::HoldGround, ..Unit::new(UnitKind::Spearman, far) },
        ));
        app.world_mut().spawn((
            GameId(30), MatchId(1), Pos { pos: at, facing: ZERO },
            ResourceNode::deposit(ResourceType::Food, 1),
        ));
    }
    for tick in 0..40 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0, "tick {tick}");
    }
    let world = a.world_mut();
    let mut q = world.query::<(&GameId, &Unit)>();
    assert_eq!(q.iter(world).find(|(g, _)| g.0 == 20).unwrap().1.ration, FULL_RATION);
    assert_eq!(q.iter(world).find(|(g, _)| g.0 == 21).unwrap().1.ration, ZERO,
        "forage crossed the map to a soldier with no nearby herd");
}

#[test]
fn genuine_old_player_layouts_gain_zero_credit_without_moving_other_rows() {
    let fixture = include_bytes!("fixtures/supply-v4.bin");
    for version in [4u32, 5] {
        let mut bytes = fixture.to_vec();
        bytes[8..12].copy_from_slice(&version.to_le_bytes());
        let legacy = save::from_bytes(&bytes).expect("old player layout loads");
        assert_eq!(legacy.seed, 1);
        let current = save::to_bytes(&legacy);
        assert_eq!(u32::from_le_bytes(current[8..12].try_into().unwrap()), save::SAVE_VERSION);
        let mut restored = app();
        save::restore(restored.world_mut(), legacy);
        let p = player_state(&mut restored);
        assert_eq!(p.name, "Salama");
        assert_eq!((p.stock.wood, p.stock.stone, p.stock.food, p.stock.gold), (11, 13, 7, 17));
        assert_eq!((p.color, p.slot, p.tech_mask, p.hunger), (2, 3, 5, 2));
        assert_eq!(p.food_credit, ZERO);
        let world = restored.world_mut();
        let mut q = world.query::<(&GameId, &Pos, &Unit)>();
        let (id, pos, unit) = q.iter(world).next().unwrap();
        assert_eq!(id.0, 20);
        assert_eq!(pos.pos, V2::new(fx!("70.25"), fx!("71.5")));
        assert_eq!(unit.kind, UnitKind::Spearman);
        assert_eq!(unit.foraged_food, ZERO);
        assert!(save::from_bytes(&current).is_some());
    }
}
