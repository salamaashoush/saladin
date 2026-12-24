use saladin_sim::rng::Rng;
use std::time::Instant;

fn word(rng: &mut Rng) -> u64 {
    (u64::from(rng.next_u32()) << 32) | u64::from(rng.next_u32())
}

macro_rules! kernel {
    ($name:ident, $a:ident, $b:ident, $value:expr) => {
        fn $name(count: u64) -> u64 {
            let mut rng = Rng::new(4);
            let mut sum = 0u64;
            for _ in 0..count {
                let $a = word(&mut rng);
                let $b = word(&mut rng);
                sum = sum.wrapping_add($value);
            }
            sum
        }
    };
}

kernel!(addition, a, b, a.wrapping_add(b));
kernel!(subtraction, a, b, a.wrapping_sub(b));
kernel!(multiplication, a, b, a.wrapping_mul(b));
kernel!(division, a, b, a / (b | 1));
kernel!(remainder, a, b, a % (b | 1));
kernel!(signed_division, a, b, (a as i64).wrapping_div((b | 1) as i64) as u64);
kernel!(signed_remainder, a, b, (a as i64).wrapping_rem((b | 1) as i64) as u64);
kernel!(bitwise, a, b, (a & 0x5555555555555555) | (b & 0xaaaaaaaaaaaaaaaa));
kernel!(left_shift, a, b, a << (b & 63));
kernel!(right_shift, a, b, a >> (b & 63));
kernel!(signed_shift, a, b, ((a as i64) >> (b & 63)) as u64);
kernel!(comparison, a, b, u64::from(a < b));

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "u64_add".into());
    let count = std::env::args().nth(2).unwrap_or_else(|| "100000".into()).parse().unwrap();
    let start = Instant::now();
    let result = match mode.as_str() {
        "u64_add" => addition(count),
        "u64_sub" => subtraction(count),
        "u64_mul" => multiplication(count),
        "u64_div" => division(count),
        "u64_rem" => remainder(count),
        "i64_div" => signed_division(count),
        "i64_rem" => signed_remainder(count),
        "u64_bitwise" => bitwise(count),
        "u64_shl" => left_shift(count),
        "u64_shr" => right_shift(count),
        "i64_shr" => signed_shift(count),
        "u64_cmp" => comparison(count),
        _ => panic!("Unknown operator benchmark"),
    };
    println!("math {mode} {count} {result} {:.3} ms", start.elapsed().as_secs_f64() * 1000.0);
}
