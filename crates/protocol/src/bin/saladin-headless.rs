//! The sim with no window: `bevy_app` + `bevy_ecs`, a seeded world, and a
//! devctl socket. This is what an agent or CI drives; the client with a window
//! exists for screenshots.
//!
//! Time is SCRIPTED. The match sits still until a `{"step": N}` request grants
//! ticks, so a test asserts on a tick number rather than on a sleep. `--free`
//! runs it flat out instead, for a soak or a bot-vs-bot sweep.

use bevy_app::prelude::*;
use saladin_protocol::{
    Control, LockstepDriver, MatchSetup, MemTransport, PlayerCommand, Replay, SeatSetup, SimPlugin,
    devctl, local_relay,
};
use saladin_sim::{Difficulty, Faction, MapSpec, Persona, Rules, Theatre};

const USAGE: &str = "\
saladin-headless: the deterministic sim over a devctl socket

  --port <n>          devctl port (default: $SALADIN_DEVCTL, else 7777)
  --seed <n>          map seed (default 1)
  --theatre <name>    Outremer | Orontes | Taurus | Isles (default Outremer)
  --bots <n>          bot opponents, each on its own team up to four (default 1)
  --difficulty <name> Easy | Normal | Hard (default Normal)
  --faction <name>    Ayyubid | Crusader for the scripted player (default Ayyubid)
  --replay <file>     write a replay of the match here after every step
  --free              run flat out instead of waiting for {\"step\": N}
  --help

Time is scripted by default: nothing moves until a step request grants ticks.";

struct Args {
    port: u16,
    seed: u64,
    theatre: Theatre,
    bots: usize,
    difficulty: Difficulty,
    faction: Faction,
    replay: Option<String>,
    free: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        port: std::env::var(devctl::PORT_ENV)
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(7777),
        seed: 1,
        theatre: Theatre::Outremer,
        bots: 1,
        difficulty: Difficulty::Normal,
        faction: Faction::Ayyubid,
        replay: None,
        free: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--free" => a.free = true,
            "--port" => a.port = value()?.parse().map_err(|_| "--port takes a port".to_string())?,
            "--seed" => a.seed = value()?.parse().map_err(|_| "--seed takes a number".to_string())?,
            "--theatre" => a.theatre = named(value()?, Theatre::ALL)?,
            "--replay" => a.replay = Some(value()?),
            "--bots" => {
                a.bots = value()?.parse().map_err(|_| "--bots takes a count".to_string())?;
                if a.bots >= saladin_sim::MAX_PLAYERS {
                    return Err(format!("--bots takes at most {}", saladin_sim::MAX_PLAYERS - 1));
                }
            }
            "--difficulty" => a.difficulty = named(value()?, Difficulty::ALL)?,
            "--faction" => a.faction = named(value()?, Faction::ALL)?,
            other => return Err(format!("unknown flag: {other}")),
        }
    }
    Ok(a)
}

fn named<T: Copy + std::fmt::Debug>(name: String, all: &[T]) -> Result<T, String> {
    let is = |t: &&T| format!("{t:?}").eq_ignore_ascii_case(&name);
    all.iter().find(is).copied().ok_or_else(|| format!("unknown name: {name} (one of {all:?})"))
}

/// Ticks a free-running loop takes between socket services. One tick per
/// `app.update()` would pay the whole Main schedule per 50 ms of game time.
const FREE_CHUNK: u64 = 64;

/// The scripted player.
const YOU: u64 = 1;

fn rival(f: Faction) -> Faction {
    match f {
        Faction::Ayyubid => Faction::Crusader,
        Faction::Crusader => Faction::Ayyubid,
    }
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };

    let mut app = App::new();
    app.add_plugins(SimPlugin);
    let port = match devctl::attach(&mut app, args.port) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("cannot listen on 127.0.0.1:{}: {e}", args.port);
            std::process::exit(1);
        }
    };
    app.finish();
    app.cleanup();

    let map = MapSpec { seed: args.seed, theatre: args.theatre, players: args.bots as u8 + 1 };
    let seats = (0..=args.bots as u64)
        .map(|i| SeatSetup {
            player: YOU + i,
            name: if i == 0 { "Script".into() } else { format!("Bot {i}") },
            faction: if i % 2 == 0 { args.faction } else { rival(args.faction) },
            team: (i % u64::from(saladin_sim::MAX_TEAMS)) as u8,
            control: if i == 0 {
                Control::Human
            } else {
                let persona = Persona::ALL[(i as usize - 1) % Persona::ALL.len()];
                Control::Bot { difficulty: args.difficulty, persona }
            },
        })
        .collect();
    let begin = PlayerCommand::Begin(MatchSetup { map, rules: Rules::default(), seats });

    // The relay is in this process, but the lockstep path is still the only way
    // a command reaches the world.
    let mut driver = LockstepDriver::new(YOU, 1);
    let mut transport = MemTransport::new(local_relay(&[YOU], Some(begin)), YOU);
    if args.replay.is_some() {
        driver.record(Replay::new(map));
    }

    println!(
        "saladin-headless: {:?} seed {}, {} bots, devctl on 127.0.0.1:{port}{}",
        args.theatre,
        args.seed,
        args.bots,
        if args.free { ", free-running" } else { ", waiting for step requests" }
    );

    loop {
        app.world_mut().insert_resource(devctl::DevctlLink {
            submit_tick: driver.submission_tick(),
            may_step: true,
            renders: false,
        });
        app.update();
        for cmd in devctl::take_outbox(app.world_mut()) {
            driver.push(cmd);
        }

        let jobs = devctl::take_steps(app.world_mut());
        let granted: u64 = jobs.iter().map(|j| j.ticks).sum();
        let mut run = |driver: &mut LockstepDriver, app: &mut App, n: u64| {
            for _ in 0..n {
                if !driver.advance(app.world_mut(), &mut transport) {
                    break;
                }
                // the sim clears the refusals every tick, so a run of
                // 600 would leave a script only the last tick's to read
                devctl::capture_feedback(app.world_mut());
            }
        };
        run(&mut driver, &mut app, granted);
        // answered on the ticks it asked for, before any free-running resumes
        if granted > 0
            && let (Some(file), Some(replay)) = (&args.replay, driver.recording())
            && let Err(e) = std::fs::write(file, replay.encode())
        {
            eprintln!("cannot write {file}: {e}");
        }
        for job in jobs {
            devctl::finish_step(app.world(), job);
        }
        if args.free {
            run(&mut driver, &mut app, FREE_CHUNK);
        } else if granted == 0 {
            // A stepped runner is idle nearly all the time; without this it
            // burns a core polling its own socket.
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}
