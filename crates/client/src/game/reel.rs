//! Plays a recorded match. It can be hurried, stopped and wound back: a save
//! is taken along the way now and then, and going back starts from the last
//! one before the wanted moment.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use saladin_bridge::{Act, LocalPlayer, Notice};
use saladin_interface::action::PlaybackAsk;
use saladin_interface::state::{Happened, Playback, PlaybackRequest};
use saladin_protocol::save::Loaded;
use saladin_protocol::{Building, Chronicle, GameId, Owner, Realm, Refusals, Replay, TICKS_PER_SECOND, Tick};
use saladin_sim::{BuildingKind, GameMap};

use super::session::TICK;
use super::{Happenings, Pace, shell};

/// Match time between two saves along the way.
const MARK_EVERY: u64 = 60 * TICKS_PER_SECOND;
/// Time one frame may spend on hurrying ahead.
const HURRY: Duration = Duration::from_millis(30);
/// The same while playing at the asked speed.
const BUDGET: Duration = Duration::from_millis(14);

struct Mark {
    at: u64,
    clock: u64,
    save: Vec<u8>,
}

#[derive(Resource)]
pub struct Reel {
    replay: Replay,
    map: Arc<GameMap>,
    /// The recorded tick to play next.
    at: u64,
    marks: Vec<Mark>,
    owed: Duration,
    /// The moment to hurry to.
    target: Option<u64>,
    /// Everything told so far, for a story wound back and told again.
    told: Vec<Happened>,
    drifted: bool,
}

fn clock(world: &World) -> u64 {
    world.resource::<Tick>().0
}

impl Reel {
    pub fn new(world: &mut World, replay: Replay, map: Arc<GameMap>) -> Result<Reel, String> {
        replay.open(world, map.clone()).map_err(|error| error.to_string())?;
        world.insert_resource(LocalPlayer::default());
        world.insert_resource(Playback { recorded: true, length: replay.length, speed: 1.0, paused: false, follow: None });
        let at = replay.first;
        Ok(Reel { replay, map, at, marks: Vec::new(), owed: Duration::ZERO, target: None, told: Vec::new(), drifted: false })
    }

    pub fn replay(&self) -> &Replay {
        &self.replay
    }

    pub fn over(&self) -> bool {
        self.at >= self.replay.ticks || self.drifted
    }

    fn mark(&mut self, world: &mut World) {
        let now = clock(world);
        if self.marks.last().is_none_or(|mark| now >= mark.clock + MARK_EVERY) {
            self.marks.push(Mark { at: self.at, clock: now, save: saladin_protocol::save::save(world) });
        }
    }

    /// Plays one recorded tick and hands over what happened in it.
    fn step(&mut self, world: &mut World) -> Vec<Happened> {
        self.mark(world);
        if !self.replay.play(world, self.at) {
            self.drifted = true;
        }
        self.at += 1;
        let tick = clock(world);
        world.resource_mut::<Refusals>().0.clear();
        let news: Vec<Happened> =
            std::mem::take(&mut world.resource_mut::<Chronicle>().0).into_iter().map(|event| Happened { tick, event }).collect();
        self.told.extend(&news);
        news
    }

    pub fn seek(&mut self, world: &mut World, to: u64) {
        let to = to.min(self.replay.length);
        self.target = Some(to);
        self.owed = Duration::ZERO;
        if to >= clock(world) {
            return;
        }
        let Some(mark) = self.marks.iter().rev().find(|mark| mark.clock <= to) else { return };
        let restored = Loaded::read(&mark.save).and_then(|loaded| loaded.restore(world, self.map.clone()));
        if let Err(error) = restored {
            world.write_message(Notice::Said(error.to_string()));
            return;
        }
        self.at = mark.at;
        self.drifted = false;
        let now = mark.clock;
        self.told.retain(|news| news.tick <= now);
        world.write_message_batch(self.told.iter().copied());
        shell::cut(world);
    }
}

/// What the watcher asked of the recording, or of the match he watches.
pub fn hear(world: &mut World, mut read: Local<bevy::ecs::message::MessageCursor<PlaybackRequest>>) {
    let asked: Vec<PlaybackRequest> = read.read(world.resource::<Messages<PlaybackRequest>>()).cloned().collect();
    for request in asked {
        let ask = match request {
            PlaybackRequest::Open(path) => {
                if let Err(words) = shell::open(world, std::path::Path::new(&path)) {
                    world.write_message(Notice::Said(words));
                }
                continue;
            }
            PlaybackRequest::Ask(ask) => ask,
        };
        let Some(mut playback) = world.get_resource_mut::<Playback>() else { continue };
        match ask {
            PlaybackAsk::Pause(on) if playback.recorded => playback.paused = on,
            PlaybackAsk::Speed(speed) if playback.recorded => playback.speed = speed.clamp(0.25, 16.0),
            PlaybackAsk::Follow(player) => {
                playback.follow = player;
                let mut realms = world.query::<(&GameId, &Realm)>();
                let team = realms.iter(world).find(|(id, _)| Some(id.0) == player).map_or(0, |(_, realm)| realm.team);
                world.resource_mut::<LocalPlayer>().team = team;
                let mut keeps = world.query::<(&GameId, &Owner, &Building)>();
                let own = |(_, owner, b): &(&GameId, &Owner, &Building)| Some(owner.0) == player && b.kind == BuildingKind::Keep;
                if let Some(keep) = keeps.iter(world).find(own).map(|(id, ..)| id.0) {
                    world.write_message(Act::LookAt(keep));
                }
            }
            PlaybackAsk::Seek(to) => {
                if let Some(mut reel) = world.remove_resource::<Reel>() {
                    reel.seek(world, to);
                    world.insert_resource(reel);
                }
            }
            PlaybackAsk::Pause(_) | PlaybackAsk::Speed(_) => {}
        }
    }
}

pub fn advance(world: &mut World) {
    let mut reel = world.remove_resource::<Reel>().expect("the run condition asked for it");
    *world.resource_mut::<Happenings>() = Happenings::default();
    let started = Instant::now();
    if let Some(target) = reel.target {
        while clock(world) < target && !reel.over() && started.elapsed() < HURRY {
            let news = reel.step(world);
            world.write_message_batch(news);
        }
        if clock(world) >= target || reel.over() {
            reel.target = None;
            shell::cut(world);
        }
    } else {
        let playback = world.resource::<Playback>();
        let shown = world.get_resource::<crate::render::readiness::MatchPresentation>().is_none_or(|shown| shown.ready);
        // One tick seats everybody, and the rest wait to be seen.
        let first = reel.at == reel.replay.first;
        if first {
            reel.owed = TICK;
        } else if shown && !playback.paused {
            reel.owed += world.resource::<Time>().delta().mul_f32(playback.speed);
        }
        while reel.owed >= TICK && !reel.over() {
            if started.elapsed() > BUDGET {
                reel.owed = reel.owed.min(TICK);
                break;
            }
            let before = clock(world);
            let news = reel.step(world);
            world.resource_mut::<Happenings>().events.extend(news.iter().map(|news| news.event));
            world.write_message_batch(news);
            // Nobody waits through the pauses of a match long over.
            if clock(world) > before || first {
                reel.owed = reel.owed.saturating_sub(TICK);
            }
        }
        reel.owed = reel.owed.min(TICK);
    }
    if reel.drifted && !world.resource::<Playback>().paused {
        world.write_message(Notice::Said("This version of the game no longer plays the recording as it went".into()));
    }
    if reel.over() {
        world.resource_mut::<Playback>().paused = true;
    }
    world.resource_mut::<Pace>().overstep = reel.owed.min(TICK).as_secs_f32();
    world.insert_resource(reel);
}

/// Keeps the watcher's panel in step with a match still being played.
pub fn watching_live(world: &mut World) {
    let length = world.resource::<Tick>().0;
    match world.get_resource_mut::<Playback>() {
        Some(mut playback) if !playback.recorded => playback.length = length,
        Some(_) => {}
        None => world.insert_resource(Playback { recorded: false, length, speed: 1.0, paused: false, follow: None }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dev::skirmish;
    use saladin_protocol::{LockstepDriver, Map, MemTransport, PlayerCommand, SimPlugin, StateHash, local_relay};

    fn world() -> App {
        let mut app = App::new();
        app.add_plugins(SimPlugin)
            .init_resource::<LocalPlayer>()
            .init_resource::<crate::render::effects::particles::Particles>()
            .add_message::<Notice>().add_message::<Happened>();
        app
    }

    #[test]
    fn a_recording_wound_back_and_forth_shows_the_same_match() {
        let setup = skirmish(3, saladin_sim::Theatre::Outremer, saladin_sim::Faction::Ayyubid);
        let map = Arc::new(GameMap::generate(setup.map));
        let mut played = world();
        played.insert_resource(Map(map.clone()));
        let mut driver = LockstepDriver::new(1, 1);
        let mut line = MemTransport::new(local_relay(&[1], Some(PlayerCommand::Begin(setup.clone()))), 1);
        driver.record(Replay::new(setup.map));
        let mut hashes = Vec::new();
        for t in 0..2800 {
            if t == 1500 {
                driver.push(PlayerCommand::Levy { count: 2 });
            }
            assert!(driver.advance(played.world_mut(), &mut line));
            hashes.push(played.world().resource::<StateHash>().0);
        }
        let mut shown = world();
        let replay = driver.recording().unwrap().clone();
        let mut reel = Reel::new(shown.world_mut(), replay, map).unwrap();
        for to in [2600, 1300, 100, 2800, 1201] {
            reel.seek(shown.world_mut(), to);
            while clock(shown.world()) < to {
                reel.step(shown.world_mut());
            }
            assert!(!reel.drifted);
            assert_eq!(shown.world().resource::<StateHash>().0, hashes[to as usize - 1], "at {to}");
            assert!(reel.told.windows(2).all(|w| w[0].tick <= w[1].tick) && reel.told.iter().all(|n| n.tick <= to));
        }
    }
}
