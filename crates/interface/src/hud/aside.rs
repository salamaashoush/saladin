//! Words for the player while tidings cannot hang: over a menu, and on every
//! page outside a match.

use super::{Common, common_changed};
use crate::art::{Icon, Surface};
use crate::el::{El, Motion, icon, prose, row};
use crate::mount::mount;
use crate::state::{Cue, Nav};
use crate::theme::{self, Type, space};
use bevy::prelude::*;
use saladin_bridge::{Notice, Screen};
use saladin_protocol::Tick;

const STAYS: f32 = 7.;

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Aside {
    pub said: Option<String>,
    until: f32,
    /// The tick this match was last saved at.
    pub saved: Option<u64>,
}

fn hear(
    mut notices: MessageReader<Notice>,
    time: Res<Time<Real>>,
    tick: Option<Res<Tick>>,
    screen: Res<State<Screen>>,
    nav: Res<Nav>,
    mut aside: ResMut<Aside>,
    mut cues: MessageWriter<Cue>,
) {
    let playing = *screen.get() == Screen::Playing;
    let covered = !playing || nav.overlay.is_some();
    let now = time.elapsed_secs();
    let mut next = aside.clone();
    if !covered || now >= next.until {
        next.said = None;
    }
    for notice in notices.read() {
        match notice {
            Notice::Saved => next.saved = tick.as_ref().map(|t| t.0),
            Notice::Said(words) if covered => {
                (next.said, next.until) = (Some(words.trim().trim_end_matches('.').into()), now + STAYS);
                // The tidings sound for themselves while a match is on.
                if !playing {
                    cues.write(Cue::Tidings);
                }
            }
            _ => {}
        }
    }
    aside.set_if_neq(next);
}

fn aside(c: Common, aside: Res<Aside>) -> Option<El> {
    let words = aside.said.as_ref()?;
    Some(
        row(0.).justify(JustifyContent::Center).pin(Some(0.), Some(26.), Some(0.), None).z(70).kid(
            row(space::SMALL)
                .pad(20., 11.)
                .surface(Surface::panel(&c.me.livery))
                .shadow(24.)
                .motion(Motion::Slide(Vec2::new(0., -30.)))
                .kid(icon(Icon::Bell, 24.).tint(theme::BRASS_LIGHT))
                .kid(prose(format!("{words}."), Type::Strong).node(|n| n.max_width = px(620))),
        ),
    )
}

fn forget(mut aside: ResMut<Aside>) {
    aside.saved = None;
}

struct Slot;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Aside>()
        .add_message::<Notice>()
        .add_systems(OnEnter(Screen::Loading), forget)
        .add_systems(Update, hear.after(crate::interact::Hear).before(crate::Draw))
        .add_systems(Update, aside.pipe(mount::<Slot>).run_if(common_changed.or_else(resource_changed::<Aside>)).in_set(crate::Draw));
}
