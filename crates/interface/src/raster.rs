//! Pictures drawn on the processor: the ground of a map, what moves on it, and
//! the graphs of a match.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use saladin_sim::{Biome, GameMap, Tile};

/// Straight sRGB, not premultiplied.
type Rgb = [f32; 3];

pub fn blank(w: u32, h: u32) -> Image {
    let mut image = Image::new_fill(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

/// One byte for each tile, smooth between them.
pub fn bytes(w: u32, h: u32) -> Image {
    let mut image = Image::new_fill(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0],
        TextureFormat::R8Unorm,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

fn rgb(hex: u32) -> Rgb {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8].map(|v| f32::from(v) / 255.)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn scale(a: Rgb, by: f32) -> Rgb {
    a.map(|v| (v * by).clamp(0., 1.))
}

fn dye(b: Biome) -> Rgb {
    rgb(match b {
        Biome::DeepWater => 0x2a4d5e,
        Biome::ShallowWater => 0x44778a,
        Biome::River | Biome::Lake => 0x4a88a0,
        Biome::Ford => 0x8fb3ad,
        Biome::Sand => 0xd8c08e,
        Biome::Desert => 0xcfae74,
        Biome::Dunes => 0xdcb978,
        Biome::Steppe => 0xb5a56a,
        Biome::Grassland => 0x8a9a55,
        Biome::Forest => 0x55703f,
        Biome::Hills => 0xa08e62,
        Biome::Mountain => 0x8b7a66,
        Biome::Snow => 0xe8e4da,
        Biome::Oasis => 0x5f9150,
        Biome::Cliff => 0x6d5c4c,
        Biome::Marsh => 0x6f8a62,
        Biome::Wadi => 0xbda277,
        Biome::SaltFlat => 0xe3d9c4,
        Biome::Hammada => 0xa9936f,
        Biome::Savanna => 0xb9a15c,
        Biome::Scrub => 0x94915a,
        Biome::Pine => 0x4c6a48,
        Biome::OliveGrove => 0x8a9460,
        Biome::Alpine => 0x9ba37b,
    })
}

/// What the painter needs of the ground, in floats, one value a tile.
struct Lay {
    n: usize,
    tint: Vec<Rgb>,
    height: Vec<f32>,
    /// Tiles to the nearest shore, below zero in the water.
    shore: Vec<f32>,
    wood: Vec<f32>,
}

impl Lay {
    fn of(map: &GameMap) -> Lay {
        let n = map.size() as usize;
        let each = |f: &dyn Fn(Tile) -> f32| -> Vec<f32> {
            (0..n * n).map(|i| f(Tile::new((i % n) as i32, (i / n) as i32))).collect()
        };
        let wet = |t: Tile| map.is_water(t) || matches!(map.tile(t).cover, Biome::Ford);
        let mut shore = each(&|t| if wet(t) { -1e4 } else { 1e4 });
        // Two sweeps of a chamfer give distances good to a few hundredths.
        let near = |v: &[f32], x: i64, y: i64, land: bool| -> f32 {
            if x < 0 || y < 0 || x >= n as i64 || y >= n as i64 {
                return 1e4;
            }
            let d = v[y as usize * n + x as usize];
            if (d > 0.) == land { d.abs() } else { 0. }
        };
        for back in [false, true] {
            for k in 0..n * n {
                let i = if back { n * n - 1 - k } else { k };
                let (x, y) = ((i % n) as i64, (i / n) as i64);
                let land = shore[i] > 0.;
                let s = if back { 1 } else { -1 };
                let best = [(s, 0, 1.), (0, s, 1.), (s, s, 1.414), (-s, s, 1.414)]
                    .into_iter()
                    .map(|(dx, dy, c)| near(&shore, x + dx, y + dy, land) + c)
                    .fold(shore[i].abs(), f32::min);
                shore[i] = if land { best } else { -best };
            }
        }
        Lay {
            n,
            tint: (0..n * n).map(|i| dye(map.tile(Tile::new((i % n) as i32, (i / n) as i32)).cover)).collect(),
            height: each(&|t| map.ground(t.centre()).to_num()),
            shore,
            wood: each(&|t| match map.tile(t).cover {
                Biome::Forest | Biome::Pine => 1.,
                Biome::OliveGrove | Biome::Oasis | Biome::Scrub => 0.45,
                _ => 0.,
            }),
        }
    }

    fn tap(&self, v: &[f32], x: f32, y: f32) -> f32 {
        let at = |p: f32| (p - 0.5).clamp(0., self.n as f32 - 1.001);
        let (x, y) = (at(x), at(y));
        let (i, j) = (x as usize, y as usize);
        let (u, w) = (x - i as f32, y - j as f32);
        let g = |i: usize, j: usize| v[j * self.n + i];
        (g(i, j) * (1. - u) + g(i + 1, j) * u) * (1. - w) + (g(i, j + 1) * (1. - u) + g(i + 1, j + 1) * u) * w
    }

    fn colour(&self, x: f32, y: f32) -> Rgb {
        let at = |p: f32| (p - 0.5).clamp(0., self.n as f32 - 1.001);
        let (x, y) = (at(x), at(y));
        let (i, j) = (x as usize, y as usize);
        let (u, w) = (x - i as f32, y - j as f32);
        let g = |i: usize, j: usize| self.tint[j * self.n + i];
        mix(mix(g(i, j), g(i + 1, j), u), mix(g(i, j + 1), g(i + 1, j + 1), u), w)
    }

    /// Light from the north-west, about one on level ground.
    fn light(&self, x: f32, y: f32, step: f32) -> f32 {
        let h = |dx: f32, dy: f32| self.tap(&self.height, x + dx, y + dy);
        let (gx, gy) = ((h(step, 0.) - h(-step, 0.)) / (2. * step), (h(0., step) - h(0., -step)) / (2. * step));
        (gx + gy) * 0.7
    }
}

fn noise(x: f32, y: f32) -> f32 {
    let hash = |i: i32, j: i32| {
        let h = (i as u32).wrapping_mul(0x9e37_79b1) ^ (j as u32).wrapping_mul(0x85eb_ca77);
        let h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        ((h ^ (h >> 13)) & 0xffff) as f32 / 65535.
    };
    let (i, j) = (x.floor(), y.floor());
    let s = |t: f32| t * t * (3. - 2. * t);
    let (u, w) = (s(x - i), s(y - j));
    let (i, j) = (i as i32, j as i32);
    let a = hash(i, j) * (1. - u) + hash(i + 1, j) * u;
    let b = hash(i, j + 1) * (1. - u) + hash(i + 1, j + 1) * u;
    a * (1. - w) + b * w
}

fn band(v: f32, at: f32, half: f32) -> f32 {
    (1. - (v - at).abs() / half).clamp(0., 1.)
}

/// The ground as one sees it, dark enough for marks to stand out.
pub fn paint_field(map: &GameMap, side: u32) -> Image {
    let lay = Lay::of(map);
    let to = lay.n as f32 / side as f32;
    paint(side, |px, py| {
        let (x, y) = ((px + 0.5) * to, (py + 0.5) * to);
        let shore = lay.tap(&lay.shore, x, y);
        let mut c = lay.colour(x, y);
        if shore > 0. {
            c = scale(c, 0.80 - lay.light(x, y, 1.) * 0.55);
        } else {
            c = scale(c, 0.74 + 0.10 * (-shore / 8.).min(1.));
        }
        mix(c, rgb(0x1c2a30), band(shore, 0., 0.9) * 0.35)
    })
}

/// The same ground as a scribe would draw it, in ink and wash on vellum.
pub fn paint_vellum(map: &GameMap, side: u32) -> Image {
    let lay = Lay::of(map);
    let n = lay.n as f32;
    let to = n / side as f32;
    let (paper, ink, sea) = (rgb(0xe9d8b1), rgb(0x4a3020), rgb(0x86a8a2));
    let mut roads = vec![0_f32; lay.n * lay.n];
    for r in &map.plan().roads {
        for t in r {
            if let Some(i) = map.index(*t) {
                roads[i] = 1.;
            }
        }
    }
    paint(side, |px, py| {
        let (x, y) = ((px + 0.5) * to, (py + 0.5) * to);
        // A hand is never quite straight.
        let (wx, wy) = (x + noise(x * 0.35, y * 0.35) * 0.9 - 0.45, y + noise(x * 0.35 + 40., y * 0.35) * 0.9 - 0.45);
        let shore = lay.tap(&lay.shore, wx, wy);
        let grain = noise(x * 0.9, y * 0.9) * 0.6 + noise(x * 3.1, y * 3.1) * 0.4;
        let mut c = scale(paper, 0.95 + 0.08 * grain);
        if shore > 0. {
            c = mix(c, lay.colour(wx, wy), 0.30 + 0.10 * noise(x * 0.12, y * 0.12));
            let shade = lay.light(wx, wy, 1.5);
            // Shaded slopes are hatched, lit ones left bare.
            let dark = (shade * 1.7 - 0.10).clamp(0., 1.);
            let hatch = band(((x - y) * 0.95 + noise(x * 0.5, y * 0.5) * 1.6).rem_euclid(1.7), 0.85, 0.55);
            c = mix(c, ink, dark * (0.22 + 0.50 * hatch));
            c = mix(c, rgb(0xfff4d6), (-shade * 1.3).clamp(0., 0.45));
            let wood = lay.tap(&lay.wood, wx, wy);
            if wood > 0.25 {
                // Little round trees, each in its own place on a loose lattice.
                let (gx, gy) = (x / 2.6, y / 2.2 + (x / 2.6).floor().rem_euclid(2.) * 0.5);
                let (cx, cy) = (gx.floor(), gy.floor());
                let (ox, oy) = (noise(cx * 7.3, cy * 3.1) * 0.4 + 0.3, noise(cx * 2.9, cy * 9.7) * 0.4 + 0.3);
                let d = Vec2::new(gx - cx - ox, gy - cy - oy).length();
                let crown = (1. - d / 0.36).clamp(0., 1.);
                let tree = mix(rgb(0x5d7040), ink, band(d, 0.32, 0.10) * 0.8);
                c = mix(c, tree, (crown * 3.).min(1.) * 0.46 * (wood * 1.3).min(1.));
            }
            let road = lay.tap(&roads, wx, wy);
            let dash = ((x + y) * 0.55).rem_euclid(1.) < 0.62;
            c = mix(c, rgb(0x7c4526), if dash { ((road - 0.35) * 2.2).clamp(0., 0.75) } else { 0. });
        } else {
            let deep = -shore;
            c = mix(c, sea, 0.62);
            // Lines that follow the shore and fade as they leave it.
            for (at, strength) in [(1.9, 0.42), (3.9, 0.30), (6.4, 0.20), (9.4, 0.12)] {
                c = mix(c, rgb(0x35555a), band(deep, at, 0.42) * strength);
            }
        }
        c = mix(c, ink, band(shore, 0., 0.62) * 0.85);
        // The sheet darkens to its edges.
        let edge = [x, y, n - x, n - y].into_iter().fold(f32::MAX, f32::min);
        mix(c, rgb(0x6f4a26), (1. - edge / 26.).clamp(0., 1.).powi(2) * 0.55)
    })
}

fn paint(side: u32, at: impl Fn(f32, f32) -> Rgb + Sync) -> Image {
    let mut image = blank(side, side);
    let data = image.data.as_mut().expect("a new image has its bytes");
    let rows = side as usize / 8 + 1;
    std::thread::scope(|s| {
        for (part, chunk) in data.chunks_mut(rows * side as usize * 4).enumerate() {
            let at = &at;
            s.spawn(move || {
                for (i, px) in chunk.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (x, y) = (i % side as usize, part * rows + i / side as usize);
                    let c = at(x as f32, y as f32);
                    *px = [(c[0] * 255.) as u8, (c[1] * 255.) as u8, (c[2] * 255.) as u8, 255];
                }
            });
        }
    });
    image
}

/// A sheet that marks are drawn on, in its own pixels.
pub struct Sheet<'a> {
    pub w: usize,
    pub h: usize,
    pub px: &'a mut [u8],
}

impl<'a> Sheet<'a> {
    pub fn on(image: &'a mut Image) -> Sheet<'a> {
        let size = image.size();
        Sheet { w: size.x as usize, h: size.y as usize, px: image.data.as_mut().expect("kept on this side") }
    }

    pub fn clear(&mut self) {
        self.px.fill(0);
    }

    fn blend(&mut self, x: i32, y: i32, c: Srgba, a: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || a <= 0. {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 4;
        let under = f32::from(self.px[i + 3]) / 255.;
        let a = a.min(1.) * c.alpha;
        let out = a + under * (1. - a);
        for (k, v) in [c.red, c.green, c.blue].into_iter().enumerate() {
            let was = f32::from(self.px[i + k]) / 255.;
            self.px[i + k] = ((v * a + was * under * (1. - a)) / out.max(1e-4) * 255.) as u8;
        }
        self.px[i + 3] = (out * 255.) as u8;
    }

    /// Everything within `half` of the line, with a soft edge.
    pub fn line(&mut self, a: Vec2, b: Vec2, half: f32, c: Color) {
        let c = c.to_srgba();
        let (lo, hi) = (a.min(b) - half - 1., a.max(b) + half + 1.);
        let d = b - a;
        let len = d.length_squared().max(1e-6);
        for y in lo.y.floor() as i32..=hi.y.ceil() as i32 {
            for x in lo.x.floor() as i32..=hi.x.ceil() as i32 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let t = ((p - a).dot(d) / len).clamp(0., 1.);
                self.blend(x, y, c, half + 0.5 - p.distance(a + d * t));
            }
        }
    }

    pub fn dot(&mut self, at: Vec2, r: f32, c: Color) {
        self.line(at, at, r, c);
    }

    /// A square on its side, for buildings against the round of men.
    pub fn block(&mut self, at: Vec2, half: f32, c: Color) {
        let c = c.to_srgba();
        for y in (at.y - half - 1.) as i32..=(at.y + half + 1.) as i32 {
            for x in (at.x - half - 1.) as i32..=(at.x + half + 1.) as i32 {
                let d = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - at).abs().max_element();
                self.blend(x, y, c, half + 0.5 - d);
            }
        }
    }

    /// The area between a line and the floor, fading as it falls.
    fn under(&mut self, a: Vec2, b: Vec2, c: Color, strength: f32) {
        let c = c.to_srgba();
        for x in a.x.ceil() as i32..b.x.ceil() as i32 {
            let t = (x as f32 - a.x) / (b.x - a.x).max(1e-4);
            let top = a.y + (b.y - a.y) * t;
            for y in top as i32..self.h as i32 {
                let fade = 1. - (y as f32 - top) / (self.h as f32 - top).max(1.);
                self.blend(x, y, c, strength * fade);
            }
        }
    }
}

pub struct Curve {
    pub values: Vec<i32>,
    pub colour: Color,
    /// Told apart by its stroke as well as by its colour.
    pub dashed: bool,
    pub mine: bool,
}

/// Curves over a match on one scale from nought to `top`.
pub fn chart(w: u32, h: u32, curves: &[Curve], top: i32, turn: Option<f32>, rule: Color) -> Image {
    let mut image = blank(w, h);
    let mut sheet = Sheet::on(&mut image);
    let (w, h) = (w as f32, h as f32);
    let place = |i: usize, n: usize, v: i32| {
        Vec2::new(i as f32 / (n.max(2) - 1) as f32 * (w - 12.) + 6., h - 6. - v as f32 / top.max(1) as f32 * (h - 14.))
    };
    for quarter in 0..=4 {
        let y = place(0, 2, top * quarter / 4).y;
        sheet.line(Vec2::new(0., y), Vec2::new(w, y), if quarter == 0 { 0.9 } else { 0.5 }, rule);
    }
    if let Some(t) = turn {
        let x = t * (w - 12.) + 6.;
        for k in 0..(h / 14.) as i32 {
            let y = k as f32 * 14.;
            sheet.line(Vec2::new(x, y), Vec2::new(x, y + 7.), 1., rule.with_alpha(0.9));
        }
    }
    for c in curves.iter().filter(|c| c.mine) {
        let n = c.values.len();
        for (i, v) in c.values.windows(2).enumerate() {
            sheet.under(place(i, n, v[0]), place(i + 1, n, v[1]), c.colour, 0.24);
        }
    }
    for c in curves {
        let n = c.values.len();
        let mut run = 0.;
        for (i, v) in c.values.windows(2).enumerate() {
            let (a, b) = (place(i, n, v[0]), place(i + 1, n, v[1]));
            let half = if c.mine { 3. } else { 2.1 };
            if c.dashed {
                // Dashes keep their length however short the samples are.
                let len = a.distance(b);
                let mut at = 0.;
                while at < len {
                    let phase = (run + at) % 22.;
                    let step = if phase < 14. { 14. - phase } else { 22. - phase }.min(len - at).max(0.05);
                    if phase < 14. {
                        sheet.line(a.lerp(b, at / len), a.lerp(b, (at + step) / len), half, c.colour);
                    }
                    at += step;
                }
                run += len;
            } else {
                sheet.line(a, b, half, c.colour);
            }
        }
    }
    image
}

/// The least round number that holds everything.
pub fn ceiling(most: i32) -> i32 {
    let mut step = 1;
    loop {
        for k in [1, 2, 4, 5, 10] {
            if step * k * 4 >= most.max(1) {
                return step * k * 4;
            }
        }
        step *= 10;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_where_it_was_drawn_and_nowhere_else() {
        let mut image = blank(32, 32);
        let mut s = Sheet::on(&mut image);
        s.line(Vec2::new(4., 16.), Vec2::new(28., 16.), 1.5, Color::WHITE);
        let alpha = |s: &Sheet, x: usize, y: usize| s.px[(y * s.w + x) * 4 + 3];
        assert_eq!(alpha(&s, 16, 16), 255);
        assert_eq!(alpha(&s, 16, 20), 0);
        assert_eq!(alpha(&s, 1, 16), 0);
        // Drawing off the edge is nothing rather than a fault.
        s.dot(Vec2::new(-3., 40.), 5., Color::WHITE);
    }

    #[test]
    fn a_ceiling_holds_the_most_and_divides_in_four() {
        for most in [0, 1, 7, 99, 100, 101, 1000, 4321] {
            let c = ceiling(most);
            assert!(c >= most && c % 4 == 0 && c <= most.max(4) * 5 / 2 + 4, "{most} {c}");
        }
        assert_eq!(ceiling(1000), 1600);
    }
}
