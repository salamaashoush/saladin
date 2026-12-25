//! Hunts for desyncs in whole matches between bots. A second machine takes the
//! match up from a save every so often, as a player who comes back would, and
//! has to agree with the first after every tick.
//!
//! ```text
//! cargo run --release -p saladin-protocol --example twins -- [seeds] [minutes] [seconds between saves]
//! ```
//! Exits nonzero when any pair parted, and names the rows they parted in.

use bevy_app::App;
use saladin_protocol::rows::digests;
use saladin_protocol::save::{Loaded, save};
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

fn hash(app: &App) -> u64 {
    app.world().resource::<StateHash>().0
}

fn twin(of: &mut App) -> Result<App, String> {
    let bytes = save(of.world_mut());
    let map = of.world().resource::<Map>().0.clone();
    let mut b = App::new();
    b.add_plugins(SimPlugin);
    b.insert_resource(Map(map.clone()));
    Loaded::read(&bytes).and_then(|l| l.restore(b.world_mut(), map)).map_err(|e| format!("no way back in: {e:?}"))?;
    Ok(b)
}

fn apart(a: &mut App, b: &mut App) -> String {
    let (x, y) = (digests(a.world_mut()), digests(b.world_mut()));
    x.iter().zip(&y).filter(|(p, q)| p != q).map(|(p, _)| p.0).collect::<Vec<_>>().join(", ")
}

fn play(seed: u64, minutes: u64, every: u64) -> Result<String, String> {
    let theatre = Theatre::from_u8((seed % 4) as u8).expect("four theatres");
    let players = 2 + (seed / 4 % 3) as u8;
    let map = GameMap::generate(MapSpec { seed, theatre, players });
    let seats = (1..=u64::from(players))
        .map(|p| SeatSetup {
            player: p,
            name: format!("Salama {p}"),
            faction: if (p + seed) % 2 == 0 { Faction::Crusader } else { Faction::Ayyubid },
            team: p as u8 - 1,
            control: Control::Bot { difficulty: Difficulty::Hard, persona: Persona::ALL[(seed + p) as usize % Persona::ALL.len()] },
        })
        .collect();
    let mut a = App::new();
    a.add_plugins(SimPlugin);
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats };
    a.insert_resource(Map(Arc::new(map)));
    a.world_mut().resource_mut::<CommandQueue>().0.push((0, PlayerCommand::Begin(setup)));
    step(a.world_mut());
    let mut b = twin(&mut a)?;
    let mut saves = 1;
    for t in 1..minutes * 60 * TICKS_PER_SECOND {
        let clock = format!("{:02}:{:02}.{:02}", t / 1200, t / 20 % 60, t % 20);
        step(a.world_mut());
        step(b.world_mut());
        if hash(&a) != hash(&b) {
            let since = t % every;
            let orders = [&a, &b].map(|w| format!("{:?}", w.world().resource::<BotOrders>().0));
            return Err(format!("parted at {clock}, {since} ticks after a save, in {}\n  {}", apart(&mut a, &mut b), orders.join("\n  ")));
        }
        if t % every == 0 {
            b = twin(&mut a).map_err(|e| format!("{clock} {e}"))?;
            saves += 1;
        }
        if a.world().resource::<Match>().phase == Phase::Over {
            return Ok(format!("over at {clock}, {saves} saves"));
        }
    }
    Ok(format!("still going, {saves} saves"))
}

fn main() {
    let mut args = std::env::args().skip(1).map(|v| v.parse::<u64>().expect("a number"));
    let (seeds, minutes) = (args.next().unwrap_or(12), args.next().unwrap_or(40));
    let every = args.next().unwrap_or(97) * TICKS_PER_SECOND + 7;
    let next = std::sync::atomic::AtomicU64::new(0);
    let failed = std::sync::atomic::AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..seeds.min(12) {
            s.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if seed >= seeds {
                        return;
                    }
                    match play(seed, minutes, every) {
                        Ok(how) => println!("seed {seed}: agreed, {how}"),
                        Err(why) => {
                            failed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            println!("seed {seed}: FAILED, {why}");
                        }
                    }
                }
            });
        }
    });
    std::process::exit(i32::from(failed.into_inner() > 0));
}
