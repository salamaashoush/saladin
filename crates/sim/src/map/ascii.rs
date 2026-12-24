//! Hand-drawn maps, so a movement or building test never depends on worldgen.
//!
//! ```text
//! .  grass          ,  dry steppe     d  desert        f  woodland floor
//! ~  sea            =  lake           -  ford          m  marsh
//! #  cliff          ^  walkable hill, not buildable    r  road
//! 1-8  a seat, on the centre tile of its Keep
//! C V W K  City, Village, Well, Khan
//! T S I G H P  timber, stone, iron, gold, herd, pitch (on grass)
//! F  fish (in the sea)
//! ```
//! Rows are ty from the top; short rows are filled with grass. The map is a
//! square as large as its longest side.

use super::*;
use crate::biomes::Biome;

pub(super) fn parse(art: &str) -> GameMap {
    let rows: Vec<Vec<char>> = art
        .lines()
        .map(|l| l.trim().chars().collect::<Vec<_>>())
        .filter(|l| !l.is_empty())
        .collect();
    let longest = rows.iter().map(Vec::len).chain([rows.len()]).max().unwrap_or(1);
    assert!(longest <= crate::WORLD_SIZE as usize, "a drawn map is at most {} wide", crate::WORLD_SIZE);
    let size = longest as i32;
    let n = longest * longest;

    let mut tiles = Vec::with_capacity(n);
    let (mut land, mut sea, mut buildable) = (vec![false; n], vec![false; n], vec![false; n]);
    let mut cost = vec![Fx::ONE; n];
    let mut seats: Vec<(char, Tile)> = Vec::new();
    let mut nodes = Vec::new();
    let mut plan = MapPlan { provinces: vec![Province { anchor: Tile::new(size / 2, size / 2) }], ..MapPlan::default() };

    for i in 0..n {
        let at = Tile::new(i as i32 % size, i as i32 / size);
        let c = rows.get(at.ty as usize).and_then(|r| r.get(at.tx as usize)).copied().unwrap_or('.');
        let (cover, walk, sail, build, step) = match c {
            '.' | 'r' | '1'..='8' | 'C' | 'V' | 'W' | 'K' | 'T' | 'S' | 'I' | 'G' | 'H' | 'P' => {
                (Biome::Grassland, true, false, true, "1")
            }
            ',' => (Biome::Steppe, true, false, true, "1"),
            'd' => (Biome::Desert, true, false, true, "1.25"),
            'f' => (Biome::Forest, true, false, true, "1.25"),
            '~' | 'F' => (Biome::DeepWater, false, true, false, "1"),
            '=' => (Biome::Lake, false, true, false, "1"),
            '-' => (Biome::Ford, true, false, false, "2"),
            'm' => (Biome::Marsh, true, false, false, "2"),
            '#' => (Biome::Cliff, false, false, false, "1"),
            '^' => (Biome::Hills, true, false, false, "2"),
            other => panic!("unknown map character {other:?} at {at:?}"),
        };
        (land[i], sea[i], buildable[i]) = (walk, sail, build);
        cost[i] = Fx::from_str(step).expect("a decimal");
        tiles.push(TileInfo {
            cover,
            facet: if walk { Facet::Flat } else if sail { Facet::Bed } else { Facet::Scarp },
            province: 0,
            slope: if c == '^' { crate::fx!("0.5") } else { Fx::ZERO },
            soil: if cover == Biome::Grassland { crate::fx!("0.6") } else { crate::fx!("0.1") },
            ore: Fx::ZERO,
            rain: if cover == Biome::Desert { Fx::ZERO } else { crate::fx!("0.5") },
            road: c == 'r',
        });
        if c.is_ascii_digit() {
            seats.push((c, at));
        }
        let site = match c {
            'C' => Some(SiteKind::City),
            'V' => Some(SiteKind::Village),
            'W' => Some(SiteKind::Well),
            'K' => Some(SiteKind::Khan),
            _ => None,
        };
        plan.sites.extend(site.map(|kind| SiteSeed { kind, at }));
        let node = match c {
            'T' => Some((NodeKind::Timber, 120, 0)),
            'S' => Some((NodeKind::Stone, 200, 0)),
            'I' => Some((NodeKind::Iron, 200, 0)),
            'G' => Some((NodeKind::Gold, 140, 0)),
            'H' => Some((NodeKind::Herd, 160, 0)),
            'P' => Some((NodeKind::Pitch, 200, 0)),
            'F' => Some((NodeKind::Fish, 120, 1)),
            _ => None,
        };
        nodes.extend(node.map(|(kind, amount, regen)| NodeSeed { kind, pos: at.centre(), amount, regen }));
    }

    let land_region = label_regions(size, &land);
    let sea_region = label_regions(size, &sea);
    seats.sort_unstable();
    let seats: Vec<Seat> = seats
        .into_iter()
        .map(|(_, keep)| Seat { keep, region: land_region[(keep.ty * size + keep.tx) as usize] })
        .collect();

    let side = longest * 2 + 1;
    let wet = |x: i32, y: i32| {
        x >= 0 && y >= 0 && x < size && y < size && sea[(y * size + x) as usize]
    };
    let ground = (0..side * side)
        .map(|v| {
            let (x, y) = ((v % side) as i32, (v / side) as i32);
            let bank = [(0, 0), (-1, 0), (0, -1), (-1, -1)]
                .into_iter()
                .any(|(dx, dy)| !wet((x + dx).div_euclid(2), (y + dy).div_euclid(2)));
            if bank { Fx::ZERO } else { -Fx::ONE }
        })
        .collect();
    let cells = (side - 1) * (side - 1);
    let surface = SurfaceGrid::new(
        side,
        crate::fx!("0.5"),
        ground,
        vec![crate::fx!("-0.1"); side * side],
        (0..cells).map(|c| wet((c % (side - 1)) as i32 / 2, (c / (side - 1)) as i32 / 2)).collect(),
        vec![false; cells],
    );

    GameMap {
        spec: MapSpec { seed: 0, theatre: Theatre::default(), players: seats.len() as u8 },
        size,
        tiles,
        main_sea: largest_region(&sea_region),
        land: Going { open: land, cost, region: land_region },
        sea: Going { open: sea, cost: vec![Fx::ONE; n], region: sea_region },
        buildable,
        surface,
        curved_banks: false,
        plan,
        seats,
        nodes,
        landscape: None,
        digest: 0,
    }
}
