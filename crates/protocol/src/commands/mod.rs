//! The only way in. Everything a player, a bot or a script may do is a
//! `PlayerCommand`, applied on an agreed tick by every machine.

mod army;
mod campaign;
mod town;
mod ward;

use crate::*;
use saladin_sim::labour::CALLINGS;
use saladin_sim::placement::Fault;
use saladin_sim::{
    BuildingKind, Call, Choice, CompanyKind, Drill, GateStance, Good, Grant, Intent, Ration,
    Standard, Tax, Tile, Trait,
};

/// Sender of the commands only the relay may give.
pub const RELAY: u64 = 0;
/// Longest list one command may carry.
pub const MAX_LIST: usize = 256;

/// Who gives a command is not in the command: the relay stamps every batch with
/// its sender, so nobody can order another player's men about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerCommand {
    // Only the relay
    Begin(MatchSetup),
    /// A bot minds this absent player's realm.
    Steward { player: u64 },
    Return { player: u64 },
    Pause(bool),

    // Companies
    Order { companies: Vec<u64>, intent: Intent, queued: bool },
    Drill { companies: Vec<u64>, drill: Drill },
    /// The rearmost men become a company of their own.
    Split { company: u64, men: u8 },
    /// These men, all of one company, become a company of their own.
    Detach { men: Vec<u64> },
    Merge { into: u64, from: Vec<u64> },
    Raise { at: u64, kind: CompanyKind, count: u8 },
    CancelRaise { at: u64, index: u8 },
    Refill { companies: Vec<u64>, on: bool },
    Disband { company: u64 },
    /// Spend an honour on a trait.
    Honour { company: u64, trait_: Trait },
    Attach { company: u64, standard: Standard },
    /// The commander rides with a company, or alone to a place.
    Ride { with: u64, to: Option<V2> },
    /// Settlers take up spears.
    Levy { count: u8 },
    /// Levied men go back to work.
    Dismiss { company: u64 },
    /// Everyone inside `host` comes out toward `to`.
    Unload { host: u64, to: V2 },

    // Town
    Build { kind: BuildingKind, at: Tile, facing: u8 },
    Draw { kind: BuildingKind, corners: Vec<Tile>, thick: u8, level: u8, towers: bool },
    /// Undo a blueprint or a site; `whole` takes everything drawn with it.
    Cancel { building: u64, whole: bool },
    Upgrade { building: u64 },
    /// Take these down, sites and drawings among them, for part of their price.
    Demolish { buildings: Vec<u64> },
    SetGate { building: u64, stance: GateStance },
    Ignite { building: u64 },
    Prioritise { building: u64, first: bool },
    SetLabour { shares: [u8; CALLINGS] },
    SetPolicy { ration: Ration, tax: Tax },
    Assign { settlers: Vec<u64>, work: u64 },
    Release { settlers: Vec<u64> },
    Alarm { on: bool },
    Rally { building: u64, at: Option<V2> },
    Trade { sell: Good, amount: i32, buy: Good },
    Halt { building: u64, paused: bool },
    /// Food and wine for everybody, and a better mood for a while.
    Feast,

    // Campaign
    SetGrant { site: u64, grant: Grant },
    Choose { choice: Choice },
    Answer { call: Call },
    OfferTerms { place: u64 },
    AnswerTerms { place: u64, accept: bool },
    Capitulate,
    Tribute { to: u64, good: Good, amount: i32 },
    Signal { at: V2, kind: SignalKind },
    /// Hand parts of the realm to deputies, or take them back.
    Delegate(Deputies),
}

impl PlayerCommand {
    pub fn relay_only(&self) -> bool {
        matches!(
            self,
            PlayerCommand::Begin(_)
                | PlayerCommand::Steward { .. }
                | PlayerCommand::Return { .. }
                | PlayerCommand::Pause(_)
        )
    }

    fn longest_list(&self) -> usize {
        match self {
            PlayerCommand::Order { companies: v, .. }
            | PlayerCommand::Drill { companies: v, .. }
            | PlayerCommand::Refill { companies: v, .. }
            | PlayerCommand::Detach { men: v }
            | PlayerCommand::Merge { from: v, .. }
            | PlayerCommand::Assign { settlers: v, .. }
            | PlayerCommand::Release { settlers: v }
            | PlayerCommand::Demolish { buildings: v } => v.len(),
            PlayerCommand::Draw { corners, .. } => corners.len(),
            _ => 0,
        }
    }
}

/// Why something cannot be done: one list for the ghost, the command and the bot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    NotYours,
    Gone,
    NotNow,
    Place(Fault),
    Lacks(Good, i32),
    /// No way for them to get there.
    NoWay,
    WrongKind,
    TooFar,
    TooMany,
    TooFew,
    StrengthCap,
    QueueFull,
    /// Already done, or nothing to do.
    Nothing,
    Broken,
    /// There are men aboard.
    Laden,
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Why::NotYours => "Not yours to command",
            Why::Gone => "It is no longer there",
            Why::NotNow => "Not now",
            Why::Place(fault) => return fault.fmt(f),
            Why::Lacks(good, n) => return write!(f, "Need {n} more {}", format!("{good:?}").to_lowercase()),
            Why::NoWay => "No way there",
            Why::WrongKind => "They cannot do that",
            Why::TooFar => "Too far away",
            Why::TooMany => "Too many",
            Why::TooFew => "Too few",
            Why::StrengthCap => "You cannot lead more companies",
            Why::QueueFull => "The queue is full",
            Why::Nothing => "Nothing to do",
            Why::Broken => "They are running and will not listen",
            Why::Laden => "Land the men aboard first",
        };
        f.write_str(text)
    }
}

/// Commands to apply on the coming tick, each with its sender.
#[derive(Resource, Default)]
pub struct CommandQueue(pub Vec<(u64, PlayerCommand)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub player: u64,
    /// Its place among this player's orders of the tick; none for a bot's.
    pub nth: Option<u16>,
    pub why: Why,
    pub at: Option<V2>,
}

/// What was refused this tick, for whoever asked to hear. Never hashed.
#[derive(Resource, Default)]
pub struct Refusals(pub Vec<Refusal>);

/// Apply the bots' orders from last tick, then the batch, in the order given.
pub(crate) fn apply(world: &mut World) {
    world.resource_mut::<Refusals>().0.clear();
    world.resource_mut::<Chronicle>().0.clear();
    let bots = std::mem::take(&mut world.resource_mut::<BotOrders>().0);
    let given = std::mem::take(&mut world.resource_mut::<CommandQueue>().0);
    let mut last = (RELAY, 0);
    // A sender's orders lie side by side in a batch.
    let given = given.into_iter().map(|(sender, command)| {
        last = if last.0 == sender { (sender, last.1 + 1) } else { (sender, 0) };
        (sender, Some(last.1), command)
    });
    for (sender, nth, command) in bots.into_iter().map(|(sender, c)| (sender, None, c)).chain(given) {
        let at = place_of(&command);
        if let Err(why) = carry_out(world, sender, command) {
            world.resource_mut::<Refusals>().0.push(Refusal { player: sender, nth, why, at });
        }
    }
}

fn place_of(command: &PlayerCommand) -> Option<V2> {
    match command {
        PlayerCommand::Order { intent, .. } => Some(intent.at),
        PlayerCommand::Build { kind, at, facing } => Some(saladin_sim::placement::centre(*kind, *at, *facing)),
        PlayerCommand::Draw { corners, .. } => corners.last().map(|t| t.centre()),
        PlayerCommand::Unload { to, .. } => Some(*to),
        _ => None,
    }
}

fn carry_out(world: &mut World, sender: u64, command: PlayerCommand) -> Result<(), Why> {
    if command.relay_only() != (sender == RELAY) {
        return Err(Why::NotYours);
    }
    if command.longest_list() > MAX_LIST {
        return Err(Why::TooMany);
    }
    if sender == RELAY {
        return control(world, command);
    }
    if get::<Realm>(world, sender).is_none_or(|r| r.fallen_at.is_some())
        && !matches!(command, PlayerCommand::Signal { .. })
    {
        return Err(Why::NotNow);
    }
    if world.resource::<Match>().phase != Phase::Running {
        return Err(Why::NotNow);
    }
    use PlayerCommand::*;
    match command {
        Begin(_) | Steward { .. } | Return { .. } | Pause(_) => Err(Why::NotYours),
        Order { .. } | Drill { .. } | Split { .. } | Detach { .. } | Merge { .. } | Raise { .. }
        | CancelRaise { .. } | Refill { .. } | Disband { .. } | Honour { .. } | Attach { .. }
        | Ride { .. } | Levy { .. } | Dismiss { .. } | Unload { .. } => army::carry_out(world, sender, command),
        Build { .. } | Draw { .. } | Cancel { .. } | Upgrade { .. } | Demolish { .. }
        | SetGate { .. } | Ignite { .. } | Prioritise { .. } | SetLabour { .. } | SetPolicy { .. }
        | Assign { .. } | Release { .. } | Alarm { .. } | Rally { .. } | Trade { .. } | Halt { .. } | Feast => {
            town::carry_out(world, sender, command)
        }
        SetGrant { .. } | Choose { .. } | Answer { .. } | OfferTerms { .. } | AnswerTerms { .. }
        | Capitulate | Tribute { .. } | Signal { .. } => campaign::carry_out(world, sender, command),
        Delegate(deputies) => delegate(world, sender, deputies),
    }
}

fn delegate(world: &mut World, player: u64, deputies: Deputies) -> Result<(), Why> {
    let mut realm = get_mut::<Realm>(world, player).ok_or(Why::Gone)?;
    if realm.deputies == deputies {
        return Err(Why::Nothing);
    }
    realm.deputies = deputies;
    let minded = realm.minded();
    let e = entity(world, player).ok_or(Why::Gone)?;
    if minded {
        world.entity_mut(e).insert_if_new(Mind::default());
    } else {
        world.entity_mut(e).remove::<Mind>();
    }
    Ok(())
}

fn control(world: &mut World, command: PlayerCommand) -> Result<(), Why> {
    match command {
        PlayerCommand::Begin(setup) => setup::begin(world, &setup),
        PlayerCommand::Steward { player } => {
            get_mut::<Realm>(world, player).ok_or(Why::Gone)?.stewarded = true;
            let e = entity(world, player).ok_or(Why::Gone)?;
            world.entity_mut(e).insert_if_new(Mind::default());
            world.resource_mut::<Chronicle>().0.push(Event::Stewarded { player });
            Ok(())
        }
        PlayerCommand::Return { player } => {
            let mut realm = get_mut::<Realm>(world, player).ok_or(Why::Gone)?;
            realm.stewarded = false;
            let minded = realm.minded();
            let e = entity(world, player).ok_or(Why::Gone)?;
            world.entity_mut(e).remove::<Mind>();
            if minded {
                // His deputies begin again without the plans made in his absence.
                world.entity_mut(e).insert(Mind::default());
            }
            world.resource_mut::<Chronicle>().0.push(Event::Returned { player });
            Ok(())
        }
        PlayerCommand::Pause(on) => {
            let mut m = world.resource_mut::<Match>();
            m.phase = match (m.phase, on) {
                (Phase::Running, true) => Phase::Paused,
                (Phase::Paused, false) => Phase::Running,
                _ => return Err(Why::Nothing),
            };
            Ok(())
        }
        _ => Err(Why::NotYours),
    }
}

/// The entity, if it is the player's own.
fn own(world: &World, player: u64, id: u64) -> Result<Entity, Why> {
    let e = entity(world, id).ok_or(Why::Gone)?;
    match world.get::<Owner>(e) {
        Some(Owner(o)) if *o == player => Ok(e),
        _ => Err(Why::NotYours),
    }
}

fn pay(world: &mut World, player: u64, price: &saladin_sim::Goods) -> Result<(), Why> {
    let mut t = get_mut::<Treasury>(world, player).ok_or(Why::Gone)?;
    if let Some((good, short)) = t.0.lacking(price) {
        return Err(Why::Lacks(good, short));
    }
    t.0.pay(price);
    Ok(())
}

fn refund(world: &mut World, player: u64, goods: &saladin_sim::Goods) {
    if let Some(mut t) = get_mut::<Treasury>(world, player) {
        t.0.add_all(goods);
    }
}

fn team_of(world: &World, player: u64) -> u8 {
    get::<Realm>(world, player).map_or(works::NEUTRAL, |r| r.team)
}

pub use army::{men_of, place_of_subject, stations, strength_led};
pub(crate) use army::{HONOURS_AT, dress, laden, refuge, turn_out};
pub use town::{check_build, check_line, fit, home_keep, laid, prospect, raze, recovers, ring, towers_along};
