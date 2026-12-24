use bevy_app::App;
use saladin_protocol::*;
use saladin_sim::{Difficulty, Faction, GameMap, MapSpec, Persona, Rules, Theatre};

fn setup(seed: u64) -> MatchSetup {
    let seat = |player, faction, team, control| SeatSetup { player, name: "Salama".into(), faction, team, control };
    MatchSetup {
        map: MapSpec { seed, theatre: Theatre::Outremer, players: 2 },
        rules: Rules::default(),
        seats: vec![
            seat(1, Faction::Ayyubid, 0, Control::Human),
            seat(2, Faction::Crusader, 1, Control::Bot { difficulty: Difficulty::Normal, persona: Persona::Steward }),
        ],
    }
}

fn play(app: &mut App, seed: u64, ticks: usize) -> Vec<u64> {
    app.world_mut().resource_mut::<CommandQueue>().0.push((0, PlayerCommand::Begin(setup(seed))));
    (0..ticks)
        .map(|_| {
            step(app.world_mut());
            app.world().resource::<StateHash>().0
        })
        .collect()
}

#[test]
fn the_second_match_in_a_world_owes_nothing_to_the_first() {
    let fresh = || {
        let mut app = App::new();
        app.add_plugins(SimPlugin);
        app
    };
    let alone = play(&mut fresh(), 3, 200);
    let mut app = fresh();
    play(&mut app, 4, 200);
    clear(app.world_mut());
    assert!(app.world().get_resource::<Map>().is_none());
    assert_eq!(play(&mut app, 3, 200), alone);
}

#[test]
fn a_save_loaded_over_another_match_goes_on_as_it_would_have() {
    let fresh = || {
        let mut app = App::new();
        app.add_plugins(SimPlugin);
        app
    };
    let on = |app: &mut App| -> Vec<u64> {
        (0..200)
            .map(|_| {
                step(app.world_mut());
                app.world().resource::<StateHash>().0
            })
            .collect()
    };
    let mut first = fresh();
    play(&mut first, 3, 1);
    let kept = save::save(first.world_mut());
    let alone = on(&mut first);
    let mut other = fresh();
    play(&mut other, 4, 200);
    let loaded = save::Loaded::read(&kept).unwrap();
    let map = std::sync::Arc::new(GameMap::generate(loaded.map()));
    loaded.restore(other.world_mut(), map).unwrap();
    assert_eq!(on(&mut other), alone);
}
