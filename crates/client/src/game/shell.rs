//! The program around the match: starting, joining, saving and leaving.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bevy::prelude::*;
use saladin_bridge::{
    Act, BuildHint, Groups, Hover, LandPicture, Link, Loading, LocalPlayer, MatchCommand, MatchScoped, Mode, Notice, Outcome, Room,
    Screen, Selection, Settings, Shell, Sighted,
};
use saladin_protocol::save::Loaded;
use saladin_protocol::{JoinIntent, Phase, TcpTransport, spawn_host_relay};

use super::lay::{self, Opening};
use super::session::Session;
use super::{Happenings, LocalInput};
use crate::config;

pub const HOST_PORT: u16 = 5000;

/// The line to a room whose match has not begun.
#[derive(Resource, Default)]
pub struct Waiting(pub Mutex<Option<TcpTransport>>);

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
            if let Some(line) = world.resource::<Waiting>().0.lock().expect("held for a moment only").as_mut() {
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
        Shell::Match(MatchCommand::Save) => {
            if world.get_resource::<Session>().is_none_or(Session::networked) {
                return Err("Only a match on this machine can be saved".into());
            }
            if world.resource::<saladin_protocol::Match>().phase == Phase::Forming {
                return Err("There is nothing to save yet".into());
            }
            let bytes = saladin_protocol::save::save(world);
            write_save(&save_path(), &bytes).map_err(|error| format!("The game was not saved: {error}"))?;
            world.write_message(Notice::Saved);
        }
        Shell::Match(MatchCommand::Load) => {
            let bytes = std::fs::read(save_path()).map_err(|error| format!("No saved game could be read: {error}"))?;
            let loaded = Loaded::read(&bytes).map_err(|error| error.to_string())?;
            leave(world);
            lay::begin(world, Opening::Restored(loaded));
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
    let line = TcpTransport::connect(&address, &name, intent).map_err(|error| format!("Cannot reach {address}: {error}"))?;
    leave(world);
    *world.resource_mut::<Waiting>().0.get_mut().expect("held for a moment only") = Some(line);
    world.resource_mut::<NextState<Screen>>().set(Screen::Lobby);
    Ok(())
}

/// Follows the room until the relay fixes the match.
pub fn watch_room(world: &mut World) {
    let mut waiting = world.resource_mut::<Waiting>();
    let slot = waiting.0.get_mut().expect("held for a moment only");
    let Some(line) = slot.as_mut() else { return };
    let state = line.lobby();
    let said = saladin_protocol::Transport::take_events(line);
    let begun = state.setup.clone();
    let line = if begun.is_some() { slot.take() } else { None };
    let mut room = world.resource_mut::<Room>();
    room.chat.extend(said.into_iter().filter_map(|event| match event {
        saladin_protocol::NetEvent::Chat { from, text } => Some((from, text)),
        _ => None,
    }));
    room.state = state;
    if let (Some(setup), Some(line)) = (begun, line) {
        lay::begin(world, Opening::Networked(setup, line));
    }
}

/// Takes down whatever is running and leaves an empty table.
fn leave(world: &mut World) {
    world.remove_resource::<Session>();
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
    world.insert_resource(crate::render::sync::SyncMemory::default());
    world.resource_mut::<crate::render::actors::scene::ActorScene>().clear();
    world.resource_mut::<crate::render::effects::particles::Particles>().clear();
    world.insert_resource(crate::camera::CameraState::default());
    world.insert_resource(LocalInput::default());
    world.insert_resource(Happenings::default());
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

pub fn save_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".local/share")
    });
    base.join("saladin/save1.bin")
}

/// Writes beside the old save and swaps, so a failure leaves the old one whole.
fn write_save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let directory = path.parent().ok_or_else(|| std::io::Error::other("the save has no folder"))?;
    std::fs::create_dir_all(directory)?;
    let draft = directory.join(format!(".save1.{}.part", std::process::id()));
    let written = std::fs::File::create(&draft)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&draft, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_save_leaves_the_old_one_whole() {
        let folder = std::env::temp_dir().join(format!("saladin-save-{}", std::process::id()));
        let path = folder.join("save1.bin");
        write_save(&path, b"first").unwrap();
        write_save(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert!(write_save(&path.join("below/a/file.bin"), b"third").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "a draft was left behind");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
