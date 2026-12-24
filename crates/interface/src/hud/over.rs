//! What covers the field: the menu, leaving, and the story of a finished match.

use super::aside::Aside;
use super::{Common, common_changed};
use crate::action::{Chart, Overlay, ResultsTab, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Motion, Tip, col, el, icon, prose, row, spacer, text};
use crate::facts::past::{EVERY, Past, Remembered, Sample};
use crate::facts::war::{Banner, WarFacts};
use crate::ground::Ground;
use crate::kit;
use crate::layout::Canvas;
use crate::mount::mount;
use crate::outside::settings;
use crate::raster::{self, Curve};
use crate::theme::{self, Side, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_bridge::{Link, Outcome, Settings};
use saladin_protocol::{Event, GameId, Mind, Realm, Tally, TICKS_PER_SECOND};
use saladin_sim::mind::Thought;
use saladin_sim::planner::voice;
use saladin_sim::SiteKind;

fn menu(c: &Common, link: &Link, saved: Option<u64>) -> El {
    let l = &c.me.livery;
    let item = |device: Icon, words: &str, act: UiAction, first: bool| {
        let e = row(space::BASE)
            .h(48.)
            .wide()
            .pad(20., 0.)
            .surface(Surface::quiet(l))
            .act(act)
            .kid(icon(device, 24.).tint(theme::BRASS_LIGHT))
            .kid(text(words, Type::Strong).px(18.));
        if first { e.first() } else { e }
    };
    kit::titled(l, "The match", Icon::Menu, None)
        .w(380.)
        .kid(item(Icon::Play, "Return to the field", UiAction::Lower, true))
        .when(!link.networked, |e| {
            let save = item(Icon::Seal, "Save", UiAction::Save, false).maybe(saved.map(|at| {
                row(5.)
                    .grow()
                    .justify(JustifyContent::FlexEnd)
                    .kid(icon(Icon::Check, 18.).tint(theme::GOOD))
                    .kid(text(format!("Saved at {}", words::clock(at)), Type::Strong).px(16.).tint(theme::GOOD))
            }));
            e.kid(save).kid(item(Icon::Book, "Load the last save", UiAction::Load, false))
        })
        .kid(item(Icon::Gear, "Settings", UiAction::Raise(Overlay::Settings), false))
        .kid(item(Icon::Back, "Leave the match", UiAction::Raise(Overlay::ConfirmLeave), false))
        .kid(item(Icon::Close, "Quit the game", UiAction::Quit, false))
        .kid(prose(
            if link.networked { "The war goes on while you are here." } else { "The war waits for you." },
            Type::Voice,
        ).px(17.).tint(theme::PEARL_DIM))
}

fn leave(c: &Common, link: &Link, saved: Option<u64>) -> El {
    let l = &c.me.livery;
    let alone = !link.networked;
    kit::titled(l, "Leave the match?", Icon::Back, None)
        .w(470.)
        .kid(prose(
            match saved {
                _ if !alone => "A steward will mind your realm. You can come back with the same code while the match lasts.".to_string(),
                Some(at) => format!("Saved at {}. What came after is lost.", words::clock(at)),
                None => "This match has not been saved, and will be lost.".into(),
            },
            Type::Body,
        ))
        .kid(
            row(space::BASE)
                .justify(JustifyContent::FlexEnd)
                .kid(kit::button(l, "Stay", UiAction::Lower).first())
                .when(!alone && !c.me.fallen, |e| {
                    e.kid(kit::quiet(l, "Give up the war", UiAction::Command(saladin_protocol::PlayerCommand::Capitulate)))
                })
                .kid(kit::quiet(l, "Leave", UiAction::Leave)),
        )
}

/// Pictures of the graphs, drawn when a match ends and not each time one looks.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Graphs {
    drawn: Option<(Chart, usize, crate::theme::Dyes, UVec2)>,
    picture: Handle<Image>,
    top: i32,
    minutes: i32,
}

fn value(s: &Sample, c: Chart) -> i32 {
    match c {
        Chart::Cause => s.cause,
        Chart::Strength => s.strength / 100,
        Chart::People => s.people,
        Chart::Food => s.food,
        Chart::Gold => s.gold,
    }
}

/// Width of the figures beside the story.
const TABLE: f32 = 372.;

fn leaf_size(canvas: &Canvas) -> Vec2 {
    Vec2::new((canvas.size.x - 60.).min(1640.), (canvas.size.y - 60.).min(900.))
}

fn graph_size(c: &Common) -> (Chart, Vec2) {
    let leaf = leaf_size(&c.canvas);
    match c.nav.results {
        ResultsTab::Graphs => (c.nav.chart, Vec2::new(leaf.x - 124., leaf.y - 390.)),
        _ => (Chart::Cause, Vec2::new(TABLE, 150.)),
    }
}

fn draw_graph(c: Common, past: Res<Past>, war: Res<WarFacts>, mut graphs: ResMut<Graphs>, mut images: ResMut<Assets<Image>>) {
    let (chart, size) = graph_size(&c);
    let px = (size * 2.).as_uvec2();
    let want = (chart, past.length(), c.prefs.dyes, px);
    let shown = matches!(c.nav.results, ResultsTab::Graphs | ResultsTab::Story);
    if c.nav.overlay != Some(Overlay::Results) || !shown || graphs.drawn == Some(want) {
        return;
    }
    let curves: Vec<Curve> = past
        .samples
        .iter()
        .filter_map(|(id, s)| {
            let b = war.banner(*id)?;
            Some(Curve {
                values: s.iter().map(|s| value(s, chart)).collect(),
                colour: theme::field_of(c.prefs.dyes.of(b.seat, b.side)).lighter(0.10),
                dashed: b.side == Side::Enemy,
                mine: b.id == c.me.id,
            })
        })
        .collect();
    let most = curves.iter().flat_map(|c| c.values.iter().copied()).max().unwrap_or(0);
    let top = if chart == Chart::Cause { 1000 } else { raster::ceiling(most) };
    let turn = turning(&c, &past, &war).map(|t| t as f32 / (past.length().max(2) as u64 - 1) as f32 / EVERY as f32);
    let image = raster::chart(px.x, px.y, &curves, top, turn, theme::PEARL_FAINT.with_alpha(0.55));
    *graphs = Graphs { drawn: Some(want), picture: images.add(image), top, minutes: (past.length().saturating_sub(1) as u64 * EVERY / TICKS_PER_SECOND / 60) as i32 };
}

fn foe(war: &WarFacts, me: u64) -> Option<&Banner> {
    war.banners.iter().filter(|b| b.side == Side::Enemy && b.id != me).max_by_key(|b| b.cause)
}

fn turning(c: &Common, past: &Past, war: &WarFacts) -> Option<u64> {
    past.turning_point(c.me.id, foe(war, c.me.id)?.id)
}

/// Lines that a leaf holds without scrolling.
const MOST: usize = 10;

struct Line {
    at: u64,
    icon: Icon,
    words: String,
    place: Option<Vec2>,
}

/// The match in a few paragraphs. Only what changed it, in the order it came.
fn story(c: &Common, war: &WarFacts, past: &Past, won: bool) -> Vec<Line> {
    let me = c.me.id;
    let name = |id: u64| if id == me { "You".to_string() } else { war.name_of(id).to_string() };
    let site = |id: u64| war.site(id).map_or("a place", |s| s.name.as_str()).to_string();
    let kind = |id: u64| war.site(id).map(|s| s.kind);
    let mine = |id: u64| war.banner(id).is_some_and(|b| b.team == c.me.team);
    let company = |id: u64| past.companies.get(&id).map(|r| (r.owner, words::company_name(r.kind, r.number)));
    let ground = |id: u64| war.site(id).map(|s| Vec2::new(s.at.tx as f32 + 0.5, s.at.ty as f32 + 0.5));
    let mut out: Vec<Line> = Vec::new();
    let mut add = |at: u64, icon: Icon, words: String, place: Option<Vec2>| out.push(Line { at, icon, words, place });
    let mut lost: Vec<(u64, String, Option<Vec2>)> = Vec::new();
    let mut city = 0;
    let mut first_land = false;
    for &(t, e) in &past.events {
        match e {
            Event::SiteTaken { site: s, by } if kind(s) == Some(SiteKind::City) => {
                if by != city {
                    city = by;
                    add(t, Icon::City, format!("{} entered {}.", name(by), site(s)), ground(s));
                }
            }
            Event::SiteTaken { site: s, by } if by == me && !first_land => {
                first_land = true;
                add(t, Icon::Village, format!("{} opened its gate to you, the first of your land.", site(s)), ground(s));
            }
            Event::CommanderDown { player, by } => {
                let who = if player == me { "You were".into() } else { format!("{} was", name(player)) };
                let by = if by == me { "you".into() } else { name(by) };
                add(t, Icon::Captive, format!("{who} taken by {by}, and 250 Cause went with it."), None);
            }
            Event::Shattered { company: id } => {
                if let Some((owner, n)) = company(id)
                    && owner == me
                {
                    lost.push((t, n, past.companies.get(&id).and_then(|r| r.at)));
                }
            }
            Event::TermsAnswered { place, accepted: true } => add(t, Icon::WhiteFlag, "A garrison marched out under terms.".into(), ground(place)),
            Event::RealmFell { player } => add(
                t,
                Icon::Skull,
                match (player == me, mine(player)) {
                    (true, _) => "Your host dissolved.".into(),
                    (_, true) => format!("{} fell, and you fought on without him.", name(player)),
                    _ => format!("The host of {} dissolved.", name(player)),
                },
                None,
            ),
            _ => {}
        }
    }
    // Losses close together are one battle.
    let mut i = 0;
    while i < lost.len() {
        let t = lost[i].0;
        let n = lost[i..].iter().take_while(|(u, ..)| *u < t + 90 * TICKS_PER_SECOND).count();
        let named = lost[i..i + n].iter().take(2).map(|(_, n, _)| format!("the {n}")).collect::<Vec<_>>().join(" and ");
        let more = if n > 2 { format!(" and {} more", n - 2) } else { String::new() };
        add(t, Icon::Broken, format!("You lost {named}{more}."), lost[i].2);
        i += n;
    }
    if let Some(t) = turning(c, past, war) {
        let words = if won { "Here the war turned. From this moment your Cause outlasted theirs." } else { "Here the war turned, and it did not turn back." };
        add(t, Icon::Crown, words.into(), None);
    }
    out.sort_by_key(|l| l.at);
    if out.len() > MOST {
        // Keep the ends and the turn; thin out the losses between them.
        while out.len() > MOST {
            match out.iter().position(|l| l.icon == Icon::Broken) {
                Some(i) => {
                    out.remove(i);
                }
                None => {
                    out.remove(out.len() / 2);
                }
            }
        }
    }
    out
}

fn figures(tallies: &[(u64, Tally)], past: &Past, b: &Banner) -> [String; 5] {
    let t = tallies.iter().find(|(id, _)| *id == b.id).map(|(_, t)| *t).unwrap_or_default();
    let most = past.samples.iter().find(|(id, _)| *id == b.id).and_then(|(_, s)| s.iter().map(|s| s.people).max()).unwrap_or(0);
    [t.slain.to_string(), t.lost.to_string(), t.raised.to_string(), most.to_string(), t.gathered.to_string()]
}

#[derive(bevy::ecs::system::SystemParam)]
struct Ended<'w, 's> {
    past: Res<'w, Past>,
    war: Res<'w, WarFacts>,
    graphs: Res<'w, Graphs>,
    ground: Res<'w, Ground>,
    outcome: Res<'w, Outcome>,
    link: Res<'w, Link>,
    settings: Res<'w, Settings>,
    aside: Res<'w, Aside>,
    tallies: Query<'w, 's, (&'static GameId, &'static Tally), With<Realm>>,
    minds: Query<'w, 's, (&'static GameId, &'static Mind)>,
}

fn results(c: &Common, e: &Ended) -> El {
    let l = &c.me.livery;
    let won = *e.outcome == Outcome::Won;
    let title = match *e.outcome {
        Outcome::Won => "The day is yours",
        Outcome::Lost => "The Cause is spent",
        Outcome::Watched => "The war is over",
        Outcome::Undecided => "So far",
    };
    let ended = e.war.seconds * TICKS_PER_SECOND;
    let tab = |t: ResultsTab, words: &str| kit::choice(l, words, c.nav.results == t, UiAction::ResultsTab(t)).h(38.).pad(20., 0.);
    let tallies: Vec<(u64, Tally)> = e.tallies.iter().map(|(id, t)| (id.0, *t)).collect();
    let body = match c.nav.results {
        ResultsTab::Story => told(c, e, &tallies, won),
        ResultsTab::Graphs => graphs(c, e),
        ResultsTab::Minds => minds(c, e),
        ResultsTab::Companies => honours(c, e),
    };
    col(space::BASE)
        .surface(Surface::panel(l).headed(64.).jewelled())
        .shadow(44.)
        .solid()
        .size(leaf_size(&c.canvas).x, leaf_size(&c.canvas).y)
        .node(|n| n.padding = UiRect::new(px(30), px(30), px(9), px(24)))
        .motion(Motion::Slide(Vec2::new(0., 40.)))
        .kid(
            row(space::BASE)
                .h(48.)
                .kid(icon(if won { Icon::Crown } else { Icon::Standard }, 34.).tint(theme::BRASS_LIGHT))
                .kid(text(title, Type::Title).tint(theme::PEARL))
                .kid(spacer())
                .kid(text(format!("Fought for {}", words::clock(ended)), Type::Voice).tint(theme::PEARL)),
        )
        .kid(
            row(5.)
                .margin(0., 8., 0., 0.)
                .kid(tab(ResultsTab::Story, "The story").first())
                .kid(tab(ResultsTab::Graphs, "Over time"))
                .kid(tab(ResultsTab::Minds, "What they were thinking"))
                .kid(tab(ResultsTab::Companies, "Roll of honour")),
        )
        .kid(body.node(|n| {
            n.flex_grow = 1.;
            n.min_height = px(0);
        }))
        .kid(
            row(space::BASE)
                .kid(kit::quiet(l, "Look over the field", UiAction::Lower))
                .kid(spacer())
                .kid(kit::button(l, "Back to the title", UiAction::Leave)),
        )
}

/// The ground it was fought over, with a number where each line of the story
/// took place.
fn field(c: &Common, e: &Ended, lines: &[Line], side: f32) -> El {
    let l = &c.me.livery;
    let n = e.ground.size.max(1.);
    let sites = e.war.sites.iter().map(|s| {
        let at = Vec2::new(s.at.tx as f32 + 0.5, s.at.ty as f32 + 0.5) / n * side;
        let size = if s.kind == SiteKind::City { 30. } else { 18. };
        let tint = e.war.banner(s.owner).map_or(theme::SCRIPT, |b| theme::field_of(c.prefs.dyes.of(b.seat, b.side)));
        icon(words::site(s.kind).0, size).tint(tint).key(s.id).pin(Some((at.x - size / 2.).round()), Some((at.y - size / 2.).round()), None, None)
    });
    // Those that fell together are set side by side.
    let mut put: Vec<Vec2> = Vec::new();
    let marks = lines.iter().enumerate().filter_map(|(i, line)| {
        let mut at = line.place? / n * side + Vec2::new(0., -20.);
        while put.iter().any(|p| p.distance(at) < 23.) {
            at.x += 24.;
        }
        at = at.clamp(Vec2::splat(13.), Vec2::splat(side - 13.));
        put.push(at);
        Some(number(i).pin(Some((at.x - 12.).round()), Some((at.y - 12.).round()), None, None).key(1 << 40 | i as u64).tip(Tip::new(words::clock(line.at), line.words.clone())))
    });
    el().rigid().surface(Surface::panel(l)).pad(9., 9.).aligned_self(AlignSelf::FlexStart).kid(
        el().size(side, side)
            .rigid()
            .clip()
            .kid(crate::el::image(e.ground.scribed.clone(), side, side).pin(Some(0.), Some(0.), None, None))
            .kids(sites)
            .kids(marks),
    )
}

fn number(i: usize) -> El {
    row(0.)
        .centred()
        .size(24., 24.)
        .rigid()
        .round(12.)
        .fill(theme::RUBRIC)
        .edge(1.5, theme::VELLUM)
        .kid(text((i + 1).to_string(), Type::Strong).px(14.5).tint(theme::VELLUM))
}

fn told(c: &Common, e: &Ended, tallies: &[(u64, Tally)], won: bool) -> El {
    let l = &c.me.livery;
    let lines = story(c, &e.war, &e.past, won);
    let turn = turning(c, &e.past, &e.war);
    let size = leaf_size(&c.canvas);
    let side = (size.x - TABLE - 660.).min(size.y - 230.);
    let map = field(c, e, &lines, side);
    let quiet = lines.is_empty();
    let told = lines.into_iter().enumerate().map(|(i, line)| {
        let loud = Some(line.at) == turn && line.icon == Icon::Crown;
        row(space::BASE)
            .kid(text(words::clock(line.at), Type::Voice).px(19.).tint(theme::SCRIPT_DIM).w(50.))
            .kid(icon(line.icon, 23.).tint(theme::RUBRIC))
            .kid(prose(line.words, Type::Voice).px(if loud { 23. } else { 21. }).tint(if loud { theme::RUBRIC } else { theme::SCRIPT }).grow())
            .when(line.place.is_some(), |e| e.kid(number(i)))
    });
    let leaf = col(9.)
        .surface(Surface::vellum(l).illuminated())
        .pad(42., 40.)
        .grow()
        .tall()
        .when(quiet, |e| e.kid(kit::ink("It ended before anybody could write of it.", Type::Voice)))
        .kid(col(14.).scrolls().kids(told));
    let head = row(0.).rigid().kid(spacer()).kids(["Slain", "Lost", "Raised", "People", "Goods"].map(|w| row(0.).w(56.).justify(JustifyContent::FlexEnd).kid(text(w, Type::Small).px(14.5))));
    let table = e.war.banners.iter().map(|b| {
        col(3.)
            .key(b.id)
            .rigid()
            .pad(10., 8.)
            .round(4.)
            .fill(if b.id == c.me.id { theme::PEARL.with_alpha(0.07) } else { Color::NONE })
            .kid(
                row(space::SMALL)
                    .kid(kit::shield(l, c.prefs.dyes, b, 34.))
                    .kid(text(b.name.clone(), Type::Strong).px(19.))
                    .kid(spacer())
                    .kid(text(if b.fallen { "fallen".into() } else { format!("{} Cause left", b.cause) }, Type::Small)),
            )
            .kid(row(0.).kid(spacer()).kids(figures(tallies, &e.past, b).map(|n| row(0.).w(56.).justify(JustifyContent::FlexEnd).kid(text(n, Type::Strong)))))
    });
    let course = col(4.)
        .rigid()
        .act(UiAction::ResultsTab(ResultsTab::Graphs))
        .tip(Tip::new("The Cause of each side, over time", "Press for the other graphs."))
        .kid(text("How the Cause ran", Type::Small))
        .kid(el().size(TABLE, 150.).surface(Surface::well(l)).kid(crate::el::image(e.graphs.picture.clone(), TABLE, 150.)));
    row(18.)
        .align(AlignItems::Stretch)
        .kid(leaf)
        .when(side >= 300., |e| e.kid(map))
        .kid(col(4.).w(TABLE).rigid().kid(head).kid(col(3.).grow_tall().scrolls().kids(table)).kid(course))
}

fn graphs(c: &Common, e: &Ended) -> El {
    let l = &c.me.livery;
    let charts = [
        (Chart::Cause, "Cause"),
        (Chart::Strength, "Strength of the host"),
        (Chart::People, "People"),
        (Chart::Food, "Food in store"),
        (Chart::Gold, "Gold"),
    ];
    let g = &*e.graphs;
    let (_, size) = graph_size(c);
    let marks = (0..=4).rev().map(|q| row(0.).w(48.).justify(JustifyContent::FlexEnd).kid(text((g.top * q / 4).to_string(), Type::Small)));
    let step = (g.minutes / 6).max(1);
    let minutes = (0..=g.minutes).step_by(step as usize).map(|m| {
        text(if m == 0 { "start".into() } else { format!("{m} min") }, Type::Small)
            .pin(Some(m as f32 / g.minutes.max(1) as f32 * (size.x - 40.)), Some(0.), None, None)
    });
    let legend = e.war.banners.iter().map(|b| {
        let dye = theme::field_of(c.prefs.dyes.of(b.seat, b.side)).lighter(0.10);
        // The same stroke as in the graph.
        let stroke = row(4.).w(34.).kids(if b.side == Side::Enemy {
            vec![el().size(12., 4.).fill(dye), el().size(12., 4.).fill(dye)]
        } else {
            vec![el().size(30., if b.id == c.me.id { 6. } else { 4. }).fill(dye)]
        });
        row(6.).key(b.id).kid(stroke).kid(kit::shield(l, c.prefs.dyes, b, 20.)).kid(text(b.name.clone(), Type::Body))
    });
    let turn = turning(c, &e.past, &e.war);
    col(space::BASE)
        .kid(kit::choices(l, c.nav.chart, &charts, UiAction::Chart))
        .kid(
            row(space::SMALL)
                .align(AlignItems::Stretch)
                .kid(col(0.).h(size.y).justify(JustifyContent::SpaceBetween).kids(marks))
                .kid(el().size(size.x, size.y).rigid().surface(Surface::well(l)).kid(crate::el::image(g.picture.clone(), size.x, size.y))),
        )
        .kid(el().h(20.).w(size.x).margin(56., 0., 0., 0.).kids(minutes))
        .kid(row(22.).margin(56., 0., 0., 0.).kids(legend))
        .maybe(turn.map(|t| {
            prose(format!("The dotted line at {} marks where the lead changed hands for the last time.", words::clock(t)), Type::Voice)
                .px(17.)
                .tint(theme::PEARL_DIM)
                .margin(56., 0., 0., 0.)
        }))
}

fn thought(war: &WarFacts, whose: u64, t: &Thought) -> El {
    let (device, name) = words::goal(t.goal);
    row(space::SMALL)
        .rigid()
        .align(AlignItems::FlexStart)
        .kid(text(words::clock(t.tick), Type::Small).w(42.).margin(0., 3., 0., 0.))
        .kid(icon(device, 22.).tint(theme::BRASS_LIGHT))
        .kid(
            col(0.).grow().kid(text(name, Type::Strong)).kid(
                prose(war.aloud(whose, |n| voice::thought(t, n)), Type::Voice).px(16.5).tint(theme::PEARL_DIM),
            ),
        )
}

/// How wrong was he about me? The mind each bot had, open now that it is over.
fn minds(c: &Common, e: &Ended) -> El {
    let l = &c.me.livery;
    let mut open: Vec<(&Banner, &Mind)> = e.minds.iter().filter_map(|(id, m)| Some((e.war.banner(id.0)?, m))).collect();
    open.sort_by_key(|(b, _)| (b.side != Side::Enemy, b.seat));
    let n = open.len();
    let columns = open.into_iter().take(3).map(|(b, m)| {
        let persona = match b.control {
            saladin_protocol::Control::Bot { persona, .. } => words::persona(persona).0,
            saladin_protocol::Control::Human => "Steward",
        };
        col(space::SMALL)
            .key(b.id)
            .grow()
            .tall()
            .surface(Surface::well(l))
            .pad(16., 14.)
            .kid(
                row(space::SMALL)
                    .kid(kit::shield(l, c.prefs.dyes, b, 34.))
                    .kid(col(0.).kid(text(b.name.clone(), Type::Heading)).kid(text(persona, Type::Small))),
            )
            .kid(col(11.).scrolls().kids(m.journal.iter().rev().take(24).rev().map(|t| thought(&e.war, b.id, t))))
    });
    let body = row(space::BASE).align(AlignItems::Stretch);
    if n == 0 {
        return body.kid(prose("Everybody in this war was a person, and what they thought is theirs to tell.", Type::Voice));
    }
    body.kids(columns)
}

fn honours(c: &Common, e: &Ended) -> El {
    let l = &c.me.livery;
    let mut roll: Vec<&Remembered> = e.past.companies.values().filter(|r| r.owner == c.me.id && saladin_sim::company_def(r.kind).men > 1).collect();
    roll.sort_by_key(|r| (std::cmp::Reverse(r.honours), std::cmp::Reverse(r.kills), r.kind as u8, r.number));
    let Some((first, rest)) = roll.split_first() else {
        return col(0.).kid(prose("No company was raised in this war.", Type::Voice));
    };
    let fate = |r: &Remembered| r.gone.map_or_else(|| "Stood to the end".to_string(), |t| format!("Left the field at {}", words::clock(t)));
    let stars = |r: &Remembered, size: f32| (0..r.honours).map(|_| icon(Icon::Star, size).tint(theme::BRASS_LIGHT)).collect::<Vec<_>>();
    let dye = c.prefs.dyes.of(c.me.seat, Side::Mine);
    let best = col(space::BASE)
        .w(400.)
        .tall()
        .rigid()
        .centred()
        .surface(Surface::vellum(l).illuminated())
        .pad(40., 36.)
        .kid(
            el().centred()
                .size(190., 190.)
                .surface(Surface::medallion(l, dye))
                .kid(icon(words::company_icon(first.kind), 112.)),
        )
        .kid(row(6.).kids((0..first.honours).map(|_| icon(Icon::Star, 28.).tint(theme::RUBRIC))))
        .kid(kit::ink(words::company_name(first.kind, first.number), Type::Title).tint(theme::RUBRIC).middle())
        .kid(kit::ink(format!("{} slain. {}.", first.kills, fate(first)), Type::Strong).px(19.).middle())
        .kid(kit::ink(words::company_line(first.kind).0, Type::Voice).middle());
    let w = (leaf_size(&c.canvas).x - 60. - 400. - 18. - 16.) / 2.;
    let lines = rest.iter().take(20).map(|r| {
        row(space::BASE)
            .w(w)
            .h(56.)
            .rigid()
            .pad(14., 0.)
            .round(4.)
            .fill(theme::PEARL.with_alpha(0.045))
            .kid(icon(words::company_icon(r.kind), 34.).tint(if r.gone.is_some() { theme::PEARL_FAINT } else { theme::PEARL }))
            .kid(col(0.).grow().kid(row(6.).kid(text(words::company_name(r.kind, r.number), Type::Strong)).kids(stars(r, 15.))).kid(text(fate(r), Type::Small)))
            .kid(text(r.kills.to_string(), Type::Figure))
            .kid(text("slain", Type::Small))
    });
    row(18.).align(AlignItems::Stretch).kid(best).kid(col(0.).grow().scrolls().kid(crate::el::flow(space::SMALL).kids(lines)))
}

fn over(c: Common, e: Ended) -> Option<El> {
    if !c.playing() {
        return None;
    }
    let body = match c.nav.overlay? {
        Overlay::Menu => menu(&c, &e.link, e.aside.saved),
        Overlay::ConfirmLeave => leave(&c, &e.link, e.aside.saved),
        Overlay::Settings => settings::panel(&c.me.livery, &c.nav, &c.prefs, &e.settings, &c.canvas).kid(
            row(0.).justify(JustifyContent::FlexEnd).kid(kit::button(&c.me.livery, "Done", UiAction::Lower)),
        ),
        Overlay::Results => results(&c, &e),
    };
    Some(
        el().centred()
            .cover()
            .fill(theme::NIGHT.with_alpha(0.58))
            .modal()
            .z(40)
            .kid(body.key(c.nav.overlay.map_or(0, |o| o as u64))),
    )
}

/// Once fallen, or once the results are put by, there is one way back to them.
fn after(c: Common, war: Res<WarFacts>, outcome: Res<Outcome>) -> Option<El> {
    if !c.clear() || (!c.me.fallen && *outcome == Outcome::Undecided) {
        return None;
    }
    let l = &c.me.livery;
    let done = *outcome != Outcome::Undecided;
    let words = if done { "The war is over. Look around as long as you like." } else { "Your host has dissolved. Your allies fight on, and you see with their eyes." };
    let tall = war.council.is_some();
    Some(
        row(0.).justify(JustifyContent::Center).pin(Some(0.), None, Some(0.), Some(if tall { 190. } else { 150. })).kid(
            row(space::BASE)
                .surface(Surface::panel(l))
                .solid()
                .pad(20., 10.)
                .kid(icon(Icon::Standard, 24.).tint(theme::BRASS_LIGHT))
                .kid(text(words, Type::Voice))
                .when(done, |e| e.kid(kit::button(l, "The story", UiAction::Raise(Overlay::Results)).h(34.)))
                .kid(kit::quiet(l, "Leave", UiAction::Leave).h(34.)),
        ),
    )
}

struct OverSlot;
struct AfterSlot;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Graphs>().add_systems(
        Update,
        (
            draw_graph.run_if(common_changed.or_else(resource_changed::<Past>)),
            over.pipe(mount::<OverSlot>).run_if(
                common_changed
                    .or_else(resource_changed::<Graphs>)
                    .or_else(resource_changed::<Outcome>)
                    .or_else(resource_changed::<Link>)
                    .or_else(resource_changed::<Aside>)
                    .or_else(resource_changed::<Settings>),
            ),
            after.pipe(mount::<AfterSlot>).run_if(common_changed.or_else(resource_changed::<Outcome>)),
        )
            .chain()
            .in_set(crate::Draw),
    );
}
