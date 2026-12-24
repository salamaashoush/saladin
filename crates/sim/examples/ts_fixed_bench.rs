use saladin_sim::math::Fx;
use std::time::Instant;

fn main() {
    let count: u64 = std::env::args().nth(1).unwrap_or_else(|| "100000".into()).parse().unwrap();
    let mut value = Fx::from_num(3);
    let gain = Fx::from_bits(4290672329);
    let delta = Fx::from_bits(751619277);
    let scale = Fx::from_num(7);
    let start = Instant::now();
    for _ in 0..count {
        value = value.wrapping_mul(gain).wrapping_add(delta.wrapping_div(scale));
    }
    println!("fixed {count} {} {:.3} ms", value.to_bits(), start.elapsed().as_secs_f64() * 1000.0);
}
