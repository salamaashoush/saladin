//! A stand to look at one thing closely: whatever `{"query": "stand"}` names is
//! put on open ground or open water, with the camera as near and as low as asked.
//! `SALADIN_SHOW=gallery` opens it; `scripts/gallery.py` goes round everything.

use bevy::prelude::*;
use bevy::render::view::window::screenshot::{Screenshot, ScreenshotCaptured};
use saladin_protocol::devctl::ClientAsk;
use serde::Deserialize;

use super::ActorSystems;
use super::figures::Figure;
use super::models::Models;
use super::scene::*;
use super::showcase::Showcase;
use super::structures::StructureModels;
use crate::camera::{CameraState, GameCamera};
use crate::render::core::frame::Frame;
use crate::render::effects::particles::Particles;
use crate::render::flora::plants::{Foliage, Plant};
use crate::render::stamps::StampLog;
use crate::terrain::{HeightField, height_at, normal_at, water_height_at};
use saladin_sim::{Biome, Domain, Tile};

pub const NAME: &str = "gallery";
const RED: u32 = 0xA82A22;
const BLUE: u32 = 0x1F5FA8;
/// Half the side of the ground kept clear.
const CLEAR: i32 = 11;

fn one() -> f32 {
    1.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stander {
    look: FigureLook,
    #[serde(default)]
    side: Side,
    #[serde(default)]
    at: Vec2,
    #[serde(default)]
    facing: f32,
    #[serde(default)]
    activity: Activity,
    #[serde(default)]
    load: Option<Good>,
    /// Which of the people who wear this look.
    #[serde(default)]
    which: u64,
    #[serde(default)]
    standard: bool,
    #[serde(default)]
    selected: bool,
    #[serde(default = "one")]
    health: f32,
    /// Tiles a second straight ahead; the camera keeps up.
    #[serde(default)]
    pace: f32,
    /// Seconds between blows.
    #[serde(default)]
    beat: Option<f32>,
    /// Seconds after which it dies.
    #[serde(default)]
    dies: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Plan,
    Laid,
    Rising,
    #[default]
    Standing,
    Rubble,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Work {
    look: StructureLook,
    #[serde(default)]
    side: Side,
    #[serde(default)]
    at: Vec2,
    #[serde(default)]
    facing: f32,
    #[serde(default)]
    stage: Phase,
    #[serde(default)]
    done: f32,
    #[serde(default = "one")]
    health: f32,
    #[serde(default)]
    fire: f32,
    #[serde(default)]
    open: bool,
    #[serde(default)]
    busy: bool,
    #[serde(default)]
    links: u8,
    #[serde(default)]
    torn: u8,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Thing {
    look: String,
    #[serde(default)]
    at: Vec2,
    #[serde(default)]
    turn: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Puff {
    look: BurstLook,
    #[serde(default)]
    at: Vec3,
    #[serde(default = "one")]
    force: f32,
    /// Seconds between one and the next.
    every: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flight {
    look: ShotLook,
    from: Vec3,
    to: Vec3,
    seconds: f32,
    every: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Eye {
    /// Degrees round from the front and up from the ground.
    round: f32,
    up: f32,
    far: f32,
    /// What it looks at: tiles across, height, tiles deep.
    at: Vec3,
}

impl Default for Eye {
    fn default() -> Eye {
        Eye { round: 0.0, up: 14.0, far: 4.0, at: Vec3::new(0.0, 0.5, 0.0) }
    }
}

/// What stands there now.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Exhibit {
    figures: Vec<Stander>,
    structures: Vec<Work>,
    props: Vec<Thing>,
    /// Trees and bushes by the name of their kind.
    plants: Vec<Thing>,
    bursts: Vec<Puff>,
    shots: Vec<Flight>,
    afloat: bool,
    /// On trodden earth rather than grass.
    bare: bool,
    eye: Eye,
}

#[derive(Resource, Default)]
struct Gallery {
    shown: Exhibit,
    /// Counts exhibits, so that nobody is taken for who stood there before.
    turn: u64,
    seconds: f32,
    due: Option<(f32, String, ClientAsk)>,
    land: Option<Vec2>,
    sea: Option<Vec2>,
}

pub struct GalleryPlugin;

impl Plugin for GalleryPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var("SALADIN_SHOW").as_deref() != Ok(NAME) {
            return;
        }
        // The game's own actors stand aside, as for any other scene.
        app.insert_resource(Showcase::aside())
            .init_resource::<Gallery>()
            .add_systems(
                Update,
                (clear_ground, describe, plant, shoot)
                    .chain()
                    .in_set(ActorSystems::Describe)
                    .run_if(in_state(saladin_bridge::Screen::Playing)),
            )
            .add_systems(PostUpdate, super::showcase::hide_interface);
    }
}

/// Puts something else on the stand and answers once the picture asked of it, so
/// many seconds later, is written.
pub fn set(world: &mut World, ask: ClientAsk) {
    let word = |key: &str| ask.req.get(key).cloned().unwrap_or_default();
    let shown: Exhibit = match serde_json::from_value(word("show")) {
        Ok(shown) => shown,
        Err(why) => return ask.err(why.to_string()),
    };
    if let Some(prop) = shown.props.iter().find(|p| !known(&p.look)) {
        let why = format!("no prop {}", prop.look);
        return ask.err(why);
    }
    let (after, path) = (word("after").as_f64().unwrap_or(0.3) as f32, word("screenshot").as_str().map(String::from));
    let Some(mut gallery) = world.get_resource_mut::<Gallery>() else { return ask.err("SALADIN_SHOW=gallery is not set") };
    gallery.turn += 1;
    gallery.seconds = 0.0;
    gallery.shown = shown;
    match path {
        Some(path) => gallery.due = Some((after, path, ask)),
        None => ask.ok(serde_json::json!({})),
    }
    world.resource_mut::<ActorScene>().clear();
    world.resource_mut::<Particles>().clear();
    world.resource_mut::<StampLog>().wipe();
    let clock = world.resource::<Frame>().time.x;
    world.query::<&mut Figure>().iter_mut(world).for_each(|mut figure| figure.bury(clock));
}

/// Takes the picture that was asked for when its moment has come.
fn shoot(
    mut gallery: ResMut<Gallery>,
    mut commands: Commands,
    ready: Res<crate::render::readiness::RenderReadiness>,
    presentation: Res<crate::render::readiness::MatchPresentation>,
    capture: Option<Res<crate::dev::CaptureTarget>>,
) {
    if !ready.ready() || !presentation.ready {
        gallery.seconds = 0.0;
        return;
    }
    let now = gallery.seconds;
    let Some((_, path, ask)) = gallery.due.take_if(|due| now >= due.0) else { return };
    let shot = capture.map_or_else(Screenshot::primary_window, |c| Screenshot::image(c.0.clone()));
    let mut ask = Some(ask);
    commands.spawn(shot).observe(move |captured: On<ScreenshotCaptured>| {
        let Some(ask) = ask.take() else { return };
        match crate::devctl_client::write_png(captured.image.clone(), &path) {
            Ok(()) => ask.ok(serde_json::json!({ "path": path })),
            Err(why) => ask.err(why),
        }
    });
}

#[derive(Component)]
struct Planted;

/// Puts up the plants on show, as the wood itself is put up.
fn plant(
    mut commands: Commands,
    gallery: Res<Gallery>,
    foliage: Option<Res<Foliage>>,
    field: Option<Res<HeightField>>,
    before: Query<Entity, With<Planted>>,
    mut shown: Local<u64>,
) {
    let (Some(foliage), Some(field), Some(land)) = (foliage, field, gallery.land) else { return };
    if *shown == gallery.turn {
        return;
    }
    *shown = gallery.turn;
    before.iter().for_each(|entity| commands.entity(entity).despawn());
    for (n, one) in gallery.shown.plants.iter().enumerate() {
        let at = land + one.at;
        let place = Transform::from_xyz(at.x, height_at(&field, at.x, at.y), at.y).with_rotation(Quat::from_rotation_y(one.turn));
        let kind = Plant::ALL.into_iter().find(|plant| format!("{plant:?}") == one.look);
        let Some(model) = kind.and_then(|kind| foliage.model(kind, n as f32 / gallery.shown.plants.len() as f32)) else {
            warn!("no plant {}", one.look);
            continue;
        };
        commands.spawn((Planted, model.body(&foliage.leaves, place))).with_child(model.shadow(&foliage.leaves, Transform::IDENTITY));
    }
}

fn known(prop: &str) -> bool {
    crate::asset_root().join(format!("{}.glb", super::catalogue::CATALOGUE.prop_file(prop))).is_file()
}

/// The flattest open meadow, and the middle of the widest water.
fn clear_ground(
    mut gallery: ResMut<Gallery>,
    field: Option<Res<HeightField>>,
    map: Res<saladin_protocol::Map>,
    mut built: ResMut<crate::render::flora::plants::BuiltOver>,
) {
    let Some(field) = field.filter(|_| gallery.land.is_none()) else { return };
    let around = |step: usize| (-CLEAR..=CLEAR).step_by(step).flat_map(move |z| (-CLEAR..=CLEAR).step_by(step).map(move |x| (x, z)));
    let spots = || (30..354).step_by(4).flat_map(|z| (30..354).step_by(4).map(move |x| (x, z)));
    let rough = |x: i32, z: i32| {
        let (mut low, mut high, mut bare) = (f32::MAX, f32::MIN, 0.0);
        for (dx, dz) in around(2) {
            let tile = Tile::new(x + dx, z + dz);
            if !map.passable(Domain::Land, tile) {
                return f32::MAX;
            }
            bare += if matches!(map.tile(tile).cover, Biome::Grassland | Biome::OliveGrove | Biome::Steppe | Biome::Savanna) { 0.0 } else { 0.05 };
            let y = height_at(&field, tile.tx as f32, tile.ty as f32);
            (low, high) = (low.min(y), high.max(y));
        }
        high - low + bare
    };
    let land = spots().min_by(|a, b| rough(a.0, a.1).total_cmp(&rough(b.0, b.1)));
    let wet = |&(x, z): &(i32, i32)| around(3).filter(|(dx, dz)| map.passable(Domain::Sea, Tile::new(x + dx, z + dz))).count();
    let place = |at: Option<(i32, i32)>| at.map(|(x, z)| Vec2::new(x as f32, z as f32));
    gallery.land = place(land);
    gallery.sea = place(spots().max_by_key(wet).filter(|at| wet(at) > 0));
    let (x, z) = land.unwrap_or_default();
    built.0.extend(around(1).map(|(dx, dz)| (x + dx, z + dz)));
}

fn livery(side: Side) -> Livery {
    Livery { side, colour: if side == Side::Crusader { RED } else { BLUE } }
}

fn describe(
    mut gallery: ResMut<Gallery>,
    field: Option<Res<HeightField>>,
    time: Res<Time>,
    mut scene: ResMut<ActorScene>,
    mut state: ResMut<CameraState>,
    mut lens: Query<&mut Transform, With<GameCamera>>,
    loaded: (Res<Models>, Res<StructureModels>),
) {
    let (Some(field), Some(land)) = (field, gallery.land) else { return };
    let before = gallery.seconds;
    // The clock stands until everything on show has been read from disk.
    if before == 0.0 || loaded.0.settled() && loaded.1.settled() {
        gallery.seconds += time.delta_secs();
    }
    let (now, turn) = (gallery.seconds, gallery.turn);
    let show = &gallery.shown;
    let origin = if show.afloat { gallery.sea.unwrap_or(land) } else { land };
    let ground = |at: Vec2| {
        let p = origin + at;
        let bed = height_at(&field, p.x, p.y);
        Vec3::new(p.x, if show.afloat { water_height_at(&field, p.x, p.y) } else { bed }, p.y)
    };
    let lift = |at: Vec3| ground(at.xz()) + Vec3::Y * at.y;
    // Nothing is thrown before the camera has come to look.
    let comes = |every: f32| before > 0.0 && (before <= time.delta_secs() * 1.5 || (now / every).floor() > (before / every).floor());
    scene.begin(0.0);
    let mut led = Vec2::ZERO;
    for (n, one) in show.figures.iter().enumerate() {
        // The look a figure wears follows from its number.
        let id = turn * 1_000_000 + n as u64 * 1_000 + one.which;
        if one.dies.is_some_and(|at| now >= at) {
            if one.dies.is_some_and(|at| before < at) {
                scene.fallen.push(id);
            }
            continue;
        }
        let ahead = Vec2::new(one.facing.sin(), one.facing.cos()) * one.pace * now;
        led = if n == 0 { ahead } else { led };
        let at = ground(one.at + ahead);
        let mut draw = FigureDraw::new(id, one.look, livery(one.side), at, one.facing);
        if !show.afloat {
            draw.up = normal_at(&field, at.x, at.z);
        }
        draw.activity = one.activity;
        draw.load = one.load;
        draw.health = one.health;
        draw.standard = one.standard;
        draw.selected = one.selected;
        draw.beat = one.beat.map(|seconds| Beat { phase: (now / seconds).fract(), seconds });
        scene.figures.push(draw);
    }
    for (n, one) in show.structures.iter().enumerate() {
        let mut draw = StructureDraw::new(turn * 1_000_000 + 500_000 + n as u64, one.look, livery(one.side), ground(one.at), one.facing);
        draw.stage = match one.stage {
            Phase::Plan => Stage::Plan,
            Phase::Laid => Stage::Laid,
            Phase::Rising => Stage::Rising(one.done),
            Phase::Standing => Stage::Standing,
            Phase::Rubble => Stage::Rubble,
        };
        (draw.health, draw.fire, draw.open, draw.busy) = (one.health, one.fire, one.open, one.busy);
        (draw.links, draw.torn) = (one.links, one.torn);
        scene.structures.push(draw);
    }
    for (n, one) in show.props.iter().enumerate() {
        let look: &'static str = PROPS.get(&one.look);
        let id = turn * 1_000_000 + 700_000 + n as u64;
        let turned = Quat::from_rotation_y(one.turn);
        scene.standing.set(PropDraw { id, look, at: ground(one.at), turn: turned, scale: Vec3::ONE, tint: Vec3::ONE });
    }
    if show.bare {
        let tiles = (-8..=8).flat_map(|z| (-8..=8).map(move |x| Vec2::new(x as f32, z as f32)));
        scene.grounds.extend(tiles.map(|at| GroundDraw { look: GroundLook::Road, at: origin + at, slant: None, done: 1.0, wet: false, fire: false }));
    }
    for one in show.bursts.iter().filter(|b| comes(b.every)) {
        scene.bursts.push(BurstDraw { look: one.look, at: lift(one.at), toward: Vec3::Y, force: one.force });
    }
    for one in show.shots.iter().filter(|s| comes(s.every)) {
        scene.shots.push(ShotDraw { look: one.look, from: lift(one.from), to: lift(one.to), seconds: one.seconds });
    }

    let eye = &show.eye;
    let to = lift(Vec3::new(eye.at.x + led.x, eye.at.y, eye.at.z + led.y));
    let (round, up) = (eye.round.to_radians(), eye.up.to_radians());
    let from = to + Vec3::new(round.sin() * up.cos(), up.sin(), round.cos() * up.cos()) * eye.far;
    state.framed = true;
    state.snap_center(to);
    // What is drawn finely follows from how much the camera takes in.
    state.view_size = eye.far * 20f32.to_radians().tan();
    state.target_view = state.view_size;
    if let Ok(mut camera) = lens.single_mut() {
        let low = height_at(&field, from.x, from.z) + 0.15;
        *camera = Transform::from_translation(from.with_y(from.y.max(low))).looking_at(to, Vec3::Y);
    }
}

/// Names of props live as long as the program, and each is kept once.
struct Names(std::sync::Mutex<std::collections::BTreeSet<&'static str>>);

static PROPS: Names = Names(std::sync::Mutex::new(std::collections::BTreeSet::new()));

impl Names {
    fn get(&self, name: &str) -> &'static str {
        let mut kept = self.0.lock().expect("nobody panics holding this");
        if let Some(name) = kept.get(name) {
            return name;
        }
        let name: &'static str = Box::leak(name.to_owned().into_boxed_str());
        kept.insert(name);
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exhibit_reads_as_the_script_writes_it() {
        let asked = serde_json::json!({
            "figures": [{"look": "knight", "side": "crusader", "at": [1.0, 0.0], "activity": "charge", "pace": 3.4}],
            "structures": [{"look": "high_wall", "stage": "rising", "done": 0.5, "links": 68}],
            "bursts": [{"look": "sparks", "every": 1.0}],
            "eye": {"far": 2.0, "at": [0.0, 0.8, 0.0]},
        });
        let shown: Exhibit = serde_json::from_value(asked).unwrap();
        assert_eq!((shown.figures[0].look, shown.figures[0].health), (FigureLook::Knight, 1.0));
        assert_eq!(shown.eye.up, Eye::default().up);
        assert!(serde_json::from_value::<Exhibit>(serde_json::json!({"figure": []})).is_err(), "a misspelt word is told");
    }
}
