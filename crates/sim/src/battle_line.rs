//! Where every company of a selection stands. The ghost under the cursor and the
//! order handler call the same function, so the preview is the result.

use crate::companies::{CompanyKind, Role, company_def};
use crate::formation::{formation_pitch, heading_axes, heading_of, rotate};
use crate::math::{Fx, V2};
use crate::orders::Shape;

const GAP: Fx = crate::fx!("1.2");
const RANK_GAP: Fx = crate::fx!("2.5");

#[derive(Clone, Copy, Debug)]
pub struct Muster {
    pub id: u64,
    pub kind: CompanyKind,
    pub men: i32,
    pub pos: V2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Station {
    pub id: u64,
    pub at: V2,
    pub facing: u8,
    pub files: u8,
}

/// Men abreast when nobody says otherwise: two and a bit ranks deep.
pub fn default_files(men: i32) -> u8 {
    let n = men.clamp(1, 255);
    let mut f = 1;
    while f * f < n * 3 {
        f += 1;
    }
    f.min(n) as u8
}

pub fn pitch(kind: CompanyKind) -> Fx {
    formation_pitch(&[company_def(kind).radius])
}

/// Offset of man `slot` from his company's station: +x right, +y forward.
pub fn slot_offset(shape: Shape, slot: i32, men: i32, files: u8, pitch: Fx) -> V2 {
    let n = men.max(1);
    let files = match shape {
        Shape::Line => i32::from(files.max(1)).min(n),
        Shape::Column => 2.min(n),
        Shape::Square => i32::from(default_files(n / 3 + 1)).min(n),
        Shape::Wedge => {
            let row = (slot + 1) / 2;
            let side = if slot % 2 == 0 { Fx::ONE } else { -Fx::ONE };
            let back = Fx::from_num(row) * pitch;
            return V2::new(side * back, -back);
        }
    };
    let (file, rank) = (slot % files, slot / files);
    let abreast = (n - rank * files).min(files);
    let x = Fx::from_num(file) - Fx::from_num(abreast - 1) / 2;
    V2::new(x * pitch, -Fx::from_num(rank) * pitch)
}

/// World position of man `slot`.
pub fn slot_at(at: V2, facing: u8, shape: Shape, slot: i32, men: i32, files: u8, pitch: Fx) -> V2 {
    at.add(rotate(slot_offset(shape, slot, men, files, pitch), facing))
}

/// Which row of the line a company belongs to, front first.
fn row_of(kind: CompanyKind) -> usize {
    match company_def(kind).role {
        Role::Foot | Role::Horse | Role::Hull => 0,
        Role::Missile => 1,
        Role::Engine => 2,
    }
}

/// Lay companies out around `at`. Foot hold the front, missiles stand behind
/// them, engines last, and horse take the wings. Companies keep the left-to-right
/// order they already stand in, so they do not cross on the way.
pub fn battle_line(companies: &[Muster], at: V2, facing: Option<u8>, width: Fx, shape: Shape) -> Vec<Station> {
    if companies.is_empty() {
        return Vec::new();
    }
    let count = Fx::from_num(companies.len() as i32);
    let middle = companies.iter().fold(V2::ZERO, |a, c| a.add(V2::new(c.pos.x / count, c.pos.y / count)));
    let facing = facing.unwrap_or_else(|| heading_of(at.sub(middle)));
    let (_, right) = heading_axes(facing);
    let across = |c: &Muster| {
        let rel = c.pos.sub(middle);
        rel.x * right.x + rel.y * right.y
    };

    let mut rows: [Vec<Muster>; 3] = Default::default();
    for c in companies {
        rows[row_of(c.kind)].push(*c);
    }
    let mut out = Vec::with_capacity(companies.len());
    let mut depth = Fx::ZERO;
    for row in &mut rows {
        if row.is_empty() {
            continue;
        }
        row.sort_by_key(|c| (across(c), c.id));
        // Horse nearest each end stay on that end; the rest of the row keeps order.
        let horse = |c: &Muster| company_def(c.kind).role == Role::Horse;
        let riders: Vec<Muster> = row.iter().copied().filter(|c| horse(c)).collect();
        if riders.len() < row.len() {
            row.retain(|c| !horse(c));
            let left = riders.len() / 2;
            row.splice(0..0, riders[..left].iter().copied());
            row.extend(&riders[left..]);
        }

        let gaps = GAP * Fx::from_num(row.len() as i32 - 1);
        let men: i32 = row.iter().map(|c| c.men.max(1)).sum();
        let room = (width - gaps).max(Fx::ZERO);
        let files: Vec<u8> = row
            .iter()
            .map(|c| {
                if width <= Fx::ZERO {
                    return default_files(c.men);
                }
                let share = room * Fx::from_num(c.men.max(1)) / Fx::from_num(men);
                (share / pitch(c.kind)).to_num::<i32>().clamp(1, c.men.clamp(1, 255)) as u8
            })
            .collect();
        let spans: Vec<Fx> =
            row.iter().zip(&files).map(|(c, f)| pitch(c.kind) * Fx::from_num(*f)).collect();
        let total = spans.iter().fold(gaps, |a, s| a + *s);
        let mut x = -total / 2;
        let mut deepest = Fx::ZERO;
        for ((c, files), span) in row.iter().zip(files).zip(spans) {
            let place = rotate(V2::new(x + span / 2, -depth), facing);
            out.push(Station { id: c.id, at: at.add(place), facing, files });
            x += span + GAP;
            let ranks = (c.men.max(1) + i32::from(files) - 1) / i32::from(files);
            deepest = deepest.max(pitch(c.kind) * Fx::from_num(ranks - 1));
        }
        depth += deepest + RANK_GAP;
    }
    if shape == Shape::Column {
        return in_file(companies, &out, at, facing);
    }
    out
}

/// The same companies one behind another: horse, foot, engines, missiles.
fn in_file(companies: &[Muster], line: &[Station], at: V2, facing: u8) -> Vec<Station> {
    let place = |k: CompanyKind| match company_def(k).role {
        Role::Horse => 0,
        Role::Foot | Role::Hull => 1,
        Role::Engine => 2,
        Role::Missile => 3,
    };
    let mut order: Vec<&Muster> = companies.iter().collect();
    order.sort_by_key(|c| (place(c.kind), line.iter().position(|s| s.id == c.id)));
    let mut depth = Fx::ZERO;
    order
        .into_iter()
        .map(|c| {
            let at = at.add(rotate(V2::new(Fx::ZERO, -depth), facing));
            depth += pitch(c.kind) * Fx::from_num((c.men + 1) / 2) + GAP;
            Station { id: c.id, at, facing, files: 2 }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::dist;

    fn v(x: i32, y: i32) -> V2 {
        V2::new(Fx::from_num(x), Fx::from_num(y))
    }

    fn mixed() -> Vec<Muster> {
        let m = |id, kind, men, x, y| Muster { id, kind, men, pos: v(x, y) };
        vec![
            m(1, CompanyKind::Sergeants, 12, 10, 10),
            m(2, CompanyKind::Crossbows, 12, 12, 10),
            m(3, CompanyKind::Knights, 8, 14, 10),
            m(4, CompanyKind::Knights, 8, 6, 10),
            m(5, CompanyKind::Mangonel, 1, 10, 8),
        ]
    }

    #[test]
    fn foot_stand_before_missiles_and_horse_take_the_wings() {
        // facing 4 is +y, so right is +x
        let line = battle_line(&mixed(), v(50, 50), Some(4), Fx::ZERO, Shape::Line);
        let at = |id: u64| line.iter().find(|s| s.id == id).unwrap().at;
        assert!(at(1).y > at(2).y && at(2).y > at(5).y, "the rows are out of order: {line:?}");
        assert!(at(4).x < at(1).x && at(1).x < at(3).x, "the horse left the wings: {line:?}");
    }

    #[test]
    fn a_wider_drag_gives_a_wider_and_shallower_line() {
        let one = [Muster { id: 1, kind: CompanyKind::Sergeants, men: 12, pos: v(0, 0) }];
        let files = |w: &str| {
            battle_line(&one, v(20, 0), Some(0), w.parse().unwrap(), Shape::Line)[0].files
        };
        assert!(files("3") < files("6") && files("6") < files("40"));
        assert_eq!(files("40"), 12, "a line is never wider than its men");
    }

    #[test]
    fn no_two_men_of_a_selection_share_a_place() {
        for shape in [Shape::Line, Shape::Column] {
            let army = mixed();
            let mut taken: Vec<V2> = Vec::new();
            for s in battle_line(&army, v(50, 50), None, Fx::ZERO, shape) {
                let c = army.iter().find(|c| c.id == s.id).unwrap();
                for slot in 0..c.men {
                    let p = slot_at(s.at, s.facing, shape, slot, c.men, s.files, pitch(c.kind));
                    for q in &taken {
                        assert!(dist(p, *q) > crate::fx!("0.4"), "{shape:?}: {p:?} and {q:?}");
                    }
                    taken.push(p);
                }
            }
        }
    }

    #[test]
    fn every_shape_gives_each_man_his_own_slot() {
        for &shape in Shape::ALL {
            for men in [1, 2, 7, 24] {
                let slots: Vec<V2> = (0..men)
                    .map(|i| slot_offset(shape, i, men, default_files(men), Fx::ONE))
                    .collect();
                for (i, a) in slots.iter().enumerate() {
                    assert!(slots[..i].iter().all(|b| a != b), "{shape:?} of {men} repeats {a:?}");
                }
            }
        }
    }
}
