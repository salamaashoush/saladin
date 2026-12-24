use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::{AiDifficulty, Faction};

fn peer() -> App {
    let mut app = App::new(); app.add_plugins(SimPlugin); app.finish(); app.cleanup();
    app.world_mut().resource_mut::<CommandQueue>().0.extend([
        PlayerCommand::Join { player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1 },
        PlayerCommand::AddAi { player_id: 1000, host: 1, difficulty: AiDifficulty::Hard, faction: Faction::Crusader, match_id: 1 },
    ]);
    app
}

#[test]
fn repeated_identity_commands_do_not_refound_players_or_reset_bots() {
    let (mut a, mut b) = (peer(), peer());
    for tick in 0..200 {
        if tick == 21 {
            a.world_mut().resource_mut::<CommandQueue>().0.extend([
                PlayerCommand::Join { player_id: 1, name: "Salama".into(), faction: Faction::Crusader, match_id: 2 },
                PlayerCommand::AddAi { player_id: 1000, host: 2, difficulty: AiDifficulty::Easy, faction: Faction::Ayyubid, match_id: 2 },
                PlayerCommand::AddAi { player_id: 1, host: 2, difficulty: AiDifficulty::Easy, faction: Faction::Crusader, match_id: 1 },
                PlayerCommand::Join { player_id: 1000, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1 },
            ]);
        }
        step(a.world_mut()); step(b.world_mut());
        assert_eq!(a.world().resource::<StateHash>().0, b.world().resource::<StateHash>().0,
            "an identity command mutated an existing player at tick{tick}");
    }
    let world = a.world_mut();
    assert_eq!(world.query::<&Player>().iter(world).count(), 2);
    assert_eq!(world.query::<&Bot>().iter(world).count(), 1);
}
