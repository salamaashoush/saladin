//! The recordings, as `scripts/prepare_audio.py` lays them out: `takes` holds
//! single blows as `name-0.ogg`, `name-1.ogg` and on, `voices` the
//! spoken lines numbered likewise, `beds` what loops, and `score` the music.

use std::collections::HashMap;
use std::path::Path;

use bevy::audio::AudioSource;
use bevy::prelude::*;

use super::synth::{Rng32, to_wav};

#[derive(Resource, Default)]
pub struct Bank {
    takes: HashMap<String, Vec<Handle<AudioSource>>>,
    lines: HashMap<String, Vec<Handle<AudioSource>>>,
    beds: HashMap<String, Handle<AudioSource>>,
    score: HashMap<String, Handle<AudioSource>>,
}

/// The takes in a list of file names, each with how many it has. They have to be
/// numbered without a gap.
fn tally(files: impl Iterator<Item = String>) -> HashMap<String, usize> {
    let mut found: HashMap<String, usize> = HashMap::new();
    for file in files {
        if let Some((name, number)) = file.strip_suffix(".ogg").and_then(|f| f.rsplit_once('-'))
            && number.parse::<usize>().is_ok()
        {
            *found.entry(name.into()).or_default() += 1;
        }
    }
    found
}

fn files(folder: &Path) -> impl Iterator<Item = String> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|f| f.file_name().into_string().ok())
}

impl Bank {
    fn read(root: &Path, mut open: impl FnMut(String) -> Handle<AudioSource>) -> Self {
        let mut bank = Self::default();
        for (folder, into) in [("takes", &mut bank.takes), ("voices", &mut bank.lines)] {
            for (name, count) in tally(files(&root.join(folder))) {
                let takes = (0..count).map(|n| open(format!("audio/{folder}/{name}-{n}.ogg"))).collect();
                into.insert(name, takes);
            }
        }
        for (folder, into) in [("beds", &mut bank.beds), ("score", &mut bank.score)] {
            for file in files(&root.join(folder)) {
                if let Some(name) = file.strip_suffix(".ogg") {
                    into.insert(name.into(), open(format!("audio/{folder}/{file}")));
                }
            }
        }
        bank
    }

    #[cfg(test)]
    pub fn of(takes: &[&str], beds: &[&str], score: &[&str]) -> Self {
        let one = |names: &[&str]| names.iter().map(|n| (n.to_string(), Handle::default())).collect();
        Self {
            takes: takes.iter().map(|n| (n.to_string(), vec![Handle::default(); 3])).collect(),
            beds: one(beds),
            score: one(score),
            ..default()
        }
    }

    pub fn takes(&self, name: &str) -> &[Handle<AudioSource>] {
        self.takes.get(name).map_or(&[], Vec::as_slice)
    }

    /// The takes of a spoken line.
    pub fn lines(&self, name: &str) -> &[Handle<AudioSource>] {
        self.lines.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn bed(&self, name: &str) -> Option<&Handle<AudioSource>> {
        self.beds.get(name)
    }

    pub fn piece(&self, name: &str) -> Option<&Handle<AudioSource>> {
        self.score.get(name)
    }
}

pub fn open_bank(mut commands: Commands, server: Res<AssetServer>, mut sources: ResMut<Assets<AudioSource>>) {
    let root = crate::asset_root().join("audio");
    let mut bank = Bank::read(&root, |path| server.load(path));
    if bank.takes.is_empty() {
        warn!("no recordings under {}: run scripts/prepare_audio.py", root.display());
    }
    if bank.lines.is_empty() {
        warn!("nobody has a voice under {}: run scripts/bake_voices.py", root.display());
    }
    let mut rng = Rng32::new(0xBEEF);
    let swishes = (0..4).map(|_| sources.add(AudioSource { bytes: to_wav(&super::sfx::reap(&mut rng)).into() }));
    bank.takes.insert("reap".into(), swishes.collect());
    commands.insert_resource(bank);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_are_told_apart_from_whatever_else_lies_there() {
        let files = ["bow-0.ogg", "bow-1.ogg", "war-cry-0.ogg", "notes.txt", "bow-x.ogg", "bow-2.wav"];
        let found = tally(files.into_iter().map(String::from));
        assert_eq!(found, HashMap::from([("bow".to_string(), 2), ("war-cry".to_string(), 1)]));
    }

    /// Runs only where the recordings have been made, since they are not kept
    /// with the source.
    #[test]
    fn everything_that_is_asked_for_has_been_recorded() {
        let root = crate::asset_root().join("audio");
        if !root.join("takes").exists() {
            return;
        }
        let mut opened = Vec::new();
        let bank = Bank::read(&root, |path| {
            opened.push(path);
            Handle::default()
        });
        for path in opened {
            use bevy::audio::Decodable;
            let bytes = std::fs::read(crate::asset_root().join(&path)).unwrap();
            let heard = AudioSource { bytes: bytes.into() }.decoder().take(4000).count();
            assert_eq!(heard, 4000, "{path} cannot be played");
        }
        for name in super::super::sfx::TAKES.iter().filter(|n| **n != "reap") {
            assert!(!bank.takes(name).is_empty(), "no takes of {name}");
        }
        for name in super::super::beds::NAMES {
            assert!(bank.bed(name).is_some(), "no bed of {name}");
        }
        for name in super::super::music::pieces() {
            assert!(bank.piece(name).is_some(), "nobody has played {name}");
        }
        if root.join("voices").exists() {
            let dumb: Vec<String> = super::super::voice::script().into_iter().filter(|l| bank.lines(l).is_empty()).collect();
            assert!(dumb.is_empty(), "nobody has spoken {dumb:?}");
        }
    }
}
