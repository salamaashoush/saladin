use bevy_app::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;

fn three_allies(reverse: bool) -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.finish();
    app.cleanup();
    app.world_mut().insert_resource(WorldConfig { seed: 1 });
    app.world_mut().resource_mut::<Tick>().0 = 3;
    let anchor = V2::new(fx!("325.5"), fx!("32.5"));
    for i in if reverse { [2, 1, 0] } else { [0, 1, 2] } {
        let pos = anchor.add(V2::new([Fx::ZERO, fx!("0.2"), fx!("0.6")][i], Fx::ZERO));
        assert!(is_passable(1, pos.x.to_num(), pos.y.to_num()));
        app.world_mut().spawn((
            GameId(i as u64 + 1), Owner(1), MatchId(1),
            Pos { pos, facing: Fx::ZERO }, Unit::new(UnitKind::Spearman, pos),
        ));
    }
    app
}

fn positions(app: &mut App) -> Vec<(u64, V2)> {
    let world = app.world_mut();
    let mut query = world.query::<(&GameId, &Pos)>();
    let mut rows: Vec<_> = query.iter(world).map(|(g, p)| (g.0, p.pos)).collect();
    rows.sort_by_key(|r| r.0);
    rows
}

#[test]
fn three_allies_separate_without_cancelling_the_middle_contact() {
    let mut a = three_allies(false);
    let mut b = three_allies(true);
    let before = positions(&mut a);
    for tick in 4..=48 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0,
            "spawn order changed contact resolution at tick {tick}");
        let after = positions(&mut a);
        for i in 0..after.len() {
            if tick == 4 {
                let push = after[i].1.sub(before[i].1);
                assert!(push.x.abs() <= fx!("0.18") && push.y.abs() <= fx!("0.18"),
                    "contact solver exceeded the existing per-pass push budget");
            }
            for j in i + 1..after.len() {
                assert!(dist(after[i].1, after[j].1) > fx!("0.42"),
                    "tick {tick}: allies {} and {} still overlap at {}",
                    after[i].0, after[j].0, dist(after[i].1, after[j].1));
            }
        }
    }
}

#[test]
fn planted_spears_reorient_over_several_combat_updates() {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.finish();
    app.cleanup();
    app.world_mut().insert_resource(WorldConfig { seed: 1 });
    let pos = V2::new(fx!("329.5"), fx!("36.5"));
    let spear = app.world_mut().spawn((
        GameId(1), Owner(1), MatchId(1), Pos { pos, facing: Fx::ZERO },
        Unit { heading: 4, stance: Stance::HoldGround, ..Unit::new(UnitKind::Spearman, pos) },
    )).id();
    let target = pos.add(V2::new(Fx::ONE, Fx::ZERO));
    app.world_mut().spawn((
        GameId(2), Owner(2), MatchId(1), Pos { pos: target, facing: Fx::ZERO },
        Unit { hp: 100_000, stance: Stance::HoldGround, ..Unit::new(UnitKind::Peasant, target) },
    ));
    for tick in 1..=16 {
        step(app.world_mut());
        if tick == 4 {
            let heading = app.world().get::<Unit>(spear).unwrap().heading;
            assert_ne!(heading, 4, "the spear never started turning");
            assert_ne!(heading, 0, "the spear erased its flank in one update");
        }
    }
    assert_eq!(app.world().get::<Unit>(spear).unwrap().heading, 0, "the spear never finished reorienting");
}

#[test]
fn opposing_workers_pass_in_a_one_tile_street_without_leaving_it() {
    let seed = compose_seed(7, 0);
    let (x, y) = (133, 92);
    let at = |x: i32, y: i32| V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"));
    let make = |reverse: bool| {
        let mut app = App::new(); app.add_plugins(SimPlugin); app.finish(); app.cleanup();
        app.world_mut().insert_resource(WorldConfig { seed });
        for dx in 0..9 { for dy in [0, 2] {
            let pos = at(x + dx, y + dy);
            app.world_mut().spawn((GameId(100 + (dx * 3 + dy) as u64), Owner(1), MatchId(1),
                Pos { pos, facing: Fx::ZERO }, Building::new(BuildingKind::Wall, building_def(BuildingKind::Wall).max_hp, pos)));
        }}
        for i in if reverse { [2, 1, 0] } else { [0, 1, 2] } {
            let pos = V2::new([fx!("137.50"), fx!("137.34"), fx!("137.94")][i], fx!("93.5"));
            app.world_mut().spawn((GameId(i as u64 + 1), Owner(1), MatchId(1), Pos { pos, facing: Fx::ZERO }, Unit::new(UnitKind::Peasant, pos)));
            let target = at(x + if i == 1 { 7 } else { 1 }, y + 1);
            app.world_mut().resource_mut::<CommandQueue>().0.push(PlayerCommand::Move { player_id: 1, unit: i as u64 + 1, target });
        }
        app
    };
    let (mut a, mut b) = (make(false), make(true));
    for tick in 0..400 {
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0, "street peers diverged at{tick}");
        for (_, p) in positions(&mut a).into_iter().filter(|(id, _)| *id < 100) {
            assert_eq!(p.y.floor().to_num::<i32>(), y + 1, "traffic escaped through a wall");
        }
    }
    let people: Vec<_> = positions(&mut a).into_iter().filter(|(id, _)| *id < 100).collect();
    assert!(people[1].1.x > Fx::from_num(x + 6), "the returning worker never passed the outbound crew: {people:?}");
    assert!([people[0].1, people[2].1].iter().all(|p| p.x < Fx::from_num(x + 3)), "outbound workers remained pinned: {people:?}");
}
