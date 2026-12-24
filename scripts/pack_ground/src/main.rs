//! Packs the baked ground layers into the two BC7 texture arrays the game
//! loads, with a mip chain filtered for what each channel means.
//!
//!     cargo run --release --manifest-path scripts/pack_ground/Cargo.toml --target-dir target/pack
//!
//! Reads `assets_src/ground/layers`, writes `assets/ground` and a list of the
//! hashes it read, which the client's build holds against the sources.

mod sources;

use std::error::Error;
use std::path::Path;

use ctt::encoders::Encoder;
use ctt::{
    AlphaMode, ColorSpace, Container, ConvertSettings, Format, FormatDesc, ImageRef, Quality, SurfaceRef, TargetFormat,
    TextureKind, convert_and_encode,
};
use serde_json::{Value, json};

type Texel = [f32; 4];

struct Level {
    side: usize,
    texels: Vec<Texel>,
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn encoded(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

fn read(path: &Path) -> Result<(usize, Vec<Texel>), Box<dyn Error>> {
    let image = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?.to_rgba8();
    if image.width() != image.height() || !image.width().is_power_of_two() {
        return Err(format!("{} is not a square power of two", path.display()).into());
    }
    Ok((image.width() as usize, image.pixels().map(|p| p.0.map(|v| f32::from(v) / 255.0)).collect()))
}

/// Means of 2x2 blocks. The layers tile, so no edge needs care.
fn halve(level: &Level) -> Level {
    let side = level.side / 2;
    let texels = (0..side * side)
        .map(|i| {
            let (x, y) = (i % side * 2, i / side * 2);
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| level.texels[(y + dy) * level.side + x + dx]);
            std::array::from_fn(|c| four.iter().map(|t| t[c]).sum::<f32>() * 0.25)
        })
        .collect();
    Level { side, texels }
}

fn chain(base: Level) -> Vec<Level> {
    let mut levels = vec![base];
    while levels.last().is_some_and(|level| level.side > 1) {
        levels.push(halve(&levels[levels.len() - 1]));
    }
    levels
}

fn bytes(texels: impl Iterator<Item = Texel>) -> Vec<u8> {
    texels.flat_map(|t| t.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect()
}

fn color_mips(side: usize, texels: Vec<Texel>) -> (Vec<(usize, Vec<u8>)>, [f32; 4]) {
    let base = Level { side, texels: texels.into_iter().map(|[r, g, b, h]| [linear(r), linear(g), linear(b), h]).collect() };
    let levels = chain(base);
    let mean = levels[levels.len() - 1].texels[0];
    let mips = levels
        .iter()
        .map(|level| (level.side, bytes(level.texels.iter().map(|[r, g, b, h]| [encoded(*r), encoded(*g), encoded(*b), *h]))))
        .collect();
    (mips, mean)
}

/// Averaging shortens a bundle of diverging normals. What the shorter vector
/// lost in direction comes back as roughness, so a rough layer does not turn
/// glossy with distance.
fn detail_mips(side: usize, texels: Vec<Texel>) -> Vec<(usize, Vec<u8>)> {
    let vectors = |[x, y, ..]: &Texel| {
        let (x, y) = (x * 2.0 - 1.0, y * 2.0 - 1.0);
        [x, y, (1.0 - x * x - y * y).max(0.0).sqrt()]
    };
    let normals = chain(Level { side, texels: texels.iter().map(|t| { let [x, y, z] = vectors(t); [x, y, z, 0.0] }).collect() });
    let surface = chain(Level { side, texels: texels.iter().map(|t| [t[2] * t[2], t[3], 0.0, 0.0]).collect() });
    normals
        .iter()
        .zip(&surface)
        .map(|(normal, surface)| {
            let packed = normal.texels.iter().zip(&surface.texels).map(|([x, y, z, _], [alpha, ao, ..])| {
                let length = (x * x + y * y + z * z).sqrt().max(1e-4);
                let spread = ((1.0 - length) / length).min(0.35);
                let roughness = (alpha * alpha + spread).sqrt().sqrt();
                [x / length * 0.5 + 0.5, y / length * 0.5 + 0.5, roughness, *ao]
            });
            (normal.side, bytes(packed))
        })
        .collect()
}

fn write(path: &Path, layers: &[Vec<(usize, Vec<u8>)>], srgb: bool) -> Result<(), Box<dyn Error>> {
    let (source, target, color_space) = if srgb {
        (Format::R8G8B8A8_SRGB, Format::BC7_SRGB_BLOCK, ColorSpace::Srgb)
    } else {
        (Format::R8G8B8A8_UNORM, Format::BC7_UNORM_BLOCK, ColorSpace::Linear)
    };
    let surfaces = layers
        .iter()
        .map(|mips| {
            mips.iter()
                .map(|(side, data)| SurfaceRef {
                    data,
                    width: *side as u32,
                    height: *side as u32,
                    depth: 1,
                    stride: *side as u32 * 4,
                    slice_stride: 0,
                })
                .collect()
        })
        .collect();
    let image = ImageRef {
        surfaces,
        kind: TextureKind::Texture2D,
        // The alpha holds height or occlusion. Declared as real alpha, the other
        // channels would be multiplied by it and lost wherever it is empty.
        desc: FormatDesc { format: source, color_space, alpha: AlphaMode::Opaque },
    };
    let settings = ConvertSettings {
        format: Some(TargetFormat::Compressed { format: target, encoder: Encoder::Auto }),
        quality: Quality::Slow,
        ..Default::default()
    };
    let data = convert_and_encode(image, settings, Container::ktx2_zstd(19))?;
    std::fs::write(path, &data)?;
    println!("{} {:.1} MB", path.display(), data.len() as f64 / 1e6);
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = root.join("assets_src/ground/layers");
    let target = root.join("assets/ground");
    std::fs::create_dir_all(&target)?;
    // Read before the art, so a layer baked meanwhile still counts as new.
    let now = sources::list(&source)?;
    let packed = std::fs::read_to_string(target.join(sources::LIST)).unwrap_or_default();
    println!("changed since the last run: {}", sources::changed(&packed, &now).join(", "));
    let catalogue: serde_json::Map<String, Value> =
        serde_json::from_str(&std::fs::read_to_string(source.join("layers.json"))?)?;
    let mut entries: Vec<(u64, String, Value)> = catalogue
        .into_iter()
        .map(|(name, entry)| Ok((entry["index"].as_u64().ok_or("a layer has no index")?, name, entry)))
        .collect::<Result<_, Box<dyn Error>>>()?;
    entries.sort_by_key(|entry| entry.0);
    let mut colors = Vec::new();
    let mut details = Vec::new();
    let mut facts = Vec::new();
    for (index, name, entry) in entries {
        if index as usize != colors.len() {
            return Err(format!("layer {} is missing", colors.len()).into());
        }
        let (side, texels) = read(&source.join(format!("{index:02}_{name}_albedo_height.png")))?;
        let (mips, mean) = color_mips(side, texels);
        colors.push(mips);
        let (side, texels) = read(&source.join(format!("{index:02}_{name}_normal_rough_ao.png")))?;
        details.push(detail_mips(side, texels));
        facts.push(json!({ "name": name, "mean": &mean[..3], "mean_height": mean[3], "height_span": entry["height_span"], "height_gamma": entry["height_gamma"] }));
    }
    write(&target.join("albedo_height.ktx2"), &colors, true)?;
    write(&target.join("normal_rough_ao.ktx2"), &details, false)?;
    std::fs::write(target.join("layers.json"), serde_json::to_string_pretty(&facts)? + "\n")?;
    std::fs::write(target.join(sources::LIST), now)?;
    Ok(())
}
