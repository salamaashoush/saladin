//! Everything before and between matches.

pub mod lobby;
pub mod settings;
pub mod setup;
pub mod title;

use crate::art::Renders;
use crate::facts::Me;
use crate::ground::Survey;
use crate::layout::Canvas;
use crate::mount::mount;
use crate::state::{CatchingUp, Drafted, Forms, Library, Nav, Preferences};
use bevy::prelude::*;
use saladin_bridge::{Link, Loading, Room, Screen, Settings};

#[derive(bevy::ecs::system::SystemParam)]
pub struct Outside<'w> {
    pub me: Res<'w, Me>,
    pub nav: Res<'w, Nav>,
    pub prefs: Res<'w, Preferences>,
    pub canvas: Res<'w, Canvas>,
    pub screen: Res<'w, State<Screen>>,
    pub draft: Res<'w, Drafted>,
    pub forms: Res<'w, Forms>,
    pub survey: Res<'w, Survey>,
    pub room: Res<'w, Room>,
    pub settings: Res<'w, Settings>,
    pub loading: Res<'w, Loading>,
    pub link: Res<'w, Link>,
    pub library: Res<'w, Library>,
    pub renders: Res<'w, Renders>,
    pub catching: Option<Res<'w, CatchingUp>>,
}

fn changed(o: Outside) -> bool {
    *o.screen.get() != Screen::Playing
        && (o.nav.is_changed()
            || o.prefs.is_changed()
            || o.canvas.is_changed()
            || o.screen.is_changed()
            || o.draft.is_changed()
            || o.forms.is_changed()
            || o.survey.is_changed()
            || o.room.is_changed()
            || o.settings.is_changed()
            || o.loading.is_changed()
            || o.link.is_changed()
            || o.library.is_changed()
            || o.renders.is_changed()
            || o.catching.as_ref().is_some_and(|c| c.is_changed()))
        || o.screen.is_changed()
}

struct Slot;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Library>()
        .add_systems(Update, title::page.pipe(mount::<Slot>).run_if(changed).in_set(crate::Draw));
}
