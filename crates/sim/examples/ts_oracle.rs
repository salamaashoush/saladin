use saladin_sim::farming::{field_cap, field_growth, harvest_standing, lodge_loss};
use saladin_sim::math::{Fnv1a, Fx, V2, fx_sqrt, step_toward};
use saladin_sim::rng::{Rng, hash2_u32, mix_seed};
use saladin_sim::supply;

fn main() {
    let edges = [i64::MIN, i64::MIN + 1, -4294967297, -4294967296, -2147483648,
        -1, 0, 1, 2147483648, 4294967295, 4294967296, i64::MAX];
    for a in edges {
        let x = Fx::from_bits(a);
        for b in edges {
            let y = Fx::from_bits(b);
            println!("math {a} {b} {} {} {}", x.wrapping_add(y).to_bits(),
                x.wrapping_sub(y).to_bits(), x.wrapping_mul(y).to_bits());
            if b != 0 {
                println!("div {}", x.wrapping_div(y).to_bits());
            }
        }
        println!("sqrt {a} {}", fx_sqrt(x.max(Fx::ZERO)).to_bits());
        if x > Fx::MIN + Fx::ONE && x < Fx::MAX - Fx::ONE {
            println!("round {a} {} {} {}", x.floor().to_num::<i64>(),
                x.ceil().to_num::<i64>(), x.round().to_num::<i64>());
        }
    }
    let mut rng = Rng::new(0xfffffff0);
    let mut hash = Fnv1a::default();
    let mut pos = V2::ZERO;
    let step = saladin_sim::fx!("0.175");
    let eps = saladin_sim::fx!("0.05");
    for tick in 0..2048 {
        let word = rng.next_u32();
        let x = rng.range_i32(-384, 384);
        let y = rng.range_i32(-384, 384);
        let target = V2::new(Fx::from_num(x), Fx::from_num(y));
        let moved = step_toward(pos, target, step, eps);
        pos = moved.pos;
        hash.write_v2(pos);
        hash.write_u64(word as u64);
        println!("tick {tick} {word} {} {} {} {} {} {}", hash2_u32(x, y, word),
            mix_seed(word, tick), pos.x.to_bits(), pos.y.to_bits(), moved.arrived, hash.0);
    }
    for n in -10..=100 {
        let soil = Fx::from_num(n) / Fx::from_num(100);
        let cap = field_cap(soil);
        for hands in -1..=10 {
            println!("farm {n} {hands} {cap} {} {} {}", field_growth(hands, cap, 0),
                field_growth(hands, cap, 3), lodge_loss(cap));
        }
        for rem in 0..=cap {
            hash.write_u64(u64::from(harvest_standing(rem, cap)));
        }
    }
    println!("harvest {}", hash.0);
    for distance in -1..=400 {
        let strain = supply::strain(Fx::from_num(distance));
        let bill = supply::supply_bill(strain * Fx::from_num(20));
        for food in [0, 1, 5, 500] {
            let result = supply::apply_supply(food, bill);
            println!("supply {distance} {food} {} {} {} {} {} {} {}", strain.to_bits(),
                bill.to_bits(), result.food, result.ration.to_bits(),
                supply::morale_ceiling(result.ration).to_bits(),
                supply::fatigue_ticks(result.ration),
                supply::deserts(saladin_sim::fx!("0.2"), saladin_sim::fx!("0.8"), result.ration));
        }
    }
    for soldiers in 0..100 {
        println!("reserve {soldiers} {}", supply::campaign_reserve(soldiers));
    }
}
