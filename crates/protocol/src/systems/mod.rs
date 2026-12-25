//! One file per module, each adding its own systems to its own set. Everything
//! runs in a fixed order; nothing here may leave an ambiguity to chance.

pub mod bot;
mod build;
mod caravans;
mod castle;
mod clock;
mod council;
mod economy;
mod fight;
mod march;
mod muster;
mod nerve;
mod outcome;
mod roster;
mod sea;
mod scene;
mod siege;
pub use saladin_sim::fortress::LADDER_SECS;
mod sites;
mod supply;
mod vision;
mod work;

pub use bot::Siting;
pub use castle::{CastleWork, REST_BEFORE_MENDING, may_mend, seals_in};
pub(crate) use council::enlist;
pub use council::{may_raise, price_now};
pub use economy::{comfort, hired};
pub use fight::{Shocks, Wound, Wounds};
pub use march::path_between;
pub use outcome::{Standing, standings};
pub use scene::{Actor, Bustle, Doing, Great, Scene, great_works, scene};
pub use siege::shelter;
pub use sites::{Band, Grip, Lay, Post, Seated, Side};
pub use vision::{Banner, Known, known};
pub(crate) use work::toll;
pub use work::{Ledger, ledger};

use crate::{Match, Phase, SimSet, Tick, commands, works};
use bevy_ecs::prelude::*;
use bevy_ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};

/// The order within `SimSet::Fight`: courage answers for the blows.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Blows {
    Men,
    Nerve,
}

pub(crate) fn build(schedule: &mut Schedule) {
    schedule.set_build_settings(ScheduleBuildSettings {
        ambiguity_detection: LogLevel::Error,
        ..Default::default()
    });
    schedule.set_executor(SingleThreadedExecutor::new());
    schedule.configure_sets(
        (
            SimSet::Command,
            SimSet::Know.run_if(every(10)),
            SimSet::Think,
            SimSet::March,
            SimSet::Fight.run_if(every(4)),
            SimSet::Work,
            SimSet::Campaign.run_if(every(20)),
            SimSet::Economy.run_if(every(40)),
            SimSet::Close,
        )
            .chain(),
    );
    schedule.configure_sets((Blows::Men, Blows::Nerve).chain().in_set(SimSet::Fight));
    for set in [
        SimSet::Know,
        SimSet::Think,
        SimSet::March,
        SimSet::Fight,
        SimSet::Work,
        SimSet::Campaign,
        SimSet::Economy,
    ] {
        schedule.configure_sets(set.run_if(running));
    }
    schedule.add_systems((commands::apply, works::refresh).chain().in_set(SimSet::Command));
    vision::add(schedule);
    bot::add(schedule);
    march::add(schedule);
    castle::add(schedule);
    siege::add(schedule);
    fight::add(schedule);
    nerve::add(schedule);
    work::add(schedule);
    build::add(schedule);
    muster::add(schedule);
    sites::add(schedule);
    caravans::add(schedule);
    council::add(schedule);
    supply::add(schedule);
    economy::add(schedule);
    outcome::add(schedule);
    clock::add(schedule);
}

pub(crate) fn running(m: Res<Match>) -> bool {
    m.phase == Phase::Running
}

/// True every `n` ticks.
pub(crate) fn every(n: u64) -> impl FnMut(Res<Tick>) -> bool + Clone {
    move |tick: Res<Tick>| tick.0.is_multiple_of(n)
}

/// Drop what is kept between ticks. The town files its ways by row id, and another
/// match gives the same ids to other things; the march remembers which castle it
/// last looked over for roads.
pub(crate) fn forget(world: &mut World) {
    world.remove_resource::<work::Town>();
    world.remove_resource::<work::Shelf>();
    world.remove_resource::<economy::Comforts>();
    march::forget(world);
    world.insert_resource(Wounds::default());
    world.insert_resource(Shocks::default());
}
