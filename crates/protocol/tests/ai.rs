//! AI brain behavior tests: research starts, scouting, threat recall plumbing,
//! market trading, garrison defense, and cross-world bot determinism.

use bevy_app::prelude::*;
use saladin_protocol::*;
use saladin_sim::{
    AiDifficulty, BuildingKind, Faction, Fx, ResourceType, Stance, Stockpile,
    UnitKind, V2, WORLD_SIZE, ZERO, berth_of, building_def, check_place, compose_seed, dist,
    find_keep_site, is_buildable_tile, is_sailable, node_reachable, operational, region_at,
    unit_def, fx, is_passable,
};

fn build() -> App {
    build_on(1)
}

/// Seed 32676 is the farming fixture: a hard bot has fields standing on it
/// inside 2500 ticks, which is what makes a farm test affordable at all.
const FARM_SEED: u64 = 32676;

fn build_on(seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.finish();
    app.cleanup();
    app.world_mut().insert_resource(WorldConfig { seed });
    scatter_world_nodes(app.world_mut(), 1);
    app
}

fn cmd(app: &mut App, c: PlayerCommand) {
    app.world_mut().resource_mut::<CommandQueue>().0.push(c);
}

#[test]
fn bot_with_blacksmith_starts_research() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Normal,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    step(app.world_mut());

    // hand the bot a blacksmith + a full warchest so research is affordable now
    let keep_pos = {
        let world = app.world_mut();
        let mut q = world.query::<(&Pos, &Building)>();
        q.iter(world).find(|(_, b)| b.kind == BuildingKind::Keep).map(|(p, _)| p.pos).unwrap()
    };
    let smith_pos = V2::new(keep_pos.x + saladin_sim::Fx::from_num(4), keep_pos.y);
    let def = building_def(BuildingKind::Blacksmith);
    app.world_mut().spawn((
        GameId(5000),
        Owner(1000),
        MatchId(1),
        Pos { pos: smith_pos, facing: ZERO },
        Building::new(BuildingKind::Blacksmith, def.max_hp, smith_pos),
    ));
    {
        let world = app.world_mut();
        let mut q = world.query::<&mut Player>();
        for mut p in q.iter_mut(world) {
            p.stock = Stockpile { wood: 2000, stone: 2000, food: 2000, gold: 2000 };
        }
    }

    // a few brain windows (brain runs every 20 base ticks)
    for _ in 0..200 {
        step(app.world_mut());
    }
    let world = app.world_mut();
    let mut rq = world.query::<&Research>();
    assert!(rq.iter(world).count() >= 1, "Normal bot should start a Blacksmith tech");
}

#[test]
fn hard_bot_sends_a_scout() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::Join { player_id: 1, name: "Saladin".into(), faction: Faction::Ayyubid, match_id: 1 },
    );
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Hard,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    for _ in 0..40 {
        step(app.world_mut());
    }
    let world = app.world_mut();
    let mut bq = world.query::<&Bot>();
    let scout = bq.iter(world).next().unwrap().scout_id;
    assert_ne!(scout, 0, "Hard bot should dispatch a scout toward the enemy keep");
}

fn keep_pos_of(app: &mut App, owner: u64) -> V2 {
    let world = app.world_mut();
    let mut q = world.query::<(&Pos, &Owner, &Building)>();
    q.iter(world)
        .find(|(_, o, b)| o.0 == owner && b.kind == BuildingKind::Keep)
        .map(|(p, _, _)| p.pos)
        .unwrap()
}

fn spawn_unit_row(app: &mut App, id: u64, owner: u64, kind: UnitKind, pos: V2, stance: Stance) {
    app.world_mut().spawn((
        GameId(id),
        Owner(owner),
        MatchId(1),
        Pos { pos, facing: ZERO },
        Unit {
            speed: unit_def(kind).speed,
            hp: unit_def(kind).max_hp,
            stance,
            ..Unit::new(kind, pos)
        },
    ));
}

#[test]
fn bot_sells_glut_at_its_market_for_gold() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Normal,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    step(app.world_mut());

    // hand the bot a Market and a deep wood glut with an empty purse
    let keep_pos = keep_pos_of(&mut app, 1000);
    let mpos = V2::new(keep_pos.x + saladin_sim::Fx::from_num(5), keep_pos.y);
    let def = building_def(BuildingKind::Market);
    app.world_mut().spawn((
        GameId(6000),
        Owner(1000),
        MatchId(1),
        Pos { pos: mpos, facing: ZERO },
        Building::new(BuildingKind::Market, def.max_hp, mpos),
    ));
    {
        let world = app.world_mut();
        let mut q = world.query::<&mut Player>();
        for mut p in q.iter_mut(world) {
            p.stock = Stockpile { wood: 2000, stone: 50, food: 800, gold: 0 };
        }
    }

    let mut earned = false;
    for _ in 0..20 {
        for _ in 0..20 {
            step(app.world_mut());
        }
        let world = app.world_mut();
        let mut q = world.query::<&Player>();
        if q.iter(world).any(|p| p.player_id == 1000 && p.stock.gold > 0) {
            earned = true;
            break;
        }
    }
    assert!(earned, "a gold-poor bot with a market and a wood glut must sell for gold");
}

#[test]
fn bot_garrisons_shooters_under_threat_and_releases_after() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::Join { player_id: 1, name: "Foe".into(), faction: Faction::Crusader, match_id: 1 },
    );
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Normal,
            faction: Faction::Ayyubid,
            match_id: 1,
        },
    );
    step(app.world_mut());

    let keep_pos = keep_pos_of(&mut app, 1000);
    // the bot's archers stand at home
    for i in 0..3 {
        let pos = V2::new(keep_pos.x + saladin_sim::Fx::from_num(3 + i), keep_pos.y);
        spawn_unit_row(&mut app, 7000 + i as u64, 1000, UnitKind::Archer, pos, Stance::Defensive);
    }
    // enemy knights camp inside the threat radius but outside aggro/keep fire
    for i in 0..4 {
        let pos = V2::new(keep_pos.x + saladin_sim::Fx::from_num(15), keep_pos.y + saladin_sim::Fx::from_num(i));
        spawn_unit_row(&mut app, 8000 + i as u64, 1, UnitKind::Knight, pos, Stance::HoldGround);
    }

    for _ in 0..200 {
        step(app.world_mut());
    }
    {
        let world = app.world_mut();
        let mut q = world.query::<(&Owner, &Unit)>();
        let sheltered = q
            .iter(world)
            .filter(|(o, u)| o.0 == 1000 && u.kind == UnitKind::Archer && u.garrisoned_in != 0)
            .count();
        assert!(sheltered > 0, "a defending bot should garrison its shooters");
    }

    // threat clears -> the bot empties its shelters
    {
        let world = app.world_mut();
        let mut q = world.query::<(bevy_ecs::entity::Entity, &Owner, &Unit)>();
        let knights: Vec<bevy_ecs::entity::Entity> =
            q.iter(world).filter(|(_, o, u)| o.0 == 1 && u.kind == UnitKind::Knight).map(|(e, _, _)| e).collect();
        for e in knights {
            world.despawn(e);
        }
    }
    for _ in 0..100 {
        step(app.world_mut());
    }
    let world = app.world_mut();
    let mut q = world.query::<(&Owner, &Unit)>();
    let still_in = q.iter(world).filter(|(o, u)| o.0 == 1000 && u.garrisoned_in != 0).count();
    assert_eq!(still_in, 0, "all-clear should ungarrison every shelter");
}

#[test]
fn dueling_hard_bots_stay_in_lockstep() {
    let run = || {
        let mut app = build();
        for (id, faction) in [(1000, Faction::Ayyubid), (1001, Faction::Crusader)] {
            cmd(
                &mut app,
                PlayerCommand::AddAi { player_id: id, host: 1, difficulty: AiDifficulty::Hard, faction, match_id: 1 },
            );
        }
        app
    };
    let mut a = run();
    let mut b = run();
    for i in 0..600 {
        step(a.world_mut());
        step(b.world_mut());
        if i % 100 == 0 {
            let ha = a.world().resource::<StateHash>().0;
            let hb = b.world().resource::<StateHash>().0;
            assert_eq!(ha, hb, "bot worlds diverged at tick {i}");
        }
    }
    let ha = a.world().resource::<StateHash>().0;
    let hb = b.world().resource::<StateHash>().0;
    assert_eq!(ha, hb, "bot worlds diverged after 600 ticks");
}

/// A building system a bot cannot operate is not finished. The bot sites, mans
/// and RAISES structures through the same commands a human uses — no cheat, no
/// instant hall — and a site it cannot finish would wedge its own build ladder.
#[test]
fn a_bot_raises_the_buildings_it_pays_for() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Hard,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    // ten minutes of game time: long enough for the ladder to reach a hall
    for _ in 0..12_000 {
        step(app.world_mut());
    }
    let world = app.world_mut();
    let mut q = world.query::<(&Owner, &Building)>();
    let mine: Vec<&Building> = q.iter(world).filter(|(o, _)| o.0 == 1000).map(|(_, b)| b).collect();
    let raised = mine.iter().filter(|b| b.complete() && b.kind != BuildingKind::Keep).count();
    let sites = mine.iter().filter(|b| !b.complete()).count();
    assert!(raised >= 2, "the bot finished nothing it paid for ({raised} up, {sites} sited)");
    assert!(
        mine.iter().any(|b| b.kind == BuildingKind::House || b.kind == BuildingKind::Farm),
        "the bot never grew its economy: {:?}",
        mine.iter().map(|b| b.kind).collect::<Vec<_>>()
    );
}

/// The bot's view of a structure now carries hp and state. Without both, repair
/// is literally inexpressible and a hole in the ground counts as a finished
/// building — so this is the fixture that proves the snapshot widened.
#[test]
fn a_bot_mends_what_a_raider_broke() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Hard,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    step(app.world_mut());
    let keep_pos = {
        let world = app.world_mut();
        let mut q = world.query::<(&Pos, &Building)>();
        q.iter(world).find(|(_, b)| b.kind == BuildingKind::Keep).map(|(p, _)| p.pos).unwrap()
    };
    let at = V2::new(keep_pos.x + Fx::from_num(5), keep_pos.y);
    let def = building_def(BuildingKind::Barracks);
    let wrecked = def.max_hp / 5;
    app.world_mut().spawn((
        GameId(5000),
        Owner(1000),
        MatchId(1),
        Pos { pos: at, facing: ZERO },
        Building { hp: wrecked, ..Building::new(BuildingKind::Barracks, def.max_hp, at) },
    ));
    {
        let world = app.world_mut();
        let mut q = world.query::<&mut Player>();
        for mut p in q.iter_mut(world) {
            p.stock = Stockpile { wood: 4000, stone: 4000, food: 4000, gold: 4000 };
        }
    }

    let mut best = wrecked;
    let mut crewed = false;
    for _ in 0..3000 {
        step(app.world_mut());
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &Building)>();
        if let Some((_, b)) = q.iter(world).find(|(g, _)| g.0 == 5000) {
            best = best.max(b.hp);
        }
        // Masonry ALSO raises a standing building's health, so healing alone
        // would not prove a repair: the proof is a peasant put on the job.
        let mut uq = world.query::<&Unit>();
        crewed |= uq.iter(world).any(|u| u.job_site == 5000);
        if crewed && best >= def.max_hp {
            break;
        }
    }
    assert!(crewed, "the bot never sent a single hand to its wrecked barracks");
    assert!(
        best > wrecked,
        "the bot crewed the barracks but it never healed ({wrecked} -> {best} of {})",
        def.max_hp
    );
}

/// Tower -> Watchtower is a decision, not a second purchase. A bot that cannot
/// take it simply never owns a heavy tower, because the Watchtower is off the
/// build bar entirely.
///
/// The fixture holds the bot at its tower cap under sustained pressure, which is
/// exactly the state the defense rung is written for: with nowhere left to plant
/// a picket, the only way to harden the line is to RAISE the one already
/// standing on the ground it is defending.
#[test]
fn a_bot_raises_its_tower_into_a_watchtower() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Easy,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    step(app.world_mut());
    let keep_pos = {
        let world = app.world_mut();
        let mut q = world.query::<(&Pos, &Building)>();
        q.iter(world).find(|(_, b)| b.kind == BuildingKind::Keep).map(|(p, _)| p.pos).unwrap()
    };
    // an Easy bot caps at ONE tower, so the defense rung has only the upgrade
    // left the moment that tower stands
    let def = building_def(BuildingKind::Tower);
    let at = V2::new(keep_pos.x + Fx::from_num(6), keep_pos.y + Fx::from_num(2));
    app.world_mut().spawn((
        GameId(5000),
        Owner(1000),
        MatchId(1),
        Pos { pos: at, facing: ZERO },
        Building::new(BuildingKind::Tower, def.max_hp, at),
    ));
    // a raiding party parked just inside threat range and out of tower reach
    let camp = V2::new(keep_pos.x + Fx::from_num(20), keep_pos.y);
    for i in 0..4u64 {
        spawn_unit_row(
            &mut app,
            6000 + i,
            1001,
            UnitKind::Spearman,
            V2::new(camp.x + Fx::from_num(i as i32), camp.y),
            Stance::Defensive,
        );
    }
    {
        let world = app.world_mut();
        let mut q = world.query::<&mut Player>();
        for mut p in q.iter_mut(world) {
            p.stock = Stockpile { wood: 6000, stone: 6000, food: 6000, gold: 6000 };
        }
    }

    let mut reached = false;
    for _ in 0..8000 {
        step(app.world_mut());
        // the siege never lifts: the raiders are a standing threat, not a fight
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &mut Unit)>();
        for (g, mut u) in q.iter_mut(world) {
            if (6000..6004).contains(&g.0) {
                u.hp = unit_def(UnitKind::Spearman).max_hp;
            }
        }
        let mut q = world.query::<(&GameId, &Building)>();
        if q.iter(world).any(|(g, b)| g.0 == 5000 && b.kind == BuildingKind::Watchtower) {
            reached = true;
            break;
        }
    }
    assert!(reached, "the bot never upgraded a tower, so it can never own a watchtower");
    // the upgrade happened IN PLACE: same row, same id, same owner
    let world = app.world_mut();
    let mut q = world.query::<(&GameId, &Owner, &Building)>();
    let (_, o, b) = q.iter(world).find(|(g, _, _)| g.0 == 5000).expect("the tower kept its id");
    assert_eq!(o.0, 1000, "the upgrade changed hands");
    assert_eq!(b.kind, BuildingKind::Watchtower);
    assert_eq!(b.state, saladin_sim::BuildState::Complete);
}

/// The Storehouse is the whole answer to a town that cannot grow past a 28-tile
/// disc. A bot that never plants one leaves every quarry and ore belt on the map
/// as decoration.
#[test]
fn a_hard_bot_expands_with_a_storehouse() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Hard,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    step(app.world_mut());
    {
        let world = app.world_mut();
        let mut q = world.query::<&mut Player>();
        for mut p in q.iter_mut(world) {
            p.stock = Stockpile { wood: 6000, stone: 6000, food: 6000, gold: 6000 };
        }
    }
    let mut sited = false;
    for _ in 0..12_000 {
        step(app.world_mut());
        let world = app.world_mut();
        let mut q = world.query::<(&Owner, &Building)>();
        if q.iter(world).any(|(o, b)| o.0 == 1000 && b.kind == BuildingKind::Storehouse) {
            sited = true;
            break;
        }
    }
    assert!(sited, "a Hard bot never planted an outpost, so its town can never leave the disc");
}

/// Two bots playing the WHOLE new lifecycle against each other — siting, manning,
/// finishing, queueing, repairing — with the desync detector reading every tick.
/// This is the one that would catch an ECS-iteration-order slip in any of it.
#[test]
fn dueling_bots_stay_in_lockstep_through_the_whole_lifecycle() {
    let run = || {
        let mut app = build();
        for (id, faction) in [(1000, Faction::Ayyubid), (1001, Faction::Crusader)] {
            cmd(
                &mut app,
                PlayerCommand::AddAi { player_id: id, host: 1, difficulty: AiDifficulty::Hard, faction, match_id: 1 },
            );
        }
        app
    };
    let mut a = run();
    let mut b = run();
    for i in 0..3000 {
        step(a.world_mut());
        step(b.world_mut());
        let ha = a.world().resource::<StateHash>().0;
        let hb = b.world().resource::<StateHash>().0;
        assert_eq!(ha, hb, "bot worlds diverged at tick {i}");
    }
    // and the run actually exercised construction rather than idling
    let world = a.world_mut();
    let mut q = world.query::<&Building>();
    let raised = q.iter(world).filter(|b| b.complete() && b.kind != BuildingKind::Keep).count();
    assert!(raised >= 2, "the bots raised nothing in 3000 ticks, so lockstep proved little");
}

/// A siege train marches at what shoots back, not at the cheapest masonry in
/// front of it. `intel.defenses` used to list plain wall segments, so
/// `target_for_role(Siege)` sent every engine at the nearest five wood of wall
/// while the tower behind it kept firing. Walls stay in `buildings` — a town
/// with no towers still gives the engines something to break.
#[test]
fn a_siege_train_marches_at_the_tower_not_the_nearest_wall() {
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1,
            host: 1,
            difficulty: AiDifficulty::Hard,
            faction: Faction::Ayyubid,
            match_id: 1,
        },
    );
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 2,
            host: 1,
            difficulty: AiDifficulty::Hard,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    step(app.world_mut());
    let enemy_keep = keep_pos_of(&mut app, 2);
    let f = |v: Fx, d: i32| v + Fx::from_num(d);

    // a wall line between us and them, and one tower further back
    let wall_def = building_def(BuildingKind::Wall);
    for i in 0..5 {
        let p = V2::new(f(enemy_keep.x, -8), f(enemy_keep.y, i - 2));
        app.world_mut().spawn((
            GameId(7000 + i as u64),
            Owner(2),
            MatchId(1),
            Pos { pos: p, facing: ZERO },
            Building::new(BuildingKind::Wall, wall_def.max_hp, p),
        ));
    }
    let tower_def = building_def(BuildingKind::Tower);
    let tower_pos = V2::new(f(enemy_keep.x, -3), enemy_keep.y);
    app.world_mut().spawn((
        GameId(7100),
        Owner(2),
        MatchId(1),
        Pos { pos: tower_pos, facing: ZERO },
        Building::new(BuildingKind::Tower, tower_def.max_hp, tower_pos),
    ));

    // a ram sitting right on top of the wall line: the nearest defence by a mile
    let ram_pos = V2::new(f(enemy_keep.x, -10), enemy_keep.y);
    spawn_unit_row(&mut app, 7200, 1, UnitKind::Ram, ram_pos, Stance::Aggressive);

    // the planner's own view of the enemy town, built the way the brain builds it
    let world = app.world_mut();
    let mut bq = world.query::<(&GameId, &Pos, &Owner, &Building, &MatchId)>();
    let mut intel = saladin_sim::AssaultIntel::default();
    for (g, p, o, b, _) in bq.iter(world) {
        if o.0 != 2 {
            continue;
        }
        let t = saladin_sim::TacticalTarget { id: g.0, pos: p.pos };
        intel.buildings.push(t);
        if b.kind == BuildingKind::Keep {
            intel.keep = Some(t);
        }
        if matches!(
            b.kind,
            BuildingKind::Gatehouse | BuildingKind::Tower | BuildingKind::Watchtower
        ) {
            intel.defenses.push(t);
        }
    }
    let picked = saladin_sim::target_for_role(saladin_sim::SquadRole::Siege, ram_pos, &intel)
        .expect("there is an enemy town to march at");
    assert_eq!(picked.id, 7100, "the ram picked {} instead of the tower", picked.id);

    // and squad_role really does class a ram as siege, or the above proves nothing
    assert_eq!(saladin_sim::squad_role(UnitKind::Ram), saladin_sim::SquadRole::Siege);
}

/// A unit the brain sends to war, home, or scouting must let go of its building
/// site. `job_site` is what `spare_hands` reads to decide a peasant is spoken
/// for, so a scout that keeps one books a crew slot at a foundation it is
/// walking away from for the rest of the match. `move_unit` — the command a
/// human's order goes through — has always cleared it; the brain's private
/// order path had drifted and did not.
#[test]
fn a_bot_order_releases_the_builder_it_takes() {
    let mut app = build();
    for (id, faction) in [(1u64, Faction::Ayyubid), (2, Faction::Crusader)] {
        cmd(
            &mut app,
            PlayerCommand::AddAi {
                player_id: id,
                host: 1,
                difficulty: AiDifficulty::Hard,
                faction,
                match_id: 1,
            },
        );
    }
    step(app.world_mut());

    // Every tick, book each of the bot's peasants onto a site, then let the
    // brain run. The tick it picks a scout is the tick under test.
    let mut checked = false;
    for _ in 0..1200 {
        {
            let world = app.world_mut();
            let mut q = world.query::<(&Owner, &mut Unit)>();
            for (o, mut u) in q.iter_mut(world) {
                if o.0 == 1 && u.kind == UnitKind::Peasant {
                    u.job_site = 4242;
                }
            }
        }
        step(app.world_mut());
        let world = app.world_mut();
        let mut bq = world.query::<(&Player, &Bot)>();
        let scout = bq.iter(world).find(|(p, _)| p.player_id == 1).map(|(_, b)| b.scout_id);
        let Some(scout) = scout.filter(|s| *s != 0) else { continue };
        let mut q = world.query::<(&GameId, &Unit)>();
        let u = q.iter(world).find(|(g, _)| g.0 == scout).map(|(_, u)| (u.job_site, u.gather_state));
        if let Some((job_site, state)) = u {
            assert_eq!(
                job_site, 0,
                "the scout marched off still holding site {job_site} (state {state:?})"
            );
            checked = true;
        }
        break;
    }
    assert!(checked, "no scout was ever sent, so the release path was never exercised");
}

/// Stand a bot up with a market, a farm, a field in a chosen state and an army
/// to feed — a permanent famine with a crop in sight.
fn famine_world(field_remaining: i32) -> App {
    const CAP: i32 = 100;
    let mut app = build();
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1000,
            host: 1,
            difficulty: AiDifficulty::Normal,
            faction: Faction::Crusader,
            match_id: 1,
        },
    );
    step(app.world_mut());

    let keep = keep_pos_of(&mut app, 1000);
    let at = |dx: i32| V2::new(keep.x + Fx::from_num(dx), keep.y);
    for (id, kind, dx) in
        [(6000u64, BuildingKind::Market, 5i32), (6001, BuildingKind::Farm, -5)]
    {
        let def = building_def(kind);
        app.world_mut().spawn((
            GameId(id),
            Owner(1000),
            MatchId(1),
            Pos { pos: at(dx), facing: ZERO },
            Building::new(kind, def.max_hp, at(dx)),
        ));
    }
    // the field: RIPE either way, so the only thing under test is how much of
    // the harvest is still standing on it
    app.world_mut().spawn((
        GameId(6002),
        Owner(1000),
        MatchId(1),
        FieldOf(6001),
        Crop { ripe: true, standing: 0 },
        Pos { pos: at(-5), facing: ZERO },
        ResourceNode::renewable(ResourceType::Food, field_remaining, CAP, 1),
    ));
    // mouths to feed, or there is no famine to answer
    for i in 0..4 {
        spawn_unit_row(&mut app, 7000 + i, 1000, UnitKind::Spearman, at(2), Stance::Defensive);
    }
    {
        let world = app.world_mut();
        let mut q = world.query::<&mut Player>();
        for mut p in q.iter_mut(world) {
            p.stock = Stockpile { wood: 0, stone: 0, food: 0, gold: 400 };
        }
    }

    app
}

/// One tick of the famine scenario: pin the larder empty and the crop where the
/// test put it, then step. A bot whose gatherers rescue it, or whose reapers cut
/// the field down, stops asking the question under test.
fn famine_tick(app: &mut App, field_remaining: i32) -> i32 {
    let mut gold = 0;
    {
        let world = app.world_mut();
        let mut q = world.query::<&mut Player>();
        for mut p in q.iter_mut(world) {
            if p.player_id == 1000 {
                p.stock.food = 0;
                gold = p.stock.gold;
            }
        }
    }
    {
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &mut ResourceNode, &mut Crop)>();
        for (g, mut n, mut c) in q.iter_mut(world) {
            if g.0 == 6002 {
                n.remaining = field_remaining;
                c.ripe = true;
                c.standing = 0;
            }
        }
    }
    step(app.world_mut());
    gold
}

/// Gold left after `ticks` of that famine — the only way gold can leave a
/// starving bot is `next_trade` buying grain.
fn gold_after_a_famine(field_remaining: i32, ticks: i32) -> i32 {
    let mut app = famine_world(field_remaining);
    let mut gold = 0;
    for _ in 0..ticks {
        gold = famine_tick(&mut app, field_remaining);
    }
    gold
}

/// `Crop.ripe` LATCHES all the way down to an empty plot, and a ripe crop stops
/// growing — so a field reaped to stubble reads as "the harvest is in" for the
/// whole grace and the whole bleed after it, minutes at a time. The planner
/// spends gold and wood on that reading.
///
/// Measured before this landed: on seed 777 a starving bot held the false
/// reading for 47 s of its famine; on seed 101 it starved for 551 s with 388
/// wood and 140 gold in hand while its fields lodged at 12% of everything they
/// grew. Fixing it took seed 7's famine from 4352 ticks to 1220.
#[test]
fn a_starving_bot_does_not_call_a_stripped_field_a_harvest() {
    let start = 400;
    let stripped = gold_after_a_famine(4, 400);
    assert!(
        stripped < start,
        "a bot starved on {start} gold beside a field with four sheaves on it and never bought grain"
    );

    // ...and the gate still works when a real harvest IS standing: that crop is
    // food already grown and already paid for, so it comes in before the war
    // chest is spent on somebody else's grain.
    let full = gold_after_a_famine(100, 400);
    assert_eq!(full, start, "bought grain with a full harvest standing in the field");
}

/// The famine branch reads a field's yield and then WRITES sim state off it —
/// hands into the fields, gold across the market counter. Two worlds, hashes
/// compared every tick, over exactly the reading this change altered.
#[test]
fn a_bot_reading_a_stripped_field_stays_in_lockstep() {
    for remaining in [4, 100] {
        let mut a = famine_world(remaining);
        let mut b = famine_world(remaining);
        for i in 0..600 {
            famine_tick(&mut a, remaining);
            famine_tick(&mut b, remaining);
            assert_eq!(
                a.world().resource::<StateHash>().0,
                b.world().resource::<StateHash>().0,
                "famine worlds diverged at tick {i} with {remaining} standing"
            );
        }
    }
}

/// Everything the bot half of farming has to be true for, in one run: it counts
/// FIELDS rather than foundations, it puts hands in them, and those hands are
/// BUDGETED. Measured before this landed, a hard bot stood 13 of 13 peasants in
/// the wheat with six wood in the yard and a build ladder frozen behind it.
#[test]
fn a_bot_works_the_fields_it_sows_and_never_locks_its_town_into_them() {
    let mut app = build_on(compose_seed(FARM_SEED, 0));
    cmd(
        &mut app,
        PlayerCommand::AddAi {
            player_id: 1,
            host: 1,
            difficulty: AiDifficulty::Hard,
            faction: Faction::Ayyubid,
            match_id: 1,
        },
    );
    let mut worst_husks = 0;
    let mut ever_tended = 0;
    let mut worst_share = (0, 1); // (field hands, peasants) at its most lopsided
    let (mut breach_run, mut worst_breach_run) = (0, 0); // consecutive ticks over the ration
    for _ in 0..4000 {
        step(app.world_mut());
        let world = app.world_mut();
        let fields: Vec<u64> = {
            let mut q = world.query::<&FieldOf>();
            q.iter(world).map(|f| f.0).collect()
        };
        let (farms, tended) = {
            let mut q = world.query::<(&GameId, &Owner, &Building)>();
            let mut farms = 0;
            let mut tended = 0;
            for (g, o, b) in q.iter(world) {
                if o.0 != 1 || b.kind != BuildingKind::Farm || !operational(b.state) {
                    continue;
                }
                farms += 1;
                if fields.contains(&g.0) && b.builders > 0 {
                    tended += 1;
                }
            }
            (farms, tended)
        };
        let living = fields.iter().filter(|f| **f != 0).count() as i32;
        worst_husks = worst_husks.max(farms - living);
        ever_tended = ever_tended.max(tended);
        let (hands, peasants) = {
            let mut q = world.query::<(&Owner, &Unit)>();
            let mut hands = 0;
            let mut peasants = 0;
            for (o, u) in q.iter(world) {
                if o.0 != 1 || u.kind != UnitKind::Peasant {
                    continue;
                }
                peasants += 1;
                if fields.contains(&u.job_site) {
                    hands += 1;
                }
            }
            (hands, peasants)
        };
        if hands * worst_share.1 > worst_share.0 * peasants {
            worst_share = (hands, peasants.max(1));
        }
        breach_run = if hands * 3 > peasants * 2 { breach_run + 1 } else { 0 };
        worst_breach_run = worst_breach_run.max(breach_run);
    }
    let world = app.world_mut();
    let farms = {
        let mut q = world.query::<(&Owner, &Building)>();
        q.iter(world)
            .filter(|(o, b)| o.0 == 1 && b.kind == BuildingKind::Farm && operational(b.state))
            .count()
    };
    assert!(farms >= 1, "the bot sowed nothing in 4000 ticks, so this proved nothing");
    assert_eq!(worst_husks, 0, "a farm stood without a field: {worst_husks} husks");
    assert!(ever_tended >= 1, "the bot never put a hand in a field it sowed");
    let (hands, peasants) = worst_share;
    // The failure this guards is a town CAPTURED by its fields, so it is measured
    // as a capture: how long the ration is breached, not whether a single tick
    // ever crossed it. A farm completing hands its whole build crew to the crop
    // at once (the sim's `reassign` can stack more on a site than the planner
    // asked for), and `staff_jobs` only re-rations on the 20-tick brain beat, so
    // one handoff window over the line is structural. A frozen ladder is not: it
    // sits over the line for thousands of ticks.
    assert!(
        worst_breach_run <= 20,
        "the fields held {hands} of {peasants} peasants for {worst_breach_run} ticks - \
         longer than one brain beat is the frozen-ladder failure again"
    );
    // ...and even for that one window the fields never get three quarters of the
    // town. Measured at the handoff this is 9 of 12 with no margin, so a change
    // that widens the spike at all fires this.
    assert!(
        hands * 4 <= peasants * 3,
        "the fields took {hands} of {peasants} peasants, even if only briefly"
    );
}

/// The labour allocation writes sim state (`job_site`, `gather_state`) from a
/// snapshot walk, so an iteration-order slip in it desyncs a match. Two worlds,
/// hashes read every tick, over a run long enough that fields are sown, staffed,
/// thinned and reaped.
#[test]
fn a_farming_bot_stays_in_lockstep() {
    let run = || {
        let mut app = build_on(compose_seed(FARM_SEED, 0));
        cmd(
            &mut app,
            PlayerCommand::AddAi {
                player_id: 1,
                host: 1,
                difficulty: AiDifficulty::Hard,
                faction: Faction::Ayyubid,
                match_id: 1,
            },
        );
        app
    };
    let mut a = run();
    let mut b = run();
    for i in 0..3200 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(
            a.world().resource::<StateHash>().0,
            b.world().resource::<StateHash>().0,
            "farming bot worlds diverged at tick {i}"
        );
    }
    let world = a.world_mut();
    let fields: Vec<u64> = {
        let mut q = world.query::<&FieldOf>();
        q.iter(world).map(|f| f.0).collect()
    };
    let staffed = {
        let mut q = world.query::<(&Owner, &Unit)>();
        q.iter(world).filter(|(o, u)| o.0 == 1 && fields.contains(&u.job_site)).count()
    };
    assert!(!fields.is_empty(), "no field was ever sown, so lockstep proved little");
    assert!(staffed >= 1, "no hand was ever in a field, so the labour path never ran");
}

// ── the sea ──────────────────────────────────────────────────────────────────

/// Preset 3 is the Archipelago, and on it the first two spawn slots land on
/// different islands more often than not — which is exactly the match the land
/// AI could never finish.
const ISLE: u8 = 3;

/// A base seed whose slots 0 and 1 are on separate landmasses, so a crossing is
/// the only way one bot ever reaches the other.
fn split_seed(base: u64) -> u64 {
    let seed = compose_seed(base, ISLE);
    let a = find_keep_site(seed, 0, 2);
    let b = find_keep_site(seed, 1, 2);
    assert_ne!(
        region_at(seed, a.x, a.y),
        region_at(seed, b.x, b.y),
        "base {base} no longer seats the first two starts on different islands"
    );
    seed
}

fn warchest(app: &mut App, amount: i32) {
    let world = app.world_mut();
    let mut q = world.query::<&mut Player>();
    for mut p in q.iter_mut(world) {
        p.stock = Stockpile { wood: amount, stone: amount, food: amount, gold: amount };
    }
}

fn add_ai(app: &mut App, id: u64, faction: Faction, difficulty: AiDifficulty) {
    cmd(app, PlayerCommand::AddAi { player_id: id, host: 1, difficulty, faction, match_id: 1 });
}

/// The first legal waterside site out from the keep — where a Fishing Hut used
/// to go, because the anchor for every unremarkable building is the keep and the
/// hut was never given one of its own.
fn keep_anchored_shore(seed: u64, keep: V2) -> Option<V2> {
    let (cx, cy) = (keep.x.to_num::<i32>(), keep.y.to_num::<i32>());
    let half = saladin_sim::fx!("0.5");
    for r in 0..=20i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let (tx, ty) = (cx + dx, cy + dy);
                if tx < 0 || ty < 0 || tx >= WORLD_SIZE || ty >= WORLD_SIZE {
                    continue;
                }
                if !is_buildable_tile(seed, tx, ty) {
                    continue;
                }
                if [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|(ox, oy)| is_sailable(seed, tx + ox, ty + oy))
                {
                    return Some(V2::new(Fx::from_num(tx) + half, Fx::from_num(ty) + half));
                }
            }
        }
    }
    None
}

/// Fisheries inside a Fishing Hut's aura at `at` — what its `harvest_mult` and
/// its restock actually reach, and therefore what the 40 wood buys.
fn fish_in_aura(app: &mut App, seed: u64, at: V2) -> usize {
    let world = app.world_mut();
    let mut q = world.query::<(&Pos, &ResourceNode)>();
    q.iter(world)
        .filter(|(p, n)| {
            n.res_type == ResourceType::Food
                && is_sailable(seed, p.pos.x.to_num::<i32>(), p.pos.y.to_num::<i32>())
                && dist(p.pos, at) <= saladin_sim::FISHING_HUT_RANGE
        })
        .count()
}

fn owned_building(app: &mut App, owner: u64, kind: BuildingKind) -> Option<(u64, V2)> {
    let world = app.world_mut();
    let mut q = world.query::<(&GameId, &Pos, &Owner, &Building)>();
    q.iter(world)
        .filter(|(_, _, o, b)| o.0 == owner && b.kind == kind && operational(b.state))
        .map(|(g, p, _, _)| (g.0, p.pos))
        .min_by_key(|(id, _)| *id)
}

/// A Fishing Hut's ONE working function is being a drop-off beside the fish, and
/// its aura is what doubles the catch and restocks the school. It was anchored
/// on the Keep — the single place in the town where a food drop-off is worth
/// nothing, because the Keep already accepts food.
///
/// Measured on this fixture before the anchor existed: the keep-anchored site
/// has NO fishery in reach at all.
#[test]
fn a_bot_sites_its_fishing_hut_at_the_fish_and_not_beside_its_keep() {
    let seed = split_seed(2);
    let mut app = build_on(seed);
    add_ai(&mut app, 1000, Faction::Crusader, AiDifficulty::Hard);
    step(app.world_mut());
    warchest(&mut app, 6000);

    let keep = keep_pos_of(&mut app, 1000);
    let mut hut = None;
    for _ in 0..12_000 {
        step(app.world_mut());
        if let Some(h) = owned_building(&mut app, 1000, BuildingKind::FishingHut) {
            hut = Some(h.1);
            break;
        }
    }
    let hut = hut.expect("a Hard bot on a coast with fish in it never founded a Fishing Hut");
    let old = keep_anchored_shore(seed, keep).expect("this coast has a legal waterside site");
    let (now, before) = (fish_in_aura(&mut app, seed, hut), fish_in_aura(&mut app, seed, old));
    assert!(
        now > before,
        "the hut went up with {now} fisheries in reach where the keep anchor had {before}"
    );
    assert!(now > 0, "a hut with nothing in its aura is a Storehouse with three fewer resources");
}

/// A hut with no hull nets nothing: the skiff is the only hand in the game that
/// can work a fishery. And the fleet stops at the fish — a fourth boat over
/// three schools is 30 wood of queue.
#[test]
fn a_bot_launches_the_boats_its_hut_is_for() {
    let mut app = build_on(split_seed(4));
    add_ai(&mut app, 1000, Faction::Crusader, AiDifficulty::Hard);
    step(app.world_mut());
    warchest(&mut app, 6000);

    let mut most = 0;
    let mut had_hut = false;
    for _ in 0..12_000 {
        step(app.world_mut());
        let world = app.world_mut();
        let mut q = world.query::<(&Owner, &Unit)>();
        most = most.max(
            q.iter(world)
                .filter(|(o, u)| o.0 == 1000 && u.kind == UnitKind::FishingSkiff)
                .count(),
        );
        had_hut |= owned_building(&mut app, 1000, BuildingKind::FishingHut).is_some();
        if most >= 3 {
            break;
        }
    }
    assert!(had_hut, "no hut was ever raised, so this proved nothing about its boats");
    assert!(most >= 1, "the bot paid 40 wood for a hut and never launched a boat off it");
    assert!(
        most as i32 <= saladin_sim::ai_profile(AiDifficulty::Hard).skiff_target,
        "the bot launched {most} hulls over a target of {}",
        saladin_sim::ai_profile(AiDifficulty::Hard).skiff_target
    );
}

/// Stand a bot up on an island map with a finished Harbour, a Barge at its
/// berth and a wave to carry — the state the build ladder reaches on its own in
/// about fifteen minutes, without spending fifteen minutes of test time on it.
fn island_invasion_world(base: u64) -> (App, u64, V2) {
    let seed = split_seed(base);
    let mut app = build_on(seed);
    add_ai(&mut app, 1, Faction::Ayyubid, AiDifficulty::Hard);
    add_ai(&mut app, 2, Faction::Crusader, AiDifficulty::Hard);
    step(app.world_mut());
    warchest(&mut app, 8000);

    let keep = keep_pos_of(&mut app, 1);
    // A Harbour needs a berth on the main body of water, so the site is found
    // with the SAME rule set the command would apply.
    let def = building_def(BuildingKind::Harbour);
    let half = saladin_sim::fx!("0.5");
    let (cx, cy) = (keep.x.to_num::<i32>(), keep.y.to_num::<i32>());
    let mut site = None;
    'find: for r in 2..=22i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let p = V2::new(Fx::from_num(cx + dx) + half, Fx::from_num(cy + dy) + half);
                if check_place(seed, BuildingKind::Harbour, p.x, p.y, |_, _| false, |_, _| true, &[keep]).is_ok()
                {
                    site = Some(p);
                    break 'find;
                }
            }
        }
    }
    let site = site.expect("an island start with no legal harbour site at all");
    app.world_mut().spawn((
        GameId(9000),
        Owner(1),
        MatchId(1),
        Pos { pos: site, facing: ZERO },
        Building::new(BuildingKind::Harbour, def.max_hp, site),
    ));
    let berth = berth_of(seed, def.footprint, site).expect("a placed harbour has a berth");
    for i in 0..2u64 {
        app.world_mut().spawn((
            GameId(9100 + i),
            Owner(1),
            MatchId(1),
            Pos { pos: berth, facing: ZERO },
            Unit {
                speed: unit_def(UnitKind::Barge).speed,
                hp: unit_def(UnitKind::Barge).max_hp,
                ..Unit::new(UnitKind::Barge, berth)
            },
        ));
    }
    // a wave to carry, standing in the town
    for i in 0..10u64 {
        let p = V2::new(keep.x + Fx::from_num(2 + (i % 4) as i32), keep.y + Fx::from_num(i as i32 / 4));
        spawn_unit_row(&mut app, 9200 + i, 1, UnitKind::Spearman, p, Stance::Aggressive);
    }
    (app, seed, keep)
}

/// THE test this whole area exists for. Two bots on two islands: before a hull
/// could carry men there was no order either of them could give that ended the
/// match, and the land assault path spent a full A* budget every second on a
/// keep it could never walk to.
#[test]
fn an_island_bot_ferries_an_army_onto_the_enemy_shore() {
    let (mut app, seed, keep) = island_invasion_world(2);
    let home = region_at(seed, keep.x, keep.y);
    let enemy_keep = keep_pos_of(&mut app, 2);
    assert!(
        !node_reachable(seed, keep, enemy_keep),
        "the fixture must put the enemy across water or it tests nothing"
    );
    let enemy_isle = region_at(seed, enemy_keep.x, enemy_keep.y);

    let mut ever_aboard = 0;
    let mut ashore = 0;
    for _ in 0..20_000 {
        step(app.world_mut());
        let world = app.world_mut();
        let mut q = world.query::<(&GameId, &Owner, &Pos, &Unit)>();
        let rows: Vec<(u64, u64, V2, UnitKind, u64)> =
            q.iter(world).map(|(g, o, p, u)| (g.0, o.0, p.pos, u.kind, u.garrisoned_in)).collect();
        ever_aboard = ever_aboard.max(
            rows.iter()
                .filter(|(_, o, _, _, host)| {
                    *o == 1 && rows.iter().any(|(g, _, _, k, _)| g == host && *k == UnitKind::Barge)
                })
                .count(),
        );
        ashore = rows
            .iter()
            .filter(|(_, o, p, k, host)| {
                *o == 1
                    && *host == 0
                    && unit_def(*k).attack > 0
                    && node_reachable(seed, *p, enemy_keep)
            })
            .count();
        if ashore >= 3 {
            break;
        }
    }
    assert!(ever_aboard > 0, "no soldier ever boarded: the ferry never loaded");
    assert!(ashore >= 3, "only {ashore} men reached the enemy island");
    assert_ne!(home, enemy_isle, "the two islands must be different or nothing crossed");
}

/// The crossing writes sim state through commands — `garrisoned_in` on the way
/// aboard, `Pos` on the way ashore — off a snapshot walk. Two worlds, hashes
/// read EVERY tick, over load, cross and landing.
#[test]
fn a_ferrying_bot_stays_in_lockstep() {
    let (mut a, seed, keep) = island_invasion_world(2);
    let (mut b, _, _) = island_invasion_world(2);
    let enemy_keep = keep_pos_of(&mut a, 2);
    assert!(!node_reachable(seed, keep, enemy_keep));
    let mut ever_carried = 0;
    let mut ever_landed = 0;
    for i in 0..3_000 {
        step(a.world_mut());
        step(b.world_mut());
        assert_eq!(
            a.world().resource::<StateHash>().0,
            b.world().resource::<StateHash>().0,
            "ferrying worlds diverged at tick {i}"
        );
        let world = a.world_mut();
        let mut q = world.query::<(&GameId, &Owner, &Pos, &Unit)>();
        let boats: std::collections::BTreeSet<_> = q.iter(world)
            .filter(|(_,o,_,u)| o.0 == 1 && u.kind == UnitKind::Barge).map(|(id,_,_,_)|id.0).collect();
        ever_carried = ever_carried.max(q.iter(world).filter(|(_,o,_,u)|o.0 == 1 && boats.contains(&u.garrisoned_in)).count());
        ever_landed = ever_landed.max(q.iter(world).filter(|(_,o,p,u)|o.0 == 1 && u.garrisoned_in == 0
            && unit_def(u.kind).attack > 0 && node_reachable(seed,p.pos,enemy_keep)).count());
    }
    assert!(ever_carried > 0, "no friendly barge ever carried a passenger");
    assert!(ever_landed > 0, "no soldier ever landed on the enemy island");
}

/// A waterside site is refused for reasons that PASS — a peasant standing on the
/// one legal tile — as often as for reasons that do not, and the old code
/// latched a single refusal for the whole match. It is a cooldown now: while it
/// runs the bot spends its wood elsewhere, and when it lapses it asks again.
#[test]
fn a_refused_shoreline_comes_back() {
    let seed = split_seed(4);
    let mut app = build_on(seed);
    add_ai(&mut app, 1000, Faction::Crusader, AiDifficulty::Hard);
    step(app.world_mut());
    warchest(&mut app, 6000);

    // hold the cooldown down: the bot must not found one while it runs
    for _ in 0..4_000 {
        {
            let world = app.world_mut();
            let mut q = world.query::<&mut Bot>();
            for mut b in q.iter_mut(world) {
                b.waterside_cd = saladin_sim::fx!("45");
            }
        }
        step(app.world_mut());
        assert!(
            owned_building(&mut app, 1000, BuildingKind::FishingHut).is_none(),
            "the cooldown did not suppress the rung it is for"
        );
    }
    // let it lapse: the rung comes back rather than staying latched off
    let mut built = false;
    for _ in 0..12_000 {
        step(app.world_mut());
        if owned_building(&mut app, 1000, BuildingKind::FishingHut).is_some() {
            built = true;
            break;
        }
    }
    assert!(built, "a bot that was once refused a shoreline never asked again");
    let world = app.world_mut();
    let mut q = world.query::<&Bot>();
    assert!(
        q.iter(world).all(|b| b.waterside_cd >= Fx::ZERO),
        "the cooldown ran past zero instead of resting there"
    );
}

#[test]
fn island_fishing_camps_cover_reachable_schools_and_bank_their_catches() {
    let mut findings = Vec::new();
    for base in [1, 3, 6] {
        let seed = compose_seed(base, ISLE);
        let (mut a, mut b) = (build_on(seed), build_on(seed));
        for app in [&mut a, &mut b] {
            add_ai(app, 1000, Faction::Crusader, AiDifficulty::Hard);
            step(app.world_mut());
            warchest(app, 6000);
        }
        let started = std::time::Instant::now();
        let mut loads = std::collections::BTreeMap::new();
        let mut banked = 0;
        let mut covered = None;
        for tick in 0..12_000 {
            step(a.world_mut()); step(b.world_mut());
            assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0,
                "fishing camp base{base} peers diverged at{tick}");
            let world = a.world_mut();
            let mut q = world.query::<(&GameId, &Unit)>();
            for (id, unit) in q.iter(world).filter(|(_, u)| u.kind == UnitKind::FishingSkiff) {
                if let Some(previous) = loads.insert(id.0, unit.carrying)
                    && previous > 0 && unit.carrying == 0 { banked += previous; }
            }
            if covered.is_none()
                && let Some((_, hut)) = owned_building(&mut a, 1000, BuildingKind::FishingHut)
            {
                let berth = berth_of(seed, building_def(BuildingKind::FishingHut).footprint, hut).unwrap();
                let body = saladin_sim::water_region_at(seed, berth.x, berth.y);
                let world = a.world_mut();
                let mut q = world.query::<(&Pos, &ResourceNode)>();
                let schools = q.iter(world).filter(|(p, n)| n.res_type == ResourceType::Food && n.regen > 0
                    && saladin_sim::water_region_at(seed, p.pos.x, p.pos.y) == body
                    && dist(p.pos, hut) <= saladin_sim::FISHING_HUT_RANGE).count();
                covered = Some((tick, hut, schools));
            }
        }
        eprintln!("fishing base{base}: camp={covered:?} skiff_deliveries={banked} two_peer_ms={} hash=0x{:016x}",
            started.elapsed().as_millis(), a.world().resource::<StateHash>().0);
        findings.push((base, covered, banked));
    }
    for (base, covered, banked) in findings {
        let (_, _, schools) = covered.expect("a funded coastal bot never completed a fishing camp");
        assert!(schools > 0, "base{base}: the actual legal camp covers no school reachable from its berth");
        assert!(banked >= unit_def(UnitKind::FishingSkiff).carry, "base{base}: boats banked no full catch");
    }
}

#[test]
fn a_viable_offshore_school_does_not_require_an_inshore_aura() {
    offshore_fishery_case(compose_seed(1, ISLE), false);
}

#[test]
fn an_offshore_fleet_can_found_its_camp_beyond_the_nearby_shore_scan() {
    let seed = (compose_seed(1, ISLE) & u32::MAX as u64) | (3u64 << 32);
    offshore_fishery_case(seed, true);
}

fn offshore_fishery_case(seed: u64, occupied_shore: bool) {
    let make = || {
        let mut app = build_on(seed);
        let world = app.world_mut();
        let mut q = world.query::<(bevy_ecs::entity::Entity, &Pos, &ResourceNode)>();
        let schools: Vec<_> = q.iter(world).filter(|(_, p, n)| n.res_type == ResourceType::Food
            && is_sailable(seed, p.pos.x.to_num(), p.pos.y.to_num())).map(|(e, _, _)| e).collect();
        for entity in schools { world.despawn(entity); }
        add_ai(&mut app, 1000, Faction::Crusader, AiDifficulty::Hard);
        step(app.world_mut());
        warchest(&mut app, 6000);
        app
    };
    let (mut a, mut b) = (make(), make());
    let keep = keep_pos_of(&mut a, 1000);
    let ocean = saladin_sim::main_water_body(seed);
    let radius = saladin_sim::FISHING_HUT_RANGE.ceil().to_num::<i32>() + 1;
    let mut deep = Vec::new();
    for y in 0..WORLD_SIZE { for x in 0..WORLD_SIZE {
        let pos = V2::new(Fx::from_num(x) + saladin_sim::fx!("0.5"), Fx::from_num(y) + saladin_sim::fx!("0.5"));
        if dist(keep, pos) > Fx::from_num(40) || saladin_sim::water_region_at(seed, pos.x, pos.y) != ocean { continue; }
        if (-radius..=radius).all(|dy| (-radius..=radius).all(|dx| is_sailable(seed, x + dx, y + dy))) {
            deep.push(pos);
        }
    }}
    deep.sort_by_key(|p| (saladin_sim::dist2(*p, keep), p.x, p.y));
    let school = *deep.first().expect("the fixture needs an offshore school beyond every hut aura");
    for app in [&mut a, &mut b] {
        let id = app.world_mut().resource_mut::<NextEntityId>().alloc();
        app.world_mut().spawn((GameId(id), MatchId(1), Pos { pos: school, facing: ZERO },
            ResourceNode::renewable(ResourceType::Food, saladin_sim::FISH_OFFSHORE_CAP,
                saladin_sim::FISH_OFFSHORE_CAP, saladin_sim::FISH_OFFSHORE_REGEN)));
        if occupied_shore {
            let (cx, cy) = (keep.x.floor().to_num::<i32>(), keep.y.floor().to_num::<i32>());
            for y in cy - 20..=cy + 20 { for x in cx - 20..=cx + 20 {
                if !is_buildable_tile(seed, x, y) { continue; }
                let pos = V2::new(Fx::from_num(x) + saladin_sim::fx!("0.5"), Fx::from_num(y) + saladin_sim::fx!("0.5"));
                if dist(pos, keep) < Fx::from_num(3) { continue; }
                let id = app.world_mut().resource_mut::<NextEntityId>().alloc();
                app.world_mut().spawn((GameId(id), MatchId(1), Pos { pos, facing: ZERO },
                    ResourceNode::deposit(ResourceType::Stone, 100_000)));
            }}
        }
    }
    let mut loads = std::collections::BTreeMap::new();
    let mut banked = 0;
    for tick in 0..12_000 {
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0, "offshore peers diverged at{tick}");
        let world = a.world_mut();
        let mut q = world.query::<(&GameId, &Unit)>();
        for (id, unit) in q.iter(world).filter(|(_, u)| u.kind == UnitKind::FishingSkiff) {
            if let Some(previous) = loads.insert(id.0, unit.carrying)
                && previous > 0 && unit.carrying == 0 { banked += previous; }
        }
    }
    let (_, hut) = owned_building(&mut a, 1000, BuildingKind::FishingHut).expect("the viable offshore fishery was never served");
    if occupied_shore {
        assert!((hut.x - keep.x).abs().max((hut.y - keep.y).abs()) > Fx::from_num(20),
            "the fixture did not require searching beyond the nearby shore");
    }
    assert!(dist(hut, school) > saladin_sim::FISHING_HUT_RANGE, "the fixture accidentally provides an inshore aura");
    let berth = berth_of(seed, building_def(BuildingKind::FishingHut).footprint, hut).unwrap();
    assert_eq!(saladin_sim::water_region_at(seed, berth.x, berth.y), ocean);
    assert!(banked >= unit_def(UnitKind::FishingSkiff).carry, "the offshore fleet never banked a catch");
}

#[test]
fn an_upgraded_tower_still_satisfies_the_bots_defense_quota() {
    let mut a = build();
    add_ai(&mut a, 1000, Faction::Crusader, AiDifficulty::Easy);
    step(a.world_mut());
    warchest(&mut a, 6000);
    let keep = keep_pos_of(&mut a, 1000);
    let kind = BuildingKind::Watchtower;
    a.world_mut().spawn((GameId(5000), Owner(1000), MatchId(1),
        Pos { pos: V2::new(keep.x + Fx::from_num(6), keep.y + Fx::from_num(2)), facing: ZERO },
        Building::new(kind, building_def(kind).max_hp, keep)));
    let mut b = App::new(); b.add_plugins(SimPlugin); b.finish(); b.cleanup();
    save::restore(b.world_mut(), save::snapshot(a.world_mut()));
    let quota = saladin_sim::planner_tuning(saladin_sim::ai_profile(AiDifficulty::Easy)).max_towers as usize;
    for tick in 0..8000 {
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0,
            "upgraded defense peers diverged at{tick}");
        let world = a.world_mut();
        let mut q = world.query::<(&Owner, &Building)>();
        let defenses = q.iter(world).filter(|(o, b)| o.0 == 1000
            && matches!(b.kind, BuildingKind::Tower | BuildingKind::Watchtower)).count();
        assert!(defenses <= quota, "a standing Watchtower was replaced with extra defenses at{tick}: {defenses}>{quota}");
    }
}

fn island_expedition(ordered: bool) -> (App, u64) {
    let seed = split_seed(4);
    let mut app = build_on(seed);
    add_ai(&mut app, 1, Faction::Ayyubid, AiDifficulty::Hard);
    cmd(&mut app, PlayerCommand::Join { player_id: 2, name: "Salama".into(), faction: Faction::Crusader, match_id: 1 });
    step(app.world_mut());
    let own = keep_pos_of(&mut app, 1);
    let (enemy_id, enemy) = owned_building(&mut app, 2, BuildingKind::Keep).unwrap();
    let spot = |centre: V2, away: Option<V2>| {
        let region = region_at(seed, centre.x, centre.y);
        let mut places = Vec::new();
        for dy in -24..=24 { for dx in -24..=24 {
            let pos = V2::new(centre.x + Fx::from_num(dx), centre.y + Fx::from_num(dy));
            let distance = dist(pos, centre);
            if distance >= Fx::from_num(20) && distance <= Fx::from_num(23)
                && region_at(seed, pos.x, pos.y) == region
                && saladin_sim::is_passable(seed, pos.x.to_num(), pos.y.to_num())
                && away.is_none_or(|keep| dist(pos, keep) > Fx::from_num(35)) {
                places.push(pos);
            }
        }}
        places.sort_by_key(|p| (saladin_sim::dist2(*p, centre), p.x, p.y));
        *places.first().expect("a legal position on this island")
    };
    let landing = spot(enemy, Some(own));
    let raiders = spot(own, None);
    spawn_unit_row(&mut app, 9000, 1, UnitKind::Ram, landing, Stance::Aggressive);
    for id in 9100..9103 { spawn_unit_row(&mut app, id, 2, UnitKind::Knight, raiders, Stance::HoldGround); }
    if ordered {
        cmd(&mut app, PlayerCommand::GroupAttack { player_id: 1, units: vec![9000], target: enemy_id });
    }
    step(app.world_mut());
    (app, enemy_id)
}

#[test]
fn a_home_raid_does_not_recall_a_landed_party_across_the_sea() {
    let (mut a, enemy_keep) = island_expedition(true);
    let mut b = App::new(); b.add_plugins(SimPlugin); b.finish(); b.cleanup();
    save::restore(b.world_mut(), save::snapshot(a.world_mut()));
    for tick in 0..40 {
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0);
        let world = a.world_mut(); let mut q = world.query::<(&GameId, &Unit)>();
        let unit = q.iter(world).find(|(id, _)| id.0 == 9000).unwrap().1;
        assert_eq!(unit.order, ORDER_ATTACK, "home recall erased the expedition order at{tick}");
        assert_eq!(unit.attack_target, enemy_keep);
    }
}

#[test]
fn an_idle_landed_party_keeps_its_objective_when_the_home_island_is_threatened() {
    let (mut a, enemy_keep) = island_expedition(false);
    let mut b = App::new(); b.add_plugins(SimPlugin); b.finish(); b.cleanup();
    save::restore(b.world_mut(), save::snapshot(a.world_mut()));
    for _ in 0..40 {
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0);
    }
    let world = a.world_mut(); let mut q = world.query::<(&GameId, &Unit)>();
    let unit = q.iter(world).find(|(id, _)| id.0 == 9000).unwrap().1;
    assert_eq!(unit.order, ORDER_ATTACK, "the expedition waited for a new home muster");
    assert_eq!(unit.attack_target, enemy_keep);
}

#[test]
fn an_island_invasion_lands_a_pioneer_and_establishes_real_supply() {
    let seed = split_seed(1);
    let mut a = build_on(seed);
    add_ai(&mut a, 1, Faction::Ayyubid, AiDifficulty::Hard);
    cmd(&mut a, PlayerCommand::Join { player_id: 2, name: "Salama".into(), faction: Faction::Crusader, match_id: 1 });
    step(a.world_mut());
    let home = keep_pos_of(&mut a, 1);
    let enemy = keep_pos_of(&mut a, 2);
    let foreign = region_at(seed, enemy.x, enemy.y);
    assert_ne!(region_at(seed, home.x, home.y), foreign);
    let mut b = App::new(); b.add_plugins(SimPlugin); b.finish(); b.cleanup();
    save::restore(b.world_mut(), save::snapshot(a.world_mut()));
    let (mut boarded, mut landed, mut supplied) = (std::collections::BTreeSet::new(), false, false);
    for tick in 0..18000 {
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0, "camp peers diverged at{tick}");
        let world = a.world_mut();
        let mut q = world.query::<(&GameId, &Unit)>();
        let boats: std::collections::BTreeSet<_> = q.iter(world)
            .filter(|(_,u)| unit_def(u.kind).cargo_cap > 0).map(|(id,_)| id.0).collect();
        let mut q = world.query::<(&GameId, &Owner, &Unit, &Pos)>();
        for (id,_,u,p) in q.iter(world).filter(|(_,o,u,_)| o.0 == 1 && u.kind == UnitKind::Peasant) {
            if boats.contains(&u.garrisoned_in) { boarded.insert(id.0); }
            landed |= u.garrisoned_in == 0 && region_at(seed, p.pos.x, p.pos.y) == foreign;
        }
        let mut q = world.query::<(&Owner, &Building, &Pos)>();
        supplied = q.iter(world).any(|(o,b,p)| o.0 == 1 && b.kind == BuildingKind::Storehouse
            && saladin_sim::operational(b.state) && region_at(seed, p.pos.x, p.pos.y) == foreign
            && dist(p.pos, enemy) <= saladin_sim::SUPPLY_RADIUS);
        if supplied { break; }
    }
    assert_eq!(boarded.len(), 1, "one supply camp needs one pioneer, not an exported workforce");
    assert!(landed, "the pioneer never reached the enemy island");
    assert!(supplied, "the pioneer never finished a forward supply camp through Build");
}

#[test]
fn fighting_beside_an_overseas_camp_does_not_trigger_a_home_defense() {
    let (mut a,_) = island_expedition(false);
    let landing = {
        let w=a.world_mut();let mut q=w.query::<(&GameId,&Pos)>();
        q.iter(w).find(|(id,_)|id.0==9000).unwrap().1.pos
    };
    let seed=a.world().resource::<WorldConfig>().seed;
    let camp=(-8..=8).flat_map(|y|(-8..=8).map(move|x|(x,y))).map(|(x,y)|
        V2::new(landing.x+Fx::from_num(x),landing.y+Fx::from_num(y)))
        .find(|p|dist(*p,landing)>Fx::from_num(3) && dist(*p,landing)<Fx::from_num(8)
            && saladin_sim::check_place(seed,BuildingKind::Storehouse,p.x,p.y,|_,_|false,|_,_|true,&[]).is_ok()).unwrap();
    {
        let w=a.world_mut();let mut q=w.query::<(&GameId,&mut Pos)>();
        for(id,mut p)in q.iter_mut(w){if (9100..9103).contains(&id.0){p.pos=landing;}}
    }
    a.world_mut().spawn((GameId(9200),Owner(1),MatchId(1),Pos{pos:camp,facing:ZERO},
        Building::new(BuildingKind::Storehouse,building_def(BuildingKind::Storehouse).max_hp,camp)));
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();
    save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    for tick in 0..40 {
        step(a.world_mut());step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);
        let w=a.world_mut();let mut q=w.query::<(&Player,&Bot)>();
        let bot=q.iter(w).find(|(p,_)|p.player_id==1).unwrap().1;
        assert_eq!(bot.threat_timer,ZERO,"the siege camp called a home emergency at{tick}");
    }
}

#[test]
fn a_fleet_waits_for_its_siege_manifest_before_sailing() {
    let (mut a,seed,keep)=island_invasion_world(2);
    let (_,harbour)=owned_building(&mut a,1,BuildingKind::Harbour).unwrap();
    let berth=berth_of(seed,building_def(BuildingKind::Harbour).footprint,harbour).unwrap();
    let far=(-22..=22).flat_map(|y|(-22..=22).map(move|x|(x,y)))
        .map(|(x,y)|V2::new(keep.x+Fx::from_num(x),keep.y+Fx::from_num(y)))
        .filter(|p|is_passable(seed,p.x.to_num(),p.y.to_num())&&node_reachable(seed,keep,*p))
        .max_by_key(|p|saladin_sim::dist2(*p,berth)).unwrap();
    for id in 9300..9302 {spawn_unit_row(&mut a,id,1,UnitKind::Ram,far,Stance::Aggressive);}
    {let w=a.world_mut();let mut q=w.query::<&mut Bot>();for mut bot in q.iter_mut(w){bot.decision_cd=Fx::from_num(1000);}}
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    let mut sailed=false;
    for tick in 0..2000 {
        step(a.world_mut());step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);
        let w=a.world_mut();let mut q=w.query::<(&GameId,&Owner,&Pos,&Unit)>();
        let boats:Vec<_>=q.iter(w).filter(|(_,o,_,u)|o.0==1&&u.kind==UnitKind::Barge).map(|(id,_,_,_)|id.0).collect();
        if q.iter(w).any(|(_,o,p,u)|o.0==1&&u.kind==UnitKind::Barge&&dist(p.pos,berth)>Fx::from_num(8)) {
            let engines=q.iter(w).filter(|(_,o,_,u)|o.0==1&&u.kind==UnitKind::Ram&&boats.contains(&u.garrisoned_in)).count();
            assert_eq!(engines,2,"fleet departed without its ready siege engines at{tick}");
            sailed=true;break;
        }
    }
    assert!(sailed,"a ready combined force never sailed");
}

fn a_camp_with_landed_soldiers(count:usize)->(App,Vec<u64>,V2,V2){
    let (mut a,seed,_)=island_invasion_world(4);
    let enemy=keep_pos_of(&mut a,2);
    let camp=(-26..=26).flat_map(|y|(-26..=26).map(move|x|(x,y)))
        .map(|(x,y)|V2::new(enemy.x+Fx::from_num(x),enemy.y+Fx::from_num(y)))
        .find(|p|dist(*p,enemy)>Fx::from_num(21)&&dist(*p,enemy)<Fx::from_num(24)
            &&node_reachable(seed,enemy,*p)
            &&check_place(seed,BuildingKind::Storehouse,p.x,p.y,|_,_|false,|_,_|true,&[]).is_ok()).unwrap();
    let camp=saladin_sim::footprint_center(building_def(BuildingKind::Storehouse).footprint,camp.x,camp.y);
    a.world_mut().spawn((GameId(9400),Owner(1),MatchId(1),Pos{pos:camp,facing:ZERO},
        Building::new(BuildingKind::Storehouse,building_def(BuildingKind::Storehouse).max_hp,camp)));
    let mut positions:Vec<_>=(-5..=5).flat_map(|y|(-5..=5).map(move|x|(x,y)))
        .map(|(x,y)|V2::new(camp.x+Fx::from_num(x)+fx!("0.5"),camp.y+Fx::from_num(y)+fx!("0.5")))
        .filter(|p|dist(*p,camp)>Fx::from_num(2)&&is_passable(seed,p.x.to_num(),p.y.to_num())&&node_reachable(seed,camp,*p)).collect();
    positions.sort_by_key(|p|(saladin_sim::dist2(*p,camp),p.x,p.y));
    let ids:Vec<_>=(0..count).map(|i|9500+i as u64).collect();
    for (i,id)in ids.iter().enumerate(){spawn_unit_row(&mut a,*id,1,if i+2>=count{UnitKind::Ram}else{UnitKind::Spearman},positions[i],Stance::Aggressive);}
    {let w=a.world_mut();let mut q=w.query::<&mut Bot>();for mut bot in q.iter_mut(w){bot.decision_cd=Fx::from_num(1000);bot.wave_timer=ZERO;}}
    (a,ids,camp,enemy)
}

#[test]
fn a_partial_landing_musters_at_its_camp_instead_of_charging_the_keep(){
    let(mut a,ids,camp,_)=a_camp_with_landed_soldiers(6);
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    for tick in 0..40{step(a.world_mut());step(b.world_mut());assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);
        let w=a.world_mut();let mut q=w.query::<(&GameId,&Unit,&Pos)>();for(id,u,p)in q.iter(w).filter(|(id,_,_)|ids.contains(&id.0)){
            assert_ne!(u.order,ORDER_ATTACK,"partial wave soldier{} was committed at{tick}",id.0);
            assert!(dist(p.pos,camp)<Fx::from_num(8));
        }
    }
}

fn a_camp_facing_a_fortification()->(App,Vec<u64>,V2){
    let(mut a,ids,camp,enemy)=a_camp_with_landed_soldiers(8);let seed=a.world().resource::<WorldConfig>().seed;
    let tower=(-16..=16).flat_map(|y|(-16..=16).map(move|x|(x,y)))
        .map(|(x,y)|V2::new(camp.x+Fx::from_num(x),camp.y+Fx::from_num(y)))
        .filter(|p|dist(*p,camp)>Fx::from_num(10)&&dist(*p,camp)<Fx::from_num(14)&&dist(*p,enemy)>Fx::from_num(4)
            &&node_reachable(seed,camp,*p)
            &&check_place(seed,BuildingKind::Tower,p.x,p.y,|_,_|false,|_,_|true,&[]).is_ok())
        .min_by_key(|p|saladin_sim::dist2(*p,enemy)).unwrap();
    a.world_mut().spawn((GameId(9600),Owner(2),MatchId(1),Pos{pos:tower,facing:ZERO},
        Building::new(BuildingKind::Watchtower,building_def(BuildingKind::Watchtower).max_hp,tower)));
    (a,ids,tower)
}

#[test]
fn the_landed_escort_and_siege_train_share_a_fortification_objective(){
    let(mut a,ids,_)=a_camp_facing_a_fortification();
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    for _ in 0..20{step(a.world_mut());step(b.world_mut());assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);}
    let w=a.world_mut();let mut q=w.query::<(&GameId,&Unit)>();
    for(id,u)in q.iter(w).filter(|(id,_)|ids.contains(&id.0)){
        assert_eq!(u.attack_target,9600,"unit{} abandoned the shared siege objective",id.0);
        assert_eq!(u.speed,unit_def(UnitKind::Ram).speed,"the escort left its engines behind: id{} {:?}",id.0,u);
    }
}

#[test]
fn a_partly_laden_hull_finishes_when_a_home_raid_closes_the_muster(){
    let(mut a,seed,keep)=island_invasion_world(2);
    let (_,harbour)=owned_building(&mut a,1,BuildingKind::Harbour).unwrap();
    let berth=berth_of(seed,building_def(BuildingKind::Harbour).footprint,harbour).unwrap();
    let occ={let w=a.world_mut();let mut q=w.query::<(&Pos,&Building)>();
        saladin_sim::occupancy_set(&q.iter(w).map(|(p,b)|saladin_sim::Occupant{kind:b.kind,pos:p.pos}).collect::<Vec<_>>(),false)};
    let shore=saladin_sim::nearest_passable_grid(&|x,y|is_passable(seed,x,y)&&!occ.contains(&saladin_sim::tile_key(x,y)),berth.x,berth.y);
    assert!(dist(shore,berth)<=saladin_sim::EMBARK_RANGE);
    {let w=a.world_mut();let mut q=w.query::<(&GameId,&mut Pos)>();for(id,mut p)in q.iter_mut(w){if (9200..9205).contains(&id.0){p.pos=shore;}}}
    let threat=(-20..=20).flat_map(|y|(-20..=20).map(move|x|(x,y)))
        .map(|(x,y)|V2::new(keep.x+Fx::from_num(x),keep.y+Fx::from_num(y)))
        .find(|p|dist(*p,keep)>Fx::from_num(17)&&dist(*p,keep)<Fx::from_num(19)
            &&is_passable(seed,p.x.to_num(),p.y.to_num())&&node_reachable(seed,keep,*p)).unwrap();
    for id in 9700..9703{spawn_unit_row(&mut a,id,2,UnitKind::Knight,threat,Stance::HoldGround);}
    {let w=a.world_mut();let mut q=w.query::<&mut Bot>();for mut bot in q.iter_mut(w){bot.decision_cd=Fx::from_num(1000);}}
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    for app in [&mut a,&mut b]{cmd(app,PlayerCommand::Embark{player_id:1,units:(9200..9205).collect(),boat:9100});}
    for tick in 0..21{step(a.world_mut());step(b.world_mut());assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);
        if tick==0{let w=a.world_mut();let mut q=w.query::<&Unit>();assert_eq!(q.iter(w).filter(|u|u.garrisoned_in==9100).count(),5);}}
    let w=a.world_mut();let mut q=w.query::<(&Player,&Bot)>();
    assert_eq!(q.iter(w).find(|(p,_)|p.player_id==1).unwrap().1.phase,saladin_sim::AiPhase::Defend);
    let mut q=w.query::<(&GameId,&Unit)>();let boat=q.iter(w).find(|(id,_)|id.0==9100).unwrap().1;
    assert!(boat.has_target&&dist(boat.order_target,berth)>Fx::from_num(8),"paid passengers were stranded by a closed muster: {boat:?}");
}

#[test]
fn escorts_suppress_active_repairs_then_return_to_the_siege_objective(){
    let(mut a,ids,tower)=a_camp_facing_a_fortification();
    let seed=a.world().resource::<WorldConfig>().seed;
    {
        let w=a.world_mut();let mut q=w.query::<(bevy_ecs::entity::Entity,&Player)>();
        let enemy=q.iter(w).find(|(_,p)|p.player_id==2).unwrap().0;
        w.entity_mut(enemy).remove::<Bot>();
        let mut q=w.query::<(&GameId,&mut Building)>();
        q.iter_mut(w).find(|(id,_)|id.0==9600).unwrap().1.hp=building_def(BuildingKind::Watchtower).max_hp/2;
    }
    let hand=[(1,0),(-1,0),(0,1),(0,-1)].into_iter().map(|(x,y)|
        V2::new(tower.x+Fx::from_num(x)*fx!("1.5"),tower.y+Fx::from_num(y)*fx!("1.5")))
        .find(|p|is_passable(seed,p.x.to_num(),p.y.to_num())&&node_reachable(seed,tower,*p)).unwrap();
    spawn_unit_row(&mut a,9700,2,UnitKind::Peasant,hand,Stance::HoldGround);
    let enemy_keep=keep_pos_of(&mut a,2);
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    for app in [&mut a,&mut b]{cmd(app,PlayerCommand::Repair{player_id:2,unit:9700,building:9600});}
    for _ in 0..20{step(a.world_mut());step(b.world_mut());assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);}
    {
        let w=a.world_mut();let mut q=w.query::<(&GameId,&Unit)>();
        let repairer=q.iter(w).find(|(id,_)|id.0==9700).unwrap().1;
        assert_eq!(repairer.job_site,9600);assert_eq!(repairer.gather_state,saladin_sim::GatherState::Constructing);
        for(id,u)in q.iter(w).filter(|(id,_)|ids.contains(&id.0)){
            let expected=if u.kind==UnitKind::Ram{9600}else{9700};
            assert_eq!(u.attack_target,expected,"unit{} ignored its role against a repairing fortification",id.0);
        }
    }
    for app in [&mut a,&mut b]{cmd(app,PlayerCommand::Move{player_id:2,unit:9700,target:enemy_keep});}
    for _ in 0..20{step(a.world_mut());step(b.world_mut());assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);}
    let w=a.world_mut();let mut q=w.query::<(&GameId,&Unit)>();
    for(id,u)in q.iter(w).filter(|(id,_)|ids.contains(&id.0)){
        assert_eq!(u.attack_target,9600,"unit{} chased a former repairer away from its engines",id.0);
    }
}

#[test]
fn an_adequate_home_force_clears_a_reachable_threat_instead_of_waiting_forever(){
    let(mut a,enemy_keep)=island_expedition(true);
    let keep=keep_pos_of(&mut a,1);let seed=a.world().resource::<WorldConfig>().seed;
    let start=saladin_sim::nearest_passable_grid(&|x,y|is_passable(seed,x,y),keep.x+Fx::from_num(3),keep.y);
    for id in 9800..9816{spawn_unit_row(&mut a,id,1,UnitKind::Mamluk,start,Stance::Aggressive);}
    {let w=a.world_mut();let mut q=w.query::<&mut Bot>();for mut bot in q.iter_mut(w){bot.decision_cd=Fx::from_num(1000);}}
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    for _ in 0..400{step(a.world_mut());step(b.world_mut());assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);}
    let w=a.world_mut();let mut q=w.query::<(&GameId,&Unit)>();
    let enemies:Vec<_>=q.iter(w).filter(|(id,_)|(9100..9103).contains(&id.0)).map(|(_,u)|u.hp).collect();
    assert!(enemies.len()<3 || enemies.iter().any(|hp|*hp<unit_def(UnitKind::Knight).max_hp),
        "a superior home force never contested the nearby enemy camp");
    let abroad=q.iter(w).find(|(id,_)|id.0==9000).unwrap().1;
    assert_eq!(abroad.order,ORDER_ATTACK);assert_eq!(abroad.attack_target,enemy_keep,"home defense recalled an overseas engine");
}

#[test]
fn resource_resteering_uses_game_ids_instead_of_ecs_row_order(){
    let mut a=build();add_ai(&mut a,1,Faction::Ayyubid,AiDifficulty::Hard);step(a.world_mut());warchest(&mut a,6000);
    let keep=keep_pos_of(&mut a,1);let seed=a.world().resource::<WorldConfig>().seed;
    let food=(-24..=24).flat_map(|y|(-24..=24).map(move|x|(x,y)))
        .map(|(x,y)|V2::new(keep.x+Fx::from_num(x),keep.y+Fx::from_num(y)))
        .find(|p|dist(*p,keep)>Fx::from_num(14)&&is_passable(seed,p.x.to_num(),p.y.to_num())&&node_reachable(seed,keep,*p)).unwrap();
    a.world_mut().spawn((GameId(80000),MatchId(1),Pos{pos:food,facing:ZERO},ResourceNode::deposit(ResourceType::Food,10000)));
    {let w=a.world_mut();let mut q=w.query::<&mut Unit>();for mut u in q.iter_mut(w){if u.kind==UnitKind::Peasant{u.gather_state=saladin_sim::GatherState::ToResource;u.target_node=80000;u.job_site=0;u.has_target=false;u.path.clear();u.path_idx=0;}}
        let mut q=w.query::<&mut Bot>();for mut bot in q.iter_mut(w){bot.decision_cd=Fx::from_num(1000);}}
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    {let w=b.world_mut();let mut q=w.query::<(bevy_ecs::entity::Entity,&GameId,&Owner,&MatchId,&Pos,&Unit)>();
        let rows:Vec<_>=q.iter(w).map(|(e,id,o,m,p,u)|(e,*id,*o,*m,*p,u.clone())).collect();
        for(e,..)in&rows{w.despawn(*e);}
        for(_,id,o,m,p,u)in rows.into_iter().rev(){w.spawn((id,o,m,p,u));}
        w.resource_mut::<GameIndex>().0.clear();
    }
    for tick in 0..80{step(a.world_mut());step(b.world_mut());assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0,
        "equivalent worker rows caused different AI assignments at{tick}");
        if a.world().resource::<Tick>().0==20 {
            let w=a.world_mut();let mut q=w.query::<(&GameId,&ResourceNode)>();
            let wood:std::collections::BTreeSet<_>=q.iter(w).filter(|(_,n)|n.res_type==ResourceType::Wood).map(|(id,_)|id.0).collect();
            let mut q=w.query::<&Unit>();
            assert!(q.iter(w).any(|u|u.kind==UnitKind::Peasant&&u.gather_state==saladin_sim::GatherState::ToResource&&wood.contains(&u.target_node)),
                "re-tasked gatherers kept walking the abandoned resource route");
        }
    }
}

#[test]
fn a_complete_reinforcement_manifest_sails_without_a_sixth_home_soldier(){
    let(mut a,foreign,_,_)=a_camp_with_landed_soldiers(5);
    let seed=a.world().resource::<WorldConfig>().seed;
    let(_,harbour)=owned_building(&mut a,1,BuildingKind::Harbour).unwrap();
    let berth=berth_of(seed,building_def(BuildingKind::Harbour).footprint,harbour).unwrap();
    let occupied={let w=a.world_mut();let mut q=w.query::<(&Pos,&Building)>();
        saladin_sim::occupancy_set(&q.iter(w).map(|(p,b)|saladin_sim::Occupant{kind:b.kind,pos:p.pos}).collect::<Vec<_>>(),false)};
    let shore=saladin_sim::nearest_passable_grid(&|x,y|is_passable(seed,x,y)&&!occupied.contains(&saladin_sim::tile_key(x,y)),berth.x,berth.y);
    {let w=a.world_mut();let mut q=w.query::<(bevy_ecs::entity::Entity,&GameId)>();
        let remove:Vec<_>=q.iter(w).filter(|(_,id)|(9205..9210).contains(&id.0)).map(|(e,_)|e).collect();
        for e in remove {assert!(w.despawn(e));}
        let mut q=w.query::<(&GameId,&mut Pos,&mut Unit)>();
        for(id,mut p,mut u)in q.iter_mut(w){if (9200..9205).contains(&id.0){p.pos=shore;}
            if foreign.contains(&id.0){u.stance=Stance::HoldGround;}}
    }
    let mut b=App::new();b.add_plugins(SimPlugin);b.finish();b.cleanup();save::restore(b.world_mut(),save::snapshot(a.world_mut()));
    for app in [&mut a,&mut b]{cmd(app,PlayerCommand::Embark{player_id:1,units:(9200..9205).collect(),boat:9100});}
    let mut sailed=false;
    for _ in 0..200{step(a.world_mut());step(b.world_mut());assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);
        let w=a.world_mut();let mut q=w.query::<(&GameId,&Pos,&Unit)>();
        let(_,p,_)=q.iter(w).find(|(id,_,_)|id.0==9100).unwrap();
        if dist(p.pos,berth)>Fx::from_num(8){
            assert_eq!(q.iter(w).filter(|(_,_,u)|u.garrisoned_in==9100).count(),5);
            sailed=true;break;
        }
    }
    assert!(sailed,"five ready reinforcements waited for a sixth man already overseas");
}

#[test]
fn a_reserved_siege_passenger_keeps_its_boarding_order_through_fleet_planning() {
    let (mut a, seed, keep) = island_invasion_world(2);
    let (_, harbour) = owned_building(&mut a, 1, BuildingKind::Harbour).unwrap();
    let berth = berth_of(seed, building_def(BuildingKind::Harbour).footprint, harbour).unwrap();
    let far = (-22..=22).flat_map(|y|(-22..=22).map(move|x|(x,y)))
        .map(|(x,y)|V2::new(keep.x+Fx::from_num(x),keep.y+Fx::from_num(y)))
        .filter(|p|is_passable(seed,p.x.to_num(),p.y.to_num())&&node_reachable(seed,keep,*p))
        .max_by_key(|p|saladin_sim::dist2(*p,berth)).unwrap();
    spawn_unit_row(&mut a, 9300, 1, UnitKind::Ram, far, Stance::Aggressive);
    { let w = a.world_mut(); let mut q = w.query::<&mut Bot>();
      for mut bot in q.iter_mut(w) { bot.decision_cd = Fx::from_num(1000); } }
    let mut b = App::new(); b.add_plugins(SimPlugin); b.finish(); b.cleanup();
    save::restore(b.world_mut(), save::snapshot(a.world_mut()));
    for app in [&mut a, &mut b] {
        cmd(app, PlayerCommand::Embark { player_id: 1, units: vec![9300], boat: 9100 });
    }
    let mut approached = false;
    let mut boarded = false;
    for tick in 0..2000 {
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0);
        let w = a.world_mut();
        let mut q = w.query::<(&GameId, &Unit, Option<&EnterTarget>)>();
        let (_, ram, entry) = q.iter(w).find(|(id,_,_)|id.0 == 9300).unwrap();
        if ram.garrisoned_in != 0 {
            assert_eq!(ram.garrisoned_in, 9100);
            boarded = true;
            break;
        }
        assert_eq!(entry.map(|e|e.host), Some(9100), "fleet stole its reserved siege passenger at{tick}");
        approached = true;
    }
    assert!(approached && boarded, "the reserved ram never completed its approach and boarding");
}

#[test]
fn a_home_sortie_retries_idle_members_whose_route_did_not_attach() {
    let (mut a, enemy_keep) = island_expedition(true);
    let keep = keep_pos_of(&mut a, 1);
    let seed = a.world().resource::<WorldConfig>().seed;
    let target = {
        let w = a.world_mut(); let mut q = w.query::<(&GameId, &Pos)>();
        q.iter(w).find(|(id,_)|id.0 == 9100).unwrap().1.pos
    };
    let start = saladin_sim::nearest_passable_grid(&|x,y|is_passable(seed,x,y), keep.x + Fx::from_num(3), keep.y);
    for id in 9800..9816 { spawn_unit_row(&mut a,id,1,UnitKind::Mamluk,start,Stance::Defensive); }
    {
        let w = a.world_mut(); let mut q = w.query::<(&GameId,&mut Unit)>();
        for (_, mut u) in q.iter_mut(w).filter(|(id,_)|(9800..9816).contains(&id.0)) {
            u.order = ORDER_MOVE; u.order_target = target; u.has_target = false; u.path.clear();
        }
        let mut q = w.query::<&mut Bot>();
        for mut bot in q.iter_mut(w) { bot.decision_cd = Fx::from_num(1000); }
    }
    let mut b = App::new(); b.add_plugins(SimPlugin); b.finish(); b.cleanup();
    save::restore(b.world_mut(), save::snapshot(a.world_mut()));
    for _ in 0..400 {
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);
    }
    let w = a.world_mut(); let mut q = w.query::<(&GameId,&Unit)>();
    let enemies: Vec<_> = q.iter(w).filter(|(id,_)|(9100..9103).contains(&id.0)).map(|(_,u)|u.hp).collect();
    assert!(enemies.len() < 3 || enemies.iter().any(|hp|*hp < unit_def(UnitKind::Knight).max_hp),
        "an old Move label prevented idle defenders from retrying their failed sortie");
    let abroad = q.iter(w).find(|(id,_)|id.0 == 9000).unwrap().1;
    assert_eq!(abroad.order, ORDER_ATTACK);
    assert_eq!(abroad.attack_target, enemy_keep);
}

#[test]
fn a_first_lift_houses_and_trains_capacity_for_its_assault_cohort() {
    let (mut a, seed, keep) = island_invasion_world(4);
    let enemy_keep = keep_pos_of(&mut a, 2);
    let (_, harbour) = owned_building(&mut a, 1, BuildingKind::Harbour).unwrap();
    let berth = berth_of(seed, building_def(BuildingKind::Harbour).footprint, harbour).unwrap();
    let shore = saladin_sim::nearest_passable_grid(&|x,y|is_passable(seed,x,y), berth.x, berth.y);
    for id in 9300..9308 {
        spawn_unit_row(&mut a, id, 1, if id < 9302 { UnitKind::Ram } else { UnitKind::Spearman }, shore, Stance::Defensive);
    }
    let enemy_post = saladin_sim::nearest_passable_grid(&|x,y|is_passable(seed,x,y), enemy_keep.x + Fx::from_num(4), enemy_keep.y);
    for id in 9400..9420 { spawn_unit_row(&mut a,id,2,UnitKind::Knight,enemy_post,Stance::HoldGround); }
    {
        let w = a.world_mut();
        let mut q = w.query::<(bevy_ecs::entity::Entity,&Player)>();
        let enemy = q.iter(w).find(|(_,p)|p.player_id == 2).unwrap().0;
        w.entity_mut(enemy).remove::<Bot>();
        let mut q = w.query::<(&GameId,&mut Pos,&mut Unit)>();
        for (_,mut pos,mut u) in q.iter_mut(w).filter(|(id,_,_)|(9200..9210).contains(&id.0)) {
            pos.pos = shore; u.home = shore; u.anchor = shore;
        }
        let mut q = w.query::<&mut Bot>();
        for mut bot in q.iter_mut(w) { bot.decision_cd = Fx::from_num(1000); }
    }
    let profile = saladin_sim::ai_profile(AiDifficulty::Hard);
    let mut b = App::new(); b.add_plugins(SimPlugin); b.finish(); b.cleanup();
    save::restore(b.world_mut(), save::snapshot(a.world_mut()));
    let mut sailed = false;
    let mut housed = false;
    for tick in 0..18000 {
        if tick == 200 {
            for app in [&mut a,&mut b] { let w = app.world_mut(); let mut q = w.query::<&mut Bot>();
                for mut bot in q.iter_mut(w) { bot.decision_cd = ZERO; } }
        }
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0,b.world().resource::<StateHash>().0);
        let w = a.world_mut();
        let mut q = w.query::<(&Owner,&Building)>();
        housed |= q.iter(w).any(|(o,b)|o.0 == 1 && b.kind == BuildingKind::House && operational(b.state));
        let cap: i32 = q.iter(w).filter(|(o,b)|o.0 == 1 && operational(b.state))
            .map(|(_,b)|building_def(b.kind).pop).sum();
        let mut q = w.query::<(&GameId,&Owner,&Pos,&Unit)>();
        let boats: std::collections::BTreeSet<_> = q.iter(w).filter(|(_,o,_,u)|o.0 == 1 && u.kind == UnitKind::Barge)
            .map(|(id,_,_,_)|id.0).collect();
        if q.iter(w).any(|(_,o,p,u)|o.0 == 1 && u.kind == UnitKind::Barge && dist(p.pos,berth) > Fx::from_num(8)) {
            let mut loaded = saladin_sim::EMPTY_CENSUS;
            let mut enemy = saladin_sim::EMPTY_CENSUS;
            let mut combatants = 0;
            for (_,o,_,u) in q.iter(w) {
                if o.0 == 1 && boats.contains(&u.garrisoned_in) {
                    loaded[u.kind as usize] += 1;
                    combatants += i32::from(unit_def(u.kind).attack > 0);
                } else if o.0 == 2 && unit_def(u.kind).attack > 0 { enemy[u.kind as usize] += 1; }
            }
            assert!(combatants >= profile.wave_size * 2 || saladin_sim::should_assault(&loaded,&enemy,0,profile.advantage_margin_pct),
                "the first lift split a strong total army into {combatants} insufficient passengers at{tick}");
            assert!(housed, "the expanded fleet bypassed legal housing");
            assert!(boats.len() > profile.barge_target as usize, "no additional lift was actually trained");
            let pop: i32 = q.iter(w).filter(|(_,o,_,_)|o.0 == 1).map(|(_,_,_,u)|unit_def(u.kind).pop_cost).sum();
            assert!(pop <= cap, "the new lift exceeded its actual housing");
            eprintln!("first lift: tick{tick}, {} barges, {combatants} combatants aboard, population{pop}/{cap}",boats.len());
            sailed = true; break;
        }
    }
    assert!(sailed, "housing and production never supported the required first lift from {keep:?}");
}
