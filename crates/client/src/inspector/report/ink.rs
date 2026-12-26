//! Drawing on kept pictures: numbered frames, marks, sheets of many small
//! pictures and the few words they need.

use bevy::math::{IVec2, Rect, UVec2, Vec2};

use crate::inspector::Mark;
use crate::inspector::film::Frame;

pub type Ink = [u8; 3];

const WHITE: Ink = [255, 255, 255];
const BLACK: Ink = [0, 0, 0];
/// Told apart from each other and from land, water and stone.
const INKS: [Ink; 6] = [[255, 64, 160], [0, 220, 255], [255, 220, 0], [150, 90, 255], [255, 120, 30], [90, 255, 90]];

pub fn ink_of(number: usize) -> Ink {
    INKS[number % INKS.len()]
}

const GLYPH: IVec2 = IVec2::new(3, 5);

/// Three by five dots, a row to three bits from the top.
fn glyph(letter: char) -> u16 {
    match letter.to_ascii_uppercase() {
        '0' => 0b111_101_101_101_111,
        '1' => 0b010_110_010_010_111,
        '2' => 0b111_001_111_100_111,
        '3' => 0b111_001_111_001_111,
        '4' => 0b101_101_111_001_001,
        '5' => 0b111_100_111_001_111,
        '6' => 0b111_100_111_101_111,
        '7' => 0b111_001_001_010_010,
        '8' => 0b111_101_111_101_111,
        '9' => 0b111_101_111_001_111,
        'A' => 0b010_101_111_101_101,
        'B' => 0b110_101_110_101_110,
        'C' => 0b011_100_100_100_011,
        'D' => 0b110_101_101_101_110,
        'E' => 0b111_100_110_100_111,
        'F' => 0b111_100_110_100_100,
        'G' => 0b011_100_101_101_011,
        'H' => 0b101_101_111_101_101,
        'I' => 0b111_010_010_010_111,
        'J' => 0b001_001_001_101_010,
        'K' => 0b101_101_110_101_101,
        'L' => 0b100_100_100_100_111,
        'M' => 0b101_111_111_101_101,
        'N' => 0b110_101_101_101_101,
        'O' => 0b010_101_101_101_010,
        'P' => 0b110_101_110_100_100,
        'Q' => 0b010_101_101_110_011,
        'R' => 0b110_101_110_101_101,
        'S' => 0b011_100_010_001_110,
        'T' => 0b111_010_010_010_010,
        'U' => 0b101_101_101_101_111,
        'V' => 0b101_101_101_101_010,
        'W' => 0b101_101_111_111_101,
        'X' => 0b101_101_010_101_101,
        'Y' => 0b101_101_010_010_010,
        'Z' => 0b111_001_010_100_111,
        '.' => 0b000_000_000_000_010,
        '-' => 0b000_000_111_000_000,
        '+' => 0b000_010_111_010_000,
        ':' => 0b000_010_000_010_000,
        '/' => 0b001_001_010_100_100,
        _ => 0,
    }
}

/// A picture that can be drawn on.
pub struct Sheet {
    pub size: UVec2,
    pub pixels: Vec<u8>,
}

impl Sheet {
    pub fn blank(size: UVec2) -> Self {
        let pixels = [18, 18, 20, 255].repeat((size.x * size.y) as usize);
        Self { size, pixels }
    }

    pub fn of(frame: &Frame) -> Self {
        Self { size: frame.size, pixels: frame.pixels.to_vec() }
    }

    /// The thickness lines need to be seen in a picture of this size.
    pub fn stroke(&self) -> i32 {
        (self.size.y as i32 / 400).max(2)
    }

    pub fn dot(&mut self, at: IVec2, ink: Ink) {
        if at.x >= 0 && at.y >= 0 && at.x < self.size.x as i32 && at.y < self.size.y as i32 {
            let i = (at.y as usize * self.size.x as usize + at.x as usize) * 4;
            self.pixels[i..i + 3].copy_from_slice(&ink);
        }
    }

    pub fn fill(&mut self, low: IVec2, high: IVec2, ink: Ink) {
        let (low, high) = (low.max(IVec2::ZERO), high.min(self.size.as_ivec2()));
        for y in low.y..high.y {
            for x in low.x..high.x {
                self.dot(IVec2::new(x, y), ink);
            }
        }
    }

    /// An outline, dark on both sides so that it shows on any ground.
    pub fn frame(&mut self, rect: Rect, ink: Ink) {
        let t = self.stroke();
        // One that runs out of the picture still shows its sides at the edge.
        let whole = self.size.as_ivec2();
        let low = rect.min.round().as_ivec2().clamp(IVec2::splat(t + 1), whole - t - 1);
        let high = rect.max.round().as_ivec2().clamp(low, whole - t - 1);
        for (grow, ink) in [(t + 1, BLACK), (t, ink)] {
            let inner = t - grow;
            let (a, b) = (low - grow, high + grow);
            self.fill(a, IVec2::new(b.x, low.y - inner), ink);
            self.fill(IVec2::new(a.x, high.y + inner), b, ink);
            self.fill(a, IVec2::new(low.x - inner, b.y), ink);
            self.fill(IVec2::new(high.x + inner, a.y), b, ink);
        }
    }

    pub fn line(&mut self, from: Vec2, to: Vec2, ink: Ink) {
        let t = self.stroke();
        let steps = from.distance(to).ceil().clamp(1.0, 20_000.0);
        for (grow, ink) in [(t, BLACK), (t - 1, ink)] {
            for i in 0..=steps as u32 {
                let at = from.lerp(to, i as f32 / steps).round().as_ivec2();
                self.fill(at - grow, at + grow, ink);
            }
        }
    }

    pub fn words_size(words: &str, scale: i32) -> IVec2 {
        IVec2::new(words.chars().count() as i32 * (GLYPH.x + 1) + 1, GLYPH.y + 2) * scale
    }

    /// Words on a patch of their own, its corner at `at`.
    pub fn words(&mut self, at: IVec2, words: &str, scale: i32, ink: Ink, patch: Ink) {
        self.fill(at, at + Self::words_size(words, scale), patch);
        for (n, letter) in words.chars().enumerate() {
            let dots = glyph(letter);
            let corner = at + (IVec2::new(n as i32 * (GLYPH.x + 1), 0) + 1) * scale;
            for i in 0..GLYPH.x * GLYPH.y {
                if dots >> (GLYPH.x * GLYPH.y - 1 - i) & 1 == 1 {
                    let spot = corner + IVec2::new(i % GLYPH.x, i / GLYPH.x) * scale;
                    self.fill(spot, spot + scale, ink);
                }
            }
        }
    }

    /// Words by a point of the picture, kept inside it.
    fn label(&mut self, near: Vec2, words: &str, ink: Ink) {
        let scale = self.stroke() + 1;
        let size = Self::words_size(words, scale);
        let room = (self.size.as_ivec2() - size).max(IVec2::ZERO);
        let at = (near.round().as_ivec2() - IVec2::new(0, size.y)).clamp(IVec2::ZERO, room);
        self.words(at, words, scale, BLACK, ink);
    }

    /// Another picture shrunk into a box. Every pixel of it counts.
    pub fn place(&mut self, frame: &Frame, corner: UVec2, size: UVec2) {
        for y in 0..size.y.min(self.size.y.saturating_sub(corner.y)) {
            for x in 0..size.x.min(self.size.x.saturating_sub(corner.x)) {
                let low = UVec2::new(x, y) * frame.size / size;
                let high = (((UVec2::new(x, y) + 1) * frame.size + size - 1) / size).max(low + 1).min(frame.size);
                let mut sum = [0u32; 3];
                for v in low.y..high.y {
                    for u in low.x..high.x {
                        let i = ((v * frame.size.x + u) * 4) as usize;
                        for (sum, part) in sum.iter_mut().zip(&frame.pixels[i..i + 3]) {
                            *sum += u32::from(*part);
                        }
                    }
                }
                let of = ((high - low).element_product()).max(1);
                self.dot((corner + UVec2::new(x, y)).as_ivec2(), sum.map(|sum| (sum / of) as u8));
            }
        }
    }

    /// The part of the picture inside a box.
    pub fn cut(&self, low: UVec2, size: UVec2) -> Sheet {
        let mut pixels = Vec::with_capacity((size.x * size.y * 4) as usize);
        for y in low.y..low.y + size.y {
            let from = ((y * self.size.x + low.x) * 4) as usize;
            pixels.extend_from_slice(&self.pixels[from..from + (size.x * 4) as usize]);
        }
        Sheet { size, pixels }
    }
}

/// Numbered frames round what was picked, and the player's own marks.
pub fn mark(clean: &Frame, picks: &[Rect], marks: &[Mark]) -> Sheet {
    let mut sheet = Sheet::of(clean);
    for (i, rect) in picks.iter().enumerate().filter(|(_, rect)| !rect.is_empty()) {
        sheet.frame(*rect, ink_of(i));
    }
    for (i, mark) in marks.iter().enumerate() {
        let ink = ink_of(picks.len() + i);
        let name = letter(i);
        match mark {
            Mark::Point(at) => {
                let reach = sheet.stroke() as f32 * 6.0;
                for way in [Vec2::X, Vec2::Y] {
                    sheet.line(*at - way * reach, *at + way * reach, ink);
                }
                sheet.label(*at + reach * 0.5, &name, ink);
            }
            Mark::Box(rect) => {
                sheet.frame(*rect, ink);
                sheet.label(rect.min, &name, ink);
            }
            Mark::Line(points) => {
                for pair in points.windows(2) {
                    sheet.line(pair[0], pair[1], ink);
                }
                if let Some(first) = points.first() {
                    sheet.label(*first, &name, ink);
                }
            }
        }
    }
    for (i, rect) in picks.iter().enumerate().filter(|(_, rect)| !rect.is_empty()) {
        sheet.label(rect.min, &(i + 1).to_string(), ink_of(i));
    }
    sheet
}

/// Picks go by number and marks by letter, in the pictures and in the text.
pub fn letter(mark: usize) -> String {
    let last = char::from(b'A' + (mark % 26) as u8);
    if mark < 26 { last.to_string() } else { format!("{last}{}", mark / 26) }
}

/// The pixels round a place, and none but those.
pub fn part(picture: &Frame, round: Rect) -> Option<Sheet> {
    const LEAST: f32 = 96.0;
    let whole = Rect::from_corners(Vec2::ZERO, picture.size.as_vec2());
    let half = (round.half_size() * 1.5).max(Vec2::splat(LEAST / 2.0));
    let part = Rect::from_center_half_size(round.center(), half).intersect(whole);
    if part.is_empty() {
        return None;
    }
    let (low, high) = (part.min.floor().as_uvec2(), part.max.ceil().as_uvec2().min(picture.size));
    Some(Sheet::of(picture).cut(low, high - low))
}

/// The same with every pixel made a square large enough to be looked at.
pub fn crop(clean: &Frame, round: Rect) -> Option<Sheet> {
    const WANTED: u32 = 900;
    let small = part(clean, round)?;
    let times = (WANTED / small.size.max_element()).clamp(1, 8);
    let size = small.size * times;
    let row = |y: u32| {
        let from = ((y / times * small.size.x) * 4) as usize;
        small.pixels[from..from + (small.size.x * 4) as usize].chunks_exact(4).flat_map(move |pixel| pixel.repeat(times as usize))
    };
    Some(Sheet { size, pixels: (0..size.y).flat_map(row).collect() })
}

/// Which of so many pictures stand on a sheet with room for fewer: evenly
/// spread, the first and the last always among them.
pub fn spread(count: usize, room: usize) -> Vec<usize> {
    if count <= room {
        return (0..count).collect();
    }
    (0..room).map(|i| (i * (count - 1) + (room - 1) / 2) / (room - 1)).collect()
}

pub const SHEET_CELLS: usize = 24;
const COLUMNS: u32 = 6;
const CELL_WIDTH: u32 = 320;
const GAP: u32 = 4;

/// Pictures side by side in reading order. Each cell says its tick and how
/// many seconds before the last picture it was taken.
pub fn contact(frames: &[Frame]) -> Option<Sheet> {
    let last = frames.last()?;
    let columns = COLUMNS.min(frames.len() as u32);
    let rows = (frames.len() as u32).div_ceil(columns);
    let cell = UVec2::new(CELL_WIDTH, (CELL_WIDTH * last.size.y).div_ceil(last.size.x));
    let mut sheet = Sheet::blank(UVec2::new(columns, rows) * (cell + GAP) + GAP);
    for (i, frame) in frames.iter().enumerate() {
        let corner = UVec2::new(i as u32 % columns, i as u32 / columns) * (cell + GAP) + GAP;
        // A window that changed its shape meanwhile leaves the cell partly bare.
        let height = (cell.x * frame.size.y).div_ceil(frame.size.x).min(cell.y);
        sheet.place(frame, corner, UVec2::new(cell.x, height));
        let words = format!("{} -{:.1}S", frame.tick, last.seconds - frame.seconds);
        sheet.words(corner.as_ivec2(), &words, 2, WHITE, BLACK);
    }
    Some(sheet)
}

/// Turns stored depths into greys over the range the picture really has, near
/// white, with both ends of it written in the corner.
pub fn shade_depth(pixels: &mut Vec<u8>, size: UVec2, tiles: impl Fn(f32) -> Option<f32>) {
    let far: Vec<Option<f32>> =
        pixels.chunks_exact(4).map(|raw| tiles(f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))).collect();
    let mut sorted: Vec<f32> = far.iter().step_by(7).filter_map(|d| *d).collect();
    sorted.sort_by(f32::total_cmp);
    let at = |share: f32| sorted.get(((sorted.len() as f32 - 1.0) * share) as usize).copied().unwrap_or(0.0);
    let (near, end) = (at(0.002), at(0.998));
    pixels.clear();
    for d in far {
        let shade = d.map_or(0, |d| 255 - (((d - near) / (end - near).max(1e-3)).clamp(0.0, 1.0) * 235.0) as u8);
        pixels.extend([shade, shade, shade, 255]);
    }
    let mut sheet = Sheet { size, pixels: std::mem::take(pixels) };
    let scale = sheet.stroke() + 1;
    let words = format!("WHITE {near:.1} TO GREY {end:.1} TILES. BLACK IS SKY");
    sheet.words(IVec2::ZERO, &words, scale, WHITE, BLACK);
    *pixels = sheet.pixels;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn plain(size: UVec2, ink: Ink, tick: u64) -> Frame {
        let pixels = [ink[0], ink[1], ink[2], 255].repeat((size.x * size.y) as usize);
        Frame { size, pixels: Arc::new(pixels), seconds: tick as f64 / 20.0, tick }
    }

    fn at(sheet: &Sheet, x: u32, y: u32) -> Ink {
        let i = ((y * sheet.size.x + x) * 4) as usize;
        [sheet.pixels[i], sheet.pixels[i + 1], sheet.pixels[i + 2]]
    }

    #[test]
    fn a_contact_sheet_reads_left_to_right_and_says_its_ticks() {
        let size = UVec2::new(640, 360);
        let frames: Vec<Frame> = (0..8).map(|i| plain(size, [i as u8 * 30, 100, 7], 100 + i * 2)).collect();
        let sheet = contact(&frames).unwrap();
        assert_eq!(sheet.size, UVec2::new(6 * 324 + 4, 2 * 184 + 4));
        assert_eq!(sheet.pixels.len(), (sheet.size.x * sheet.size.y * 4) as usize);
        for i in 0..8u32 {
            let corner = UVec2::new(i % 6, i / 6) * UVec2::new(324, 184) + 4;
            assert_eq!(at(&sheet, corner.x + 160, corner.y + 100), [i as u8 * 30, 100, 7], "cell {i}");
            let patch: Vec<Ink> = (0..80).map(|x| at(&sheet, corner.x + x, corner.y + 5)).collect();
            assert!(patch.contains(&WHITE) && patch.contains(&BLACK), "cell {i} says nothing");
        }
        assert_eq!(at(&sheet, sheet.size.x - 50, sheet.size.y - 50), [18, 18, 20], "past the last cell");
        assert!(contact(&[]).is_none());
    }

    #[test]
    fn a_sheet_with_less_room_still_has_the_first_and_the_last() {
        assert_eq!(spread(3, 24), [0, 1, 2]);
        let picked = spread(360, 24);
        assert_eq!((picked.len(), picked[0], picked[23]), (24, 0, 359));
        assert!(picked.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn picks_are_framed_and_the_picture_inside_is_left_alone() {
        let clean = plain(UVec2::new(800, 600), [10, 20, 30], 1);
        let rect = Rect::new(300.0, 300.0, 400.0, 380.0);
        let marks = [Mark::Point(Vec2::new(100.0, 500.0)), Mark::Box(Rect::new(-50.0, -50.0, 900.0, 900.0))];
        let sheet = mark(&clean, &[rect], &marks);
        assert_eq!(at(&sheet, 350, 340), [10, 20, 30]);
        assert_eq!(at(&sheet, 350, 299), ink_of(0));
        assert_eq!(at(&sheet, 100, 500), ink_of(1));
        assert_eq!(at(&sheet, 2, 300), ink_of(2), "a box larger than the picture shows at its edge");
    }

    #[test]
    fn a_crop_stays_inside_the_picture() {
        let clean = plain(UVec2::new(800, 600), [10, 20, 30], 1);
        let sheet = crop(&clean, Rect::new(780.0, 580.0, 820.0, 620.0)).unwrap();
        assert_eq!(sheet.size, UVec2::splat(48 * 8), "every pixel is eight wide");
        assert!(crop(&clean, Rect::new(900.0, 0.0, 950.0, 50.0)).is_none());
    }

    #[test]
    fn depth_becomes_greys_with_the_near_ones_light() {
        let size = UVec2::new(200, 100);
        let near = 0.1f32;
        let mut pixels: Vec<u8> = (0..size.y)
            .flat_map(|y| (0..size.x).map(move |_| if y > 95 { 0.0 } else { near / (10.0 + y as f32) }))
            .flat_map(f32::to_le_bytes)
            .collect();
        shade_depth(&mut pixels, size, |stored| (stored > 0.0).then(|| near / stored));
        let sheet = Sheet { size, pixels };
        assert!(at(&sheet, 199, 30)[0] > at(&sheet, 199, 80)[0]);
        assert_eq!(at(&sheet, 199, 99), BLACK);
    }
}
