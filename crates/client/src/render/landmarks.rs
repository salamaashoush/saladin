//! What stands on a contested place, and how it shows who holds it.

use std::sync::LazyLock;

use bevy::prelude::*;
use saladin_sim::SiteKind;
use serde::Deserialize;

use super::actors::figures::seed;
use super::actors::scene::StructureLook;

/// One model of a landmark, by its place from the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub look: StructureLook,
    pub at: Vec2,
    pub yaw: f32,
}

static HOLY_CITY: LazyLock<Vec<Part>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct Row {
        piece: String,
        x: f32,
        z: f32,
        turn: f32,
    }
    let path = crate::asset_root().join("models_v2/buildings/holy_city.json");
    let read = || -> Result<Vec<Part>, String> {
        let rows: Vec<Row> = serde_json::from_slice(&std::fs::read(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        rows.into_iter()
            .map(|row| {
                let look = row.piece.trim_end_matches("_neutral");
                let look = serde_json::from_value(look.into()).map_err(|e| e.to_string())?;
                Ok(Part { look, at: Vec2::new(row.x, row.z), yaw: row.turn.to_radians() })
            })
            .collect()
    };
    read().unwrap_or_else(|problem| {
        error!("{}: {problem}", path.display());
        Vec::new()
    })
});

/// Tiles from the middle that nothing may grow on.
pub fn clearing(kind: SiteKind) -> i32 {
    match kind {
        SiteKind::City => 7,
        SiteKind::Village | SiteKind::Khan => 3,
        SiteKind::Well => 2,
    }
}

/// The models of a place. One that somebody holds has a guard post beside it.
pub fn parts(kind: SiteKind, id: u64, held: bool) -> Vec<Part> {
    use StructureLook as L;
    let pick = |of: &[StructureLook]| of[(seed(id, 71) * of.len() as f32) as usize % of.len()];
    let quarter = (seed(id, 72) * 4.0).floor() * std::f32::consts::FRAC_PI_2;
    let middle = |look, yaw| vec![Part { look, at: Vec2::ZERO, yaw }];
    let (mut out, post) = match kind {
        SiteKind::City => return HOLY_CITY.clone(),
        SiteKind::Village => (middle(pick(&[L::VillageA, L::VillageB, L::VillageC]), quarter), Vec2::new(2.5, 1.6)),
        SiteKind::Well => (middle(pick(&[L::Waterhole, L::Spring]), quarter), Vec2::new(1.9, 1.0)),
        SiteKind::Khan => (middle(L::Khan, 0.0), Vec2::new(2.9, 1.4)),
    };
    if held {
        out.push(Part { look: L::Post, at: post, yaw: 0.0 });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_holy_city_is_a_ring_round_its_sanctuary() {
        let city = parts(SiteKind::City, 9, false);
        let count = |look| city.iter().filter(|part| part.look == look).count();
        assert_eq!((count(StructureLook::Sanctuary), count(StructureLook::CityGate), count(StructureLook::CityTower)), (1, 4, 8));
        assert!(city.iter().all(|part| part.at.length() < clearing(SiteKind::City) as f32));
        assert!(city.len() < 32, "each part needs an id of its own");
    }

    #[test]
    fn a_guard_post_goes_up_when_a_place_is_taken() {
        for kind in [SiteKind::Village, SiteKind::Well, SiteKind::Khan] {
            let (free, held) = (parts(kind, 4, false), parts(kind, 4, true));
            assert_eq!(free[..], held[..1]);
            assert_eq!(held[1].look, StructureLook::Post);
        }
    }
}
