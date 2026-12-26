use super::{Common, common_changed};
use crate::action::{Drawer, Overlay, PlaybackAsk, Setting, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Motion, Tip, col, el, icon, prose, row, spacer, text};
use crate::facts::army::ArmyFacts;
use crate::facts::tell::{Advice, Counsel, Tidings, Weight};
use crate::facts::focus::{Focus, FocusFacts};
use crate::facts::town::{Stock, TownFacts, care, smoke, variety};
use crate::facts::war::{Banner, WarFacts};
use crate::keys::Binding;
use crate::kit;
use crate::mount::mount;
use crate::state::Playback;
use crate::theme::{self, Livery, Side, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_bridge::{Link, Mode, Verb};
use saladin_sim::cause::CAUSE_START;
use saladin_sim::mood::{LEAVING, WELCOMING};
use saladin_sim::structures::price_at;
use saladin_sim::{BuildState, Fx, Good, Goods, SiteKind, V2, company_def, structure_def};

struct LedgerSlot;
struct CauseSlot;
struct SystemSlot;
struct TidingsSlot;

pub fn place(at: Vec2) -> V2 {
    V2::new(Fx::from_num(at.x), Fx::from_num(at.y))
}

const PLENTY: i32 = 180;

/// It is gone, or will be before anything can be done about it.
fn failing(s: &Stock) -> bool {
    let full = s.room > 0 && s.amount >= s.room;
    !full && (s.amount == 0 || s.lasts().is_some_and(|t| t < PLENTY))
}

fn trend(s: &Stock) -> El {
    let net = s.net();
    let (device, c) = match net {
        1.. => (Icon::Up, theme::GOOD),
        0 => return text("-", Type::Small).px(14.5).tint(theme::PEARL_FAINT),
        _ => (Icon::Down, if failing(s) { theme::BAD } else { theme::WARN }),
    };
    row(1.).kid(icon(device, 12.).tint(c)).kid(text(net.abs().to_string(), Type::Strong).px(14.5).tint(c))
}

fn good_tip(g: Good, f: &TownFacts) -> Tip {
    let s = &f.stock[g as usize];
    let (line, deep) = words::good_line(g);
    let mut body = format!("{line}\n+{} in, -{} out, a minute.", s.gain, s.loss);
    if s.room > 0 {
        body = format!("{body}\nRoom for {}.", s.room);
    }
    let tip = Tip::new(words::good(g), body).deep(deep);
    match &f.short[g as usize] {
        Some(why) => tip.fault(why.clone()),
        None => tip,
    }
}

fn cell(gap: f32) -> El {
    row(gap).pad(7., 4.).rigid().round(4.).hover_fill(theme::PEARL.with_alpha(0.07))
}

/// Bread is what the eye looks for first, so it is told in full.
fn food_cell(f: &TownFacts) -> El {
    let g = Good::Food;
    let s = &f.stock[g as usize];
    let bad = failing(s);
    let under = match s.lasts() {
        _ if s.amount == 0 => text("no bread", Type::Strong).px(15.5).tint(theme::BAD),
        Some(t) if t < 600 => {
            text(format!("{} left", words::clock(t as u64 * saladin_protocol::TICKS_PER_SECOND)), Type::Strong).px(15.5).tint(if bad { theme::BAD } else { theme::WARN })
        }
        _ => trend(s),
    };
    let e = cell(8.)
        .key(g as u64)
        .tip(good_tip(g, f))
        .act(UiAction::Drawer(Drawer::Town))
        .when(bad, |e| e.fill(theme::BAD.with_alpha(0.16)))
        .kid(icon(words::good_icon(g), 44.))
        .kid(col(0.).min_w(66.).kid(text(s.amount.to_string(), Type::FigureLarge).px(27.).tint(if bad { theme::BAD } else { theme::PEARL })).kid(under));
    kit::pulse(e, bad)
}

fn good_cell(g: Good, f: &TownFacts) -> El {
    let s = &f.stock[g as usize];
    let short = f.short[g as usize].is_some();
    let c = if short && failing(s) { theme::BAD } else { theme::PEARL };
    cell(5.)
        .key(g as u64)
        .tip(good_tip(g, f))
        .kid(icon(words::good_icon(g), 28.))
        .kid(col(0.).min_w(36.).kid(text(s.amount.to_string(), Type::Figure).tint(c)).kid(trend(s)))
}

/// A lesser good: how much there is, and a word only when it fails.
fn lesser(g: Good, f: &TownFacts, asked: bool) -> El {
    let s = &f.stock[g as usize];
    let short = f.short[g as usize].is_some();
    let c = match short {
        true if failing(s) => theme::BAD,
        true => theme::WARN,
        false => theme::PEARL,
    };
    row(4.)
        .key(g as u64)
        .pad(6., 2.)
        .rigid()
        .round(4.)
        .hover_fill(theme::PEARL.with_alpha(0.07))
        .when(asked, |e| e.fill(theme::BRASS.with_alpha(0.16)))
        .tip(good_tip(g, f))
        .kid(icon(words::good_icon(g), 24.))
        .kid(text(s.amount.to_string(), Type::Strong).px(18.).tint(c))
}

/// Goods that what is in hand would take or make.
fn asked_for(c: &Common, focus: &Focus, mode: &Mode) -> Goods {
    let mut out = Goods::NONE;
    if let Mode::Build(p) = mode {
        return price_at(p.kind, p.level);
    }
    match focus {
        Focus::Building(b) => {
            if let Some(r) = &b.raising {
                out.add_all(&r.price);
            }
            if let Some(r) = b.shop.as_ref().and_then(|s| s.recipe) {
                out.add_all(&r.takes);
                out.add(r.gives.0, r.gives.1);
            }
            if b.state == BuildState::Standing {
                for d in structure_def(b.kind).raises.iter().map(|&k| company_def(k)) {
                    if d.side.is_none_or(|s| s == c.me.livery.faction) {
                        out.add_all(&d.price);
                    }
                }
            }
        }
        Focus::Deposit { kind, .. } => out.add(words::deposit(*kind).0, 1),
        _ => {}
    }
    out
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
                    text(format!("{waiting} idle"), Type::Strong).px(14.5).tint(theme::WARN)
                } else {
                    text("all at work", Type::Small).px(14.5)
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
    let by_homes = f.served.iter().map(|&n| care(n, f.homes)).sum::<i32>() + smoke(f.smoked, f.homes) + variety(f);
    row(6.)
        .pad(7., 4.)
        .rigid()
        .round(4.)
        .hover_fill(theme::PEARL.with_alpha(0.07))
        .act(UiAction::Drawer(Drawer::Town))
        .tip(
            Tip::new(
                format!("Mood: {word}"),
                format!(
                    "{} now, moving to {}.\nRations, {}: {by_ration:+}. Tax, {}: {by_tax:+}. The homes: {by_homes:+}.",
                    f.mood,
                    f.mood_to,
                    ration.to_lowercase(),
                    tax.to_lowercase()
                ),
            )
            .deep("At 50 and above people arrive. Under 25 they leave, more at a time the larger the town. Without bread it falls by ten more every minute. A well, a bakery, a shrine and a market lift it by up to 10 each, as far as they reach the homes.")
            .keys(c.key(Binding::Town)),
        )
        .kid(icon(if f.mood < WELCOMING { Icon::MoodLow } else { Icon::Mood }, 28.).tint(bright))
        .kid(
            col(0.).min_w(30.).kid(text(f.mood.to_string(), Type::Figure)).kid(match f.mood_to - f.mood {
                0 => text("steady", Type::Small).px(14.5),
                d => row(1.)
                    .kid(icon(if d > 0 { Icon::Up } else { Icon::Down }, 11.).tint(if d > 0 { theme::GOOD } else { theme::WARN }))
                    .kid(text(f.mood_to.to_string(), Type::Strong).px(14.5).tint(theme::PEARL_DIM)),
            }),
        )
}

fn strength_cell(f: &TownFacts, a: &ArmyFacts) -> El {
    let led = (f.led + 50).div_euclid(100);
    let pay = f.pay_with(0);
    row(6.)
        .pad(7., 4.)
        .rigid()
        .round(4.)
        .hover_fill(theme::PEARL.with_alpha(0.07))
        .tip(
            Tip::new("Host", format!("Your companies weigh {}.{:02} of {} you can lead. {} men.", f.led / 100, f.led % 100, f.cap, a.men))
                .deep("Most companies weigh one, spear guard and light horse less. Raise the Keep for two more, a hall of arms for one, and settle fiefs for one each. Half as many again serve for gold, and each asks more than the last. Unpaid, they go home.")
                .fault(if pay > 0 { format!("Those beyond your strength cost {pay} gold a minute.") } else { String::new() }),
        )
        .kid(icon(Icon::Standard, 28.))
        .kid(
            col(0.)
                .min_w(44.)
                .kid(text(format!("{led}/{}", f.cap), Type::Figure).tint(if pay > 0 { theme::WARN } else { theme::PEARL }))
                .kid(text(if pay > 0 { format!("{pay} gold/min") } else { format!("{} men", a.men) }, Type::Small).px(14.5)),
        )
}

const FIRST: [Good; 4] = [Good::Food, Good::Wood, Good::Stone, Good::Gold];

/// The one thing that cannot wait, in words; the rest stand beside it as
/// signs until somebody looks.
fn dangers(counsel: &Counsel) -> Option<El> {
    // The bread speaks for itself above.
    let mut all = counsel.0.iter().filter(|a| a.icon != Icon::Food);
    let first = all.next()?;
    let act = |a: &Advice| match a.at {
        Some(at) => UiAction::Look(place(at)),
        None => UiAction::Drawer(Drawer::Town),
    };
    let tip = |a: &Advice| Tip::new("Counsel", a.text.clone()).deep(a.deep);
    let line = row(space::SMALL)
        .key(1)
        .h(36.)
        .pad(11., 0.)
        .round(4.)
        .fill(if first.urgent { theme::ALARM.with_alpha(0.93) } else { theme::NIGHT.with_alpha(0.66) })
        .edge(1., if first.urgent { theme::BRASS_LIGHT.with_alpha(0.8) } else { Color::NONE })
        .hover_fill(theme::WALNUT_LIGHT.with_alpha(0.95))
        .tip(tip(first))
        .act(act(first))
        .kid(icon(first.icon, 23.).tint(theme::PEARL))
        .kid(text(first.text.clone(), if first.urgent { Type::Strong } else { Type::Voice }).px(18.5).tint(theme::PEARL));
    let rest = all.enumerate().map(|(i, a)| {
        el().key(2 + i as u64)
            .centred()
            .size(36., 36.)
            .round(18.)
            .fill(theme::NIGHT.with_alpha(0.72))
            .edge(1., if a.urgent { theme::WARN } else { theme::BRASS.with_alpha(0.4) })
            .hover_fill(theme::WALNUT_LIGHT.with_alpha(0.95))
            .tip(tip(a))
            .act(act(a))
            .kid(icon(a.icon, 22.).tint(if a.urgent { theme::WARN } else { theme::PEARL_DIM }))
    });
    Some(row(5.).key(0).aligned_self(AlignSelf::FlexStart).kid(line).kids(rest))
}

fn ledger(c: Common, facts: (Res<TownFacts>, Res<ArmyFacts>, Res<FocusFacts>, Res<WarFacts>), counsel: Res<Counsel>, mode: Res<Mode>) -> Option<El> {
    let (f, a, focus, war) = facts;
    // The fallen have no town left to count.
    if !c.clear() || c.me.fallen && !c.me.watching || f.standing.is_empty() {
        return None;
    }
    let l = &c.me.livery;
    let all = c.prefs.all_goods;
    let asked = asked_for(&c, &focus.0, &mode);
    let wanted = |g: Good| asked.get(g) > 0;
    let lesser_goods = Good::ALL.iter().copied().filter(|g| !FIRST.contains(g));
    let (shown, hidden): (Vec<Good>, Vec<Good>) = lesser_goods.filter(|&g| f.shown[g as usize] || wanted(g)).partition(|&g| all || wanted(g) || f.short[g as usize].is_some());
    // Whose goods these are has to be said when they are not one's own.
    let whose = c.me.watching.then(|| war.banner(c.me.id)).flatten().map(|b| {
        row(7.)
            .key(3)
            .aligned_self(AlignSelf::FlexStart)
            .h(34.)
            .pad(9., 0.)
            .round(4.)
            .fill(theme::NIGHT.with_alpha(0.72))
            .kid(kit::shield(l, c.prefs.dyes, b, 21.))
            .kid(text(format!("The town of {}", b.name), Type::Strong))
    });
    let main = row(0.)
        .kid(food_cell(&f))
        .kid(divider().margin(3., 0., 3., 0.))
        .kids(FIRST[1..].iter().map(|&g| good_cell(g, &f)))
        .kid(divider().margin(3., 0., 3., 0.))
        .kid(people_cell(&c, &f))
        .kid(mood_cell(&c, &f))
        .kid(strength_cell(&f, &a));
    let panel = col(2.)
        .key(0)
        .surface(Surface::panel(l))
        .pad(7., 5.)
        .shadow(16.)
        .solid()
        .aligned_self(AlignSelf::FlexStart)
        .mark("ledger")
        .kid(main);
    let (sign, tip) = if all {
        ("less".to_string(), Tip::new("Every good", "Press to see only those that run short or are asked for."))
    } else {
        let list: Vec<String> = hidden.iter().map(|&g| format!("{} {}", words::good(g), f.stock[g as usize].amount)).collect();
        (format!("+{} goods", hidden.len()), Tip::new("In the stores", format!("{}.", list.join(", "))).deep("They show by themselves when they run short, and when what you have in hand asks for them. Press to keep them in sight."))
    };
    let more = (!shown.is_empty() || !hidden.is_empty()).then(|| {
        row(1.)
            .key(1)
            .aligned_self(AlignSelf::FlexStart)
            .h(34.)
            .pad(5., 0.)
            .round(4.)
            .fill(theme::NIGHT.with_alpha(0.72))
            .solid()
            .kids(shown.iter().map(|&g| lesser(g, &f, wanted(g))))
            .when(all || !hidden.is_empty(), |e| {
                e.kid(
                    row(0.)
                        .key(100)
                        .centred()
                        .h(26.)
                        .pad(8., 0.)
                        .round(4.)
                        .hover_fill(theme::PEARL.with_alpha(0.12))
                        .act(UiAction::Set(Setting::AllGoods(!all)))
                        .tip(tip)
                        .kid(text(sign, Type::Strong).px(15.5).tint(theme::BRASS_LIGHT)),
                )
            })
    });
    Some(col(space::SMALL).pin(Some(c.canvas.margin() + 14.), Some(12.), None, None).kid(panel).maybe(whose).maybe(dangers(&counsel).map(|d| d.key(2))).maybe(more))
}

fn cause_bar(c: &Common, b: &Banner, right: bool, w: f32, h: f32, me: &Banner) -> El {
    let dye = c.prefs.dyes.of(b.seat, b.side);
    let part = b.cause as f32 * 10. / CAUSE_START as f32;
    let low = b.cause <= 250 && !b.fallen;
    let title = if b.id == me.id { format!("{} (you)", b.name) } else { b.name.clone() };
    let state = match b.side {
        _ if b.fallen => "This host has dissolved.".into(),
        Side::Mine if b.beset => format!("Besieged: you lose 30 a minute and the City works for nobody. {} of 1000 left.", b.cause),
        _ if b.beset => format!("Besieged: loses 30 a minute, and the City works for nobody while they hold it. {} of 1000 left.", b.cause),
        _ if b.stewarded => "Away. A steward minds the realm.".into(),
        Side::Mine | Side::Ally => format!("{} of 1000 left, losing {}.{:02} a second.", b.cause, b.drain / 100, b.drain % 100),
        _ => format!("{} of 1000 left. {}", b.cause, words::count(b.sites, "place held", "places held")),
    };
    let tip = Tip::new(title, state).deep(
        "Drained by men lost beyond those slain, by a fallen Keep (400) or commander (250), by an enemy in the City, by his finished great work, and by a host before the Keep. At nothing, the host dissolves. Help is offered at 750, 500 and 250.",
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
    if b.beset {
        line.insert(2, icon(Icon::Castle, 20.).tint(theme::BAD).motion(Motion::Pulse));
    }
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
    // What is left between the ledger and the tidings, less crests and numbers.
    let (left, right) = c.canvas.crown();
    let w = if c.canvas.narrow() { ((c.canvas.size.x - left - right - 276.) / 2.).clamp(88., 132.) } else { 160. };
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
            .w(326.)
            .kid(
                row(space::SMALL)
                    .kid(icon(Icon::Eye, 20.))
                    .kid(kit::heading(if p.recorded { "A recorded match" } else { "Watching" }))
                    .kid(spacer())
                    .kid(text(format!("{} of {}", words::clock(now), words::clock(p.length)), Type::Small)),
            )
            .when(p.recorded, |e| e.kid(kit::slider(l, crate::action::Dial::Seek, now as f32, (0., p.length.max(1) as f32), 200., 296.)))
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
                    .or_else(resource_changed::<Counsel>)
                    .or_else(resource_changed::<FocusFacts>)
                    .or_else(resource_changed::<Mode>)
                    .or_else(|me: Res<crate::facts::Me>, war: Res<WarFacts>| me.watching && war.is_changed()),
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
