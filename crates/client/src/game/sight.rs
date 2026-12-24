use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use saladin_bridge::{LocalPlayer, Sighted};
use saladin_protocol::{Match, Tick, Vision, systems};
use saladin_sim::sight::Memory;
use saladin_sim::{Rules, V2};

/// The eyes of the side this window plays. A watcher, and a match without fog,
/// sees everything.
#[derive(SystemParam)]
pub struct Eyes<'w> {
    local: Res<'w, LocalPlayer>,
    vision: Res<'w, Vision>,
    game: Res<'w, Match>,
}

impl Eyes<'_> {
    pub fn all(&self) -> bool {
        self.local.id == 0 || !self.game.rules.has(Rules::FOG)
    }

    pub fn team(&self) -> u8 {
        self.local.team
    }

    pub fn mine(&self, team: u8) -> bool {
        self.local.id == 0 || team == self.local.team
    }

    pub fn sees(&self, at: V2) -> bool {
        self.all() || self.vision.sees(self.local.team, at)
    }

    pub fn knows(&self, at: V2) -> bool {
        self.all() || self.vision.0.get(usize::from(self.local.team)).is_some_and(|sight| sight.knows(at))
    }

    pub fn spots(&self, id: u64) -> bool {
        self.all() || self.vision.spots(self.local.team, id)
    }

    pub fn memory(&self) -> &[Memory] {
        self.vision.0.get(usize::from(self.local.team)).map_or(&[], |sight| &sight.memory)
    }
}

/// Refreshed as often as the simulation looks about it.
pub fn publish(world: &mut World, mut told: Local<Option<u64>>) {
    const EVERY: u64 = 10;
    let tick = world.resource::<Tick>().0;
    if *told == Some(tick / EVERY) {
        return;
    }
    *told = Some(tick / EVERY);
    let team = world.resource::<LocalPlayer>().team;
    let known = systems::known(world, team);
    world.resource_mut::<Sighted>().set_if_neq(Sighted(known));
}
