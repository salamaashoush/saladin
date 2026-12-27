//! Leading a line of battle. Each captain is told what the field looks like and
//! answers with one thing to do for every company under him.

use crate::companies::{CompanyKind, Role, company_def};
use crate::formation::heading_of;
use crate::math::{Fx, V2, dist2};

/// A friendly company in the fight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Friend {
    pub id: u64,
    pub kind: CompanyKind,
    pub at: V2,
    pub men: i32,
    /// Courage from zero to one hundred.
    pub nerve: i32,
    pub broken: bool,
    /// It may charge or feign now.
    pub fresh: bool,
    /// Kept out of the first clash.
    pub second: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foe {
    pub id: u64,
    pub kind: CompanyKind,
    pub at: V2,
    pub men: i32,
    /// Tiles a second it is moving.
    pub going: V2,
}

/// What the captain is there to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stance {
    /// Go and break them.
    Press,
    /// Keep this ground and let them come.
    Stand,
    /// Get away in good order.
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// Go on with whatever it is doing.
    Keep,
    Hold { at: V2, facing: u8 },
    Brace { at: V2, facing: u8 },
    Strike { foe: u64 },
    Charge { foe: u64 },
    /// Ride round to here without stopping to fight.
    Swing { at: V2 },
    Back { to: V2 },
}

pub struct Field<'a> {
    pub stance: Stance,
    /// Where the line stands or falls back to.
    pub post: V2,
    pub refuge: V2,
    pub ours: &'a [Friend],
    pub foes: &'a [Foe],
    /// Out of a hundred: how much of a commander's craft he has.
    pub craft: u8,
}

/// Tiles within which two companies are in a fight.
const CLASH: i32 = 4;
/// Horse this near is about to hit.
const RIDDEN: i32 = 14;
/// Nerve below which a company is taken out while it still obeys.
const SHAKEN: i32 = 28;
/// How far behind the line bows and the reserve stand.
const BEHIND: i32 = 4;
const RESERVE: i32 = 8;
const CHARGE_NEAR: i32 = 5;
const CHARGE_FAR: i32 = 14;

fn near(a: V2, b: V2, tiles: i32) -> bool {
    dist2(a, b) <= Fx::from_num(tiles * tiles)
}

fn toward(from: V2, to: V2) -> V2 {
    let d = to.sub(from);
    let len = d.len();
    if len > Fx::ZERO { d.scale(Fx::ONE / len) } else { V2::new(Fx::ONE, Fx::ZERO) }
}

fn middle(all: impl Iterator<Item = (V2, i32)>) -> Option<V2> {
    let (mut sum, mut n) = (V2::ZERO, 0);
    for (p, men) in all {
        sum = sum.add(p.scale(Fx::from_num(men)));
        n += men;
    }
    (n > 0).then(|| V2::new(sum.x / i64::from(n), sum.y / i64::from(n)))
}

/// How well a man of one kind does against another, by the tables.
fn suits(kind: CompanyKind, foe: CompanyKind) -> Fx {
    use super::odds::{Band, power};
    let (a, b) = ([Band::whole(kind, 10)], [Band::whole(foe, 10)]);
    power(&a, &b) / power(&b, &a).max(crate::fx!("0.1"))
}

/// The middle of the line, the way it faces and the way it runs.
#[derive(Clone, Copy)]
struct Front {
    line: V2,
    ahead: V2,
    across: V2,
}

pub fn lead(f: &Field, out: &mut Vec<(u64, Move)>) {
    out.clear();
    let Some(them) = middle(f.foes.iter().map(|e| (e.at, e.men))) else {
        out.extend(f.ours.iter().map(|c| (c.id, Move::Keep)));
        return;
    };
    let role = |c: &Friend| company_def(c.kind).role;
    let foot = || f.ours.iter().filter(|c| !c.broken && role(c) == Role::Foot);
    let us = middle(foot().map(|c| (c.at, c.men)))
        .or(middle(f.ours.iter().map(|c| (c.at, c.men))))
        .unwrap_or(f.post);
    let line = if f.stance == Stance::Stand { f.post } else { us };
    let ahead = toward(line, them);
    let across = V2::new(ahead.y, -ahead.x);
    let front = Front { line, ahead, across };
    let facing = heading_of(ahead);
    let clashed = f.foes.iter().any(|e| foot().any(|c| near(c.at, e.at, CLASH)));
    let strained = clashed && foot().any(|c| !c.second && c.nerve < 55);
    let mut taken: Vec<(u64, u8)> = Vec::new();
    let beside = |place: &mut i32, spread: i32| {
        // Middle first, then right and left in turn.
        let k = (*place + 1) / 2 * if *place % 2 == 1 { 1 } else { -1 };
        *place += 1;
        across.scale(Fx::from_num(k * spread))
    };
    let (mut in_line, mut in_reserve, mut wings) = (0, 0, [0; 2]);
    let mut slot = |spread: i32| beside(&mut in_line, spread);
    for c in f.ours {
        let def = company_def(c.kind);
        let closest = f.foes.iter().min_by_key(|e| (dist2(e.at, c.at), e.id)).expect("somebody is there");
        let rider = f
            .foes
            .iter()
            .filter(|e| company_def(e.kind).role == Role::Horse && near(e.at, c.at, RIDDEN))
            .min_by_key(|e| (dist2(e.at, c.at), e.id));
        let act = if c.broken {
            Move::Keep
        } else if f.stance == Stance::Leave {
            // Spears turn on horse that rides them down; everybody else runs.
            match rider {
                Some(e) if def.braces && near(e.at, c.at, 6) => {
                    Move::Brace { at: c.at, facing: heading_of(toward(c.at, e.at)) }
                }
                _ => Move::Back { to: f.refuge },
            }
        } else if c.nerve < SHAKEN && f.craft >= 40 {
            let away = toward(them, c.at);
            Move::Back { to: c.at.add(away.scale(Fx::from_num(12))) }
        } else {
            match def.role {
                Role::Engine | Role::Hull => {
                    if near(closest.at, c.at, 8) { Move::Back { to: line.sub(ahead.scale(Fx::from_num(6))) } } else { Move::Keep }
                }
                Role::Missile => {
                    let menaced = rider.is_some_and(|e| near(e.at, c.at, 8)) || near(closest.at, c.at, 3);
                    let shielded = foot().count() > 0;
                    let post = line.sub(ahead.scale(Fx::from_num(BEHIND))).add(slot(5));
                    if menaced && shielded && f.craft >= 40 {
                        Move::Hold { at: post, facing }
                    } else {
                        // The softest thing in reach; else forward with the line.
                        let reach = def.range + Fx::from_num(3);
                        let mark = f
                            .foes
                            .iter()
                            .filter(|e| dist2(e.at, c.at) <= reach * reach)
                            .max_by_key(|e| (suits(c.kind, e.kind), std::cmp::Reverse(e.id)));
                        match mark {
                            Some(e) => Move::Strike { foe: e.id },
                            None if f.stance == Stance::Press => Move::Strike { foe: closest.id },
                            None => Move::Hold { at: post, facing },
                        }
                    }
                }
                Role::Foot if c.second && !strained && f.craft >= 40 => {
                    Move::Hold { at: line.sub(ahead.scale(Fx::from_num(RESERVE))).add(beside(&mut in_reserve, 6)), facing }
                }
                Role::Foot => {
                    let coming = rider.is_some_and(|e| {
                        let d = c.at.sub(e.at);
                        (e.going.x * d.x + e.going.y * d.y) > Fx::ZERO && company_def(e.kind).charge > Fx::ONE
                    });
                    if let Some(e) = rider.filter(|_| def.braces && coming && f.craft >= 40) {
                        Move::Brace { at: c.at, facing: heading_of(toward(c.at, e.at)) }
                    } else if f.stance == Stance::Stand && !near(closest.at, c.at, CLASH + 2) {
                        Move::Hold { at: line.add(slot(6)), facing }
                    } else {
                        Move::Strike { foe: pick(c, f.foes, &mut taken) }
                    }
                }
                Role::Horse => ride(c, f, front, clashed, closest, &mut wings),
            }
        };
        out.push((c.id, act));
    }
}

/// The foe this company should meet: near, a good match, and not already met by
/// two others.
fn pick(c: &Friend, foes: &[Foe], taken: &mut Vec<(u64, u8)>) -> u64 {
    let held = |id: u64| taken.iter().find(|t| t.0 == id).map_or(0, |t| t.1);
    let best = foes
        .iter()
        .map(|e| {
            let far = e.at.sub(c.at).len();
            let match_ = suits(c.kind, e.kind).min(Fx::from_num(3));
            (match_ * 4 - far - Fx::from_num(held(e.id)) * 3, std::cmp::Reverse(e.id))
        })
        .max()
        .expect("somebody is there");
    let id = best.1.0;
    match taken.iter_mut().find(|t| t.0 == id) {
        Some(t) => t.1 += 1,
        None => taken.push((id, 1)),
    }
    id
}

/// `wings` counts the riders already posted right and left of the line.
fn ride(c: &Friend, f: &Field, front: Front, clashed: bool, closest: &Foe, wings: &mut [i32; 2]) -> Move {
    let Front { line, ahead, across } = front;
    let def = company_def(c.kind);
    let shoots = def.range > Fx::from_num(2);
    let faces = |e: &Foe| toward(e.at, line);
    // Set spears looking this way are no place for a horse.
    let set = |e: &Foe| {
        let from = toward(e.at, c.at);
        let front = faces(e);
        company_def(e.kind).braces && from.x * front.x + from.y * front.y > crate::fx!("0.3")
    };
    if shoots {
        // Never let heavy horse or a line of spears come to grips.
        let hunter = f.foes.iter().find(|e| {
            let d = company_def(e.kind);
            d.range < Fx::from_num(2) && near(e.at, c.at, if d.role == Role::Horse { 7 } else { 3 })
        });
        if let Some(e) = hunter.filter(|_| f.craft >= 40) {
            return Move::Back { to: c.at.add(toward(e.at, c.at).scale(Fx::from_num(10))) };
        }
        let mark = f.foes.iter().max_by_key(|e| {
            (suits(c.kind, e.kind) * 3 - e.at.sub(c.at).len() / 2, std::cmp::Reverse(e.id))
        });
        return Move::Strike { foe: mark.map_or(closest.id, |e| e.id) };
    }
    // Heavy horse waits for the lines to meet, then rides at what cannot face it.
    let mark = f
        .foes
        .iter()
        .filter(|e| !set(e))
        .map(|e| {
            let role = company_def(e.kind).role;
            let busy = f.ours.iter().any(|o| o.id != c.id && near(o.at, e.at, CLASH));
            let worth = match role {
                Role::Missile => 14,
                Role::Engine => 10,
                Role::Horse => 6,
                _ if busy => 8,
                _ => 2,
            };
            (Fx::from_num(worth) - e.at.sub(c.at).len() / 3, std::cmp::Reverse(e.id), e)
        })
        .max_by_key(|m| (m.0, m.1))
        .map(|m| m.2);
    let alone = f.ours.iter().all(|o| o.broken || company_def(o.kind).role == Role::Horse);
    let go = clashed || alone || near(closest.at, c.at, CLASH) || f.craft < 40;
    match mark {
        Some(e) if go => {
            if c.fresh && !near(e.at, c.at, CHARGE_NEAR) && near(e.at, c.at, CHARGE_FAR) {
                Move::Charge { foe: e.id }
            } else {
                Move::Strike { foe: e.id }
            }
        }
        None if go => {
            // Every one of them has its spears this way: round the end of the line.
            let side = across.x * (c.at.x - line.x) + across.y * (c.at.y - line.y);
            let hand = if side >= Fx::ZERO { Fx::ONE } else { -Fx::ONE };
            let far = closest.at.add(across.scale(hand * 12)).add(ahead.scale(Fx::from_num(8)));
            Move::Swing { at: far }
        }
        _ => {
            let side = across.x * (c.at.x - line.x) + across.y * (c.at.y - line.y);
            let (hand, wing) = if side >= Fx::ZERO { (Fx::ONE, &mut wings[0]) } else { (-Fx::ONE, &mut wings[1]) };
            // Each a place further out than the last.
            let out = Fx::from_num(11 + *wing * 5);
            *wing += 1;
            let wing = line.add(across.scale(hand * out)).sub(ahead.scale(Fx::from_num(3)));
            Move::Hold { at: wing, facing: heading_of(ahead) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CompanyKind::*;

    fn v(x: i32, y: i32) -> V2 {
        V2::new(Fx::from_num(x), Fx::from_num(y))
    }

    fn friend(id: u64, kind: CompanyKind, x: i32, y: i32) -> Friend {
        Friend { id, kind, at: v(x, y), men: 10, nerve: 90, broken: false, fresh: true, second: false }
    }

    fn foe(id: u64, kind: CompanyKind, x: i32, y: i32) -> Foe {
        Foe { id, kind, at: v(x, y), men: 10, going: V2::ZERO }
    }

    fn led(stance: Stance, ours: &[Friend], foes: &[Foe]) -> Vec<Move> {
        let mut out = Vec::new();
        lead(&Field { stance, post: v(0, 0), refuge: v(-60, 0), ours, foes, craft: 100 }, &mut out);
        out.into_iter().map(|o| o.1).collect()
    }

    #[test]
    fn spears_set_against_horse_that_is_coming_and_bows_get_behind_them() {
        let horse = Foe { going: v(-4, 0), ..foe(9, Knights, 7, 0) };
        let m = led(Stance::Stand, &[friend(1, SpearGuard, 0, 0), friend(2, Archers, 1, 2)], &[horse]);
        assert!(matches!(m[0], Move::Brace { facing: 0, .. }), "{m:?}");
        assert!(matches!(m[1], Move::Hold { at, .. } if at.x < 0), "{m:?}");
    }

    #[test]
    fn knights_wait_for_the_clash_and_then_charge_the_bows() {
        let foes = [foe(8, SpearGuard, 12, 0), foe(9, Archers, 17, 5)];
        let knights = friend(2, Knights, 6, 10);
        let m = led(Stance::Press, &[friend(1, Sergeants, 0, 0), knights], &foes);
        assert!(matches!(m[1], Move::Hold { .. }), "{m:?}");
        let m = led(Stance::Press, &[friend(1, Sergeants, 9, 0), knights], &foes);
        assert_eq!(m[1], Move::Charge { foe: 9 });
    }

    #[test]
    fn no_two_companies_wait_on_one_spot() {
        let held = |kind| Friend { second: true, ..friend(3, kind, -8, 0) };
        let ours = [
            friend(1, Sergeants, 0, 0),
            friend(2, Knights, 6, 10),
            friend(4, Knights, 6, 11),
            friend(5, Knights, 6, 12),
            held(Sergeants),
            Friend { id: 6, ..held(Sergeants) },
        ];
        let m = led(Stance::Stand, &ours, &[foe(8, SpearGuard, 40, 0)]);
        let posts: Vec<V2> = m.iter().filter_map(|m| if let Move::Hold { at, .. } = m { Some(*at) } else { None }).collect();
        assert_eq!(posts.len(), ours.len(), "{m:?}");
        let near = |n: usize| posts[n + 1..].iter().any(|p| near(*p, posts[n], 4));
        assert!(!(0..posts.len()).any(near), "{posts:?}");
    }

    #[test]
    fn horse_never_rides_onto_set_spears_from_the_front() {
        let foes = [foe(8, SpearGuard, 10, 0)];
        let m = led(Stance::Press, &[friend(2, Mamluks, 0, 0)], &foes);
        assert!(matches!(m[0], Move::Swing { .. }), "{m:?}");
    }

    #[test]
    fn a_shaken_company_is_taken_out_and_a_reserve_goes_in() {
        let mut worn = friend(1, SpearGuard, 9, 0);
        worn.nerve = 20;
        let reserve = Friend { second: true, ..friend(2, SpearGuard, 0, 0) };
        let m = led(Stance::Press, &[worn, reserve], &[foe(9, Sergeants, 11, 0)]);
        assert!(matches!(m[0], Move::Back { .. }), "{m:?}");
        assert_eq!(m[1], Move::Strike { foe: 9 });
        worn.nerve = 90;
        let m = led(Stance::Press, &[worn, reserve], &[foe(9, Sergeants, 11, 0)]);
        assert!(matches!(m[1], Move::Hold { .. }), "{m:?}");
    }

    #[test]
    fn horse_archers_keep_out_of_reach_of_knights() {
        let m = led(Stance::Press, &[friend(1, Turkmens, 0, 0)], &[foe(9, Knights, 5, 0)]);
        assert!(matches!(m[0], Move::Back { to } if to.x < 0), "{m:?}");
    }

    #[test]
    fn everyone_goes_home_when_told_to_leave() {
        let m = led(Stance::Leave, &[friend(1, Archers, 0, 0), friend(2, Knights, 0, 4)], &[foe(9, Sergeants, 9, 0)]);
        assert!(m.iter().all(|m| matches!(m, Move::Back { to } if to.x == -60)));
    }
}
