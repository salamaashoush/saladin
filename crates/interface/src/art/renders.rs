//! Pictures of what stands in the world. The folder says what there is, so a
//! picture that is added to it is shown without a line of code: a kind of
//! building by its own name or the name its model goes by, then the faction or
//! `neutral`, as in `pitch_trench_ayyubid.png`.

use super::{mips, smooth};
use bevy::asset::io::AssetSourceId;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, Task, block_on, futures_lite::StreamExt, poll_once};
use saladin_sim::{BuildingKind, Faction, SiteKind};
use std::path::Path;
use std::sync::Mutex;

const FOLDER: &str = "models_v2/buildings";

#[derive(Resource)]
pub struct Renders {
    server: AssetServer,
    /// What the folder holds, without the ending.
    names: HashSet<String>,
    asked: Mutex<HashMap<String, Handle<Image>>>,
    listing: Option<Task<HashSet<String>>>,
}

/// The names its picture may go by, best first.
fn stems(kind: BuildingKind, faction: Faction) -> Vec<String> {
    let mut own = String::new();
    for c in format!("{kind:?}").chars() {
        if c.is_uppercase() && !own.is_empty() {
            own.push('_');
        }
        own.push(c.to_ascii_lowercase());
    }
    let model = match kind {
        // One piece of a line says little: its picture shows a run of it.
        BuildingKind::Wall | BuildingKind::Palisade => return vec![format!("{own}_run"), own],
        BuildingKind::Store => "storehouse",
        BuildingKind::Shrine => "mosque",
        BuildingKind::Fishery => "fishing_hut",
        BuildingKind::Smithy => "blacksmith",
        BuildingKind::Workshop => "siege_workshop",
        BuildingKind::Stair => "stair_low",
        BuildingKind::GreatWork if faction == Faction::Crusader => "cathedral",
        BuildingKind::GreatWork => "madrasa",
        _ => return vec![own],
    };
    vec![own, model.into()]
}

impl Renders {
    /// There is one of this name, for these people or for everybody.
    fn find(&self, stem: &str, faction: Faction) -> Option<Handle<Image>> {
        let whose = match faction {
            Faction::Ayyubid => "ayyubid",
            Faction::Crusader => "crusader",
        };
        let name = [whose, "neutral"].map(|w| format!("{stem}_{w}")).into_iter().find(|n| self.names.contains(n))?;
        let mut asked = self.asked.lock().expect("nobody panics while holding it");
        let load = || self.server.load(format!("{FOLDER}/{name}.png"));
        Some(asked.entry(name.clone()).or_insert_with(load).clone())
    }

    pub fn building(&self, kind: BuildingKind, faction: Faction) -> Option<Handle<Image>> {
        stems(kind, faction).iter().find_map(|s| self.find(s, faction))
    }

    /// As it stands at this level, where that has a picture of its own.
    pub fn stage(&self, kind: BuildingKind, faction: Faction, level: u8) -> Option<Handle<Image>> {
        let stems = stems(kind, faction);
        stems.iter().find_map(|s| self.find(&format!("{s}_stage{level}"), faction)).or_else(|| self.building(kind, faction))
    }

    /// The same while its timbers are going up.
    pub fn frame(&self, kind: BuildingKind, faction: Faction) -> Option<Handle<Image>> {
        stems(kind, faction).iter().find_map(|s| self.find(&format!("{s}_frame"), faction))
    }

    pub fn site(&self, kind: SiteKind) -> Option<Handle<Image>> {
        let stem = match kind {
            SiteKind::City => "sanctuary",
            SiteKind::Village => "village_a",
            SiteKind::Khan => "khan",
            SiteKind::Well => "well",
        };
        self.find(stem, Faction::Ayyubid)
    }
}

async fn list(server: AssetServer) -> HashSet<String> {
    let mut out = HashSet::default();
    let Ok(source) = server.get_source(AssetSourceId::Default) else { return out };
    match source.reader().read_directory(Path::new(FOLDER)).await {
        Ok(mut files) => {
            while let Some(path) = files.next().await {
                if path.extension().is_some_and(|e| e == "png")
                    && let Some(name) = path.file_stem().and_then(|s| s.to_str())
                {
                    out.insert(name.to_string());
                }
            }
        }
        Err(why) => warn!("no pictures of buildings: {why}"),
    }
    out
}

fn open(mut commands: Commands, server: Res<AssetServer>) {
    let listing = IoTaskPool::get().spawn(list(server.clone()));
    commands.insert_resource(Renders { server: server.clone(), names: default(), asked: default(), listing: Some(listing) });
}

fn listed(mut renders: ResMut<Renders>) {
    let r = renders.bypass_change_detection();
    let Some(names) = r.listing.as_mut().and_then(|t| block_on(poll_once(t))) else { return };
    r.listing = None;
    renders.names = names;
}

/// They arrive from disk without smaller copies of themselves.
fn finish(renders: Res<Renders>, mut arrived: MessageReader<AssetEvent<Image>>, mut images: ResMut<Assets<Image>>) {
    for event in arrived.read() {
        let AssetEvent::Added { id } = event else { continue };
        if renders.asked.lock().expect("nobody panics while holding it").values().any(|h| h.id() == *id)
            && let Some(mut image) = images.get_mut(*id)
        {
            image.sampler = smooth();
            mips::add_mips(&mut image);
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(PreStartup, open).add_systems(Update, (listed.before(crate::Draw), finish));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_looked_for_by_its_own_name_first() {
        let of = |kind| stems(kind, Faction::Crusader);
        assert_eq!(of(BuildingKind::PitchTrench), ["pitch_trench"]);
        assert_eq!(of(BuildingKind::Shrine), ["shrine", "mosque"]);
        assert_eq!(of(BuildingKind::GreatWork), ["great_work", "cathedral"]);
    }
}
