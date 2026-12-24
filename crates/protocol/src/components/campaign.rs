use crate::rows::Rows;
use bevy_ecs::prelude::*;
use saladin_sim::{Fx, Goods, Grant, SiteKind, Tile, V2};
use serde::{Deserialize, Serialize};

pub(super) fn rows(r: &mut Rows) {
    r.component::<Site>();
    r.component::<Caravan>();
    r.component::<Siege>();
    r.component::<Guest>();
    r.component::<Marked>();
}

/// A place worth holding. `Owner` says who does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    pub kind: SiteKind,
    pub at: Tile,
    /// Who is taking it, and how far along.
    pub claimant: u64,
    pub claim: Fx,
    pub grant: Grant,
    /// Pays nothing until this tick: just taken, or a grant just changed.
    pub settled_at: u64,
    /// Joined to its holder's seat by a chain of his places.
    pub linked: bool,
}

#[derive(Component, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caravan {
    pub from: u64,
    pub to: u64,
    pub load: Goods,
    pub route: Vec<V2>,
    pub next: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Terms {
    #[default]
    None,
    Offered { until: u64 },
    Accepted,
    /// Not to be asked again before this tick.
    Refused { until: u64 },
}

/// On a place cut off by an enemy. Removed when it is relieved.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Siege {
    pub by: u64,
    pub since: u64,
    pub terms: Terms,
}

/// A man lent for a while, however his company is split or merged.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guest {
    pub until: u64,
}

/// On a commander the Fida'is have been sent for.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marked {
    pub by: u64,
    pub at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignalKind {
    Attack,
    Help,
    Look,
    Need(saladin_sim::Good),
}
