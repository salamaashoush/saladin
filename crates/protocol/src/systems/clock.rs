use crate::{Match, Phase, SimSet, StateHash, Tick, rows};
use bevy_ecs::prelude::*;

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems((turn, hash).chain().after(super::outcome::judge).in_set(SimSet::Close));
}

fn turn(m: Res<Match>, mut tick: ResMut<Tick>) {
    if m.phase == Phase::Running {
        tick.0 += 1;
    }
}

pub fn hash(world: &mut World) {
    let digests = rows::digests(world);
    world.insert_resource(StateHash(rows::fold(&digests)));
}
