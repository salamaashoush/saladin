//! The match around the simulation: laying the ground, keeping the lockstep
//! clock, saving, and the way in and out.

pub mod lay;
pub mod reel;
pub mod session;
pub mod shelf;
pub mod shell;
pub mod sight;

use bevy::prelude::*;
use saladin_bridge::{FrameSet, Screen};
use saladin_protocol::{Event, PlayerCommand, Refusal};

use crate::render::actors::ActorSystems;
use crate::render::core::memory::OutOfVideoMemory;

/// Orders given on this machine and not yet sent. They reach the simulation
/// only through the lockstep driver, so every peer applies them alike.
#[derive(Resource, Default)]
pub struct LocalInput(pub Vec<PlayerCommand>);

/// What the simulation told about the ticks played this frame.
#[derive(Resource, Default)]
pub struct Happenings {
    pub events: Vec<Event>,
    pub refusals: Vec<Refusal>,
}

/// Seconds of the next tick that have already gone.
#[derive(Resource, Default)]
pub struct Pace {
    pub overstep: f32,
}

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LocalInput>()
            .init_resource::<Happenings>()
            .init_resource::<Pace>()
            .init_resource::<shell::Waiting>()
            .add_systems(OnEnter(Screen::Menu), shelf::look)
            .add_systems(PostStartup, shelf::pass_on_the_word)
            .add_systems(Update, shelf::close_for_want_of_memory.run_if(resource_added::<OutOfVideoMemory>))
            .add_systems(Last, shell::on_exit.run_if(on_message::<AppExit>))
            .configure_sets(
                Update,
                (FrameSet::Interface, FrameSet::Control, FrameSet::Advance, FrameSet::Publish, ActorSystems::Describe)
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    (shell::carry_out, reel::hear).chain().in_set(FrameSet::Control),
                    shell::watch_room.in_set(FrameSet::Advance).run_if(in_state(Screen::Lobby)),
                    lay::settle.in_set(FrameSet::Advance).run_if(in_state(Screen::Loading)),
                    session::advance.in_set(FrameSet::Advance).run_if(resource_exists::<session::Session>),
                    reel::advance.in_set(FrameSet::Advance).run_if(resource_exists::<reel::Reel>),
                    (sight::publish, session::judge)
                        .in_set(FrameSet::Publish)
                        .run_if(resource_exists::<saladin_protocol::Map>),
                ),
            );
    }
}
