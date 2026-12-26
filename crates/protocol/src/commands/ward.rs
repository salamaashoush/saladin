//! Room to stand in among walls. Whoever is ordered into a castle stands in it:
//! places are found by walking from the ordered point, and neither a gate, open or
//! shut, nor a heap of stones where a wall came down leads out of the yard.

use super::*;
use saladin_sim::battle_line::{Muster, Station, pitch, slot_at};
use saladin_sim::companies::company_def;
use saladin_sim::structures::joins_walls;
use saladin_sim::{BuildState, BuildingKind, Domain, Fx, Layer, Shape, Task, Tile, dist2, fx};

/// Tiles looked round about beyond the outermost place asked for.
const MARGIN: i32 = 4;
const WIDEST: i32 = 30;
/// Men of two companies stand no closer than this share of the room they have in
/// their own ranks.
const ELBOWS: Fx = fx!("0.8");
/// Tiles between companies sent at one stretch of wall.
const ABREAST: i32 = 5;

fn bars(kind: BuildingKind) -> bool {
    joins_walls(kind) || matches!(kind, BuildingKind::Wall | BuildingKind::Palisade)
}

pub(super) struct Ward {
    corner: Tile,
    side: i32,
    /// Steps from the ordered point, or none where one does not get to.
    steps: Vec<Option<u16>>,
    /// Tiles in the order they were come upon.
    tiles: Vec<Tile>,
    /// Where men stand already, and the room each has to himself.
    taken: Vec<(V2, Fx)>,
}

impl Ward {
    /// The ground round `at` as walls and gates now shut it in, or nothing where
    /// there are none about.
    pub fn round(world: &World, team: u8, at: V2, places: &[Station]) -> Option<Ward> {
        let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
        let middle = Tile::under(at);
        let far = |s: &Station| (s.at.x - at.x).abs().max((s.at.y - at.y).abs()).to_num::<i32>();
        let half = (places.iter().map(far).max()? + MARGIN).min(WIDEST);
        let side = 2 * half + 1;
        let corner = middle.step(-half, -half);
        let built = |t: Tile| works.cell(t).filter(|c| bars(c.kind) && c.state != BuildState::Rising);
        if !(0..side * side).any(|i| built(corner.step(i % side, i / side)).is_some()) {
            return None;
        }
        let open = |t: Tile| {
            map.contains(t) && map.point_clear(Domain::Land, t.centre()) && works.may_stand(team, t, Layer::Ground, false)
        };
        let door = |t: Tile| built(t).is_some_and(|c| c.kind == BuildingKind::Gatehouse || c.state == BuildState::Rubble);
        let from = (0..side * side)
            .map(|i| corner.step(i % side, i / side))
            .filter(|&t| open(t))
            .min_by_key(|&t| (door(t) && t != middle, dist2(t.centre(), at), t))?;
        let mut ward = Ward {
            corner,
            side,
            steps: vec![None; (side * side) as usize],
            tiles: vec![from],
            taken: Vec::new(),
        };
        let start = ward.index(from)?;
        ward.steps[start] = Some(0);
        let mut next = 0;
        while let Some(&t) = ward.tiles.get(next) {
            next += 1;
            let gone = ward.steps[ward.index(t)?]?;
            for (x, y) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
                let to = t.step(x, y);
                let Some(i) = ward.index(to) else { continue };
                if ward.steps[i].is_none() && open(to) && !door(to) {
                    ward.steps[i] = Some(gone + 1);
                    ward.tiles.push(to);
                }
            }
        }
        Some(ward)
    }

    fn index(&self, t: Tile) -> Option<usize> {
        let (x, y) = (t.tx - self.corner.tx, t.ty - self.corner.ty);
        ((0..self.side).contains(&x) && (0..self.side).contains(&y)).then_some((y * self.side + x) as usize)
    }

    /// Whether one gets there without a long way round.
    fn holds(&self, p: V2) -> bool {
        let t = Tile::under(p);
        let from = self.tiles[0];
        let straight = (t.tx - from.tx).abs() + (t.ty - from.ty).abs();
        self.index(t).and_then(|i| self.steps[i]).is_some_and(|n| i32::from(n) <= 2 * straight + 6)
    }

    fn men(m: &Muster, s: &Station, shape: Shape) -> impl Iterator<Item = V2> + use<> {
        let (at, facing, files, n, wide) = (s.at, s.facing, s.files, m.men, pitch(m.kind));
        (0..n).map(move |slot| slot_at(at, facing, shape, slot, n, files, wide))
    }

    /// Those who are here already keep their places.
    pub fn settle(&mut self, posted: &[(Muster, Station, Shape)]) {
        for (m, s, shape) in posted.iter().filter(|p| company_def(p.0.kind).domain == Domain::Land) {
            self.taken.extend(Ward::men(m, s, *shape).map(|p| (p, pitch(m.kind))));
        }
    }

    /// Men of this company who would find no room there.
    fn crowded(&self, m: &Muster, s: &Station, shape: Shape) -> usize {
        let own = pitch(m.kind);
        let near = |(o, room): (V2, Fx), p: V2| {
            let apart = (own + room) / 2 * ELBOWS;
            dist2(o, p) < apart * apart
        };
        Ward::men(m, s, shape)
            .filter(|&p| !self.holds(p) || self.taken.iter().any(|&o| near(o, p)))
            .count()
    }

    /// The place nearest to the one meant where a company has room, narrower and
    /// deeper if need be, and else the one with most room.
    pub fn place(&mut self, m: &Muster, meant: Station, shape: Shape) -> Station {
        let narrow = (meant.files / 2).max(2).min(meant.files);
        let mut best = (if self.holds(meant.at) { self.crowded(m, &meant, shape) } else { usize::MAX }, meant);
        if best.0 > 0 {
            let mut near: Vec<(Fx, Tile)> =
                self.tiles.iter().map(|t| (dist2(t.centre(), meant.at), *t)).filter(|(_, t)| self.holds(t.centre())).collect();
            near.sort_unstable();
            'search: for files in [meant.files, narrow] {
                for (_, t) in &near {
                    let s = Station { at: t.centre(), files, ..meant };
                    let out = self.crowded(m, &s, shape);
                    if out < best.0 {
                        best = (out, s);
                    }
                    if out == 0 {
                        break 'search;
                    }
                }
            }
        }
        self.taken.extend(Ward::men(m, &best.1, shape).map(|p| (p, pitch(m.kind))));
        best.1
    }
}

/// Pieces of one wall for so many companies, nearest to `first` before others and
/// far enough apart that nobody climbs on his neighbour's shoulders. Stretches
/// that others of the player's companies were sent to before are left to them.
pub(super) fn stretches(world: &World, player: u64, first: u64, muster: &[Muster]) -> Vec<Tile> {
    let many = muster.len();
    let works = world.resource::<Works>();
    let Some(b) = get::<Building>(world, first).filter(|b| b.kind == BuildingKind::Wall && b.standing()) else {
        return Vec::new();
    };
    let Some(own) = works.cell(b.at).copied() else { return Vec::new() };
    let others = |id: u64, o: u64| o == player && muster.iter().all(|m| m.id != id);
    let taken: Vec<Tile> = world
        .try_query::<(&GameId, &Owner, &Orders)>()
        .map(|mut all| {
            all.iter(world)
                .filter(|(id, o, _)| others(id.0, o.0))
                .filter(|(.., o)| o.now.task == Task::Occupy && o.now.subject != 0)
                .map(|(.., o)| Tile::under(o.now.at))
                .collect()
        })
        .unwrap_or_default();
    let apart = |t: Tile, from: &[Tile]| from.iter().all(|o| (o.tx - t.tx).abs() + (o.ty - t.ty).abs() >= ABREAST);
    let mut seen = vec![b.at];
    let mut out = if apart(b.at, &taken) { vec![b.at] } else { Vec::new() };
    let mut next = 0;
    while let Some(&t) = seen.get(next).filter(|_| out.len() < many && next < 200) {
        next += 1;
        for (x, y) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
            let to = t.step(x, y);
            let joined = works.cell(to).filter(|c| c.team == own.team && c.state == BuildState::Standing && bars(c.kind));
            let Some(c) = joined.filter(|_| !seen.contains(&to)) else { continue };
            seen.push(to);
            if c.kind == BuildingKind::Wall && c.level == own.level && out.len() < many && apart(to, &out) && apart(to, &taken) {
                out.push(to);
            }
        }
    }
    if out.is_empty() {
        out.push(b.at);
    }
    out
}
