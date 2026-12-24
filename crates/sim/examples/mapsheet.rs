//! Draws generated maps as contact sheets, apron included.
//!
//! mapsheet <outremer|orontes|taurus|isles> <first seed> <maps> <players> <out.ppm> [pixels per tile] [columns]

use saladin_sim::map::{GameMap, GateKind, MapSpec, SiteKind, Theatre, Tile};
use saladin_sim::worldgen::{Cover, Family, Landmark, Landscape};
use std::io::Write;
use std::time::Instant;

type Rgb = [f32; 3];

const FOG: Rgb = [206., 210., 208.];
const TEAMS: [Rgb; 8] = [
    [200., 40., 40.],
    [40., 80., 200.],
    [235., 200., 40.],
    [120., 50., 160.],
    [230., 120., 30.],
    [40., 160., 90.],
    [240., 130., 190.],
    [60., 200., 210.],
];

struct Canvas {
    side: usize,
    px: Vec<Rgb>,
}

impl Canvas {
    fn dot(&mut self, x: f32, y: f32, inside: impl Fn(f32, f32) -> bool, reach: f32, colour: Rgb) {
        let (lo, hi) = ((-reach).floor() as i32, reach.ceil() as i32);
        for dy in lo..=hi {
            for dx in lo..=hi {
                let (px, py) = (x as i32 + dx, y as i32 + dy);
                if inside(dx as f32, dy as f32) && px >= 0 && py >= 0 && px < self.side as i32 && py < self.side as i32 {
                    self.px[py as usize * self.side + px as usize] = colour;
                }
            }
        }
    }

    fn disc(&mut self, (x, y): (f32, f32), r: f32, fill: Rgb, rim: Rgb) {
        self.dot(x, y, |a, b| a * a + b * b <= (r + 1.5) * (r + 1.5), r + 2., rim);
        self.dot(x, y, |a, b| a * a + b * b <= r * r, r + 1., fill);
    }

    fn square(&mut self, (x, y): (f32, f32), r: f32, fill: Rgb, rim: Rgb) {
        self.dot(x, y, |a, b| a.abs().max(b.abs()) <= r + 1., r + 2., rim);
        self.dot(x, y, |a, b| a.abs().max(b.abs()) <= r, r + 1., fill);
    }

    fn diamond(&mut self, (x, y): (f32, f32), r: f32, fill: Rgb, rim: Rgb) {
        self.dot(x, y, |a, b| a.abs() + b.abs() <= r + 1.5, r + 2., rim);
        self.dot(x, y, |a, b| a.abs() + b.abs() <= r, r + 1., fill);
    }

    fn line(&mut self, from: (f32, f32), to: (f32, f32), r: f32, colour: Rgb) {
        let n = ((to.0 - from.0).abs().max((to.1 - from.1).abs()) * 2.).ceil().max(1.) as i32;
        for k in 0..=n {
            let t = k as f32 / n as f32;
            self.dot(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t, |a, b| a * a + b * b <= r * r, r, colour);
        }
    }
}

fn rgb(c: Cover) -> Rgb {
    let v = c.colour();
    [(v >> 16) as f32, (v >> 8 & 255) as f32, (v & 255) as f32]
}

fn speckle(i: usize) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    (h >> 16) as f32 / 65536. - 0.5
}

fn grain(f: Family) -> f32 {
    match f {
        Family::Wood => 0.24,
        Family::Scrub => 0.18,
        Family::Lava => 0.16,
        Family::Marsh => 0.10,
        Family::Water => 0.0,
        _ => 0.06,
    }
}

fn paint(map: &GameMap, g: &Landscape, k: usize) -> Canvas {
    let n = g.side;
    let side = n * k;
    let colour: Vec<Rgb> = (0..n * n).map(|i| rgb(g.cover[i]).map(|c| c * (1. + 2. * speckle(i) * grain(g.cover[i].family())))).collect();
    let z: Vec<f32> = (0..n * n)
        .map(|i| if g.wet[i] && g.shore[i] < 0 { g.water[i].to_num::<f32>() + 0.1 } else { g.ground[i].to_num() })
        .collect();
    let tap = |f: &dyn Fn(usize) -> f32, x: f32, y: f32| {
        let (x, y) = (x.clamp(0., n as f32 - 1.001), y.clamp(0., n as f32 - 1.001));
        let (a, b) = (x as usize, y as usize);
        let (u, v) = (x - a as f32, y - b as f32);
        let i = b * n + a;
        (f(i) * (1. - u) + f(i + 1) * u) * (1. - v) + (f(i + n) * (1. - u) + f(i + n + 1) * u) * v
    };
    let mut c = Canvas { side, px: vec![[0.; 3]; side * side] };
    for py in 0..side {
        for px in 0..side {
            let (x, y) = ((px as f32 + 0.5) / k as f32 - 0.5, (py as f32 + 0.5) / k as f32 - 0.5);
            let i = (y.round().max(0.) as usize).min(n - 1) * n + (x.round().max(0.) as usize).min(n - 1);
            let shade = if g.cover[i].family() == Family::Water {
                1.
            } else {
                let h = |x: f32, y: f32| tap(&|i| z[i], x, y);
                let slope = h(x + 0.5, y) - h(x - 0.5, y) + h(x, y + 0.5) - h(x, y - 0.5);
                (1. - 0.95 * slope).clamp(0.55, 1.38)
            };
            let edge = (g.apron as f32 - x).max(g.apron as f32 - y).max(x - (n - g.apron) as f32).max(y - (n - g.apron) as f32);
            let t = ((edge - 1.) / (g.apron as f32 * 0.95 - 1.)).clamp(0., 1.);
            let fog = t * t * (3. - 2. * t) * 0.97;
            // Sharpen the blend so stands read as ground and not as pixels.
            let soft = |v: f32| { let f = v - v.floor(); v.floor() + f * f * (3. - 2. * f) };
            for ch in 0..3 {
                let v = tap(&|i| colour[i][ch], soft(x.max(0.)), soft(y.max(0.))) * shade;
                c.px[py * side + px][ch] = v * (1. - fog) + FOG[ch] * fog;
            }
        }
    }
    let kf = k as f32;
    let at = |t: Tile| ((t.tx as f32 + g.apron as f32 + 0.5) * kf, (t.ty as f32 + g.apron as f32 + 0.5) * kf);
    let (lo, hi) = (g.apron as f32 * kf, (n - g.apron) as f32 * kf);
    for (a, b) in [((lo, lo), (hi, lo)), ((hi, lo), (hi, hi)), ((hi, hi), (lo, hi)), ((lo, hi), (lo, lo))] {
        c.line(a, b, 0.5, [250., 250., 245.]);
    }
    let plan = map.plan();
    for (r, colour) in [(kf * 0.5, [120., 92., 58.]), (kf * 0.27, [240., 220., 172.])] {
        for road in &plan.roads {
            let smooth: Vec<(f32, f32)> = (0..road.len())
                .map(|j| {
                    let part = &road[j.saturating_sub(2)..(j + 3).min(road.len())];
                    let sum = part.iter().fold((0., 0.), |s, t| (s.0 + at(*t).0, s.1 + at(*t).1));
                    (sum.0 / part.len() as f32, sum.1 / part.len() as f32)
                })
                .collect();
            smooth.windows(2).for_each(|w| c.line(w[0], w[1], r, colour));
        }
    }
    let e = (kf * 1.4).max(3.);
    let white = [255.; 3];
    for &(_, t) in &g.scenes {
        c.disc(at(t), 1., [255., 250., 235.], [70., 60., 45.]);
    }
    for x in &plan.crossings {
        let (a, b) = (at(x.a), at(x.b));
        let mid = ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
        match x.kind {
            GateKind::Ford | GateKind::Bridge => c.square(mid, e * 0.7, [245., 245., 240.], [30., 60., 100.]),
            GateKind::Strait => c.line(a, b, 0.6, [225., 240., 245.]),
            _ => c.diamond(mid, e * 1.3, white, [150., 20., 20.]),
        }
    }
    for &(mark, t) in &g.landmarks {
        let colour = match mark {
            Landmark::Knoll => [60., 50., 48.],
            Landmark::Harbour => [30., 80., 130.],
            Landmark::Shrine => [150., 50., 120.],
            Landmark::Ruin => [120., 110., 96.],
            Landmark::Spring => [30., 130., 120.],
            Landmark::Lode => [226., 176., 30.],
            Landmark::FishingBank => [120., 210., 220.],
        };
        c.square(at(t), e * 0.8, colour, white);
    }
    for s in &plan.sites {
        let r = s.kind.reach();
        for (dx, dy) in (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|&(dx, dy)| s.kind.covers(dx, dy)) {
            c.square(at(s.at.step(dx, dy)), kf * 0.5, [236., 222., 190.], [150., 130., 100.]);
        }
        match s.kind {
            SiteKind::City => {
                c.square(at(s.at), e * 1.9, [250., 245., 225.], [40., 30., 30.]);
                c.diamond(at(s.at), e * 1.7, [180., 30., 60.], [40., 30., 30.]);
            }
            SiteKind::Village => c.disc(at(s.at), e * 0.9, [150., 90., 50.], white),
            SiteKind::Khan => c.diamond(at(s.at), e * 1.2, [230., 130., 40.], white),
            SiteKind::Well => c.disc(at(s.at), e * 0.7, [70., 170., 230.], white),
        }
    }
    for (seat, colour) in map.seats().iter().zip(TEAMS) {
        c.disc(at(seat.keep), e * 1.7, colour, white);
    }
    c
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |k: usize, or: u64| args.get(k).map_or(or, |v| v.parse().expect("a number"));
    let theatre = match args.first().map(String::as_str) {
        Some("orontes") => Theatre::Orontes,
        Some("taurus") => Theatre::Taurus,
        Some("isles") => Theatre::Isles,
        _ => Theatre::Outremer,
    };
    let (first, count, players) = (number(1, 1), number(2, 12) as usize, number(3, 4) as u8);
    let out = args.get(4).cloned().unwrap_or_else(|| "sheet.ppm".into());
    let (k, columns) = (number(5, 2) as usize, number(6, 4) as usize);
    let mut tiles = Vec::new();
    for seed in first..first + count as u64 {
        let start = Instant::now();
        let map = GameMap::generate(MapSpec { seed, theatre, players });
        let took = start.elapsed();
        let g = map.landscape().expect("generated ground has a landscape");
        let land = g.shore.iter().filter(|s| **s > 0).count() * 100 / g.shore.len();
        println!("{theatre:?} {seed}: {}, {}, {} ms, {land}% land, {} nodes, {} gates, rejected {:?}", g.name, g.climate, took.as_millis(), map.nodes().len(), map.plan().crossings.len(), g.rejected);
        if out != "-" {
            tiles.push(paint(&map, g, k));
        }
    }
    let Some(side) = tiles.first().map(|t| t.side) else { return Ok(()) };
    let gap = 6;
    let (w, h) = (columns * (side + gap), tiles.len().div_ceil(columns) * (side + gap));
    let mut sheet = vec![24u8; w * h * 3];
    for (n, tile) in tiles.iter().enumerate() {
        let (ox, oy) = (n % columns * (side + gap), n / columns * (side + gap));
        for (i, px) in tile.px.iter().enumerate() {
            let o = ((oy + i / side) * w + ox + i % side) * 3;
            sheet[o..o + 3].copy_from_slice(&px.map(|v| v.clamp(0., 255.) as u8));
        }
    }
    let mut file = std::fs::File::create(&out)?;
    writeln!(file, "P6 {w} {h} 255")?;
    file.write_all(&sheet)
}
