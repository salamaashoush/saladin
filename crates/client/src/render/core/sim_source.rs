//! Everything the renderer knows about the land comes through `read_world`.

use bevy::prelude::*;
use saladin_sim::worldgen::{ChannelKind, Cover, Reach, ReachEnd};
use saladin_sim::{Fx, GameMap, V2, WORLD_SIZE};

pub use super::ground_kind::GroundKind;
use super::composition;
use super::streams::{Course, CoursePoint, Stream};
use super::tile_world::TileWorld;

/// Edge of the playable square.
pub const PLAY: usize = WORLD_SIZE as usize;
/// Tiles of country drawn beyond each border.
pub const APRON: usize = 32;
pub const TILES: usize = PLAY + 2 * APRON;
/// Half-tile lattice, one more sample than cells.
pub const LATTICE: usize = TILES * 2 + 1;

#[derive(Clone, Copy, Debug, Default)]
pub struct Site {
    pub moisture: f32,
    pub fertility: f32,
}

#[derive(Clone, Debug)]
pub struct Road {
    /// World positions from end to end.
    pub points: Vec<Vec2>,
    /// Tiles from edge to edge.
    pub width: f32,
}

/// One world in plain floats, row-major with x fastest. Every grid covers the
/// playable square and its apron, so sample zero lies at world -`APRON`.
#[derive(Clone)]
pub struct WorldFields {
    /// Digest of the map this was read from.
    pub digest: u64,
    /// `LATTICE`^2 heights of dry land and of the bed under water.
    pub ground: Vec<f32>,
    /// `LATTICE`^2 water surface heights, meaningful where `shore` is negative.
    pub water: Vec<f32>,
    /// `LATTICE`^2, negative in water. Its zero contour is the shoreline;
    /// magnitudes away from it are not distances.
    pub shore: Vec<f32>,
    /// `LATTICE`^2, the same without the streams, whose lines are finer than
    /// the lattice.
    pub banks: Vec<f32>,
    pub streams: Vec<Stream>,
    /// `LATTICE`^2 current in tiles per second. Still where the water is sea.
    pub flow: Vec<Vec2>,
    /// `(LATTICE - 1)`^2: whether a cell splits from its low corner to its high
    /// corner rather than across.
    pub split: Vec<bool>,
    /// `TILES`^2.
    pub kind: Vec<GroundKind>,
    /// `LATTICE`^2 share of the ground lying under snow.
    pub snow: Vec<f32>,
    /// Height snow starts at, if the world has any.
    pub snow_line: Option<f32>,
    /// `TILES`^2.
    pub site: Vec<Site>,
    pub roads: Vec<Road>,
    /// Where each player's keep is founded.
    pub seats: Vec<Vec2>,
    /// `LATTICE`^2, 1 at the brim of a cliff, -1 at its foot, fading to 0 over
    /// `crags::VERGE` tiles.
    pub verge: Vec<f32>,
    /// `TILES`^2, one more than the number of the plot, zero off the farmland.
    pub plot: Vec<u16>,
    /// `TILES`^2 direction the furrows run, in turns of half a circle.
    pub furrow: Vec<f32>,
    pub climate: &'static str,
    /// Unit direction the wind blows toward.
    pub wind: Vec2,
    /// Stable per-world number for choices that only affect the picture.
    pub identity: u64,
}

/// World coordinate of a lattice sample.
pub fn lattice_at(index: usize) -> f32 {
    index as f32 * 0.5 - APRON as f32
}

/// Height and steepness of a tile, read at its centre.
fn lie(ground: &[f32], tile: usize) -> (f32, f32) {
    let i = (tile / TILES * 2 + 1) * LATTICE + tile % TILES * 2 + 1;
    let slope = Vec2::new(ground[i + 1] - ground[i - 1], ground[i + LATTICE] - ground[i - LATTICE]);
    (ground[i], slope.length())
}

/// Smooths the generator's stands and lays the snow.
pub fn dress(kind: &[GroundKind], ground: &[f32], salt: u32) -> Dressed {
    let heights: Vec<f32> = (0..TILES * TILES).map(|i| lie(ground, i).0).collect();
    let snow_line = composition::snow_line(kind, &heights);
    let bare: Vec<GroundKind> =
        kind.iter().enumerate().map(|(i, kind)| composition::without_snow(*kind, lie(ground, i).1)).collect();
    let snow = match snow_line {
        None => vec![0.0; LATTICE * LATTICE],
        Some(line) => (0..LATTICE * LATTICE)
            .map(|i| {
                let (x, z) = (i % LATTICE, i / LATTICE);
                let hold = |v: usize, d: isize| (v as isize + d).clamp(0, LATTICE as isize - 1) as usize;
                let at = |dx: isize, dz: isize| ground[hold(z, dz) * LATTICE + hold(x, dx)];
                // Every light of the day stands to the left of the default
                // view, toward low x and high z.
                let shaded = ((at(2, 0) - at(-2, 0)) * -1.0 + (at(0, 2) - at(0, -2))) * 0.35;
                composition::snow_at(ground[i], line, shaded.clamp(-1.0, 1.0), Vec2::new(lattice_at(x), lattice_at(z)), salt ^ 0x5e0)
            })
            .collect(),
    };
    Dressed { kind: composition::compose(&bare, salt), snow, snow_line }
}

pub struct Dressed {
    pub kind: Vec<GroundKind>,
    pub snow: Vec<f32>,
    pub snow_line: Option<f32>,
}

/// Splits each cell along the diagonal its heights bend least across, which
/// keeps ridges and gullies in one piece.
pub fn natural_split(ground: &[f32]) -> Vec<bool> {
    let n = LATTICE;
    (0..(n - 1) * (n - 1))
        .map(|i| {
            let a = i / (n - 1) * n + i % (n - 1);
            (ground[a] - ground[a + n + 1]).abs() <= (ground[a + 1] - ground[a + n]).abs()
        })
        .collect()
}

fn kind_of(cover: Cover) -> GroundKind {
    match cover {
        Cover::Deep | Cover::Shoal | Cover::Reef => GroundKind::Seabed,
        Cover::River | Cover::Lake | Cover::Brine => GroundKind::Riverbed,
        Cover::Ford => GroundKind::Ford,
        Cover::Stream => GroundKind::Stream,
        Cover::Wadi => GroundKind::Wadi,
        Cover::Beach => GroundKind::Beach,
        Cover::Marsh => GroundKind::Marsh,
        Cover::Reeds => GroundKind::Reeds,
        Cover::Wheat => GroundKind::Wheat,
        Cover::Stubble => GroundKind::Stubble,
        Cover::Fallow => GroundKind::Fallow,
        Cover::Garden => GroundKind::Garden,
        Cover::Orchard => GroundKind::Orchard,
        Cover::Vine => GroundKind::Vineyard,
        Cover::Meadow => GroundKind::Meadow,
        Cover::Pasture => GroundKind::Pasture,
        Cover::Steppe => GroundKind::Steppe,
        Cover::DryGrass => GroundKind::DryGrass,
        Cover::Oak => GroundKind::OakWood,
        Cover::Pine => GroundKind::PineWood,
        Cover::Cedar => GroundKind::CedarWood,
        Cover::Palm => GroundKind::PalmGrove,
        Cover::Maquis => GroundKind::Maquis,
        Cover::Garigue => GroundKind::Garigue,
        Cover::Gravel => GroundKind::Gravel,
        Cover::Hamada => GroundKind::Hammada,
        Cover::Clay => GroundKind::Clay,
        Cover::Chalk => GroundKind::Chalk,
        Cover::Sand => GroundKind::Sand,
        Cover::Dune => GroundKind::Dune,
        Cover::Basalt => GroundKind::Basalt,
        Cover::BasaltTurf => GroundKind::BasaltTurf,
        Cover::Rock => GroundKind::Rock,
        Cover::Cliff => GroundKind::Cliff,
        Cover::Scree => GroundKind::Scree,
        Cover::Alpine => GroundKind::Alpine,
        Cover::Snow => GroundKind::Snow,
        Cover::SaltFlat => GroundKind::SaltFlat,
    }
}

/// A place of the simulation's on the drawn plane.
pub fn flat(at: V2) -> Vec2 {
    Vec2::new(at.x.to_num(), at.y.to_num())
}

/// Maps drawn by hand have no country around them, and are never drawn.
pub fn read_world(map: &GameMap) -> WorldFields {
    let land = map.landscape().expect("only laid worlds are drawn");
    assert_eq!((land.side, land.apron), (TILES, APRON));
    // A brook that goes on as a dry bed gives out just as one that ends does.
    let dries = |reach: &Reach| {
        let mouth = |r: &Reach| r.points.last().map(|p| flat(p.at));
        let beds = land.reaches.iter().filter(|r| r.kind == ChannelKind::Wadi);
        let mut heads = beds.filter_map(|r| r.points.first()).map(|p| flat(p.at));
        reach.to == ReachEnd::Reach && mouth(reach).is_some_and(|at| heads.any(|head| head.distance(at) < 1.6))
    };
    let floats = |field: &[Fx]| field.iter().map(|v| v.to_num()).collect::<Vec<f32>>();
    TileWorld {
        digest: map.digest(),
        ground: floats(&land.ground),
        water: floats(&land.water),
        shore: floats(&land.shore),
        flow: land.flow.iter().map(|v| flat(*v)).collect(),
        kind: land.cover.iter().map(|c| kind_of(*c)).collect(),
        site: (0..TILES * TILES)
            .map(|i| Site {
                moisture: land.moisture[i].to_num(),
                fertility: land.fertility[i].to_num(),
            })
            .collect(),
        roads: land
            .tracks
            .iter()
            .map(|t| Road { points: t.points.iter().map(|p| flat(*p)).collect(), width: t.width.to_num() })
            .collect(),
        seats: map.seats().iter().map(|seat| flat(seat.keep.centre())).collect(),
        climate: land.climate,
        courses: land
            .reaches
            .iter()
            .filter(|reach| reach.kind != ChannelKind::Wadi)
            .map(|reach| Course {
                river: reach.kind == ChannelKind::Trunk,
                rises: reach.from == ReachEnd::Ground,
                sinks: reach.to == ReachEnd::Ground || dries(reach),
                points: reach
                    .points
                    .iter()
                    .map(|p| CoursePoint { at: flat(p.at), width: p.width.to_num(), level: p.level.to_num(), bar: p.bar.to_num() })
                    .collect(),
            })
            .collect(),
        plot: land.parcel.clone(),
        bearing: land
            .parcels
            .iter()
            .map(|parcel| (flat(parcel.along).to_angle() / std::f32::consts::PI).rem_euclid(1.0))
            .collect(),
        wind: flat(land.wind).try_normalize().unwrap_or(Vec2::X),
    }
    .into_fields()
}

#[cfg(test)]
pub fn laid(seed: u64, theatre: u8) -> GameMap {
    let theatre = saladin_sim::Theatre::from_u8(theatre).unwrap();
    GameMap::generate(saladin_sim::MapSpec { seed, theatre, players: 2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_splits_along_its_gentler_diagonal() {
        let mut ground = vec![0.0; LATTICE * LATTICE];
        ground[0] = 1.0;
        ground[LATTICE + 1] = 1.0;
        assert!(natural_split(&ground)[0], "the ridge joins the two raised corners");
        ground[LATTICE + 1] = 0.0;
        assert!(!natural_split(&ground)[0]);
    }

    #[test]
    fn the_land_goes_on_past_the_border() {
        let fields = read_world(&laid(11, 1));
        assert_eq!(fields.ground.len(), LATTICE * LATTICE);
        assert_eq!(fields.kind.len(), TILES * TILES);
        let step = fields
            .ground
            .chunks(LATTICE)
            .map(|row| (row[APRON * 2] - row[APRON * 2 - 1]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.6, "the ground jumps {step} at the border");
    }
}
