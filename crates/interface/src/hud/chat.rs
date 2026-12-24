//! What the others say, for as long as it takes to read, and the line one
//! answers on.

use super::{Common, common_changed};
use crate::action::{Field, UiAction};
use crate::art::Surface;
use crate::el::{El, Motion, col, prose, row, text};
use crate::facts::war::WarFacts;
use crate::kit;
use crate::mount::mount;
use crate::state::Forms;
use crate::theme::{self, Type, space};
use bevy::prelude::*;
use saladin_bridge::Room;

struct Slot;

const WIDE: f32 = 440.;
const LINES: usize = 6;
/// Seconds that a line stays.
const STAYS: f32 = 14.;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
struct Heard {
    of: usize,
    until: f32,
    fresh: usize,
}

fn hear(room: Res<Room>, time: Res<Time<Real>>, mut heard: ResMut<Heard>) {
    let now = time.elapsed_secs();
    let all = room.chat.len();
    let mut next = *heard;
    if all > next.of {
        next = Heard { of: all, until: now + STAYS, fresh: (next.fresh + all - next.of).min(LINES) };
    } else if all < next.of || now >= next.until {
        next = Heard { of: all, ..default() };
    }
    heard.set_if_neq(next);
}

fn chat(c: Common, heard: Res<Heard>, room: Res<Room>, war: Res<WarFacts>, forms: Res<Forms>) -> Option<El> {
    if !c.clear() || c.nav.atlas || (heard.fresh == 0 && !c.nav.chatting) {
        return None;
    }
    let l = &c.me.livery;
    let show = if c.nav.chatting { LINES } else { heard.fresh };
    let from = room.chat.len().saturating_sub(show);
    let said = room.chat[from..].iter().enumerate().map(|(i, (by, words))| {
        let banner = war.banner(*by);
        let dye = banner.map_or(theme::PEARL_DIM, |b| theme::text_of(c.prefs.dyes.of(b.seat, b.side)));
        row(space::SMALL)
            .key((from + i) as u64)
            .align(AlignItems::FlexStart)
            .pad(11., 5.)
            .round(4.)
            .fill(theme::NIGHT.with_alpha(0.62))
            .motion(Motion::Slide(Vec2::new(-16., 0.)))
            .kid(text(banner.map_or("Watcher", |b| b.name.as_str()), Type::Strong).tint(dye))
            .kid(prose(words.clone(), Type::Body).grow())
    });
    Some(
        col(4.)
            .w(WIDE)
            .pin(Some(c.canvas.margin() + 12.), None, None, Some(super::map::SIDE + 26.))
            .z(6)
            .kids(said)
            .when(c.nav.chatting, |e| {
                let mut line = kit::field(l, Field::Chat, &forms.chat, 200, "say something to everybody", WIDE - 90.);
                line.kids[0].first = true;
                e.kid(
                    row(space::SMALL)
                        .key(u64::MAX)
                        .mark(crate::interact::mark::CHAT)
                        .solid()
                        .surface(Surface::panel(l))
                        .pad(8., 8.)
                        .kid(line)
                        .kid(kit::quiet(l, "Say", UiAction::SendChat)),
                )
            }),
    )
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Heard>()
        .add_systems(Update, hear.in_set(crate::facts::Gather))
        .add_systems(
            Update,
            chat.pipe(mount::<Slot>)
                .run_if(common_changed.or_else(resource_changed::<Heard>).or_else(resource_changed::<Forms>))
                .in_set(crate::Draw),
        );
}
