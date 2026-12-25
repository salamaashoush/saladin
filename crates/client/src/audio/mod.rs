//! The score, the sounds of battle, work and weather, and the voices.
//! Audio observes presentation state without changing the simulation.

pub mod bank;
pub mod beds;
pub mod cues;
pub mod music;
pub mod sfx;
pub mod synth;
pub mod voice;

use saladin_bridge::Screen;
use bevy::audio::{AudioLoader, AudioPlugin, AudioSource, PlaybackMode};
use bevy::app::PluginGroupBuilder;
use bevy::prelude::*;

pub use voice::{Bark, Speaker, VoiceQueue};

/// Whether this run may open the sound device. One started by a script stays
/// silent unless it asks for sound, since somebody may be working beside it.
fn heard(set: impl Fn(&str) -> bool, sound: Option<&str>) -> bool {
    sound == Some("1") || !crate::dev::scripted(set)
}

/// Leaves the device closed for a silent run. Cues are still baked and started;
/// they only reach nobody.
pub fn output(plugins: PluginGroupBuilder) -> PluginGroupBuilder {
    let sound = std::env::var("SALADIN_SOUND").ok();
    if heard(crate::dev::is_set, sound.as_deref()) { plugins } else { plugins.disable::<AudioPlugin>() }
}

/// Nothing plays a sound to its end in a silent run, so those that would go
/// with it go at once.
fn hush(mut commands: Commands, started: Query<(Entity, &PlaybackSettings), Added<PlaybackSettings>>) {
    for (entity, settings) in &started {
        if matches!(settings.mode, PlaybackMode::Despawn) {
            commands.entity(entity).despawn();
        }
    }
}

pub fn register(app: &mut App) {
    if !app.is_plugin_added::<AudioPlugin>() {
        app.init_asset::<AudioSource>().init_asset_loader::<AudioLoader>().add_systems(Last, hush);
    }
    app.init_resource::<VoiceQueue>().init_resource::<music::Director>().init_resource::<beds::Heard>();
    app.add_systems(Startup, (cues::bake_cues, bank::open_bank, sfx::grow_ears));
    // music plays everywhere (menu + match); the world sounds only in-game
    app.add_systems(Update, (music::conduct, cues::play_cues));
    app.add_systems(
        Update,
        (
            (voice::overhear, voice::play_voices).chain(),
            sfx::projectile_sfx,
            sfx::loss_sfx,
            sfx::impact_sfx,
            sfx::combat_sfx,
            sfx::work_sfx,
            sfx::gull_sfx,
            beds::play_beds,
        )
            .after(crate::render::actors::ActorSystems::Describe)
            .before(crate::render::actors::ActorSystems::Draw)
            .run_if(in_state(Screen::Playing)),
    );
    app.add_systems(OnExit(Screen::Playing), beds::stop_beds);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scripted_run_is_silent_unless_it_asks_for_sound() {
        assert!(heard(|_| false, None), "a player hears his game");
        assert!(heard(|_| false, Some("0")));
        for name in ["SALADIN_CAPTURE", "SALADIN_AUTO", "SALADIN_DEVCTL"] {
            assert!(!heard(|asked| asked == name, None), "{name}");
            assert!(!heard(|asked| asked == name, Some("0")), "{name}");
            assert!(heard(|asked| asked == name, Some("1")), "{name}");
        }
    }

    #[test]
    fn a_silent_run_starts_its_sounds_and_lets_them_go() {
        let mut app = App::new();
        app.add_systems(Last, hush);
        let once = app.world_mut().spawn(PlaybackSettings::DESPAWN).id();
        let lasting = app.world_mut().spawn(PlaybackSettings::LOOP).id();
        app.update();
        assert!(app.world().get_entity(once).is_err());
        assert!(app.world().get_entity(lasting).is_ok());
    }
}
