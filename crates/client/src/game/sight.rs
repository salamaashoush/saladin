use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use saladin_bridge::{LocalPlayer, Sighted};
use saladin_interface::state::Playback;
use saladin_protocol::{Match, Tick, Vision, systems};
use saladin_sim::sight::Memory;
use saladin_sim::{Rules, V2};

/// The eyes of the side this window plays. A watcher sees everything until he
/// borrows somebody's eyes, and so does everyone in a match without fog.
#[derive(SystemParam)]
pub struct Eyes<'w> {
    local: Res<'w, LocalPlayer>,
    vision: Res<'w, Vision>,
    game: Res<'w, Match>,
    playback: Option<Res<'w, Playback>>,
}

impl Eyes<'_> {
    fn above(&self) -> bool {
        self.local.id == 0 && self.playback.as_ref().is_none_or(|playback| playback.follow.is_none())
    }

    pub fn all(&self) -> bool {
        self.above() || !self.game.rules.has(Rules::FOG)
    }

    /// When anybody last looked about him.
    pub fn looked(&self) -> bevy::ecs::change_detection::Tick {
        self.vision.last_changed()
    }

    pub fn team(&self) -> u8 {
        self.local.team
    }

    pub fn mine(&self, team: u8) -> bool {
        self.above() || team == self.local.team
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
