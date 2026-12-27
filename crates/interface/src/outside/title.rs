use super::{Outside, lobby, settings, setup};
use crate::action::{Page, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Motion, col, el, icon, prose, row, spacer, text};
use crate::kit;
use crate::theme::{self, Livery, Type, space};
use bevy::prelude::*;
use saladin_bridge::Screen;
use saladin_sim::Faction;

/// Whichever page is open, over the world behind it.
pub fn page(o: Outside) -> Option<El> {
    let body = match o.screen.get() {
        Screen::Playing => return None,
        Screen::Loading => loading(&o),
        Screen::Lobby => lobby::room(&o),
        Screen::Menu => match o.nav.page {
            Page::Title => title(&o),
            Page::Skirmish => setup::skirmish(&o),
            Page::Friends => lobby::friends(&o),
            Page::Replays => replays(&o),
            Page::Settings => {
                let l = livery();
                framed(
                    settings::panel(&l, &o.nav, &o.prefs, &o.settings, &o.canvas)
                        .kid(row(0.).kid(spacer()).kid(kit::button(&l, "Done", UiAction::Back))),
                )
            }
        },
    };
    Some(el().cover().solid().modal().kid(body))
}

/// Outside a match nobody has taken a side, so the house colours are used.
pub fn livery() -> Livery {
    Livery::of(Faction::Ayyubid)
}

pub fn framed(body: El) -> El {
    el().cover().centred().fill(theme::NIGHT.with_alpha(0.62)).kid(body)
}

/// A page with its name at the top and the way back.
pub fn sheet(o: &Outside, name: &str, line: &str, tall: f32, body: El, foot: El) -> El {
    let l = livery();
    let w = (o.canvas.size.x - 60.).min(1660.);
    let h = (o.canvas.size.y - 44.).min(tall);
    framed(
        col(space::BASE)
            .size(w, h)
            .surface(Surface::panel(&l).headed(74.).jewelled())
            .shadow(50.)
            .node(|n| n.padding = UiRect::new(px(34), px(34), px(11), px(26)))
            .kid(
                row(space::BASE)
                    .h(54.)
                    .rigid()
                    .kid(kit::icon_button(&l, Icon::Back, 40., UiAction::Back, crate::el::Tip::new("Back", "").keys("Esc")))
                    .kid(text(name, Type::Title).tint(theme::PEARL))
                    .kid(spacer())
                    .kid(text(line, Type::Voice).tint(theme::PEARL)),
            )
            .kid(body.margin(0., 14., 0., 0.).node(|n| {
                n.flex_grow = 1.;
                n.flex_basis = px(0);
                n.min_height = px(0);
            }))
            .kid(foot),
    )
}

fn title(o: &Outside) -> El {
    let l = livery();
    let item = |i: usize, words: &str, line: &str, act: UiAction| {
        let e = col(0.)
            .w(470.)
            .pad(22., 9.)
            .clip()
            .hover_fill(theme::PEARL.with_alpha(0.10))
            .act(act)
            .kid(
                col(0.)
                    .motion(Motion::Rise(80., 0.45 + 0.08 * i as f32))
                    .kid(text(words, Type::Title).px(31.).tint(theme::PEARL).lifted())
                    .kid(text(line, Type::Voice).px(18.5).tint(theme::PEARL_DIM).lifted()),
            );
        if i == 0 { e.first() } else { e }
    };
    let back = o.forms.absent.as_ref().map(|(code, _)| {
        row(space::BASE)
            .aligned_self(AlignSelf::FlexStart)
            .surface(Surface::panel(&l))
            .pad(18., 12.)
            .motion(Motion::Slide(Vec2::new(-30., 0.)))
            .kid(icon(Icon::Net, 30.).tint(theme::WARN))
            .kid(col(0.).kid(text("Your war goes on without you", Type::Strong)).kid(text(format!("Room {code}. A steward minds your realm."), Type::Small)))
            .kid(kit::button(&l, "Ride back", UiAction::Rejoin).surface(Surface::button(&l).chosen(true)))
    });
    let tall = o.canvas.size.y;
    let px = (tall * 0.21).min(230.);
    let name = col(0.)
        .kid(
            el().clip()
                .pad(4., 0.)
                .kid(text("Saladin", Type::Display).px(px).tint(theme::PEARL).spaced(px * 0.012).lifted().motion(Motion::Rise(px * 1.3, 0.1))),
        )
        .kid(
            row(space::BASE)
                .clip()
                .margin(12., 0., 0., 0.)
                .kid(el().size(72., 2.).fill(theme::BRASS))
                .kid(text("The war for the Holy City", Type::Voice).px(30.).tint(theme::BRASS_LIGHT).lifted().motion(Motion::Rise(50., 0.35))),
        );
    let menu = col(2.)
        .kid(item(0, "Skirmish", "Against one lord or seven, on ground you choose", UiAction::Page(Page::Skirmish)))
        .kid(item(1, "With friends", "Open a room, or join one by its code", UiAction::Page(Page::Friends)))
        .kid(item(2, "Chronicles", "Saved wars, and old ones watched again", UiAction::Page(Page::Replays)))
        .kid(item(3, "Settings", "Keys, picture, sound and reading", UiAction::Page(Page::Settings)))
        .kid(item(4, "Quit", "The city will keep", UiAction::Quit));
    let left = (o.canvas.size.x * 0.06).max(70.);
    let moves = o.prefs.motion;
    let wheel = tall * 1.02;
    el().cover()
        .clip()
        .surface(Surface::dusk(0.16, 0.80, 0.94).dusty(moves))
        .kid(el().size(wheel, wheel).pin(Some(left + px * 1.72 - wheel / 2.), Some(tall * 0.36 - wheel / 2.), None, None).surface(Surface::rosette(moves, 0.85)))
        .kid(
            col(0.)
                .justify(JustifyContent::Center)
                .pin(Some(left), Some(0.), None, Some(0.))
                .kid(name)
                .kid(el().h(tall * 0.035).rigid())
                .maybe(back)
                .kid(el().h(8.).rigid())
                .kid(menu),
        )
}

fn loading(o: &Outside) -> El {
    let l = livery();
    let (share, doing) = match &o.catching {
        Some(c) => (c.done as f32 / c.of.max(1) as f32, format!("Living through what you missed: {} of {}", crate::words::clock(c.done), crate::words::clock(c.of))),
        None => (o.loading.share, o.loading.doing.to_string()),
    };
    let lines = [
        "A company that is thirsty has already lost half the battle.",
        "Withdraw before they break. Two withdrawals cost less than one flight.",
        "The City is rarely worth storming. It is always worth starving.",
        "Three layers of wall must be breached three times.",
        "What marches past you is still behind you.",
    ];
    // The same words stay up for the whole of one loading.
    let seed = o.draft.0.map.seed as usize;
    let w = 620.;
    let setup = o.room.state.lobby.as_ref().map_or_else(|| o.draft.0.clone(), |l| l.setup());
    let me = if o.room.state.lobby.is_some() { o.room.state.you } else { setup.seats[0].player };
    let ground = if o.survey.spec.is_some_and(|s| (s.seed, s.theatre) == (setup.map.seed, setup.map.theatre)) {
        let seats: Vec<(Faction, u8, bool)> = setup.seats.iter().enumerate().map(|(i, s)| (s.faction, i as u8, s.player == me)).collect();
        setup::preview(&o.survey, o.prefs.dyes, &seats, (o.canvas.size.y * 0.58).min(660.))
    } else {
        el().centred().size(150., 150.).surface(Surface::medallion(&l, l.accent)).kid(icon(Icon::City, 84.)).kid(
            el().size(172., 172.).pin(Some(-11.), Some(-11.), None, None).surface(Surface::ring(share, 5., theme::BRASS_LIGHT)),
        )
    };
    el().cover().centred().fill(theme::NIGHT).kid(
        col(22.)
            .align(AlignItems::Center)
            .kid(ground)
            .kid(text(if o.catching.is_some() { "You ride back" } else { "The ground is laid" }, Type::Title).px(36.))
            .kid(col(space::SMALL).w(w).kid(kit::bar(&l, None, 10., share, theme::BRASS_LIGHT)).kid(
                row(0.).justify(JustifyContent::Center).kid(text(doing, Type::Small)),
            ))
            .kid(prose(lines[seed % lines.len()], Type::Voice).px(22.).tint(theme::PEARL_DIM).middle().max_w(w)),
    )
}

fn replays(o: &Outside) -> El {
    let l = livery();
    let rows = o.library.kept.iter().enumerate().map(|(i, s)| {
        row(space::BASE)
            .key(i as u64)
            .h(66.)
            .rigid()
            .pad(20., 0.)
            .surface(Surface::quiet(&l))
            .when(s.opens, |e| e.act(UiAction::Open(s.path.clone())))
            .kid(icon(if s.recorded { Icon::Eye } else { Icon::Pin }, 28.).tint(theme::BRASS_LIGHT))
            .kid(col(0.).grow().kid(text(s.title.clone(), Type::Strong).px(18.)).kid(text(s.detail.clone(), Type::Small)))
            .kid(match (s.opens, s.recorded) {
                (false, _) => text("From another version of the game", Type::Small).tint(theme::PEARL_DIM),
                (_, true) => text("Watch", Type::Strong).tint(theme::BRASS_LIGHT),
                (_, false) => text("Take up again", Type::Strong).tint(theme::BRASS_LIGHT),
            })
    });
    let body = if o.library.kept.is_empty() {
        col(0.).centred().kid(text("No war of yours has been written down yet.", Type::Voice))
    } else {
        col(6.).scrolls().kids(rows)
    };
    sheet(o, "Chronicles", "Saved wars, and old ones watched again", 720., body, row(0.))
}
