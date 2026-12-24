use super::{Book, Gather, Me, turn, v2};
use crate::words;
use bevy::prelude::*;
use bevy::platform::collections::HashMap;
use saladin_bridge::Groups;
use saladin_protocol::{
    Body, Commander, Company, DrillState, Fate, GameId, Health, Housed, Member, Nerve, Orders, Owner, Route, Soldier, Supply,
    TICKS_PER_SECOND, Tick,
};
use saladin_sim::companies::strength_of;
use saladin_sim::{CompanyKind, Drill, Fx, Order, Shape, Standard, Task, Trait, V2, company_def};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Spirit {
    #[default]
    Steady,
    Shaken,
    Wavering,
    Broken,
}

impl Spirit {
    /// Under 20 a company breaks; under 40 it is close to that.
    pub fn of(nerve: i32, broken: bool) -> Spirit {
        match nerve {
            _ if broken => Spirit::Broken,
            n if n < 40 => Spirit::Wavering,
            n if n < 65 => Spirit::Shaken,
            _ => Spirit::Steady,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Spirit::Steady => "Steady",
            Spirit::Shaken => "Shaken",
            Spirit::Wavering => "Wavering",
            Spirit::Broken => "Broken",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompanyFact {
    pub id: u64,
    pub kind: CompanyKind,
    pub number: u16,
    pub men: i32,
    pub size: i32,
    /// Hundredths of the health its men have left.
    pub health: i32,
    pub nerve: i32,
    pub spirit: Spirit,
    pub thirst: i32,
    /// Hundredths of a full ration, and how far from a store.
    pub fed: i32,
    pub strain: i32,
    pub task: Task,
    pub queued: usize,
    pub shape: Shape,
    pub drill: Drill,
    /// Seconds until it may charge or feign again.
    pub rests: i32,
    pub honours: u8,
    pub trait_: Option<Trait>,
    pub standard: Standard,
    pub kills: u16,
    pub refilling: bool,
    pub housed: bool,
    pub fighting: bool,
    pub group: Option<u8>,
    pub at: Vec2,
    /// The order it is carrying out.
    pub order: Order,
}

impl CompanyFact {
    pub fn name(&self) -> String {
        words::company_name(self.kind, self.number)
    }

    pub fn dry(&self) -> bool {
        self.thirst >= 60
    }

    pub fn hungry(&self) -> bool {
        self.fed < 75
    }

    /// An honour won and not yet spent on a trait.
    pub fn owed(&self) -> bool {
        self.honours > 0 && self.trait_.is_none()
    }

    pub fn charges(&self) -> bool {
        company_def(self.kind).charge > Fx::ONE
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LordFact {
    pub id: u64,
    pub health: i32,
    pub with: u64,
    /// Seconds until he is back, if he was taken.
    pub captive: Option<i32>,
    pub at: Vec2,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ArmyFacts {
    pub companies: Vec<CompanyFact>,
    pub lord: Option<LordFact>,
    /// Hundredths of a point of strength in the field.
    pub strength: i32,
    pub men: i32,
}

impl ArmyFacts {
    pub fn get(&self, id: u64) -> Option<&CompanyFact> {
        self.companies.iter().find(|c| c.id == id)
    }
}

type CompanyRow = (
    &'static GameId,
    &'static Owner,
    &'static Company,
    &'static Orders,
    &'static Nerve,
    &'static Supply,
    &'static DrillState,
    &'static Route,
);

/// Men, health now and when whole, whether they are inside, and where.
type Muster = (i32, i32, i32, bool, Option<V2>);

type Man = (&'static Owner, &'static Member, &'static Soldier, &'static Body, &'static Health, Has<Housed>);

fn gather(
    (me, tick, groups): (Res<Me>, Res<Tick>, Res<Groups>),
    companies: Query<CompanyRow>,
    men: Query<Man>,
    lords: Query<(&GameId, &Owner, &Commander, &Health, &Body)>,
    mut rolls: Local<HashMap<u64, Muster>>,
    mut facts: ResMut<ArmyFacts>,
) {
    rolls.clear();
    for (_, m, s, b, h, housed) in men.iter().filter(|r| r.0.0 == me.id) {
        let r = rolls.entry(m.0).or_default();
        r.0 += 1;
        r.1 += h.hp;
        r.2 += h.max;
        r.3 |= housed;
        if s.slot == 0 || r.4.is_none() {
            r.4 = Some(b.pos);
        }
    }
    let secs = |until: u64| (until.saturating_sub(tick.0)).div_ceil(TICKS_PER_SECOND) as i32;
    let hundredths = |v: Fx| (v * 100).round().to_num::<i32>();
    let mut out: Vec<CompanyFact> = companies
        .iter()
        .filter(|c| c.1.0 == me.id)
        .map(|(id, _, c, orders, nerve, supply, drill, route)| {
            let (n, hp, max, housed, at) = rolls.get(&id.0).copied().unwrap_or_default();
            let level = nerve.now.round().to_num();
            CompanyFact {
                id: id.0,
                kind: c.kind,
                number: c.number,
                men: n,
                size: i32::from(c.size),
                health: hp * 100 / max.max(1),
                nerve: level,
                spirit: Spirit::of(level, nerve.broken),
                thirst: supply.thirst.round().to_num(),
                fed: hundredths(supply.fed),
                strain: hundredths(supply.strain),
                task: orders.now.task,
                queued: orders.queue.len(),
                shape: orders.now.shape,
                drill: if drill.until > tick.0 || drill.drill == Drill::Brace { drill.drill } else { Drill::None },
                rests: secs(drill.ready_at),
                honours: c.honours,
                trait_: c.trait_,
                standard: c.standard,
                kills: c.kills,
                refilling: c.refilling,
                housed,
                fighting: nerve.last_blow > 0 && tick.0.saturating_sub(nerve.last_blow) < 5 * TICKS_PER_SECOND,
                group: (1..=10).map(|g| g % 10).find(|&g| groups.0[g].contains(&id.0)).map(|g| g as u8),
                at: v2(at.unwrap_or(route.anchor)),
                order: orders.now,
            }
        })
        .collect();
    // By group, then by arm, so a card stays where the eye left it.
    out.sort_by_key(|c| (c.group.map_or(99, |g| (g + 9) % 10), company_def(c.kind).role as u8, c.number));
    let strength = out.iter().map(|c| strength_of(c.kind, c.men)).sum::<Fx>();
    let lord = lords.iter().find(|l| l.1.0 == me.id).map(|(id, _, c, h, b)| LordFact {
        id: id.0,
        health: h.hp * 100 / h.max.max(1),
        with: c.with,
        captive: match c.fate {
            Fate::Free => None,
            Fate::Captive { until } => Some(secs(until)),
        },
        at: v2(b.pos),
    });
    facts.set_if_neq(ArmyFacts { men: out.iter().map(|c| c.men).sum(), strength: hundredths(strength), companies: out, lord });
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<ArmyFacts>()
        .add_systems(Update, gather.in_set(Gather).after(super::town::TownSet).run_if(turn(Book::Army).or_else(resource_changed::<Groups>)));
}
