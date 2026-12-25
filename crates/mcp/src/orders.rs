//! Orders as a model writes them, turned into the commands a click would give.
//! Whatever can be told to be wrong here is told in words that say what is right.

use rmcp::schemars::{self, JsonSchema};
use bevy::prelude::*;
use saladin_bridge::{LocalPlayer, Sighted};
use saladin_interface::facts::army::{ArmyFacts, CompanyFact};
use saladin_interface::facts::war::{Places, WarFacts};
use saladin_interface::words;
use saladin_protocol::commands::check_build;
use saladin_protocol::devctl::command_from_json;
use saladin_protocol::systems::{self, Siting};
use saladin_protocol::{
    Building, Deputies, GameId, Map, Owner, PlayerCommand, Policy, Realm, SignalKind, Treasury, Yard, get,
};
use saladin_sim::companies::Role;
use saladin_sim::{
    BuildingKind, Call, Choice, CompanyKind, Drill, Faction, Fx, GateStance, Good, Grant, Intent, Ration, Shape, Task, Tax, Tile, V2,
    company_def, dist2, structure_def,
};
use serde::Deserialize;
use std::fmt::Debug;

/// A place: `[x, y]` in tiles, the id of something you can see, the name of a
/// place on the map, or "home".
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
#[schemars(inline)]
pub enum Where {
    Point([f64; 2]),
    Id(u64),
    Name(String),
}

/// Company ids, or one word: "all", "foot", "missile", "horse", "engines", "ships".
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
#[schemars(inline)]
pub enum Who {
    One(u64),
    Ids(Vec<u64>),
    Word(String),
}

/// One order. `do` says which.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Order {
    /// Put up a building. Leave `near` out and the mason finds the best lot.
    Build { what: String, near: Option<Where>, count: Option<u8> },
    /// Draw a line of road, palisade, wall, ditch, stakes or pitch_trench through these corners.
    Line { what: String, corners: Vec<[i32; 2]>, thick: Option<u8> },
    /// Raise a building to its next level (the keep, house, store, smithy, barracks, great_work).
    Upgrade { building: u64 },
    /// Have the builders do this one first.
    First { building: u64 },
    /// Call off a building that is not finished; what was paid comes back.
    Cancel { building: u64 },
    Demolish { building: u64 },
    Gate { building: u64, stance: String },
    /// Raise companies. The right yard is found unless `at` names one.
    Raise { what: String, count: Option<u8>, at: Option<u64> },
    /// Settlers take up spears at once, for an emergency.
    Levy { men: u8 },
    /// Send companies. `how`: advance (fight what is met; the default), march (walk on), hold, patrol, withdraw (run for the nearest store).
    Go { who: Who, to: Where, how: Option<String>, shape: Option<String>, then: Option<bool> },
    /// Attack an enemy company or building by its id. A place name works for the garrison of a place.
    Attack { who: Who, target: Where, then: Option<bool> },
    /// Stay by a place, a building or a company and defend it.
    Guard { who: Who, target: Where },
    /// Go into or onto a building, wall, tower, gatehouse or ship.
    Enter { who: Who, building: u64 },
    /// Everyone inside comes out toward a place.
    Leave { building: u64, to: Where },
    /// `drill`: charge, brace, feign or none.
    Drill { who: Who, drill: String },
    /// Make good the losses of companies near a store, out of the town.
    Refill { who: Who, on: Option<bool> },
    Merge { into: u64, from: Vec<u64> },
    /// Send the men of a company home for good; a levy goes back to work.
    Disband { company: u64 },
    /// Spend an honour a company has won: steady, hard_riders or frugal.
    Honour { company: u64, #[serde(rename = "trait")] trait_: String },
    /// Your own commander: ride with a company, or alone to a place.
    Commander { with: Option<u64>, to: Option<Where> },
    /// Shares of the settlers for each kind of work, any whole numbers.
    Labour { farming: u8, wood: u8, rock: u8, craft: u8, building: u8 },
    /// `ration`: none, half, full, double. `tax`: none, light, fair, heavy.
    Policy { ration: Option<String>, tax: Option<String> },
    /// Needs a market.
    Trade { sell: String, amount: i32, buy: String },
    Feast,
    /// Everyone to the keep, or back to work.
    Alarm { on: bool },
    /// What a village of yours gives: demesne, fief or endowment.
    Grant { place: Where, grant: String },
    /// Decide an open council: 1 or 2.
    Council { choice: u8 },
    /// Take one of the three offers of help, by name.
    Help { offer: String },
    /// Terms of surrender for a besieged place: offer, accept or refuse.
    Terms { place: Where, answer: String },
    Tribute { to: String, good: String, amount: i32 },
    /// Show your allies a place: attack, help or look.
    Signal { at: Where, kind: String },
    /// Hand parts of the realm to deputies, or take them back. `town`: labour, building, walls, rations and trade. `muster`: which companies are raised. `battle`: companies in contact with the enemy. `watch`: idle companies near your Keep go out to an enemy they can beat, stand before it against a stronger one, and return.
    Delegate { town: Option<bool>, muster: Option<bool>, battle: Option<bool>, watch: Option<bool> },
    /// Say something to everybody in the match.
    Say { text: String },
    /// Any other command in the game's own form, for example {"Halt": {"building": 2051, "paused": true}}.
    Raw { command: serde_json::Value },
}

/// What became of one order.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub what: String,
    pub sent: usize,
    pub done: usize,
    pub refused: Vec<String>,
}

pub fn told(given: &[Outcome]) -> String {
    let mut out = String::new();
    if !given.is_empty() {
        out += "## Orders\n";
    }
    for (n, o) in given.iter().enumerate() {
        let mut why = o.refused.clone();
        why.dedup();
        let word = match () {
            () if !why.is_empty() && o.done == 0 => format!("REFUSED: {}", why.join("; ")),
            () if !why.is_empty() => format!("{} of {} done, then refused: {}", o.done, o.done + o.refused.len(), why.join("; ")),
            () if o.done < o.sent => "sent, not carried out yet".into(),
            () => "done".into(),
        };
        out += &format!("{}. {}: {word}\n", n + 1, o.what);
    }
    out
}

/// Finds lots for buildings, from a survey made once.
#[derive(Resource)]
pub struct Mason {
    siting: Siting,
    /// Lots given out in this turn, which the world does not know of yet.
    taken: Vec<(BuildingKind, Tile)>,
}

impl Mason {
    pub fn survey(map: &Map) -> Mason {
        Mason { siting: Siting::survey(map), taken: Vec::new() }
    }

    pub fn new_turn(&mut self) {
        self.taken.clear();
    }

    /// Whether a building there leaves a way between it and those promised.
    fn clear(&self, kind: BuildingKind, at: Tile) -> bool {
        let (w, d) = structure_def(kind).size;
        self.taken.iter().all(|(other, t)| {
            let (ow, od) = structure_def(*other).size;
            at.tx + w < t.tx || t.tx + ow < at.tx || at.ty + d < t.ty || t.ty + od < at.ty
        })
    }

    fn lot(&mut self, world: &mut World, me: u64, kind: BuildingKind, near: Option<Tile>) -> Option<Tile> {
        let first = self.siting.lot(world, me, kind, near)?;
        let at = if self.clear(kind, first) { first } else { self.beside(world, me, kind, first)? };
        self.taken.push((kind, at));
        Some(at)
    }

    fn beside(&self, world: &World, me: u64, kind: BuildingKind, near: Tile) -> Option<Tile> {
        let far = |t: &Tile| (t.tx - near.tx).pow(2) + (t.ty - near.ty).pow(2);
        let mut all: Vec<Tile> = (-16..=16).flat_map(|y| (-16..=16).map(move |x| near.step(x, y))).collect();
        all.sort_unstable_by_key(|t| (far(t), *t));
        all.into_iter().find(|&t| self.clear(kind, t) && check_build(world, me, kind, t, 0).is_ok())
    }
}

type Made = Result<Vec<PlayerCommand>, String>;

/// `Sergeant guard`, `sergeant_guard` and `sergeantguard` are one word.
fn plain(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

fn snake(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

pub fn name<T: Debug>(v: T) -> String {
    snake(&format!("{v:?}"))
}

/// The one meant by a word, by its own name, by another it goes under, or in
/// the plural.
pub fn read<T: Copy + Debug>(what: &str, said: &str, all: &[T], also: impl Fn(T) -> String) -> Result<T, String> {
    let said_plain = plain(said);
    let fits = |t: &&T| {
        let (own, other) = (plain(&format!("{t:?}")), plain(&also(**t)));
        own == said_plain || other == said_plain || format!("{own}s") == said_plain || own == format!("{said_plain}s")
    };
    all.iter().find(fits).copied().ok_or_else(|| {
        let names: Vec<String> = all.iter().map(name).collect();
        format!("There is no {what} \"{said}\". Use one of: {}.", names.join(", "))
    })
}

fn plainly<T: Copy + Debug>(what: &str, said: &str, all: &[T]) -> Result<T, String> {
    read(what, said, all, |t| format!("{t:?}"))
}

impl Order {
    /// The order in a few words, to be told back.
    pub fn what(&self) -> String {
        let place = |w: &Where| match w {
            Where::Point([x, y]) => format!("({x}, {y})"),
            Where::Id(id) => format!("#{id}"),
            Where::Name(n) => n.clone(),
        };
        let who = |w: &Who| match w {
            Who::One(id) => format!("#{id}"),
            Who::Ids(ids) => ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(" "),
            Who::Word(w) => w.clone(),
        };
        match self {
            Order::Build { what, near, count } => {
                let near = near.as_ref().map_or(String::new(), |n| format!(" near {}", place(n)));
                format!("build {} {what}{near}", count.unwrap_or(1))
            }
            Order::Line { what, .. } => format!("line of {what}"),
            Order::Upgrade { building } => format!("upgrade #{building}"),
            Order::First { building } => format!("first #{building}"),
            Order::Cancel { building } => format!("cancel #{building}"),
            Order::Demolish { building } => format!("demolish #{building}"),
            Order::Gate { building, stance } => format!("gate #{building} {stance}"),
            Order::Raise { what, count, .. } => format!("raise {} {what}", count.unwrap_or(1)),
            Order::Levy { men } => format!("levy {men}"),
            Order::Go { who: w, to, how, .. } => format!("{} {} to {}", how.as_deref().unwrap_or("advance"), who(w), place(to)),
            Order::Attack { who: w, target, .. } => format!("attack {} with {}", place(target), who(w)),
            Order::Guard { who: w, target } => format!("guard {} with {}", place(target), who(w)),
            Order::Enter { who: w, building } => format!("enter #{building} with {}", who(w)),
            Order::Leave { building, .. } => format!("leave #{building}"),
            Order::Drill { who: w, drill } => format!("{drill} with {}", who(w)),
            Order::Refill { who: w, .. } => format!("refill {}", who(w)),
            Order::Merge { into, .. } => format!("merge into #{into}"),
            Order::Disband { company } => format!("disband #{company}"),
            Order::Honour { company, .. } => format!("honour #{company}"),
            Order::Commander { .. } => "commander".into(),
            Order::Labour { .. } => "labour".into(),
            Order::Policy { .. } => "policy".into(),
            Order::Trade { sell, amount, buy } => format!("trade {amount} {sell} for {buy}"),
            Order::Feast => "feast".into(),
            Order::Alarm { .. } => "alarm".into(),
            Order::Grant { place: p, grant } => format!("grant {} {grant}", place(p)),
            Order::Council { choice } => format!("council {choice}"),
            Order::Help { offer } => format!("help {offer}"),
            Order::Terms { place: p, answer } => format!("{answer} terms for {}", place(p)),
            Order::Tribute { to, good, amount } => format!("tribute of {amount} {good} to {to}"),
            Order::Signal { kind, .. } => format!("signal {kind}"),
            Order::Delegate { .. } => "delegate".into(),
            Order::Say { .. } => "say".into(),
            Order::Raw { .. } => "raw command".into(),
        }
    }
}

struct Room<'w> {
    world: &'w mut World,
    me: u64,
    side: Faction,
}

/// The commands an order comes to, or why it comes to none.
pub fn commands(world: &mut World, order: &Order) -> Made {
    let me = world.resource::<LocalPlayer>().id;
    let side = get::<Realm>(world, me).map(|r| r.faction).ok_or("The match has not begun yet. Let a second pass.")?;
    Room { world, me, side }.carry(order)
}

impl Room<'_> {
    fn carry(&mut self, order: &Order) -> Made {
        use PlayerCommand as C;
        let one = |c: PlayerCommand| Ok(vec![c]);
        match order {
            Order::Build { what, near, count } => self.build(what, near.as_ref(), count.unwrap_or(1)),
            Order::Line { what, corners, thick } => {
                let kind = self.building(what)?;
                if structure_def(kind).pen != saladin_sim::structures::Pen::Line {
                    return Err(format!("A {what} is not drawn as a line. Use `build`."));
                }
                let corners: Vec<Tile> = corners.iter().map(|c| Tile::new(c[0], c[1])).collect();
                if corners.is_empty() {
                    return Err("Give at least one corner.".into());
                }
                one(C::Draw { kind, corners, thick: thick.unwrap_or(1).clamp(1, 3), level: 1, towers: false })
            }
            Order::Upgrade { building } => one(C::Upgrade { building: self.mine(*building)? }),
            Order::First { building } => one(C::Prioritise { building: self.mine(*building)?, first: true }),
            Order::Cancel { building } => one(C::Cancel { building: self.mine(*building)?, whole: false }),
            Order::Demolish { building } => one(C::Demolish { buildings: vec![self.mine(*building)?] }),
            Order::Gate { building, stance } => {
                one(C::SetGate { building: self.mine(*building)?, stance: plainly("stance", stance, GateStance::ALL)? })
            }
            Order::Raise { what, count, at } => self.raise(what, count.unwrap_or(1), *at),
            Order::Levy { men } => one(C::Levy { count: *men }),
            Order::Go { who, to, how, shape, then } => {
                let how = how.as_deref().unwrap_or("advance");
                let task = match plain(how).as_str() {
                    "advance" => Task::Advance,
                    "march" | "move" | "go" => Task::March,
                    "hold" => Task::Hold,
                    "patrol" => Task::Patrol,
                    "withdraw" | "retreat" => Task::Withdraw,
                    _ => return Err(format!("No way to go is called \"{how}\". Use advance, march, hold, patrol or withdraw.")),
                };
                let mut intent = Intent::to(task, self.place(to)?);
                if let Some(s) = shape {
                    intent.shape = plainly("shape", s, Shape::ALL)?;
                }
                self.order(who, intent, then.unwrap_or(false))
            }
            Order::Attack { who, target, then } => {
                let subject = self.target(target)?;
                let at = self.place(&Where::Id(subject))?;
                self.order(who, Intent { subject, ..Intent::to(Task::Attack, at) }, then.unwrap_or(false))
            }
            Order::Guard { who, target } => {
                let subject = self.target(target).unwrap_or(0);
                let at = self.place(target)?;
                self.order(who, Intent { subject, ..Intent::to(Task::Guard, at) }, false)
            }
            Order::Enter { who, building } => {
                let at = self.place(&Where::Id(*building))?;
                self.order(who, Intent { subject: *building, ..Intent::to(Task::Occupy, at) }, false)
            }
            Order::Leave { building, to } => one(C::Unload { host: *building, to: self.place(to)? }),
            Order::Drill { who, drill } => {
                one(C::Drill { companies: self.companies(who)?, drill: plainly("drill", drill, Drill::ALL)? })
            }
            Order::Refill { who, on } => one(C::Refill { companies: self.companies(who)?, on: on.unwrap_or(true) }),
            Order::Merge { into, from } => one(C::Merge { into: *into, from: from.clone() }),
            Order::Disband { company } => {
                let levy = self.world.resource::<ArmyFacts>().get(*company).is_some_and(|c| c.kind == CompanyKind::Levy);
                one(if levy { C::Dismiss { company: *company } } else { C::Disband { company: *company } })
            }
            Order::Honour { company, trait_ } => {
                one(C::Honour { company: *company, trait_: plainly("trait", trait_, saladin_sim::Trait::ALL)? })
            }
            Order::Commander { with, to } => {
                let to = to.as_ref().map(|t| self.place(t)).transpose()?;
                one(C::Ride { with: with.unwrap_or(0), to })
            }
            Order::Labour { farming, wood, rock, craft, building } => {
                one(C::SetLabour { shares: [*farming, *wood, *rock, *craft, *building] })
            }
            Order::Policy { ration, tax } => {
                let now = get::<Policy>(self.world, self.me).copied().unwrap_or_default();
                let ration = ration.as_deref().map(|r| plainly("ration", r, Ration::ALL)).transpose()?.unwrap_or(now.ration);
                let tax = tax.as_deref().map(|t| plainly("tax", t, Tax::ALL)).transpose()?.unwrap_or(now.tax);
                one(C::SetPolicy { ration, tax })
            }
            Order::Trade { sell, amount, buy } => {
                one(C::Trade { sell: plainly("good", sell, Good::ALL)?, amount: *amount, buy: plainly("good", buy, Good::ALL)? })
            }
            Order::Feast => one(C::Feast),
            Order::Alarm { on } => one(C::Alarm { on: *on }),
            Order::Grant { place, grant } => {
                one(C::SetGrant { site: self.site(place)?, grant: plainly("grant", grant, Grant::ALL)? })
            }
            Order::Council { choice } => one(C::Choose {
                choice: match choice {
                    1 => Choice::First,
                    2 => Choice::Second,
                    _ => return Err("A council chooses 1 or 2.".into()),
                },
            }),
            Order::Help { offer } => {
                let open = self.world.resource::<WarFacts>().offer.map(|o| o.0.calls).ok_or("Nobody offers help now.")?;
                one(C::Answer { call: read("offer", offer, &open, |c: Call| words::call(c).1.into())? })
            }
            Order::Terms { place, answer } => {
                let place = self.besieged(place)?;
                one(match plain(answer).as_str() {
                    "offer" => C::OfferTerms { place },
                    "accept" => C::AnswerTerms { place, accept: true },
                    "refuse" => C::AnswerTerms { place, accept: false },
                    _ => return Err("Answer with offer, accept or refuse.".into()),
                })
            }
            Order::Tribute { to, good, amount } => {
                let war = self.world.resource::<WarFacts>();
                let to = war.banners.iter().find(|b| plain(&b.name) == plain(to)).ok_or(format!("Nobody here is called {to}."))?.id;
                one(C::Tribute { to, good: plainly("good", good, Good::ALL)?, amount: *amount })
            }
            Order::Signal { at, kind } => {
                let kind = match plain(kind).as_str() {
                    "attack" => SignalKind::Attack,
                    "help" => SignalKind::Help,
                    "look" => SignalKind::Look,
                    _ => return Err("Signal attack, help or look.".into()),
                };
                one(C::Signal { at: self.place(at)?, kind })
            }
            Order::Delegate { town, muster, battle, watch } => {
                let now = get::<Realm>(self.world, self.me).map(|r| r.deputies).unwrap_or_default();
                one(C::Delegate(Deputies {
                    town: town.unwrap_or(now.town),
                    muster: muster.unwrap_or(now.muster),
                    battle: battle.unwrap_or(now.battle),
                    watch: watch.unwrap_or(now.watch),
                }))
            }
            Order::Say { .. } => Ok(Vec::new()),
            Order::Raw { command } => {
                let c = command_from_json(command)?;
                if c.relay_only() { Err("That is not a player's to order.".into()) } else { one(c) }
            }
        }
    }

    fn building(&self, said: &str) -> Result<BuildingKind, String> {
        let side = self.side;
        read("building", said, BuildingKind::ALL, |k| words::building_name(k, side).into())
    }

    fn mine(&self, id: u64) -> Result<u64, String> {
        let own = get::<Building>(self.world, id).is_some() && get::<Owner>(self.world, id).is_some_and(|o| o.0 == self.me);
        if own { Ok(id) } else { Err(format!("#{id} is no building of yours. Their ids are in the state.")) }
    }

    fn stock(&self) -> saladin_sim::Goods {
        get::<Treasury>(self.world, self.me).map_or(saladin_sim::Goods::NONE, |t| t.0)
    }

    fn build(&mut self, what: &str, near: Option<&Where>, count: u8) -> Made {
        let kind = self.building(what)?;
        let def = structure_def(kind);
        if def.pen == saladin_sim::structures::Pen::Line {
            return Err(format!("A {} is drawn as a line. Use `line` with corners.", name(kind)));
        }
        if let Some(needed) = def.requires {
            let has = self.world.query::<(&Owner, &Building)>().iter(self.world).any(|(o, b)| o.0 == self.me && b.kind == needed && b.standing());
            if !has {
                return Err(format!("It needs a finished {} first.", name(needed)));
            }
        }
        if let Some((good, short)) = self.stock().lacking(&def.price) {
            return Err(format!("It costs {}. You are short of {short} {}.", crate::guide::price(&def.price), name(good)));
        }
        let near = near.map(|n| self.place(n)).transpose()?.map(Tile::under);
        let mut out = Vec::new();
        for _ in 0..count.clamp(1, 6) {
            let at = self.world.resource_scope(|world, mut mason: Mut<Mason>| mason.lot(world, self.me, kind, near));
            let Some(at) = at else { break };
            out.push(PlayerCommand::Build { kind, at, facing: 0 });
        }
        if out.is_empty() {
            use saladin_sim::structures::Need;
            return Err(match def.needs {
                Need::Fertile => "No fertile ground is free there.".into(),
                Need::Rooted => "Nothing would take root on the free ground there.".into(),
                Need::Stream => "It has to touch a river or a lake, and there is no such lot in reach.".into(),
                Need::Shore => "It has to touch water, and there is no such lot in reach.".into(),
                Need::SeaBerth => "It has to touch the open sea, and there is no such lot in reach.".into(),
                Need::Near(node) => format!("It has to stand near a deposit of {}, and none is in reach.", name(node)),
                Need::Nothing => "No free lot there. You may build near your own buildings only; a camp may stand anywhere.".into(),
            });
        }
        Ok(out)
    }

    fn raise(&mut self, what: &str, count: u8, at: Option<u64>) -> Made {
        let side = self.side;
        let own: Vec<CompanyKind> =
            CompanyKind::ALL.iter().copied().filter(|k| *k != CompanyKind::Levy && company_def(*k).side.is_none_or(|s| s == side)).collect();
        let kind = read("company of yours", what, &own, |k| company_def(k).label.into())?;
        let price = systems::price_now(self.world, self.me, kind);
        if let Some((good, short)) = self.stock().lacking(&price) {
            return Err(format!("One costs {}. You are short of {short} {}.", crate::guide::price(&price), name(good)));
        }
        let at = match at {
            Some(id) => self.mine(id)?,
            None => {
                let mut q = self.world.query::<(&GameId, &Owner, &Building, Option<&Yard>)>();
                let mut yards: Vec<(usize, u64, BuildingKind)> = q
                    .iter(self.world)
                    .filter(|(_, o, b, _)| o.0 == self.me && b.standing())
                    .map(|(id, _, b, y)| (y.map_or(0, |y| y.queue.len()), id.0, b.kind))
                    .collect();
                yards.sort_unstable_by_key(|y| (y.0, y.1));
                let fit = yards.iter().find(|y| systems::may_raise(self.world, self.me, y.2, kind));
                fit.map(|y| y.1).ok_or_else(|| {
                    let from = BuildingKind::ALL.iter().find(|b| structure_def(**b).raises.contains(&kind));
                    format!("It is raised at a {}, and you have none standing.", from.map_or("yard".into(), name))
                })?
            }
        };
        Ok((0..count.clamp(1, 5)).map(|_| PlayerCommand::Raise { at, kind, count: 1 }).collect())
    }

    fn companies(&self, who: &Who) -> Result<Vec<u64>, String> {
        let army = self.world.resource::<ArmyFacts>();
        if army.companies.is_empty() {
            return Err("You have no companies.".into());
        }
        let of = |f: &dyn Fn(&CompanyFact) -> bool| army.companies.iter().filter(|c| f(c)).map(|c| c.id).collect::<Vec<u64>>();
        let role = |r: Role| of(&|c| company_def(c.kind).role == r);
        let ids = match who {
            Who::One(id) => vec![*id],
            Who::Ids(ids) => ids.clone(),
            Who::Word(w) => match plain(w).as_str() {
                "all" => of(&|c| company_def(c.kind).role != Role::Hull),
                "foot" => role(Role::Foot),
                "missile" | "archers" | "missiles" => role(Role::Missile),
                "horse" | "cavalry" => role(Role::Horse),
                "engines" | "engine" => role(Role::Engine),
                "ships" => role(Role::Hull),
                n => match n.parse() {
                    Ok(id) => vec![id],
                    Err(_) => return Err(format!("Nobody is called \"{w}\". Use ids, or all, foot, missile, horse, engines, ships.")),
                },
            },
        };
        if let Some(stranger) = ids.iter().find(|id| army.get(**id).is_none()) {
            let own: Vec<String> = army.companies.iter().map(|c| format!("#{}", c.id)).collect();
            return Err(format!("#{stranger} is no company of yours. Yours are {}.", own.join(" ")));
        }
        if ids.is_empty() { Err("You have no such company.".into()) } else { Ok(ids) }
    }

    fn order(&self, who: &Who, intent: Intent, queued: bool) -> Made {
        Ok(vec![PlayerCommand::Order { companies: self.companies(who)?, intent, queued }])
    }

    /// The id something goes by, when it is a thing and not bare ground.
    fn target(&self, w: &Where) -> Result<u64, String> {
        match w {
            Where::Id(id) => Ok(*id),
            Where::Name(n) if plain(n) == "home" => self.keep().ok_or("You have no keep.".into()),
            Where::Name(n) => match plain(n).parse() {
                Ok(id) => Ok(id),
                Err(_) => self.site(w),
            },
            Where::Point([x, y]) => {
                let at = point(*x, *y)?;
                let known = &self.world.resource::<Sighted>().0;
                let near = |p: V2| dist2(p, at) <= 9;
                let men = known.companies.iter().find(|b| near(b.at)).map(|b| b.id);
                men.or_else(|| known.buildings.iter().find(|m| near(centre(m))).map(|m| m.id))
                    .ok_or("Nothing you can see stands there. To fight whatever is met on the way, use `go`.".into())
            }
        }
    }

    fn site(&self, w: &Where) -> Result<u64, String> {
        let war = self.world.resource::<WarFacts>();
        match w {
            Where::Id(id) if war.site(*id).is_some() => Ok(*id),
            Where::Name(n) => war
                .sites
                .iter()
                .find(|s| plain(&s.name) == plain(n) || plain(n) == "city" && s.kind == saladin_sim::SiteKind::City)
                .map(|s| s.id)
                .ok_or(format!("No place is called \"{n}\". The state lists them.")),
            _ => Err("Name the place, or give its id.".into()),
        }
    }

    fn besieged(&self, w: &Where) -> Result<u64, String> {
        let id = self.target(w)?;
        let war = self.world.resource::<WarFacts>();
        if war.sieges.iter().any(|s| s.place == id) { Ok(id) } else { Err("There is no siege of that place.".into()) }
    }

    fn keep(&self) -> Option<u64> {
        let mut q = self.world.try_query::<(&GameId, &Owner, &Building)>()?;
        q.iter(self.world).filter(|(_, o, b)| o.0 == self.me && b.kind == BuildingKind::Keep).map(|(id, ..)| id.0).min()
    }

    fn place(&self, w: &Where) -> Result<V2, String> {
        let id = match w {
            Where::Point([x, y]) => return point(*x, *y),
            Where::Id(id) => *id,
            Where::Name(n) => {
                if let Some(p) = self.world.resource::<Places>().0.iter().find(|p| plain(&p.name) == plain(n)) {
                    return Ok(p.at.centre());
                }
                self.target(w)?
            }
        };
        if let Some(s) = self.world.resource::<WarFacts>().site(id) {
            return Ok(s.at.centre());
        }
        if let Some(b) = get::<Building>(self.world, id).filter(|_| get::<Owner>(self.world, id).is_some_and(|o| o.0 == self.me)) {
            return Ok(b.centre());
        }
        if let Some(c) = self.world.resource::<ArmyFacts>().get(id) {
            return point(f64::from(c.at.x), f64::from(c.at.y));
        }
        let known = &self.world.resource::<Sighted>().0;
        let foe = known.companies.iter().find(|b| b.id == id).map(|b| b.at);
        let person = known.people.iter().find(|p| p.0 == id).map(|p| p.2);
        foe.or(person)
            .or_else(|| known.buildings.iter().find(|m| m.id == id).map(centre))
            .ok_or(format!("You see nothing with the id #{id} now."))
    }
}

fn centre(m: &saladin_sim::sight::Memory) -> V2 {
    saladin_sim::placement::centre(m.kind, m.at, m.facing)
}

/// Quarter tiles are fine enough, and the same number on every machine.
fn point(x: f64, y: f64) -> Result<V2, String> {
    let fx = |v: f64| Fx::from_num((v * 4.0).round() as i64) / 4;
    if [x, y].iter().any(|v| !v.is_finite() || !(0.0..4096.0).contains(v)) {
        return Err(format!("({x}, {y}) lies off the map."));
    }
    Ok(V2::new(fx(x), fx(y)))
}
