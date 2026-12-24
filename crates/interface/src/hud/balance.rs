//! A small balance over each fight: how many are in it and who has the better
//! of it. It hangs over the field, takes no hand, and goes when the blows do.

use super::{Common, common_changed};
use crate::el::{El, el, row, text};
use crate::facts::fights::{Fight, Fights};
use crate::facts::war::WarFacts;
use crate::mount::mount;
use crate::theme::{self, Side, Type};
use bevy::prelude::*;

const WIDE: f32 = 92.;

fn balance(c: &Common, war: &WarFacts, f: &Fight) -> El {
    let dye = |id: u64, side: Side| war.banner(id).map_or(theme::PEARL_FAINT, |b| c.prefs.dyes.of(b.seat, side));
    let (ours, theirs) = (dye(f.leads[0], if f.leads[0] == c.me.id { Side::Mine } else { Side::Ally }), dye(f.leads[1], Side::Enemy));
    let men = |n: i32| text(n.to_string(), Type::Strong).px(16.).tint(theme::PEARL);
    let part = (WIDE * f.ours as f32 / 100.).round();
    let bar = row(0.)
        .size(WIDE, 9.)
        .clip()
        .fill(theme::field_of(theirs).lighter(0.08))
        .kid(el().size(part, 9.).rigid().fill(theme::field_of(ours).lighter(0.08)))
        .kid(el().size(2., 9.).pin(Some(part - 1.), Some(0.), None, None).fill(theme::PEARL))
        .kid(el().size(1., 3.).pin(Some(WIDE / 2.), Some(0.), None, None).fill(theme::PEARL_DIM));
    row(7.)
        .key(f.id)
        .over(f.at, f.around)
        .pin(Some(0.), Some(0.), None, None)
        .pad(9., 3.)
        .round(4.)
        .fill(theme::NIGHT.with_alpha(0.86))
        .edge(1., theme::BRASS.with_alpha(0.35))
        .kid(men(f.men[0]))
        .kid(bar)
        .kid(men(f.men[1]))
}

fn balances(c: Common, war: Res<WarFacts>, fights: Res<Fights>) -> Option<El> {
    if !c.clear() || c.nav.atlas || fights.0.is_empty() {
        return None;
    }
    Some(el().cover().z(-1).mark("balances").kids(fights.0.iter().map(|f| balance(&c, &war, f))))
}

struct Slot;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        balances.pipe(mount::<Slot>).run_if(common_changed.or_else(resource_changed::<Fights>)).in_set(crate::Draw),
    );
}
