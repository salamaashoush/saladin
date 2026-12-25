//! What each start of a map has within reach, one line a seat, to be set
//! against who wins there.
//!
//! starts <players> <seed> [seed ...]

use saladin_sim::map::{GameMap, MapSpec, NodeKind, SiteKind, Theatre, Tile};
use saladin_sim::planner::Ground;
use saladin_sim::planner::ground::Scratch;
use saladin_sim::{Fx, V2, dist};

const NODES: [NodeKind; 7] =
    [NodeKind::Timber, NodeKind::Stone, NodeKind::Iron, NodeKind::Gold, NodeKind::Herd, NodeKind::Fish, NodeKind::Pitch];
/// How far a town sends its people, and how far a camp can stand from it.
const NEAR: i32 = 24;
const FAR: i32 = 50;

fn main() {
    let args: Vec<u64> = std::env::args().skip(1).map(|a| a.parse().expect("a number")).collect();
    let (players, seeds) = args.split_first().expect("starts <players> <seed> [seed ...]");
    let kinds = ["village", "well", "khan"];
    let mut head = vec!["seed".to_string(), "seat".into(), "theatre".into(), "city".into(), "foe".into()];
    head.extend(kinds.iter().flat_map(|k| [format!("{k}1"), format!("{k}2"), format!("{k}_ours")]));
    head.extend(NODES.iter().flat_map(|k| [format!("{k:?}_near"), format!("{k:?}_far")]));
    head.extend(["spring", "plots", "soil", "seat_height"].map(String::from));
    println!("{}", head.join(","));
    for &seed in seeds {
        let theatre = Theatre::ALL[seed as usize % 4];
        let map = GameMap::generate(MapSpec { seed, theatre, players: *players as u8 });
        let ground = Ground::lay(&map);
        let seats: Vec<V2> = map.seats().iter().map(|s| s.keep.centre()).collect();
        let mut scratch = Scratch::default();
        let ways: Vec<Vec<u16>> = seats
            .iter()
            .map(|&s| {
                let mut out = Vec::new();
                ground.measure(&[s], None, true, |_| 0, &mut out, &mut scratch);
                out
            })
            .collect();
        let far = |n: usize, p: V2| ground.walk(&ways[n], p).map_or(9999., |d| d.to_num::<f64>());
        for (n, &seat) in seats.iter().enumerate() {
            let others: Vec<usize> = (0..seats.len()).filter(|&o| o != n).collect();
            let foe = others.iter().map(|&o| far(n, seats[o])).fold(9999., f64::min);
            let sites = |kind: SiteKind| map.plan().sites.iter().filter(move |s| s.kind == kind).map(|s| s.at.centre());
            let mut row = vec![seed.to_string(), n.to_string(), format!("{theatre:?}")];
            row.push(format!("{:.0}", sites(SiteKind::City).map(|p| far(n, p)).fold(9999., f64::min)));
            row.push(format!("{foe:.0}"));
            for kind in [SiteKind::Village, SiteKind::Well, SiteKind::Khan] {
                let mut all: Vec<f64> = sites(kind).map(|p| far(n, p)).collect();
                all.sort_by(f64::total_cmp);
                let ours = sites(kind).filter(|&p| others.iter().all(|&o| far(n, p) < far(o, p))).count();
                row.extend([0, 1].map(|k| all.get(k).map_or("999".into(), |d| format!("{d:.0}"))));
                row.push(ours.to_string());
            }
            for kind in NODES {
                for reach in [NEAR, FAR] {
                    let of = map.nodes().iter().filter(|d| d.kind == kind && dist(d.pos, seat) <= Fx::from_num(reach));
                    row.push(of.map(|d| d.amount).sum::<i32>().to_string());
                }
            }
            row.push(ground.spring(&ways[n]).map_or("999".into(), |s| format!("{:.0}", s.1)));
            let (mut plots, mut soil) = (0, 0.);
            let keep = map.seats()[n].keep;
            for t in (-NEAR..=NEAR).flat_map(|y| (-NEAR..=NEAR).map(move |x| Tile::new(keep.tx + x, keep.ty + y))) {
                if map.contains(t) && map.buildable(t) {
                    plots += 1;
                    soil += map.tile(t).soil.to_num::<f64>();
                }
            }
            row.extend([plots.to_string(), format!("{soil:.0}"), format!("{:.2}", map.ground(seat).to_num::<f64>())]);
            println!("{}", row.join(","));
        }
    }
}
