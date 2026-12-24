//! Recorded score and weapon sounds, unit voices and world ambience.
//! Audio observes presentation state without changing the simulation.

pub mod cues;
pub mod music;
pub mod sfx;
pub mod synth;
pub mod voice;

use saladin_bridge::Screen;
use bevy::prelude::*;

pub use voice::{Bark, Speaker, VoiceQueue};

pub fn register(app: &mut App) {
    app.init_resource::<VoiceQueue>();
    app.add_systems(Startup, (cues::bake_cues, music::bake_music, sfx::bake_sfx, voice::bake_voices));
    // music plays everywhere (menu + match); the world sounds only in-game
    app.add_systems(Update, (music::sequence_music, cues::play_cues));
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

/// How loud each kind of sound is. Bevy's own global volume acts only when a
/// sound starts, so every start multiplies this in and the lasting ones follow
/// it each frame.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Volumes<'w> {
    settings: Res<'w, saladin_bridge::Settings>,
    preferences: Res<'w, saladin_interface::state::Preferences>,
}

impl Volumes<'_> {
    fn share(&self, of: f32) -> f32 {
        self.settings.master_volume.clamp(0.0, 1.0) * of.clamp(0.0, 1.0)
    }

    pub fn music(&self) -> f32 {
        self.share(self.preferences.music)
    }

    pub fn voices(&self) -> f32 {
        self.share(self.preferences.voices)
    }

    pub fn effects(&self) -> f32 {
        self.share(self.preferences.effects)
    }
}
