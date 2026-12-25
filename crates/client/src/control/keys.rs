use bevy::prelude::*;
use saladin_bridge::act::Pick;
use saladin_bridge::{Act, InterfaceFocus, Mode, Selection, Verb};
use saladin_interface::keys::Binding;
use saladin_interface::state::Preferences;
use saladin_protocol::Event;
use saladin_sim::V2;

use super::{build, me, orders, owner, row, select, send};
use crate::game::Happenings;

/// Where something last went wrong for this player.
#[derive(Resource, Default)]
pub struct Alert(pub Option<V2>);

/// Whether the panels have the keyboard. The key that shuts one is still
/// theirs, so they keep it to the end of that frame.
#[derive(Resource, Default)]
pub struct Kept(pub bool);

pub fn keep(focus: Res<InterfaceFocus>, mut kept: ResMut<Kept>, mut before: Local<bool>) {
    kept.0 = focus.typing || *before;
    *before = focus.typing;
}

/// Carries out what the interface asked for, by the road a key takes.
pub fn acts(world: &mut World, mut read: Local<bevy::ecs::message::MessageCursor<Act>>) {
    let asked: Vec<Act> = read.read(world.resource::<Messages<Act>>()).cloned().collect();
    for act in asked {
        match act {
            Act::Command(command) => send(world, command),
            Act::Select { what, add } => {
                let mut held = if add { world.resource::<Selection>().clone() } else { Selection::default() };
                select::join(&mut held, what);
                select::take(world, held);
            }
            Act::Pick(pick) => select::pick(world, pick),
            Act::Verb(verb) => orders::obey(world, verb),
            Act::Mode(mode) => {
                world.resource_mut::<build::Pen>().put_down();
                world.insert_resource(mode);
            }
            Act::OrderAt { at, queued } => orders::at(world, at, queued),
            Act::Look(at) => select::look(world, at),
            Act::LookAt(id) => {
                if let Some(at) = saladin_protocol::commands::place_of_subject(world, id) {
                    select::look(world, at);
                }
            }
            // Heard where the match is kept.
            Act::Shell(_) => {}
        }
    }
}

const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

pub fn press(world: &mut World) {
    if world.resource::<Kept>().0 {
        return;
    }
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let struck: Vec<KeyCode> = keys.get_just_pressed().copied().collect();
    let ctrl = select::ctrl(world);
    for key in struck {
        if ctrl && key == KeyCode::KeyZ {
            build::undo(world);
            continue;
        }
        if key == KeyCode::Escape {
            let mode = world.resource::<Mode>().clone();
            if mode == Mode::Select {
                select::take(world, Selection::default());
            } else {
                world.resource_mut::<build::Pen>().put_down();
                world.insert_resource(Mode::Select);
            }
            continue;
        }
        if let Mode::Build(plan) = world.resource::<Mode>().clone() {
            build::key(world, plan, key);
            continue;
        }
        if let Some(n) = DIGITS.iter().position(|digit| *digit == key) {
            select::pick(world, if ctrl { Pick::StoreGroup(n as u8) } else { Pick::Group(n as u8) });
            continue;
        }
        let bound = &world.resource::<Preferences>().keys;
        if !ctrl && let Some(verb) = Verb::ALL.into_iter().find(|verb| bound.key(Binding::Verb(*verb)) == key) {
            orders::obey(world, verb);
        }
    }
}

/// Remembers where the player was last hurt.
pub fn hear(world: &mut World, mut standing: Local<std::collections::HashMap<u64, V2>>) {
    let mine = me(world);
    let events = world.resource::<Happenings>().events.clone();
    for event in &events {
        let at = match event {
            Event::Fell { company, at, .. } if owner(world, *company) == mine => Some(*at),
            Event::Razed { building, owner } if *owner == mine => standing.get(building).copied(),
            _ => None,
        };
        if at.is_some() {
            world.resource_mut::<Alert>().0 = at;
        }
    }
    // A razed building's row is gone by the time it is told of.
    let held = world.resource::<Selection>().building;
    if let Some((id, building)) = held.and_then(|id| Some((id, row::<saladin_protocol::Building>(world, id)?))) {
        standing.insert(id, building.centre());
    }
    if standing.is_empty() || !events.is_empty() {
        let mut all = world.query::<(&saladin_protocol::GameId, &saladin_protocol::Owner, &saladin_protocol::Building)>();
        *standing = all.iter(world).filter(|(_, o, _)| o.0 == mine).map(|(id, _, b)| (id.0, b.centre())).collect();
    }
}
