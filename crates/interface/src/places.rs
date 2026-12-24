//! Names for the places of a map. The ground carries none, so they are drawn
//! from a list for its theatre, the same for the same seed.

use bevy::math::{Rect, Vec2};
use saladin_sim::map::GateKind;
use saladin_sim::{GameMap, SiteKind, Theatre, Tile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Site(SiteKind),
    Crossing(GateKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub kind: PlaceKind,
    pub at: Tile,
}

const VILLAGES: [&[&str]; 4] = [
    &["Bayt Zayn", "Kafr Lawz", "Casal Moyen", "Bayt Rumman", "Castellet", "Kafr Tin", "Casal Blanc", "Ayn Daliya",
      "Burj Zaytun", "Casal Neuf", "Kafr Hawr", "Bayt Sahra", "Le Toronet", "Dayr Asal", "Casal Rouge", "Kafr Nakhl"],
    &["Tell Asfar", "Kafr Rih", "Tell Dahab", "Rugia", "Dayr Simsim", "Tell Mishmish", "Kafr Dubb", "Chastel Vert",
      "Tell Qamh", "Maarrat Tin", "Dayr Hajar", "Tell Nahr", "Kafr Ward", "Ayn Sawda", "Tell Bunduq", "Bayt Quz"],
    &["Kara Tash", "Vahka Dere", "Ak Koyun", "Til Hamdan", "Demir Kaya", "Sarvan", "Gok Pinar", "Til Afis",
      "Kizil In", "Anavarz Alt", "Boz Oren", "Yel Kaya", "Kurt Dere", "Til Barsa", "Ala Dag", "Tash Kopru"],
    &["Agia Mavra", "Kato Limni", "Sant Elmo", "Palaiokastro", "Porto Lungo", "Agios Fotis", "Vathy", "Petra Nera",
      "Skala", "Monte Falco", "Agia Thekla", "Kalamos", "Livadia", "Torre Rossa", "Pera Vouno", "Akrotiri Vell"],
];

const WELLS: [&str; 16] = [
    "Ayn al-Tin", "Bir al-Hawa", "Ayn Barda", "Bir Ghazal", "Ayn al-Ward", "Bir Qadim", "Fons Muret", "Ayn Safra",
    "Bir al-Najm", "Ayn Musa Sughra", "Fons Clara", "Bir Tawil", "Ayn Hilwa", "Bir al-Rih", "Fons Salomon", "Ayn Nuhas",
];

const KHANS: [&str; 8] = [
    "Khan al-Ahmar", "Khan Zaytun", "Khan al-Jisr", "Khan Harir", "Khan al-Asal", "Khan Lulu", "Khan al-Rih",
    "Khan Tujjar",
];

const CROSSINGS: [&str; 20] = [
    "the Raven", "the Two Sisters", "Saint Elias", "the Salt", "the Falcon", "the Widow", "the Lances", "the Fig",
    "the Hermit", "the Red Goat", "the Cedars", "Saint George", "the Dead Camel", "the Bell", "the Mule",
    "the Black Rock", "the Shepherd", "the Winds", "the Old Mill", "the Blind Man",
];

fn pick<'a>(from: &[&'a str], seed: u64, n: usize) -> String {
    // A stride that shares no factor with the length visits every name once.
    let len = from.len();
    let start = (seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as usize % len;
    let stride = if len.is_multiple_of(3) { 5 } else { 3 };
    let name: &'a str = from[(start + n * stride) % len];
    match n / len {
        0 => name.into(),
        again => format!("{name} {}", crate::words::roman(again as u16 + 1)),
    }
}

pub fn city_name(theatre: Theatre) -> &'static str {
    match theatre {
        Theatre::Outremer => "Jerusalem",
        Theatre::Orontes => "Antioch",
        Theatre::Taurus => "Edessa",
        Theatre::Isles => "Salamis",
    }
}

/// Sites first, in the order the sim numbers them, then the crossings.
pub fn name(map: &GameMap) -> Vec<Place> {
    let spec = map.spec();
    let mut seen = [0usize; 4];
    let mut out: Vec<Place> = map
        .plan()
        .sites
        .iter()
        .map(|s| {
            let n = seen[s.kind as usize];
            seen[s.kind as usize] += 1;
            let name = match s.kind {
                SiteKind::City => city_name(spec.theatre).into(),
                SiteKind::Village => pick(VILLAGES[spec.theatre as usize], spec.seed, n),
                SiteKind::Well => pick(&WELLS, spec.seed, n),
                SiteKind::Khan => pick(&KHANS, spec.seed, n),
            };
            Place { name, kind: PlaceKind::Site(s.kind), at: s.at }
        })
        .collect();
    out.extend(map.plan().crossings.iter().enumerate().map(|(n, c)| Place {
        name: format!("{} of {}", crate::words::crossing(c.kind), pick(&CROSSINGS, spec.seed, n)),
        kind: PlaceKind::Crossing(c.kind),
        at: Tile::new((c.a.tx + c.b.tx) / 2, (c.a.ty + c.b.ty) / 2),
    }));
    out
}

/// Where each name can be written without running into a mark, another name or
/// the edge of the sheet: its middle, below its mark if there is room, or else
/// above or beside it. Earlier names choose first. Each comes as the middle of
/// its mark, the side of that mark, and its own size.
pub fn lettered(sheet: f32, marks: impl IntoIterator<Item = (Vec2, f32)>, names: impl IntoIterator<Item = (Vec2, f32, Vec2)>) -> Vec<Option<Vec2>> {
    let sheet = Rect::new(0., 0., sheet, sheet);
    let mut written: Vec<Rect> = marks.into_iter().map(|(middle, side)| Rect::from_center_size(middle, Vec2::splat(side))).collect();
    names
        .into_iter()
        .map(|(mark, side, size)| {
            let (across, down) = ((side + size.x) / 2. + 3., (side + size.y) / 2.);
            let place = [Vec2::new(0., down), Vec2::new(0., -down), Vec2::new(across, 0.), Vec2::new(-across, 0.)]
                .map(|off| Rect::from_center_size(mark + off, size))
                .into_iter()
                .find(|r| sheet.contains(r.min) && sheet.contains(r.max) && written.iter().all(|w| w.intersect(*r).is_empty()))?;
            written.push(place);
            Some(place.center())
        })
        .collect()
}

/// Room a name takes when written this high.
pub fn written(name: &str, px: f32) -> Vec2 {
    Vec2::new(name.chars().count() as f32 * px * 0.46, px * 1.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_moves_aside_before_it_is_left_out() {
        let size = Vec2::new(40., 10.);
        let (a, below) = (Vec2::splat(100.), Vec2::new(100., 118.));
        let marks = [(a, 20.), (below, 20.)];
        let at = lettered(200., marks, [(a, 20., size), (below, 20., size)]);
        assert_eq!(at, [Some(Vec2::new(100., 85.)), Some(Vec2::new(100., 133.))]);
        let corner = Vec2::splat(4.);
        assert_eq!(lettered(200., [(corner, 20.)], [(corner, 20., Vec2::new(400., 10.))]), [None]);
    }

    #[test]
    fn no_two_places_of_a_kind_share_a_name() {
        for list in VILLAGES.into_iter().chain([&WELLS[..], &KHANS, &CROSSINGS]) {
            for seed in [0, 11, 1187, u64::MAX] {
                let mut names: Vec<String> = (0..list.len() * 2).map(|n| pick(list, seed, n)).collect();
                names.sort();
                names.dedup();
                assert_eq!(names.len(), list.len() * 2, "seed {seed}");
                assert!(names.iter().all(|n| n.is_ascii()));
            }
        }
    }
}
