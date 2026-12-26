use crate::rows::Rows;
use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::prelude::*;
use bevy_ecs::world::DeferredWorld;
use saladin_sim::orders::ORDER_QUEUE;
use saladin_sim::{CompanyKind, Drill, Fx, Layer, Order, Spot, Standard, Trait, V2};
use serde::{Deserialize, Serialize};

pub(super) fn rows(r: &mut Rows) {
    r.component::<Company>();
    r.component::<Orders>();
    r.component::<Route>();
    r.component::<DrillState>();
    r.component::<Nerve>();
    r.component::<Contact>();
    r.component::<Supply>();
    r.component::<Member>();
    r.component::<Soldier>();
    r.component::<Commander>();
}

/// The unit of command: one kind of man, 2 to 24 strong.
#[derive(Component, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[require(Nerve, Supply, DrillState, Route, Contact)]
pub struct Company {
    pub kind: CompanyKind,
    /// Its place in the realm's roll, from which the client makes a name.
    pub number: u16,
    /// Men it had when whole, which refilling returns to.
    pub size: u8,
    pub refilling: bool,
    /// Raised beyond the strength of its realm: it serves for gold.
    pub hired: bool,
    pub honours: u8,
    pub trait_: Option<Trait>,
    pub standard: Standard,
    pub kills: u16,
}

impl Company {
    pub fn new(kind: CompanyKind, number: u16, size: u8) -> Company {
        Company {
            kind,
            number,
            size,
            refilling: false,
            hired: false,
            honours: 0,
            trait_: None,
            standard: Standard::None,
            kills: 0,
        }
    }
}

#[derive(Component, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Orders {
    pub now: Order,
    /// Carried out in turn, never longer than `ORDER_QUEUE`.
    pub queue: Vec<Order>,
}

impl Orders {
    pub fn stand(order: Order) -> Orders {
        Orders { now: order, queue: Vec::new() }
    }

    /// Replace everything, or stand in line behind it. False when the line is full.
    pub fn give(&mut self, order: Order, queued: bool) -> bool {
        if !queued {
            self.now = order;
            self.queue.clear();
            return true;
        }
        if self.queue.len() >= ORDER_QUEUE {
            return false;
        }
        self.queue.push(order);
        true
    }
}

/// How the company's standard gets where it is going. Men steer to their places
/// around the anchor.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// The order this was laid for; anything else means lay a new one.
    pub order: Option<Order>,
    /// Where the standard is now.
    pub anchor: V2,
    pub layer: Layer,
    pub heading: u8,
    /// The way from where it set out, corner by corner; `next` is the corner ahead.
    pub points: Vec<Spot>,
    pub next: u16,
    pub arrived: bool,
    /// It ends before the goal because no way leads there; one is looked for
    /// again now and then.
    pub short: bool,
    /// Men abreast at present, fewer than ordered where the way is narrow.
    pub files: u8,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrillState {
    pub drill: Drill,
    /// When it wears off. After a brace: when the men are free to move.
    pub until: u64,
    pub ready_at: u64,
}

impl DrillState {
    /// Shields and spears take this long to come up off the ground.
    pub const RISING: u64 = crate::TICKS_PER_SECOND;

    pub fn rise(&mut self, tick: u64) {
        (self.drill, self.until) = (Drill::None, tick + Self::RISING);
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nerve {
    pub now: Fx,
    pub broken: bool,
    pub breaks: u8,
    pub broke_at: u64,
    pub last_blow: u64,
    /// When it was last struck from the side, and last ridden down.
    pub flanked_at: u64,
    pub ridden_at: u64,
    /// Friends seen running since `dread_at`.
    pub dread: u8,
    pub dread_at: u64,
}

impl Default for Nerve {
    fn default() -> Nerve {
        Nerve {
            now: saladin_sim::nerve::NERVE_MAX,
            broken: false,
            breaks: 0,
            broke_at: 0,
            last_blow: 0,
            flanked_at: 0,
            ridden_at: 0,
            dread: 0,
            dread_at: 0,
        }
    }
}

/// A company is taken to be fighting this long after the last blow.
const HOT: u64 = 5 * crate::TICKS_PER_SECOND;

impl Nerve {
    pub fn under_blows(&self, tick: u64) -> bool {
        self.last_blow > 0 && tick < self.last_blow + HOT
    }
}

/// The enemy company this one has turned to, if any.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub foe: u64,
    /// Where the foe was when last seen.
    pub at: V2,
    /// Where this company left its own business to meet him.
    pub post: V2,
    /// Enough men have an enemy within reach: the standard halts.
    pub locked: bool,
    /// When it last had him within reach, or was on its way to him.
    pub tried: u64,
    /// Whom it has given up as out of reach, and until when.
    pub shunned: u64,
    pub until: u64,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Supply {
    /// Store the company draws from, or zero.
    pub source: u64,
    pub strain: Fx,
    /// Share of a full ration it got last time.
    pub fed: Fx,
    pub thirst: Fx,
}

impl Default for Supply {
    fn default() -> Supply {
        Supply { source: 0, strain: Fx::ZERO, fed: Fx::ONE, thirst: Fx::ZERO }
    }
}

/// Which company a man serves in. State; the entity links below follow it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[component(immutable, on_insert = join_ranks)]
pub struct Member(pub u64);

fn join_ranks(mut world: DeferredWorld, ctx: HookContext) {
    let company = world.get::<Member>(ctx.entity).expect("just inserted").0;
    if let Some(e) = world.resource::<super::GameIndex>().get(company) {
        world.commands().entity(ctx.entity).insert(InCompany(e));
    }
}

/// Derived from `Member`.
#[derive(Component, Clone, Copy, Debug)]
#[relationship(relationship_target = Men)]
pub struct InCompany(pub Entity);

/// Derived from `Member`. Its order differs between machines: sort by
/// `Soldier::slot` before any write that depends on order.
#[derive(Component, Debug)]
#[relationship_target(relationship = InCompany)]
pub struct Men(Vec<Entity>);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Soldier {
    pub kind: CompanyKind,
    /// Place in the ranks, unique within the company; low is front.
    pub slot: u8,
    /// Fight ticks until the next blow.
    pub cooldown: u8,
    pub target: u64,
    /// Tiles covered at a charge without a check.
    pub run: Fx,
    /// Ticks he still lies where a horse threw him.
    pub down: u8,
}

impl Soldier {
    pub fn new(kind: CompanyKind, slot: u8) -> Soldier {
        Soldier { kind, slot, cooldown: 0, target: 0, run: Fx::ZERO, down: 0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fate {
    #[default]
    Free,
    /// Taken; he comes home at this tick, sooner for a ransom.
    Captive { until: u64 },
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commander {
    /// Company he rides with, or zero.
    pub with: u64,
    pub fate: Fate,
    /// Where he rides when alone.
    pub goal: Option<V2>,
}
