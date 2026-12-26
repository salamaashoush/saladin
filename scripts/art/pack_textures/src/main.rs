//! Packs the baked building textures into BC7 pages the renderer can load as
//! they are, once per quality tier.
//!
//!     cargo run --release --manifest-path scripts/art/pack_textures/Cargo.toml --target-dir target/pack
//!
//! Reads `assets/models_v2/buildings`, writes `assets/models_v2/packed`:
//!
//!     <tier>/<page>_basecolor_team.ktx2   sRGB colour, linear team mask in alpha
//!     <tier>/<page>_normal.ktx2           linear, OpenGL convention
//!     <tier>/<page>_orm.ktx2              linear: occlusion, roughness, metal, lamplit rooms
//!     meshes/<asset>[_lod1|_lod2].glb     the meshes, moved onto their page
//!     pages.json                          asset -> page, and what each tier weighs
//!
//! A page whose sources have not changed is left alone; `--force` packs all.

mod mesh;
mod pages;

use std::collections::BTreeMap;
use std::error::Error;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use ctt::encoders::Encoder;
use ctt::{
    AlphaMode, ColorSpace, Container, ConvertSettings, Format, FormatDesc, ImageRef, Quality, SurfaceRef, TargetFormat,
    TextureKind, convert_and_encode,
};
use pages::{Page, lay_out};
use serde_json::{Value, json};

type Texel = [f32; 4];
type Mips = Vec<(usize, Vec<u8>)>;

/// How many halvings each map starts at. Relief and surface vary far more
/// slowly than colour, so they are the first to give.
struct Tier {
    name: &'static str,
    color: usize,
    normal: usize,
    orm: usize,
}

const TIERS: [Tier; 4] = [
    Tier { name: "ultra", color: 0, normal: 0, orm: 1 },
    Tier { name: "high", color: 0, normal: 1, orm: 1 },
    Tier { name: "medium", color: 1, normal: 2, orm: 2 },
    Tier { name: "low", color: 2, normal: 3, orm: 3 },
];
const MAPS: [&str; 3] = ["basecolor_team", "normal", "orm"];
/// Changes with anything that alters the output for the same input.
const RECIPE: u32 = 5;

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

/// One map of a page, its sheets copied to their cells.
fn compose(source: &Path, page: &Page, map: &str, empty: Texel, decode: impl Fn([u8; 4]) -> Texel) -> Result<Level, Box<dyn Error>> {
    let mut texels = vec![empty; page.side * page.side];
    for cell in &page.cells {
        let path = source.join(format!("{}_{map}.png", cell.asset));
        let image = image::open(&path).map_err(|error| format!("{}: {error}", path.display()))?.to_rgba8();
        if image.dimensions() != (cell.side as u32, cell.side as u32) {
            return Err(format!("{} differs in size from its colour map", path.display()).into());
        }
        for (x, y, pixel) in image.enumerate_pixels() {
            texels[(cell.y + y as usize) * page.side + cell.x + x as usize] = decode(pixel.0);
        }
    }
    Ok(Level { side: page.side, texels })
}

/// The kit paints every opening with one brown so dark that nothing else comes
/// near it, whatever weather and shade the bake lays over it.
fn is_opening([r, g, b, _]: Texel) -> bool {
    const VOID: f32 = 28.0 / 255.0;
    encoded(r.max(g).max(b)) < VOID
}

/// Texels an opening covers at least: gaps between boards and roof tiles are less.
const ROOM: usize = 90;
/// One room in so many is dark, and the dimmest of the others burns at this.
const DARK: usize = 4;
const DIMMEST: f32 = 0.45;

/// Writes how brightly the room behind each opening is lit into the fourth
/// channel. A whole opening has one lamp.
fn light_rooms(page: &Page, color: &Level, orm: &mut Level) {
    // Nobody lives in what is going up or has burnt down.
    if ["raising", "ruined"].iter().any(|empty| page.name.starts_with(empty)) {
        return;
    }
    let mut seen = vec![false; color.texels.len()];
    // A curtain is stone right through, and its slits are for show.
    for cell in page.cells.iter().filter(|cell| !cell.asset.starts_with("wall")) {
        let mut rooms = 0;
        for start in (0..cell.side * cell.side).map(|i| (cell.x + i % cell.side, cell.y + i / cell.side)) {
            let (mut room, mut line) = (Vec::new(), vec![start]);
            while let Some((x, y)) = line.pop() {
                let i = y * color.side + x;
                let within = (cell.x..cell.x + cell.side).contains(&x) && (cell.y..cell.y + cell.side).contains(&y);
                if !within || std::mem::replace(&mut seen[i], true) || !is_opening(color.texels[i]) {
                    continue;
                }
                room.push(i);
                line.extend([(x + 1, y), (x, y + 1), (x.wrapping_sub(1), y), (x, y.wrapping_sub(1))]);
            }
            if room.len() < ROOM {
                continue;
            }
            rooms += 1;
            let lamp = if rooms % DARK == 0 { 0.0 } else { DIMMEST + (1.0 - DIMMEST) * (rooms * 7 % 5) as f32 / 4.0 };
            for i in room {
                orm.texels[i][3] = lamp;
            }
        }
    }
}

fn unit(v: u8) -> f32 {
    f32::from(v) / 255.0
}

fn color_mips(base: Level) -> Mips {
    chain(base)
        .iter()
        .map(|level| (level.side, bytes(level.texels.iter().map(|[r, g, b, team]| [encoded(*r), encoded(*g), encoded(*b), *team]))))
        .collect()
}

/// Normals averaged as vectors. What a shortened mean lost in direction comes
/// back as roughness, so masonry does not turn glossy with distance.
fn surface_mips(normal: Level, orm: Level) -> (Mips, Mips) {
    let (normals, surfaces) = (chain(normal), chain(orm));
    let direction = normals
        .iter()
        .map(|level| {
            let packed = level.texels.iter().map(|[x, y, z, _]| {
                let length = (x * x + y * y + z * z).sqrt().max(1e-4);
                [x / length * 0.5 + 0.5, y / length * 0.5 + 0.5, z / length * 0.5 + 0.5, 1.0]
            });
            (level.side, bytes(packed))
        })
        .collect();
    let surface = surfaces
        .iter()
        .zip(&normals)
        .map(|(surface, normal)| {
            let packed = surface.texels.iter().zip(&normal.texels).map(|([ao, alpha, metal, room], [x, y, z, _])| {
                let length = (x * x + y * y + z * z).sqrt().clamp(1e-4, 1.0);
                let spread = ((1.0 - length) / length).min(0.35);
                [*ao, (alpha * alpha + spread).sqrt().sqrt(), *metal, *room]
            });
            (surface.side, bytes(packed))
        })
        .collect();
    (direction, surface)
}

/// Returns the size once the file's own compression is undone, which is what a card holds.
fn write(path: &Path, mips: &[(usize, Vec<u8>)], srgb: bool) -> Result<usize, Box<dyn Error>> {
    let (source, target, color_space) = if srgb {
        (Format::R8G8B8A8_SRGB, Format::BC7_SRGB_BLOCK, ColorSpace::Srgb)
    } else {
        (Format::R8G8B8A8_UNORM, Format::BC7_UNORM_BLOCK, ColorSpace::Linear)
    };
    let levels = mips
        .iter()
        .map(|(side, data)| {
            let side = *side as u32;
            SurfaceRef { data, width: side, height: side, depth: 1, stride: side * 4, slice_stride: 0 }
        })
        .collect();
    let image = ImageRef {
        surfaces: vec![levels],
        kind: TextureKind::Texture2D,
        // The alpha holds the team mask. Declared as real alpha, colour would be
        // multiplied by it and lost wherever the mask is empty.
        desc: FormatDesc { format: source, color_space, alpha: AlphaMode::Opaque },
    };
    let settings = ConvertSettings {
        format: Some(TargetFormat::Compressed { format: target, encoder: Encoder::Auto }),
        quality: Quality::Basic,
        ..Default::default()
    };
    std::fs::write(path, convert_and_encode(image, settings, Container::ktx2_zstd(15))?)?;
    Ok(mips.iter().map(|(side, _)| side.div_ceil(4).pow(2) * 16).sum())
}

fn digest(source: &Path, page: &Page) -> Result<String, Box<dyn Error>> {
    let mut state = DefaultHasher::new();
    (RECIPE, page.side).hash(&mut state);
    for cell in &page.cells {
        (&cell.asset, cell.x, cell.y, cell.side).hash(&mut state);
        for map in MAPS {
            std::fs::read(source.join(format!("{}_{map}.png", cell.asset)))?.hash(&mut state);
        }
    }
    Ok(format!("{:016x}", state.finish()))
}

fn pack(source: &Path, target: &Path, page: &Page) -> Result<Value, Box<dyn Error>> {
    let color = compose(source, page, MAPS[0], [0.0; 4], |[r, g, b, a]| [linear(unit(r)), linear(unit(g)), linear(unit(b)), unit(a)])?;
    let normal = compose(source, page, MAPS[1], [0.0, 0.0, 1.0, 0.0], |[x, y, z, _]| [x, y, z, 0].map(|v| unit(v) * 2.0 - 1.0))?;
    // Roughness is averaged as the squared slope variance it stands for.
    let mut orm = compose(source, page, MAPS[2], [1.0, 0.81, 0.0, 0.0], |[ao, rough, metal, _]| [unit(ao), unit(rough).powi(2), unit(metal), 0.0])?;
    light_rooms(page, &color, &mut orm);
    let color = color_mips(color);
    let (normal, orm) = surface_mips(normal, orm);
    let mut weights = serde_json::Map::new();
    for tier in &TIERS {
        let mut held = 0;
        for (map, mips, skip) in [(MAPS[0], &color, tier.color), (MAPS[1], &normal, tier.normal), (MAPS[2], &orm, tier.orm)] {
            held += write(&target.join(tier.name).join(format!("{}_{map}.ktx2", page.name)), &mips[skip..], map == MAPS[0])?;
        }
        weights.insert(tier.name.into(), held.into());
    }
    Ok(Value::Object(weights))
}

fn main() -> Result<(), Box<dyn Error>> {
    let force = std::env::args().any(|argument| argument == "--force");
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/models_v2").canonicalize()?;
    let (source, target) = (models.join("buildings"), models.join("packed"));
    for folder in TIERS.iter().map(|tier| tier.name).chain(["meshes"]) {
        std::fs::create_dir_all(target.join(folder))?;
    }
    let mut assets = Vec::new();
    for entry in std::fs::read_dir(&source)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if let Some(asset) = name.strip_suffix("_basecolor_team.png") {
            let (width, height) = image::image_dimensions(source.join(&name))?;
            if width != height || !width.is_power_of_two() {
                return Err(format!("{name} is not a square power of two").into());
            }
            assets.push((asset.to_owned(), width as usize));
        }
    }
    assets.sort();
    let before: Value = std::fs::read(target.join("pages.json")).ok().map(|text| serde_json::from_slice(&text)).transpose()?.unwrap_or_default();
    let pages = lay_out(&assets);
    let (mut entries, mut homes, mut totals) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::<&str, u64>::new());
    for page in &pages {
        let digest = digest(&source, page)?;
        let old = &before["pages"][&page.name];
        let there = TIERS.iter().all(|tier| MAPS.iter().all(|map| target.join(tier.name).join(format!("{}_{map}.ktx2", page.name)).exists()));
        let weights = if !force && there && old["sources"] == digest.as_str() {
            old["bytes"].clone()
        } else {
            println!("packing {} ({} assets, {}px)", page.name, page.cells.len(), page.side);
            pack(&source, &target, page)?
        };
        for tier in &TIERS {
            *totals.entry(tier.name).or_default() += weights[tier.name].as_u64().ok_or("a page without a weight")?;
        }
        for cell in &page.cells {
            let (scale, side) = (cell.side as f32 / page.side as f32, page.side as f32);
            for level in ["", "_lod1", "_lod2"] {
                let file = format!("{}{level}.glb", cell.asset);
                let glb = mesh::moved(&std::fs::read(source.join(&file))?, scale, [cell.x as f32 / side, cell.y as f32 / side]).map_err(|error| format!("{file}: {error}"))?;
                std::fs::write(target.join("meshes").join(&file), glb)?;
            }
            homes.insert(cell.asset.clone(), page.name.clone());
        }
        entries.insert(page.name.clone(), json!({ "side": page.side, "sources": digest, "bytes": weights }));
    }
    for tier in &TIERS {
        for entry in std::fs::read_dir(target.join(tier.name))? {
            let path = entry?.path();
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            if !pages.iter().any(|page| MAPS.iter().any(|map| name == format!("{}_{map}.ktx2", page.name))) {
                std::fs::remove_file(&path)?;
            }
        }
        println!("{:>6}: {:.0} MB on the card", tier.name, totals[tier.name] as f64 / 1e6);
    }
    println!("{} assets on {} pages", assets.len(), pages.len());
    let listing = json!({ "tiers": totals, "assets": homes, "pages": entries });
    std::fs::write(target.join("pages.json"), serde_json::to_string_pretty(&listing)? + "\n")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_lit_and_a_gap_between_boards_is_not() {
        let cells = vec![pages::Cell { asset: "house_crusader".into(), side: 64, x: 0, y: 0 }];
        let page = Page { name: "town".into(), side: 64, cells };
        let void = |x: usize, y: usize| (10..22).contains(&x) && (10..26).contains(&y) || x == 40;
        let texels = (0..64 * 64).map(|i| if void(i % 64, i / 64) { [0.008, 0.006, 0.005, 0.0] } else { [0.2, 0.15, 0.1, 0.0] });
        let color = Level { side: 64, texels: texels.collect() };
        let mut orm = Level { side: 64, texels: vec![[1.0, 0.8, 0.0, 0.0]; 64 * 64] };
        light_rooms(&page, &color, &mut orm);
        let lamp = |x: usize, y: usize| orm.texels[y * 64 + x][3];
        assert!(lamp(10, 10) >= DIMMEST && lamp(10, 10) == lamp(21, 25));
        assert_eq!((lamp(40, 30), lamp(5, 5)), (0.0, 0.0));
    }

    #[test]
    fn colour_and_mask_do_not_touch_each_other() {
        for (srgb, mask) in [(true, 0), (true, 90), (true, 255), (false, 0)] {
            let stone = [180, 150, 110, mask];
            let mip = vec![(4, stone.repeat(16))];
            let path = std::env::temp_dir().join(format!("pack_textures_{}_{srgb}_{mask}.ktx2", std::process::id()));
            write(&path, &mip, srgb).unwrap();
            let file = std::fs::read(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            let image = ctt::input::ktx2::decode_ktx2_image(&file).unwrap();
            let mut texels = [0; 64];
            bcdec_rs::bc7(&image.surfaces[0][0].data, &mut texels, 16);
            for texel in texels.chunks_exact(4) {
                assert!(texel.iter().zip(stone).all(|(got, want)| got.abs_diff(want) <= 3), "{texel:?} came out of {stone:?}");
            }
        }
    }
}
