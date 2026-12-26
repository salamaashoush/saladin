//! The library file as data, and the questions the loaders ask it.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use bevy::prelude::*;
use saladin_sim::scale;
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

/// Tiles of a length the scale table names.
pub fn long(name: &str) -> f32 {
    scale::cm(name) as f32 / scale::cm("tile") as f32
}

/// Tiles that something of this real size is drawn at.
pub fn drawn(metres: f32) -> f32 {
    metres * 100.0 / scale::cm("tile") as f32
}

/// Tiles a grown man stands tall.
pub fn man() -> f32 {
    drawn(scale::cm("height") as f32 / 100.0)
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
    /// Real height of a beast where its neck leaves the shoulders.
    pub shoulder: Option<f32>,
    /// Real length of an engine or a hull, from end to end.
    pub long: Option<f32>,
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
    /// The kind of ground it stands on, as `scale.toml` names it.
    ground: Option<String>,
    /// Metres of front and depth, for what stands on no building plot.
    plot: Option<[f32; 2]>,
    /// Tiles along the front.
    #[serde(skip)]
    pub size: f32,
    /// Tiles from front to back, when that differs.
    #[serde(skip)]
    pub depth: Option<f32>,
    /// Tiles along the front of the model file, when it was made for a smaller
    /// plot and has to be stretched.
    pub authored: Option<f32>,
    /// Real height, for the law to draw it by.
    metres: f32,
    /// Real height of what rises over its roof, a palm or a crane.
    over: Option<f32>,
    /// Real height of the floor men stand on when they are on top.
    #[serde(default, rename = "deck")]
    deck_metres: f32,
    /// How far from the middle a man goes up there before the parapet stops him.
    #[serde(rename = "walk")]
    walk_metres: Option<f32>,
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
    /// Real height. The model is drawn at what the law makes of it, whatever
    /// size its file is.
    pub metres: Option<f32>,
    /// It covers its tile whatever its height, as a crop does.
    #[serde(default)]
    pub level: bool,
    /// The upright drum a pointer has to hit, in tiles; nothing can be picked
    /// that leaves these out. `tall` follows from `metres` where that is given.
    #[serde(default)]
    tall: f32,
    #[serde(default)]
    pub wide: f32,
}

impl PropSpec {
    pub fn tall(&self) -> f32 {
        self.metres.map_or(self.tall, drawn)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    /// How tall a man stands in the figure files.
    pub filed_man: f32,
    figures: BTreeMap<FigureLook, FigureSpec>,
    pub structures: BTreeMap<StructureLook, StructureSpec>,
    pub props: BTreeMap<String, PropSpec>,
}

pub static CATALOGUE: LazyLock<Catalogue> =
    LazyLock::new(|| Catalogue::read(include_str!("library.toml")).unwrap_or_else(|error| panic!("library.toml: {error}")));

pub fn sided(path: &str, side: Side) -> String {
    let priest = match side {
        Side::Ayyubid => "imam",
        Side::Crusader => "chaplain",
    };
    path.replace("{side}", side.key()).replace("{priest}", priest)
}

impl Catalogue {
    fn read(text: &str) -> Result<Catalogue, String> {
        let mut all: Catalogue = toml::from_str(text).map_err(|error| error.to_string())?;
        for (look, spec) in &mut all.structures {
            let (front, depth) = match (&spec.ground, spec.plot) {
                (Some(name), None) => {
                    let (front, depth) = scale::ground(name);
                    (front as f32, depth as f32)
                }
                (None, Some(plot)) => (drawn(plot[0]), drawn(plot[1])),
                _ => return Err(format!("{look:?} needs either `ground` or `plot`")),
            };
            (spec.size, spec.depth) = (front, (front != depth).then_some(depth));
        }
        Ok(all)
    }

    pub fn figures(&self) -> impl Iterator<Item = (FigureLook, &FigureSpec)> {
        self.figures.iter().map(|(look, spec)| (*look, spec))
    }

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
    /// Tiles from the ground to the top.
    pub fn height(&self) -> f32 {
        drawn(self.metres)
    }

    /// Tiles from the ground to the highest thing on it.
    pub fn crest(&self) -> f32 {
        drawn(self.over.unwrap_or(self.metres))
    }

    /// Tiles from the ground to the floor men stand on when they are on top.
    pub fn deck(&self) -> f32 {
        drawn(self.deck_metres)
    }

    /// Tiles from the middle to where a man's feet stop at the parapet.
    pub fn walk(&self) -> Option<f32> {
        self.walk_metres.map(drawn)
    }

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

    const FIGURES: [FigureLook; 31] = [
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
        FigureLook::Tunny,
        FigureLook::Carp,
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
        assert_eq!(CATALOGUE.structures.len(), 54);
    }
}
