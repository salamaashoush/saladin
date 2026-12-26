//! A saved match whose towns, castles and armies were made by bots and by nobody
//! else, for looking at what they build.
//!
//!     cargo run --release -p saladin-protocol --example realms_save -- out.bin [seed] [minutes]

use bevy_app::App;
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::*;
use saladin_sim::map::GameMap;
use saladin_sim::{Difficulty, Faction, MapSpec, Persona, Rules, Theatre};
use std::sync::Arc;

const LORDS: [(&str, Faction, Persona); 4] = [
    ("Salama", Faction::Ayyubid, Persona::Steward),
    ("Castellan", Faction::Crusader, Persona::Steward),
    ("Marshal", Faction::Ayyubid, Persona::Zealot),
    ("Seneschal", Faction::Crusader, Persona::Besieger),
];

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file to write");
    let mut number = |or: u64| args.next().map_or(or, |v| v.parse().expect("a number"));
    let (seed, minutes) = (number(4), number(18));
    let spec = MapSpec { seed, theatre: Theatre::default(), players: LORDS.len() as u8 };
    let seats = (1..)
        .zip(LORDS)
        .map(|(player, (name, faction, persona))| SeatSetup {
            player,
            name: name.into(),
            faction,
            team: player as u8 - 1,
            control: if player == 1 { Control::Human } else { Control::Bot { difficulty: Difficulty::Hard, persona } },
        })
        .collect();
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app.insert_resource(Map(Arc::new(GameMap::generate(spec))));
    let begin = C::Begin(MatchSetup { map: spec, rules: Rules::ALL.without(Rules::FOG), seats });
    app.world_mut().resource_mut::<CommandQueue>().0.push((0, begin));
    step(app.world_mut());
    // A saved match needs somebody to come back to it; his deputies do the rest.
    let all = Deputies { town: true, muster: true, battle: true, watch: true };
    app.world_mut().resource_mut::<CommandQueue>().0.push((1, C::Delegate(all)));
    for _ in 0..minutes * 60 * TICKS_PER_SECOND {
        step(app.world_mut());
    }
    std::fs::write(&path, save::save(app.world_mut())).expect("the file can be written");
    let keeps: Vec<[i32; 2]> = app.world().resource::<Map>().seats().iter().map(|s| [s.keep.tx, s.keep.ty]).collect();
    println!("{}", serde_json::json!({ "seed": seed, "tick": app.world().resource::<Tick>().0, "keeps": keeps }));
}
