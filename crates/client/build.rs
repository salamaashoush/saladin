//! Tells whoever builds when the packed ground art no longer matches the
//! layers it was packed from.

use std::path::Path;

#[path = "../../scripts/pack_ground/src/sources.rs"]
mod sources;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let layers = root.join("assets_src/ground/layers");
    let list = root.join("assets/ground").join(sources::LIST);
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", layers.display());
    println!("cargo::rerun-if-changed={}", list.display());
    // A copy of the game without the art's sources has nothing to fall behind.
    let Ok(now) = sources::list(&layers) else { return };
    let packed = std::fs::read_to_string(&list).unwrap_or_default();
    let changed = sources::changed(&packed, &now);
    if !changed.is_empty() {
        println!(
            "cargo::warning=assets/ground was not packed from the present {}; run: cargo run --release \
             --manifest-path scripts/pack_ground/Cargo.toml --target-dir target/pack",
            changed.join(", ")
        );
    }
}
