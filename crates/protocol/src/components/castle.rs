use crate::rows::Rows;
use bevy_ecs::prelude::*;
use saladin_sim::{Fx, Tile};
use serde::{Deserialize, Serialize};

pub(super) fn rows(r: &mut Rows) {
    r.component::<Struck>();
    r.component::<Mine>();
    r.component::<Boarded>();
    r.component::<Blockaded>();
    r.component::<Ladder>();
    r.component::<Filling>();
}

/// The tick a piece was last hit. Nobody mends it until it has had some rest.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Struck(pub u64);

/// A gallery being dug under a piece, or the doors of a Keep being forced, in
/// seconds of a full crew.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mine {
    pub by: u64,
    pub done: Fx,
    /// Whether whoever it is done to has been told.
    pub told: bool,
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
