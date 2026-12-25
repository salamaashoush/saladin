//! The lie of the land, shared by every bot. It follows from the map alone, so
//! it is never saved: a loaded match works it out again and gets the same.

use crate::Map;
use bevy_ecs::prelude::*;
use saladin_sim::V2;
use saladin_sim::planner::Ground;
use saladin_sim::planner::ground::Scratch;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Distance fields kept for passing places beside those of seats and sites.
const FIELDS: usize = 64;

#[derive(Resource, Default)]
pub struct Study {
    of: Option<Map>,
    pub ground: Option<Arc<Ground>>,
    /// By cell, and whether it belongs to a place that never moves.
    fields: BTreeMap<(usize, bool), (bool, Arc<Vec<u16>>)>,
    /// Seats and sites whose distances have been measured already.
    ready: usize,
    pub scratch: Scratch,
}

impl Study {
    /// Survey the land at the start, and then one place each tick, so that the
    /// first plan finds everything measured.
    pub fn keep_up(&mut self, map: &Map) {
        if !self.of.as_ref().is_some_and(|m| Arc::ptr_eq(&m.0, &map.0)) {
            *self = Study { of: Some(map.clone()), ground: Some(Arc::new(Ground::lay(map))), ..Study::default() };
            return;
        }
        let sites = map.plan().sites.iter().map(|s| s.at);
        if let Some(t) = map.seats().iter().map(|s| s.keep).chain(sites).nth(self.ready) {
            self.ready += 1;
            let g = self.ground();
            for by_sea in [false, true].into_iter().filter(|&s| g.parted || !s) {
                self.field(t.centre(), by_sea);
                self.fields.entry((g.cell(t.centre()), by_sea)).and_modify(|f| f.0 = true);
            }
        }
    }

    pub fn ground(&self) -> Arc<Ground> {
        self.ground.clone().expect("surveyed before anybody thinks")
    }

    /// Walking distance from a place to everywhere, over water as well for those who
    /// have ships.
    pub fn field(&mut self, at: V2, by_sea: bool) -> Arc<Vec<u16>> {
        let g = self.ground();
        let by_sea = by_sea && g.parted;
        let c = (g.cell(at), by_sea);
        if let Some(f) = self.fields.get(&c) {
            return f.1.clone();
        }
        let mut out = Vec::new();
        g.measure(&[at], None, by_sea, |_| 0, &mut out, &mut self.scratch);
        if self.fields.len() >= FIELDS {
            self.fields.retain(|_, f| f.0);
        }
        let out = Arc::new(out);
        self.fields.insert(c, (false, out.clone()));
        out
    }

    /// Distances from a passing place, with a price on ground to be kept clear
    /// of, as far as `goal` when only that matters.
    pub fn measure(&mut self, from: V2, goal: Option<V2>, by_sea: bool, toll: impl Fn(usize) -> u32) -> Vec<u16> {
        let g = self.ground();
        let mut out = Vec::new();
        g.measure(&[from], goal, by_sea, toll, &mut out, &mut self.scratch);
        out
    }

    pub fn sail(&mut self, from: &[V2]) -> Vec<u16> {
        let g = self.ground();
        let mut out = Vec::new();
        g.sail(from, &mut out, &mut self.scratch);
        out
    }
}
