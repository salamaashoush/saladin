//! The inspector as the player sees it: the key that opens it, the world held
//! still meanwhile, and the bench of tools laid over the picture.

mod hand;
mod sheet;
mod view;

use std::collections::{HashMap, HashSet};

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::Virtual;
use saladin_bridge::{FrameSet, Notice, Screen, Settings};
use saladin_interface::keys::{self, Binding};
use saladin_interface::mount::{Mark as Named, Writes};
use saladin_interface::state::{Lent, Nav, Preferences};
use saladin_interface::tips::TIP;

use super::film::{Film, NotFilmed};
use super::pick::OWN;
use super::report::{Reports, Standing};
use super::{Inspector, Mark, Subject};
use crate::control::build::Pen;
use crate::control::pointer::Hand;
use crate::game::session::Session;
use crate::game::shell::Waiting;

/// Holds a mark to the ground it was drawn over while the camera moves.
#[derive(Clone, Debug)]
struct Anchor {
    at: Vec3,
    /// Where that was in the picture, and how deep, when the mark was made.
    middle: Vec2,
    depth: f32,
    drawn: Mark,
}

/// The left button is down on the picture.
#[derive(Clone, Debug)]
struct Stroke {
    path: Vec<Vec2>,
    /// Far enough from where it began to be a mark and not a click.
    wide: bool,
}

/// What is told of one thing.
struct Told {
    subject: Subject,
    value: serde_json::Value,
    sheet: sheet::Sheet,
    since: f64,
}

/// The tools, and how they lie.
#[derive(Resource, Default)]
pub struct Bench {
    /// The clock was stopped here, and is started again here.
    stilled: bool,
    /// The game had this field when the inspector was opened.
    field: Option<Entity>,
    pen: bool,
    aside: bool,
    left: bool,
    stroke: Option<Stroke>,
    /// Where the pointer was when `under` was found, and the eye it was seen with.
    looked: Option<(Vec2, GlobalTransform)>,
    /// Before this moment nothing is looked for again.
    rest: f64,
    refresh: f64,
    seen: Option<GlobalTransform>,
    /// Beside `Inspector::marks`, one for each.
    anchors: Vec<Option<Anchor>>,
    /// Which of the things picked is told about.
    shown: usize,
    told: Option<Told>,
    /// Sections turned over from how they lie by themselves.
    turned: HashSet<String>,
    typed: bool,
    recording: Option<f64>,
    said: Option<(String, f64)>,
    /// The report that is being written, by its id.
    sending: Option<String>,
    read: Option<String>,
    put_away: HashSet<String>,
    /// Reports in sight, by their number, and where.
    pins: Vec<(usize, Vec2)>,
}

/// The player's hand is his own: nothing of the inspector lies over the game,
/// nor does a press that was meant for it still last.
pub fn hands_free(lent: Res<Lent>) -> bool {
    !lent.0
}

fn struck(world: &World) -> bool {
    let keys = world.resource::<ButtonInput<KeyCode>>();
    if keys.get_just_pressed().next().is_none() || !world.resource::<Settings>().inspector {
        return false;
    }
    let key = world.resource::<Preferences>().keys.key(Binding::Inspect);
    if !keys.just_pressed(key) || world.resource::<Nav>().listening.is_some() {
        return false;
    }
    // A letter goes to whatever is being written.
    writing(world).is_none() || keys::name(key).len() > 1
}

/// The field that has the keyboard.
fn writing(world: &World) -> Option<Entity> {
    world.resource::<InputFocus>().get().filter(|e| world.get::<Writes>(*e).is_some())
}

/// Others play this match too, and do not wait.
fn shared(world: &World) -> bool {
    world.get_resource::<Session>().is_some_and(Session::networked)
        || world.resource::<Waiting>().line.lock().is_ok_and(|line| line.is_some())
}

fn hold_still(world: &mut World) {
    let shared = shared(world);
    let mut time = world.resource_mut::<Time<Virtual>>();
    let stilled = !shared && !time.is_paused();
    if stilled {
        time.pause();
    }
    world.resource_mut::<Bench>().stilled |= stilled;
}

fn go_on(world: &mut World) {
    if std::mem::take(&mut world.resource_mut::<Bench>().stilled) {
        world.resource_mut::<Time<Virtual>>().unpause();
    }
}

fn open(world: &mut World) {
    world.resource_mut::<Inspector>().open = true;
    world.resource_mut::<Lent>().0 = true;
    // Whatever the button was in the middle of will not see it come up.
    *world.resource_mut::<Hand>() = Hand::default();
    world.resource_mut::<Pen>().lift();
    let field = writing(world);
    world.resource_mut::<InputFocus>().clear();
    world.resource_mut::<Bench>().field = field;
    hold_still(world);
}

/// Puts the bench out of sight. The hand is given back once nothing is pressed.
fn shut(world: &mut World) {
    world.resource_mut::<Inspector>().open = false;
    let mut bench = world.resource_mut::<Bench>();
    (bench.stroke, bench.looked, bench.seen) = (None, None, None);
    let field = bench.field.take();
    let mut focus = world.resource_mut::<InputFocus>();
    focus.clear();
    if let Some(field) = field.filter(|field| world.get::<Writes>(*field).is_some()) {
        world.resource_mut::<InputFocus>().set(field, bevy::input_focus::FocusCause::Pressed);
    }
    go_on(world);
}

fn clear(world: &mut World) {
    let mut inspector = world.resource_mut::<Inspector>();
    inspector.under.clear();
    inspector.picked.clear();
    inspector.marks.clear();
    inspector.deep = 0;
    let mut bench = world.resource_mut::<Bench>();
    bench.anchors.clear();
    (bench.shown, bench.told) = (0, None);
}

/// Something is open, being recorded, or about to be.
fn stirring(
    inspector: Res<Inspector>,
    (lent, bench): (Res<Lent>, Res<Bench>),
    keys: Res<ButtonInput<KeyCode>>,
) -> bool {
    inspector.open || lent.0 || bench.recording.is_some() || keys.get_just_pressed().next().is_some()
}

fn work(world: &mut World, mut reads: Local<hand::Reads>) {
    let struck = struck(world);
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    if world.resource::<Bench>().recording.is_some() {
        if struck {
            world.resource_mut::<Film>().recording = false;
        }
        if world.resource::<Film>().recording {
            return;
        }
        world.resource_mut::<Bench>().recording = None;
        open(world);
        let frames = world.resource::<Film>().reel.len();
        say(world, format!("{frames} pictures recorded. They go with the report."), now);
    } else if world.resource::<Inspector>().open {
        if struck {
            shut(world);
        }
    } else if struck {
        clear(world);
        open(world);
    }
    if !world.resource::<Inspector>().open {
        let idle = {
            let (keys, buttons) = (world.resource::<ButtonInput<KeyCode>>(), world.resource::<ButtonInput<MouseButton>>());
            let released = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
            !struck
                && buttons.get_pressed().next().is_none()
                && !buttons.any_just_released(released)
                && !keys.any_just_pressed([KeyCode::Escape])
        };
        if idle && world.resource::<Lent>().0 {
            world.resource_mut::<Lent>().0 = false;
        }
        reads.skip(world);
        return;
    }
    if world.resource::<Bench>().stilled && shared(world) {
        go_on(world);
    }
    hand::work(world, &mut reads, now);
}

fn say(world: &mut World, words: String, now: f64) {
    const STAYS: f64 = 9.0;
    world.resource_mut::<Bench>().said = Some((words, now + STAYS));
}

/// Pieces of the bench are out of sight in the pictures it takes, and so is
/// what is said of them.
fn unfilmed(mut commands: Commands, inspector: Res<Inspector>, made: Query<(Entity, &Named), Added<Named>>) {
    for (entity, mark) in &made {
        if mark.0.starts_with(OWN) || inspector.open && mark.0 == TIP {
            commands.entity(entity).insert(NotFilmed);
        }
    }
}

/// An answer that comes while the player plays is told him there.
fn hear(
    reports: Res<Reports>,
    inspector: Res<Inspector>,
    screen: Res<State<Screen>>,
    prefs: Res<Preferences>,
    mut known: Local<HashMap<String, Standing>>,
    mut told: MessageWriter<Notice>,
) {
    for (n, report) in reports.0.iter().enumerate() {
        if known.get(&report.id) == Some(&report.standing) {
            continue;
        }
        known.insert(report.id.clone(), report.standing.clone());
        let news = match report.standing {
            Standing::Answered(_) => "is answered",
            Standing::Failed(_) => "could not be written",
            _ => continue,
        };
        if !inspector.open && *screen.get() == Screen::Playing {
            told.write(Notice::Said(format!("Report {} {news}. {} shows it", n + 1, prefs.keys.name(Binding::Inspect))));
        }
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Bench>()
        .add_systems(Update, work.run_if(stirring).before(FrameSet::Interface))
        .add_systems(Update, hear.run_if(resource_changed::<Reports>).in_set(FrameSet::Publish));
    view::plugin(app);
    app.add_systems(Update, unfilmed.after(saladin_interface::Draw));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Inspector>();
        world.init_resource::<Bench>();
        world.init_resource::<Lent>();
        world.init_resource::<Hand>();
        world.init_resource::<Pen>();
        world.init_resource::<InputFocus>();
        world.init_resource::<Waiting>();
        world.init_resource::<Time<Virtual>>();
        world
    }

    #[test]
    fn the_world_stands_still_while_the_bench_is_open() {
        let mut world = world();
        world.resource_mut::<Hand>().pressed = Some(Vec2::splat(40.0));
        open(&mut world);
        assert!(world.resource::<Time<Virtual>>().is_paused());
        assert!(world.resource::<Lent>().0);
        assert_eq!(world.resource::<Hand>().pressed, None, "a box begun before is never finished");
        shut(&mut world);
        assert!(!world.resource::<Time<Virtual>>().is_paused());
        assert!(world.resource::<Lent>().0, "the hand is given back only once nothing is pressed");
    }

    #[test]
    fn a_clock_that_another_stopped_stays_stopped() {
        let mut world = world();
        world.resource_mut::<Time<Virtual>>().pause();
        open(&mut world);
        shut(&mut world);
        assert!(world.resource::<Time<Virtual>>().is_paused());
    }
}
