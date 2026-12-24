//! Which asset goes on which page.
//!
//! A page is one material. Assets are grouped by faction and by what is seen
//! together, so a town draws from a handful of materials and a map without the
//! Holy City never loads its pages.

pub const PAGE: usize = 2048;

const WALLS: [&str; 4] = ["wall", "stair", "breach", "palisade"];
const CASTLE: [&str; 4] = ["tower", "watchtower", "gatehouse", "stakes"];
const CITY: [&str; 5] = ["city", "cathedral", "madrasa", "sanctuary", "khan"];

/// `name` is `<kind>_<faction>`.
fn group(name: &str) -> String {
    let (kind, faction) = name.rsplit_once('_').expect("asset names end in a faction");
    let any = |heads: &[&str]| heads.iter().any(|head| kind.starts_with(head));
    let set = if kind.ends_with("_frame") || kind.contains("_stage") {
        "raising"
    } else if kind.ends_with("_burnt") {
        "ruined"
    } else if any(&CITY) {
        "city"
    } else if faction == "neutral" {
        "land"
    } else if any(&WALLS) || any(&CASTLE) {
        "castle"
    } else {
        "town"
    };
    format!("{set}_{faction}")
}

pub struct Cell {
    pub asset: String,
    pub side: usize,
    pub x: usize,
    pub y: usize,
}

pub struct Page {
    pub name: String,
    pub side: usize,
    pub cells: Vec<Cell>,
}

/// Cells are powers of two on multiples of their own size, so averaging 2x2
/// blocks never mixes neighbours before a cell is a single texel.
pub fn lay_out(assets: &[(String, usize)]) -> Vec<Page> {
    let mut groups = std::collections::BTreeMap::<String, Vec<(String, usize)>>::new();
    let mut pages = Vec::new();
    for (asset, side) in assets {
        if *side >= PAGE {
            pages.push(Page { name: asset.clone(), side: *side, cells: vec![Cell { asset: asset.clone(), side: *side, x: 0, y: 0 }] });
        } else {
            groups.entry(group(asset)).or_default().push((asset.clone(), *side));
        }
    }
    for (name, mut members) in groups {
        members.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        // Largest first along a Z-order curve: every cell lands on a multiple of its size.
        let (mut used, mut cells, mut number) = (0, Vec::new(), 0);
        for (asset, side) in members {
            if used + side * side > PAGE * PAGE {
                pages.push(finished(&name, number, used, std::mem::take(&mut cells)));
                (used, number) = (0, number + 1);
            }
            let (x, y) = z_order(used);
            cells.push(Cell { asset, side, x, y });
            used += side * side;
        }
        pages.push(finished(&name, number, used, cells));
    }
    pages
}

/// A page that is a quarter full or less shrinks to that quarter.
fn finished(name: &str, number: usize, used: usize, cells: Vec<Cell>) -> Page {
    let side = if used <= PAGE * PAGE / 4 { PAGE / 2 } else { PAGE };
    Page { name: format!("{name}_{number}"), side, cells }
}

fn z_order(index: usize) -> (usize, usize) {
    let every_other = |bits: usize| (0..usize::BITS as usize / 2).fold(0, |sum, i| sum | (bits >> (2 * i) & 1) << i);
    (every_other(index), every_other(index >> 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_stay_on_their_page_and_apart() {
        let assets: Vec<_> = (0..40).map(|i| (format!("wall_{i:02}_crusader"), if i % 3 == 0 { 1024 } else { 512 })).collect();
        let pages = lay_out(&assets);
        assert_eq!(pages.iter().map(|page| page.cells.len()).sum::<usize>(), assets.len());
        for page in &pages {
            for (i, a) in page.cells.iter().enumerate() {
                assert!(a.x + a.side <= page.side && a.y + a.side <= page.side);
                assert!(a.x % a.side == 0 && a.y % a.side == 0);
                for b in &page.cells[i + 1..] {
                    assert!(a.x + a.side <= b.x || b.x + b.side <= a.x || a.y + a.side <= b.y || b.y + b.side <= a.y);
                }
            }
        }
    }
}
