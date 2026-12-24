#[path = "../tests/common/world_digest.rs"]
mod world_digest;

fn main() {
    for generation in 0..=3 {
        for preset in 0..4 {
            for base in [1, 11] {
                let seed = base | (preset << 29) | (generation.min(1) << 31)
                    | if generation >= 2 { generation << 32 } else { 0 };
                println!("{seed}\t{:016x}", world_digest::digest(seed));
            }
        }
    }
}
