//! The player's hand: pointer and keys become selections, plans and commands.
//! Everything here answers on the frame of the press; the simulation follows a
//! tick or more later.

pub mod build;
pub mod feedback;
pub mod ghost;
pub mod keys;
pub mod orders;
pub mod pointer;
pub mod script;
pub mod select;
pub mod strike;
pub mod stroke;

use bevy::prelude::*;
use saladin_bridge::{FrameSet, LocalPlayer, Screen};
use saladin_protocol::{GameIndex, Member, Owner, PlayerCommand, Realm};

use crate::game::LocalInput;
use crate::inspector::panel::hands_free;
use crate::render::actors::{ActorSystems, showcase};

pub struct ControlPlugin;

impl Plugin for ControlPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<pointer::Pointer>()
            .init_resource::<pointer::Hand>()
            .init_resource::<select::Parting>()
            .init_resource::<build::Pen>()
            .init_resource::<strike::Strike>()
            .init_resource::<feedback::Echo>()
            .init_resource::<script::Script>()
            .init_resource::<keys::Alert>()
            .init_resource::<keys::Kept>()
            .add_systems(First, script::play.before(bevy::picking::PickingSystems::Input))
            .add_systems(Startup, select::spawn_box)
            .add_systems(
                Update,
                (
                    keys::keep,
                    pointer::read,
                    keys::acts,
                    (keys::press, pointer::drive, build::measure, strike::measure).chain().run_if(hands_free),
                )
                    .chain()
                    .in_set(FrameSet::Control)
                    .before(crate::game::shell::carry_out)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                (select::prune, select::adopt, keys::hear, pointer::hover.run_if(hands_free))
                    .chain()
                    .in_set(FrameSet::Publish)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                (feedback::answer, feedback::fade, ghost::draw.run_if(showcase::off), select::draw_box)
                    .chain()
                    .after(ActorSystems::Describe)
                    .before(ActorSystems::Draw)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(OnExit(Screen::Playing), pointer::let_go);
    }
}

pub fn me(world: &World) -> u64 {
    world.resource::<LocalPlayer>().id
}

pub fn send(world: &mut World, command: PlayerCommand) {
    if me(world) != 0 {
        world.resource_mut::<LocalInput>().0.push(command);
    }
}

pub fn row<T: Component>(world: &World, id: u64) -> Option<&T> {
    world.get(world.resource::<GameIndex>().get(id)?)
}

pub fn owner(world: &World, id: u64) -> u64 {
    row::<Owner>(world, id).map_or(0, |owner| owner.0)
}

pub fn team_of(world: &World, player: u64) -> Option<u8> {
    row::<Realm>(world, player).map(|realm| realm.team)
}

/// The company a man belongs to.
pub fn company_of(world: &World, id: u64) -> Option<u64> {
    row::<Member>(world, id).map(|member| member.0)
}
