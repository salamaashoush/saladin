//! What is read and answered: the council, a call for help, siege terms.

use super::{Common, common_changed};
use crate::action::{Drawer, Letter, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Motion, Tip, col, el, icon, prose, row, spacer, text};
use crate::facts::war::{SiegeFact, WarFacts};
use crate::kit;
use crate::mount::mount;
use crate::state::Nav;
use crate::theme::{self, Livery, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_protocol::{PlayerCommand, Terms};
use saladin_sim::rules::MAX_PLAYERS;
use saladin_sim::{Choice, Faction, Moment, V2};

const WIDE: f32 = 640.;

/// A choice written on the leaf itself.
fn entry(l: &Livery, device: Icon, name: &str, line: &str, act: UiAction, first: bool) -> El {
    let e = col(space::SMALL)
        .align(AlignItems::Center)
        .grow()
        .pad(16., 16.)
        .round(5.)
        .edge(1.5, theme::RUBRIC.with_alpha(0.4))
        .fill(Color::WHITE.with_alpha(0.14))
        .hover_fill(theme::RUBRIC.with_alpha(0.14))
        .act(act)
        .kid(el().centred().size(62., 62.).surface(Surface::medallion(l, l.accent)).kid(icon(device, 36.).tint(theme::PEARL)))
        .kid(text(name, Type::Heading).px(19.).tint(theme::RUBRIC).middle())
        .kid(prose(line, Type::Body).tint(theme::SCRIPT).middle());
    if first { e.first() } else { e }
}

/// The two answers to a question of the council.
pub fn choices(l: &Livery, m: Moment, side: Faction) -> impl Iterator<Item = El> {
    Choice::ALL.iter().map(move |&ch| {
        let (device, name, line) = words::choice(m, side, ch);
        entry(l, device, name, line, UiAction::Command(PlayerCommand::Choose { choice: ch }), false)
    })
}

fn time_left(seconds: i32, of: i32) -> El {
    row(6.)
        .kid(el().size(20., 20.).surface(Surface::ring(seconds as f32 / of as f32, 4., theme::RUBRIC)))
        .kid(text(format!("{seconds} s"), Type::Strong).tint(theme::SCRIPT))
}

fn head(title: &str, device: Icon, after: Option<El>) -> El {
    row(space::BASE)
        .kid(icon(device, 34.).tint(theme::RUBRIC))
        .kid(text(title, Type::Title).px(28.).tint(theme::RUBRIC))
        .kid(spacer())
        .maybe(after)
}

/// Letters that wait for an answer, each with the seconds left to give it.
fn waiting(c: &Common, war: &WarFacts) -> Vec<(Letter, Option<(i32, i32)>)> {
    // In its open drawer the question is asked there.
    let asked = war.council.filter(|_| c.nav.drawer != Some(Drawer::Council)).map(|m| (Letter::Council(m), None));
    let help = war.offer.as_ref().map(|(_, left)| (Letter::Help, Some((*left, 45))));
    let terms = war.sieges.iter().filter(|s| s.mine && matches!(s.terms, Terms::Offered { .. }));
    terms.map(|s| (Letter::Terms(s.place), Some((s.answer_in, 30)))).chain(help).chain(asked).collect()
}

fn device(letter: Letter) -> Icon {
    match letter {
        Letter::Council(_) => Icon::Council,
        Letter::Help => Icon::Horn,
        Letter::Terms(_) => Icon::WhiteFlag,
    }
}

/// A letter still folded: who writes, and how long they will wait.
fn sealed(war: &WarFacts, l: &Livery, letter: Letter, left: Option<(i32, i32)>) -> El {
    let title = match letter {
        Letter::Council(m) => words::moment(m).0.to_string(),
        Letter::Help => "Help is offered".into(),
        Letter::Terms(place) => {
            let name = war.sieges.iter().find(|s| s.place == place).map_or("", |s| s.name.as_str());
            format!("Terms for {name}")
        }
    };
    row(space::SMALL)
        .surface(Surface::vellum(l))
        .solid()
        .shadow(14.)
        .pad(16., 9.)
        .act(UiAction::Letter(Some(letter)))
        .tip(Tip::new(&title, "Open the letter and answer it."))
        .motion(Motion::Slide(Vec2::new(0., 30.)))
        .kid(icon(device(letter), 24.).tint(theme::RUBRIC))
        .kid(text(title, Type::Heading).px(18.).tint(theme::RUBRIC))
        .maybe(left.map(|(seconds, of)| time_left(seconds, of)))
}

/// Sits above the cards, so the field stays in view and in play. Nothing opens
/// by itself: whoever is in the middle of a battle reads it when they choose.
fn letters(c: Common, war: Res<WarFacts>) -> Option<El> {
    if !c.clear() || c.me.watching || c.nav.atlas || war.over {
        return None;
    }
    let l = &c.me.livery;
    let waiting = waiting(&c, &war);
    if waiting.is_empty() {
        return None;
    }
    let open = waiting.iter().find(|w| Some(w.0) == c.nav.letter);
    let seals = waiting.iter().filter(|w| Some(w.0) != c.nav.letter).enumerate();
    let seals = seals.map(|(n, &(letter, left))| sealed(&war, l, letter, left).key(n as u64)).collect::<Vec<_>>();
    let pile = col(space::SMALL)
        .align(AlignItems::Center)
        .maybe(open.and_then(|&(letter, left)| opened(&c, &war, letter, left)))
        .when(!seals.is_empty(), |e| e.kid(row(space::SMALL).kids(seals)));
    let low = 178.;
    Some(row(0.).justify(JustifyContent::Center).pin(Some(0.), None, Some(0.), Some(low)).z(8).kid(pile))
}

fn opened(c: &Common, war: &WarFacts, letter: Letter, left: Option<(i32, i32)>) -> Option<El> {
    let l = &c.me.livery;
    let sheet = |key: u64, title: &str| {
        let fold = kit::icon_button(l, Icon::Close, 30., UiAction::Letter(None), Tip::new("Fold it up", "It waits under its seal until it is answered."));
        let after = row(space::SMALL).maybe(left.map(|(seconds, of)| time_left(seconds, of))).kid(fold);
        col(space::BASE)
            .key(key)
            .surface(Surface::vellum(l).illuminated())
            .pad(38., 28.)
            .shadow(34.)
            .solid()
            .w(WIDE)
            .motion(Motion::Slide(Vec2::new(0., 50.)))
            .kid(head(title, device(letter), Some(after)))
    };
    Some(match letter {
        Letter::Council(m) => {
            let (title, ask) = words::moment(m);
            sheet(100, title)
                .kid(kit::ink(ask, Type::Voice))
                .kid(row(space::BASE).align(AlignItems::Stretch).kids(choices(l, m, c.me.faction)))
                .kid(kit::ink("It holds for the whole war. Take your time: nothing stops while you think.", Type::Small))
        }
        Letter::Help => {
            let calls = war.offer.as_ref()?.0.calls.map(|call| {
                let (device, name, line) = words::call(call);
                entry(l, device, name, line, UiAction::Command(PlayerCommand::Answer { call }), false)
            });
            sheet(101, "Help is offered")
                .kid(kit::ink("Word of your need has travelled. One of these may come.", Type::Voice))
                .kid(row(space::SMALL).align(AlignItems::Stretch).kids(calls))
        }
        Letter::Terms(place) => {
            let s = war.sieges.iter().find(|s| s.place == place)?;
            let from = war.name_of(s.other).to_string();
            let act = |accept| UiAction::Command(PlayerCommand::AnswerTerms { place, accept });
            sheet(102 + place, "Terms")
                .kid(kit::ink(format!("{from} writes: \"Open the gate of {} and go where you will. Your men keep their arms and their banners.\"", s.name), Type::Voice).px(20.))
                .kid(kit::vellum_rule())
                .kid(terms_line(Icon::Check, "Accept", "Every man inside marches home with his arms. The place is theirs, standing."))
                .kid(terms_line(Icon::Close, "Refuse", "The siege goes on. They may not ask again for 90 seconds."))
                .kid(
                    row(space::BASE)
                        .justify(JustifyContent::FlexEnd)
                        .kid(kit::quiet(l, "Look there", UiAction::Look(at(s))))
                        .kid(kit::quiet(l, "Refuse", act(false)))
                        .kid(kit::button(l, "March out with honour", act(true)).surface(Surface::button(l).chosen(true))),
                )
        }
    })
}

fn terms_line(device: Icon, name: &str, line: &str) -> El {
    row(space::SMALL)
        .kid(icon(device, 18.).tint(theme::RUBRIC))
        .kid(text(name, Type::Strong).tint(theme::SCRIPT).w(66.))
        .kid(prose(line, Type::Body).tint(theme::SCRIPT).grow())
}

fn at(s: &SiegeFact) -> V2 {
    super::top::place(s.at)
}

/// A siege under way, as a small seal beneath the banners.
fn sieges(c: Common, war: Res<WarFacts>) -> Option<El> {
    if !c.clear() || war.sieges.is_empty() {
        return None;
    }
    let l = &c.me.livery;
    let rows = war.sieges.iter().take(3).map(|s| {
        let may = !s.mine && s.until_offer == 0 && !matches!(s.terms, Terms::Offered { .. } | Terms::Accepted);
        let text_ = match (s.mine, s.terms) {
            (true, _) => format!("{} is cut off by {}", s.name, war.name_of(s.other)),
            (false, Terms::Offered { .. }) => format!("{}: they weigh your terms, {} s", s.name, s.answer_in),
            (false, Terms::Refused { .. }) if s.until_offer > 0 => format!("{}: refused. Ask again in {} s", s.name, s.until_offer),
            (false, _) if s.until_offer > 0 => format!("{} is cut off. Terms in {} s", s.name, s.until_offer),
            (false, _) => format!("{} is cut off", s.name),
        };
        row(space::SMALL)
            .key(s.place)
            .surface(Surface::panel(l))
            .solid()
            .pad(12., 6.)
            .act(UiAction::Look(at(s)))
            .tip(
                Tip::new(if s.mine { "Besieged" } else { "Your siege" }, "No supplies and no new men reach a place cut off. Its garrison lives on what it has.")
                    .deep("After a minute terms may be offered: the garrison leaves with its arms and the place changes hands unburned."),
            )
            .kid(icon(Icon::Castle, 22.).tint(if s.mine { theme::BAD } else { theme::BRASS_LIGHT }))
            .kid(text(text_, Type::Body))
            .when(may, |e| {
                e.kid(kit::button(l, "Offer terms", UiAction::Command(PlayerCommand::OfferTerms { place: s.place })).h(30.).pad(12., 0.))
            })
    });
    let most = {
        let ours = war.banners.iter().filter(|b| b.team == c.me.team).count();
        ours.max(war.banners.len() - ours).min(MAX_PLAYERS)
    };
    let top = 112. + if most > 4 { 24. * (most as f32 - 4.) } else { 0. };
    Some(col(4.).align(AlignItems::Center).pin(Some(c.canvas.crown().0), Some(top), Some(c.canvas.crown().1), None).kids(rows))
}

/// An answered letter, or one whose writer gave up, is no longer open.
fn put_away(war: Res<WarFacts>, mut nav: ResMut<Nav>) {
    let still = match nav.letter {
        None => return,
        Some(Letter::Council(m)) => war.council == Some(m),
        Some(Letter::Help) => war.offer.is_some(),
        Some(Letter::Terms(place)) => war.sieges.iter().any(|s| s.place == place && s.mine && matches!(s.terms, Terms::Offered { .. })),
    };
    if !still {
        nav.letter = None;
    }
}

struct LetterSlot;
struct SiegeSlot;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            put_away.run_if(resource_changed::<WarFacts>),
            letters.pipe(mount::<LetterSlot>).run_if(common_changed.or_else(resource_changed::<WarFacts>)),
            sieges.pipe(mount::<SiegeSlot>).run_if(common_changed.or_else(resource_changed::<WarFacts>)),
        )
            .in_set(crate::Draw),
    );
}
