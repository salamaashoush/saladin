use super::{Common, common_changed};
use crate::action::UiAction;
use crate::art::{Icon, Surface};
use crate::el::{El, Tip, col, el, icon, prose, row, spacer, text};
use crate::facts::war::{SiteFact, WarFacts, Places};
use crate::ground::Ground;
use crate::keys::Binding;
use crate::kit;
use crate::mount::mount;
use crate::places::{PlaceKind, lettered, written};
use crate::theme::{self, Livery, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_bridge::{Mode, Verb};
use saladin_protocol::SignalKind;
use saladin_sim::{Grant, SiteKind};

/// Side of the small map with its frame.
pub const SIDE: f32 = 262.;
const FRAME: f32 = 9.;

pub fn site_mark(c: &Common, war: &WarFacts, s: &SiteFact, size: f32) -> El {
    let owner = war.banner(s.owner);
    let dye = owner.map_or(theme::WALNUT_LIGHT, |b| c.prefs.dyes.of(b.seat, b.side));
    let l = owner.map_or(c.me.livery, |b| Livery::of(b.faction));
    let (device, _, line) = words::site(s.kind);
    let who = owner.map_or_else(|| "Belongs to nobody.".into(), |b| format!("Held by {}.", b.name));
    let cut = if owner.is_some() && !s.linked { " Cut off from the Keep, so it gives nothing." } else { "" };
    let mut e = el().centred().size(size, size).rigid().round(size / 2.).act(UiAction::LookAt(s.id)).tip(
        Tip::new(s.name.clone(), format!("{who}{cut}\n{line}")),
    );
    // A medallion's rim would hide the dye of a mark this small.
    let (fill, ink) = if owner.is_some() { (theme::field_of(dye), theme::PEARL) } else { (theme::VELLUM, theme::SCRIPT) };
    e = if size > 20. { e.surface(Surface::medallion(&l, dye)) } else { e.fill(fill).edge(1.2, theme::NIGHT.with_alpha(0.85)) };
    let e = e.kid(icon(device, size * 0.62).tint(if size > 20. { theme::PEARL } else { ink }));
    if s.claimant != 0 && s.claim > 0 && s.claim < 100 {
        let lit = war.banner(s.claimant).map_or(theme::PEARL, |b| c.prefs.dyes.of(b.seat, b.side).lighter(0.12));
        let r = size + 8.;
        e.kid(el().size(r, r).pin(Some(-4.), Some(-4.), None, None).surface(Surface::ring(s.claim as f32 / 100., 3., lit)))
    } else {
        e
    }
}

fn pinned(e: El, at: (i32, i32), size: f32, of: f32, map: f32) -> El {
    let to = |v: i32| (v as f32 + 0.5) / map.max(1.) * of - size / 2.;
    e.pin(Some(to(at.0).round()), Some(to(at.1).round()), None, None)
}

fn minimap(c: Common, war: Res<WarFacts>, ground: Res<Ground>, mode: Res<Mode>) -> Option<El> {
    if !c.clear() {
        return None;
    }
    let l = &c.me.livery;
    let inner = SIDE - 2. * FRAME;
    let field = el()
        .size(inner, inner)
        .rigid()
        .clip()
        .fill(theme::NIGHT)
        .locates()
        .kid(crate::el::chart(ground.field.clone(), inner).pin(Some(0.), Some(0.), None, None))
        .kid(crate::el::image(ground.over.clone(), inner, inner).pin(Some(0.), Some(0.), None, None))
        .kids(war.sites.iter().map(|s| {
            let size = if s.kind == SiteKind::City { 25. } else { 15.5 };
            pinned(site_mark(&c, &war, s, size), (s.at.tx, s.at.ty), size, inner, ground.size).key(s.id)
        }));
    let signal = |k: SignalKind, device: Icon, words: &str| {
        let on = *mode == Mode::Signal(k);
        el().centred()
            .size(32., 32.)
            .rigid()
            .surface(Surface::quiet(l).chosen(on))
            .act(UiAction::Mode(if on { Mode::Select } else { Mode::Signal(k) }))
            .tip(Tip::new(words, "Then press the ground or this map. Your allies see it, and so do bots beside you."))
            .kid(icon(device, 21.))
    };
    let tool = |device: Icon, words: &str, act: UiAction, key: String| kit::icon_button(l, device, 32., act, Tip::new(words, "").keys(key));
    let side = col(4.)
        .solid()
        .kid(tool(Icon::Book, "Campaign map", UiAction::Atlas, c.key(Binding::Atlas)))
        .kid(tool(Icon::Home, "Your Keep", UiAction::Verb(Verb::Home), c.key(Binding::Verb(Verb::Home))))
        .kid(tool(Icon::Bell, "Last alert", UiAction::Verb(Verb::LastAlert), c.key(Binding::Verb(Verb::LastAlert))))
        .when(!c.me.watching, |e| {
            e.kid(signal(SignalKind::Attack, Icon::SignalAttack, "Attack here"))
                .kid(signal(SignalKind::Help, Icon::SignalHelp, "Help here"))
                .kid(signal(SignalKind::Look, Icon::SignalLook, "Look here"))
        });
    Some(
        row(6.)
            .align(AlignItems::FlexEnd)
            .pin(Some(c.canvas.margin() + 12.), None, None, Some(12.))
            .kid(el().centred().size(SIDE, SIDE).rigid().surface(Surface::panel(l).jewelled()).shadow(18.).solid().mark("map").kid(field))
            .kid(side),
    )
}

/// Words on a map with their middle here.
pub fn label(key: u64, at: Vec2, words: El) -> El {
    const ROOM: Vec2 = Vec2::new(220., 26.);
    let from = (at - ROOM / 2.).round();
    el().centred().key(key).size(ROOM.x, ROOM.y).pin(Some(from.x), Some(from.y), None, None).kid(words)
}

/// The whole campaign on one sheet of vellum.
fn atlas(c: Common, war: Res<WarFacts>, ground: Res<Ground>, places: Res<Places>) -> Option<El> {
    if !c.clear() || !c.nav.atlas {
        return None;
    }
    let l = &c.me.livery;
    let side = (c.canvas.size.y - 150.).min(940.);
    let map = ground.size;
    let lettering = |words: &str, px: f32, tint: Color| text(words, Type::Strong).px(px).tint(tint).middle();
    let names = places.0.iter().filter(|p| matches!(p.kind, PlaceKind::Crossing(_))).enumerate().map(|(i, p)| {
        let w = 150.;
        let at = Vec2::new(p.at.tx as f32 + 0.5, p.at.ty as f32 + 0.5) / map.max(1.) * side;
        row(0.)
            .key(900 + i as u64)
            .w(w)
            .justify(JustifyContent::Center)
            .pin(Some((at.x - w / 2.).round()), Some((at.y - 9.).round()), None, None)
            .kid(lettering(&p.name, 14.5, theme::SCRIPT_DIM))
    });
    let spot = |s: &SiteFact| Vec2::new(s.at.tx as f32 + 0.5, s.at.ty as f32 + 0.5) / map.max(1.) * side;
    let sizes = |s: &SiteFact| if s.kind == SiteKind::City { (46., 20.) } else { (30., 15.) };
    let mut order: Vec<&SiteFact> = war.sites.iter().collect();
    order.sort_by_key(|s| (s.kind != SiteKind::City, s.owner != c.me.id, s.kind != SiteKind::Village, s.id));
    let written_at = lettered(side, order.iter().map(|s| (spot(s), sizes(s).0)), order.iter().map(|s| {
        let (size, px) = sizes(s);
        (spot(s), size, written(&s.name, px))
    }));
    let sites = order.iter().map(|s| {
        let (size, _) = sizes(s);
        let w = 60.;
        let at = spot(s);
        col(0.)
            .key(s.id)
            .w(w)
            .align(AlignItems::Center)
            .pin(Some((at.x - w / 2.).round()), Some((at.y - size / 2.).round()), None, None)
            .kid(site_mark(&c, &war, s, size))
    });
    let labels = order.iter().zip(written_at).filter_map(|(s, at)| {
        let px = sizes(s).1;
        Some(label(s.id | 1 << 63, at?, lettering(&s.name, px, theme::SCRIPT)))
    });
    let sheet = el()
        .size(side, side)
        .rigid()
        .clip()
        .locates()
        .kid(crate::el::chart(ground.vellum.clone(), side).pin(Some(0.), Some(0.), None, None))
        .kid(crate::el::image(ground.over.clone(), side, side).pin(Some(0.), Some(0.), None, None))
        .kids(names)
        .kids(sites)
        .kids(labels);
    let mine: Vec<&SiteFact> = war.sites.iter().filter(|s| s.owner == c.me.id).collect();
    let land = mine.iter().map(|s| {
        let (device, _, _) = words::site(s.kind);
        let gives = match s.kind {
            SiteKind::Village => words::grant(s.grant).1.to_string(),
            SiteKind::Khan => "Caravans".into(),
            SiteKind::Well => "Water and supply".into(),
            SiteKind::City => "The Cause".into(),
        };
        row(space::SMALL)
            .key(s.id)
            .pad(8., 5.)
            .round(4.)
            .hover_fill(theme::RUBRIC.with_alpha(0.12))
            .act(UiAction::LookAt(s.id))
            .kid(icon(device, 24.).tint(theme::SCRIPT))
            .kid(col(0.).kid(text(s.name.clone(), Type::Strong).tint(theme::SCRIPT)).kid(text(gives, Type::Small).tint(theme::SCRIPT_DIM)))
            .kid(spacer())
            .when(!s.linked, |e| e.kid(icon(Icon::Link, 20.).tint(theme::RUBRIC)))
    });
    let grants = Grant::ALL.iter().map(|&g| (words::grant(g), mine.iter().filter(|s| s.kind == SiteKind::Village && s.grant == g).count()));
    let legend = kit::leaf(l)
        .w(332.)
        .h(side + 8.)
        .pad(26., 28.)
        .kid(row(0.).kid(kit::ink("The campaign", Type::Title).px(30.).tint(theme::RUBRIC)).kid(spacer()).kid(
            el().centred().size(30., 30.).round(4.).hover_fill(theme::RUBRIC.with_alpha(0.15)).act(UiAction::Atlas).kid(icon(Icon::Close, 18.).tint(theme::SCRIPT)),
        ))
        .kid(kit::vellum_rule())
        .kid(kit::ink("Your land", Type::Heading).tint(theme::RUBRIC))
        .when(mine.is_empty(), |e| e.kid(kit::ink("You hold nothing beyond your walls yet. Stand a company beside a village for 20 seconds.", Type::Voice)))
        .kid(col(2.).scrolls().kids(land))
        .kid(spacer())
        .kids(grants.filter(|(_, n)| *n > 0).map(|((device, name, line), n)| {
            row(space::SMALL)
                .kid(icon(device, 22.).tint(theme::SCRIPT))
                .kid(prose(format!("{n} {name}: {line}"), Type::Small).tint(theme::SCRIPT_DIM))
        }))
        .kid(kit::vellum_rule())
        .kid(kit::ink("A place pays while a chain of your places, 70 tiles a link at most, joins it to the Keep. A Harbour joins what lies over the water.", Type::Small));
    Some(
        row(18.)
            .centred()
            .cover()
            .fill(theme::NIGHT.with_alpha(0.66))
            .solid()
            .z(20)
            .kid(el().centred().surface(Surface::panel(l).jewelled()).pad(11., 11.).shadow(40.).kid(sheet))
            .kid(legend),
    )
}

struct MapSlot;
struct AtlasSlot;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            minimap.pipe(mount::<MapSlot>).run_if(
                common_changed
                    .or_else(resource_changed::<WarFacts>)
                    .or_else(resource_changed::<Ground>)
                    .or_else(resource_changed::<Mode>),
            ),
            atlas.pipe(mount::<AtlasSlot>).run_if(
                common_changed
                    .or_else(resource_changed::<WarFacts>)
                    .or_else(resource_changed::<Ground>)
                    .or_else(resource_changed::<Places>),
            ),
        )
            .in_set(crate::Draw),
    );
}
