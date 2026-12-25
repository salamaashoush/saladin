//! Parts the screens are put together from.

use crate::action::{Dial, Field, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Entry, Motion, Picture, Slide, Tip, col, el, icon, prose, rule, row, spacer, text};
use crate::facts::war::Banner;
use crate::theme::{self, Dyes, Livery, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_sim::{Faction, Good, Goods};

/// A panel of walnut in brass.
#[track_caller]
pub fn panel(l: &Livery) -> El {
    col(space::SMALL).surface(Surface::panel(l)).pad(14., 12.).shadow(18.).solid()
}

/// A panel under a dyed band that carries its name.
#[track_caller]
pub fn titled(l: &Livery, title: &str, device: Icon, after: Option<El>) -> El {
    let head = row(space::SMALL)
        .h(34.)
        .kid(icon(device, 22.).tint(theme::BRASS_LIGHT))
        .kid(text(title, Type::Heading).tint(theme::PEARL))
        .kid(spacer())
        .maybe(after);
    col(space::SMALL)
        .surface(Surface::panel(l).headed(40.))
        .shadow(18.)
        .solid()
        .node(|n| n.padding = UiRect::new(px(14), px(14), px(4), px(14)))
        .kid(head)
}

#[track_caller]
pub fn heading(words: &str) -> El {
    text(words, Type::Heading).px(16.5).tint(theme::BRASS_LIGHT)
}

/// A name on the left, a thread, and something on the right.
#[track_caller]
pub fn section(words: &str) -> El {
    row(space::SMALL).kid(heading(words)).kid(rule().grow().margin(0., 3., 0., 0.).node(|n| n.align_self = AlignSelf::Center))
}

#[track_caller]
pub fn button(l: &Livery, words: &str, act: UiAction) -> El {
    row(space::SMALL)
        .centred()
        .rigid()
        .h(40.)
        .pad(18., 0.)
        .surface(Surface::button(l))
        .act(act)
        .kid(text(words, Type::Strong))
}

#[track_caller]
pub fn quiet(l: &Livery, words: &str, act: UiAction) -> El {
    button(l, words, act).surface(Surface::quiet(l))
}

/// The one thing this screen is for.
#[track_caller]
pub fn grand(l: &Livery, words: &str, act: UiAction) -> El {
    row(space::BASE)
        .centred()
        .rigid()
        .h(56.)
        .pad(34., 0.)
        .surface(Surface::button(l).chosen(true))
        .act(act)
        .kid(text(words, Type::Title).px(25.).tint(theme::PEARL).spaced(0.8))
}

#[track_caller]
pub fn icon_button(l: &Livery, device: Icon, size: f32, act: UiAction, tip: Tip) -> El {
    el().centred().size(size, size).rigid().surface(Surface::quiet(l)).act(act).tip(tip).kid(icon(device, size * 0.62))
}

#[track_caller]
pub fn close(l: &Livery, act: UiAction) -> El {
    icon_button(l, Icon::Close, 28., act, Tip::new("Close", "").keys("Esc"))
}

/// One of several, side by side.
#[track_caller]
pub fn choice(l: &Livery, words: &str, on: bool, act: UiAction) -> El {
    row(space::TIGHT)
        .centred()
        .h(34.)
        .pad(13., 0.)
        .rigid()
        .surface(Surface::quiet(l).chosen(on))
        .act(act)
        .kid(text(words, Type::Body).tint(if on { theme::PEARL } else { theme::PEARL_DIM }))
}

#[track_caller]
pub fn choices<T: Copy + PartialEq>(l: &Livery, now: T, all: &[(T, &str)], act: impl Fn(T) -> UiAction) -> El {
    let mut line = row(space::TIGHT);
    for (v, name) in all {
        line = line.kid(choice(l, name, *v == now, act(*v)));
    }
    line
}

#[track_caller]
pub fn switch(l: &Livery, on: bool, act: UiAction) -> El {
    let knob = el().size(20., 20.).round(10.).fill(if on { theme::BRASS_LIGHT } else { theme::PEARL_FAINT });
    row(0.)
        .size(52., 28.)
        .rigid()
        .round(14.)
        .edge(1.5, if on { theme::BRASS_LIGHT } else { theme::PEARL_FAINT })
        .fill(if on { l.accent } else { theme::INK })
        .justify(if on { JustifyContent::FlexEnd } else { JustifyContent::FlexStart })
        .pad(3., 0.)
        .act(act)
        .kid(knob)
}

/// A trough with this part of it filled. `part` runs from 0 to 1.
#[track_caller]
pub fn bar(l: &Livery, w: Option<f32>, h: f32, part: f32, fill: Color) -> El {
    let mut trough = el().h(h).surface(Surface::well(l)).pad(1.5, 1.5).rigid();
    trough = match w {
        Some(w) => trough.w(w),
        None => trough.wide(),
    };
    // Whole hundredths, so that a bar is laid out again only when it shows.
    let part = (part.clamp(0., 1.) * 100.).round();
    trough.kid(el().tall().node(|n| n.width = percent(part)).fill(fill).round(1.5))
}

#[track_caller]
pub fn shield(l: &Livery, dyes: Dyes, b: &Banner, size: f32) -> El {
    let theirs = Livery::of(b.faction);
    let _ = l;
    el().size(size, size * 1.14).rigid().surface(Surface::shield(&theirs, dyes.of(b.seat, b.side), b.seat))
}

#[track_caller]
pub fn seat_shield(faction: Faction, dye: Color, seat: u8, size: f32) -> El {
    el().size(size, size * 1.14).rigid().surface(Surface::shield(&Livery::of(faction), dye, seat))
}

/// What a thing costs; what is lacking stands out.
#[track_caller]
pub fn price(cost: &Goods, stock: Option<&Goods>, size: f32) -> El {
    row(space::SMALL).kids(Good::ALL.iter().filter(|&&g| cost.get(g) > 0).map(|&g| {
        let short = stock.is_some_and(|s| s.get(g) < cost.get(g));
        row(3.)
            .kid(icon(words::good_icon(g), size * 1.25))
            .kid(text(cost.get(g).to_string(), Type::Strong).px(size).tint(if short { theme::BAD } else { theme::PEARL }))
    }))
}

pub fn price_list(cost: &Goods, stock: &Goods) -> Vec<(Icon, i32, bool)> {
    Good::ALL
        .iter()
        .filter(|&&g| cost.get(g) > 0)
        .map(|&g| (words::good_icon(g), cost.get(g), stock.get(g) < cost.get(g)))
        .collect()
}

/// A key as it is printed on its cap.
#[track_caller]
pub fn cap(key: &str) -> El {
    row(0.)
        .centred()
        .h(20.)
        .min_w(20.)
        .pad(5., 0.)
        .rigid()
        .round(3.)
        .edge(1., theme::BRASS.with_alpha(0.55))
        .fill(theme::INK.with_alpha(0.75))
        .kid(text(key, Type::Strong).px(14.5).tint(theme::BRASS_LIGHT))
}

/// How many of something, as a small seal at a corner.
#[track_caller]
pub fn badge(words: &str, fill: Color) -> El {
    row(0.)
        .centred()
        .h(20.)
        .min_w(20.)
        .pad(5., 0.)
        .round(10.)
        .fill(fill)
        .edge(1., theme::INK.with_alpha(0.7))
        .kid(text(words, Type::Strong).px(14.5).tint(theme::PEARL))
}

#[track_caller]
pub fn slider(l: &Livery, dial: Dial, value: f32, range: (f32, f32), step: f32, w: f32) -> El {
    let part = ((value - range.0) / (range.1 - range.0).max(1e-6)).clamp(0., 1.);
    let knob = el()
        .size(18., 24.)
        .pin(Some(part * (w - 18.)), Some(0.), None, None)
        .surface(Surface::button(l).chosen(true))
        .mark("knob");
    let mut out = el()
        .size(w, 24.)
        .rigid()
        .kid(el().h(6.).pin(Some(4.), Some(9.), Some(4.), None).surface(Surface::well(l)))
        .kid(el().size(part * (w - 18.) + 4., 4.).pin(Some(5.), Some(10.), None, None).fill(l.accent_light))
        .kid(knob);
    out.slide = Some(Slide { value, range, step, setting: dial });
    out
}

/// A place to write.
#[track_caller]
pub fn field(l: &Livery, which: Field, now: &str, limit: usize, hint: &str, w: f32) -> El {
    let mut line = el().grow().h(26.);
    line.entry = Some(Entry { field: which, text: now.into(), limit, lines: 1, hint: hint.into(), px: 20., spacing: 0. });
    let empty = now.is_empty();
    row(0.)
        .size(w, 42.)
        .rigid()
        .pad(13., 0.)
        .surface(Surface::well(l))
        .edge(1., theme::BRASS.with_alpha(0.45))
        .kid(line)
        .when(empty, |e| {
            e.kid(text(hint, Type::Body).tint(theme::PEARL_FAINT).pin(Some(14.), Some(10.), None, None))
        })
}

/// A place to write several lines.
#[track_caller]
pub fn page(l: &Livery, which: Field, now: &str, limit: usize, hint: &str, lines: u8) -> El {
    let mut sheet = el().wide();
    sheet.entry = Some(Entry { field: which, text: now.into(), limit, lines, hint: hint.into(), px: Type::Body.px(), spacing: 0. });
    row(0.)
        .rigid()
        .align(AlignItems::FlexStart)
        .pad(11., 8.)
        .surface(Surface::well(l))
        .edge(1., theme::BRASS.with_alpha(0.45))
        .kid(sheet)
        .when(now.is_empty(), |e| e.kid(text(hint, Type::Body).tint(theme::PEARL_FAINT).pin(Some(12.), Some(8.), None, None)))
}

/// A field for a code: its letters large and set apart.
#[track_caller]
pub fn code_field(l: &Livery, which: Field, now: &str, limit: usize, w: f32) -> El {
    let mut line = el().grow().h(42.);
    line.entry = Some(Entry { field: which, text: now.into(), limit, lines: 1, hint: String::new(), px: 32., spacing: 12. });
    row(0.)
        .size(w, 60.)
        .rigid()
        .pad(18., 0.)
        .surface(Surface::well(l))
        .edge(1.5, theme::BRASS)
        .kid(line)
        .when(now.is_empty(), |e| {
            e.kid(text("K7RM2X", Type::Strong).px(32.).spaced(12.).tint(theme::PEARL_FAINT.with_alpha(0.35)).pin(Some(19.), Some(10.), None, None))
        })
}

/// A leaf of vellum.
#[track_caller]
pub fn leaf(l: &Livery) -> El {
    col(space::BASE).surface(Surface::vellum(l).illuminated()).pad(40., 32.).shadow(36.).solid()
}

#[track_caller]
pub fn ink(words: impl Into<String>, kind: Type) -> El {
    let c = if kind == Type::Small { theme::SCRIPT_DIM } else { theme::SCRIPT };
    prose(words, kind).tint(c)
}

#[track_caller]
pub fn vellum_rule() -> El {
    rule().fill(theme::RUBRIC.with_alpha(0.45))
}

#[track_caller]
pub fn picture(e: Handle<Image>, w: f32, h: f32) -> El {
    el().size(w, h).rigid().clip().kid(El { picture: Some((Picture::Image(e), Color::WHITE)), ..El::default() }.wide().tall())
}

#[track_caller]
pub fn pulse(e: El, on: bool) -> El {
    if on { e.motion(Motion::Pulse) } else { e }
}

/// `+12` in green, `-4` in red.
#[track_caller]
pub fn signed(n: i32, kind: Type) -> El {
    let c = match n {
        0 => theme::PEARL_DIM,
        1.. => theme::GOOD,
        _ => theme::BAD,
    };
    text(format!("{n:+}"), kind).tint(c)
}

/// A line of a table: its name, and what stands against it.
#[track_caller]
pub fn line(name: &str, value: El) -> El {
    row(space::SMALL).kid(text(name, Type::Body).tint(theme::PEARL_DIM)).kid(spacer()).kid(value)
}
