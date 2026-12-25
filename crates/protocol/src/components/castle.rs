use crate::rows::Rows;
use bevy_ecs::prelude::*;
use saladin_sim::{Fx, Tile, V2};
use serde::{Deserialize, Serialize};

pub(super) fn rows(r: &mut Rows) {
    r.component::<Struck>();
    r.component::<Mine>();
    r.component::<Boarded>();
    r.component::<Blockaded>();
    r.component::<Ladder>();
    r.component::<Filling>();
    r.component::<Passage>();
}

/// The tick a piece was last hit. Nobody mends it until it has had some rest.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Struck(pub u64);

/// A gallery being dug under a piece, or the doors of a Keep being forced, in
/// seconds of a full crew.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mine {
    pub by: u64,
    /// Where the diggers went in, beside the piece.
    pub mouth: Tile,
    pub done: Fx,
    /// Whether whoever it is done to has been told.
    pub told: bool,
}

/// On a sally port while a company is under the ground between it and the Keep.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    pub company: u64,
    pub began: u64,
    pub until: u64,
    /// Whether they are on their way in.
    pub inward: bool,
    /// Where they went under. Their standard is not seen to move until they are out.
    pub from: V2,
}

/// On a ship whose deck another is clearing.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Boarded {
    /// The ship alongside.
    pub by: u64,
    /// Share of the deck they hold.
    pub done: Fx,
}

/// On a harbour that enemy warships lie off, with none of its own side's to
/// drive them away: nothing goes over the sea by it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blockaded {
    pub by: u64,
}

/// A ladder against a wall, usable once it is up.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ladder {
    pub by: u64,
    pub foot: Tile,
    pub done: Fx,
    pub up: bool,
}

/// A ditch being filled in, in seconds of a full crew.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filling(pub Fx);
