//! The library file as data, and the questions the loaders ask it.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::Deserialize;

use super::clips::Motion;
use super::scene::{FigureLook, Side, StructureLook};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kit {
    #[default]
    None,
    /// Tools in the hand and goods on the shoulder.
    Worker,
    /// What the right hand holds is the company's banner.
    Standard,
}

fn one() -> u8 {
    1
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FigureSpec {
    files: Vec<String>,
    #[serde(default = "one")]
    variants: u8,
    #[serde(default)]
    pub join: Vec<String>,
    pub motion: Motion,
    /// Share of the owner's colour in cloth.
    #[serde(default)]
    pub tunic: f32,
    /// The same for a horse's trappings.
    #[serde(default)]
    pub caparison: f32,
    #[serde(default)]
    pub kit: Kit,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructureSpec {
    pub file: String,
    /// The piece whose frame and ruin it shares, when it has none of its own.
    pub ruin: Option<String>,
    /// Drawn from the centre toward each linked neighbour.
    pub arm: Option<String>,
    /// Suffix of the walkway tile set, for walls that have one.
    pub tiles: Option<String>,
    /// Tiles along the front.
    pub size: f32,
    /// Tiles from front to back, when that differs.
    pub depth: Option<f32>,
    /// Tiles along the front of the model file, when it was made for a smaller
    /// plot and has to be stretched.
    pub authored: Option<f32>,
    pub height: f32,
    /// Height men stand at when they are on top.
    #[serde(default)]
    pub deck: f32,
    /// Chimney output while it works.
    #[serde(default)]
    pub smoke: f32,
    /// Turns per second of its rotor while it works.
    #[serde(default)]
    pub turn: f32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropSpec {
    /// Made by `scripts/art`, rather than the older baker.
    #[serde(default)]
    pub sculpted: bool,
    /// How many things of a prop's usual size stand in this one, for the detail
    /// it is worth from afar.
    #[serde(default)]
    pub several: usize,
    #[serde(default)]
    pub sway: f32,
    /// The upright drum a pointer has to hit, in tiles; nothing can be picked
    /// that leaves these out.
    #[serde(default)]
    pub tall: f32,
    #[serde(default)]
    pub wide: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    figures: BTreeMap<FigureLook, FigureSpec>,
    pub structures: BTreeMap<StructureLook, StructureSpec>,
    pub props: BTreeMap<String, PropSpec>,
}

pub static CATALOGUE: LazyLock<Catalogue> =
    LazyLock::new(|| toml::from_str(include_str!("library.toml")).unwrap_or_else(|error| panic!("library.toml: {error}")));

pub fn sided(path: &str, side: Side) -> String {
    let priest = match side {
        Side::Ayyubid => "imam",
        Side::Crusader => "chaplain",
    };
    path.replace("{side}", side.key()).replace("{priest}", priest)
}

impl Catalogue {
    pub fn figure(&self, look: FigureLook) -> &FigureSpec {
        &self.figures[&look]
    }

    pub fn structure(&self, look: StructureLook) -> &StructureSpec {
        &self.structures[&look]
    }

    pub fn prop(&self, name: &str) -> PropSpec {
        self.props.get(name).copied().unwrap_or_default()
    }

    /// Where the model of a prop lies. What makes a town look lived in is not in
    /// the table, for it neither sways nor can be picked.
    pub fn prop_file(&self, name: &str) -> String {
        let folder = if self.props.get(name).is_some_and(|spec| !spec.sculpted) { "models" } else { "models_v2" };
        format!("{folder}/props/{name}")
    }
}

impl StructureSpec {
    pub fn stretch(&self) -> f32 {
        self.authored.map_or(1.0, |authored| self.size / authored)
    }

    pub fn half(&self) -> Vec2 {
        Vec2::new(self.size, self.depth.unwrap_or(self.size)) * 0.5
    }
}

impl FigureSpec {
    /// How many different people wear this look.
    pub fn many(&self) -> u8 {
        self.files.len() as u8 * self.variants
    }

    pub fn file(&self, side: Side, which: u8) -> String {
        let path = &self.files[usize::from(which / self.variants)];
        sided(path, side).replace('#', &(which % self.variants + 1).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIGURES: [FigureLook; 29] = [
        FigureLook::Settler,
        FigureLook::Levy,
        FigureLook::Sergeant,
        FigureLook::SpearGuard,
        FigureLook::Archer,
        FigureLook::Crossbowman,
        FigureLook::Naffatun,
        FigureLook::Priest,
        FigureLook::Captain,
        FigureLook::Bearer,
        FigureLook::Commander,
        FigureLook::Knight,
        FigureLook::Turcopole,
        FigureLook::Turkmen,
        FigureLook::Mamluk,
        FigureLook::Ram,
        FigureLook::Mangonel,
        FigureLook::Trebuchet,
        FigureLook::Camel,
        FigureLook::Ox,
        FigureLook::Cart,
        FigureLook::Barge,
        FigureLook::Galley,
        FigureLook::RoundShip,
        FigureLook::FireGalley,
        FigureLook::Skiff,
        FigureLook::Deer,
        FigureLook::Boar,
        FigureLook::Gull,
    ];

    #[test]
    fn every_look_has_an_entry_and_every_figure_a_file() {
        let root = crate::asset_root();
        for look in FIGURES {
            let spec = CATALOGUE.figure(look);
            for side in [Side::Ayyubid, Side::Crusader] {
                let files = (0..spec.many()).map(|which| spec.file(side, which)).chain(spec.join.clone());
                for file in files {
                    assert!(root.join(format!("{file}.glb")).is_file(), "{look:?} has no {file}");
                }
            }
        }
        for name in CATALOGUE.props.keys() {
            assert!(root.join(format!("{}.glb", CATALOGUE.prop_file(name))).is_file(), "no {name}");
        }
        assert_eq!(CATALOGUE.figures.len(), FIGURES.len());
        assert_eq!(CATALOGUE.structures.len(), 51);
    }
}
