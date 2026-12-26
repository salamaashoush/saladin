//! One panel at a time opens beside the field: the town, the allies, the
//! chronicle, the council's record, and help.

use super::top::place;
use super::{Common, common_changed};
use crate::action::{Drawer, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Motion, Tip, col, el, icon, prose, row, spacer, text};
use crate::facts::tell::{Tidings, Weight};
use crate::facts::town::{TownFacts, care, smoke, variety};
use crate::facts::war::{AllyMind, Banner, WarFacts};
use crate::keys::Binding;
use crate::kit;
use crate::mount::mount;
use crate::theme::{self, Livery, Side, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_bridge::Mode;
use saladin_protocol::{Deputies, PlayerCommand, SignalKind};
use saladin_sim::planner::voice;
use saladin_sim::labour::{CALLINGS, quotas};
use saladin_sim::mood::{FEAST, FEAST_SECS, SERVICES, WELCOMING, feast_price};
use saladin_sim::rules::TRIBUTE_PCT;
use saladin_sim::{BuildingKind, Calling, Good, Ration, Tax, structure_def};

const WIDE: f32 = 428.;

fn labour(l: &Livery, f: &TownFacts) -> El {
    let shares = f.policy.labour;
    let wanted = quotas(shares, f.people);
    let set = |i: usize, to: i32| {
        let mut next = shares;
        next[i] = to.clamp(0, 9) as u8;
        // Nobody at all is no order.
        (next != [0; CALLINGS] && next != shares).then_some(UiAction::Command(PlayerCommand::SetLabour { shares: next }))
    };
    let step = |device: Icon, act: Option<UiAction>| {
        let e = el().centred().size(28., 28.).rigid().surface(Surface::quiet(l)).kid(icon(device, 14.));
        match act {
            Some(a) => e.act(a),
            None => e.act(UiAction::ShowBuild(false)).shut(true),
        }
    };
    let rows = Calling::ALL.iter().map(|&c| {
        let i = c as usize;
        let (device, name, line) = words::calling(c);
        let (now, want) = (f.callings[i], wanted[i]);
        let short = now < want;
        let tip = Tip::new(name, format!("{line}.\n{now} do it now, {want} are meant to."))
            .deep(if short { "Those missing found no place. Build more of what they work at, or give their share to another calling." } else { "The share is of all the people you have, now and later." });
        // Nine grains: press one to set the share.
        let grains = row(3.).kids((1..=9).map(|n| {
            let on = n <= i32::from(shares[i]);
            let e = el().size(12., 24.).rigid().round(2.).fill(if on { l.accent_light } else { theme::INK }).hover_fill(theme::BRASS_LIGHT);
            match set(i, if on && n == i32::from(shares[i]) { n - 1 } else { n }) {
                Some(a) => e.act(a),
                None => e,
            }
        }));
        row(space::SMALL)
            .key(i as u64)
            .h(38.)
            .tip(tip)
            .kid(icon(device, 28.))
            .kid(text(name, Type::Body).w(96.))
            .kid(step(Icon::Minus, set(i, i32::from(shares[i]) - 1)))
            .kid(grains)
            .kid(step(Icon::Plus, set(i, i32::from(shares[i]) + 1)))
            .kid(spacer())
            .kid(text(now.to_string(), Type::Figure).tint(if short { theme::WARN } else { theme::PEARL }))
            .when(short, |e| e.kid(text(format!("of {want}"), Type::Small)))
    });
    col(1.).kids(rows)
}

/// What the homes, the great work and the feast do to the mood.
fn comforts(l: &Livery, f: &TownFacts) -> El {
    let cell = |device: Icon, by: i32, tip: Tip| {
        row(3.).centred().grow().h(30.).surface(Surface::well(l)).tip(tip).kid(icon(device, 19.).tint(theme::PEARL_DIM)).kid(kit::signed(by, Type::Strong).px(15.5))
    };
    let services = SERVICES.iter().zip(f.served).map(|(&kind, n)| {
        let name = words::building_name(kind, l.faction);
        let device = match kind {
            BuildingKind::Well => Icon::Well,
            BuildingKind::Bakery => Icon::Flour,
            BuildingKind::Shrine => Icon::Star,
            _ => Icon::Trade,
        };
        let line = if f.homes == 0 { "No home stands yet.".into() } else { format!("Reaches {n} of {}.", words::count(f.homes, "home", "homes")) };
        cell(device, care(n, f.homes), Tip::new(name, line).deep("Up to 10 when it reaches every home: nine tiles of open ground, or fifteen along a road."))
    });
    let smoke = (f.smoked > 0).then(|| {
        cell(Icon::Fire, smoke(f.smoked, f.homes), Tip::new("Smoke and stench", format!("{} of {} lie in it.", f.smoked, words::count(f.homes, "home", "homes"))).deep("Smithies, stables, pitch works and fisheries foul the air for seven tiles around."))
    });
    let pride = (f.pride > 0).then(|| cell(Icon::Crown, f.pride, Tip::new(words::building_name(BuildingKind::GreatWork, l.faction), "Everybody is proud of it.")));
    let had: Vec<&str> = words::DISHES.iter().zip(f.table).filter(|(_, came)| *came).map(|(name, _)| *name).collect();
    let line = if had.is_empty() { "Nothing but what lies in the stores.".into() } else { format!("Lately: {}.", had.join(", ")) };
    let table = cell(Icon::Food, variety(f), Tip::new("The table", line).deep("Bread, fish, game and fruit. Every kind after the first lifts the mood by 4, for as long as it keeps coming in."));
    row(4.).kids(services).kid(table).maybe(smoke).maybe(pride)
}

fn feast(l: &Livery, f: &TownFacts) -> El {
    if f.feast > 0 {
        return row(space::SMALL)
            .h(38.)
            .kid(icon(Icon::Mood, 22.).tint(theme::GOOD))
            .kid(text(format!("They feast for {} s more.", f.feast), Type::Body).grow())
            .kid(kit::signed(FEAST, Type::Strong));
    }
    let price = feast_price(f.people);
    let tip = Tip::new("Hold a feast", format!("Lifts the mood by {FEAST} for {FEAST_SECS} seconds.")).price(kit::price_list(&price, &f.goods()));
    let short = f.goods().lacking(&price);
    kit::quiet(l, "Hold a feast", UiAction::Command(PlayerCommand::Feast))
        .h(38.)
        .kid(kit::price(&price, Some(&f.goods()), 15.5))
        .shut(short.is_some() || f.people == 0)
        .tip(match short {
            Some((g, n)) => tip.fault(format!("{n} {} short.", words::good(g).to_lowercase())),
            None => tip,
        })
}

/// What the player can leave to others, each part by itself.
fn deputies(l: &Livery, now: Deputies) -> El {
    let part = |name: &str, on: bool, then: Deputies, line: &str| {
        col(0.)
            .centred()
            .grow()
            .h(38.)
            .surface(Surface::quiet(l).chosen(on))
            .act(UiAction::Command(PlayerCommand::Delegate(then)))
            .tip(Tip::new(format!("{name}: {}", if on { "in a deputy's hands" } else { "in your hands" }), line).deep("Take it back at any time. What he has ordered stands until you order otherwise."))
            .kid(text(name, Type::Strong))
    };
    row(4.)
        .kid(part("Town", now.town, Deputies { town: !now.town, ..now }, "He sets people to work, builds, walls the town, and sees to bread, tax and trade."))
        .kid(part("Muster", now.muster, Deputies { muster: !now.muster, ..now }, "He raises companies as the stores allow."))
        .kid(part("Battle", now.battle, Deputies { battle: !now.battle, ..now }, "He leads companies that are face to face with the enemy."))
        .kid(part("Watch", now.watch, Deputies { watch: !now.watch, ..now }, "Idle companies near the Keep go out to an enemy they can beat, stand before it against a stronger one, and return."))
}

fn town(c: &Common, f: &TownFacts) -> El {
    let l = &c.me.livery;
    let policy = |ration, tax| UiAction::Command(PlayerCommand::SetPolicy { ration, tax });
    let label = |words: &str| row(4.).kid(text(words, Type::Small).w(46.));
    let rations = label("Bread").kids(Ration::ALL.iter().map(|&r| {
        let (name, by) = words::ration(r);
        let eats = saladin_sim::mood::eaten(r, f.people);
        col(0.)
            .centred()
            .grow()
            .h(48.)
            .surface(Surface::quiet(l).chosen(f.policy.ration == r))
            .act(policy(r, f.policy.tax))
            .tip(Tip::new(format!("{name} rations"), format!("{eats} food a minute. Mood {by:+}.")))
            .kid(text(name, Type::Strong))
            .kid(kit::signed(by, Type::Small).px(15.))
    }));
    let taxes = label("Tax").kids(Tax::ALL.iter().map(|&t| {
        let (name, by) = words::tax(t);
        let gives = saladin_sim::mood::taxed(t, f.people);
        col(0.)
            .centred()
            .grow()
            .h(48.)
            .surface(Surface::quiet(l).chosen(f.policy.tax == t))
            .act(policy(f.policy.ration, t))
            .tip(Tip::new(format!("{name} tax"), format!("{}.{} gold a minute. Mood {by:+}.", gives / 10, gives % 10)))
            .kid(text(name, Type::Strong))
            .kid(kit::signed(by, Type::Small).px(15.))
    }));
    let arrive = if f.mood < WELCOMING {
        "Nobody new comes while the mood is under 50.".to_string()
    } else if f.people >= f.beds {
        "Somebody would come, but there is no bed for him.".to_string()
    } else {
        format!("A new settler every {} seconds.", saladin_sim::mood::arrival_secs(f.mood))
    };
    let waits = f.idle.iter().take(3).map(|(w, n)| {
        row(space::SMALL)
            .kid(icon(Icon::Clock, 18.).tint(theme::WARN))
            .kid(text(n.to_string(), Type::Strong).w(22.))
            .kid(prose(format!("{w}."), Type::Body).grow())
    });
    let held: Vec<El> = f
        .held_up
        .iter()
        .take(3)
        .map(|(id, kind, w)| {
            row(space::SMALL)
                .key(*id)
                .pad(6., 4.)
                .round(4.)
                .hover_fill(theme::PEARL.with_alpha(0.08))
                .act(UiAction::LookAt(*id))
                .kid(icon(words::building_icon(*kind), 20.).tint(theme::WARN))
                .kid(prose(format!("{}: {}.", structure_def(*kind).label, w.to_string().to_lowercase()), Type::Body).grow())
                .kid(icon(Icon::Forward, 12.).tint(theme::PEARL_FAINT))
        })
        .collect();
    let any = !f.idle.is_empty() || !held.is_empty();
    let mood = row(space::SMALL)
        .kid(icon(if f.mood < WELCOMING { Icon::MoodLow } else { Icon::Mood }, 28.).tint(if f.mood < WELCOMING { theme::WARN } else { theme::GOOD }))
        .kid(text(f.mood.to_string(), Type::FigureLarge))
        .kid(col(3.).grow().kid(kit::bar(l, None, 9., f.mood as f32 / 100., if f.mood < WELCOMING { theme::WARN } else { theme::GOOD })).kid(text(
            if f.mood == f.mood_to { "settled".to_string() } else { format!("moving to {}", f.mood_to) },
            Type::Small,
        )));
    let work = col(space::SMALL)
        .rigid()
        .kid(row(space::SMALL).kid(kit::section("Who does what").grow()).kid(text(format!("{} people, {} beds", f.people, f.beds), Type::Small)))
        .kid(labour(l, f))
        .when(any, |e| e.kid(kit::section("Who waits, and why")).kid(col(4.).kids(waits).kids(held)));
    let rule = col(space::SMALL).rigid().kid(kit::section("Mood")).kid(mood).kid(prose(arrive, Type::Small)).kid(comforts(l, f)).kid(rations).kid(taxes).kid(feast(l, f)).kid(kit::section("Deputies")).kid(deputies(l, f.deputies));
    kit::titled(l, "The town", Icon::People, Some(kit::close(l, UiAction::ShutDrawer)))
        .kid(if short(c) {
            row(space::WIDE).align(AlignItems::FlexStart).kid(work.w(WIDE - 28.)).kid(rule.w(WIDE - 110.))
        } else {
            col(space::SMALL).kid(work).kid(rule)
        }.scrolls())
}

/// Too low a screen for the ledger, a tall panel and the map in one column.
fn short(c: &Common) -> bool {
    c.canvas.size.y < 1040.
}

/// What an ally's bot is about, in its own voice.
fn mind(c: &Common, war: &WarFacts, m: &AllyMind) -> El {
    let l = &c.me.livery;
    let Some(p) = &m.plan else {
        return prose("He has not made up his mind yet.", Type::Voice).px(17.).tint(theme::PEARL_DIM);
    };
    let (device, name) = words::goal(p.goal);
    let whom = war.site(p.subject).map(|s| s.name.clone()).or_else(|| war.banner(p.subject).map(|b| b.name.clone()));
    let title = whom.map_or_else(|| name.to_string(), |w| format!("{name}: {w}"));
    let n = p.steps.len();
    let steps = row(4.).kids((0..n).map(|i| {
        let c = match i.cmp(&usize::from(p.at)) {
            std::cmp::Ordering::Less => l.accent_light,
            std::cmp::Ordering::Equal => theme::BRASS_LIGHT,
            std::cmp::Ordering::Greater => theme::PEARL_FAINT.with_alpha(0.4),
        };
        el().grow().h(5.).round(2.5).fill(c)
    }));
    let now = p.steps.get(usize::from(p.at)).map(|s| format!("{} now, step {} of {n}.", words::step_name(s.step), p.at + 1));
    col(5.)
        .kid(row(space::SMALL).kid(icon(device, 24.).tint(theme::BRASS_LIGHT)).kid(text(title, Type::Strong)))
        .kid(prose(format!("\"{}\"", war.aloud(m.id, |n| voice::plan(p, n))), Type::Voice).px(17.))
        .when(n > 0, |e| e.kid(steps))
        .maybe(now.map(|t| text(t, Type::Small)))
}

fn ally(c: &Common, war: &WarFacts, b: &Banner, town: &TownFacts) -> El {
    let l = &c.me.livery;
    let gift = row(3.).kids([Good::Food, Good::Wood, Good::Stone, Good::Gold, Good::Arms].map(|g| {
        let amount = 50;
        let have = town.stock[g as usize].amount;
        el().centred()
            .size(40., 36.)
            .surface(Surface::quiet(l))
            .shut(have < amount || b.fallen)
            .act(UiAction::Command(PlayerCommand::Tribute { to: b.id, good: g, amount }))
            .tip(
                Tip::new(format!("Send {amount} {}", words::good(g).to_lowercase()), format!("{} of it arrives. The road takes the rest.", amount * TRIBUTE_PCT / 100))
                    .fault(if have < amount { format!("You have {have}.") } else { String::new() }),
            )
            .kid(icon(words::good_icon(g), 25.))
    }));
    let who = match b.control {
        _ if b.fallen => "fallen",
        _ if b.stewarded => "away, his steward minds the realm",
        saladin_protocol::Control::Human => "a player",
        saladin_protocol::Control::Bot { .. } => "a bot",
    };
    col(space::SMALL)
        .key(b.id)
        .surface(Surface::well(l))
        .pad(12., 10.)
        .kid(
            row(space::SMALL)
                .kid(kit::shield(l, c.prefs.dyes, b, 34.))
                .kid(col(0.).kid(text(b.name.clone(), Type::Strong).px(18.)).kid(text(who, Type::Small)))
                .kid(spacer())
                .kid(col(0.).align(AlignItems::FlexEnd).kid(text(b.cause.to_string(), Type::Figure)).kid(text("Cause", Type::Small))),
        )
        .maybe(war.minds.iter().find(|m| m.id == b.id && !b.fallen).map(|m| mind(c, war, m)))
        .kid(row(space::SMALL).kid(icon(Icon::Gift, 18.).tint(theme::PEARL_DIM)).kid(gift))
}

fn allies(c: &Common, war: &WarFacts, town: &TownFacts) -> El {
    let l = &c.me.livery;
    let friends: Vec<&Banner> = war.banners.iter().filter(|b| b.side == Side::Ally).collect();
    let needs = row(4.).kids([Good::Food, Good::Wood, Good::Stone, Good::Gold, Good::Arms].map(|g| {
        el().centred()
            .size(40., 36.)
            .surface(Surface::quiet(l))
            .act(UiAction::Mode(Mode::Signal(SignalKind::Need(g))))
            .tip(Tip::new(format!("Ask for {}", words::good(g).to_lowercase()), "Then press where it should go."))
            .kid(icon(words::good_icon(g), 25.))
    }));
    kit::titled(l, "Allies", Icon::Hand, Some(kit::close(l, UiAction::ShutDrawer)))
        .when(friends.is_empty(), |e| {
            e.kid(prose("You stand alone in this war. Nobody else shares your banner.", Type::Voice))
        })
        .kids(friends.iter().map(|b| ally(c, war, b, town)))
        .when(!friends.is_empty(), |e| {
            e.kid(kit::section("Ask for help")).kid(needs).kid(prose(
                "Bots beside you hear signals too, and answer them when they can.",
                Type::Small,
            ))
        })
}

fn chronicle(c: &Common, told: &Tidings) -> El {
    let l = &c.me.livery;
    // Something that happened long ago may be told late.
    let mut all: Vec<_> = told.all.iter().rev().collect();
    all.sort_by_key(|t| std::cmp::Reverse(t.tick));
    let lines = all.into_iter().take(60).map(|t| {
        let tint = match t.weight {
            Weight::Word => theme::PEARL_DIM,
            Weight::Good => theme::GOOD,
            Weight::Warning => theme::WARN,
            Weight::Grave => theme::BAD,
        };
        let e = row(space::SMALL)
            .key(t.id)
            .pad(6., 5.)
            .round(4.)
            .rigid()
            .kid(text(words::clock(t.tick), Type::Small).w(42.))
            .kid(icon(t.icon, 20.).tint(tint))
            .kid(prose(t.text.clone(), Type::Body).grow())
            .when(t.times > 1, |e| e.kid(text(format!("x{}", t.times), Type::Small)));
        match t.at {
            Some(at) => e.hover_fill(theme::PEARL.with_alpha(0.08)).act(UiAction::Look(place(at))),
            None => e,
        }
    });
    kit::titled(l, "Chronicle", Icon::Book, Some(kit::close(l, UiAction::ShutDrawer)))
        .when(told.all.is_empty(), |e| e.kid(prose("Nothing worth writing down has happened yet.", Type::Voice)))
        .kid(col(1.).scrolls().kids(lines))
}

fn council(c: &Common, war: &WarFacts) -> El {
    let l = &c.me.livery;
    let made = &war.council_made.made;
    let moments = saladin_sim::Moment::ALL.iter().map(|&m| {
        let (name, _) = words::moment(m);
        let chosen = made.iter().find(|(k, _)| *k == m).map(|(_, ch)| words::choice(m, c.me.faction, *ch));
        col(5.).surface(Surface::well(l)).pad(12., 10.).kid(kit::heading(name)).kid(match chosen {
            Some((device, name, line)) => row(space::BASE)
                .kid(icon(device, 32.).tint(theme::BRASS_LIGHT))
                .kid(col(1.).grow().kid(text(name, Type::Strong)).kid(prose(line, Type::Small))),
            None => prose(
                match m {
                    saladin_sim::Moment::KeepTwo => "Raise the Keep once.",
                    saladin_sim::Moment::HolyCity => "Take the Holy City, or stand within its sight.",
                    saladin_sim::Moment::KeepThree => "Raise the Keep a second time.",
                },
                Type::Voice,
            )
            .px(17.)
            .tint(theme::PEARL_DIM),
        })
    });
    let me = war.banner(c.me.id);
    let calls = [750, 500, 250].map(|at| {
        let past = me.is_some_and(|b| b.cause < at);
        row(space::SMALL)
            .kid(icon(if past { Icon::Check } else { Icon::Horn }, 20.).tint(if past { theme::PEARL_FAINT } else { theme::BRASS_LIGHT }))
            .kid(text(format!("At {at} Cause"), Type::Body).tint(if past { theme::PEARL_FAINT } else { theme::PEARL }))
            .kid(spacer())
            .kid(text(if past { "answered" } else { "help will be offered" }, Type::Small))
    });
    let asked = war.council.map(|m| {
        col(space::SMALL)
            .surface(Surface::vellum(l))
            .pad(18., 16.)
            .kid(text(words::moment(m).0, Type::Title).px(22.).tint(theme::RUBRIC))
            .kids(super::letters::choices(l, m, c.me.faction))
    });
    let settled = asked.is_none();
    let moments = moments.filter(|_| settled);
    kit::titled(l, "Council and calls", Icon::Council, Some(kit::close(l, UiAction::ShutDrawer)))
        .maybe(asked)
        .kids(moments)
        .when(settled, |e| {
            e.kid(kit::section("Calls for help"))
                .kids(calls)
                .kid(prose("Whoever loses is offered help. It is never enough to win by itself.", Type::Small))
        })
}

fn help(c: &Common) -> El {
    let l = &c.me.livery;
    let line = |b: Binding, words: &str| row(space::SMALL).rigid().h(26.).kid(row(0.).w(74.).kid(kit::cap(&c.key(b)))).kid(prose(words, Type::Body).grow());
    let hand = |cap: &str, words: &str| row(space::SMALL).rigid().h(26.).kid(row(0.).w(74.).kid(kit::cap(cap))).kid(prose(words, Type::Body).grow());
    use saladin_bridge::Verb;
    kit::titled(l, "Help", Icon::Overlay, Some(kit::close(l, UiAction::ShutDrawer))).kid(
        col(3.)
            .scrolls()
            .kid(kit::section("With the mouse").rigid())
            .kid(hand("Left", "Select. Drag a box for many."))
            .kid(hand("Right", "Go there, or attack what is there."))
            .kid(hand("Drag", "Right button held: draw the line to form."))
            .kid(hand("Shift", "Add to the selection, or to the orders."))
            .kid(hand("Wheel", "Nearer and farther. Thickens a wall in hand."))
            .kid(kit::section("With the keys").rigid())
            .kid(line(Binding::Build, "Build. Letters choose, numbers turn the page."))
            .kid(hand("1 to 0", "Groups. Hold Ctrl to store one."))
            .kid(line(Binding::Verb(Verb::Advance), "Advance, fighting."))
            .kid(line(Binding::Verb(Verb::Hold), "Hold this ground."))
            .kid(line(Binding::Verb(Verb::Brace), "Set spears against horse."))
            .kid(line(Binding::Verb(Verb::Charge), "Charge."))
            .kid(line(Binding::Verb(Verb::Withdraw), "Withdraw before they break."))
            .kid(line(Binding::Verb(Verb::NextShape), "The next formation."))
            .kid(line(Binding::Verb(Verb::LastAlert), "Go to the last alarm."))
            .kid(line(Binding::Verb(Verb::IdleSettlers), "Find who stands idle."))
            .kid(line(Binding::Town, "The town and its labour."))
            .kid(line(Binding::Atlas, "The campaign map."))
            .kid(line(Binding::Reach, "Take the keyboard into these panels."))
            .kid(line(Binding::Inspect, "Point at anything and report it."))
            .kid(kit::section("How a war is won").rigid())
            .kid(prose("Every side fights on its Cause. Men lost beyond those you slay, a fallen Keep and an enemy in the City drain it. At nothing the host dissolves.", Type::Body).rigid())
            .kid(prose("Stay with the pointer on anything and it tells you more.", Type::Voice).px(17.).rigid())
            .kid(row(0.).rigid().kid(kit::quiet(l, "Begin the lessons again", UiAction::Set(crate::action::Setting::Lessons(true))).h(34.))),
    )
}

fn drawer(c: Common, town_: Res<TownFacts>, war: Res<WarFacts>, told: Res<Tidings>) -> Option<El> {
    let d = c.nav.drawer.filter(|_| c.clear() && !c.nav.atlas)?;
    let body = match d {
        Drawer::Town => town(&c, &town_),
        Drawer::Allies => allies(&c, &war, &town_),
        Drawer::Chronicle => chronicle(&c, &told),
        Drawer::Council => council(&c, &war),
        Drawer::Help => help(&c),
    };
    let most = c.canvas.size.y - 130. - super::map::SIDE - 24.;
    Some(
        body.key(d as u64)
            .w(if d == Drawer::Town && short(&c) { WIDE * 2. - 70. } else { WIDE })
            .node(|n| n.max_height = px(most))
            .pin(Some(c.canvas.margin() + 14.), Some(130.), None, None)
            .z(6)
            .motion(Motion::Slide(Vec2::new(-46., 0.))),
    )
}

struct Slot;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        drawer
            .pipe(mount::<Slot>)
            .run_if(
                common_changed
                    .or_else(resource_changed::<TownFacts>)
                    .or_else(resource_changed::<WarFacts>)
                    .or_else(resource_changed::<Tidings>),
            )
            .in_set(crate::Draw),
    );
}
