//! What lies around the field while a match is played.

pub mod aside;
mod balance;
pub mod cards;
mod chat;
pub mod deck;
pub mod drawers;
pub mod letters;
pub mod map;
pub mod over;
pub mod pointer;
pub mod top;

use crate::art::Renders;
use crate::facts::Me;
use crate::layout::Canvas;
use crate::state::{Nav, Preferences};
use bevy::prelude::*;
use saladin_bridge::Screen;

/// What nearly every view reads.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Common<'w> {
    pub me: Res<'w, Me>,
    pub nav: Res<'w, Nav>,
    pub prefs: Res<'w, Preferences>,
    pub canvas: Res<'w, Canvas>,
    pub screen: Res<'w, State<Screen>>,
    pub renders: Res<'w, Renders>,
}

impl Common<'_> {
    pub fn playing(&self) -> bool {
        *self.screen.get() == Screen::Playing
    }

    /// The field's own panels stand aside for what covers the field.
    pub fn clear(&self) -> bool {
        self.playing() && self.nav.overlay.is_none()
    }

    pub fn key(&self, b: crate::keys::Binding) -> String {
        self.prefs.keys.name(b)
    }
}

/// Something every view depends on has changed.
pub fn common_changed(
    me: Res<Me>,
    nav: Res<Nav>,
    prefs: Res<Preferences>,
    canvas: Res<Canvas>,
    screen: Res<State<Screen>>,
    renders: Res<Renders>,
) -> bool {
    renders.is_changed() || me.is_changed() || nav.is_changed() || prefs.is_changed() || canvas.is_changed() || screen.is_changed()
}

pub(crate) fn plugin(app: &mut App) {
    balance::plugin(app);
    top::plugin(app);
    cards::plugin(app);
    deck::plugin(app);
    map::plugin(app);
    drawers::plugin(app);
    letters::plugin(app);
    over::plugin(app);
    pointer::plugin(app);
    chat::plugin(app);
    aside::plugin(app);
}
