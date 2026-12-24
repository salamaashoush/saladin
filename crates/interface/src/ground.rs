//! Maps as pictures: the one being played, with what moves on it, and the one
//! a match is being set up on. Both are painted away from the frame.

use crate::action::UiAction;
use crate::facts::tell::{PING_SECS, Tidings, Weight};
use crate::facts::war::WarFacts;
use crate::facts::{Gather, Me, v2};
use crate::mount::Locates;
use crate::places::{self, Place};
use crate::raster::{self, Sheet};
use crate::state::{Drafted, Nav, Preferences};
use crate::theme::{self, Side};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use saladin_bridge::{Act, CameraView, Mode, Room, Screen, Selection, Sighted};
use saladin_protocol::{Body, Building, Map, Member, Owner, PlayerCommand, Settler, Soldier, Tick, Vision};
use saladin_sim::{Fx, GameMap, MapSpec, Tile, V2, structure_def};
use std::sync::Arc;

const SHEET: u32 = 768;

/// The map of a match being set up.
#[derive(Resource, Default)]
pub struct Survey {
    pub spec: Option<MapSpec>,
    pub picture: Handle<Image>,
    pub size: f32,
    pub places: Vec<Place>,
    pub seats: Vec<Tile>,
    /// Laid out, but not for what is asked now.
    pub busy: bool,
    task: Option<(MapSpec, Task<Surveyed>)>,
    /// Changes are waited out, so that rolling through seeds lays one map.
    asked: Option<(MapSpec, f32)>,
}

struct Surveyed {
    picture: Image,
    size: f32,
    places: Vec<Place>,
    seats: Vec<Tile>,
}

fn survey(spec: MapSpec) -> Surveyed {
    let map = GameMap::generate(spec);
    Surveyed {
        picture: raster::paint_vellum(&map, SHEET),
        size: map.size() as f32,
        places: places::name(&map),
        seats: map.seats().iter().map(|s| s.keep).collect(),
    }
}

/// The map that the page on screen is about.
pub fn wanted(screen: &Screen, draft: &Drafted, room: &Room) -> Option<MapSpec> {
    match (screen, &room.state.lobby) {
        (Screen::Menu, _) => Some(draft.0.map),
        (Screen::Lobby, Some(l)) => {
            let mut spec = l.setup().map;
            spec.players = spec.players.max(2);
            Some(spec)
        }
        _ => None,
    }
}

fn lay(
    screen: Res<State<Screen>>,
    nav: Res<Nav>,
    draft: Res<Drafted>,
    room: Res<Room>,
    time: Res<Time<Real>>,
    mut survey_: ResMut<Survey>,
    mut images: ResMut<Assets<Image>>,
) {
    let s = survey_.bypass_change_detection();
    let mut changed = false;
    if let Some((spec, task)) = &mut s.task
        && let Some(done) = block_on(poll_once(task))
    {
        s.spec = Some(*spec);
        s.picture = images.add(done.picture);
        (s.size, s.places, s.seats) = (done.size, done.places, done.seats);
        s.task = None;
        changed = true;
    }
    let shown = *screen.get() == Screen::Lobby || nav.page == crate::action::Page::Skirmish;
    let want = wanted(screen.get(), &draft, &room).filter(|_| shown);
    if let Some(want) = want.filter(|w| Some(*w) != s.spec) {
        let now = time.elapsed_secs();
        let since = match s.asked {
            Some((spec, t)) if spec == want => t,
            _ => {
                s.asked = Some((want, now));
                now
            }
        };
        if s.task.is_none() && now - since >= 0.15 {
            s.task = Some((want, AsyncComputeTaskPool::get().spawn(async move { survey(want) })));
        }
        changed |= !s.busy;
        s.busy = true;
    } else if s.busy {
        s.busy = false;
        changed = true;
    }
    if changed {
        survey_.set_changed();
    }
}

/// The ground of the match in play.
#[derive(Resource, Default)]
pub struct Ground {
    pub field: Handle<Image>,
    pub vellum: Handle<Image>,
    /// What moves, drawn over either.
    pub over: Handle<Image>,
    pub size: f32,
    of: Option<MapSpec>,
    task: Option<Task<(Image, Image)>>,
}

impl Ground {
    /// Its picture is still being painted.
    pub fn waiting(&self) -> bool {
        self.task.is_some()
    }
}

fn paint_ground(map: Option<Res<Map>>, mut ground: ResMut<Ground>, mut images: ResMut<Assets<Image>>) {
    let g = ground.bypass_change_detection();
    if let Some(task) = &mut g.task
        && let Some((field, vellum)) = block_on(poll_once(task))
    {
        (g.field, g.vellum) = (images.add(field), images.add(vellum));
        g.task = None;
        ground.set_changed();
        return;
    }
    let Some(map) = map else { return };
    if g.of == Some(map.spec()) {
        return;
    }
    g.of = Some(map.spec());
    g.size = map.size() as f32;
    g.over = images.add(raster::blank(map.size() as u32, map.size() as u32));
    let map: Arc<GameMap> = map.0.clone();
    g.task = Some(AsyncComputeTaskPool::get().spawn(async move { (raster::paint_field(&map, SHEET), raster::paint_vellum(&map, SHEET)) }));
    ground.set_changed();
}

/// Everything but the camera's frame, kept so that moving the camera does not
/// draw the armies again.
#[derive(Default)]
struct Under(Vec<u8>, u64);

#[derive(bevy::ecs::system::SystemParam)]
struct Seen<'w, 's> {
    me: Res<'w, Me>,
    war: Res<'w, WarFacts>,
    prefs: Res<'w, Preferences>,
    picked: Res<'w, Selection>,
    vision: Option<Res<'w, Vision>>,
    sighted: Res<'w, Sighted>,
    told: Res<'w, Tidings>,
    pieces: Query<'w, 's, (&'static Owner, &'static Building)>,
    men: Query<'w, 's, (&'static Owner, &'static Member, &'static Body), With<Soldier>>,
    settlers: Query<'w, 's, (&'static Owner, &'static Body), With<Settler>>,
}

fn mark_ground(
    ground: Res<Ground>,
    tick: Res<Tick>,
    seen: Seen,
    view: Res<CameraView>,
    time: Res<Time<Real>>,
    mut images: ResMut<Assets<Image>>,
    mut under: Local<Under>,
) {
    // Four times a second is as often as a dot this small seems to move.
    let beat = tick.0 / 5 + 1;
    let due = under.1 != beat;
    let pinging = !seen.told.pings.is_empty();
    if !due && !view.is_changed() && !pinging {
        return;
    }
    let Some(mut image) = images.get_mut(&ground.over) else { return };
    let n = image.size().x as usize;
    if due {
        under.1 = beat;
        let mut sheet = Sheet::on(&mut image);
        sheet.clear();
        draw_seen(&mut sheet, &seen, n);
        under.0.clear();
        under.0.extend_from_slice(sheet.px);
    }
    let mut sheet = Sheet::on(&mut image);
    if !due {
        sheet.px.copy_from_slice(&under.0);
    }
    let now = time.elapsed_secs();
    for &(at, since, weight) in &seen.told.pings {
        let t = (now - since) / PING_SECS;
        let wave = (now - since).fract();
        let c = match weight {
            Weight::Word | Weight::Good => theme::BRASS_LIGHT,
            Weight::Warning => theme::WARN,
            Weight::Grave => theme::BAD,
        };
        ring(&mut sheet, at, 4. + wave * 16., 1.6, c.with_alpha((1. - t) * (1. - wave)));
        sheet.dot(at, 2.6, c);
    }
    let g = view.ground;
    if g != [Vec2::ZERO; 4] {
        for i in 0..4 {
            sheet.line(g[i], g[(i + 1) % 4], 1.6, theme::NIGHT.with_alpha(0.7));
        }
        for i in 0..4 {
            sheet.line(g[i], g[(i + 1) % 4], 0.8, theme::PEARL);
        }
    }
}

fn ring(s: &mut Sheet, at: Vec2, r: f32, half: f32, c: Color) {
    let spot = |i: i32| at + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 20.) * r;
    for i in 0..20 {
        s.line(spot(i), spot(i + 1), half, c);
    }
}

fn draw_seen(sheet: &mut Sheet, seen: &Seen, n: usize) {
    let sight = seen.vision.as_ref().and_then(|v| v.0.get(usize::from(seen.me.team)));
    if let Some(sight) = sight.filter(|_| !seen.me.watching) {
        for y in 0..n {
            for x in 0..n {
                let at = Tile::new(x as i32, y as i32).centre();
                let dark = if sight.sees(at) {
                    0
                } else if sight.knows(at) {
                    95
                } else {
                    205
                };
                sheet.px[(y * n + x) * 4 + 3] = dark;
            }
        }
    }
    let dye = |owner: u64| {
        seen.war.banner(owner).map_or(theme::PEARL_DIM, |b| theme::field_of(seen.prefs.dyes.of(b.seat, b.side)).lighter(0.08))
    };
    let friendly = |owner: u64| matches!(seen.war.banner(owner).map(|b| b.side), Some(Side::Mine | Side::Ally)) || seen.me.watching;
    let block = |s: &mut Sheet, at: Vec2, half: f32, c: Color| {
        s.block(at, half + 0.9, theme::NIGHT.with_alpha(0.75));
        s.block(at, half, c);
    };
    for (o, b) in seen.pieces.iter().filter(|(o, _)| friendly(o.0)) {
        let line = b.def().size == (1, 1);
        if line {
            sheet.block(v2(b.centre()), 0.7, dye(o.0));
        } else {
            block(sheet, v2(b.centre()), 1.7, dye(o.0));
        }
    }
    for b in seen.sighted.0.buildings.iter().filter(|_| !seen.me.watching) {
        let at = v2(saladin_sim::placement::centre(b.kind, b.at, b.facing));
        if structure_def(b.kind).size == (1, 1) { sheet.block(at, 0.7, dye(b.owner)) } else { block(sheet, at, 1.7, dye(b.owner)) }
    }
    for (o, b) in seen.settlers.iter().filter(|(o, _)| friendly(o.0)) {
        sheet.dot(v2(b.pos), 0.3, dye(o.0).lighter(0.2));
    }
    let mut banners: Vec<(u64, u64, Vec2)> = Vec::new();
    for (o, m, b) in seen.men.iter().filter(|(o, ..)| friendly(o.0)) {
        if !banners.iter().any(|(id, ..)| *id == m.0) {
            banners.push((m.0, o.0, v2(b.pos)));
        }
    }
    if !seen.me.watching {
        banners.extend(seen.sighted.0.companies.iter().map(|c| (c.id, c.owner, v2(c.at))));
    }
    for (id, owner, at) in banners {
        let held = seen.picked.companies.contains(&id);
        sheet.dot(at, if held { 4.6 } else { 3.8 }, if held { theme::PEARL } else { theme::NIGHT });
        sheet.dot(at, 2.9, dye(owner));
    }
}

fn place_on(node: &ComputedNode, at: &UiGlobalTransform, pointer: Vec2, size: f32, window: f32) -> Option<V2> {
    let local = (pointer * window - at.translation) / node.size() + 0.5;
    let p = local * size;
    let ok = local.min_element() >= 0. && local.max_element() <= 1.;
    ok.then(|| V2::new(Fx::from_num(p.x), Fx::from_num(p.y)))
}

#[derive(bevy::ecs::system::SystemParam)]
struct Table<'w, 's> {
    maps: Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform), With<Locates>>,
    ground: Res<'w, Ground>,
    mode: Res<'w, Mode>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    canvas: Res<'w, crate::layout::Canvas>,
    ui: Res<'w, UiScale>,
    out: MessageWriter<'w, UiAction>,
    acts: MessageWriter<'w, Act>,
}

impl Table<'_, '_> {
    fn at(&self, e: Entity, pointer: Vec2) -> Option<V2> {
        let (node, at) = self.maps.get(e).ok()?;
        place_on(node, at, pointer, self.ground.size, self.canvas.scale / self.ui.0)
    }
}

fn press_map(press: On<PointerPress>, mut t: Table) {
    let Some(at) = t.at(press.entity, press.pointer.position) else { return };
    match press.button {
        PointerButton::Primary => {
            if let Mode::Signal(kind) = *t.mode {
                t.out.write(UiAction::Command(PlayerCommand::Signal { at, kind }));
                t.out.write(UiAction::Mode(Mode::Select));
            } else {
                t.out.write(UiAction::Look(at));
            }
        }
        PointerButton::Secondary => {
            let queued = t.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
            t.acts.write(Act::OrderAt { at, queued });
        }
        PointerButton::Middle => {}
    }
}

fn drag_map(drag: On<PointerDrag>, mut t: Table) {
    if drag.button == PointerButton::Primary
        && let Some(at) = t.at(drag.entity, drag.pointer.position)
    {
        t.out.write(UiAction::Look(at));
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Survey>()
        .init_resource::<Ground>()
        .add_observer(press_map)
        .add_observer(drag_map)
        .add_systems(Update, (lay, paint_ground).before(crate::Draw))
        .add_systems(Update, mark_ground.after(Gather).run_if(in_state(Screen::Playing)));
}
