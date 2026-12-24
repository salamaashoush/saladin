//! Banks run through the middle of tiles, so a way has to be clear as a line and
//! not only tile by tile.

use saladin_sim::pathfinding::*;
use saladin_sim::*;

struct Bank<P, C> {
    pass: P,
    clear: C,
    dear: i32,
}

impl<P: Fn(i32, i32) -> bool, C: Fn(V2, V2) -> bool> Ground for Bank<P, C> {
    fn size(&self) -> i32 {
        32
    }
    fn open(&self, t: Tile, _: Layer) -> bool {
        (self.pass)(t.tx, t.ty)
    }
    fn cost(&self, t: Tile, _: Layer) -> Fx {
        if t.tx == self.dear { Fx::from_num(100) } else { ONE }
    }
    fn clear(&self, a: V2, b: V2, _: Layer) -> bool {
        clear_straight_line(&self.pass, a, b) && (self.clear)(a, b)
    }
    fn joined(&self, a: Tile, b: Tile, layer: Layer) -> bool {
        self.clear(a.centre(), b.centre(), layer)
    }
}

fn walk(ground: &impl Ground, from: V2, to: V2) {
    let way = AStar::new().search(ground, Spot::ground(from), Spot::ground(to), 5000);
    assert!(way.whole, "{way:?}");
    assert_eq!(way.points.last(), Some(&Spot::ground(to)));
    for leg in way.points.windows(2) {
        assert!(ground.clear(leg[0].at, leg[1].at, Layer::Ground), "a leg crosses the bank: {leg:?}");
    }
}

#[test]
fn a_way_never_visits_the_middle_of_a_tile_it_cannot_reach() {
    let obstacle = V2::new(fx!("10.6"), fx!("10.6"));
    let clear = |a: V2, b: V2| {
        let (d, v) = (b.sub(a), obstacle.sub(a));
        let t = if d.len2() > ZERO { ((v.x * d.x + v.y * d.y) / d.len2()).clamp(ZERO, ONE) } else { ZERO };
        dist2(a.add(d.scale(t)), obstacle) > fx!("0.0144")
    };
    let pass = |x, y| matches!((x, y), (10, 10) | (11, 10) | (11, 11));
    let from = V2::new(fx!("10.8"), fx!("10.8"));
    walk(&Bank { pass, clear, dear: 11 }, from, V2::new(fx!("11.5"), fx!("11.5")));
}

#[test]
fn two_points_of_one_tile_can_have_a_bank_between_them() {
    let (from, to) = (V2::new(fx!("10.61"), fx!("10.69")), V2::new(fx!("10.69"), fx!("10.61")));
    let depth = |p: V2| ONE - fx!("46") * (p.x - fx!("10.5")).max(ZERO) * (p.y - fx!("10.5")).max(ZERO);
    let clear = |a: V2, b: V2| {
        (0..=128).all(|i| depth(a.add(b.sub(a).scale(Fx::from_num(i) / fx!("128")))) > ZERO)
    };
    assert!(!clear(from, to));
    let pass = |x, y| matches!((x, y), (10, 10) | (11, 10) | (10, 11));
    walk(&Bank { pass, clear, dear: -1 }, from, to);
}

#[test]
fn a_hair_across_an_edge_still_counts_as_the_other_tile() {
    for epsilon in [Fx::from_bits(1), fx!("0.000001")] {
        let from = V2::new(Fx::from_num(10) + epsilon, fx!("10.2"));
        let to = V2::new(Fx::from_num(10) - epsilon, fx!("10.8"));
        assert!(clear_straight_line(&|x, y| y == 10 && (x == 9 || x == 10), from, to));
        assert!(!clear_straight_line(&|x, y| y == 10 && x == 10, from, to));
    }
}
