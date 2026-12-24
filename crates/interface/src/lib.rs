//! The interface of the game: what is on screen around the world, before,
//! during and after a match. It reads the sim, asks with `Act`, and never
//! writes to either.

pub mod action;
pub mod art;
pub mod el;
pub mod facts;
pub mod ground;
pub mod hud;
pub mod interact;
pub mod keys;
pub mod kit;
pub mod layout;
pub mod motion;
pub mod mount;
pub mod outside;
pub mod places;
pub mod raster;
pub mod state;
pub mod teach;
pub mod theme;
pub mod tips;
pub mod words;

use bevy::prelude::*;
use saladin_bridge::FrameSet;

/// Views are drawn and put on screen here, once everything is known.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Draw;

pub struct InterfacePlugin;

impl Plugin for InterfacePlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(Update, (interact::Hear, facts::Gather, Draw).chain().in_set(FrameSet::Interface));
        art::plugin(app);
        layout::plugin(app);
        facts::plugin(app);
        interact::plugin(app);
        ground::plugin(app);
        teach::plugin(app);
        hud::plugin(app);
        outside::plugin(app);
        tips::plugin(app);
        motion::plugin(app);
        app.add_systems(Update, (mount::paint, mount::knob).after(Draw));
    }
}
