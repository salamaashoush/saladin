//! Walking on, under and through what people built. Two layers share one grid:
//! the ground, and the walkway along the top of walls, joined only at a climb.

use crate::enums::u8_enum;
use crate::structures::{Footing, GateStance};

u8_enum!(Layer { Ground = 0, Walkway = 1 } default Ground);

/// A built tile as one side meets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Work {
    pub footing: Footing,
    /// The mover's own side built it.
    pub friendly: bool,
    /// Gates only: standing open at this moment.
    pub open: bool,
}

/// Whether a man may stand on this layer of a tile. `None` is bare ground.
pub fn may_stand(work: Option<Work>, layer: Layer, engine: bool) -> bool {
    match (layer, work.map(|w| w.footing)) {
        (Layer::Ground, None | Some(Footing::Open)) => true,
        (Layer::Ground, Some(Footing::Trench)) => !engine,
        (Layer::Ground, Some(Footing::Gate(_))) => work.is_some_and(|w| w.open),
        (Layer::Ground, Some(_)) => false,
        (Layer::Walkway, Some(Footing::Walkway(_) | Footing::Climb(_) | Footing::Gate(_))) => !engine,
        (Layer::Walkway, _) => false,
    }
}

/// Whether one step to a neighbouring tile is possible. Changing layer needs a
/// climb: from beside it on the ground up onto it, or down off it.
pub fn may_step(
    from: Option<Work>,
    from_layer: Layer,
    to: Option<Work>,
    to_layer: Layer,
    engine: bool,
) -> bool {
    if !may_stand(to, to_layer, engine) {
        return false;
    }
    let climb = |w: Option<Work>| {
        w.is_some_and(|w| matches!(w.footing, Footing::Climb(_) | Footing::Gate(_)))
    };
    match (from_layer, to_layer) {
        (Layer::Ground, Layer::Ground) | (Layer::Walkway, Layer::Walkway) => true,
        (Layer::Ground, Layer::Walkway) => climb(to),
        (Layer::Walkway, Layer::Ground) => climb(from),
    }
}

/// An automatic gate stands open while friends are near and no enemy is.
pub fn gate_open(stance: GateStance, friend_near: bool, enemy_near: bool) -> bool {
    match stance {
        GateStance::Open => true,
        GateStance::Shut => false,
        GateStance::Auto => friend_near && !enemy_near,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(footing: Footing) -> Option<Work> {
        Some(Work { footing, friendly: true, open: false })
    }

    #[test]
    fn a_wall_is_entered_only_by_a_climb() {
        let (wall, stair) = (work(Footing::Walkway(1)), work(Footing::Climb(1)));
        let (g, w) = (Layer::Ground, Layer::Walkway);
        assert!(!may_step(None, g, wall, g, false), "through the wall");
        assert!(!may_step(None, g, wall, w, false), "straight up its face");
        assert!(may_step(None, g, stair, w, false));
        assert!(may_step(stair, w, wall, w, false));
        assert!(!may_step(wall, w, None, g, false), "off the top");
        assert!(may_step(stair, w, None, g, false));
    }

    #[test]
    fn a_ditch_stops_engines_and_a_shut_gate_stops_everyone() {
        let g = Layer::Ground;
        assert!(may_stand(work(Footing::Trench), g, false));
        assert!(!may_stand(work(Footing::Trench), g, true));
        let gate = |open| Some(Work { footing: Footing::Gate(1), friendly: true, open });
        assert!(may_stand(gate(true), g, true) && !may_stand(gate(false), g, false));
        assert!(!gate_open(GateStance::Auto, true, true), "an automatic gate opened on an enemy");
    }
}
