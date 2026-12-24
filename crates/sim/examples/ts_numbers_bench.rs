use saladin_sim::rng::Rng;
use std::time::Instant;

macro_rules! integers {
    ($name:ident, $a:ident, $b:ident, $value:expr) => {
        fn $name(count: u64) -> f64 {
            let mut rng = Rng::new(4);
            let mut sum = 0u32;
            for _ in 0..count {
                let $a = rng.next_u32() as i32;
                let $b = rng.next_u32() as i32;
                sum = sum.wrapping_add($value as u32);
            }
            f64::from(sum)
        }
    };
}

macro_rules! floats {
    ($name:ident, $a:ident, $b:ident, $value:expr) => {
        fn $name(count: u64) -> f64 {
            let mut rng = Rng::new(4);
            let mut sum = 0.0;
            for _ in 0..count {
                let $a = (u64::from(rng.next_u32()) + 1) as f64 / 4096.0;
                let $b = (u64::from(rng.next_u32()) + 1) as f64 / 8192.0;
                sum += $value;
            }
            sum
        }
    };
}

integers!(imul, a, b, a.wrapping_mul(b));
integers!(integer_division, a, b, a.wrapping_div(b | 1));
integers!(integer_remainder, a, b, a.wrapping_rem(b | 1));
floats!(addition, a, b, a + b);
floats!(multiplication, a, b, a * b);
floats!(division, a, b, a / b);
floats!(remainder, a, b, a % b);
floats!(roots, a, b, (a + b).sqrt());
floats!(rounding, a, b, (a - b + 0.5).floor());
floats!(minmax, a, b, (a - b).max(a.min(b)));

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "i32_imul".into());
    let count = std::env::args().nth(2).unwrap_or_else(|| "100000".into()).parse().unwrap();
    let start = Instant::now();
    let result = match mode.as_str() {
        "i32_imul" => imul(count),
        "i32_div" => integer_division(count),
        "i32_rem" => integer_remainder(count),
        "f64_add" => addition(count),
        "f64_mul" => multiplication(count),
        "f64_div" => division(count),
        "f64_rem" => remainder(count),
        "f64_sqrt" => roots(count),
        "f64_round" => rounding(count),
        "f64_minmax" => minmax(count),
        _ => panic!("Unknown number benchmark"),
    };
    let elapsed = start.elapsed().as_secs_f64() * 1000.0;
    println!("math {mode} {count} {} {elapsed:.3} ms", result.to_bits());
}
