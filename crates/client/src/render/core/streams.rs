//! Turns the generator's channels, which step from tile to tile, into running
//! lines, and measures the country around them.

use bevy::prelude::*;

use super::noise::{noise, ramp};
use super::sim_source::{APRON, TILES};

#[derive(Clone, Copy, Debug)]
pub struct StreamPoint {
    pub at: Vec2,
    /// Half the width of the water.
    pub reach: f32,
    pub level: f32,
    pub bar: f32,
}

/// From the spring down.
#[derive(Clone, Debug, Default)]
pub struct Stream {
    pub points: Vec<StreamPoint>,
}

/// A channel as the generator lays it, stepping from tile to tile.
#[derive(Clone, Debug, Default)]
pub struct Course {
    /// A river, whose bed is cut into the tiles, rather than a streamlet that
    /// runs through the country beside it.
    pub river: bool,
    /// Whether the water wells up at the head, and sinks away at the mouth.
    pub rises: bool,
    pub sinks: bool,
    pub points: Vec<CoursePoint>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CoursePoint {
    pub at: Vec2,
    /// Bank to bank.
    pub width: f32,
    pub level: f32,
    /// Which bank gravel gathers on: 1 on the left, -1 on the right.
    pub bar: f32,
}

/// Tiles over which a stream that reaches nothing dwindles.
const SINKING: f32 = 9.0;

fn relaxed(points: &mut [Vec2], rounds: usize) {
    for _ in 0..rounds {
        let old = points.to_vec();
        for i in 1..old.len().saturating_sub(1) {
            points[i] = old[i] * 0.4 + (old[i - 1] + old[i + 1]) * 0.3;
        }
    }
}

/// The line the water of a course takes.
pub fn run(course: &Course, salt: u32) -> Stream {
    let Some(first) = course.points.first() else { return Stream::default() };
    let own = first.at.x * 3.7 + first.at.y;
    let mut line: Vec<Vec2> = course.points.iter().map(|point| point.at).collect();
    relaxed(&mut line, if course.river { 12 } else { 6 });
    let last = line.len() - 1;
    let mut points = Vec::with_capacity(line.len() * 2);
    let mut lowest = f32::MAX;
    for step in 0..=last * 2 {
        let (i, t) = (step / 2, (step % 2) as f32 * 0.5);
        let j = (i + 1).min(last);
        let (a, b) = (course.points[i], course.points[j]);
        let blend = |a: f32, b: f32| a + (b - a) * t;
        let mut at = line[i].lerp(line[j], t);
        let (walked, left) = (i as f32 + t, (last - i) as f32 - t);
        let mut reach = blend(a.width, b.width) * 0.5;
        let pool = noise(Vec2::new(walked * 0.33, own + 9.0), salt);
        if course.river {
            reach *= 0.90 + pool * 0.2;
        } else {
            // The generator steps from tile to tile; water wanders between them.
            let along = (line[(i + 1).min(last)] - line[i.saturating_sub(1)]).normalize_or(Vec2::X);
            let free = ramp(0.0, 4.0, walked) * ramp(0.0, 4.0, left);
            at += along.perp() * (noise(Vec2::new(walked * 0.21, own), salt) - 0.5) * 1.1 * free;
            reach = (reach * (0.42 + pool * 0.60)).clamp(0.16, 0.85);
            // It wells up in a small basin.
            if course.rises {
                reach = reach.max(0.45 * (1.0 - ramp(0.4, 1.8, walked)));
            }
        }
        if course.sinks {
            reach *= ramp(0.0, SINKING, left);
        }
        lowest = lowest.min(blend(a.level, b.level));
        points.push(StreamPoint { at, reach, level: lowest, bar: blend(a.bar, b.bar) });
    }
    Stream { points }
}

/// Nearest stream water to a point: tiles outside its edge, its level and its
/// current.
#[derive(Clone, Copy)]
pub struct Near {
    pub outside: f32,
    pub level: f32,
    pub flow: Vec2,
    pub reach: f32,
    /// Rises to 1 toward the bank gravel gathers on, and falls to -1 toward
    /// the bank the current scours.
    pub bar: f32,
}

impl Near {
    pub const NONE: Self = Self { outside: f32::MAX, level: 0.0, flow: Vec2::ZERO, reach: 0.0, bar: 0.0 };
}

/// The stream water around every sample of a square map of `side` samples
/// across the apron and all, out to `margin` tiles from its edge.
pub fn chart(streams: &[Stream], side: usize, margin: f32) -> Vec<Near> {
    let scale = (side - 1) as f32 / TILES as f32;
    let mut near = vec![Near::NONE; side * side];
    for stream in streams {
        for ends in stream.points.windows(2) {
            let (a, b) = (ends[0], ends[1]);
            let pad = Vec2::splat(a.reach.max(b.reach) + margin);
            let sample = |v: f32| ((v + APRON as f32) * scale).clamp(0.0, (side - 1) as f32);
            let (low, high) = (a.at.min(b.at) - pad, a.at.max(b.at) + pad);
            let along = b.at - a.at;
            let span = along.length();
            let fall = ((a.level - b.level) / span.max(0.01)).clamp(0.0, 0.5);
            for z in sample(low.y).ceil() as usize..=sample(high.y) as usize {
                for x in sample(low.x).ceil() as usize..=sample(high.x) as usize {
                    let p = Vec2::new(x as f32, z as f32) / scale - APRON as f32 - a.at;
                    let t = (p.dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
                    let reach = a.reach + (b.reach - a.reach) * t;
                    let outside = p.distance(along * t) - reach;
                    let here = &mut near[z * side + x];
                    if outside < here.outside && reach > 0.02 {
                        // Water hurries through the narrows and idles in pools.
                        let speed = 0.35 + fall * 2.5 + (0.45 - reach).max(0.0);
                        *here = Near {
                            outside,
                            level: a.level + (b.level - a.level) * t,
                            flow: along / span.max(1e-4) * speed,
                            reach,
                            bar: (along.perp().dot(p) / span.max(1e-4) / reach).clamp(-1.0, 1.0) * (a.bar + (b.bar - a.bar) * t),
                        };
                    }
                }
            }
        }
    }
    near
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten tiles east, then ten south, one bank to the other two tiles.
    fn bend() -> Course {
        let point = |i: i32| CoursePoint {
            at: Vec2::new(i.min(10) as f32 + 50.0, (i - 10).max(0) as f32 + 50.0),
            width: 2.0,
            level: 3.0 - i as f32 * 0.1,
            bar: if (8..13).contains(&i) { 1.0 } else { 0.0 },
        };
        Course { river: true, points: (0..=20).map(point).collect(), ..default() }
    }

    #[test]
    fn a_river_rounds_its_bends_and_only_falls() {
        let stream = run(&bend(), 3);
        let (first, last) = (stream.points[0], stream.points[stream.points.len() - 1]);
        assert_eq!((first.at, last.at), (Vec2::new(50.0, 50.0), Vec2::new(60.0, 60.0)));
        assert!(stream.points.iter().all(|p| p.at.distance(Vec2::new(60.0, 50.0)) > 0.8), "the corner is still there");
        assert!(stream.points.windows(2).all(|p| p[1].level <= p[0].level));
    }

    #[test]
    fn gravel_gathers_inside_the_bend() {
        let near = chart(&[run(&bend(), 3)], TILES * 2 + 1, 4.0);
        let at = |x: f32, z: f32| near[((z + APRON as f32) * 2.0) as usize * (TILES * 2 + 1) + ((x + APRON as f32) * 2.0) as usize];
        assert!(at(58.5, 51.5).bar > 0.2 && at(59.5, 50.5).bar < 0.2);
        assert!(at(55.0, 50.0).outside < -0.8 && at(55.0, 54.0).outside > 2.5);
    }

    #[test]
    fn a_stream_that_meets_nothing_dwindles() {
        let mut course = bend();
        (course.river, course.sinks) = (false, true);
        let stream = run(&course, 3);
        assert!(stream.points.last().unwrap().reach < 0.01 && stream.points[4].reach > 0.3);
    }
}
