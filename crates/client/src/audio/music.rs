use bevy::audio::{AudioPlayer, AudioSink, AudioSource, PlaybackMode, PlaybackSettings, Volume};
use bevy::prelude::*;
use crate::camera::CameraState;
use crate::render::sync::AnimState;
use crate::GameState;

pub const MUSIC_GAIN: f32 = 0.65;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cue { Settlement, Battle }

#[derive(Resource)]
pub struct MusicBank {
    settlement: Handle<AudioSource>,
    battle: Handle<AudioSource>,
}

#[derive(Resource, Default)]
pub struct MusicState {
    cue: Option<Cue>,
    battle_until: f64,
    assess_at: f64,
}

#[derive(Component)]
pub struct MusicPhrase {
    cue: Cue,
    gain: f32,
}

pub fn bake_music(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    let settlement = sources.add(AudioSource {
        bytes: include_bytes!("../../../../assets/audio/settlement.ogg").as_slice().into(),
    });
    let battle = sources.add(AudioSource {
        bytes: include_bytes!("../../../../assets/audio/battle.ogg").as_slice().into(),
    });
    commands.insert_resource(MusicBank { settlement, battle });
    commands.insert_resource(MusicState::default());
}

pub fn sequence_music(
    mut commands: Commands,
    time: Res<Time<Real>>,
    cfg: Res<crate::config::UserConfig>,
    game: Res<State<GameState>>,
    cam: Res<CameraState>,
    bank: Option<Res<MusicBank>>,
    state: Option<ResMut<MusicState>>,
    activity: Query<(&AnimState, &Transform)>,
    mut playing: Query<(Entity, &mut MusicPhrase, &mut PlaybackSettings, Option<&mut AudioSink>)>,
) {
    let (Some(bank), Some(mut state)) = (bank, state) else { return };
    let now = time.elapsed_secs_f64();
    if now >= state.assess_at {
        state.assess_at = now + 0.5;
        if *game.get() == GameState::Playing && activity.iter().any(|(unit, transform)|
            unit.combat && Vec2::new(transform.translation.x - cam.center.x,
                transform.translation.z - cam.center.z).length_squared() < 46.0 * 46.0)
        {
            state.battle_until = now + 18.0;
        }
    }
    let cue = if *game.get() == GameState::Playing && now < state.battle_until {
        Cue::Battle
    } else { Cue::Settlement };
    if state.cue != Some(cue) {
        state.cue = Some(cue);
        if !playing.iter().any(|(_, phrase, _, _)| phrase.cue == cue) {
            let handle = match cue { Cue::Settlement => &bank.settlement, Cue::Battle => &bank.battle };
            commands.spawn((MusicPhrase { cue, gain: 0.0 }, AudioPlayer(handle.clone()),
                PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(0.0), ..default() }));
        }
    }
    let fade = time.delta_secs().min(0.1) / 2.5;
    for (entity, mut phrase, mut settings, sink) in &mut playing {
        let wanted = phrase.cue == cue;
        phrase.gain = if wanted { (phrase.gain + fade).min(1.0) } else { (phrase.gain - fade).max(0.0) };
        if !wanted && phrase.gain == 0.0 { commands.entity(entity).despawn(); continue; }
        let volume = Volume::Linear(phrase.gain * MUSIC_GAIN * super::master(&cfg));
        settings.volume = volume;
        if let Some(mut sink) = sink { sink.set_volume(volume); }
    }
}

pub fn inspect(world: &World) -> serde_json::Value {
    let music: Vec<_> = world.try_query::<(&MusicPhrase, Option<&AudioSink>)>()
        .map(|mut query| query.iter(world).map(|(phrase, sink)| serde_json::json!({
            "cue": format!("{:?}", phrase.cue), "fade": phrase.gain,
            "playing": sink.is_some_and(|sink| !sink.is_paused() && !sink.empty()),
            "seconds": sink.map(|sink| sink.position().as_secs_f64()),
            "volume": sink.map(|sink| sink.volume().to_linear()),
        })).collect()).unwrap_or_default();
    serde_json::json!({ "music": music })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn interrupted_crossfades_reuse_existing_cues_and_preserve_mute() {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>().init_resource::<Time<Real>>()
            .init_resource::<CameraState>()
            .insert_resource(crate::config::UserConfig { master_volume: 0.0, ..default() })
            .insert_resource(State::new(GameState::Playing))
            .add_systems(Startup, bake_music).add_systems(Update, sequence_music);
        app.update();
        for battle in [true, false, true, false] {
            app.world_mut().resource_mut::<Time<Real>>().advance_by(Duration::from_millis(100));
            app.world_mut().resource_mut::<MusicState>().battle_until = if battle { 100.0 } else { 0.0 };
            app.update();
            let world = app.world_mut();
            for cue in [Cue::Settlement, Cue::Battle] {
                assert!(world.query::<&MusicPhrase>().iter(world).filter(|p| p.cue == cue).count() <= 1,
                    "returning to a fading cue duplicated playback");
            }
            for settings in world.query_filtered::<&PlaybackSettings, With<MusicPhrase>>().iter(world) {
                assert_eq!(settings.volume, Volume::Linear(0.0));
            }
        }
    }
}
