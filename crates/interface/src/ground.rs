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
use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use bevy::ui_render::prelude::{UiMaterial, UiMaterialPlugin};
use saladin_bridge::{Act, CameraView, LandPicture, Mode, Room, Screen, Selection, Sighted};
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
    /// The land in its own colours, and as a scribe would draw it.
    pub field: Handle<ChartMaterial>,
    pub vellum: Handle<ChartMaterial>,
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
            charts.add(ChartMaterial { look: Vec4::new(kept, g.size, 0., 0.), land, vellum: vellum.clone(), sight: g.sight.clone() })
        };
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
    g.sight = images.add(raster::bytes(n, n));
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
    tick: Res<Tick>,
    me: Res<Me>,
    vision: Option<Res<Vision>>,
    mut images: ResMut<Assets<Image>>,
    mut charts: ResMut<Assets<ChartMaterial>>,
    mut last: Local<(u64, Handle<Image>)>,
) {
    let beat = tick.0 / 5 + 1;
    if last.0 == beat && last.1 == ground.sight {
        return;
    }
    let Some(image) = images.get(&ground.sight) else { return };
    *last = (beat, ground.sight.clone());
    let n = image.size().x as usize;
    let sight = vision.as_ref().and_then(|v| v.0.get(usize::from(me.team))).filter(|_| !me.watching);
    let of = |i: usize| {
        let at = Tile::new((i % n) as i32, (i / n) as i32).centre();
        match sight {
            Some(s) if s.sees(at) => 255,
            Some(s) if s.knows(at) => 128,
            Some(_) => 0,
            None => 255,
        }
    };
    let now: Vec<u8> = (0..n * n).map(of).collect();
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
    if due {
        under.1 = beat;
        let mut sheet = Sheet::on(&mut image);
        sheet.clear();
        draw_seen(&mut sheet, &seen);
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

fn draw_seen(sheet: &mut Sheet, seen: &Seen) {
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
    embedded_asset!(app, "chart.wesl");
    app.add_plugins(UiMaterialPlugin::<ChartMaterial>::default())
        .init_resource::<Survey>()
        .init_resource::<Ground>()
        .add_observer(press_map)
        .add_observer(drag_map)
        .add_systems(Update, (lay, paint_ground).before(crate::Draw))
        .add_systems(Update, (know, mark_ground).after(Gather).run_if(in_state(Screen::Playing)));
}
