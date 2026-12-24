use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::{Faction, UnitKind};
use std::collections::BTreeMap;

#[test]
fn orders_issued_while_waiting_for_a_peer_are_not_lost_or_duplicated() {
    let mut a = App::new();
    let mut b = App::new();
    a.add_plugins(SimPlugin);
    b.add_plugins(SimPlugin);
    let relay = shared_relay(vec![1, 2]);
    let mut ta = MemTransport::new(relay.clone());
    let mut tb = MemTransport::new(relay);
    let mut da = LockstepDriver::new(1, 2);
    let mut db = LockstepDriver::new(2, 2);
    da.push(PlayerCommand::Join { player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1 });
    db.push(PlayerCommand::Join { player_id: 2, name: "Opponent".into(), faction: Faction::Crusader, match_id: 1 });
    assert!(!da.advance(a.world_mut(), &mut ta));
    da.push(PlayerCommand::Train { player_id: 1, kind: UnitKind::Peasant });
    assert!(!da.advance(a.world_mut(), &mut ta));
    da.push(PlayerCommand::Train { player_id: 1, kind: UnitKind::Peasant });
    for _ in 0..8 { assert!(!da.advance(a.world_mut(), &mut ta)); }
    let mut hashes_a = BTreeMap::new();
    let mut hashes_b = BTreeMap::new();
    for _ in 0..1600 {
        if da.tick < 600 && da.advance(a.world_mut(), &mut ta) {
            hashes_a.insert(da.tick, a.world().resource::<StateHash>().0);
        }
        if db.tick < 600 && db.advance(b.world_mut(), &mut tb) {
            hashes_b.insert(db.tick, b.world().resource::<StateHash>().0);
        }
    }
    assert_eq!((da.tick, db.tick), (600, 600));
    assert_eq!(hashes_a.len(), 600);
    assert_eq!(hashes_a, hashes_b, "every simulation tick must agree");
    assert_eq!(a.world().resource::<MatchStats>().0[&1].trained, 2,
        "both commands entered during the stall must reach the training queue exactly once");
}
