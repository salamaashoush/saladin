//! What the interface knows of the match, gathered from the sim each time it
//! has moved on and compared with what was known before. Views read these and
//! run only when one of them has really changed.

pub mod army;
pub mod fights;
pub mod focus;
pub mod past;
pub mod tell;
pub mod town;
pub mod war;

use crate::state::Playback;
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
    /// Watches with nobody's eyes, and so sees everything.
    pub above: bool,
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
            above: false,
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

fn who(
    local: Res<LocalPlayer>,
    playback: Option<Res<Playback>>,
    realms: Query<(&GameId, &Realm)>,
    mut me: ResMut<Me>,
    mut turns: ResMut<Turns>,
) {
    let own = realms.iter().find(|(id, _)| id.0 == local.id && local.id != 0);
    // A watcher sees as the first seat does until he picks another.
    let lent = playback.and_then(|p| p.follow);
    let shown = own.or_else(|| realms.iter().find(|(id, _)| Some(id.0) == lent)).or_else(|| realms.iter().min_by_key(|(id, _)| id.0));
    let Some((id, realm)) = shown else { return };
    let was = me.id;
    me.set_if_neq(Me {
        id: id.0,
        team: realm.team,
        seat: realm.colour,
        faction: realm.faction,
        livery: Livery::of(realm.faction),
        watching: own.is_none(),
        above: own.is_none() && lent.is_none(),
        fallen: realm.fallen_at.is_some(),
    });
    if me.id != was {
        turns.bypass_change_detection().now = (1 << BOOKS) - 1;
    }
}

/// Books that are read again after a tick. There are three frames or so to a
/// tick, and each of them takes its part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Book {
    Army,
    Town,
    War,
    Focus,
    /// The walk through the whole town, a few times a second.
    Ledger,
    Alarms,
    Past,
    Counsel,
    Sight,
    Marks,
}

const BOOKS: u8 = Book::Marks as u8 + 1;
/// Frames longer than this leave no room for sharing.
const LONG: f32 = 0.026;
const A_FRAME: usize = 4;

#[derive(Resource, Default)]
pub struct Turns {
    due: u16,
    now: u16,
}

/// Books read less often than after every tick, and after how many.
const SLOW: [(Book, u64); 4] = [(Book::Ledger, 5), (Book::Counsel, 20), (Book::Sight, 5), (Book::Marks, 5)];

fn deal(
    tick: Option<Res<Tick>>,
    time: Res<Time<Real>>,
    mut turns: ResMut<Turns>,
    mut opened: Local<bool>,
    mut read: Local<[u64; SLOW.len()]>,
) {
    let Some(tick) = tick else { return };
    let t = turns.bypass_change_detection();
    t.now = 0;
    if tick.is_changed() {
        // Whatever the last tick left is out of date and goes first.
        t.now = t.due;
        t.due = (1 << BOOKS) - 1;
        for ((book, every), read) in SLOW.into_iter().zip(read.iter_mut()) {
            // Not all on the same tick either, and a frame may bring several.
            let beat = (tick.0 + book as u64) / every;
            if std::mem::replace(read, beat) == beat && *opened {
                t.due &= !(1 << book as u8);
            }
        }
        t.due &= !t.now;
    }
    let share = if *opened && time.delta_secs() < LONG { A_FRAME } else { usize::from(BOOKS) };
    *opened = true;
    for book in 0..BOOKS {
        if t.due & 1 << book != 0 && (t.now.count_ones() as usize) < share {
            t.due &= !(1 << book);
            t.now |= 1 << book;
        }
    }
}

/// It is this book's turn.
pub fn turn(book: Book) -> impl Fn(Res<Turns>) -> bool + Clone {
    move |turns: Res<Turns>| turns.now & 1 << book as u8 != 0
}

fn shut_books(mut turns: ResMut<Turns>) {
    *turns = Turns::default();
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Gather;

/// What a player may know and nothing drawn, for one who reads it as words.
pub struct FactsPlugin;

impl Plugin for FactsPlugin {
    fn build(&self, app: &mut App) {
        plugin(app);
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Me>()
        .configure_sets(Update, Gather.run_if(in_state(Screen::Playing)))
        .init_resource::<Turns>()
        .add_systems(OnEnter(Screen::Loading), shut_books)
        .add_systems(Update, (deal, who).chain().in_set(Gather).before(town::TownSet));
    town::plugin(app);
    army::plugin(app);
    fights::plugin(app);
    war::plugin(app);
    focus::plugin(app);
    tell::plugin(app);
    past::plugin(app);
}
