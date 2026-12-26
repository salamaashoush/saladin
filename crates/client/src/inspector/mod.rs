//! A bench for looking at the running game: point at anything drawn, see what
//! it is and where it comes from, mark it, say what is wrong, and hand the
//! whole moment over as a folder of pictures, state and a match to load.
//!
//! `eye` moves the camera round it, `pick` finds what is under the pointer, `tell` describes it, `film` keeps
//! the last seconds as pictures, `trail` keeps them as facts, `report` writes
//! the folder and `panel` is what the player sees.

pub mod eye;
pub mod film;
pub mod panel;
pub mod pick;
pub mod report;
mod solid;
pub mod tell;
pub mod trail;

use bevy::prelude::*;

use crate::render::actors::scene::ActorId;

/// Something that can be pointed at.
#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
    /// Men, beasts, engines and hulls.
    Figure(ActorId),
    Structure(ActorId),
    /// Herds, deposits, crops, carcasses, fellable trees and the like.
    Prop(ActorId),
    /// A wild plant: its tile and which of the tile's plants it is.
    Plant(IVec2, usize),
    /// Anything else with an entity of its own: decals, banners, rings,
    /// particles, water, ground chunks.
    Drawn(Entity),
    /// A piece of the interface.
    Ui(Entity),
    Tile(IVec2),
}

/// One thing under the pointer, nearest first in every list of them.
#[derive(Clone, Debug)]
pub struct Found {
    pub subject: Subject,
    /// What a player would call it, with enough to tell it from its neighbours.
    pub name: String,
    /// Tiles from the camera; negative for the interface, which lies before all.
    pub depth: f32,
    /// Where it was hit, in the world.
    pub at: Option<Vec3>,
    /// The part of the picture it covers, in physical pixels.
    pub frame: Rect,
}

#[derive(Clone, Debug)]
pub enum Mark {
    Point(Vec2),
    Box(Rect),
    Line(Vec<Vec2>),
}

impl Mark {
    /// The part of the picture it takes up, which for a point is nothing.
    pub fn bounds(&self) -> Rect {
        match self {
            Mark::Point(at) => Rect { min: *at, max: *at },
            Mark::Box(rect) => *rect,
            Mark::Line(points) => {
                let first = points.first().copied().unwrap_or_default();
                points.iter().fold(Rect { min: first, max: first }, |all, at| all.union_point(*at))
            }
        }
    }
}

/// What the player wants done about it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wish {
    #[default]
    Fix,
    Change,
    Question,
}

#[derive(Resource, Default)]
pub struct Inspector {
    pub open: bool,
    /// Everything under the pointer, and which of it is meant.
    pub under: Vec<Found>,
    pub deep: usize,
    /// What the player has picked out, in order. Marks are in physical pixels.
    pub picked: Vec<Found>,
    pub marks: Vec<Mark>,
    pub note: String,
    pub wish: Wish,
}

impl Inspector {
    pub fn meant(&self) -> Option<&Found> {
        self.under.get(self.deep)
    }
}

pub struct InspectorPlugin;

impl Plugin for InspectorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Inspector>().add_plugins((eye::plugin, film::plugin, trail::plugin, report::plugin, panel::plugin));
    }
}
