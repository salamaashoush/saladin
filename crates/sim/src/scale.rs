//! How many tiles things take, worked out while compiling from the real sizes in
//! `scale.toml`. A name that is not in the table does not compile.

use crate::math::Fx;

const TABLE: &[u8] = include_bytes!("scale.toml");
const TILE: i32 = cm("tile");

/// The numbers after `name =` at the start of a line.
const fn row(name: &str) -> [i32; 2] {
    let name = name.as_bytes();
    let mut at = 0;
    while at < TABLE.len() {
        let mut n = 0;
        while n < name.len() && at + n < TABLE.len() && TABLE[at + n] == name[n] {
            n += 1;
        }
        let whole = at + n < TABLE.len() && matches!(TABLE[at + n], b' ' | b'=');
        if n == name.len() && whole {
            return numbers(at + n);
        }
        while at < TABLE.len() && TABLE[at] != b'\n' {
            at += 1;
        }
        at += 1;
    }
    panic!("no such size in scale.toml")
}

const fn numbers(mut at: usize) -> [i32; 2] {
    let (mut out, mut n, mut inside) = ([0; 2], 0, false);
    while at < TABLE.len() && TABLE[at] != b'\n' {
        let c = TABLE[at];
        if c.is_ascii_digit() {
            out[n] = out[n] * 10 + (c - b'0') as i32;
            inside = true;
        } else if inside {
            n += 1;
            inside = false;
        }
        at += 1;
    }
    out
}

/// Real size in centimetres.
pub const fn cm(name: &str) -> i32 {
    row(name)[0]
}

const fn whole(cm: i32) -> i32 {
    let tiles = (cm + TILE / 2) / TILE;
    if tiles > 1 { tiles } else { 1 }
}

/// Tiles along a length, to the nearest whole one.
pub const fn tiles(name: &str) -> i32 {
    whole(cm(name))
}

/// Tiles of ground a building takes, along its front and in depth.
pub const fn ground(name: &str) -> (i32, i32) {
    let [front, depth] = row(name);
    (whole(front), whole(depth))
}

/// Tiles of a length, exactly.
pub const fn span(name: &str) -> Fx {
    Fx::from_bits(((cm(name) as i64) << 32) / TILE as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_come_from_the_table() {
        assert_eq!(cm("tile"), 300);
        assert_eq!(ground("gatehouse").1, 1, "a gate is as deep as the wall it stands in");
        assert_eq!(span("tile"), Fx::ONE);
        assert!(span("height") < Fx::ONE, "a man is shorter than a wall is thick");
    }

    #[test]
    fn what_a_wall_runs_through_has_a_middle_tile() {
        for name in ["tower", "great_tower", "gatehouse", "keep"] {
            assert_eq!(ground(name).0 % 2, 1, "{name}");
        }
    }
}
