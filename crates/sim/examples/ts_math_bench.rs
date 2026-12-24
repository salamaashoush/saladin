use saladin_sim::math::{Fnv1a, Fx, V2, fx_sqrt, step_toward};
use saladin_sim::rng::Rng;
use std::time::Instant;

fn multiply(count: u64) -> u64 {
    let mut rng = Rng::new(4);
    let mut sum = Fx::ZERO;
    for _ in 0..count {
        sum = sum.wrapping_add(rng.next_fx().wrapping_mul(rng.next_fx()));
    }
    sum.to_bits() as u64
}

fn divide(count: u64) -> u64 {
    let mut rng = Rng::new(4);
    let mut sum = Fx::ZERO;
    for _ in 0..count {
        let a = Fx::from_num(rng.range_i32(1, 1000));
        let b = Fx::from_num(rng.range_i32(1, 99)).wrapping_add(rng.next_fx());
        sum = sum.wrapping_add(a.wrapping_div(b));
    }
    sum.to_bits() as u64
}

fn roots(count: u64) -> u64 {
    let mut rng = Rng::new(4);
    let mut sum = Fx::ZERO;
    for _ in 0..count {
        sum = sum.wrapping_add(fx_sqrt(Fx::from_num(rng.range_i32(1, 1000000)).wrapping_add(rng.next_fx())));
    }
    sum.to_bits() as u64
}

fn vectors(count: u64) -> u64 {
    let mut rng = Rng::new(4);
    let mut sum = Fx::ZERO;
    let step = Fx::from_bits(3221225472);
    let eps = Fx::from_bits(214748364);
    for _ in 0..count {
        let pos = V2::new(Fx::from_num(rng.range_i32(0, 383)), Fx::from_num(rng.range_i32(0, 383)));
        let target = V2::new(Fx::from_num(rng.range_i32(0, 383)), Fx::from_num(rng.range_i32(0, 383)));
        let moved = step_toward(pos, target, step, eps);
        sum = sum.wrapping_add(moved.pos.x.wrapping_add(moved.pos.y));
    }
    sum.to_bits() as u64
}

fn random(count: u64) -> u64 {
    let mut rng = Rng::new(4);
    let mut sum = 0u32;
    for _ in 0..count {
        sum = sum.wrapping_add(rng.next_u32());
    }
    u64::from(sum)
}

fn hashes(count: u64) -> u64 {
    let mut rng = Rng::new(4);
    let mut hash = Fnv1a::default();
    for _ in 0..count {
        hash.write_u64((u64::from(rng.next_u32()) << 32) | u64::from(rng.next_u32()));
    }
    hash.0
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "multiply".into());
    let count = std::env::args().nth(2).unwrap_or_else(|| "100000".into()).parse().unwrap();
    let start = Instant::now();
    let result = match mode.as_str() {
        "multiply" => multiply(count),
        "divide" => divide(count),
        "sqrt" => roots(count),
        "vectors" => vectors(count),
        "rng" => random(count),
        "hash" => hashes(count),
        _ => panic!("Unknown math benchmark"),
    };
    println!("math {mode} {count} {result} {:.3} ms", start.elapsed().as_secs_f64() * 1000.0);
}
