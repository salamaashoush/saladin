//! Where a building does best, for a player who names one and leaves the place
//! to his mason. Reads the match and never writes to it.

use super::hand::Hand;
use super::steward::{Ours, deposits, lots};
use super::study::Study;
use crate::*;
use saladin_sim::planner::town::Town;
use saladin_sim::{BuildingKind, Tile, placement};

/// Lots looked at when a place was named as well.
const NEAR: usize = 60;
/// Tiles round a named place that are tried when the town has no lot there.
const ROUND: i32 = 14;

pub struct Siting(Study);

impl Siting {
    pub fn survey(map: &Map) -> Siting {
        let mut study = Study::default();
        study.keep_up(map);
        Siting(study)
    }

    /// The best free lot, or the one nearest to `near`.
    pub fn lot(&self, world: &mut World, player: u64, kind: BuildingKind, near: Option<Tile>) -> Option<Tile> {
        let map = world.resource::<Map>().clone();
        let h = Hand::read(world, player);
        let deposits = deposits(world, &h);
        let ground = self.0.ground();
        let plot = Ours::new(world.resource::<Works>(), &ground, &h);
        let keep = Tile::under(h.seat);
        let door = h.keep.map_or(0, |k| k.1.facing);
        let mine = lots(&h);
        let town = Town {
            map: &map,
            ground: &ground,
            site: &plot,
            keep,
            front: door,
            door,
            ring: &[],
            wall: &[],
            gates: &[],
            mine: &mine,
            deposits: &deposits,
            outlying: false,
        };
        let Some(near) = near else { return town.lot(kind) };
        let far = |t: &Tile| (t.tx - near.tx).pow(2) + (t.ty - near.ty).pow(2);
        let close = town.lots(kind, NEAR).into_iter().map(|l| l.1).filter(|t| far(t) <= ROUND * ROUND);
        close.min_by_key(|t| (far(t), *t)).or_else(|| {
            let mut all: Vec<Tile> = (-ROUND..=ROUND).flat_map(|y| (-ROUND..=ROUND).map(move |x| near.step(x, y))).collect();
            all.sort_unstable_by_key(|t| (far(t), *t));
            all.into_iter().find(|&t| placement::check(&map, &plot, kind, t, 0).is_ok())
        })
    }
}
