//! Maps as pictures: the one being played, with what moves on it, and the one
//! a match is being set up on. Both are painted away from the frame.

use crate::action::UiAction;
use crate::facts::tell::{PING_SECS, Tidings, Weight};
use crate::facts::war::WarFacts;
use crate::facts::{Book, Gather, Me, turn, v2};
use crate::mount::Locates;
use crate::places::{self, Place};
use crate::raster::{self, Sheet};
use crate::state::{Drafted, Preferences};
use crate::theme::{self, Side};
use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use bevy::ui_render::prelude::{UiMaterial, UiMaterialPlugin};
use saladin_bridge::{Act, CameraView, LandPicture, Mode, Room, Screen, Selection, Sighted};
use saladin_protocol::{Body, Building, Map, Member, Owner, PlayerCommand, Settler, Soldier, Vision};
use saladin_sim::sight::{SIGHT_CELL, SIGHT_SIDE};
use saladin_sim::{Domain, Fx, GameMap, MapSpec, Tile, V2, structure_def};
use std::sync::Arc;

const SHEET: u32 = 768;
const PINGS: usize = 4;

/// The map of a match being set up.
#[derive(Resource, Default)]
pub struct Survey {
    pub spec: Option<MapSpec>,
    pub picture: Handle<Image>,
    pub size: f32,
    pub places: Vec<Place>,
    pub seats: Vec<Tile>,
    /// Hundredths of the ground under water, and too steep or broken to cross.
    pub water: i32,
    pub broken: i32,
    /// Another land is asked for than the one that is laid out.
    pub busy: bool,
    task: Option<(MapSpec, Task<Surveyed>)>,
    /// Changes are waited out, so that rolling through seeds lays one map.
    asked: Option<(MapSpec, f32)>,
    /// Lands looked at before, for whoever goes back and forth.
    kept: Vec<(MapSpec, Laid)>,
}

const KEPT: usize = 8;

#[derive(Clone)]
struct Laid {
    picture: Handle<Image>,
    size: f32,
    places: Vec<Place>,
    seats: Vec<Tile>,
    water: i32,
    broken: i32,
}

impl Survey {
    fn show(&mut self, spec: MapSpec, laid: Laid) {
        self.spec = Some(spec);
        self.picture = laid.picture;
        (self.size, self.places, self.seats) = (laid.size, laid.places, laid.seats);
        (self.water, self.broken) = (laid.water, laid.broken);
    }

    /// Only the number of seats is different, not the land.
    fn same_land(&self, spec: MapSpec) -> bool {
        self.spec.is_some_and(|s| (s.seed, s.theatre) == (spec.seed, spec.theatre))
    }
}

struct Surveyed {
    picture: Image,
    size: f32,
    places: Vec<Place>,
    seats: Vec<Tile>,
    water: i32,
    broken: i32,
}

fn survey(spec: MapSpec) -> Surveyed {
    let map = GameMap::generate(spec);
    let n = map.size();
    let tiles = || (0..n * n).map(|i| Tile::new(i % n, i / n));
    let share = |of: usize| (of * 100 / (n * n).max(1) as usize) as i32;
    let water = tiles().filter(|&t| map.passable(Domain::Sea, t)).count();
    let broken = tiles().filter(|&t| !map.passable(Domain::Sea, t) && !map.passable(Domain::Land, t)).count();
    Surveyed {
        picture: raster::paint_vellum(&map, SHEET),
        size: map.size() as f32,
        places: places::name(&map),
        seats: map.seats().iter().map(|s| s.keep).collect(),
        water: share(water),
        broken: share(broken),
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
        let laid = Laid {
            picture: images.add(done.picture),
            size: done.size,
            places: done.places,
            seats: done.seats,
            water: done.water,
            broken: done.broken,
        };
        let spec = *spec;
        s.task = None;
        s.kept.truncate(KEPT - 1);
        s.kept.insert(0, (spec, laid.clone()));
        s.show(spec, laid);
        changed = true;
    }
    // Asked for from the title on, so that it lies ready when the page opens.
    let want = wanted(screen.get(), &draft, &room);
    if let Some(want) = want.filter(|w| Some(*w) != s.spec)
        && let Some((_, laid)) = s.kept.iter().find(|(spec, _)| *spec == want).cloned()
    {
        s.show(want, laid);
        changed = true;
    }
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
        let busy = !s.same_land(want);
        changed |= s.busy != busy;
        s.busy = busy;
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
    /// The land in its own colours, and as a scribe would draw it.
    pub field: Handle<ChartMaterial>,
    pub vellum: Handle<ChartMaterial>,
    /// The whole land by the scribe's hand, for when nothing is hidden any more.
    pub scribed: Handle<Image>,
    /// What moves, drawn over either.
    pub over: Handle<Image>,
    pub size: f32,
    /// Nothing, known and watched, a byte for each tile.
    sight: Handle<Image>,
    of: Option<MapSpec>,
    task: Option<Task<(Option<Image>, Image)>>,
}

/// The land with parchment over what is not known of it.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct ChartMaterial {
    #[uniform(0)]
    look: Vec4,
    #[uniform(0)]
    frame: [Vec4; 2],
    #[uniform(0)]
    pings: [Vec4; PINGS],
    #[texture(1)]
    #[sampler(2)]
    land: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    vellum: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    sight: Handle<Image>,
}

impl UiMaterial for ChartMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("chart.wesl")).with_source("embedded"))
    }
}

impl Ground {
    /// Its picture is still being painted.
    pub fn waiting(&self) -> bool {
        self.task.is_some()
    }
}

fn paint_ground(
    map: Option<Res<Map>>,
    land: Res<LandPicture>,
    mut ground: ResMut<Ground>,
    mut images: ResMut<Assets<Image>>,
    mut charts: ResMut<Assets<ChartMaterial>>,
) {
    let g = ground.bypass_change_detection();
    if let Some(task) = &mut g.task
        && let Some((field, vellum)) = block_on(poll_once(task))
    {
        g.task = None;
        let vellum = images.add(vellum);
        let field = land.0.clone().or_else(|| field.map(|f| images.add(f))).unwrap_or_else(|| vellum.clone());
        let mut chart = |land: Handle<Image>, kept: f32| {
            charts.add(ChartMaterial { look: Vec4::new(kept, g.size, PING_SECS, 0.), frame: default(), pings: default(), land, vellum: vellum.clone(), sight: g.sight.clone() })
        };
        g.scribed = vellum.clone();
        (g.field, g.vellum) = (chart(field, 0.6), chart(vellum.clone(), 0.86));
        ground.set_changed();
        return;
    }
    let Some(map) = map else { return };
    if g.of == Some(map.spec()) {
        return;
    }
    g.of = Some(map.spec());
    g.size = map.size() as f32;
    let n = map.size() as u32;
    g.over = images.add(raster::blank(n, n));
    g.sight = images.add(raster::bytes(SIGHT_SIDE as u32, SIGHT_SIDE as u32));
    let map: Arc<GameMap> = map.0.clone();
    let painted = land.0.is_some();
    g.task = Some(AsyncComputeTaskPool::get().spawn(async move {
        ((!painted).then(|| raster::paint_field(&map, SHEET)), raster::paint_vellum(&map, SHEET))
    }));
    ground.set_changed();
}

/// What this side knows of the land. The charts are touched with it, since a
/// material goes on holding the texture it was made with.
fn know(
    ground: Res<Ground>,
    me: Res<Me>,
    vision: Option<Res<Vision>>,
    mut images: ResMut<Assets<Image>>,
    mut charts: ResMut<Assets<ChartMaterial>>,
) {
    let Some(image) = images.get(&ground.sight) else { return };
    let sight = vision.as_ref().and_then(|v| v.0.get(usize::from(me.team))).filter(|_| !me.above);
    let of = |i: i32| {
        let at = Tile::new(i % SIGHT_SIDE * SIGHT_CELL, i / SIGHT_SIDE * SIGHT_CELL).centre();
        match sight {
            Some(s) if s.sees(at) => 255,
            Some(s) if s.knows(at) => 128,
            Some(_) => 0,
            None => 255,
        }
    };
    let now: Vec<u8> = (0..SIGHT_SIDE * SIGHT_SIDE).map(of).collect();
    if image.data.as_ref() == Some(&now) {
        return;
    }
    if let Some(mut image) = images.get_mut(&ground.sight) {
        image.data = Some(now);
    }
    for chart in [&ground.field, &ground.vellum] {
        if let Some(mut chart) = charts.get_mut(chart) {
            chart.sight = ground.sight.clone();
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Seen<'w, 's> {
    me: Res<'w, Me>,
    war: Res<'w, WarFacts>,
    prefs: Res<'w, Preferences>,
    picked: Res<'w, Selection>,
    sighted: Res<'w, Sighted>,
    pieces: Query<'w, 's, (&'static Owner, &'static Building)>,
    men: Query<'w, 's, (&'static Owner, &'static Member, &'static Body), With<Soldier>>,
    settlers: Query<'w, 's, (&'static Owner, &'static Body), With<Settler>>,
}

/// A few times a second is as often as a dot this small seems to move.
fn mark_ground(ground: Res<Ground>, seen: Seen, mut images: ResMut<Assets<Image>>) {
    let Some(mut image) = images.get_mut(&ground.over) else { return };
    let mut sheet = Sheet::on(&mut image);
    sheet.clear();
    draw_seen(&mut sheet, &seen);
}

/// The camera's frame and the pings change with every frame, and are drawn by
/// the card.
fn frame_charts(
    ground: Res<Ground>,
    view: Res<CameraView>,
    told: Res<Tidings>,
    time: Res<Time<Real>>,
    mut charts: ResMut<Assets<ChartMaterial>>,
    mut rang: Local<bool>,
) {
    let ringing = !told.pings.is_empty();
    if !(ringing || *rang || view.is_changed() || ground.is_changed()) {
        return;
    }
    *rang = ringing;
    let g = view.ground;
    let now = time.elapsed_secs();
    let mut pings = [Vec4::ZERO; PINGS];
    for (slot, &(at, since, weight)) in pings.iter_mut().zip(told.pings.iter().rev()) {
        let grave = match weight {
            Weight::Word | Weight::Good => 0.,
            Weight::Warning => 1.,
            Weight::Grave => 2.,
        };
        *slot = Vec4::new(at.x, at.y, (now - since) / PING_SECS, 1. + grave);
    }
    for chart in [&ground.field, &ground.vellum] {
        if let Some(mut chart) = charts.get_mut(chart) {
            chart.frame = [Vec4::new(g[0].x, g[0].y, g[1].x, g[1].y), Vec4::new(g[2].x, g[2].y, g[3].x, g[3].y)];
            chart.pings = pings;
        }
    }
}

fn draw_seen(sheet: &mut Sheet, seen: &Seen) {
    let dye = |owner: u64| {
        seen.war.banner(owner).map_or(theme::PEARL_DIM, |b| theme::field_of(seen.prefs.dyes.of(b.seat, b.side)).lighter(0.08))
    };
    let friendly = |owner: u64| matches!(seen.war.banner(owner).map(|b| b.side), Some(Side::Mine | Side::Ally)) || seen.me.above;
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
    for b in seen.sighted.0.buildings.iter().filter(|_| !seen.me.above) {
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
    if !seen.me.above {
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
    embedded_asset!(app, "chart.wesl");
    app.add_plugins(UiMaterialPlugin::<ChartMaterial>::default())
        .init_resource::<Survey>()
        .init_resource::<Ground>()
        .add_observer(press_map)
        .add_observer(drag_map)
        .add_systems(Update, (lay, paint_ground).before(crate::Draw))
        .add_systems(Update, (know.run_if(turn(Book::Sight)), mark_ground.run_if(turn(Book::Marks)), frame_charts).after(Gather).run_if(in_state(Screen::Playing)));
}
