//! What the pointer and the keys do while the bench is open. They come here
//! first and go no farther, but for those that move the camera.

use std::time::Instant;

use bevy::camera::Camera;
use bevy::ecs::message::MessageCursor;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::{PointerId, PointerLocation};
use bevy::prelude::*;
use saladin_interface::action::{Bench as Ask, Field, UiAction};
use saladin_interface::interact::mark::GLASS;
use saladin_interface::mount::{Mark as Named, Writes};
use saladin_interface::state::{CopyText, Cue, Forms};

use super::super::film::{Film, REEL_SECONDS};
use super::super::report::{self, Reports, Standing};
use super::super::tell::tell;
use super::super::{Found, Inspector, Mark, Subject, Wish, eye, pick};
use super::{Anchor, Bench, Stroke, Told, clear, go_on, say, sheet, shut, writing};
use crate::camera::GameCamera;
use crate::control::pointer::DRAG;

pub const WISHES: [(Wish, &str); 3] = [(Wish::Fix, "Fix"), (Wish::Change, "Change"), (Wish::Question, "Question")];

/// Looking may take this share of the time, and no more.
const SHARE: f64 = 0.2;
/// Seconds after which what moves by itself is looked at again.
const AGAIN: f64 = 0.1;
const TOLD_AGAIN: f64 = 1.0;
/// Physical pixels between two points of a line drawn freely.
const STEP: f32 = 3.0;

#[derive(Default)]
pub struct Reads {
    asked: MessageCursor<UiAction>,
    wheel: MessageCursor<MouseWheel>,
}

impl Reads {
    /// What came while the bench was shut was not for it.
    pub fn skip(&mut self, world: &World) {
        self.asked.clear(world.resource::<Messages<UiAction>>());
        self.wheel.clear(world.resource::<Messages<MouseWheel>>());
    }
}

/// Physical pixels in one of the window's own.
fn density(world: &mut World) -> f32 {
    let mut cameras = world.query_filtered::<&Camera, With<GameCamera>>();
    cameras.single(world).ok().and_then(Camera::target_scaling_factor).unwrap_or(1.0)
}

fn pointer(world: &mut World, density: f32) -> Option<Vec2> {
    let mut pointers = world.query::<(&PointerId, &PointerLocation)>();
    let (_, place) = pointers.iter(world).find(|(id, _)| **id == PointerId::Mouse)?;
    Some(place.location.as_ref()?.position * density)
}

/// The pointer is on the picture and not on a panel of the bench.
fn on_glass(world: &World) -> bool {
    let hover = world.resource::<HoverMap>();
    hover.get(&PointerId::Mouse).is_some_and(|under| under.keys().any(|e| world.get::<Named>(*e).is_some_and(|m| m.0 == GLASS)))
}

fn camera_of(world: &mut World) -> Option<(Camera, GlobalTransform)> {
    let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<GameCamera>>();
    cameras.single(world).ok().map(|(camera, pose)| (camera.clone(), *pose))
}

/// Where a place is in the picture, and how far into it.
fn project((camera, pose): &(Camera, GlobalTransform), at: Vec3) -> Option<(Vec2, f32)> {
    let seen = camera.world_to_viewport_with_depth(pose, at).ok()?;
    Some((seen.truncate() * camera.target_scaling_factor()?, seen.z))
}

pub fn work(world: &mut World, reads: &mut Reads, now: f64) {
    let density = density(world);
    let at = pointer(world, density);
    let glass = on_glass(world);
    let asked: Vec<Ask> = reads
        .asked
        .read(world.resource::<Messages<UiAction>>())
        .filter_map(|action| if let UiAction::Bench(ask) = action { Some(ask.clone()) } else { None })
        .collect();
    let turned = wheel(world, reads);
    keys(world, now, if glass { turned } else { 0 });
    for ask in asked {
        carry_out(world, ask, now);
    }
    if !world.resource::<Inspector>().open {
        return;
    }
    if let Some(at) = at {
        press(world, at, glass, density);
        if glass && world.resource::<Bench>().stroke.is_none() {
            look(world, at, now);
        }
    }
    follow(world);
    learn(world, now);
    confirm(world, now);
    let note = &world.resource::<Forms>().note;
    if *note != world.resource::<Inspector>().note {
        let note = note.clone();
        world.resource_mut::<Inspector>().note = note;
    }
    if world.resource::<Bench>().said.as_ref().is_some_and(|(_, until)| now > *until) {
        world.resource_mut::<Bench>().said = None;
    }
}

/// Whole notches turned with Alt held; the wheel by itself is the camera's.
fn wheel(world: &World, reads: &mut Reads) -> i32 {
    let alt = world.resource::<ButtonInput<KeyCode>>().any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let turned: f32 = reads
        .wheel
        .read(world.resource::<Messages<MouseWheel>>())
        .map(|turn| match turn.unit {
            MouseScrollUnit::Line => turn.y,
            MouseScrollUnit::Pixel => turn.y / 40.0,
        })
        .sum();
    match turned {
        _ if !alt || turned == 0.0 => 0,
        t if t.abs() < 1.0 => -t.signum() as i32,
        t => -t.round() as i32,
    }
}

fn keys(world: &mut World, now: f64, turned: i32) {
    let writing = writing(world);
    // The field lets go of the keyboard before the key that did it comes here.
    let wrote = std::mem::replace(&mut world.resource_mut::<Bench>().typed, writing.is_some());
    if writing.is_none() && world.resource::<InputFocus>().get().is_some() {
        // A button pressed once must not go on listening for Enter.
        let mouse = world.resource::<ButtonInput<MouseButton>>();
        if !mouse.pressed(MouseButton::Left) {
            world.resource_mut::<InputFocus>().clear();
        }
    }
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let hit = |key| keys.just_pressed(key);
    let ctrl = ctrl(world);
    let enter = hit(KeyCode::Enter) || hit(KeyCode::NumpadEnter);
    let (escape, undo, tab) = (hit(KeyCode::Escape), hit(KeyCode::KeyZ) && ctrl, hit(KeyCode::Tab));
    let step = turned + i32::from(hit(KeyCode::BracketRight)) - i32::from(hit(KeyCode::BracketLeft));
    if enter && ctrl {
        return send(world, now);
    }
    if escape {
        if world.resource_mut::<Bench>().stroke.take().is_none() && !wrote {
            shut(world);
        }
        return;
    }
    if writing.is_some() || wrote {
        return;
    }
    if undo {
        take_back(world);
    }
    if tab {
        let mut bench = world.resource_mut::<Bench>();
        bench.aside = !bench.aside;
    }
    if enter {
        let mut fields = world.query::<(Entity, &Writes)>();
        if let Some((field, _)) = fields.iter(world).find(|(_, writes)| writes.0 == Field::Note) {
            world.resource_mut::<InputFocus>().set(field, FocusCause::Navigated);
        }
    }
    if step != 0 {
        let mut inspector = world.resource_mut::<Inspector>();
        let last = inspector.under.len().saturating_sub(1);
        inspector.deep = inspector.deep.saturating_add_signed(step as isize).min(last);
    }
}

fn ctrl(world: &World) -> bool {
    let either = [KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::SuperLeft, KeyCode::SuperRight];
    world.resource::<ButtonInput<KeyCode>>().any_pressed(either)
}

fn take_back(world: &mut World) {
    if world.resource_mut::<Inspector>().marks.pop().is_some() {
        world.resource_mut::<Bench>().anchors.pop();
        world.write_message(Cue::Fold);
    }
}

fn carry_out(world: &mut World, ask: Ask, now: f64) {
    match ask {
        Ask::Close => shut(world),
        Ask::Swap => {
            let mut bench = world.resource_mut::<Bench>();
            bench.left = !bench.left;
        }
        Ask::Aside => {
            let mut bench = world.resource_mut::<Bench>();
            bench.aside = !bench.aside;
        }
        Ask::Pen(on) => world.resource_mut::<Bench>().pen = on,
        Ask::Undo => take_back(world),
        Ask::Pick(n) => {
            let mut inspector = world.resource_mut::<Inspector>();
            inspector.deep = n.min(inspector.under.len().saturating_sub(1));
            let add = adding(world);
            choose(world, add);
        }
        Ask::Tell(n) => world.resource_mut::<Bench>().shown = n,
        Ask::Drop(n) => drop_pick(world, n),
        Ask::Fold(name) => {
            let mut bench = world.resource_mut::<Bench>();
            if !bench.turned.remove(&name) {
                bench.turned.insert(name);
            }
        }
        Ask::Copy => {
            let told = world.resource::<Bench>().told.as_ref().and_then(|told| serde_json::to_string_pretty(&told.value).ok());
            if let Some(words) = told {
                world.write_message(CopyText(words));
                say(world, "Copied, all of it.".into(), now);
            }
        }
        Ask::Wish(n) => {
            if let Some((wish, _)) = WISHES.get(n) {
                world.resource_mut::<Inspector>().wish = *wish;
            }
        }
        Ask::Record => {
            shut(world);
            go_on(world);
            world.resource_mut::<Film>().recording = true;
            world.resource_mut::<Bench>().recording = Some(now + REEL_SECONDS);
        }
        Ask::Send => send(world, now),
        Ask::Report(id) => {
            let mut bench = world.resource_mut::<Bench>();
            bench.read = if bench.read.as_ref() == Some(&id) { None } else { Some(id) };
        }
        Ask::PutAway(id) => {
            world.resource_mut::<Bench>().put_away.insert(id);
        }
    }
}

/// There is something to send.
pub fn worth_sending(inspector: &Inspector) -> bool {
    !inspector.picked.is_empty() || !inspector.marks.is_empty() || !inspector.note.trim().is_empty()
}

fn send(world: &mut World, now: f64) {
    let note = world.resource::<Forms>().note.clone();
    world.resource_mut::<Inspector>().note = note;
    if !worth_sending(world.resource::<Inspector>()) {
        world.write_message(Cue::Refuse);
        return say(world, "Pick or mark something, or write a note first.".into(), now);
    }
    let before = world.resource::<Reports>().0.len();
    report::send(world);
    let sending = world.resource::<Reports>().0.get(before).map(|sent| sent.id.clone());
    if sending.is_none() {
        world.write_message(Cue::Refuse);
        return say(world, "The report could not be begun.".into(), now);
    }
    world.write_message(Cue::Seal);
    clear(world);
    world.resource_mut::<Inspector>().note.clear();
    world.resource_mut::<Forms>().note.clear();
    world.resource_mut::<InputFocus>().clear();
    let mut bench = world.resource_mut::<Bench>();
    (bench.said, bench.looked, bench.read) = (None, None, None);
    bench.sending = sending;
}

/// Says where the report went, once it is whole.
fn confirm(world: &mut World, now: f64) {
    let Some(id) = world.resource::<Bench>().sending.clone() else { return };
    let words = world.resource::<Reports>().0.iter().enumerate().find(|(_, sent)| sent.id == id).and_then(|(n, sent)| {
        match &sent.standing {
            Standing::Writing => None,
            Standing::Failed(why) => Some(format!("Report {} could not be written: {}", n + 1, sheet::plain(why))),
            _ => {
                let line = if crate::dev::scripted(crate::dev::is_set) { "" } else { " A line for Claude is on the clipboard." };
                Some(format!("Report {} is written to {}.{line}", n + 1, sheet::plain(&sent.folder.to_string_lossy())))
            }
        }
    });
    if let Some(words) = words {
        world.resource_mut::<Bench>().sending = None;
        say(world, words, now);
    }
}

fn adding(world: &World) -> bool {
    world.resource::<ButtonInput<KeyCode>>().any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
}

fn drop_pick(world: &mut World, n: usize) {
    let mut inspector = world.resource_mut::<Inspector>();
    if n < inspector.picked.len() {
        inspector.picked.remove(n);
        let left = inspector.picked.len();
        let mut bench = world.resource_mut::<Bench>();
        if bench.shown > n || bench.shown >= left {
            bench.shown = bench.shown.saturating_sub(1);
        }
    }
}

/// Picks what is meant, or lets it go if it was picked.
fn choose(world: &mut World, add: bool) {
    let mut inspector = world.resource_mut::<Inspector>();
    let Some(meant) = inspector.meant().cloned() else { return };
    if let Some(n) = inspector.picked.iter().position(|had| had.subject == meant.subject) {
        world.write_message(Cue::Fold);
        return drop_pick(world, n);
    }
    if !add {
        inspector.picked.clear();
    }
    inspector.picked.push(meant);
    let last = inspector.picked.len() - 1;
    world.resource_mut::<Bench>().shown = last;
    world.write_message(Cue::Press);
}

fn press(world: &mut World, at: Vec2, glass: bool, density: f32) {
    let buttons = world.resource::<ButtonInput<MouseButton>>();
    let (down, held, up) =
        (buttons.just_pressed(MouseButton::Left), buttons.pressed(MouseButton::Left), buttons.just_released(MouseButton::Left));
    let turning = eye::turning(world.resource::<ButtonInput<KeyCode>>());
    let mut bench = world.resource_mut::<Bench>();
    if down && glass && !turning {
        bench.stroke = Some(Stroke { path: vec![at], wide: false });
    }
    let Some(stroke) = &mut bench.stroke else { return };
    if stroke.path.last().is_none_or(|last| last.distance(at) >= STEP) {
        stroke.path.push(at);
    }
    stroke.wide |= stroke.path[0].distance(at) > DRAG * density;
    if held && !up {
        return;
    }
    let pen = bench.pen;
    let Some(stroke) = bench.stroke.take() else { return };
    let point = !stroke.wide && ctrl(world);
    if !stroke.wide && !point {
        search(world, stroke.path[0]);
        let add = adding(world);
        return choose(world, add);
    }
    let mark = match (point, pen) {
        (true, _) => Mark::Point(at),
        (false, true) => Mark::Line(thin(&stroke.path, 1.5 * density)),
        (false, false) => Mark::Box(Rect::from_corners(stroke.path[0], at)),
    };
    let anchor = anchor(world, &mark);
    world.resource_mut::<Inspector>().marks.push(mark);
    world.resource_mut::<Bench>().anchors.push(anchor);
}

/// Leaves out the points of a line that lie as good as on it.
pub fn thin(path: &[Vec2], room: f32) -> Vec<Vec2> {
    let (Some(&from), Some(&to)) = (path.first(), path.last()) else { return Vec::new() };
    if path.len() < 3 {
        return path.to_vec();
    }
    let way = (to - from).normalize_or_zero();
    let off = |p: &Vec2| if way == Vec2::ZERO { p.distance(from) } else { (*p - from).perp_dot(way).abs() };
    let (n, far) = path.iter().enumerate().map(|(n, p)| (n, off(p))).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    if far <= room {
        return vec![from, to];
    }
    let mut out = thin(&path[..=n], room);
    out.pop();
    out.extend(thin(&path[n..], room));
    out
}

/// The part of the picture a mark covers.
pub fn frame_of(mark: &Mark) -> Rect {
    match mark {
        Mark::Point(at) => Rect { min: *at, max: *at },
        Mark::Box(frame) => *frame,
        Mark::Line(path) => path
            .iter()
            .fold(None, |frame: Option<Rect>, p| Some(frame.map_or(Rect { min: *p, max: *p }, |r| r.union_point(*p))))
            .unwrap_or_default(),
    }
}

fn anchor(world: &mut World, mark: &Mark) -> Option<Anchor> {
    let middle = frame_of(mark).center();
    let first = pick::under(world, middle).into_iter().next()?;
    let at = first.at.filter(|_| !matches!(first.subject, Subject::Ui(_)))?;
    let (_, depth) = project(&camera_of(world)?, at)?;
    Some(Anchor { at, middle, depth, drawn: mark.clone() })
}

/// The mark as it lies over the same ground now.
fn moved(anchor: &Anchor, to: Vec2, depth: f32) -> Mark {
    let grown = anchor.depth / depth.max(1e-3);
    let place = |p: Vec2| to + (p - anchor.middle) * grown;
    match &anchor.drawn {
        Mark::Point(at) => Mark::Point(place(*at)),
        Mark::Box(frame) => Mark::Box(Rect { min: place(frame.min), max: place(frame.max) }),
        Mark::Line(path) => Mark::Line(path.iter().map(|p| place(*p)).collect()),
    }
}

/// Finds everything under that pixel. What was meant stays meant while it is
/// still there.
fn search(world: &mut World, at: Vec2) {
    let pose = camera_of(world).map(|(_, pose)| pose).unwrap_or_default();
    if world.resource::<Bench>().looked == Some((at, pose)) {
        return;
    }
    let under = pick::under(world, at);
    let mut inspector = world.resource_mut::<Inspector>();
    let meant = inspector.meant().map(|found| found.subject.clone()).filter(|_| inspector.deep > 0);
    inspector.deep = meant.and_then(|meant| under.iter().position(|found| found.subject == meant)).unwrap_or(0);
    inspector.under = under;
    world.resource_mut::<Bench>().looked = Some((at, pose));
}

fn look(world: &mut World, at: Vec2, now: f64) {
    let bench = world.resource::<Bench>();
    if now < bench.rest {
        return;
    }
    if !bench.stilled && now >= bench.refresh {
        world.resource_mut::<Bench>().looked = None;
    }
    let began = Instant::now();
    search(world, at);
    let took = began.elapsed().as_secs_f64();
    let mut bench = world.resource_mut::<Bench>();
    bench.rest = now + took / SHARE;
    if now >= bench.refresh {
        bench.refresh = now + AGAIN;
    }
}

/// Outlines, marks and pins stay with what they are about.
fn follow(world: &mut World) {
    let Some(eye) = camera_of(world) else { return };
    let still = world.resource::<Bench>().stilled;
    let turned = world.resource::<Bench>().seen != Some(eye.1);
    if turned || !still {
        let picked = std::mem::take(&mut world.resource_mut::<Inspector>().picked);
        let picked = picked
            .into_iter()
            .map(|had| match pick::again(world, &had.subject) {
                Some(found) => found,
                None => Found { frame: Rect::default(), ..had },
            })
            .collect();
        world.resource_mut::<Inspector>().picked = picked;
        world.resource_mut::<Bench>().seen = Some(eye.1);
    }
    if turned {
        let anchors = world.resource::<Bench>().anchors.clone();
        for (n, anchor) in anchors.iter().enumerate() {
            if let Some(anchor) = anchor
                && let Some((to, depth)) = project(&eye, anchor.at)
                && let Some(mark) = world.resource_mut::<Inspector>().marks.get_mut(n)
            {
                *mark = moved(anchor, to, depth);
            }
        }
    }
    let away = &world.resource::<Bench>().put_away;
    let pins: Vec<(usize, Vec2)> = world
        .resource::<Reports>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, report)| !away.contains(&report.id))
        .filter_map(|(n, report)| Some((n, project(&eye, report.at?)?.0)))
        .collect();
    if world.resource::<Bench>().pins != pins {
        world.resource_mut::<Bench>().pins = pins;
    }
}

/// Reads up on the thing that is shown.
fn learn(world: &mut World, now: f64) {
    let bench = world.resource::<Bench>();
    let wanted = world.resource::<Inspector>().picked.get(bench.shown).map(|found| found.subject.clone());
    let known = bench.told.as_ref().filter(|told| bench.stilled || now < told.since + TOLD_AGAIN).map(|told| &told.subject);
    if wanted.as_ref() == known {
        return;
    }
    let told = wanted.map(|subject| {
        let value = tell(world, &subject);
        Told { subject, sheet: sheet::read(&value), value, since: now }
    });
    world.resource_mut::<Bench>().told = told;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_its_corners_and_little_else() {
        let across = (0..50).map(|x| Vec2::new(x as f32 * 4.0, 0.0));
        let down = (1..50).map(|y| Vec2::new(196.0, y as f32 * 4.0));
        let path: Vec<Vec2> = across.chain(down).collect();
        assert_eq!(thin(&path, 1.5), [Vec2::ZERO, Vec2::new(196.0, 0.0), Vec2::new(196.0, 196.0)]);
        let ring: Vec<Vec2> = (0..=60).map(|n| Vec2::from_angle(n as f32 * std::f32::consts::TAU / 60.0) * 80.0).collect();
        let kept = thin(&ring, 1.5);
        assert!(kept.len() > 8 && kept.len() < 40, "{}", kept.len());
    }

    #[test]
    fn a_mark_grows_as_its_ground_comes_nearer() {
        let drawn = Mark::Box(Rect::new(90.0, 80.0, 110.0, 120.0));
        let anchor = Anchor { at: Vec3::ZERO, middle: frame_of(&drawn).center(), depth: 20.0, drawn };
        let Mark::Box(frame) = moved(&anchor, Vec2::new(300.0, 300.0), 10.0) else { panic!("a box stays a box") };
        assert_eq!((frame.center(), frame.size()), (Vec2::splat(300.0), Vec2::new(40.0, 80.0)));
    }

    fn found(n: i32) -> Found {
        Found { subject: Subject::Tile(IVec2::new(n, 0)), name: format!("tile {n}"), depth: 1.0, at: None, frame: Rect::new(0.0, 0.0, 9.0, 9.0) }
    }

    #[test]
    fn a_second_click_lets_go_of_what_the_first_picked() {
        let mut world = World::new();
        world.init_resource::<Bench>();
        world.init_resource::<Messages<Cue>>();
        world.insert_resource(Inspector { under: vec![found(1), found(2)], ..default() });
        let picked = |world: &World| world.resource::<Inspector>().picked.iter().map(|found| found.name.clone()).collect::<Vec<_>>();
        choose(&mut world, false);
        world.resource_mut::<Inspector>().deep = 1;
        choose(&mut world, true);
        assert_eq!(picked(&world), ["tile 1", "tile 2"]);
        assert_eq!(world.resource::<Bench>().shown, 1);
        choose(&mut world, false);
        assert_eq!(picked(&world), ["tile 1"]);
        assert_eq!(world.resource::<Bench>().shown, 0);
        choose(&mut world, false);
        assert_eq!(picked(&world), ["tile 2"], "without Shift the new one takes the place of the old");
    }

    #[test]
    fn only_with_alt_does_the_wheel_go_deeper() {
        let mut world = World::new();
        world.init_resource::<Messages<MouseWheel>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        let mut reads = Reads::default();
        let notch = MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: -1.0,
            window: Entity::PLACEHOLDER,
            phase: bevy::input::touch::TouchPhase::Moved,
        };
        world.write_message(notch);
        assert_eq!(wheel(&world, &mut reads), 0);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::AltLeft);
        assert_eq!(wheel(&world, &mut reads), 0, "the notch before is gone");
        world.write_message(notch);
        assert_eq!(wheel(&world, &mut reads), 1);
    }
}
