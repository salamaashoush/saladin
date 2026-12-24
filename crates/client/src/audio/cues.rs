//! The small sounds of the panels: wood, vellum, wax, coin, bells and horns.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;
use saladin_interface::state::Cue;

use super::synth::*;

#[derive(Resource)]
pub struct Cues(HashMap<Cue, Handle<AudioSource>>);

const ALL: [Cue; 13] = [
    Cue::Hover, Cue::Press, Cue::Refuse, Cue::Unroll, Cue::Fold, Cue::Seal, Cue::Alarm, Cue::Tidings, Cue::Grave,
    Cue::Coin, Cue::Summons, Cue::Won, Cue::Lost,
];

/// A struck block of wood: a few stiff modes that die at once.
fn wood(pitch: f32, seconds: f32) -> Vec<f32> {
    render(seconds, |t| {
        let modes: [(f32, f32, f32); 3] = [(1.0, 1.0, 60.0), (2.76, 0.5, 95.0), (5.4, 0.22, 160.0)];
        modes.iter().map(|(ratio, loud, dies)| (TAU * pitch * ratio * t).sin() * loud * (-dies * t).exp()).sum()
    })
}

/// A cast bell, with the minor third that tells it from a chime.
fn bell(pitch: f32, seconds: f32) -> Vec<f32> {
    render(seconds, |t| {
        let partials: [(f32, f32, f32); 7] = [(0.5, 0.5, 0.9), (1.0, 1.0, 1.3), (1.19, 0.55, 1.8), (1.5, 0.3, 2.4), (2.0, 0.45, 2.8), (2.74, 0.2, 4.5), (4.1, 0.1, 7.0)];
        let ring: f32 = partials.iter().map(|(ratio, loud, dies)| (TAU * pitch * ratio * t).sin() * loud * (-dies * t).exp()).sum();
        ring * (t * 400.0).min(1.0)
    })
}

/// A horn: the harmonics open as the breath swells.
fn horn(notes: &[(f32, f32, f32)]) -> Vec<f32> {
    let mut out = Vec::new();
    for &(at, pitch, seconds) in notes {
        let note = render(seconds, |t| {
            let breath = adsr(t, seconds, 0.07, 0.1, 0.82, 0.16);
            let pitch = pitch * (1.0 + 0.004 * (TAU * 5.2 * t).sin() * (t * 2.0).min(1.0));
            (1..=9).map(|n| {
                let n = n as f32;
                (TAU * pitch * n * t).sin() * breath.powf(0.6 + n * 0.28) / n.powf(0.9)
            }).sum::<f32>() * breath
        });
        mix(&mut out, &note, at, 1.0);
    }
    echo(&mut out, 0.13, 0.28, 3);
    out
}

fn drum(pitch: f32, seconds: f32, rng: &mut Rng32) -> Vec<f32> {
    let mut out = render(seconds, |t| (TAU * (pitch * t + 1.6 * (1.0 - (-28.0 * t).exp()))).sin() * (-5.5 * t).exp());
    let mut skin = noise(0.05, rng);
    lowpass(&mut skin, 900.0);
    skin.iter_mut().enumerate().for_each(|(i, s)| *s *= (-70.0 * i as f32 / SRF).exp());
    mix(&mut out, &skin, 0.0, 0.8);
    out
}

/// Vellum: grains of brushed noise that thicken and thin out again.
fn vellum(seconds: f32, low: f32, high: f32, rng: &mut Rng32) -> Vec<f32> {
    let mut out = vec![0.0; samples(seconds)];
    for i in 0..22 {
        let share = i as f32 / 22.0;
        let mut grain = noise(rng.range(0.02, 0.05), rng);
        bandpass(&mut grain, low + (high - low) * share + rng.range(-300.0, 300.0), 1.4);
        let long = grain.len() as f32;
        grain.iter_mut().enumerate().for_each(|(k, s)| *s *= (std::f32::consts::PI * k as f32 / long).sin());
        mix(&mut out, &grain, share * (seconds - 0.05), rng.range(0.4, 1.0) * (std::f32::consts::PI * (share * 0.9 + 0.05)).sin());
    }
    out
}

fn coin(rng: &mut Rng32) -> Vec<f32> {
    let mut out = Vec::new();
    for at in [0.0, 0.055, 0.10, 0.17] {
        let pitch = rng.range(3100.0, 4300.0);
        let ring = render(0.16, |t| {
            [(1.0, 1.0), (1.47, 0.6), (2.09, 0.35)].iter().map(|(r, l)| (TAU * pitch * r * t).sin() * l).sum::<f32>() * (-34.0 * t).exp()
        });
        mix(&mut out, &ring, at, rng.range(0.5, 1.0));
    }
    out
}

fn sound(cue: Cue) -> Vec<f32> {
    let mut rng = Rng32::new(0x51ad + cue as u32);
    let (mut out, peak) = match cue {
        Cue::Hover => (wood(880.0, 0.05), 0.07),
        Cue::Press => {
            let mut out = wood(410.0, 0.09);
            mix(&mut out, &wood(620.0, 0.06), 0.028, 0.6);
            (out, 0.32)
        }
        Cue::Refuse => {
            let mut out = wood(150.0, 0.16);
            mix(&mut out, &wood(132.0, 0.16), 0.09, 0.8);
            lowpass(&mut out, 700.0);
            (out, 0.42)
        }
        Cue::Unroll => (vellum(0.34, 1500.0, 3600.0, &mut rng), 0.24),
        Cue::Fold => (vellum(0.24, 3200.0, 1300.0, &mut rng), 0.20),
        Cue::Seal => {
            let mut out = drum(92.0, 0.6, &mut rng);
            mix(&mut out, &vellum(0.12, 900.0, 500.0, &mut rng), 0.02, 0.7);
            (out, 0.45)
        }
        Cue::Alarm => (horn(&[(0.0, 233.1, 0.30), (0.32, 311.1, 0.75)]), 0.55),
        Cue::Tidings => (bell(784.0, 1.6), 0.26),
        Cue::Grave => {
            let mut out = bell(293.7, 3.4);
            mix(&mut out, &bell(293.7, 3.4), 0.85, 0.9);
            mix(&mut out, &bell(220.0, 4.0), 1.7, 1.0);
            (out, 0.5)
        }
        Cue::Coin => (coin(&mut rng), 0.24),
        Cue::Summons => (drum(58.0, 1.1, &mut rng), 0.6),
        Cue::Won => (horn(&[(0.0, 233.1, 0.28), (0.28, 293.7, 0.28), (0.56, 349.2, 0.30), (0.88, 466.2, 1.5)]), 0.6),
        Cue::Lost => {
            let mut out = horn(&[(0.0, 233.1, 0.6), (0.62, 207.7, 0.6), (1.24, 174.6, 1.8)]);
            mix(&mut out, &drum(52.0, 1.4, &mut rng), 1.3, 0.8);
            (out, 0.5)
        }
    };
    finalize(&mut out, peak);
    out
}

pub fn bake_cues(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    commands.insert_resource(Cues(ALL.map(|cue| (cue, sources.add(AudioSource { bytes: to_wav(&sound(cue)).into() }))).into()));
}

/// Each sound once a frame, however many panels asked for it.
pub fn play_cues(mut commands: Commands, mut asked: MessageReader<Cue>, cues: Option<Res<Cues>>, volumes: super::Volumes) {
    let Some(cues) = cues else { return };
    let mut wanted: Vec<Cue> = Vec::new();
    for cue in asked.read() {
        if !wanted.contains(cue) {
            wanted.push(*cue);
        }
    }
    let loud = volumes.effects();
    if loud <= 0.0 {
        return;
    }
    for cue in wanted {
        let Some(sound) = cues.0.get(&cue) else { continue };
        commands.spawn((AudioPlayer(sound.clone()), PlaybackSettings { volume: Volume::Linear(loud), ..PlaybackSettings::DESPAWN }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cue_makes_a_sound_that_starts_and_ends_without_a_click() {
        for cue in ALL {
            let wave = sound(cue);
            let peak = wave.iter().fold(0.0f32, |most, s| most.max(s.abs()));
            assert!(wave.iter().all(|s| s.is_finite()) && (0.04..0.75).contains(&peak), "{cue:?} peaks at {peak}");
            assert!(wave.last().unwrap().abs() < peak * 0.12, "{cue:?} is cut off at {}", wave.last().unwrap());
            assert!(wave.len() < samples(6.5), "{cue:?} is too long");
        }
    }
}
