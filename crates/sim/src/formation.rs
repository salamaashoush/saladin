use crate::math::{Fx, V2, dist2};

// Formations, facing and flanking, all on a 16-point compass. A heading is a
// `u8` index into a CONST table of unit vectors, so there is no trig anywhere
// and two peers cannot disagree about which way a man is looking.

pub const HEADINGS: usize = 16;

/// Unit vectors at 22.5-degree steps, counter-clockwise from +X.
pub const HEADING_DIRS: [V2; HEADINGS] = [
    V2::new(crate::fx!("1"), crate::fx!("0")),
    V2::new(crate::fx!("0.92388"), crate::fx!("0.38268")),
    V2::new(crate::fx!("0.70711"), crate::fx!("0.70711")),
    V2::new(crate::fx!("0.38268"), crate::fx!("0.92388")),
    V2::new(crate::fx!("0"), crate::fx!("1")),
    V2::new(crate::fx!("-0.38268"), crate::fx!("0.92388")),
    V2::new(crate::fx!("-0.70711"), crate::fx!("0.70711")),
    V2::new(crate::fx!("-0.92388"), crate::fx!("0.38268")),
    V2::new(crate::fx!("-1"), crate::fx!("0")),
    V2::new(crate::fx!("-0.92388"), crate::fx!("-0.38268")),
    V2::new(crate::fx!("-0.70711"), crate::fx!("-0.70711")),
    V2::new(crate::fx!("-0.38268"), crate::fx!("-0.92388")),
    V2::new(crate::fx!("0"), crate::fx!("-1")),
    V2::new(crate::fx!("0.38268"), crate::fx!("-0.92388")),
    V2::new(crate::fx!("0.70711"), crate::fx!("-0.70711")),
    V2::new(crate::fx!("0.92388"), crate::fx!("-0.38268")),
];

/// Nearest compass point to `dir`. Sixteen dot products, no division, no trig;
/// ties break to the lower index so every peer agrees.
pub fn heading_of(dir: V2) -> u8 {
    let mut best = 0u8;
    let mut best_dot = Fx::MIN;
    for (i, d) in HEADING_DIRS.iter().enumerate() {
        let dot = dir.x * d.x + dir.y * d.y;
        if dot > best_dot {
            best_dot = dot;
            best = i as u8;
        }
    }
    best
}

pub fn heading_dir(heading: u8) -> V2 {
    HEADING_DIRS[heading as usize % HEADINGS]
}

/// The march axis and the axis across the line, for a given heading.
pub fn heading_axes(heading: u8) -> (V2, V2) {
    let f = heading_dir(heading);
    (f, V2::new(f.y, -f.x))
}

/// Take a slot offset authored in local space (+Y along the march, +X to the
/// right of the line) into world space.
pub fn rotate(local: V2, heading: u8) -> V2 {
    let (f, r) = heading_axes(heading);
    V2::new(r.x * local.x + f.x * local.y, r.y * local.x + f.y * local.y)
}

/// Room a man has to himself in the ranks: nothing marches tighter than this.
pub const MIN_PITCH: Fx = crate::scale::span("order");
/// So many places in the ranks, as a length.
pub const fn places(over: i64, under: i64) -> Fx {
    Fx::from_bits(MIN_PITCH.to_bits() * over / under)
}

/// Breathing room on top of two bodies touching.
pub const PITCH_SLACK: Fx = places(1, 9);

/// Spacing a group of these radii can actually hold. Pitch is the
/// widest PAIR in the group, not the average.
pub fn formation_pitch(radii: &[Fx]) -> Fx {
    let (mut first, mut second) = (Fx::ZERO, Fx::ZERO);
    for &r in radii {
        if r > first {
            second = first;
            first = r;
        } else if r > second {
            second = r;
        }
    }
    if radii.len() == 1 {
        second = first;
    }
    (first + second + PITCH_SLACK).max(MIN_PITCH)
}

// ── facing ───────────────────────────────────────────────────────────────────

/// Half-width of the frontal arc, as the cosine of the angle: 0.5 == 60 degrees
/// either side of where the man is looking.
pub const FRONT_COS: Fx = crate::fx!("0.5");
/// Behind this cosine the blow lands on the back — the rear attack.
pub const REAR_COS: Fx = crate::fx!("-0.5");

/// Cosine-squared compare against a threshold, without a square root: the whole
/// point of `dist2` discipline applied to angles.
fn arc_cmp(heading: u8, at: V2, from: V2, cos_t: Fx, want_front: bool) -> bool {
    let rel = V2::new(from.x - at.x, from.y - at.y);
    let d2 = dist2(at, from);
    if d2 <= Fx::ZERO {
        return want_front;
    }
    let f = heading_dir(heading);
    let dot = rel.x * f.x + rel.y * f.y;
    let rhs = cos_t * cos_t * d2;
    if want_front {
        dot > Fx::ZERO && dot * dot >= rhs
    } else {
        dot < Fx::ZERO && dot * dot >= rhs
    }
}

/// Is the blow coming at the face of a man at `at` looking along `heading`?
pub fn is_frontal(heading: u8, at: V2, from: V2) -> bool {
    arc_cmp(heading, at, from, FRONT_COS, true)
}

/// Is it coming at his back?
pub fn is_rear(heading: u8, at: V2, from: V2) -> bool {
    arc_cmp(heading, at, from, REAR_COS, false)
}

/// Everything that is neither.
pub fn is_flank(heading: u8, at: V2, from: V2) -> bool {
    !is_frontal(heading, at, from) && !is_rear(heading, at, from)
}

/// Damage multiplier for where the blow landed. A rear attack beats a frontal
/// one, and that is the whole reason position is worth manoeuvring for.
pub const FLANK_MULT: Fx = crate::fx!("1.25");
pub const REAR_MULT: Fx = crate::fx!("1.5");

pub fn facing_multiplier(heading: u8, at: V2, from: V2) -> Fx {
    if is_rear(heading, at, from) {
        REAR_MULT
    } else if is_frontal(heading, at, from) {
        Fx::ONE
    } else {
        FLANK_MULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: &str, y: &str) -> V2 {
        V2::new(Fx::lit(x), Fx::lit(y))
    }

    #[test]
    fn the_compass_is_a_compass() {
        for (i, d) in HEADING_DIRS.iter().enumerate() {
            let len2 = d.x * d.x + d.y * d.y;
            assert!((len2 - Fx::ONE).abs() < crate::fx!("0.0001"), "heading {i} is not a unit vector");
            assert_eq!(heading_of(*d), i as u8, "heading {i} does not round-trip");
        }
        assert_eq!(heading_of(V2::new(crate::fx!("5"), crate::fx!("0"))), 0);
        assert_eq!(heading_of(V2::new(crate::fx!("0"), crate::fx!("-9"))), 12);
        // rotation preserves length, so a slot never drifts with the heading
        let local = V2::new(crate::fx!("3"), crate::fx!("-2"));
        for h in 0..HEADINGS as u8 {
            let w = rotate(local, h);
            let l2 = w.x * w.x + w.y * w.y;
            assert!((l2 - crate::fx!("13")).abs() < crate::fx!("0.001"), "heading {h} stretched a slot");
        }
    }

    #[test]
    fn a_siege_train_gets_enough_room_to_stand_in() {
        let radii = [crate::fx!("0.5"), crate::fx!("0.45")];
        let pitch = formation_pitch(&radii);
        assert!(pitch >= radii[0] + radii[1], "a ram and a mangonel overlap at {pitch}");
        // two rams need more room than two archers
        let rams = [crate::fx!("0.5"); 2];
        let archers = [crate::fx!("0.24"); 2];
        assert!(formation_pitch(&rams) > formation_pitch(&archers));
        // and a lone unit still gets a real pitch
        assert!(formation_pitch(&[crate::fx!("0.24")]) >= MIN_PITCH);
    }

    #[test]
    fn a_blow_from_behind_lands_harder_than_one_to_the_face() {
        let man = at("10", "10");
        let east = 0u8; // looking along +X
        assert!(is_frontal(east, man, at("14", "10")));
        assert!(is_rear(east, man, at("6", "10")));
        assert!(is_flank(east, man, at("10", "14")));
        assert!(facing_multiplier(east, man, at("6", "10")) > facing_multiplier(east, man, at("10", "14")));
        assert!(facing_multiplier(east, man, at("10", "14")) > facing_multiplier(east, man, at("14", "10")));
        assert_eq!(facing_multiplier(east, man, at("14", "10")), Fx::ONE);
        // exactly three sectors, and every direction lands in one of them
        for h in 0..HEADINGS as u8 {
            for (k, d) in HEADING_DIRS.iter().enumerate() {
                let p = V2::new(man.x + d.x * crate::fx!("3"), man.y + d.y * crate::fx!("3"));
                let n = [is_frontal(h, man, p), is_rear(h, man, p), is_flank(h, man, p)]
                    .iter()
                    .filter(|b| **b)
                    .count();
                assert_eq!(n, 1, "heading {h} vs bearing {k} fell in {n} sectors");
            }
        }
    }
}
