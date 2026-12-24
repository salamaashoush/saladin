use super::{Common, common_changed};
use crate::action::{Drawer, Overlay, PlaybackAsk, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Motion, Tip, col, el, icon, prose, row, spacer, text};
use crate::facts::army::ArmyFacts;
use crate::facts::tell::{Counsel, Tidings, Weight};
use crate::facts::town::{Stock, TownFacts};
use crate::facts::war::{Banner, WarFacts};
use crate::keys::Binding;
use crate::kit;
use crate::mount::mount;
use crate::state::Playback;
use crate::theme::{self, Livery, Side, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_bridge::{Link, Verb};
use saladin_sim::cause::CAUSE_START;
use saladin_sim::mood::{LEAVING, WELCOMING};
use saladin_sim::{Fx, Good, SiteKind, V2};

struct LedgerSlot;
struct CauseSlot;
struct SystemSlot;
struct TidingsSlot;

pub fn place(at: Vec2) -> V2 {
    V2::new(Fx::from_num(at.x), Fx::from_num(at.y))
}

fn trend(s: &Stock) -> El {
    let net = s.net();
    let (device, c) = match net {
        1.. => (Icon::Up, theme::GOOD),
        0 => return text("-", Type::Small).px(13.).tint(theme::PEARL_FAINT),
        _ => (Icon::Down, if s.lasts().is_some_and(|t| t < 180) { theme::BAD } else { theme::WARN }),
    };
    row(1.).kid(icon(device, 11.).tint(c)).kid(text(net.abs().to_string(), Type::Strong).px(13.5).tint(c))
}

fn good_cell(g: Good, f: &TownFacts) -> El {
    let i = g as usize;
    let s = &f.stock[i];
    let short = f.short[i].as_ref();
    let (line, deep) = words::good_line(g);
    let mut body = format!("{line}\n+{} in, -{} out, a minute.", s.gain, s.loss);
    if s.room > 0 {
        body = format!("{body}\nRoom for {}.", s.room);
    }
    let mut tip = Tip::new(words::good(g), body).deep(deep);
    if let Some(why) = short {
        tip = tip.fault(why.clone());
    }
    let full = s.room > 0 && s.amount >= s.room;
    let gone = s.amount == 0 || s.lasts().is_some_and(|t| t < 180);
    let amount = if short.is_some() && gone && !full { theme::BAD } else { theme::PEARL };
    row(6.)
        .key(i as u64)
        .pad(7., 4.)
        .rigid()
        .round(4.)
        .hover_fill(theme::PEARL.with_alpha(0.07))
        .tip(tip)
        .kid(icon(words::good_icon(g), 30.))
        .kid(
            col(0.)
                .min_w(34.)
                .kid(text(s.amount.to_string(), Type::Figure).tint(amount))
                .kid(trend(s)),
        )
        .when(short.is_some(), |e| {
            e.kid(el().size(7., 7.).round(3.5).fill(if gone && !full { theme::BAD } else { theme::WARN }).pin(Some(31.), Some(5.), None, None))
        })
}

fn divider() -> El {
    el().w(1.).h(34.).rigid().fill(theme::BRASS.with_alpha(0.3))
}

fn people_cell(c: &Common, f: &TownFacts) -> El {
    let waiting = f.waiting();
    let crowded = f.people >= f.beds;
    row(6.)
        .pad(7., 4.)
        .rigid()
        .round(4.)
        .hover_fill(theme::PEARL.with_alpha(0.07))
        .mark("town")
        .act(UiAction::Drawer(Drawer::Town))
        .tip(
            Tip::new("Settlers", format!("{} live here, with beds for {}. {} wait for work.", f.people, f.beds, waiting))
                .deep("They come by themselves while the mood is 50 or better and a bed is free. Every four soldiers raised take one of them.")
                .keys(c.key(Binding::Town)),
        )
        .kid(icon(Icon::People, 28.))
        .kid(
            col(0.)
                .min_w(48.)
                .kid(text(format!("{}/{}", f.people, f.beds), Type::Figure).tint(if crowded { theme::WARN } else { theme::PEARL }))
                .kid(if waiting > 0 {
                    text(format!("{waiting} idle"), Type::Strong).px(13.5).tint(theme::WARN)
                } else {
                    text("all at work", Type::Small).px(13.5)
                }),
        )
}

fn mood_cell(c: &Common, f: &TownFacts) -> El {
    let bright = match f.mood {
        m if m < LEAVING => theme::BAD,
        m if m < WELCOMING => theme::WARN,
        _ => theme::GOOD,
    };
    let word = match f.mood {
        80.. => "Glad",
        WELCOMING..80 => "Content",
        LEAVING..WELCOMING => "Restless",
        _ => "Bitter",
    };
    let (ration, by_ration) = words::ration(f.policy.ration);
    let (tax, by_tax) = words::tax(f.policy.tax);
    row(6.)
        .pad(7., 4.)
        .rigid()
        .round(4.)
        .hover_fill(theme::PEARL.with_alpha(0.07))
        .act(UiAction::Drawer(Drawer::Town))
        .tip(
            Tip::new(
                format!("Mood: {word}"),
                format!("{} now, moving to {}.\nRations, {}: {by_ration:+}. Tax, {}: {by_tax:+}.", f.mood, f.mood_to, ration.to_lowercase(), tax.to_lowercase()),
            )
            .deep("At 50 and above people arrive. Under 25 they leave, one every 12 seconds. A bakery, a shrine and a market lift it by up to 10 each.")
            .keys(c.key(Binding::Town)),
        )
        .kid(icon(if f.mood < WELCOMING { Icon::MoodLow } else { Icon::Mood }, 28.).tint(bright))
        .kid(
            col(0.).min_w(30.).kid(text(f.mood.to_string(), Type::Figure)).kid(match f.mood_to - f.mood {
                0 => text("steady", Type::Small).px(13.5),
                d => row(1.)
                    .kid(icon(if d > 0 { Icon::Up } else { Icon::Down }, 11.).tint(if d > 0 { theme::GOOD } else { theme::WARN }))
                    .kid(text(f.mood_to.to_string(), Type::Strong).px(13.5).tint(theme::PEARL_DIM)),
            }),
        )
}

fn strength_cell(f: &TownFacts, a: &ArmyFacts) -> El {
    let led = a.strength.div_euclid(100) + i32::from(a.strength % 100 >= 50);
    row(6.)
        .pad(7., 4.)
        .rigid()
        .round(4.)
        .hover_fill(theme::PEARL.with_alpha(0.07))
        .tip(
            Tip::new("Host", format!("Your companies weigh {}.{:02} of {} you can lead. {} men.", a.strength / 100, a.strength % 100, f.cap, a.men))
                .deep("Foot counts one a company, heavy horse and engines more. Raise the Keep for two more, and settle fiefs for one each."),
        )
        .kid(icon(Icon::Standard, 28.))
        .kid(
            col(0.)
                .min_w(44.)
                .kid(text(format!("{led}/{}", f.cap), Type::Figure).tint(if led >= f.cap { theme::WARN } else { theme::PEARL }))
                .kid(text(format!("{} men", a.men), Type::Small).px(13.5)),
        )
}

fn ledger(c: Common, f: Res<TownFacts>, a: Res<ArmyFacts>, counsel: Res<Counsel>) -> Option<El> {
    if !c.clear() || f.standing.is_empty() {
        return None;
    }
    let l = &c.me.livery;
    // On a narrow screen the four that matter to everybody stay in the first
    // row and the rest stand under them.
    let shown: Vec<Good> = Good::ALL.iter().copied().filter(|&g| f.shown[g as usize]).collect();
    const FIRST: [Good; 4] = [Good::Food, Good::Wood, Good::Stone, Good::Gold];
    let more: Vec<Good> = shown.iter().copied().filter(|g| !FIRST.contains(g)).collect();
    let main = row(0.)
        .kids(FIRST.iter().map(|&g| good_cell(g, &f)))
        .kid(divider().margin(5., 0., 5., 0.))
        .kid(people_cell(&c, &f))
        .kid(mood_cell(&c, &f))
        .kid(strength_cell(&f, &a));
    let panel = col(2.)
        .surface(Surface::panel(l))
        .pad(9., 6.)
        .shadow(16.)
        .solid()
        .aligned_self(AlignSelf::FlexStart)
        .mark("ledger")
        .kid(main)
        .when(!more.is_empty(), |e| {
            e.kid(el().h(1.).fill(theme::BRASS.with_alpha(0.22)).margin(6., 0., 6., 0.))
                .kid(row(0.).kids(more.iter().map(|&g| good_cell(g, &f))))
        });
    let advice = counsel.0.iter().enumerate().map(|(i, a)| {
        let line = row(space::SMALL)
            .key(100 + i as u64)
            .aligned_self(AlignSelf::FlexStart)
            .pad(10., 4.)
            .round(4.)
            .fill(theme::NIGHT.with_alpha(0.62))
            .hover_fill(theme::WALNUT_LIGHT.with_alpha(0.92))
            .tip(Tip::new("Counsel", a.text.clone()).deep(a.deep))
            .kid(icon(a.icon, 20.).tint(if a.urgent { theme::WARN } else { theme::PEARL_DIM }))
            .kid(text(a.text.clone(), Type::Voice).px(17.5).tint(if a.urgent { theme::PEARL } else { theme::PEARL_DIM }).lifted());
        match a.at {
            Some(at) => line.act(UiAction::Look(place(at))),
            None => line.act(UiAction::Drawer(Drawer::Town)),
        }
    });
    Some(col(space::SMALL).pin(Some(c.canvas.margin() + 14.), Some(12.), None, None).kid(panel).kid(col(3.).kids(advice)))
}

fn cause_bar(c: &Common, b: &Banner, right: bool, w: f32, h: f32, me: &Banner) -> El {
    let dye = c.prefs.dyes.of(b.seat, b.side);
    let part = b.cause as f32 * 10. / CAUSE_START as f32;
    let low = b.cause <= 250 && !b.fallen;
    let title = if b.id == me.id { format!("{} (you)", b.name) } else { b.name.clone() };
    let state = match b.side {
        _ if b.fallen => "This host has dissolved.".into(),
        _ if b.stewarded => "Away. A steward minds the realm.".into(),
        Side::Mine | Side::Ally => format!("{} of 1000 left, losing {}.{:02} a second.", b.cause, b.drain / 100, b.drain % 100),
        _ => format!("{} of 1000 left. {}", b.cause, words::count(b.sites, "place held", "places held")),
    };
    let tip = Tip::new(title, state).deep(
        "Drained by men lost beyond those slain, by a fallen Keep (400) or commander (250), and by an enemy in the City. At nothing, the host dissolves. Help is offered at 750, 500 and 250.",
    );
    // Whole hundredths and half a pixel: what does not show is not laid out.
    let width = ((w - 4.) * part.clamp(0., 1.)).round();
    let notch = |at: f32| {
        let x = (w - 4.) * at + 1.;
        el().size(1.5, h - 2.).fill(theme::NIGHT.with_alpha(0.8)).pin(if right { Some(x) } else { None }, Some(1.), if right { None } else { Some(x) }, None)
    };
    let mut fill = el().size(width, h - 4.).fill(if b.fallen { theme::PEARL_FAINT } else { theme::field_of(dye).lighter(0.10) });
    fill = if right { fill.pin(Some(2.), Some(2.), None, None) } else { fill.pin(None, Some(2.), Some(2.), None) };
    let trough = el()
        .size(w, h)
        .rigid()
        .surface(Surface::well(&c.me.livery))
        .kid(fill)
        .kids([0.25, 0.5, 0.75].map(notch));
    let crest = kit::seat_shield(b.faction, dye, b.seat, h + 13.).surface(
        Surface::shield(&Livery::of(b.faction), dye, b.seat).lit(b.id == me.id).dimmed(b.fallen),
    );
    let number = text(b.cause.to_string(), Type::Figure)
        .px(if low { 21. } else { 17. })
        .tint(if b.fallen { theme::PEARL_FAINT } else if low { theme::BAD } else { theme::PEARL })
        .lifted();
    let number = row(0.).w(44.).justify(if right { JustifyContent::FlexStart } else { JustifyContent::FlexEnd }).kid(number);
    // Read outward from the City: the bar empties toward it.
    let mut line = vec![trough, crest, number];
    if !right {
        line.reverse();
    }
    row(7.).key(b.id).pad(6., 2.).round(5.).fill(theme::NIGHT.with_alpha(0.72)).kids(line).tip(tip).when(low, |e| e.motion(Motion::Pulse))
}

fn cause(c: Common, war: Res<WarFacts>, link: Res<Link>) -> Option<El> {
    if !c.playing() || war.banners.is_empty() || c.nav.overlay.is_some() {
        return None;
    }
    let me = war.banner(c.me.id)?;
    let (ours, theirs): (Vec<&Banner>, Vec<&Banner>) = war.banners.iter().partition(|b| b.team == me.team);
    let rows = ours.len().max(theirs.len());
    let w = if c.canvas.narrow() { 132. } else { 160. };
    let h = if rows > 3 { 11. } else { 14. };
    let side = |of: &[&Banner], right: bool| {
        col(if rows > 3 { 1. } else { 3. })
            .align(if right { AlignItems::FlexStart } else { AlignItems::FlexEnd })
            .kids(of.iter().map(|b| cause_bar(&c, b, right, w, h, me)))
    };
    let city = war.city();
    let holder = city.and_then(|s| war.banner(s.owner));
    let (name, body) = match (city, holder) {
        (Some(s), Some(h)) => (
            s.name.clone(),
            match h.side {
                Side::Mine => "You hold it. The enemy's Cause drains.".into(),
                Side::Ally => format!("{} holds it for your side.", h.name),
                _ => format!("{} holds it. Your Cause drains while he does.", h.name),
            },
        ),
        (Some(s), None) => (s.name.clone(), "Nobody holds it.".into()),
        _ => ("The Holy City".into(), String::new()),
    };
    let dye = holder.map_or(theme::WALNUT_LIGHT, |h| c.prefs.dyes.of(h.seat, h.side));
    let claim = city.map_or(0, |s| s.claim);
    let medal = el()
        .centred()
        .size(66., 66.)
        .rigid()
        .surface(Surface::medallion(&holder.map_or(c.me.livery, |h| Livery::of(h.faction)), dye))
        .when(claim > 0 && claim < 100, |e| {
            let who = city.and_then(|s| war.banner(s.claimant));
            let lit = who.map_or(theme::PEARL, |b| c.prefs.dyes.of(b.seat, b.side).lighter(0.12));
            e.kid(el().size(76., 76.).pin(Some(-5.), Some(-5.), None, None).surface(Surface::ring(claim as f32 / 100., 4., lit)))
        })
        .kid(icon(Icon::City, 38.).tint(theme::PEARL))
        .tip(Tip::new(name, body).deep(words::site(SiteKind::City).2.to_string() + " From minute 8 it drains 0.8 a second. Left empty from minute 10, it drains everybody."))
        .when(city.is_some(), |e| e.act(UiAction::LookAt(city.map_or(0, |s| s.id))));
    let clock = row(5.)
        .pad(8., 1.)
        .round(4.)
        .fill(theme::NIGHT.with_alpha(0.72))
        .justify(JustifyContent::Center)
        .kid(text(words::clock(war.seconds * saladin_protocol::TICKS_PER_SECOND), Type::Figure).px(16.).tint(theme::PEARL).lifted())
        .when(war.paused, |e| e.kid(icon(Icon::Pause, 15.).tint(theme::WARN)));
    let waiting = (link.waiting > 1).then(|| {
        row(6.)
            .pad(12., 5.)
            .round(4.)
            .fill(theme::NIGHT.with_alpha(0.8))
            .kid(icon(Icon::Net, 18.).tint(theme::WARN))
            .kid(text(format!("Waiting for the others, {} s", link.waiting), Type::Body))
    });
    let lost: Vec<String> = link.away.iter().map(|&id| war.name_of(id).to_string()).collect();
    let away = (!lost.is_empty()).then(|| {
        row(6.)
            .pad(12., 5.)
            .round(4.)
            .fill(theme::NIGHT.with_alpha(0.8))
            .kid(icon(Icon::Net, 18.).tint(theme::WARN))
            .kid(text(format!("{} lost the line. A steward minds the realm.", lost.join(", ")), Type::Body))
    });
    let bars = row(12.)
        .align(AlignItems::FlexStart)
        .kid(side(&ours, false).margin(0., 12., 0., 0.))
        .kid(col(3.).align(AlignItems::Center).kid(medal).kid(clock))
        .kid(side(&theirs, true).margin(0., 12., 0., 0.))
        .solid()
        .pad(16., 6.)
        .mark("cause");
    Some(
        col(4.)
            .align(AlignItems::Center)
            .pin(Some(c.canvas.crown().0), Some(8.), Some(c.canvas.crown().1), None)
            .kid(bars)
            .maybe(waiting)
            .maybe(away),
    )
}

fn system(c: Common, war: Res<WarFacts>, playback: Option<Res<Playback>>) -> Option<El> {
    if !c.clear() {
        return None;
    }
    let l = &c.me.livery;
    let tool = |device: Icon, words: &str, d: Drawer, b: Binding, loud: bool| {
        let open = c.nav.drawer == Some(d);
        let e = el()
            .centred()
            .size(38., 38.)
            .rigid()
            .surface(Surface::quiet(l).chosen(open || loud))
            .act(if open { UiAction::ShutDrawer } else { UiAction::Drawer(d) })
            .tip(Tip::new(words, "").keys(c.key(b)))
            .kid(icon(device, 23.));
        kit::pulse(e, loud && !open)
    };
    let waits = war.council.is_some() || war.offer.is_some();
    let watcher = playback.map(|p| {
        let speeds = [0.5, 1., 2., 4., 8.].map(|s| {
            kit::choice(l, &format!("{s}x"), p.speed == s, UiAction::Playback(PlaybackAsk::Speed(s))).pad(8., 0.).h(28.)
        });
        let eyes = std::iter::once(
            kit::choice(l, "All", p.follow.is_none(), UiAction::Playback(PlaybackAsk::Follow(None))).h(30.).pad(9., 0.),
        )
        .chain(war.banners.iter().map(|b| {
            el().centred()
                .size(34., 34.)
                .rigid()
                .surface(Surface::quiet(l).chosen(p.follow == Some(b.id)))
                .act(UiAction::Playback(PlaybackAsk::Follow(Some(b.id))))
                .tip(Tip::new(b.name.clone(), "See with these eyes."))
                .kid(kit::shield(l, c.prefs.dyes, b, 20.))
        }));
        let now = war.seconds * saladin_protocol::TICKS_PER_SECOND;
        kit::panel(l)
            .w(356.)
            .kid(
                row(space::SMALL)
                    .kid(icon(Icon::Eye, 20.))
                    .kid(kit::heading(if p.recorded { "A recorded match" } else { "Watching" }))
                    .kid(spacer())
                    .kid(text(format!("{} of {}", words::clock(now), words::clock(p.length)), Type::Small)),
            )
            .when(p.recorded, |e| e.kid(kit::slider(l, crate::action::Dial::Seek, now as f32, (0., p.length.max(1) as f32), 200., 326.)))
            .kid(
                row(3.)
                    .kid(
                        el().centred()
                            .size(34., 28.)
                            .surface(Surface::quiet(l))
                            .act(UiAction::Playback(PlaybackAsk::Pause(!p.paused)))
                            .tip(Tip::new(if p.paused { "Play" } else { "Pause" }, ""))
                            .kid(icon(if p.paused { Icon::Play } else { Icon::Pause }, 18.)),
                    )
                    .kids(speeds),
            )
            .kid(row(4.).kid(text("Eyes of", Type::Small)).kids(eyes))
    });
    Some(
        col(space::SMALL)
            .align(AlignItems::FlexEnd)
            .pin(None, Some(12.), Some(c.canvas.margin() + 14.), None)
            .kid(
                row(4.)
                    .solid()
                    .when(!c.me.watching, |e| {
                        e.kid(tool(Icon::Council, "Council and calls", Drawer::Council, Binding::Council, waits))
                            .kid(tool(Icon::People, "Allies and gifts", Drawer::Allies, Binding::Allies, false))
                    })
                    .kid(tool(Icon::Book, "Chronicle", Drawer::Chronicle, Binding::Chronicle, false))
                    .kid(tool(Icon::Overlay, "Help", Drawer::Help, Binding::Help, false))
                    .kid(kit::icon_button(l, Icon::Menu, 38., UiAction::Raise(Overlay::Menu), Tip::new("Menu", "").keys("Esc"))),
            )
            .maybe(watcher),
    )
}

fn tidings(c: Common, told: Res<Tidings>, playback: Option<Res<Playback>>) -> Option<El> {
    if !c.clear() || told.hanging.is_empty() {
        return None;
    }
    let l = &c.me.livery;
    let top = if playback.is_some() { 226. } else { 60. };
    let last = c.key(Binding::Verb(Verb::LastAlert));
    let hanging = told.hanging.iter().rev().filter_map(|&id| told.get(id)).map(|t| {
        let c = match t.weight {
            Weight::Word => theme::PEARL_DIM,
            Weight::Good => theme::GOOD,
            Weight::Warning => theme::WARN,
            Weight::Grave => theme::BAD,
        };
        let grave = t.weight == Weight::Grave;
        let e = row(space::SMALL)
            .key(t.id)
            .w(332.)
            .pad(12., if grave { 10. } else { 7. })
            .surface(Surface::panel(l))
            .shadow(12.)
            .motion(Motion::Slide(Vec2::new(60., 0.)))
            .act_right(UiAction::Dismiss(t.id))
            .kid(el().w(3.).node(|n| n.align_self = AlignSelf::Stretch).fill(c).round(1.5).rigid())
            .kid(icon(t.icon, if grave { 28. } else { 22. }).tint(c))
            .kid(prose(t.text.clone(), if grave { Type::Strong } else { Type::Body }).grow())
            .when(t.times > 1, |e| e.kid(text(format!("x{}", t.times), Type::Small)));
        match t.at {
            Some(at) => e.act(UiAction::Look(place(at))).tip(
                Tip::new(t.text.clone(), format!("Told at {}. Press to look there, or with the right button to put it away.", words::clock(t.tick)))
                    .keys(last.clone()),
            ),
            None => e.act(UiAction::Dismiss(t.id)),
        }
    });
    Some(col(6.).align(AlignItems::FlexEnd).pin(None, Some(top), Some(c.canvas.margin() + 14.), None).kids(hanging))
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            ledger.pipe(mount::<LedgerSlot>).run_if(
                common_changed
                    .or_else(resource_changed::<TownFacts>)
                    .or_else(resource_changed::<ArmyFacts>)
                    .or_else(resource_changed::<Counsel>),
            ),
            cause.pipe(mount::<CauseSlot>).run_if(common_changed.or_else(resource_changed::<WarFacts>).or_else(resource_changed::<Link>)),
            system
                .pipe(mount::<SystemSlot>)
                .run_if(common_changed.or_else(resource_changed::<WarFacts>).or_else(resource_exists_and_changed::<Playback>)),
            tidings.pipe(mount::<TidingsSlot>).run_if(common_changed.or_else(resource_changed::<Tidings>)),
        )
            .in_set(crate::Draw),
    );
}
