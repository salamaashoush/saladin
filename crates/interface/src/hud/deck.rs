//! The corner where things are done: building, commanding, and running
//! whatever is in hand.

use super::cards::spirit_colour;
use super::{Common, common_changed};
use crate::action::{Barter, Trade, UiAction};
use crate::art::{Icon, Renders, Surface};
use crate::el::{El, Tip, col, el, icon, prose, row, spacer, text};
use crate::facts::army::{ArmyFacts, CompanyFact};
use crate::facts::focus::{BuildingFact, Focus, FocusFacts, Worker};
use crate::facts::town::TownFacts;
use crate::facts::war::{SiteFact, WarFacts};
use crate::interact::{BUILD_KEYS, mark};
use crate::keys::{self, Binding};
use crate::kit;
use crate::mount::mount;
use crate::theme::{self, Livery, Side, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_bridge::act::Pick;
use saladin_bridge::{Mode, Plan, Selection, Verb};
use saladin_protocol::{Field, PlayerCommand};
use saladin_sim::structures::{Pen, joins_walls, price_at};
use saladin_sim::{
    BuildState, BuildingKind, Calling, CompanyKind, Fx, GateStance, Good, Goods, Grant, Intent, NodeKind, Role, Shape,
    SiteKind, Standard, Task, Trait, company_def, structure_def,
};

pub const WIDE: f32 = 404.;
const INNER: f32 = WIDE - 28.;

pub fn build_list(t: Trade) -> &'static [BuildingKind] {
    use BuildingKind::*;
    match t {
        Trade::Hearth => &[House, Well, Store, Market, Shrine, Road, GreatWork],
        Trade::Food => &[Farm, Orchard, Mill, Bakery, Fishery, Noria, Store],
        Trade::Industry => &[Store, Smithy, PitchWorks, Harbour, Road],
        Trade::War => &[Barracks, Stable, Workshop, Harbour, Camp],
        Trade::Castle => &[Palisade, Wall, Stair, Tower, Gatehouse, GreatTower, Ditch, PitchTrench, Stakes, Postern],
    }
}

fn trade_words(t: Trade) -> (Icon, &'static str, &'static str) {
    match t {
        Trade::Hearth => (Icon::Hearth, "Hearth", "Beds, trade and a content town."),
        Trade::Food => (Icon::Grain, "Food", "From the field to the loaf."),
        Trade::Industry => (Icon::Industry, "Industry", "Arms, pitch and the sea."),
        Trade::War => (Icon::War, "War", "Halls that raise companies."),
        Trade::Castle => (Icon::Castle, "Castle", "Walls, drawn as lines you may bend."),
    }
}

pub fn build_picture(art: &Renders, k: BuildingKind, l: &Livery, w: f32, h: f32) -> El {
    match art.building(k, l.faction) {
        Some(i) => crate::el::image(i, w, h),
        None => el().centred().size(w, h).kid(icon(words::building_icon(k), h * 0.62)),
    }
}

/// Why this cannot be built yet, whatever the ground.
fn lacks(k: BuildingKind, f: &TownFacts) -> Option<String> {
    let need = structure_def(k).requires?;
    (!f.has(need)).then(|| format!("Needs a {} first.", structure_def(need).label))
}

fn effect(k: BuildingKind) -> String {
    let d = structure_def(k);
    let mut out = Vec::new();
    if d.houses > 0 {
        out.push(format!("Beds for {}.", d.houses));
    }
    if let Some(r) = d.recipe {
        let took: Vec<String> = Good::ALL
            .iter()
            .filter(|&&g| r.takes.get(g) > 0)
            .map(|&g| format!("{} {}", r.takes.get(g), words::good(g).to_lowercase()))
            .collect();
        let from = if took.is_empty() { String::new() } else { format!("{} into ", took.join(" and ")) };
        out.push(format!("{from}{} {} every {} s.", r.gives.1, words::good(r.gives.0).to_lowercase(), r.secs.to_num::<i32>()));
    }
    if d.garrison > 0 {
        out.push(format!("Holds {}.", words::count(i32::from(d.garrison), "company", "companies")));
    }
    out.push(format!("Strength {}.", d.hp));
    out.join(" ")
}

fn build_tip(k: BuildingKind, l: &Livery, f: &TownFacts, key: &str) -> Tip {
    let (line, deep) = words::building_line(k);
    let price = price_at(k, 1);
    let each = if structure_def(k).pen == Pen::Line { " For each tile." } else { "" };
    let mut tip = Tip::new(words::building_name(k, l.faction), format!("{line}\n{}{each}", effect(k)))
        .deep(deep)
        .price(kit::price_list(&price, &f.goods()));
    if !key.is_empty() {
        tip = tip.keys(key);
    }
    if let Some(why) = lacks(k, f) {
        tip = tip.fault(why);
    } else if let Some((g, n)) = f.goods().lacking(&price) {
        tip = tip.fault(format!("{n} {} short. You may lay the plan now; work begins when it is paid.", words::good(g).to_lowercase()));
    }
    tip
}

fn build_menu(c: &Common, art: &Renders, f: &TownFacts, mode: &Mode) -> El {
    let l = &c.me.livery;
    let now = c.nav.build;
    let list = build_list(now);
    let tabs = Trade::ALL.into_iter().enumerate().map(|(i, t)| {
        let (device, name, line) = trade_words(t);
        el().centred()
            .grow()
            .h(40.)
            .surface(Surface::quiet(l).chosen(t == now))
            .act(UiAction::BuildTab(t))
            .tip(Tip::new(name, line).keys(if c.nav.building { (i + 1).to_string() } else { String::new() }))
            .kid(icon(device, 26.).tint(if t == now { theme::PEARL } else { theme::PEARL_DIM }))
    });
    let two = list.len() > 5;
    let (w, h) = ((INNER - 4. * 5.) / 5., if two { 80. } else { 104. });
    let cells = list.iter().enumerate().map(|(i, &k)| {
        let shut = lacks(k, f).is_some();
        let price = price_at(k, 1);
        let poor = !f.goods().covers(&price);
        let on = matches!(mode, Mode::Build(p) if p.kind == k);
        let key = keys::name(BUILD_KEYS[i]);
        // The dearest good is what a glance needs; the tip has the rest.
        let main = Good::ALL.iter().copied().max_by_key(|&g| price.get(g)).unwrap_or(Good::Wood);
        let cost = row(2.)
            .pin(Some(3.), None, Some(3.), Some(2.))
            .justify(JustifyContent::Center)
            .kid(icon(words::good_icon(main), 16.))
            .kid(text(price.get(main).to_string(), Type::Strong).px(15.).tint(if poor { theme::BAD } else { theme::PEARL }).lifted());
        el().key(k as u64)
            .centred()
            .size(w, h)
            .rigid()
            .surface(Surface::quiet(l).chosen(on))
            .shut(shut)
            .act(UiAction::Mode(if on { Mode::Select } else { Mode::Build(Plan::of(k)) }))
            .tip(build_tip(k, l, f, if c.nav.building { &key } else { "" }))
            .kid(build_picture(art, k, l, w - 4., if two { h - 16. } else { h - 24. }).margin(0., 0., 0., 14.).tint(if shut {
                Color::srgba(0.42, 0.40, 0.40, 0.55)
            } else {
                Color::WHITE
            }))
            .kid(cost)
            .when(shut, |e| e.kid(icon(Icon::Lock, 20.).pin(None, Some(4.), Some(4.), None).tint(theme::PEARL_DIM)))
            .when(c.nav.building, |e| e.kid(row(0.).pin(Some(3.), Some(3.), None, None).kid(kit::cap(&key))))
    });
    let (_, name, line) = trade_words(now);
    kit::titled(l, "Build", Icon::Building, Some(kit::cap(&c.key(Binding::Build)).tip(Tip::new("Open the build menu", "The letters then choose a building and the numbers a page."))))
        .w(WIDE)
        .mark(mark::BUILD)
        .kid(row(4.).kids(tabs))
        .kid(
            row(space::SMALL)
                .kid(text(name, Type::Heading).px(17.))
                .kid(prose(line, Type::Small).grow())
                .kid(raze_button(c, mode)),
        )
        .kid(crate::el::flow(5.).node(|n| n.align_items = AlignItems::Stretch).kids(cells))
}

/// Puts the hammer in the hand, or lays it by.
fn raze_button(c: &Common, mode: &Mode) -> El {
    let on = *mode == Mode::Raze;
    let act = UiAction::Mode(if on { Mode::Select } else { Mode::Raze });
    let tip = Tip::new("Take down", "Click a building, or pull along walls to take many. A plan gives back all that went into it, a building up to half its price.");
    kit::icon_button(&c.me.livery, Icon::Demolish, 34., act, tip.keys(c.key(Binding::Verb(Verb::Dismantle))))
}

/// The page of the menu a building is found on.
fn trade_of(k: BuildingKind, open: Trade) -> Trade {
    std::iter::once(open).chain(Trade::ALL).find(|&t| build_list(t).contains(&k)).unwrap_or(open)
}

/// The other pieces of the same page, to change to without laying the plan by.
fn siblings(c: &Common, art: &Renders, f: &TownFacts, p: &Plan) -> El {
    let l = &c.me.livery;
    let list = build_list(trade_of(p.kind, c.nav.build));
    let side = (INNER - 4. * (list.len() as f32 - 1.)) / list.len().max(7) as f32;
    row(4.).kids(list.iter().map(|&k| {
        let shut = lacks(k, f).is_some();
        el().key(k as u64)
            .centred()
            .size(side, side)
            .rigid()
            .surface(Surface::quiet(l).chosen(k == p.kind))
            .shut(shut)
            .act(UiAction::Mode(Mode::Build(Plan::of(k))))
            .tip(build_tip(k, l, f, ""))
            .kid(build_picture(art, k, l, side - 4., side - 4.).tint(if shut { Color::srgba(0.42, 0.40, 0.40, 0.55) } else { Color::WHITE }))
    }))
}

fn plan_panel(c: &Common, art: &Renders, f: &TownFacts, p: &Plan) -> El {
    let l = &c.me.livery;
    let def = structure_def(p.kind);
    let (line, deep) = words::building_line(p.kind);
    let lined = def.pen == Pen::Line;
    let set = |p: Plan| UiAction::Mode(Mode::Build(p));
    let price = price_at(p.kind, p.level);
    let hands: &[(&str, &str)] = if lined {
        &[("R", "bend"), ("Ctrl", "slant"), ("Back", "undo"), ("Esc", "leave")]
    } else {
        &[("R", "or pull, to turn"), ("Shift", "another"), ("Esc", "leave")]
    };
    kit::titled(l, words::building_name(p.kind, l.faction), Icon::Building, Some(kit::close(l, UiAction::Mode(Mode::Select))))
        .w(WIDE)
        .kid(siblings(c, art, f, p))
        .kid(
            row(space::BASE)
                .align(AlignItems::FlexStart)
                .kid(el().centred().size(118., 104.).rigid().surface(Surface::well(l)).kid(build_picture(art, p.kind, l, 112., 98.)))
                .kid(
                    col(6.)
                        .grow()
                        .kid(prose(line, Type::Body))
                        .kid(prose(effect(p.kind), Type::Small))
                        .kid(row(5.).kid(kit::price(&price, Some(&f.goods()), 16.5)).when(lined, |e| e.kid(text("a tile", Type::Small)))),
                ),
        )
        .when(p.kind == BuildingKind::Wall, |e| {
            e.kid(row(space::SMALL).kid(text("Thick", Type::Small).w(48.)).kids((1..=3u8).map(|n| {
                kit::choice(l, &n.to_string(), p.thick == n, set(Plan { thick: n, ..*p }))
                    .tip(Tip::new(words::count(i32::from(n), "tile", "tiles"), "Each layer must be breached before the next. Three hold longest and cost three times as much."))
            })))
        })
        .when(p.kind == BuildingKind::Wall, |e| {
            e.kid(row(space::SMALL).kid(text("Towers", Type::Small).w(48.)).kids([false, true].map(|on| {
                kit::choice(l, if on { "Along it" } else { "None" }, p.towers == on, set(Plan { towers: on, ..*p }))
                    .tip(Tip::new("Towers along the wall", "One at every end and bend, and one every ten tiles between. From each, bows sweep the foot of the wall.").keys("T"))
            })))
        })
        .when(def.levels > 1 && lined, |e| {
            e.kid(
                row(space::SMALL).kid(text("Height", Type::Small).w(48.)).kids(
                    (1..=def.levels).map(|n| kit::choice(l, if n == 1 { "Low" } else { "High" }, p.level == n, set(Plan { level: n, ..*p }))),
                ),
            )
        })
        .kid(prose(deep, Type::Voice).px(16.5).tint(theme::PEARL_DIM))
        .kid(row(5.).kids(hands.iter().flat_map(|(key, does)| [kit::cap(key), text(*does, Type::Small)])).kid(spacer()).kid(raze_button(c, &Mode::Build(*p))))
}

struct Order {
    verb: Verb,
    icon: Icon,
    tip: &'static str,
}

const ORDERS: &[Order] = &[
    Order { verb: Verb::Advance, icon: Icon::Advance, tip: "March, and fight whatever shows itself on the way." },
    Order { verb: Verb::Hold, icon: Icon::Hold, tip: "Stand here. Fight what comes, follow nobody." },
    Order { verb: Verb::Patrol, icon: Icon::Patrol, tip: "Go back and forth between here and there." },
    Order { verb: Verb::Guard, icon: Icon::Guard, tip: "Stay with a company, a building or a caravan." },
    Order { verb: Verb::Charge, icon: Icon::Charge, tip: "Horse strikes at three times its weight, foot in a wedge breaks a line. Then 25 seconds to form again." },
    Order { verb: Verb::Brace, icon: Icon::Brace, tip: "Set spears. A charge into them breaks itself. Braced men do not move." },
    Order { verb: Verb::Feign, icon: Icon::Feign, tip: "Flee for six seconds, then turn. Whoever follows has lost his line." },
    Order { verb: Verb::Withdraw, icon: Icon::Withdraw, tip: "Run for the nearest store. No fighting back, and little nerve lost." },
    Order { verb: Verb::Split, icon: Icon::Split, tip: "The rear half becomes a company of its own." },
    Order { verb: Verb::Merge, icon: Icon::Merge, tip: "Join worn companies of one kind into one." },
    Order { verb: Verb::Refill, icon: Icon::Refill, tip: "Near a store, take on new men until the ranks are full." },
    Order { verb: Verb::Dismantle, icon: Icon::Disband, tip: "Send the men home. A quarter of their price comes back." },
];

fn why_not(v: Verb, held: &[&CompanyFact]) -> Option<&'static str> {
    let any = |f: &dyn Fn(&CompanyFact) -> bool| held.iter().any(|c| f(c));
    let role = |r: Role| any(&|c| company_def(c.kind).role == r);
    match v {
        Verb::Charge if !any(&|c| c.charges() || (company_def(c.kind).role == Role::Foot && c.shape == Shape::Wedge)) => {
            Some("Only heavy horse can, or foot in a wedge.")
        }
        Verb::Charge | Verb::Feign if held.iter().all(|c| c.rests > 0) => Some("They are still forming up."),
        Verb::Brace if !role(Role::Foot) => Some("Only foot can."),
        Verb::Feign if !any(&|c| matches!(c.kind, CompanyKind::Turkmens | CompanyKind::Mamluks)) => Some("Only Ayyubid horse knows how."),
        Verb::Split if !any(&|c| c.men >= 4) => Some("Too few men."),
        Verb::Merge if !held.iter().enumerate().any(|(i, a)| held[i + 1..].iter().any(|b| b.kind == a.kind)) => {
            Some("Take two companies of one kind in hand.")
        }
        Verb::Refill if held.iter().all(|c| c.men >= c.size) => Some("The ranks are full."),
        _ => None,
    }
}

fn shapes(l: &Livery, held: &[&CompanyFact]) -> El {
    let now = held.first().map(|c| c.shape).filter(|s| held.iter().all(|c| c.shape == *s));
    row(4.).kids(Shape::ALL.iter().map(|&s| {
        let (device, name, line) = words::shape(s);
        let again = held
            .iter()
            .map(|c| {
                let intent = Intent {
                    task: c.order.task,
                    at: c.order.at,
                    subject: c.order.subject,
                    facing: Some(c.order.facing),
                    width: Fx::ZERO,
                    shape: s,
                };
                PlayerCommand::Order { companies: vec![c.id], intent, queued: false }
            })
            .collect();
        el().centred()
            .grow()
            .h(34.)
            .surface(Surface::quiet(l).chosen(now == Some(s)))
            .act(UiAction::Commands(again))
            .tip(Tip::new(name, line))
            .kid(icon(device, 24.))
    }))
}

fn gauge(l: &Livery, device: Icon, name: &str, part: f32, value: String, c: Color, tip: Tip) -> El {
    row(7.)
        .grow()
        .tip(tip)
        .kid(icon(device, 20.).tint(c))
        .kid(
            col(2.)
                .grow()
                .kid(row(0.).kid(text(name, Type::Small).px(14.5)).kid(spacer()).kid(text(value, Type::Strong).px(15.5)))
                .kid(kit::bar(l, None, 6., part, c)),
        )
}

fn one_company(c: &Common, f: &CompanyFact, town: &TownFacts) -> Vec<El> {
    let l = &c.me.livery;
    let water = 100 - f.thirst;
    let mut out = vec![
        row(space::BASE)
            .kid(gauge(l, Icon::Man, "Men", f.men as f32 / f.size.max(1) as f32, format!("{} of {}", f.men, f.size), theme::GOOD, Tip::new("Men", "Refill near a store. The price is for each man missing.").deep("Worn and rested in a village of yours, they mend by themselves.")))
            .kid(gauge(l, Icon::Nerve, "Nerve", f.nerve as f32 / 100., f.spirit.word().into(), spirit_colour(f.spirit), Tip::new("Nerve", format!("{} of 100. Somewhere near 20 they run.", f.nerve)).deep("Lost to casualties, to blows from the flank or behind, to thirst and hunger, and to seeing friends flee. Regained near the commander and out of the fight.")))
            ,
        row(space::BASE)
            .kid(gauge(l, Icon::Thirst, "Water", water as f32 / 100., format!("{water}%"), if f.dry() { theme::BAD } else { theme::WATER }, Tip::new("Water", "Full within reach of a river, a well you hold, a Camp, your Keep or a town well.").deep("Dry men eat twice as much and lose heart by the second. Drink before the battle, and hold the well during it.")))
            .kid(gauge(l, Icon::Supply, "Supply", f.fed as f32 / 100., if f.strain == 0 { "At home".into() } else { format!("{}%", f.fed) }, if f.hungry() { theme::BAD } else { theme::WARN }, Tip::new("Supply", if f.strain == 0 { "Close to a store. They cost no food here.".to_string() } else { format!("Far from a store: they draw {}.{:02} rations.", f.strain / 100, f.strain % 100) }).deep("Beyond 34 tiles from your nearest store a company eats from your stock, more with every step. Plant a Camp and the bill is nothing."))),
    ];
    if f.owed() {
        out.push(
            col(4.)
                .kid(row(6.).kid(icon(Icon::Honour, 20.).tint(theme::BRASS_LIGHT)).kid(text("An honour is earned. What are they known for?", Type::Strong)))
                .kid(row(4.).kids(Trait::ALL.iter().map(|&t| {
                    let (device, name, line) = words::trait_(t);
                    row(5.)
                        .centred()
                        .grow()
                        .h(34.)
                        .surface(Surface::button(l))
                        .act(UiAction::Command(PlayerCommand::Honour { company: f.id, trait_: t }))
                        .tip(Tip::new(name, line).deep("One trait, for good."))
                        .kid(icon(device, 20.))
                        .kid(text(name, Type::Strong).px(15.5))
                }))),
        );
    }
    let blessed = f.standard != Standard::None;
    if town.has(BuildingKind::Shrine) && !blessed {
        let standard = if l.faction == saladin_sim::Faction::Crusader { Standard::Relic } else { Standard::Preacher };
        let name = if standard == Standard::Relic { "Give them a relic" } else { "Send a preacher" };
        out.push(
            kit::quiet(l, name, UiAction::Command(PlayerCommand::Attach { company: f.id, standard }))
                .h(32.)
                .tip(Tip::new(name, "They and the companies beside them rally faster and hold longer.")),
        );
    }
    out
}

fn companies(c: &Common, ids: &[u64], army: &ArmyFacts, town: &TownFacts, commander: bool, mode: &Mode) -> El {
    let l = &c.me.livery;
    let held: Vec<&CompanyFact> = army.companies.iter().filter(|f| ids.contains(&f.id)).collect();
    let (title, device) = match held.as_slice() {
        [] => ("The commander".into(), Icon::Commander),
        [one] => (one.name(), words::company_icon(one.kind)),
        many => (format!("{} companies, {} men", many.len(), many.iter().map(|f| f.men).sum::<i32>()), Icon::Standard),
    };
    let honours = match held.as_slice() {
        [one] if one.honours > 0 => Some(
            row(2.)
                .kids((0..one.honours).map(|_| icon(Icon::Star, 16.).tint(theme::BRASS_LIGHT)))
                .tip(Tip::new("Honours", one.trait_.map_or("Not yet spent.", |t| words::trait_(t).1))),
        ),
        _ => None,
    };
    let w = (INNER - 3. * 5.) / 4.;
    let orders = ORDERS.iter().map(|o| {
        let why = why_not(o.verb, &held);
        let on = *mode == Mode::Target(o.verb);
        let act = if on { UiAction::Mode(Mode::Select) } else { UiAction::Verb(o.verb) };
        let mut tip = Tip::new(o.verb.label(), o.tip).keys(c.key(Binding::Verb(o.verb)));
        if let Some(why) = why {
            tip = tip.fault(why);
        }
        let name = match o.verb {
            Verb::Feign => "Feign",
            Verb::Dismantle => "Disband",
            v => v.label(),
        };
        el().centred()
            .size(w, 54.)
            .rigid()
            .surface(Surface::quiet(l).chosen(on))
            .shut(why.is_some())
            .act(act)
            .tip(tip)
            .kid(
                col(1.)
                    .align(AlignItems::Center)
                    .kid(icon(o.icon, 25.).tint(if why.is_some() { theme::PEARL_FAINT.with_alpha(0.5) } else { theme::PEARL }))
                    .kid(text(name, Type::Small).px(14.5).tint(if why.is_some() { theme::PEARL_FAINT.with_alpha(0.6) } else { theme::PEARL_DIM })),
            )
            .kid(text(c.key(Binding::Verb(o.verb)), Type::Strong).px(14.5).tint(theme::BRASS).pin(Some(5.), Some(2.), None, None))
    });
    let mut body = kit::titled(l, &title, device, honours).w(WIDE);
    match held.as_slice() {
        [] => {
            body = body.kid(prose("Ride with a company to steady it, or walk alone and be taken. Click a company with the right button to join it.", Type::Voice).px(17.));
            return body;
        }
        [one] => body = body.kids(one_company(c, one, town)),
        many => {
            let low = many.iter().min_by_key(|f| f.nerve).expect("more than one");
            let kinds = {
                let mut kinds: Vec<(CompanyKind, i32)> = Vec::new();
                for f in many {
                    match kinds.iter_mut().find(|(k, _)| *k == f.kind) {
                        Some((_, n)) => *n += 1,
                        None => kinds.push((f.kind, 1)),
                    }
                }
                kinds
            };
            body = body
                .kid(row(space::BASE).kids(kinds.into_iter().map(|(k, n)| {
                    row(5.)
                        .hover_fill(theme::PEARL.with_alpha(0.08))
                        .round(4.)
                        .pad(4., 2.)
                        .act(UiAction::Select {
                            what: Selection { companies: many.iter().filter(|f| f.kind == k).map(|f| f.id).collect(), ..default() },
                            add: false,
                        })
                        .tip(Tip::new(company_def(k).label, "Only these."))
                        .kid(icon(words::company_icon(k), 24.))
                        .kid(text(n.to_string(), Type::Figure))
                })))
                .kid(
                    row(6.)
                        .kid(icon(Icon::Nerve, 18.).tint(spirit_colour(low.spirit)))
                        .kid(prose(format!("Weakest: {}, {}.", low.name(), low.spirit.word().to_lowercase()), Type::Small)),
                );
        }
    }
    let inside = held.iter().any(|f| f.housed);
    body.kid(shapes(l, &held))
        .kid(crate::el::flow(5.).kids(orders))
        .when(inside, |e| e.kid(kit::button(l, "Come out", UiAction::Verb(Verb::Unload)).h(34.)))
        .when(!commander && army.lord.is_some_and(|l| l.captive.is_none() && !ids.contains(&l.with)) && held.len() == 1, |e| {
            e.kid(
                kit::quiet(l, "Ride with them", UiAction::Command(PlayerCommand::Ride { with: held[0].id, to: None }))
                    .h(32.)
                    .tip(Tip::new("Ride with them", "The commander joins this company and shares its fate.")),
            )
        })
}

fn worker_row(l: &Livery, w: &Worker) -> El {
    let (device, name, _) = words::calling(w.calling);
    el().centred()
        .size(28., 28.)
        .rigid()
        .round(14.)
        .fill(if w.working { l.accent_deep } else { theme::INK })
        .edge(1.5, if w.working { l.accent_light } else { theme::WARN })
        .act(UiAction::Select { what: Selection { settlers: vec![w.id], ..default() }, add: false })
        .tip(Tip::new(name, if w.working { "At work here." } else { "On the way." }))
        .kid(icon(w.load.map_or(device, words::good_icon), 18.))
}

fn hands_row(l: &Livery, b: &BuildingFact) -> El {
    let empty = (b.hands - b.workers.len() as i32).max(0);
    row(5.)
        .kid(text("Hands", Type::Small))
        .kids(b.workers.iter().map(|w| worker_row(l, w)))
        .kids((0..empty).map(|_| el().size(28., 28.).rigid().round(14.).edge(1.5, theme::PEARL_FAINT.with_alpha(0.5)).tip(Tip::new("A free place", "The labour board fills it when enough people follow this calling."))))
}

fn wait_row(why: String) -> El {
    row(7.)
        .pad(10., 7.)
        .round(4.)
        .fill(theme::WARN.with_alpha(0.13))
        .kid(icon(Icon::Clock, 18.).tint(theme::WARN))
        .kid(prose(why, Type::Strong).tint(theme::WARN).grow())
}

fn raise_row(l: &Livery, b: &BuildingFact, town: &TownFacts) -> Vec<El> {
    let kinds: Vec<CompanyKind> =
        structure_def(b.kind).raises.iter().copied().filter(|k| company_def(*k).side.is_none_or(|s| s == l.faction)).collect();
    if kinds.is_empty() {
        return Vec::new();
    }
    let w = ((INNER - 5. * (kinds.len() as f32 - 1.)) / kinds.len() as f32).min(122.);
    let yard = kinds.into_iter().map(|k| {
        let d = company_def(k);
        let weight = (d.weight * 100).round().to_num::<i32>();
        let full = town.too_many(weight);
        let pay = town.pay_with(weight);
        let (line, deep) = words::company_line(k);
        let short = town.goods().lacking(&d.price);
        let raise = |count| UiAction::Command(PlayerCommand::Raise { at: b.id, kind: k, count });
        let tip = Tip::new(
            d.label,
            format!("{line}\n{} men in {} s. {} health, {} attack. Weighs {}.{:02} in the host.", d.men, d.raise_secs.to_num::<i32>(), d.hp, d.attack, weight / 100, weight % 100),
        )
        .deep(deep)
        .price(kit::price_list(&d.price, &town.goods()))
        .fault(if full {
            "Not even gold holds more together. Raise the Keep or settle a fief.".to_string()
        } else if let Some((g, n)) = short {
            format!("{n} {} short.", words::good(g).to_lowercase())
        } else if pay > 0 {
            format!("Beyond your strength: your host will ask {pay} gold a minute.")
        } else {
            String::new()
        });
        el().centred()
            .size(w, 118.)
            .rigid()
            .surface(Surface::button(l))
            .shut(full || short.is_some())
            .act(raise(1))
            .act_right(raise(5))
            .tip(tip)
            .kid(
                col(2.)
                    .align(AlignItems::Center)
                    .kid(icon(words::company_icon(k), 38.).tint(if short.is_some() || full { theme::PEARL_FAINT } else { theme::PEARL }))
                    .kid(text(d.label, Type::Strong).px(15.5))
                    .kid(kit::price(&d.price, Some(&town.goods()), 13.).node(|n| {
                        n.flex_wrap = FlexWrap::Wrap;
                        n.justify_content = JustifyContent::Center;
                        n.max_width = px(94.);
                    })),
            )
    });
    let queue = b.queue.iter().enumerate().map(|(i, m)| {
        el().centred()
            .size(48., 48.)
            .rigid()
            .surface(Surface::quiet(l))
            .act(UiAction::Command(PlayerCommand::CancelRaise { at: b.id, index: i as u8 }))
            .tip(Tip::new(company_def(m.kind).label, format!("{} s left, {} men out. Press to call it off and have the price back.", m.left, m.out)))
            .kid(icon(words::company_icon(m.kind), 28.))
            .when(i == 0, |e| {
                e.kid(el().size(46., 46.).pin(Some(1.), Some(1.), None, None).surface(Surface::ring(m.done as f32 / 100., 3., theme::BRASS_LIGHT)))
            })
    });
    let mut out = vec![row(5.).kids(yard)];
    if b.queue.is_empty() {
        out.push(prose("Press to raise one, with the right button to raise five.", Type::Small));
    } else {
        out.push(row(5.).kid(text("Raising", Type::Small).w(54.)).kids(queue));
    }
    out
}

fn flow_row(l: &Livery, b: &BuildingFact, town: &TownFacts) -> Option<El> {
    let shop = b.shop.as_ref()?;
    let r = shop.recipe?;
    let takes = Good::ALL.iter().copied().filter(|&g| r.takes.get(g) > 0);
    let part = |g: Good, have: i32, need: String, low: bool| {
        col(1.)
            .align(AlignItems::Center)
            .tip(Tip::new(words::good(g), need))
            .kid(icon(words::good_icon(g), 36.))
            .kid(text(have.to_string(), Type::Strong).tint(if low { theme::BAD } else { theme::PEARL }))
    };
    let each = r.secs.max(1);
    Some(
        row(space::BASE)
            .surface(Surface::well(l))
            .pad(14., 9.)
            .justify(JustifyContent::Center)
            .kids(takes.map(|g| {
                let have = shop.input.get(g);
                part(g, have, format!("{} here, {} in the stores. Each turn takes {}.", have, town.stock[g as usize].amount, r.takes.get(g)), have < r.takes.get(g))
            }))
            .kid(
                col(4.)
                    .align(AlignItems::Center)
                    .grow()
                    .kid(text(format!("{} s a turn", r.secs), Type::Small))
                    .kid(kit::bar(l, Some(118.), 9., shop.progress as f32 / 100., theme::BRASS_LIGHT))
                    .kid(text(format!("{} a minute", r.gives.1 * 60 / each), Type::Small)),
            )
            .kid(part(r.gives.0, shop.output, format!("{} made and waiting for a carrier. {} at most.", shop.output, shop.stack), shop.output >= shop.stack)),
    )
}

fn market(c: &Common, town: &TownFacts) -> El {
    let l = &c.me.livery;
    let (sell, buy, amount) = (c.nav.sell, c.nav.buy, c.nav.amount);
    let p = &town.prices.0;
    let pick = |now: Good, act: fn(Good) -> Barter| {
        row(3.).kids(Good::ALL.iter().map(|&g| {
            el().centred()
                .size(36., 34.)
                .surface(Surface::quiet(l).chosen(g == now))
                .act(UiAction::Barter(act(g)))
                .tip(Tip::new(
                    words::good(g),
                    if g == Good::Gold { "The measure of all else.".to_string() } else { format!("50 sell for {} gold and cost {}.", p.sell(g, 50).0, p.buy(g, 50).0) },
                ))
                .kid(icon(words::good_icon(g), 24.))
        }))
    };
    let gold = if sell == Good::Gold { amount } else { p.sell(sell, amount).0 };
    let got = if buy == Good::Gold { gold } else { p.affordable(buy, gold, 10_000) };
    let poor = town.stock[sell as usize].amount < amount;
    col(6.)
        .kid(row(space::SMALL).kid(text("Sell", Type::Small).w(30.)).kid(pick(sell, Barter::Sell)))
        .kid(row(space::SMALL).kid(text("Buy", Type::Small).w(30.)).kid(pick(buy, Barter::Buy)))
        .kid(
            row(space::SMALL)
                .kid(kit::choices(l, amount, &[(20, "20"), (50, "50"), (100, "100")], |n| UiAction::Barter(Barter::Amount(n))))
                .kid(spacer())
                .kid(
                    row(6.)
                        .centred()
                        .h(40.)
                        .pad(14., 0.)
                        .rigid()
                        .surface(Surface::button(l).chosen(true))
                        .shut(poor || got <= 0 || sell == buy)
                        .act(UiAction::Command(PlayerCommand::Trade { sell, amount, buy }))
                        .tip(Tip::new("Strike the bargain", "Each deal moves the price. It comes back in time.").fault(if poor { format!("Only {} in the stores.", town.stock[sell as usize].amount) } else { String::new() }))
                        .kid(icon(words::good_icon(sell), 22.))
                        .kid(text(amount.to_string(), Type::Strong))
                        .kid(icon(Icon::Forward, 14.).tint(theme::PEARL_DIM))
                        .kid(icon(words::good_icon(buy), 22.))
                        .kid(text(got.to_string(), Type::Strong)),
                ),
        )
}

fn building(c: &Common, art: &Renders, b: &BuildingFact, town: &TownFacts, army: &ArmyFacts) -> El {
    let l = &c.me.livery;
    let def = structure_def(b.kind);
    let part = b.hp as f32 / b.max.max(1) as f32;
    let standing = b.state == BuildState::Standing;
    let keep = b.kind == BuildingKind::Keep;
    let state = match b.state {
        BuildState::Standing if b.burning => "Burning",
        BuildState::Standing => "",
        BuildState::Rising => "Being built",
        BuildState::Rubble => "Rubble",
        BuildState::Blueprint => "Planned",
    };
    let level = (def.levels > 1 && standing).then(|| {
        text(words::level(b.kind, b.level), Type::Heading).px(15.5).tint(theme::PEARL)
    });
    let mut body = kit::titled(l, words::building_name(b.kind, l.faction), words::building_icon(b.kind), level).w(WIDE).kid(
        row(space::BASE)
            .align(AlignItems::FlexStart)
            .kid(
                el().centred()
                    .size(96., 80.)
                    .rigid()
                    .surface(Surface::well(l))
                    .act(UiAction::Pick(Pick::Next(b.kind)))
                    .tip(Tip::new("The next of these", "Look at each in turn."))
                    .kid(match art.frame(b.kind, l.faction).filter(|_| b.state == BuildState::Rising) {
                        Some(frame) => crate::el::image(frame, 92., 76.),
                        None => match art.stage(b.kind, l.faction, b.level) {
                            Some(i) => crate::el::image(i, 92., 76.),
                            None => build_picture(art, b.kind, l, 92., 76.),
                        },
                    }),
            )
            .kid(
                col(5.)
                    .grow()
                    .kid(prose(words::building_line(b.kind).0, Type::Small))
                    .kid(
                        row(6.)
                            .kid(kit::bar(l, None, 9., part, if part < 0.35 { theme::BAD } else { theme::GOOD }).grow())
                            .kid(text(format!("{} / {}", b.hp, b.max), Type::Small)),
                    )
                    .when(keep && b.forced > 0, |e| {
                        e.kid(text(format!("Its doors are giving way: {}%. Get men to it.", b.forced), Type::Strong).px(15.5).tint(theme::BAD))
                    })
                    .when(!state.is_empty() || b.hot, |e| {
                        let words = if b.hot { "Under attack. Nobody can mend it yet." } else { state };
                        e.kid(text(words, Type::Strong).px(15.5).tint(if b.hot || b.burning { theme::BAD } else { theme::BRASS_LIGHT }))
                    }),
            ),
    );
    if let Some(r) = &b.raising {
        let owed = Goods(std::array::from_fn(|i| r.price.0[i] - r.paid.0[i]));
        body = body
            .kid(
                row(space::SMALL)
                    .kid(kit::bar(l, None, 12., r.done as f32 / 100., theme::BRASS_LIGHT).grow())
                    .kid(text(r.left.map_or_else(|| "no hands".into(), |s| format!("{s} s")), Type::Strong)),
            )
            .when(owed != Goods::NONE, |e| e.kid(row(space::SMALL).kid(text("Still to be paid", Type::Small)).kid(kit::price(&owed, Some(&town.goods()), 15.))))
            .kid(
                row(5.)
                    .kid(
                        kit::choice(l, "Build this first", r.first, UiAction::Command(PlayerCommand::Prioritise { building: b.id, first: !r.first }))
                            .tip(Tip::new("Build this first", "Hands and goods go here before any other site.")),
                    )
                    .kid(spacer())
                    .kid(
                        kit::choice(l, if r.upgrade { "Stop" } else { "Cancel" }, false, UiAction::Command(PlayerCommand::Cancel { building: b.id, whole: false }))
                            .tip(Tip::new("Cancel", "What is paid comes back.")),
                    )
                    .when(joins_walls(b.kind) && !r.upgrade, |e| {
                        e.kid(
                            kit::choice(l, "Cancel all", false, UiAction::Command(PlayerCommand::Cancel { building: b.id, whole: true }))
                                .tip(Tip::new("Cancel all", "Everything drawn with it.")),
                        )
                    }),
            );
    }
    if let Some(w) = b.wait {
        body = body.kid(wait_row(format!("{w}.")));
    }
    if b.hands > 0 {
        body = body.kid(hands_row(l, b));
    }
    if standing {
        body = body.maybe(flow_row(l, b, town));
        if let Some(Field { crop, cap, ripe, young, .. }) = b.field {
            let trees = b.kind == BuildingKind::Orchard;
            let words = match (trees, ripe) {
                (false, true) => "Ripe. Hands are reaping.",
                (false, false) => "Growing. More hands ripen it sooner.",
                (true, true) => "Ripe. Hands are picking.",
                (true, false) if young => "Young trees. The first fruit takes longest.",
                (true, false) => "In leaf. It needs nobody until it is ripe.",
            };
            body = body.kid(
                row(space::SMALL)
                    .kid(icon(if trees { Icon::Food } else { Icon::Grain }, 26.))
                    .kid(col(3.).grow().kid(text(words, Type::Small)).kid(kit::bar(l, None, 9., crop as f32 / cap.max(1) as f32, theme::BRASS_LIGHT)))
                    .kid(text(format!("{crop} of {cap}"), Type::Strong)),
            );
        }
        if b.kind == BuildingKind::Market {
            body = body.kid(market(c, town));
        }
        if let Some((stance, open)) = b.gate {
            body = body.kid(
                row(5.)
                    .kids(GateStance::ALL.iter().map(|&g| {
                        let (device, name, line) = words::gate(g);
                        row(6.)
                            .centred()
                            .grow()
                            .h(38.)
                            .surface(Surface::quiet(l).chosen(g == stance))
                            .act(UiAction::Command(PlayerCommand::SetGate { building: b.id, stance: g }))
                            .tip(Tip::new(name, line))
                            .kid(icon(device, 24.))
                            .kid(text(name, Type::Strong))
                    }))
                    .kid(text(if open { "open" } else { "shut" }, Type::Small)),
            );
        }
        body = body.kids(raise_row(l, b, town));
        if keep {
            let n = 10;
            body = body.kid(
                row(5.)
                    .kid(
                        kit::quiet(l, "Call the levy", UiAction::Command(PlayerCommand::Levy { count: n }))
                            .h(34.)
                            .grow()
                            .shut(town.people < 12)
                            .tip(Tip::new("Call the levy", format!("{n} settlers take up spears in 8 seconds. Their work stands still.")).deep(words::company_line(CompanyKind::Levy).1)),
                    )
                    .kid(
                        row(6.)
                            .centred()
                            .grow()
                            .h(34.)
                            .surface(Surface::quiet(l).chosen(town.policy.alarm))
                            .act(UiAction::Verb(Verb::Alarm))
                            .tip(Tip::new("Sound the alarm", "Everybody runs for the Keep and the towers. Sound it again to send them back.").keys(c.key(Binding::Verb(Verb::Alarm))))
                            .kid(icon(Icon::Bell, 20.))
                            .kid(text(if town.policy.alarm { "All clear" } else { "Alarm" }, Type::Strong)),
                    ),
            );
        }
        if let Some(p) = b.passage {
            let far = if p.inward { "On their way to the Keep" } else { "On their way out" };
            body = body.kid(
                row(space::BASE)
                    .kid(icon(Icon::Postern, 20.).tint(theme::PEARL_DIM))
                    .kid(text(far, Type::Body))
                    .kid(spacer())
                    .kid(text(format!("{} s", p.left), Type::Strong)),
            );
        } else if let Some(company) = b.sally {
            let (kind, name) = army.get(company).map_or((CompanyKind::Levy, "A company".into()), |f| (f.kind, f.name()));
            let out = Intent { subject: b.id, ..Intent::to(Task::Occupy, saladin_sim::V2::ZERO) };
            body = body.kid(
                row(space::BASE).kid(icon(words::company_icon(kind), 24.)).kid(text("In the Keep", Type::Body)).kid(spacer()).kid(
                    kit::choice(l, "Send them out here", false, UiAction::Command(PlayerCommand::Order { companies: vec![company], intent: out, queued: false }))
                        .tip(Tip::new("Send them out here", format!("{name} leaves the Keep under the ground and comes up at this door."))),
                ),
            );
        }
        if b.passage.is_none() && structure_def(b.kind).garrison > 0 && !b.garrison.is_empty() {
            let inside = b.garrison.iter().filter_map(|id| army.get(*id)).map(|f| {
                row(5.).kid(icon(words::company_icon(f.kind), 24.)).kid(text(f.men.to_string(), Type::Strong)).tip(Tip::new(f.name(), f.spirit.word()))
            });
            body = body.kid(
                row(space::BASE)
                    .kid(icon(Icon::Garrison, 20.).tint(theme::PEARL_DIM))
                    .kids(inside)
                    .kid(spacer())
                    .kid(kit::choice(l, "Come out", false, UiAction::Verb(Verb::Unload)).tip(Tip::new("Come out", "Everybody inside. Then press where they should go.").keys(c.key(Binding::Verb(Verb::Unload))))),
            );
        }
        let mut last = Vec::new();
        if b.level < def.levels && b.raising.is_none() {
            let price = saladin_sim::labour::work_to_raise(b.kind, b.level + 1).0.share(b.together, 1);
            let (what, gain) = words::raise(b.kind, b.level + 1);
            last.push(
                kit::quiet(l, what, UiAction::Command(PlayerCommand::Upgrade { building: b.id }))
                    .h(34.)
                    .pad(12., 0.)
                    .kid(kit::price(&price, Some(&town.goods()), 15.))
                    .tip(Tip::new(what, gain).price(kit::price_list(&price, &town.goods())).deep("It stays in use while the work goes on.")),
            );
        }
        if !structure_def(b.kind).raises.is_empty() {
            last.push(
                el().centred()
                    .size(34., 34.)
                    .rigid()
                    .surface(Surface::quiet(l).chosen(b.rally))
                    .act(UiAction::Mode(Mode::Rally(b.id)))
                    .act_right(UiAction::Command(PlayerCommand::Rally { building: b.id, at: None }))
                    .tip(Tip::new("Muster ground", "Then press where new companies should gather. The right button forgets it."))
                    .kid(icon(Icon::Rally, 21.)),
            );
        }
        if let Some(s) = &b.shop {
            last.push(kit::icon_button(
                l,
                if s.paused { Icon::Play } else { Icon::Pause },
                34.,
                UiAction::Command(PlayerCommand::Halt { building: b.id, paused: !s.paused }),
                Tip::new(if s.paused { "Take up the work" } else { "Halt the work" }, "Hands go where they are needed, and the goods are saved."),
            ));
        }
        if b.kind == BuildingKind::PitchTrench {
            last.push(kit::button(l, "Light it", UiAction::Command(PlayerCommand::Ignite { building: b.id })).h(34.));
        }
        if !keep {
            last.push(spacer());
            last.push(kit::icon_button(
                l,
                Icon::Demolish,
                34.,
                UiAction::Verb(Verb::Dismantle),
                Tip::new("Pull it down", "Up to half its price comes back.").keys(c.key(Binding::Verb(Verb::Dismantle))),
            ));
        }
        if !last.is_empty() {
            body = body.kid(row(5.).kids(last));
        }
    }
    body
}

fn site(c: &Common, war: &WarFacts, s: &SiteFact) -> El {
    let l = &c.me.livery;
    let (device, kind, line) = words::site(s.kind);
    let owner = war.banner(s.owner);
    let mine = s.owner == c.me.id && c.me.id != 0;
    let who = match owner {
        Some(b) => row(7.)
            .kid(kit::shield(l, c.prefs.dyes, b, 24.))
            .kid(text(if mine { "Yours".into() } else { format!("Held by {}", b.name) }, Type::Strong)),
        None => text("Belongs to nobody", Type::Strong).tint(theme::PEARL_DIM),
    };
    let claim = (s.claimant != 0 && s.claim > 0 && s.claim < 100).then(|| {
        let by = war.name_of(s.claimant).to_string();
        row(space::SMALL).kid(text(format!("{by} is taking it"), Type::Small)).kid(kit::bar(l, None, 9., s.claim as f32 / 100., theme::WARN).grow())
    });
    let mut body = kit::titled(l, &s.name, device, Some(text(if s.kind == SiteKind::City { "" } else { kind }, Type::Small).tint(theme::PEARL)))
        .w(WIDE)
        .kid(
            row(space::BASE)
                .align(AlignItems::FlexStart)
                .maybe(c.renders.site(s.kind).map(|i| el().centred().size(96., 80.).rigid().surface(Surface::well(l)).kid(crate::el::image(i, 92., 76.))))
                .kid(col(6.).grow().kid(who).maybe(claim).kid(prose(line, Type::Body))),
        );
    if !s.linked && owner.is_some() {
        body = body.kid(wait_row("Cut off from the Keep. It gives nothing until it is joined again.".into()));
    }
    if s.kind == SiteKind::Village {
        let grants = Grant::ALL.iter().map(|&g| {
            let (device, name, line) = words::grant(g);
            col(3.)
                .centred()
                .grow()
                .h(70.)
                .surface(Surface::quiet(l).chosen(mine && s.grant == g))
                .shut(!mine)
                .act(UiAction::Command(PlayerCommand::SetGrant { site: s.id, grant: g }))
                .tip(Tip::new(name, line).deep("A change takes a minute to settle, and nothing is given while it does."))
                .kid(icon(device, 28.))
                .kid(text(name, Type::Strong).px(15.5))
        });
        body = body.kid(row(5.).kids(grants)).kid(prose(
            if s.unrest > 0 {
                format!("Unrest for {} s. It gives nothing until then.", s.unrest)
            } else if mine {
                words::grant(s.grant).2.to_string()
            } else {
                "Whoever holds it chooses its grant.".into()
            },
            Type::Small,
        ));
    }
    body.when(owner.is_none(), |e| {
        e.kid(prose(if s.kind == SiteKind::City { "Stand a company here unopposed for 45 seconds." } else { "Stand a company beside it, unopposed." }, Type::Voice).px(17.))
    })
}

fn settlers(c: &Common, men: &[Worker]) -> El {
    let l = &c.me.livery;
    let pinned = men.iter().any(|w| w.pinned);
    let mut by: Vec<(Calling, i32)> = Vec::new();
    for w in men {
        match by.iter_mut().find(|(k, _)| *k == w.calling) {
            Some((_, n)) => *n += 1,
            None => by.push((w.calling, 1)),
        }
    }
    let ids: Vec<u64> = men.iter().map(|w| w.id).collect();
    kit::titled(l, &words::count(men.len() as i32, "settler", "settlers"), Icon::People, None)
        .w(WIDE)
        .kid(row(space::BASE).kids(by.into_iter().map(|(k, n)| {
            let (device, name, line) = words::calling(k);
            row(5.).kid(icon(device, 24.)).kid(text(format!("{n} {}", name.to_lowercase()), Type::Body)).tip(Tip::new(name, line))
        })))
        .kid(prose("Click a deposit, a workshop or a site with the right button and they stay with it. Otherwise the labour board finds them work.", Type::Small))
        .kid(
            row(5.)
                .when(pinned, |e| {
                    e.kid(
                        kit::quiet(l, "Back to the board", UiAction::Command(PlayerCommand::Release { settlers: ids }))
                            .h(34.)
                            .tip(Tip::new("Back to the board", "They find their own work again.")),
                    )
                })
                .kid(kit::quiet(l, "Who does what", UiAction::Drawer(crate::action::Drawer::Town)).h(34.)),
        )
}

fn school(left: i32, cap: i32) -> &'static str {
    match left * 100 / cap.max(1) {
        75.. => "Teeming. The nets come up full.",
        45..75 => "Well fished. It breeds fast at this size, and gives the most in the long run.",
        _ => "Thin. The boats leave it alone until it has bred.",
    }
}

fn deposit(c: &Common, kind: NodeKind, left: i32, cap: i32, regrows: bool) -> El {
    let l = &c.me.livery;
    let (good, name, line) = words::deposit(kind);
    kit::titled(l, name, words::good_icon(good), None)
        .w(WIDE)
        .kid(row(space::SMALL).kid(kit::bar(l, None, 10., left as f32 / cap.max(1) as f32, theme::BRASS_LIGHT).grow()).kid(text(format!("{left} left"), Type::Strong)))
        .kid(prose(line, Type::Body))
        .kid(prose(if kind == NodeKind::Fish { school(left, cap) } else if regrows { "It renews itself." } else { "Hands walk 45 tiles from a store at most. Build a Store nearby to shorten the way." }, Type::Small))
}

fn stranger(c: &Common, war: &WarFacts, owner: u64, name: &str, device: Icon, line: &str, detail: El) -> El {
    let l = &c.me.livery;
    let whose = war.banner(owner);
    kit::titled(l, name, device, None)
        .w(WIDE)
        .maybe(whose.map(|b| {
            row(7.).kid(kit::shield(l, c.prefs.dyes, b, 26.)).kid(text(b.name.clone(), Type::Strong)).kid(text(
                match b.side {
                    Side::Ally => "your ally",
                    Side::Enemy => "your enemy",
                    _ => "",
                },
                Type::Small,
            ))
        }))
        .kid(detail)
        .kid(prose(line, Type::Voice).px(17.))
}

#[derive(bevy::ecs::system::SystemParam)]
struct Hand<'w> {
    town: Res<'w, TownFacts>,
    army: Res<'w, ArmyFacts>,
    war: Res<'w, WarFacts>,
    focus: Res<'w, FocusFacts>,
    mode: Res<'w, Mode>,
    picked: Res<'w, Selection>,
}

fn deck(c: Common, h: Hand) -> Option<El> {
    if !c.clear() || c.me.fallen {
        return None;
    }
    let panel = if let Mode::Build(p) = &*h.mode {
        plan_panel(&c, &c.renders, &h.town, p)
    } else if c.nav.building {
        build_menu(&c, &c.renders, &h.town, &h.mode)
    } else {
        match &h.focus.0 {
            Focus::Nothing if c.me.watching => return None,
            Focus::Nothing => build_menu(&c, &c.renders, &h.town, &h.mode),
            Focus::Companies(ids) => companies(&c, ids, &h.army, &h.town, h.picked.commander, &h.mode),
            Focus::Building(b) => building(&c, &c.renders, b, &h.town, &h.army),
            Focus::Site(s) => site(&c, &h.war, s),
            Focus::Settlers(men) => settlers(&c, men),
            Focus::Deposit { kind, left, cap, regrows } => deposit(&c, *kind, *left, *cap, *regrows),
            Focus::Foe { owner, kind, men } => {
                let (_, beat) = words::company_line(*kind);
                stranger(&c, &h.war, *owner, company_def(*kind).label, words::company_icon(*kind), beat, text(format!("{men} men in sight"), Type::Body))
            }
            Focus::FoeBuilding { owner, kind, hp, max, forced } => {
                let l = &c.me.livery;
                let bar = row(space::SMALL).kid(kit::bar(l, None, 10., *hp as f32 / (*max).max(1) as f32, theme::BAD).grow()).kid(text(format!("{hp} / {max}"), Type::Small));
                let work = if *kind == BuildingKind::Keep { "Forcing its doors" } else { "Digging under it" };
                let bar = col(4.).kid(bar).when(*forced > 0, |e| {
                    e.kid(
                        row(space::SMALL)
                            .kid(text(work, Type::Small))
                            .kid(kit::bar(l, None, 10., *forced as f32 / 100., theme::BRASS_LIGHT).grow())
                            .kid(text(format!("{forced}%"), Type::Strong)),
                    )
                });
                stranger(&c, &h.war, *owner, structure_def(*kind).label, words::building_icon(*kind), words::building_line(*kind).0, bar)
            }
        }
    };
    Some(panel.pin(None, None, Some(c.canvas.margin() + 12.), Some(12.)))
}

struct Slot;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        deck.pipe(mount::<Slot>)
            .run_if(
                common_changed
                    .or_else(resource_changed::<TownFacts>)
                    .or_else(resource_changed::<ArmyFacts>)
                    .or_else(resource_changed::<FocusFacts>)
                    .or_else(resource_changed::<Mode>)
                    .or_else(resource_changed::<Selection>),
            )
            .in_set(crate::Draw),
    );
}
