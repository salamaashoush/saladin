//! What the interface knows of the match, gathered from the sim each time it
//! has moved on and compared with what was known before. Views read these and
//! run only when one of them has really changed.

pub mod army;
pub mod focus;
pub mod past;
pub mod tell;
pub mod town;
pub mod war;

use crate::theme::{Livery, Side};
use bevy::prelude::*;
use saladin_bridge::{LocalPlayer, Screen};
use saladin_protocol::{GameId, Realm, Tick};
use saladin_sim::{Faction, V2};

/// Whose eyes these are.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Me {
    pub id: u64,
    pub team: u8,
    pub seat: u8,
    pub faction: Faction,
    pub livery: Livery,
    /// Plays nobody, and only looks on.
    pub watching: bool,
    pub fallen: bool,
}

impl Default for Me {
    fn default() -> Me {
        Me {
            id: 0,
            team: 0,
            seat: 0,
            faction: Faction::Ayyubid,
            livery: Livery::default(),
            watching: false,
            fallen: false,
        }
    }
}

impl Me {
    pub fn side(&self, owner: u64, team: u8) -> Side {
        if owner == 0 {
            Side::Nobody
        } else if owner == self.id {
            Side::Mine
        } else if team == self.team {
            Side::Ally
        } else {
            Side::Enemy
        }
    }
}

pub fn v2(p: V2) -> Vec2 {
    Vec2::new(p.x.to_num(), p.y.to_num())
}

fn who(local: Res<LocalPlayer>, realms: Query<(&GameId, &Realm)>, mut me: ResMut<Me>) {
    let own = realms.iter().find(|(id, _)| id.0 == local.id && local.id != 0);
    // A watcher sees as the first seat does until he picks another.
    let shown = own.or_else(|| realms.iter().min_by_key(|(id, _)| id.0));
    let Some((id, realm)) = shown else { return };
    me.set_if_neq(Me {
        id: id.0,
        team: realm.team,
        seat: realm.colour,
        faction: realm.faction,
        livery: Livery::of(realm.faction),
        watching: own.is_none(),
        fallen: realm.fallen_at.is_some(),
    });
}

/// The match has moved on since the last look.
pub fn moved(tick: Option<Res<Tick>>) -> bool {
    tick.is_some_and(|t| t.is_changed())
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Gather;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Me>()
        .configure_sets(Update, Gather.run_if(in_state(Screen::Playing)))
        .add_systems(Update, who.in_set(Gather).before(town::TownSet));
    town::plugin(app);
    army::plugin(app);
    war::plugin(app);
    focus::plugin(app);
    tell::plugin(app);
    past::plugin(app);
}
