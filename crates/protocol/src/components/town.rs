use crate::rows::Rows;
use bevy_ecs::prelude::*;
use saladin_sim::{
    BuildState, BuildingKind, Calling, CompanyKind, Fx, GateStance, Good, Goods, NodeKind, Tile, V2,
    Wait, placement, structures,
};
use serde::{Deserialize, Serialize};

pub(super) fn rows(r: &mut Rows) {
    r.component::<Building>();
    r.component::<Raising>();
    r.component::<Gate>();
    r.component::<Workshop>();
    r.component::<Yard>();
    r.component::<Field>();
    r.component::<Burning>();
    r.component::<Node>();
    r.component::<Settler>();
}

/// Written only when a piece changes shape, so `Changed<Building>` means the
/// ground must be read again.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Building {
    pub kind: BuildingKind,
    /// Corner with the lowest coordinates.
    pub at: Tile,
    /// Quarter turns.
    pub facing: u8,
    pub level: u8,
    pub state: BuildState,
}

impl Building {
    /// No part of it is further than this from its middle.
    pub fn girth(&self) -> Fx {
        let (w, d) = self.def().size;
        Fx::from_num(w + d) / 2
    }

    pub fn centre(&self) -> V2 {
        placement::centre(self.kind, self.at, self.facing)
    }

    pub fn tiles(&self) -> impl Iterator<Item = Tile> + use<> {
        placement::covered(self.kind, self.at, self.facing)
    }

    pub fn def(&self) -> &'static structures::StructureDef {
        structures::structure_def(self.kind)
    }

    pub fn standing(&self) -> bool {
        self.state == BuildState::Standing
    }
}

/// Work still to do on a blueprint, a site or an upgrade. Gone once finished.
#[derive(Component, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Raising {
    /// Seconds of one builder's labour put in so far.
    pub done: Fx,
    /// Materials carried to the site so far; the refund when it is called off.
    pub paid: Goods,
    /// Pieces drawn together, undone together.
    pub batch: u64,
    /// Lower goes first.
    pub turn: u8,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    pub stance: GateStance,
    pub open: bool,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workshop {
    pub input: Goods,
    pub output: i32,
    pub progress: Fx,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Muster {
    pub kind: CompanyKind,
    pub done: Fx,
    /// Price of the men still inside; the refund when it is called off.
    pub paid: Goods,
    /// The company they form up in, or zero while nobody has come out.
    pub company: u64,
    pub out: u8,
    pub hired: bool,
}

impl Muster {
    pub fn new(kind: CompanyKind, paid: Goods) -> Muster {
        Muster { kind, done: Fx::ZERO, paid, company: 0, out: 0, hired: false }
    }
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Yard {
    pub queue: Vec<Muster>,
    pub rally: Option<V2>,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub crop: i32,
    pub cap: i32,
    pub ripe: bool,
    /// Economy ticks it has stood ripe and uncut.
    pub standing: u16,
    /// It has never borne: trees still have to grow up.
    pub young: bool,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Burning {
    pub until: u64,
}

/// A deposit on the ground.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub kind: NodeKind,
    pub at: V2,
    pub left: i32,
    pub cap: i32,
    pub regen: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Errand {
    #[default]
    Idle,
    ToWork,
    Working,
    /// On the way to this building for a load of this.
    Fetching { from: u64, good: Good },
    /// Carrying a load to this building.
    Hauling { to: u64 },
    /// Hiding in the Keep.
    Sheltering,
    /// Going to this hall, or waiting inside it, to take up arms.
    Enlisting { at: u64 },
    /// Out in a boat. Whatever else is asked of him waits until he is ashore.
    Afloat(Voyage),
}

/// Where a fishing boat came from, where it casts its net, and how far it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voyage {
    pub pier: Tile,
    pub cast: Tile,
    pub leg: Leg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leg {
    Out,
    Netting,
    Home,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settler {
    pub calling: Calling,
    /// Building or deposit he works at, or zero.
    pub work: u64,
    pub errand: Errand,
    pub load: Option<(Good, i32)>,
    pub timer: u16,
    /// Put there by hand; the labour board leaves him alone.
    pub pinned: bool,
    /// Why he stands still. Nobody rests without one.
    pub wait: Option<Wait>,
}
