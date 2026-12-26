//! What lies and stands about the buildings of a town: a fire before the Keep,
//! washing by a house, stalls round the market. More of it as the town grows.

use std::collections::HashMap;
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::Deserialize;

use super::actors::catalogue::CATALOGUE;
use super::actors::scene::{ActorId, Side, StructureLook};

/// Extras of a building from here on are its town life.
pub const FIRST: ActorId = 16;
/// And there are no more of them than this.
pub const MOST: usize = 14;

#[derive(Deserialize)]
struct Told {
    piece: String,
    x: f32,
    z: f32,
    /// Degrees.
    turn: f32,
    homes: usize,
}

pub struct Piece {
    looks: [&'static str; 2],
    /// In the space its building was drawn in.
    at: Vec2,
    pub turn: f32,
    /// It is there once the town has so many houses.
    pub homes: usize,
}

impl Piece {
    pub fn look(&self, side: Side) -> &'static str {
        self.looks[side as usize]
    }

    /// Tiles from the middle of the building. It keeps its place along the walls
    /// and its distance from them, whatever size the building is on the ground.
    pub fn place(&self, about: StructureLook) -> Vec2 {
        let spec = CATALOGUE.structure(about);
        let (now, then) = (spec.size * 0.5, spec.size * 0.5 / spec.stretch());
        let along = |c: f32| c.signum() * if c.abs() > then { now + c.abs() - then } else { c.abs() * now / then };
        Vec2::new(along(self.at.x), along(self.at.y))
    }
}

static LIFE: LazyLock<HashMap<String, Vec<Piece>>> = LazyLock::new(|| {
    let path = crate::asset_root().join("models_v2/props/town_life.json");
    let read = std::fs::read(&path).map_err(|e| e.to_string());
    let told: HashMap<String, Vec<Told>> =
        read.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string())).unwrap_or_else(|problem| {
            error!("{}: {problem}", path.display());
            HashMap::new()
        });
    let mut names: HashMap<String, &'static str> = HashMap::new();
    let mut name = |piece: &str, side: Side| {
        let full = piece.replace("{side}", side.key());
        *names.entry(full.clone()).or_insert_with(|| full.leak())
    };
    let mut piece = |t: Told| Piece {
        looks: [Side::Ayyubid, Side::Crusader].map(|side| name(&t.piece, side)),
        at: Vec2::new(t.x, t.z),
        turn: t.turn.to_radians(),
        homes: t.homes,
    };
    told.into_iter().map(|(about, pieces)| (about, pieces.into_iter().map(&mut piece).collect())).collect()
});

/// What belongs about a building of this look, its front toward +z.
pub fn about(look: StructureLook, side: Side, id: u64) -> &'static [Piece] {
    let name = match look {
        StructureLook::LowKeep | StructureLook::Keep | StructureLook::HighKeep => "keep",
        // No two neighbours keep the same yard.
        StructureLook::House | StructureLook::TallHouse => ["house", "house_b", "house_c"][(id % 3) as usize],
        StructureLook::Market => "market",
        StructureLook::Shrine if side == Side::Ayyubid => "mosque_ayyubid",
        StructureLook::Shrine => "mosque_crusader",
        StructureLook::Farm => "farm",
        StructureLook::Bakery => "bakery",
        StructureLook::Mill => "mill",
        StructureLook::Store | StructureLook::LargeStore => "storehouse",
        StructureLook::Stable => "stable",
        StructureLook::Barracks | StructureLook::HallOfArms => "barracks",
        StructureLook::Smithy | StructureLook::LargeSmithy => "blacksmith",
        StructureLook::Camp => "camp",
        _ => return &[],
    };
    LIFE.get(name).map_or(&[], |pieces| &pieces[..pieces.len().min(MOST)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_was_put_before_a_building_ends_up_inside_it() {
        for look in [StructureLook::Keep, StructureLook::Barracks, StructureLook::Market, StructureLook::Shrine, StructureLook::House] {
            let half = CATALOGUE.structure(look).size * 0.5;
            for piece in about(look, Side::Crusader, 0) {
                let drawn = half / CATALOGUE.structure(look).stretch();
                let out = |at: Vec2, half: f32| at.abs().max_element() - half;
                let (was, is) = (out(piece.at, drawn), out(piece.place(look), half));
                assert!(was <= 0.0 || (was - is).abs() < 1e-3, "{look:?}: {} went from {was} to {is} tiles off", piece.looks[1]);
            }
        }
        let fire = &about(StructureLook::Keep, Side::Crusader, 0)[0];
        assert!(fire.place(StructureLook::Keep).y > CATALOGUE.structure(StructureLook::Keep).size * 0.5);
    }

    #[test]
    fn every_piece_has_its_model() {
        assert!(!LIFE.is_empty());
        for (about, pieces) in LIFE.iter() {
            assert!(pieces.len() <= MOST, "{about} has too many pieces");
            for (piece, side) in pieces.iter().flat_map(|p| [(p, Side::Ayyubid), (p, Side::Crusader)]) {
                // A mosque has no crusaders at prayer, nor a chapel any imams.
                if about.starts_with("mosque_") && !about.ends_with(side.key()) {
                    continue;
                }
                let file = crate::asset_root().join(format!("models_v2/props/{}.glb", piece.look(side)));
                assert!(file.is_file(), "{about}: no {}", file.display());
            }
        }
    }
}
