//! The one thing in hand, in detail: a building, a place, a settler, a deposit
//! or somebody else's company.

use super::army::ArmyFacts;
use super::town::TownFacts;
use super::war::{SiteFact, WarFacts};
use super::{Book, Gather, Me, turn, v2};
use bevy::prelude::*;
use saladin_bridge::{Selection, Sighted};
use saladin_protocol::{
    Building, Burning, Company, Errand, Field, GameId, GameIndex, Gate, Health, Housed, Mine, Muster, Node, Owner, Passage, Raising, Settler, Struck,
    TICKS_PER_SECOND, Tick, Workshop, Yard,
};
use saladin_sim::labour::{shop_hands, SHOP_STACK, elbow_room, work_of, work_to_raise};
use saladin_sim::fortress::{door_secs, sap_secs};
use saladin_sim::structures::Recipe;
use saladin_sim::{BuildState, BuildingKind, Calling, CompanyKind, Fx, GateStance, Good, Goods, NodeKind, Role, Wait, company_def};

#[derive(Clone, Debug, PartialEq)]
pub struct RaisingFact {
    /// Hundredths of the labour done.
    pub done: i32,
    pub price: Goods,
    pub paid: Goods,
    pub upgrade: bool,
    pub first: bool,
    /// Seconds left with the hands now at it.
    pub left: Option<i32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShopFact {
    pub recipe: Option<Recipe2>,
    pub input: Goods,
    pub output: i32,
    pub stack: i32,
    /// Hundredths of a turn.
    pub progress: i32,
    pub paused: bool,
}

/// A recipe as plain amounts, which can be compared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe2 {
    pub takes: Goods,
    pub gives: (Good, i32),
    pub secs: i32,
}

impl From<Recipe> for Recipe2 {
    fn from(r: Recipe) -> Recipe2 {
        Recipe2 { takes: r.takes, gives: r.gives, secs: r.secs.to_num() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MusterFact {
    pub kind: CompanyKind,
    /// Hundredths of the time.
    pub done: i32,
    pub out: u8,
    pub left: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Worker {
    pub id: u64,
    pub calling: Calling,
    pub working: bool,
    pub load: Option<Good>,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuildingFact {
    pub id: u64,
    pub kind: BuildingKind,
    pub level: u8,
    /// Pieces of wall raised higher in one order, or one.
    pub together: i32,
    pub state: BuildState,
    pub hp: i32,
    pub max: i32,
    pub at: Vec2,
    pub burning: bool,
    /// How far an enemy is with forcing its doors or digging under it, in hundredths.
    pub forced: i32,
    /// Struck so lately that nobody may mend it.
    pub hot: bool,
    pub wait: Option<Wait>,
    pub raising: Option<RaisingFact>,
    pub shop: Option<ShopFact>,
    pub field: Option<Field>,
    pub gate: Option<(GateStance, bool)>,
    pub queue: Vec<MusterFact>,
    pub rally: bool,
    pub workers: Vec<Worker>,
    pub hands: i32,
    pub garrison: Vec<u64>,
    /// Who is under the ground between this sally port and the Keep.
    pub passage: Option<Underground>,
    /// A company in the Keep that this sally port could let out.
    pub sally: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Underground {
    pub inward: bool,
    /// Seconds.
    pub left: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Focus {
    #[default]
    Nothing,
    Companies(Vec<u64>),
    Building(Box<BuildingFact>),
    Site(SiteFact),
    Settlers(Vec<Worker>),
    Deposit { kind: NodeKind, left: i32, cap: i32, regrows: bool },
    Foe { owner: u64, kind: CompanyKind, men: i32 },
    FoeBuilding { owner: u64, kind: BuildingKind, hp: i32, max: i32, forced: i32 },
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FocusFacts(pub Focus);

type Piece = (
    &'static GameId,
    &'static Building,
    &'static Health,
    Option<&'static Raising>,
    Option<&'static Workshop>,
    Option<&'static Field>,
    Option<&'static Gate>,
    Option<&'static Yard>,
    Has<Burning>,
    Option<&'static Struck>,
    Option<&'static Mine>,
    Option<&'static Passage>,
);

#[derive(bevy::ecs::system::SystemParam)]
struct Rows<'w, 's> {
    index: Res<'w, GameIndex>,
    tick: Res<'w, Tick>,
    works: Res<'w, saladin_protocol::Works>,
    pieces: Query<'w, 's, Piece>,
    owners: Query<'w, 's, &'static Owner>,
    companies: Query<'w, 's, &'static Company>,
    settlers: Query<'w, 's, (&'static GameId, &'static Owner, &'static Settler)>,
    nodes: Query<'w, 's, &'static Node>,
    housed: Query<'w, 's, (&'static Housed, &'static saladin_protocol::Member)>,
}

fn forced(b: &Building, m: &Mine) -> i32 {
    let whole = if b.kind == BuildingKind::Keep { Some(door_secs(b.level)) } else { sap_secs(b.kind, b.level) };
    whole.map_or(0, |w| (m.done * 100 / w).to_num::<i32>().clamp(0, 100))
}

fn worker(id: &GameId, s: &Settler) -> Worker {
    Worker {
        id: id.0,
        calling: s.calling,
        working: matches!(s.errand, Errand::Working | Errand::Hauling { .. } | Errand::Fetching { .. }),
        load: s.load.map(|(g, _)| g),
        pinned: s.pinned,
    }
}

impl Rows<'_, '_> {
    /// A company on foot in the Keep of whoever owns this piece.
    fn in_the_keep(&self, piece: u64) -> Option<u64> {
        let owner = self.owners.get(self.index.get(piece)?).ok()?;
        let keep = self
            .pieces
            .iter()
            .find(|p| p.1.kind == BuildingKind::Keep && self.index.get(p.0.0).and_then(|e| self.owners.get(e).ok()) == Some(owner))?;
        let on_foot = |id: u64| {
            let kind = self.index.get(id).and_then(|e| self.companies.get(e).ok()).map(|c| c.kind);
            kind.is_some_and(|k| matches!(company_def(k).role, Role::Foot | Role::Missile))
        };
        self.housed.iter().filter(|(h, m)| h.host == keep.0.0 && on_foot(m.0)).map(|(_, m)| m.0).min()
    }

    fn building(&self, id: u64, town: &TownFacts) -> Option<BuildingFact> {
        let (_, b, h, raising, shop, field, gate, yard, burning, struck, mine, passage) = self.pieces.get(self.index.get(id)?).ok()?;
        let def = b.def();
        let mut workers: Vec<Worker> =
            self.settlers.iter().filter(|(_, _, s)| s.work == id).map(|(i, _, s)| worker(i, s)).collect();
        workers.sort_by_key(|w| w.id);
        let mut garrison: Vec<u64> = self.housed.iter().filter(|(h, _)| h.host == id).map(|(_, m)| m.0).collect();
        garrison.sort_unstable();
        garrison.dedup();
        let part = |v: Fx, of: Fx| if of > Fx::ZERO { (v * 100 / of).to_num::<i32>().clamp(0, 100) } else { 0 };
        let raising = raising.map(|r| {
            let upgrade = b.state == BuildState::Standing;
            let (price, labour) = if upgrade { work_to_raise(b.kind, b.level + 1) } else { work_of(b.kind, b.level) };
            let at_it = workers.iter().filter(|w| w.working).count() as i64;
            RaisingFact {
                done: part(r.done, labour),
                price,
                paid: r.paid,
                upgrade,
                first: r.turn == 0,
                left: (at_it > 0).then(|| ((labour - r.done).max(Fx::ZERO) / at_it).to_num()),
            }
        });
        let shop = shop.map(|w| ShopFact {
            recipe: def.recipe.map(Recipe2::from),
            input: w.input,
            output: w.output,
            stack: SHOP_STACK,
            progress: def.recipe.map_or(0, |r| part(w.progress, r.secs)),
            paused: w.paused,
        });
        let queue = yard.map_or_else(Vec::new, |y| {
            y.queue
                .iter()
                .map(|m: &Muster| {
                    let secs = company_def(m.kind).raise_secs;
                    MusterFact { kind: m.kind, done: part(m.done, secs), out: m.out, left: (secs - m.done).max(Fx::ZERO).to_num() }
                })
                .collect()
        });
        Some(BuildingFact {
            id,
            kind: b.kind,
            level: b.level,
            together: if def.pen == saladin_sim::structures::Pen::Line { self.works.stretch(b.at).len().max(1) as i32 } else { 1 },
            state: b.state,
            hp: h.hp,
            max: h.max,
            at: v2(b.centre()),
            burning,
            forced: mine.map_or(0, |m| forced(b, m)),
            hot: struck.is_some_and(|s| self.tick.0 < s.0 + 10 * TICKS_PER_SECOND),
            wait: town.held_up.iter().find(|(i, ..)| *i == id).map(|(.., w)| *w),
            hands: i32::from(match b.kind {
                _ if raising.is_some() => elbow_room(b.kind),
                _ if field.is_some() => saladin_sim::farming::husbandry(b.kind).map_or(0, |c| c.tenders.max(c.reapers)),
                _ if shop.is_some() => shop_hands(b.kind),
                _ => 0,
            }),
            raising,
            shop,
            field: field.copied(),
            gate: gate.map(|g| (g.stance, g.open)),
            queue,
            rally: yard.is_some_and(|y| y.rally.is_some()),
            workers,
            garrison,
            passage: passage.map(|p| Underground { inward: p.inward, left: p.until.saturating_sub(self.tick.0).div_ceil(TICKS_PER_SECOND) }),
            sally: (b.kind == BuildingKind::Postern && b.standing()).then(|| self.in_the_keep(id)).flatten(),
        })
    }
}

fn gather(
    (me, picked, sighted): (Res<Me>, Res<Selection>, Res<Sighted>),
    town: Res<TownFacts>,
    war: Res<WarFacts>,
    army: Res<ArmyFacts>,
    rows: Rows,
    mut facts: ResMut<FocusFacts>,
) {
    let mut focus = Focus::Nothing;
    if let Some(id) = picked.building {
        focus = rows.building(id, &town).map_or(Focus::Nothing, |b| Focus::Building(Box::new(b)));
    } else if !picked.companies.is_empty() || picked.commander {
        // In the order of the cards, so the first shown is the first card.
        focus = Focus::Companies(army.companies.iter().map(|c| c.id).filter(|id| picked.companies.contains(id)).collect());
    } else if !picked.settlers.is_empty() {
        let mut men: Vec<Worker> = picked
            .settlers
            .iter()
            .filter_map(|&id| rows.settlers.get(rows.index.get(id)?).ok())
            .filter(|(_, o, _)| o.0 == me.id)
            .map(|(id, _, s)| worker(id, s))
            .collect();
        men.sort_by_key(|w| (w.calling as u8, w.id));
        focus = Focus::Settlers(men);
    } else if let Some(id) = picked.other {
        if let Some(s) = war.site(id) {
            focus = Focus::Site(s.clone());
        } else if let Some(b) = sighted.0.companies.iter().find(|b| b.id == id) {
            focus = Focus::Foe { owner: b.owner, kind: b.kind, men: i32::from(b.men) };
        } else if let Some(b) = sighted.0.buildings.iter().find(|b| b.id == id) {
            let dug = rows.index.get(id).and_then(|e| rows.pieces.get(e).ok()).and_then(|p| Some((p.1, p.10.filter(|m| m.by == me.id)?)));
            let forced = dug.map_or(0, |(b, m)| forced(b, m));
            focus = Focus::FoeBuilding { owner: b.owner, kind: b.kind, hp: b.hp, max: saladin_sim::structures::hp_at(b.kind, b.level), forced };
        } else if let Some(n) = rows.index.get(id).and_then(|e| rows.nodes.get(e).ok()) {
            focus = Focus::Deposit { kind: n.kind, left: n.left, cap: n.cap, regrows: n.regen > 0 };
        }
    }
    facts.set_if_neq(FocusFacts(focus));
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<FocusFacts>().add_systems(
        Update,
        gather
            .in_set(Gather)
            .after(super::town::TownSet)
            .run_if(turn(Book::Focus).or_else(resource_changed::<Selection>)),
    );
}
