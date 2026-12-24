//! Draws land from a file over the running match, so a generator can be judged
//! in the real renderer before the simulation uses it. The match keeps its own
//! land underneath: units stand on the drawn ground but path over theirs.
//!
//! Little endian f32: climate index, then `TILES` grids of ground, water,
//! shore, flow x, flow z, kind index, moisture, temperature, fertility and
//! slope, then wind x, wind z, road count, and per road its width, point count
//! and points, then seat count and seats.

use bevy::prelude::*;

use super::sim_source::{GroundKind, Road, Site, TILES, WorldFields};
use super::tile_world::TileWorld;

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn number(&mut self) -> Option<f32> {
        let (head, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(f32::from_le_bytes(*head))
    }

    fn grid(&mut self, count: usize) -> Option<Vec<f32>> {
        (0..count).map(|_| self.number()).collect()
    }
}

pub fn parse(bytes: &[u8], digest: u64) -> Option<TileWorld> {
    let mut reader = Reader(bytes);
    let climate = saladin_sim::climate::CLIMATES.get(reader.number()? as usize)?.id;
    let mut grid = || reader.grid(TILES * TILES);
    let [ground, water, shore, flow_x, flow_z, kind, moisture, _temperature, fertility, slope] =
        [grid()?, grid()?, grid()?, grid()?, grid()?, grid()?, grid()?, grid()?, grid()?, grid()?];
    let wind = Vec2::new(reader.number()?, reader.number()?);
    let mut roads = Vec::new();
    for _ in 0..reader.number()? as usize {
        let width = reader.number()?;
        let count = reader.number()? as usize;
        let points = (0..count).map(|_| Some(Vec2::new(reader.number()?, reader.number()?))).collect::<Option<_>>()?;
        roads.push(Road { points, width });
    }
    let seats = (0..reader.number()? as usize)
        .map(|_| Some(Vec2::new(reader.number()?, reader.number()?)))
        .collect::<Option<_>>()?;
    Some(TileWorld {
        digest,
        ground,
        water,
        shore,
        flow: flow_x.into_iter().zip(flow_z).map(|(x, z)| Vec2::new(x, z)).collect(),
        kind: kind.into_iter().map(|k| GroundKind::from_index(k as u8)).collect::<Option<_>>()?,
        site: (0..TILES * TILES)
            .map(|i| Site {
                moisture: moisture[i],
                fertility: fertility[i],
                slope: slope[i],
                ore: 0.0,
            })
            .collect(),
        roads,
        seats,
        climate,
        wind,
    })
}

/// The land `SALADIN_WORLD_FILE` names, if it names any.
pub fn from_env(digest: u64) -> Option<WorldFields> {
    let path = std::env::var_os("SALADIN_WORLD_FILE")?;
    let bytes = std::fs::read(&path).map_err(|error| error!("{}: {error}", path.display())).ok()?;
    let world = parse(&bytes, digest);
    if world.is_none() {
        error!("{} is not a world of {TILES} tiles", path.display());
    }
    world.map(TileWorld::into_fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_or_foreign_file_is_refused() {
        assert!(parse(&[], 1).is_none());
        let mut bytes = vec![0u8; (1 + TILES * TILES * 10 + 4) * 4];
        assert!(parse(&bytes, 1).is_some());
        let first_kind = (1 + TILES * TILES * 5) * 4;
        bytes[first_kind..first_kind + 4].copy_from_slice(&200f32.to_le_bytes());
        assert!(parse(&bytes, 1).is_none(), "an unknown kind of ground");
    }
}
