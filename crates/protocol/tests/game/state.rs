//! What a match is made of: every fact is hashed, saved and played back.

use bevy_ecs::prelude::*;
use crate::common::*;
use saladin_protocol::rows::{Rows, digests};
use saladin_protocol::save::{Loaded, SaveError, save};
use saladin_protocol::*;
use saladin_sim::*;

/// A match with something of most kinds in it.
fn busy() -> bevy_app::App {
    let mut app = field();
    for p in [1, 2] {
        get_mut::<Treasury>(app.world_mut(), p).unwrap().0 = Goods([500; 9]);
        let near = if p == 1 { 14 } else { 40 };
        for (kind, x, y) in [
            (BuildingKind::Barracks, near, near),
            (BuildingKind::Smithy, near, near - 5),
            (BuildingKind::Gatehouse, near + 5, near),
            (BuildingKind::Farm, near - 5, near + 5),
        ] {
            setup::raise_piece(app.world_mut(), p, kind, Tile::new(x, y), 0, 1);
        }
        let id = companies(&mut app, p)[0];
        give(&mut app, p, PlayerCommand::Split { company: id, men: 4 });
        give(&mut app, p, march(vec![id], 30, 30));
        give(&mut app, p, PlayerCommand::Build { kind: BuildingKind::House, at: Tile::new(near + 1, near + 9), facing: 0 });
        give(&mut app, p, PlayerCommand::Prioritise { building: 1, first: true });
    }
    let bot = app.world_mut().query::<(Entity, &Realm)>().iter(app.world()).next().unwrap().0;
    app.world_mut().entity_mut(bot).insert(Mind::default());
    tick(&mut app, 40);
    app
}

#[test]
fn everything_on_a_sim_entity_is_a_row_or_derived_from_one() {
    let mut app = busy();
    let w = app.world_mut();
    let rows = w.resource::<Rows>().clone();
    let mut known: Vec<_> = rows.0.iter().filter_map(|r| (r.component)(w)).collect();
    known.extend([w.component_id::<GameId>(), w.component_id::<InCompany>(), w.component_id::<Men>()].into_iter().flatten());
    for e in w.query_filtered::<Entity, With<GameId>>().iter(w) {
        for c in w.entity(e).archetype().components() {
            let name = w.components().get_name(*c);
            assert!(known.contains(c), "{name:?} is neither saved nor hashed");
        }
    }
}

#[test]
fn a_change_to_any_row_changes_the_hash_and_names_the_row() {
    let mut app = busy();
    let w = app.world_mut();
    let before = digests(w);
    let changed = |w: &mut World| -> Vec<&str> {
        let now = digests(w);
        before.iter().zip(&now).filter(|(a, b)| a != b).map(|(a, _)| a.0).collect()
    };
    assert_eq!(changed(w), Vec::<&str>::new(), "hashing twice disagrees");
    let man = w.query_filtered::<&GameId, With<Soldier>>().iter(w).map(|i| i.0).min().unwrap();
    get_mut::<Soldier>(w, man).unwrap().cooldown += 1;
    assert_eq!(changed(w), ["Soldier"]);
    get_mut::<Soldier>(w, man).unwrap().cooldown -= 1;
    assert_eq!(changed(w), Vec::<&str>::new());
    get_mut::<Body>(w, man).unwrap().pos.x += Fx::DELTA;
    assert_eq!(changed(w), ["Body"], "the smallest step a man can take went unseen");
    get_mut::<Body>(w, man).unwrap().pos.x -= Fx::DELTA;
    w.resource_mut::<SimRng>().0.next_u32();
    assert_eq!(changed(w), ["SimRng"]);
}

#[test]
fn a_loaded_match_goes_on_exactly_as_the_saved_one() {
    let mut a = busy();
    let bytes = save(a.world_mut());
    let map = a.world().resource::<Map>().0.clone();
    let mut b = app();
    Loaded::read(&bytes).unwrap().restore(b.world_mut(), map.clone()).unwrap();
    assert_eq!(digests(a.world_mut()), digests(b.world_mut()));
    assert_eq!(save(b.world_mut()), bytes, "saving again gives another file");
    for t in 0..300 {
        for app in [&mut a, &mut b] {
            if t == 50 {
                let ids = companies(app, 2);
                give(app, 2, march(ids, 12, 40));
                give(app, 1, PlayerCommand::Levy { count: 4 });
            }
            tick(app, 1);
        }
        assert_eq!(hash(&a), hash(&b), "parted {t} ticks after loading: {:?} {:?}", digests(a.world_mut()), digests(b.world_mut()));
    }
    // Into a world that already holds a match, too.
    Loaded::read(&bytes).unwrap().restore(b.world_mut(), map).unwrap();
    assert_eq!(save(b.world_mut()), bytes);
}

#[test]
fn a_file_that_cannot_be_trusted_is_refused_and_changes_nothing() {
    let mut a = busy();
    let bytes = save(a.world_mut());
    let read = |b: &[u8]| Loaded::read(b).err();
    assert_eq!(read(b"hello there"), Some(SaveError::NotASave));
    let mut old = bytes.clone();
    old[4] = 13;
    assert_eq!(read(&old), Some(SaveError::Version(13)));
    assert_eq!(read(&bytes[..bytes.len() / 2]), Some(SaveError::Damaged));
    let other = std::sync::Arc::new(GameMap::from_ascii("1..\n...\n..2"));
    let before = hash(&a);
    let said = Loaded::read(&bytes).unwrap().restore(a.world_mut(), other);
    assert_eq!(said, Err(SaveError::Ground));
    tick(&mut a, 0);
    assert_eq!((hash(&a), save(a.world_mut())), (before, bytes));
}

#[test]
fn a_replay_plays_back_as_it_was_played_and_notices_when_it_does_not() {
    let ground = GameMap::from_ascii(&format!("1{}\n{}2", ".".repeat(39), format!("{}\n", ".".repeat(40)).repeat(38) + &".".repeat(39)));
    let map = std::sync::Arc::new(ground);
    let begin = PlayerCommand::Begin(MatchSetup { map: map.spec(), rules: Rules::ALL, seats: vec![seat(1, 0), seat(2, 1)] });
    let mut a = app();
    a.insert_resource(Map(map.clone()));
    let mut driver = LockstepDriver::new(1, 2);
    let mut transport = MemTransport::new(local_relay(&[1], Some(begin)), 1);
    driver.record(Replay::new(map.spec()));
    for t in 0..200 {
        if t == 30 {
            let ids = companies(&mut a, 1);
            driver.push(march(ids, 20, 20));
        }
        assert!(driver.advance(a.world_mut(), &mut transport));
    }
    let replay = Replay::decode(&driver.recording().unwrap().encode()).unwrap();
    assert_eq!(replay.ticks, 200);
    for (meddle, faithful) in [(false, true), (true, false)] {
        let mut b = app();
        b.insert_resource(Map(map.clone()));
        let agreed = (0..replay.ticks).all(|t| {
            if meddle && t == 100 {
                get_mut::<Treasury>(b.world_mut(), 1).unwrap().0.add(Good::Gold, 1);
            }
            replay.play(b.world_mut(), t)
        });
        assert_eq!(agreed, faithful);
        assert_eq!(hash(&a) == hash(&b), faithful);
    }
}

#[test]
fn a_recording_of_a_loaded_match_starts_from_its_save() {
    let mut a = busy();
    let bytes = save(a.world_mut());
    let map = a.world().resource::<Map>().0.clone();
    let mut driver = LockstepDriver::new(1, 2);
    let mut transport = MemTransport::new(local_relay(&[1], None), 1);
    driver.record(Replay::after(bytes, 0).unwrap());
    for t in 0..120 {
        if t == 40 {
            driver.push(PlayerCommand::Levy { count: 4 });
        }
        assert!(driver.advance(a.world_mut(), &mut transport));
    }
    let replay = Replay::decode(&driver.recording().unwrap().encode()).unwrap();
    assert_eq!(replay.length, a.world().resource::<Tick>().0);
    let mut b = app();
    replay.open(b.world_mut(), map).unwrap();
    assert!((replay.first..replay.ticks).all(|t| replay.play(b.world_mut(), t)));
    assert_eq!(hash(&a), hash(&b));
}
