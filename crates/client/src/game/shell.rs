//! The program around the match: starting, joining, saving and leaving.

use std::path::Path;
use std::sync::Mutex;

use bevy::prelude::*;
use saladin_bridge::{
    Act, BuildHint, Groups, Hover, LandPicture, Link, Loading, LocalPlayer, MatchCommand, MatchScoped, Mode, Notice, Outcome, Room,
    Screen, Selection, Settings, Shell, Sighted,
};
use saladin_interface::state::{CatchingUp, Playback};
use saladin_protocol::save::Loaded;
use saladin_protocol::{JoinIntent, Replay, TcpTransport, spawn_host_relay};

use super::lay::{self, Opening};
use super::reel::Reel;
use super::session::Session;
use super::shelf::{self, Absent};
use super::{Happenings, LocalInput};
use crate::config;

pub const HOST_PORT: u16 = 5000;

/// The line to a room whose match has not begun.
#[derive(Resource, Default)]
pub struct Waiting {
    pub line: Mutex<Option<TcpTransport>>,
    address: String,
}

pub fn carry_out(world: &mut World, mut read: Local<bevy::ecs::message::MessageCursor<Act>>) {
    let asked: Vec<Shell> = read
        .read(world.resource::<Messages<Act>>())
        .filter_map(|act| if let Act::Shell(shell) = act { Some(shell.clone()) } else { None })
        .collect();
    for shell in asked {
        if let Err(words) = one(world, shell) {
            world.write_message(Notice::Said(words));
        }
    }
}

fn one(world: &mut World, shell: Shell) -> Result<(), String> {
    match shell {
        Shell::Skirmish(setup) => {
            if !setup.sound() {
                return Err("Those players cannot play on that map".into());
            }
            leave(world);
            lay::begin(world, Opening::Skirmish(setup));
        }
        Shell::Host => {
            // An earlier relay of this window may still hold the port.
            if let Err(error) = spawn_host_relay(&format!("0.0.0.0:{HOST_PORT}"))
                && error.kind() != std::io::ErrorKind::AddrInUse
            {
                return Err(format!("Cannot host here: {error}"));
            }
            join(world, &format!("127.0.0.1:{HOST_PORT}"), JoinIntent::Direct)?;
            world.resource_mut::<Room>().addresses = config::lan_ips();
        }
        Shell::Join { address, intent } => join(world, &address, intent)?,
        Shell::Tell(message) => {
            if let Some(line) = world.resource::<Waiting>().line.lock().expect("held for a moment only").as_mut() {
                line.tell(&message);
            } else if let Some(mut session) = world.get_resource_mut::<Session>() {
                session.line.get_mut().expect("held for a moment only").tell(&message);
            }
        }
        Shell::Match(MatchCommand::Pause(on)) => {
            if let Some(mut session) = world.get_resource_mut::<Session>() {
                session.line.get_mut().expect("held for a moment only").pause(on);
            }
        }
        Shell::Match(MatchCommand::Save) => shelf::save(world)?,
        Shell::Match(MatchCommand::Load) => {
            let path = shelf::latest_save().ok_or("No game has been saved")?;
            open(world, &path)?;
        }
        Shell::Settings(settings) => {
            config::save(&settings);
            world.insert_resource(settings);
        }
        Shell::Leave => {
            leave(world);
            world.resource_mut::<NextState<Screen>>().set(Screen::Menu);
        }
        Shell::Quit => {
            world.write_message(AppExit::Success);
        }
    }
    Ok(())
}

fn join(world: &mut World, address: &str, intent: JoinIntent) -> Result<(), String> {
    let address = if address.contains(':') { address.to_string() } else { format!("{address}:{HOST_PORT}") };
    let name = match world.resource::<Settings>().player_name.trim() {
        "" => "Player".to_string(),
        name => name.to_string(),
    };
    let absent = shelf::absent().filter(|absent| matches!(&intent, JoinIntent::Rejoin { token, .. } if *token == absent.token));
    // The seat may have been left at another relay than the usual one.
    let address = absent.map_or(address, |absent| absent.address);
    let line = TcpTransport::connect(&address, &name, intent).map_err(|error| format!("Cannot reach {address}: {error}"))?;
    leave(world);
    *world.resource_mut::<Waiting>() = Waiting { line: Mutex::new(Some(line)), address };
    world.resource_mut::<NextState<Screen>>().set(Screen::Lobby);
    Ok(())
}

/// Takes up a save, or plays a recording.
pub fn open(world: &mut World, path: &Path) -> Result<(), String> {
    open_as(world, path, None)
}

/// The same, taking a save up as this player.
pub fn open_as(world: &mut World, path: &Path, seat: Option<u64>) -> Result<(), String> {
    let bytes = shelf::read(path)?;
    let opening = match Replay::decode(&bytes) {
        Ok(replay) => Opening::Recorded(replay),
        Err(saladin_protocol::replay::ReplayError::NotAReplay) => {
            Opening::Restored(Loaded::read(&bytes).map_err(|error| error.to_string())?, bytes, seat)
        }
        Err(error) => return Err(error.to_string()),
    };
    leave(world);
    lay::begin(world, opening);
    Ok(())
}

/// Follows the room until the relay fixes the match.
pub fn watch_room(world: &mut World) {
    let mut waiting = world.resource_mut::<Waiting>();
    let address = waiting.address.clone();
    let slot = waiting.line.get_mut().expect("held for a moment only");
    let Some(line) = slot.as_mut() else { return };
    let state = line.lobby();
    let said = saladin_protocol::Transport::take_events(line);
    let begun = state.setup.clone();
    let returning = line.returning();
    let line = if begun.is_some() { slot.take() } else { None };
    if returning && let Some(words) = state.error.clone() {
        // The match is over, or somebody else has the seat.
        shelf::forget();
        leave(world);
        world.write_message(Notice::Said(words));
        world.resource_mut::<NextState<Screen>>().set(Screen::Menu);
        return;
    }
    let mut room = world.resource_mut::<Room>();
    room.chat.extend(said.into_iter().filter_map(|event| match event {
        saladin_protocol::NetEvent::Chat { from, text } => Some((from, text)),
        _ => None,
    }));
    room.state = state;
    if let (Some(setup), Some(line)) = (begun, line) {
        let state = line.lobby();
        if state.you != 0 {
            shelf::remember(&Absent { address, code: state.room_code.unwrap_or_default(), token: state.token });
        }
        lay::begin(world, Opening::Networked(setup, line));
    }
}

/// What is on the screen no longer follows from what was: the next picture
/// starts afresh instead of running after it.
pub fn cut(world: &mut World) {
    world.insert_resource(crate::render::sync::SyncMemory::default());
    world.insert_resource(Happenings::default());
    world.resource_mut::<crate::render::effects::particles::Particles>().clear();
}

/// The program is closing, by whatever door.
pub fn on_exit(world: &mut World) {
    shelf::keep_recording(world);
}

/// Takes down whatever is running and leaves an empty table.
fn leave(world: &mut World) {
    shelf::keep_recording(world);
    world.remove_resource::<Session>();
    world.remove_resource::<Reel>();
    world.remove_resource::<Playback>();
    world.remove_resource::<CatchingUp>();
    world.remove_resource::<lay::Laying>();
    *world.resource_mut::<Waiting>() = Waiting::default();
    let scoped: Vec<Entity> = world.query_filtered::<Entity, With<MatchScoped>>().iter(world).collect();
    for entity in scoped {
        world.despawn(entity);
    }
    saladin_protocol::clear(world);
    world.remove_resource::<crate::terrain::HeightField>();
    world.remove_resource::<crate::environment::Flock>();
    world.insert_resource(crate::environment::ShoreList::default());
    world.insert_resource(crate::render::flora::plants::Growth::default());
    world.insert_resource(crate::render::flora::plants::BuiltOver::default());
    cut(world);
    world.resource_mut::<crate::render::actors::scene::ActorScene>().clear();
    world.insert_resource(crate::camera::CameraState::default());
    world.insert_resource(LocalInput::default());
    world.insert_resource(LocalPlayer::default());
    world.insert_resource(Selection::default());
    world.insert_resource(Groups::default());
    world.insert_resource(Mode::default());
    world.insert_resource(BuildHint::default());
    world.insert_resource(Hover::default());
    world.insert_resource(LandPicture::default());
    world.insert_resource(Sighted::default());
    world.insert_resource(Loading::default());
    world.insert_resource(Link::default());
    world.insert_resource(Outcome::default());
    world.insert_resource(Room::default());
}
