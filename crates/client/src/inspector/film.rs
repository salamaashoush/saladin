//! The last seconds of the picture, and full pictures or parts of it on demand.

mod lens;
pub mod near;

use std::collections::VecDeque;
use std::sync::Arc;

use bevy::camera::{CameraUpdateSystems, visibility::VisibilitySystems};
use bevy::prelude::*;
use bevy::time::Real;
use saladin_bridge::Settings;

use super::Inspector;
use lens::{Darkroom, Developed, Order, Purpose, Shot};

const BEFORE_SECONDS: f64 = 6.0;
const BEFORE_RATE: f64 = 10.0;
pub const REEL_SECONDS: f64 = 12.0;
const REEL_RATE: f64 = 30.0;
/// Wide enough for a man in the distance to be more than a smudge.
const WIDTH: u32 = 1600;

/// A full picture that has not come back in this time is asked for again.
const ASK_AGAIN: f64 = 2.0;
/// Nobody waits longer than this for one: a window out of sight draws nothing.
const GIVE_UP: f64 = 6.0;

/// One picture. `pixels` are RGBA rows from the top.
#[derive(Clone)]
pub struct Frame {
    pub size: UVec2,
    pub pixels: Arc<Vec<u8>>,
    /// Real seconds since the program started, and the match clock.
    pub seconds: f64,
    pub tick: u64,
}

/// A picture of the film, packed the moment it was taken: twelve seconds of
/// them would fill gigabytes otherwise.
#[derive(Clone)]
pub struct Packed {
    pub size: UVec2,
    pub jpeg: Arc<Vec<u8>>,
    pub seconds: f64,
    pub tick: u64,
}

impl Packed {
    pub fn unpack(&self) -> Option<Frame> {
        use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(self.jpeg.as_slice()), options);
        let pixels = decoder.decode().inspect_err(|problem| warn!("a picture of the film is damaged: {problem}")).ok()?;
        Some(Frame { size: self.size, pixels: Arc::new(pixels), seconds: self.seconds, tick: self.tick })
    }
}

/// What a full picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The game as it is, with its interface and without the inspector.
    Clean,
    /// The land alone.
    Bare,
    /// Near is white. The distances, in tiles, stand in its corner.
    Depth,
    /// Which way every surface faces in the world, as red, green and blue.
    Normals,
    /// Colours before any light falls on them. Water and whatever else is drawn
    /// after the light is missing.
    Unlit,
}

impl Look {
    pub const ALL: [Look; 5] = [Look::Clean, Look::Bare, Look::Depth, Look::Normals, Look::Unlit];

    pub fn file(self) -> &'static str {
        match self {
            Look::Clean => "clean.png",
            Look::Bare => "bare.png",
            Look::Depth => "depth.png",
            Look::Normals => "normals.png",
            Look::Unlit => "unlit.png",
        }
    }
}

/// Marks a root, of the interface or in the world, that is out of sight in the
/// full pictures. It vanishes for the one frame they are taken in.
#[derive(Component, Clone, Copy, Default)]
pub struct NotFilmed;

#[derive(Resource, Default)]
pub struct Film {
    /// Oldest first. Stands still while the inspector is open, so it ends where
    /// the player pressed the key.
    pub before: Vec<Packed>,
    /// What was recorded on purpose, at full pace, while the player watched.
    /// Setting `recording` starts it afresh; it ends by itself when it is full.
    pub reel: Vec<Packed>,
    pub recording: bool,
}

type Then = Box<dyn FnOnce(&mut World, Vec<(Look, Frame)>) + Send + Sync>;

/// Pictures somebody waits for.
struct Sitting {
    number: u64,
    looks: Vec<Look>,
    got: Vec<(Look, Frame)>,
    since: f64,
    asked: Option<f64>,
    closer: Option<near::Closer>,
    then: Then,
}

#[derive(Resource, Default)]
struct Sittings {
    waiting: VecDeque<Sitting>,
    count: u64,
    hidden: Vec<(Entity, Visibility)>,
}

/// Takes full pictures over the next frames and hands them over once. What
/// could not be taken is missing from the list. All of them show one moment.
/// A sitting that is `closer` shows a part instead of the whole.
pub fn shoot(
    world: &mut World,
    looks: &[Look],
    closer: Option<near::Closer>,
    then: impl FnOnce(&mut World, Vec<(Look, Frame)>) + Send + Sync + 'static,
) {
    if !world.contains_resource::<Darkroom>() {
        return then(world, Vec::new());
    }
    let since = world.resource::<Time<Real>>().elapsed_secs_f64();
    let mut unique: Vec<Look> = Vec::with_capacity(looks.len());
    unique.extend(Look::ALL.iter().filter(|look| looks.contains(look)));
    let mut sittings = world.resource_mut::<Sittings>();
    sittings.count += 1;
    let number = sittings.count;
    sittings.waiting.push_back(Sitting { number, looks: unique, got: Vec::new(), since, asked: None, closer, then: Box::new(then) });
}

/// Hands over what there is, for no more frames will be drawn.
pub fn close_up(world: &mut World) {
    if let Some(darkroom) = world.get_resource::<Darkroom>() {
        darkroom.close();
    }
    let Some(mut sittings) = world.get_resource_mut::<Sittings>() else { return };
    for sitting in std::mem::take(&mut sittings.waiting) {
        (sitting.then)(world, sitting.got);
    }
}

pub fn plugin(app: &mut App) {
    lens::build(app);
    app.init_resource::<Film>()
        .init_resource::<Order>()
        .init_resource::<Sittings>()
        .init_resource::<Pace>()
        .add_systems(First, (collect, uncover, hand_over).chain().after(bevy::time::TimeSystems))
        .add_systems(
            PostUpdate,
            (near::go, near::narrow.run_if(resource_exists::<near::Near>), order, cover)
                .chain()
                .before(CameraUpdateSystems)
                .before(TransformSystems::Propagate)
                .before(VisibilitySystems::VisibilityPropagate),
        )
        // After the last view was kept for the next frame to compare with.
        .add_systems(RunFixedMainLoop, near::widen.run_if(resource_exists::<near::Near>).before(RunFixedMainLoopSystems::BeforeFixedMainLoop));
}

#[derive(Resource, Default)]
struct Pace {
    before: f64,
    reel: f64,
    reel_began: Option<f64>,
}

/// Whether one is due, and when the next will be. Being late once does not
/// bring a hurry after it.
fn due(next: &mut f64, now: f64, rate: f64) -> bool {
    if now < *next {
        return false;
    }
    let step = 1.0 / rate;
    *next = (*next + step).max(now + step * 0.5);
    true
}

fn order(
    darkroom: Option<Res<Darkroom>>,
    settings: Option<Res<Settings>>,
    (inspector, near): (Option<Res<Inspector>>, Option<Res<near::Near>>),
    time: Res<Time<Real>>,
    tick: Option<Res<saladin_protocol::Tick>>,
    mut pace: ResMut<Pace>,
    mut film: ResMut<Film>,
    mut order: ResMut<Order>,
) {
    if !order.0.is_empty() {
        order.0.clear();
    }
    let on = settings.is_some_and(|settings| settings.inspector) && darkroom.is_some_and(|darkroom| darkroom.ready());
    let now = time.elapsed_secs_f64();
    let shot = |purpose, width| Shot { purpose, width, seconds: now, tick: tick.as_ref().map_or(0, |tick| tick.0) };
    let still = near.is_some() || inspector.is_some_and(|inspector| inspector.open);
    if on && !still && due(&mut pace.before, now, BEFORE_RATE) {
        order.0.push(shot(Purpose::Before, WIDTH));
    }
    if !film.recording {
        pace.reel_began = None;
        return;
    }
    let began = *pace.reel_began.get_or_insert_with(|| {
        film.reel.clear();
        now
    });
    if now - began >= REEL_SECONDS {
        film.recording = false;
    } else if on && due(&mut pace.reel, now, REEL_RATE) {
        order.0.push(shot(Purpose::Reel, WIDTH));
    }
}

/// Hides the inspector and asks for the pictures of the sitting whose turn it is.
fn cover(
    darkroom: Option<Res<Darkroom>>,
    time: Res<Time<Real>>,
    tick: Option<Res<saladin_protocol::Tick>>,
    mut sittings: ResMut<Sittings>,
    mut order: ResMut<Order>,
    near: Option<Res<near::Near>>,
    mut roots: Query<(Entity, &mut Visibility, Has<Node>), With<NotFilmed>>,
) {
    let now = time.elapsed_secs_f64();
    let Sittings { waiting, hidden, .. } = &mut *sittings;
    let Some(sitting) = waiting.front_mut() else { return };
    if !near::settled(near.as_deref(), sitting) || !darkroom.is_some_and(|darkroom| darkroom.ready()) || sitting.asked.is_some_and(|asked| now - asked < ASK_AGAIN) {
        return;
    }
    sitting.asked = Some(now);
    sitting.got.clear();
    order.0.extend(sitting.looks.iter().map(|look| Shot {
        purpose: Purpose::Full(sitting.number, *look),
        width: 0,
        seconds: now,
        tick: tick.as_ref().map_or(0, |tick| tick.0),
    }));
    // The land is taken before the interface is drawn over it.
    for (root, mut visibility, _) in roots.iter_mut().filter(|root| sitting.closer.is_none() || !root.2) {
        hidden.push((root, *visibility));
        *visibility = Visibility::Hidden;
    }
}

fn uncover(mut sittings: ResMut<Sittings>, mut roots: Query<&mut Visibility, With<NotFilmed>>) {
    if sittings.hidden.is_empty() {
        return;
    }
    for (root, was) in sittings.hidden.drain(..) {
        if let Ok(mut visibility) = roots.get_mut(root) {
            *visibility = was;
        }
    }
}

fn collect(
    darkroom: Option<Res<Darkroom>>,
    mut film: ResMut<Film>,
    mut sittings: ResMut<Sittings>,
    mut fresh: Local<Vec<Developed>>,
) {
    let Some(darkroom) = darkroom else { return };
    darkroom.collect(&mut fresh);
    for developed in fresh.drain(..) {
        match developed {
            Developed::Before(packed) => {
                // Tasks end in any order.
                let at = film.before.partition_point(|kept| kept.seconds <= packed.seconds);
                film.before.insert(at, packed);
                if film.before.len() > (BEFORE_SECONDS * BEFORE_RATE) as usize {
                    film.before.remove(0);
                }
            }
            Developed::Reel(packed) => {
                let at = film.reel.partition_point(|kept| kept.seconds <= packed.seconds);
                film.reel.insert(at, packed);
            }
            Developed::Full(number, look, frame) => {
                if let Some(sitting) = sittings.waiting.iter_mut().find(|sitting| sitting.number == number)
                    && sitting.got.iter().all(|(had, _)| *had != look)
                {
                    sitting.got.push((look, frame));
                }
            }
        }
    }
}

fn hand_over(world: &mut World) {
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let mut sittings = world.resource_mut::<Sittings>();
    let done = |sitting: &Sitting| sitting.got.len() == sitting.looks.len() || now - sitting.since > GIVE_UP;
    let Some(sitting) = sittings.waiting.pop_front_if(|sitting| done(sitting)) else { return };
    if sitting.got.len() < sitting.looks.len() {
        warn!("only {} of {} pictures were taken", sitting.got.len(), sitting.looks.len());
    }
    if let Some(next) = sittings.waiting.front_mut() {
        next.since = now;
    }
    (sitting.then)(world, sitting.got);
}

/// `{"query": "film"}`: what is kept, and how the frames went since last asked.
/// `keep` turns the ring off and on, `record` starts and ends the reel.
pub fn answer(world: &mut World, ask: saladin_protocol::devctl::ClientAsk) {
    if let Some(keep) = ask.flag("keep") {
        world.resource_mut::<Settings>().inspector = keep;
    }
    if let Some(record) = ask.flag("record") {
        world.resource_mut::<Film>().recording = record;
    }
    let film = world.resource::<Film>();
    let span = |first: Option<f64>, last: Option<f64>| first.zip(last).map_or(0.0, |(a, b)| b - a);
    let held: usize = film.before.iter().map(|frame| frame.jpeg.len()).sum();
    ask.ok(serde_json::json!({
        "before": film.before.len(),
        "before_seconds": span(film.before.first().map(|f| f.seconds), film.before.last().map(|f| f.seconds)),
        "before_mb": held / (1 << 20),
        "size": film.before.last().map(|f| f.size.to_array()),
        "reel": film.reel.len(),
        "reel_seconds": span(film.reel.first().map(|f| f.seconds), film.reel.last().map(|f| f.seconds)),
        "reel_mb": film.reel.iter().map(|f| f.jpeg.len()).sum::<usize>() / (1 << 20),
        "recording": film.recording,
        "frames": world.resource::<bevy::diagnostic::FrameCount>().0,
        "seconds": world.resource::<Time<Real>>().elapsed_secs_f64(),
        "gpu_ms": crate::render::core::timings::gpu_spans(world.resource::<bevy::diagnostic::DiagnosticsStore>())
            .into_iter()
            .filter(|(name, _)| name.ends_with("film"))
            .map(|(_, ms)| ms)
            .sum::<f64>(),
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_frame_brings_no_hurry_after_it() {
        let mut next = 0.0;
        let taken = |next: &mut f64, times: &[f64]| times.iter().filter(|now| due(next, **now, 10.0)).count();
        assert_eq!(taken(&mut next, &(0..60).map(|i| f64::from(i) / 60.0).collect::<Vec<_>>()), 10);
        assert_eq!(taken(&mut next, &[5.0, 5.01, 5.02, 5.03]), 1);
    }

    #[test]
    fn the_reel_comes_back_as_it_was_taken() {
        let size = UVec2::new(16, 8);
        let pixels: Vec<u8> = (0..size.x * size.y).flat_map(|_| [200, 100, 50, 255]).collect();
        let mut jpeg = Vec::new();
        jpeg_encoder::Encoder::new(&mut jpeg, 90).encode(&pixels, 16, 8, jpeg_encoder::ColorType::Rgba).unwrap();
        let frame = Packed { size, jpeg: Arc::new(jpeg), seconds: 2.0, tick: 40 }.unpack().unwrap();
        assert_eq!((frame.size, frame.tick, frame.pixels.len()), (size, 40, pixels.len()));
        assert!(frame.pixels.iter().zip(&pixels).all(|(a, b)| a.abs_diff(*b) < 6));
    }

    #[test]
    fn without_a_renderer_the_caller_is_answered_at_once() {
        #[derive(Resource)]
        struct Called(usize);
        let mut world = World::new();
        shoot(&mut world, &Look::ALL, None, |world, got| world.insert_resource(Called(got.len())));
        assert_eq!(world.resource::<Called>().0, 0);
    }
}
