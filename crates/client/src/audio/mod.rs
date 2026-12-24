//! Recorded score and weapon sounds, unit voices and world ambience.
//! Audio observes presentation state without changing the simulation.

pub mod music;
pub mod sfx;
pub mod synth;
pub mod voice;

use saladin_bridge::Screen;
use bevy::prelude::*;

pub use voice::{Bark, Speaker, VoiceQueue};

pub fn register(app: &mut App) {
    app.init_resource::<VoiceQueue>();
    app.add_systems(Startup, (music::bake_music, sfx::bake_sfx, voice::bake_voices));
    // music plays everywhere (menu + match); the world sounds only in-game
    app.add_systems(Update, music::sequence_music);
    app.add_systems(
        Update,
        (
            voice::play_voices,
            sfx::projectile_sfx,
            sfx::death_sfx,
            sfx::combat_sfx,
            sfx::crowd_sfx,
            sfx::ambience,
        )
            .after(crate::render::actors::ActorSystems::Describe)
            .before(crate::render::actors::ActorSystems::Draw)
            .run_if(in_state(Screen::Playing)),
    );
    app.add_systems(OnExit(Screen::Playing), sfx::stop_ambience);
}

/// Settings master volume, 0..1. Bevy's GlobalVolume only applies when a sink
/// SPAWNS, so every spawn multiplies this in and the persistent sinks retune
/// per frame — the settings buttons take effect immediately.
pub fn master(cfg: &saladin_bridge::Settings) -> f32 {
    cfg.master_volume.clamp(0.0, 1.0)
}
