use super::Outside;
use super::title::{livery, sheet};
use crate::action::{Draft, Field, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Tip, col, el, icon, image, prose, row, spacer, text};
use crate::ground::Survey;
use crate::hud::map::label;
use crate::kit;
use crate::places::{PlaceKind, lettered, written};
use crate::theme::{self, Dyes, Livery, Side, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_protocol::{Control, SeatSetup};
use saladin_sim::rules::MAX_PLAYERS;
use saladin_sim::{Difficulty, Faction, MAX_TEAMS, Persona, SiteKind, Theatre};

/// The vellum map, with the names of its places and where each side begins.
pub fn preview(survey: &Survey, dyes: Dyes, seats: &[(Faction, u8, bool)], side: f32) -> El {
    let l = livery();
    let n = survey.size.max(1.);
    let at = |tx: i32, ty: i32| Vec2::new(tx as f32 + 0.5, ty as f32 + 0.5) / n * side;
    // Cities are named first, then villages; what will not fit stays a mark.
    let mut order: Vec<usize> = (0..survey.places.len()).collect();
    order.sort_by_key(|&i| match survey.places[i].kind {
        PlaceKind::Site(SiteKind::City) => 0,
        PlaceKind::Site(SiteKind::Village) => 1,
        PlaceKind::Site(SiteKind::Khan) => 2,
        _ => 3,
    });
    let mark = |kind: SiteKind| if kind == SiteKind::City { (32., 18.) } else { (19., 13.5) };
    let marks = survey.places.iter().filter_map(|p| match p.kind {
        PlaceKind::Site(kind) => Some((at(p.at.tx, p.at.ty), mark(kind).0 - 4.)),
        _ => None,
    });
    let shields = survey.seats.iter().map(|t| (at(t.tx, t.ty), 32.));
    let written_at = lettered(side, marks.chain(shields), order.iter().map(|&i| {
        let p = &survey.places[i];
        let PlaceKind::Site(kind) = p.kind else { return (Vec2::splat(-99.), 0., Vec2::ZERO) };
        let (size, px) = mark(kind);
        (at(p.at.tx, p.at.ty), size, written(&p.name, px))
    }));
    let sites = order.iter().filter_map(|&i| {
        let p = &survey.places[i];
        let PlaceKind::Site(kind) = p.kind else { return None };
        let city = kind == SiteKind::City;
        let (device, ..) = words::site(kind);
        let (size, _) = mark(kind);
        let spot = at(p.at.tx, p.at.ty);
        let w = 60.;
        Some(
            col(0.)
                .key(i as u64)
                .w(w)
                .align(AlignItems::Center)
                .pin(Some((spot.x - w / 2.).round()), Some((spot.y - size / 2.).round()), None, None)
                .kid(icon(device, size).tint(if city { theme::RUBRIC } else { theme::SCRIPT })),
        )
    });
    let names = order.iter().zip(written_at).filter_map(|(&i, at)| {
        let p = &survey.places[i];
        let PlaceKind::Site(kind) = p.kind else { return None };
        Some(label(1000 + i as u64, at?, text(p.name.clone(), Type::Strong).px(mark(kind).1).tint(theme::SCRIPT)))
    });
    let starts = survey.seats.iter().zip(seats).enumerate().map(|(i, (t, (faction, seat, mine)))| {
        let spot = at(t.tx, t.ty);
        let size = if *mine { 38. } else { 30. };
        let dye = dyes.of(*seat, if *mine { Side::Mine } else { Side::Enemy });
        el().centred()
            .key(500 + i as u64)
            .size(size, size * 1.14)
            .pin(Some((spot.x - size / 2.).round()), Some((spot.y - size * 0.57).round()), None, None)
            .surface(Surface::shield(&Livery::of(*faction), dye, *seat).lit(*mine))
            .shadow(8.)
    });
    let blank = survey.spec.is_none();
    el().centred()
        .rigid()
        .surface(Surface::panel(&l))
        .pad(9., 9.)
        .kid(
            el().size(side, side)
                .rigid()
                .clip()
                .fill(theme::VELLUM.darker(0.12))
                .when(!blank, |e| {
                    e.kid(image(survey.picture.clone(), side, side).pin(Some(0.), Some(0.), None, None)).kids(sites)
                .kids(names).kids(starts)
                })
                .when(survey.busy, |e| {
                    e.kid(
                        row(0.).centred().cover().fill(theme::NIGHT.with_alpha(0.35)).kid(
                            row(space::SMALL)
                                .pad(18., 10.)
                                .round(5.)
                                .fill(theme::NIGHT.with_alpha(0.85))
                                .kid(icon(Icon::Clock, 20.).tint(theme::BRASS_LIGHT))
                                .kid(text("The scouts are drawing this ground", Type::Voice)),
                        ),
                    )
                }),
        )
}

pub fn theatres(l: &Livery, now: Theatre, act: impl Fn(Theatre) -> UiAction, may: bool) -> El {
    row(5.).kids(Theatre::ALL.iter().map(|&t| {
        let (name, line) = words::theatre(t);
        kit::choice(l, name, t == now, act(t)).h(40.).grow().pad(4., 0.).shut(!may && t != now).tip(Tip::new(name, line))
    }))
}

/// One of a few, stepping through them with the arrows at either side.
pub fn cycle(l: &Livery, words: &str, w: f32, back: UiAction, on: UiAction, tip: Tip, may: bool) -> El {
    let arrow = |device: Icon, act: UiAction| el().centred().size(24., 30.).rigid().round(3.).hover_fill(theme::PEARL.with_alpha(0.12)).act(act).kid(icon(device, 12.).tint(theme::BRASS_LIGHT));
    row(0.)
        .w(w)
        .h(34.)
        .rigid()
        .surface(Surface::well(l))
        .tip(tip)
        .when(may, |e| e.kid(arrow(Icon::Back, back)))
        .kid(row(0.).grow().justify(JustifyContent::Center).kid(text(words, Type::Body)))
        .when(may, |e| e.kid(arrow(Icon::Forward, on)))
}

pub fn next<T: Copy + PartialEq>(all: &[T], now: T, by: isize) -> T {
    let i = all.iter().position(|v| *v == now).unwrap_or(0) as isize;
    all[(i + by).rem_euclid(all.len() as isize) as usize]
}

pub const TEAMS: [&str; MAX_TEAMS as usize] = ["First", "Second", "Third", "Fourth"];

fn seat(o: &Outside, l: &Livery, i: usize, s: &SeatSetup, seats: usize) -> El {
    let dye = o.prefs.dyes.of(i as u8, if i == 0 { Side::Mine } else { Side::Enemy });
    let mine = i == 0;
    let faction = s.faction;
    let other = if faction == Faction::Ayyubid { Faction::Crusader } else { Faction::Ayyubid };
    let teams: Vec<u8> = (0..MAX_TEAMS).collect();
    let team = cycle(
        l,
        TEAMS[usize::from(s.team)],
        112.,
        UiAction::Draft(Draft::Team(i, next(&teams, s.team, -1))),
        UiAction::Draft(Draft::Team(i, next(&teams, s.team, 1))),
        Tip::new("Banner", "Those under one banner share sight, passage and victory."),
        true,
    );
    let side = cycle(
        l,
        words::faction(faction),
        128.,
        UiAction::Draft(Draft::Faction(i, other)),
        UiAction::Draft(Draft::Faction(i, other)),
        Tip::new(words::faction(faction), words::faction_line(faction)),
        true,
    );
    let name = if mine { o.settings.player_name.trim() } else { s.name.as_str() };
    let name = if name.is_empty() { "You" } else { name };
    let mut line = row(space::SMALL)
        .key(s.player)
        .h(54.)
        .rigid()
        .pad(12., 0.)
        .round(4.)
        .fill(theme::PEARL.with_alpha(if mine { 0.09 } else { 0.04 }))
        .kid(kit::seat_shield(faction, dye, i as u8, 34.))
        .kid(text(name, Type::Strong).px(18.).w(116.).clip())
        .kid(side)
        .kid(team);
    if let Control::Bot { difficulty, persona } = s.control {
        let (dn, dl) = words::difficulty(difficulty);
        let (pn, pl) = words::persona(persona);
        line = line
            .kid(cycle(
                l,
                pn,
                124.,
                UiAction::Draft(Draft::Persona(i, next(Persona::ALL, persona, -1))),
                UiAction::Draft(Draft::Persona(i, next(Persona::ALL, persona, 1))),
                Tip::new(pn, pl),
                true,
            ))
            .kid(cycle(
                l,
                dn,
                118.,
                UiAction::Draft(Draft::Difficulty(i, next(Difficulty::ALL, difficulty, -1))),
                UiAction::Draft(Draft::Difficulty(i, next(Difficulty::ALL, difficulty, 1))),
                Tip::new(dn, dl),
                true,
            ))
            .kid(spacer())
            .when(seats > 2, |e| {
                e.kid(kit::icon_button(l, Icon::Close, 30., UiAction::Draft(Draft::DropLord(i)), Tip::new("Send him home", "")))
            });
    } else {
        line = line.kid(prose(words::faction_line(faction), Type::Voice).px(16.).tint(theme::PEARL_DIM).grow());
    }
    line
}

pub fn skirmish(o: &Outside) -> El {
    let l = livery();
    let setup = &o.draft.0;
    let side = (o.canvas.size.y - 238.).min(752.).min(o.canvas.size.x * 0.40);
    let split = setup.seats.iter().any(|s| s.team != setup.seats[0].team);
    let (_, line) = words::theatre(setup.map.theatre);
    let seats = setup.seats.iter().enumerate().map(|(i, s)| seat(o, &l, i, s, setup.seats.len()));
    let starts: Vec<(Faction, u8, bool)> = setup.seats.iter().enumerate().map(|(i, s)| (s.faction, i as u8, i == 0)).collect();
    let left = col(space::BASE)
        .grow()
        .tall()
        .kid(kit::section("The ground"))
        .kid(theatres(&l, setup.map.theatre, |t| UiAction::Draft(Draft::Theatre(t)), true))
        .kid(prose(line, Type::Voice).tint(theme::PEARL_DIM))
        .kid(
            row(space::SMALL)
                .kid(text("Map number", Type::Body).tint(theme::PEARL_DIM))
                .kid(kit::field(&l, Field::Seed, &o.forms.seed, 20, "any word or number", 210.))
                .kid(
                    row(6.)
                        .centred()
                        .h(42.)
                        .pad(16., 0.)
                        .surface(Surface::button(&l))
                        .act(UiAction::Draft(Draft::Roll))
                        .tip(Tip::new("Another ground", "The same number always lays the same map."))
                        .kid(icon(Icon::Dice, 22.))
                        .kid(text("Roll", Type::Strong)),
                ),
        )
        .kid(kit::section("Who rides"))
        .kid(col(5.).scrolls().kids(seats).when(setup.seats.len() < MAX_PLAYERS, |e| {
            e.kid(
                row(space::SMALL)
                    .key(99)
                    .h(44.)
                    .rigid()
                    .pad(16., 0.)
                    .round(4.)
                    .edge(1., theme::BRASS.with_alpha(0.35))
                    .hover_fill(theme::PEARL.with_alpha(0.08))
                    .act(UiAction::Draft(Draft::AddLord))
                    .kid(icon(Icon::Plus, 18.).tint(theme::BRASS_LIGHT))
                    .kid(text("Another lord", Type::Strong).tint(theme::BRASS_LIGHT)),
            )
        }));
    let right = col(space::SMALL).rigid().kid(preview(&o.survey, o.prefs.dyes, &starts, side));
    let foot = row(space::BASE)
        .rigid()
        .kid(prose(
            if split { "Bots play by your rules, with your sight and your goods." } else { "Everybody rides under one banner. Give somebody another." },
            Type::Voice,
        ).tint(if split { theme::PEARL_DIM } else { theme::WARN }).grow())
        .kid(kit::grand(&l, "To war", UiAction::BeginSkirmish).shut(!split).first());
    sheet(o, "Skirmish", "One map, one war", 1000., row(26.).align(AlignItems::Stretch).kid(left).kid(right), foot)
}
