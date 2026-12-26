use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use saladin_bridge::{LocalPlayer, Outcome, Sighted};
use saladin_interface::state::Playback;
use saladin_protocol::{Control, Match, Realm, Tick, Vision, systems};
use saladin_sim::sight::Memory;
use saladin_sim::{Rules, V2};

/// The eyes of the side this window plays. A watcher sees everything until he
/// borrows somebody's eyes, and so does everyone in a match without fog. When it
/// is over for him the whole country lies open, unless some other human is still
/// at war there and might be told what he sees.
#[derive(SystemParam)]
pub struct Eyes<'w, 's> {
    local: Res<'w, LocalPlayer>,
    vision: Res<'w, Vision>,
    game: Res<'w, Match>,
    playback: Option<Res<'w, Playback>>,
    outcome: Option<Res<'w, Outcome>>,
    realms: Query<'w, 's, &'static Realm>,
}

impl Eyes<'_, '_> {
    fn above(&self) -> bool {
        self.local.id == 0 && self.playback.as_ref().is_none_or(|playback| playback.follow.is_none())
    }

    pub fn all(&self) -> bool {
        self.above() || !self.game.rules.has(Rules::FOG) || self.done()
    }

    fn done(&self) -> bool {
        let at_war = |r: &Realm| r.fallen_at.is_none() && matches!(r.control, Control::Human);
        self.outcome.as_ref().is_some_and(|o| **o != Outcome::Undecided)
            && (self.game.winner.is_some() || !self.realms.iter().any(at_war))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::session::judge;
    use bevy::ecs::system::RunSystemOnce;
    use saladin_protocol::GameId;

    fn lord(id: u64, team: u8, control: Control, fallen: bool) -> (GameId, Realm) {
        let realm = Realm {
            name: "Salama".into(),
            faction: saladin_sim::Faction::Ayyubid,
            team,
            colour: 0,
            control,
            stewarded: false,
            deputies: Default::default(),
            fallen_at: fallen.then_some(5),
            roll: 0,
        };
        (GameId(id), realm)
    }

    fn told(lords: impl IntoIterator<Item = (GameId, Realm)>, winner: Option<u8>) -> (Outcome, bool) {
        let mut world = World::new();
        world.insert_resource(LocalPlayer { id: 1, team: 1 });
        world.insert_resource(Match { rules: Rules::default(), winner, ..default() });
        world.init_resource::<saladin_protocol::GameIndex>();
        world.init_resource::<Vision>();
        world.init_resource::<Outcome>();
        assert!(world.resource::<Match>().rules.has(Rules::FOG));
        world.spawn_batch(lords.into_iter().collect::<Vec<_>>());
        world.run_system_once(judge).unwrap();
        let all = world.run_system_once(|eyes: Eyes| eyes.all()).unwrap();
        (*world.resource::<Outcome>(), all)
    }

    #[test]
    fn the_country_lies_open_once_the_war_is_over() {
        let bot = || Control::Bot { difficulty: Default::default(), persona: Default::default() };
        assert_eq!(told([lord(1, 1, Control::Human, false), lord(2, 2, bot(), false)], None), (Outcome::Undecided, false));
        assert_eq!(told([lord(1, 1, Control::Human, false), lord(2, 2, bot(), true)], Some(1)), (Outcome::Won, true));
        assert_eq!(told([lord(1, 1, Control::Human, true), lord(2, 2, bot(), false)], None), (Outcome::Lost, true));
    }

    #[test]
    fn a_fallen_lord_sees_no_more_than_his_side_while_another_human_is_at_war() {
        let foe = || lord(2, 2, Control::Human, false);
        assert_eq!(told([lord(1, 1, Control::Human, true), foe()], None), (Outcome::Lost, false));
        let ally = lord(3, 1, Control::Human, false);
        assert_eq!(told([lord(1, 1, Control::Human, true), ally, foe()], None), (Outcome::Undecided, false));
    }
}
