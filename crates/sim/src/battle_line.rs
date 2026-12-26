//! Where every company of a selection stands. The ghost under the cursor and the
//! order handler call the same function, so the preview is the result.

use crate::companies::{CompanyKind, Role, company_def};
use crate::formation::{formation_pitch, places, heading_axes, heading_of, rotate};
use crate::math::{Fx, V2, dist};
use crate::orders::Shape;

const GAP: Fx = places(4, 3);
const RANK_GAP: Fx = places(3, 1);
/// Companies whose ways differ by more than this are no longer one body.
const TOGETHER: Fx = crate::fx!("16");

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
            let row = slot.isqrt();
            let abreast = (n - row * row).min(2 * row + 1);
            let x = Fx::from_num(slot - row * row) - Fx::from_num(abreast - 1) / 2;
            return V2::new(x * pitch, -Fx::from_num(row) * pitch);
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

/// Where a man goes whose own place is barred: the `nth` place of further ranks
/// behind the company.
pub fn spare_at(at: V2, facing: u8, nth: i32, men: i32, files: u8, pitch: Fx) -> V2 {
    let first = ranks(men, files) * i32::from(files.max(1));
    slot_at(at, facing, Shape::Line, first + nth, i32::MAX, files, pitch)
}

/// Ranks `men` make in `files`.
pub fn ranks(men: i32, files: u8) -> i32 {
    let files = i32::from(files.max(1));
    (men.max(1) + files - 1) / files
}

/// Give every man the place nearest his own: those ahead make the front rank,
/// and within a rank each keeps his side, so nobody crosses anybody. `at` holds
/// where men stand and `slots` receives their places.
pub fn dress(at: &[V2], facing: V2, shape: Shape, files: u8, order: &mut Vec<(Fx, Fx, u16)>, slots: &mut Vec<u8>) {
    let right = V2::new(facing.y, -facing.x);
    let along = |p: &V2, axis: V2| p.x * axis.x + p.y * axis.y;
    order.clear();
    order.extend(at.iter().enumerate().map(|(n, p)| (-along(p, facing), along(p, right), n as u16)));
    order.sort_unstable();
    slots.clear();
    slots.resize(at.len(), 0);
    let mut slot = 0;
    let mut rest = &mut order[..];
    let mut n = 0;
    while !rest.is_empty() {
        let abreast = if shape == Shape::Wedge { 2 * n + 1 } else { usize::from(files.max(1)) };
        let (rank, behind) = rest.split_at_mut(abreast.min(rest.len()));
        (rest, n) = (behind, n + 1);
        rank.sort_unstable_by_key(|m| (m.1, m.2));
        for m in rank.iter() {
            slots[usize::from(m.2)] = slot;
            slot += 1;
        }
    }
}

/// Fill the places of the fallen: the man behind steps up, and only where the
/// file has run out does the last man come round. `slots` come in order and keep
/// their men; places run from zero without gaps afterwards.
pub fn close_up(slots: &mut [u8], files: u8) {
    let files = usize::from(files.max(1));
    let mut held = [None; 256];
    for (n, s) in slots.iter().enumerate() {
        held[usize::from(*s)] = Some(n);
    }
    for place in 0..slots.len() {
        if held[place].is_some() {
            continue;
        }
        let behind = (place + files..256).step_by(files).find(|&p| held[p].is_some());
        let Some(from) = behind.or_else(|| (place..256).rev().find(|&p| held[p].is_some())) else { return };
        held[place] = held[from].take();
    }
    for (place, man) in held.iter().enumerate() {
        if let Some(n) = man {
            slots[*n] = place as u8;
        }
    }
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
            deepest = deepest.max(pitch(c.kind) * Fx::from_num(ranks(c.men, files) - 1));
        }
        depth += deepest + RANK_GAP;
    }
    if shape == Shape::Column {
        return in_file(companies, &out, at, facing);
    }
    out
}

/// The ground a company covers when it stands at its station.
#[derive(Clone, Copy, Debug)]
pub struct Plot {
    middle: V2,
    facing: u8,
    /// Half its front, and half its depth.
    half: V2,
}

impl Plot {
    pub fn of(kind: CompanyKind, men: i32, shape: Shape, s: &Station) -> Plot {
        let pitch = pitch(kind);
        let slots = (0..men.max(1)).map(|n| slot_offset(shape, n, men, s.files, pitch));
        let (mut wide, mut deep) = (Fx::ZERO, Fx::ZERO);
        for o in slots {
            (wide, deep) = (wide.max(o.x.abs()), deep.max(-o.y));
        }
        let middle = s.at.add(rotate(V2::new(Fx::ZERO, -deep / 2), s.facing));
        Plot { middle, facing: s.facing, half: V2::new(wide + pitch / 2, (deep + pitch) / 2) }
    }

    /// Two boxes are apart when a line along a side of one parts them.
    pub fn meets(&self, other: &Plot) -> bool {
        let off = other.middle.sub(self.middle);
        let dot = |a: V2, b: V2| a.x * b.x + a.y * b.y;
        let (ours, theirs) = (heading_axes(self.facing), heading_axes(other.facing));
        let reach = |p: &Plot, axes: (V2, V2), n: V2| p.half.y * dot(axes.0, n).abs() + p.half.x * dot(axes.1, n).abs();
        [ours.0, ours.1, theirs.0, theirs.1]
            .into_iter()
            .all(|n| dot(off, n).abs() < reach(self, ours, n) + reach(other, theirs, n))
    }
}

/// Tiles a company moves over at most to leave others their ground.
const ASIDE: i32 = 8;

/// The place nearest to `s` where a company stands clear of all in `taken`, or
/// `s` itself when they leave none. Beside them comes before behind them.
pub fn beside(kind: CompanyKind, men: i32, shape: Shape, s: Station, taken: &[Plot], open: impl Fn(V2) -> bool) -> Station {
    let here = Plot::of(kind, men, shape, &s);
    let clear = |to: &Station| {
        let plot = Plot { middle: here.middle.add(to.at.sub(s.at)), ..here };
        !taken.iter().any(|t| t.meets(&plot))
    };
    if clear(&s) {
        return s;
    }
    let mut spots: Vec<(i32, i32)> = (-ASIDE..=ASIDE).flat_map(|x| (-ASIDE..=ASIDE).map(move |y| (x, y))).collect();
    spots.retain(|&(x, y)| x * x + y * y <= ASIDE * ASIDE);
    spots.sort_by_key(|&(x, y)| (x * x + 2 * y * y, y > 0, y.abs(), x));
    spots
        .into_iter()
        .map(|(x, y)| Station { at: s.at.add(rotate(V2::new(Fx::from_num(x), Fx::from_num(y)), s.facing)), ..s })
        .find(|s| open(s.at) && clear(s))
        .unwrap_or(s)
}

/// Pace for each company of a line, so that a group standing together arrives
/// together: the last to come goes at the pace of the slowest or better, and
/// nobody dawdles below four fifths of that.
pub fn paces(companies: &[Muster], line: &[Station]) -> Vec<Fx> {
    let slowest = companies.iter().map(|c| company_def(c.kind).speed).min().unwrap_or(Fx::ZERO);
    let ways: Vec<(Fx, Fx)> = line
        .iter()
        .map(|s| {
            let c = companies.iter().find(|c| c.id == s.id);
            c.map_or((Fx::ZERO, slowest), |c| (dist(c.pos, s.at), company_def(c.kind).speed))
        })
        .collect();
    let near = ways.iter().map(|w| w.0).min().unwrap_or(Fx::ZERO);
    let far = ways.iter().map(|w| w.0).max().unwrap_or(Fx::ZERO);
    if far - near > TOGETHER {
        return ways.iter().map(|_| slowest).collect();
    }
    let time = ways.iter().map(|w| w.0 / w.1.min(slowest * 5 / 4)).max().unwrap_or(Fx::ZERO);
    ways.iter()
        .map(|&(way, own)| if time <= Fx::ZERO { slowest } else { (way / time).clamp(slowest * 4 / 5, own) })
        .collect()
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
                        assert!(dist(p, *q) > places(1, 2), "{shape:?}: {p:?} and {q:?}");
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

    #[test]
    fn men_told_to_turn_about_do_not_cross_each_other() {
        let stood: Vec<V2> = (0..12)
            .map(|s| slot_at(v(20, 20), 0, Shape::Line, s, 12, 6, places(1, 1)))
            .collect();
        let (mut order, mut slots) = (Vec::new(), Vec::new());
        // They stood facing +x and now face -x: the rear rank leads.
        dress(&stood, v(-1, 0), Shape::Line, 6, &mut order, &mut slots);
        let mut seen = slots.clone();
        seen.sort_unstable();
        assert_eq!(seen, (0..12).collect::<Vec<u8>>());
        assert!(slots[6..].iter().all(|s| *s < 6), "the rear rank does not lead: {slots:?}");
        let goal = |n: usize| slot_at(v(16, 20), 8, Shape::Line, i32::from(slots[n]), 12, 6, places(1, 1));
        for a in 0..12 {
            for b in 0..12 {
                let (from, to) = (stood[a].y - stood[b].y, goal(a).y - goal(b).y);
                assert!(from * to >= Fx::ZERO, "{a} and {b} cross");
            }
        }
    }

    #[test]
    fn a_group_that_stands_together_arrives_together() {
        let army = mixed();
        let line = battle_line(&army, v(40, 10), Some(0), Fx::ZERO, Shape::Line);
        let slowest = company_def(CompanyKind::Mangonel).speed;
        let times: Vec<Fx> = paces(&army, &line)
            .into_iter()
            .zip(&line)
            .map(|(pace, s)| {
                assert!(pace >= slowest * 4 / 5);
                dist(army.iter().find(|c| c.id == s.id).unwrap().pos, s.at) / pace
            })
            .collect();
        let (first, last) = (times.iter().min().unwrap(), times.iter().max().unwrap());
        assert!(*last - *first < Fx::from_num(4), "they straggle in: {times:?}");
    }

    #[test]
    fn the_man_behind_steps_into_a_gap() {
        // Twelve in two ranks of six lose the second man of the front.
        let mut slots: Vec<u8> = (0..12).filter(|s| *s != 1).collect();
        close_up(&mut slots, 6);
        assert_eq!(slots, [0, 2, 3, 4, 5, 6, 1, 8, 9, 10, 7]);
        let mut few = vec![3, 9];
        close_up(&mut few, 6);
        assert_eq!(few, [1, 0]);
    }

    #[test]
    fn companies_sent_one_by_one_to_a_place_stand_side_by_side() {
        let at = V2::new(Fx::from_num(50), Fx::from_num(50));
        let kinds = [CompanyKind::Knights, CompanyKind::Ram, CompanyKind::Knights, CompanyKind::Sergeants, CompanyKind::Crossbows];
        for facing in 0..crate::formation::HEADINGS as u8 {
            let mut taken: Vec<Plot> = Vec::new();
            for (n, kind) in kinds.into_iter().enumerate() {
                let men = i32::from(company_def(kind).men);
                let s = Station { id: n as u64, at, facing: (facing + n as u8) % crate::formation::HEADINGS as u8, files: default_files(men) };
                let s = beside(kind, men, Shape::Line, s, &taken, |_| true);
                let plot = Plot::of(kind, men, Shape::Line, &s);
                assert!(!taken.iter().any(|t| t.meets(&plot)), "{kind:?} stands in another's ranks");
                assert!(n > 0 || s.at == at, "the first stands where he was sent");
                taken.push(plot);
            }
        }
    }
}
