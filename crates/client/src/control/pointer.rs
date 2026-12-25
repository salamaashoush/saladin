use bevy::prelude::*;
use saladin_bridge::{Hover, InterfaceFocus, Mode, Notice, Selection, Verb};
use saladin_protocol::{PlayerCommand, Why, Yard};
use saladin_sim::{Fx, V2};

use super::orders::{self, Front};
use super::{build, company_of, me, row, select, send};
use crate::camera::{GameCamera, pick_ground};
use crate::dev::PreviewCursor;
use crate::render::actors::scene::ActorScene;
use crate::render::sync::row_of;
use crate::terrain::HeightField;

/// Pixels a held button must travel before it is a drag and not a click.
pub const DRAG: f32 = 7.0;
const DOUBLE_CLICK: f64 = 0.32;

pub fn to_sim(at: Vec3) -> V2 {
    V2::new(Fx::from_num(at.x), Fx::from_num(at.z))
}

/// Where the pointer is this frame.
#[derive(Resource, Default)]
pub struct Pointer {
    pub screen: Option<Vec2>,
    pub ray: Option<Ray3d>,
    pub ground: Option<Vec3>,
    /// Over a panel, so presses are not the map's.
    pub covered: bool,
    /// Where a script holds it.
    pub forced: Option<Vec2>,
}

/// What the buttons are in the middle of.
#[derive(Resource, Default)]
pub struct Hand {
    /// Corner of a selection box, where the left button went down.
    pub pressed: Option<Vec2>,
    pub front: Option<Front>,
    last_click: Option<(f64, Vec2)>,
}

pub fn read(
    mut pointer: ResMut<Pointer>,
    focus: Res<InterfaceFocus>,
    windows: Query<&Window>,
    preview: Option<Res<PreviewCursor>>,
    camera: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
) {
    let Ok((camera, pose)) = camera.single() else { return };
    let share = preview.and_then(|share| Some(camera.logical_viewport_size()? * share.0));
    let window = || windows.single().ok().and_then(Window::cursor_position);
    pointer.screen = pointer.forced.or(share).or_else(window);
    pointer.covered = focus.pointer;
    pointer.ray = pointer.screen.and_then(|at| camera.viewport_to_world(pose, at).ok());
    pointer.ground = pointer.screen.and_then(|at| pick_ground(camera, pose, at, field.as_deref()));
}

/// The nearest drawn thing under the pointer, as the row it stands for.
pub fn under(world: &World) -> Option<u64> {
    let ray = world.resource::<Pointer>().ray?;
    let scene = world.resource::<ActorScene>();
    // A man on a wall is meant before the wall he stands on.
    let figure = scene.figure_under(ray).map(|(far, id)| (far - 0.6, id));
    let structure = scene.structure_under(ray);
    // Engines are brought up against stone, not against whoever walks by it.
    let battered = structure.filter(|hit| orders::engines_out(world) && orders::hostile_work(world, row_of(hit.1)));
    if let Some(hit) = battered {
        return Some(row_of(hit.1));
    }
    let prop = scene.prop_under(ray);
    // Leaves make way for the soldier behind them, so he is the one meant.
    let marches = figure.is_some_and(|(_, id)| company_of(world, row_of(id)).is_some());
    let hits = [figure, structure, prop.filter(|_| !marches)];
    let hit = hits.into_iter().flatten().min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(row_of(hit.1)).filter(|id| *id != 0)
}

pub fn hover(world: &mut World) {
    let pointer = world.resource::<Pointer>();
    let (covered, ground) = (pointer.covered, pointer.ground.map(to_sim));
    let id = if covered { None } else { under(world) };
    let company = id.and_then(|id| company_of(world, id));
    world.resource_mut::<Hover>().set_if_neq(Hover { id, ground, company });
}

/// Whether this click follows another on the same spot.
fn doubled(world: &mut World, at: Vec2) -> bool {
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let hand = &mut *world.resource_mut::<Hand>();
    let twice = hand.last_click.is_some_and(|(then, spot)| now - then < DOUBLE_CLICK && spot.distance(at) < DRAG);
    hand.last_click = if twice { None } else { Some((now, at)) };
    twice
}

pub fn drive(world: &mut World) {
    let buttons = world.resource::<ButtonInput<MouseButton>>();
    let (left, right) = (MouseButton::Left, MouseButton::Right);
    let (down, up) = (buttons.just_pressed(left), buttons.just_released(left));
    let (alt_down, alt_up) = (buttons.just_pressed(right), buttons.just_released(right));
    let pointer = world.resource::<Pointer>();
    let (covered, ground) = (pointer.covered, pointer.ground);
    let Some(screen) = pointer.screen else { return };
    let twice = down && !covered && doubled(world, screen);
    if let Some(ground) = ground
        && let Some(front) = &mut world.resource_mut::<Hand>().front
    {
        front.to = ground;
        front.to_screen = screen;
    }
    match world.resource::<Mode>().clone() {
        Mode::Build(plan) => {
            if covered && !up {
                return;
            }
            let presses = build::Presses { down, up, back: alt_down };
            build::pointer(world, plan, presses);
        }
        Mode::Target(verb) => {
            if alt_down {
                world.insert_resource(Mode::Select);
                world.resource_mut::<Hand>().front = None;
            } else if down && !covered {
                start_front(world, screen, ground, Some(verb));
            } else if up && let Some(front) = world.resource_mut::<Hand>().front.take() {
                orders::finish(world, &front);
                if !orders::queueing(world) {
                    world.insert_resource(Mode::Select);
                }
            }
        }
        Mode::Raze => {
            if !covered || up {
                super::strike::pointer(world, build::Presses { down, up, back: alt_down });
            }
        }
        Mode::Rally(building) => {
            if (down || alt_down) && !covered {
                if down && let Some(ground) = ground {
                    rally(world, building, to_sim(ground));
                }
                world.insert_resource(Mode::Select);
            }
        }
        Mode::Signal(kind) => {
            if (down || alt_down) && !covered {
                if down && let Some(ground) = ground {
                    send(world, PlayerCommand::Signal { at: to_sim(ground), kind });
                }
                world.insert_resource(Mode::Select);
            }
        }
        Mode::Select => {
            if down && !covered {
                world.resource_mut::<Hand>().pressed = Some(screen);
                if twice {
                    select::all_like(world);
                    world.resource_mut::<Hand>().pressed = None;
                }
            } else if up && let Some(from) = world.resource_mut::<Hand>().pressed.take() {
                if from.distance(screen) > DRAG {
                    select::within(world, Rect::from_corners(from, screen));
                } else {
                    select::click(world);
                }
            }
            if alt_down && !covered {
                begin_right(world, screen, ground);
            } else if alt_up && let Some(front) = world.resource_mut::<Hand>().front.take() {
                orders::finish(world, &front);
            }
        }
    }
}

fn start_front(world: &mut World, screen: Vec2, ground: Option<Vec3>, verb: Option<Verb>) {
    let Some(ground) = ground else { return };
    let target = under(world);
    world.resource_mut::<Hand>().front =
        Some(Front { from: ground, to: ground, from_screen: screen, to_screen: screen, target, verb });
}

fn begin_right(world: &mut World, screen: Vec2, ground: Option<Vec3>) {
    let selection = world.resource::<Selection>();
    if selection.marches() || !selection.men.is_empty() {
        start_front(world, screen, ground, None);
    } else if !selection.settlers.is_empty() {
        let settlers = selection.settlers.clone();
        orders::put_to_work(world, settlers);
    } else if let Some(building) = selection.building
        && let Some(ground) = ground
    {
        rally(world, building, to_sim(ground));
    }
}

fn rally(world: &mut World, building: u64, at: V2) {
    if super::owner(world, building) != me(world) || row::<Yard>(world, building).is_none() {
        world.write_message(Notice::Refused { why: Why::WrongKind, at: Some(at) });
        return;
    }
    send(world, PlayerCommand::Rally { building, at: Some(at) });
    world.resource_mut::<super::feedback::Echo>().mark(at, super::feedback::MARCH);
}

pub fn let_go(world: &mut World) {
    world.insert_resource(Hand::default());
    world.insert_resource(build::Pen::default());
    world.insert_resource(super::strike::Strike::default());
    world.insert_resource(super::feedback::Echo::default());
    world.insert_resource(super::select::Parting::default());
    world.insert_resource(super::script::Script::default());
    world.resource_mut::<Pointer>().forced = None;
    let mut scene = world.resource_mut::<ActorScene>();
    scene.plans.clear();
    scene.plan_rings.clear();
    scene.plan_lines.clear();
}
