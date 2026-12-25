//! Words that follow the pointer: what lies under it, and what a plan costs
//! and why it is refused.

use super::Common;
use crate::art::Icon;
use crate::el::{El, col, icon, row, rule, text};
use crate::facts::town::TownFacts;
use crate::facts::war::WarFacts;
use crate::kit;
use crate::mount::mount;
use crate::theme::{self, Type};
use crate::words;
use bevy::picking::pointer::{PointerId, PointerLocation};
use bevy::prelude::*;
use saladin_bridge::{BuildHint, Hover, InterfaceFocus, Mode, Sighted, Verb};
use saladin_protocol::{Building, Company, GameIndex, Node};
use saladin_sim::{NodeKind, structure_def};

/// Where the pointer is, in units of the design.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct At(pub Option<Vec2>);

fn track(pointers: Query<(&PointerId, &PointerLocation)>, ui: Res<UiScale>, mut at: ResMut<At>) {
    let now = pointers
        .iter()
        .find(|(id, _)| **id == PointerId::Mouse)
        .and_then(|(_, l)| l.location.as_ref())
        .map(|l| (l.position / ui.0).round());
    at.set_if_neq(At(now));
}

#[derive(bevy::ecs::system::SystemParam)]
struct Under<'w, 's> {
    hover: Res<'w, Hover>,
    hint: Res<'w, BuildHint>,
    mode: Res<'w, Mode>,
    focus: Res<'w, InterfaceFocus>,
    index: Option<Res<'w, GameIndex>>,
    war: Res<'w, WarFacts>,
    town: Res<'w, TownFacts>,
    sighted: Res<'w, Sighted>,
    nodes: Query<'w, 's, &'static Node>,
    pieces: Query<'w, 's, &'static Building>,
    companies: Query<'w, 's, &'static Company>,
}

fn plaque(body: El) -> El {
    body.pad(11., 7.).round(4.).fill(theme::NIGHT.with_alpha(0.86)).edge(1., theme::BRASS.with_alpha(0.5))
}

fn name(u: &Under, c: &Common) -> Option<(Icon, String, String)> {
    if let Some(id) = u.hover.company {
        if let Some(b) = u.sighted.0.companies.iter().find(|b| b.id == id) {
            let who = u.war.name_of(b.owner).to_string();
            return Some((words::company_icon(b.kind), saladin_sim::company_def(b.kind).label.into(), format!("{who}, {} in sight", words::count(i32::from(b.men), "man", "men"))));
        }
        let co = u.index.as_ref()?.get(id).and_then(|e| u.companies.get(e).ok())?;
        return Some((words::company_icon(co.kind), words::company_name(co.kind, co.number), String::new()));
    }
    let id = u.hover.id?;
    if let Some(s) = u.war.site(id) {
        let who = u.war.banner(s.owner).map_or_else(|| "nobody's".into(), |b| b.name.clone());
        return Some((words::site(s.kind).0, s.name.clone(), who));
    }
    if let Some(b) = u.sighted.0.buildings.iter().find(|b| b.id == id) {
        return Some((words::building_icon(b.kind), structure_def(b.kind).label.into(), u.war.name_of(b.owner).into()));
    }
    let e = u.index.as_ref()?.get(id)?;
    if let Ok(n) = u.nodes.get(e) {
        let (icon, what) = match n.kind {
            NodeKind::Timber => (Icon::Wood, "Timber"),
            NodeKind::Stone => (Icon::Stone, "Stone"),
            NodeKind::Iron => (Icon::Iron, "Iron"),
            NodeKind::Gold => (Icon::Gold, "Gold"),
            NodeKind::Herd => (Icon::Food, "Herd"),
            NodeKind::Fish => (Icon::Food, "Fish"),
            NodeKind::Pitch => (Icon::Pitch, "Pitch"),
        };
        return Some((icon, what.into(), format!("{} left", n.left)));
    }
    let b = u.pieces.get(e).ok()?;
    Some((words::building_icon(b.kind), words::building_name(b.kind, c.me.faction).into(), String::new()))
}

fn label(c: Common, at: Res<At>, u: Under) -> Option<El> {
    let here = at.0?;
    if !c.clear() || c.nav.atlas {
        return None;
    }
    let worth = if matches!(*u.mode, Mode::Build(_)) { words::worth(&u.hint.effects, c.me.faction) } else { Vec::new() };
    let body = match &*u.mode {
        Mode::Build(p) if u.hint.at.is_some() && !u.focus.pointer => {
            let h = &u.hint;
            let stock = u.town.goods();
            let fault = h.fault.map(|f| {
                // A line goes up with a gap in it; only a plan that cannot stand at all is refused.
                let gaps = h.refused < h.tiles;
                let says = if gaps { format!("{} left open. {f}", words::count(h.refused as i32, "tile", "tiles")) } else { f.to_string() };
                let tint = if gaps { theme::WARN } else { theme::BAD };
                row(6.).kid(icon(Icon::Close, 15.).tint(tint)).kid(text(says, Type::Strong).tint(tint))
            });
            let count = (h.tiles > 1).then(|| {
                let towers = if h.towers > 0 { format!(", {}", words::count(h.towers as i32, "tower", "towers")) } else { String::new() };
                text(format!("{} tiles{towers}", h.tiles), Type::Small)
            });
            let ring = h.ring.map(|gates| {
                let (line, tint) = if gates > 0 { ("This closes the wall", theme::GOOD) } else { ("This closes the wall. It still needs a gate", theme::WARN) };
                row(6.).kid(icon(Icon::Building, 16.).tint(tint)).kid(text(line, Type::Strong).tint(tint))
            });
            let poor = (!h.affordable && h.fault.is_none()).then(|| text("The plan waits until it can be paid.", Type::Small).tint(theme::WARN));
            col(4.)
                .kid(row(8.).kid(text(words::building_name(p.kind, c.me.faction), Type::Strong)).maybe(count))
                .when(!h.joins, |e| e.kid(kit::price(&h.cost, Some(&stock), 16.)))
                .when(h.joins, |e| e.kid(text("Drag from here to build on.", Type::Small).tint(theme::GOOD)))
                .when(h.kept > 0 && h.tiles == 0, |e| e.kid(text("There is a wall here already.", Type::Small)))
                .maybe(fault)
                .maybe(ring)
                .maybe(poor)
                .when(!worth.is_empty(), |e| {
                    e.kid(rule().margin(0., 3., 0., 1.)).kids(worth.iter().map(|w| {
                        let tint = match w.tone {
                            1 => theme::GOOD,
                            -1 => theme::WARN,
                            _ => theme::PEARL,
                        };
                        row(7.)
                            .kid(icon(w.icon, 20.).tint(tint))
                            .kid(text(w.figure.clone(), Type::Strong).tint(tint))
                            .kid(text(w.words.clone(), Type::Small).tint(theme::PEARL))
                    }))
                })
        }
        _ if u.focus.pointer => return None,
        Mode::Target(v) => {
            let words = match v {
                Verb::Advance => "Advance to here",
                Verb::Patrol => "Patrol to here",
                Verb::Guard => "Guard whom?",
                Verb::Withdraw => "Withdraw to here",
                Verb::Unload => "Come out toward here",
                other => other.label(),
            };
            row(6.).kid(icon(Icon::Pin, 16.).tint(theme::BRASS_LIGHT)).kid(text(words, Type::Strong))
        }
        Mode::Raze => {
            let h = &u.hint;
            let what = match h.tiles {
                0 => "Take down what?".into(),
                1 => "Take this down".to_owned(),
                n => format!("Take down {n} pieces"),
            };
            col(4.)
                .kid(row(6.).kid(icon(Icon::Demolish, 17.).tint(theme::BRASS_LIGHT)).kid(text(what, Type::Strong)))
                .when(h.cost != saladin_sim::Goods::NONE, |e| e.kid(row(6.).kid(text("Gives back", Type::Small)).kid(kit::price(&h.cost, None, 16.))))
        }
        Mode::Rally(_) => row(6.).kid(icon(Icon::Rally, 17.).tint(theme::BRASS_LIGHT)).kid(text("New companies gather here", Type::Strong)),
        Mode::Signal(k) => {
            let (device, words) = words::signal(*k);
            row(6.).kid(icon(device, 18.)).kid(text(words, Type::Strong))
        }
        _ => {
            let (device, title, detail) = name(&u, &c)?;
            row(8.)
                .kid(icon(device, 22.))
                .kid(text(title, Type::Strong))
                .when(!detail.is_empty(), |e| e.kid(text(detail, Type::Small)))
        }
    };
    let size = c.canvas.size;
    // Never under the hand, past the edge, or over the deck in the corner.
    let room = if here.y > size.y - DECK.y { size.x - DECK.x } else { size.x };
    let (left, right) = if here.x < room - 390. { (Some(here.x + 22.), None) } else { (None, Some(size.x - here.x + 14.)) };
    let (top, bottom) = if here.y < size.y - 130. - 26. * worth.len() as f32 { (Some(here.y + 20.), None) } else { (None, Some(size.y - here.y + 14.)) };
    Some(plaque(body).pin(left, top, right, bottom).z(60))
}

/// The corner the deck takes while a plan is in hand.
const DECK: Vec2 = Vec2::new(420., 460.);

struct Slot;

fn due(lent: Res<crate::state::Lent>, at: Res<At>, hover: Res<Hover>, hint: Res<BuildHint>, mode: Res<Mode>, focus: Res<InterfaceFocus>) -> bool {
    !lent.0 && (lent.is_changed() || at.is_changed() || hover.is_changed() || hint.is_changed() || mode.is_changed() || focus.is_changed())
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<At>()
        .add_systems(Update, (track, label.pipe(mount::<Slot>).run_if(due)).chain().in_set(crate::Draw));
}
