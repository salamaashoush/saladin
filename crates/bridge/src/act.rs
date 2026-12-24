//! Everything the interface may ask of the client.

use bevy::prelude::*;
use saladin_protocol::net_msg::Msg;
use saladin_protocol::{JoinIntent, MatchSetup, PlayerCommand};
use saladin_sim::{BuildingKind, V2};

use crate::{Mode, Selection, Settings, Verb};

/// One request from the interface. The client carries it out the same frame, by
/// the path a key or a click takes.
#[derive(Message, Clone, Debug)]
pub enum Act {
    /// An order for the sim. Goes into the next tick's batch.
    Command(PlayerCommand),
    /// Replace the selection, or join it when `add` is set.
    Select { what: Selection, add: bool },
    /// Select every idle settler, a stored group, or the next of a kind.
    Pick(Pick),
    /// The same thing as pressing its key.
    Verb(Verb),
    /// Leave or enter a pointer mode, for instance placing a building.
    Mode(Mode),
    /// Send the selection somewhere, as a right click on that ground would.
    OrderAt { at: V2, queued: bool },
    /// Look at a place, or at a row by its id.
    Look(V2),
    LookAt(u64),
    Shell(Shell),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Group(u8),
    StoreGroup(u8),
    IdleSettlers,
    /// The next finished building of a kind, looping round.
    Next(BuildingKind),
}

/// Requests about the program and the match around the sim.
#[derive(Clone, Debug)]
pub enum Shell {
    /// Play against bots on this machine.
    Skirmish(MatchSetup),
    /// Open a relay here for the local network and join it.
    Host,
    /// Connect to a relay.
    Join { address: String, intent: JoinIntent },
    /// Lobby and chat words: seat, ready, bots, map, start, say.
    Tell(Msg),
    Match(MatchCommand),
    /// Replace the settings. They are written to disk at once.
    Settings(Settings),
    /// Leave the lobby or the match for the main menu.
    Leave,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchCommand {
    Pause(bool),
    Save,
    Load,
}
