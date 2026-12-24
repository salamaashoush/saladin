use crate::{Match, Phase, Realm, SimSet, Tick};
use bevy_ecs::prelude::*;

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(judge.in_set(SimSet::Close));
}

/// The match is over when one team at most still stands, provided there were
/// ever two.
pub(super) fn judge(realms: Query<&Realm>, tick: Res<Tick>, mut m: ResMut<Match>) {
    if m.phase != Phase::Running {
        return;
    }
    let standing = |r: &&Realm| r.fallen_at.is_none();
    let Some(first) = realms.iter().map(|r| r.team).min() else { return };
    let contested = realms.iter().any(|r| r.team != first);
    let mut left: Vec<u8> = realms.iter().filter(standing).map(|r| r.team).collect();
    left.sort_unstable();
    left.dedup();
    if left.is_empty() || (contested && left.len() == 1) {
        *m = Match { phase: Phase::Over, winner: left.first().copied(), ended_at: tick.0, rules: m.rules };
    }
}
