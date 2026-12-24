//! What the RENDERER thinks it is drawing, as JSON.
//!
//! `{"query": "state"}` describes the simulation. Nothing in it can tell you
//! that a unit has no mesh, that a razed building left its root behind, or that
//! two things are stacked on one tile — and those are what a rendering bug
//! looks like from the outside. This answers the render half: one row per
//! drawn thing, plus the sums that make a leak obvious.
//!
//! `{"query": "clock"}` freezes and advances the animation clock. Every pose in
//! the renderer is a function of wall time, so two screenshots of one
//! unchanged world are never the same image and a pixel diff means nothing.
//! Paused, they are identical; advanced by an exact amount, they are
//! reproducible — which is what makes a baseline worth keeping.

use bevy::prelude::*;
use bevy::time::Virtual;
use saladin_protocol::devctl::ClientAsk;
use serde_json::{Value, json};

use crate::render::actors::figures::{Cast, Figure};
use crate::render::actors::props::Wild;
use crate::render::actors::scene::ActorScene;
use crate::render::actors::structures::Town;
use crate::render::sync::{float_y, row_of};

pub fn answer(world: &mut World, ask: ClientAsk) {
    match ask.query.clone().as_str() {
        "render" => {
            let v = inventory(world);
            ask.ok(v);
        }
        "clock" => {
            let v = clock(world, &ask);
            ask.ok(v);
        }
        other => ask.err(format!("unknown query: {other} (render-side names: render, clock)")),
    }
}

/// When the world should stop of its own accord. Asking over the socket and
/// then pausing cannot be exact — frames keep rendering between the poll and
/// the request being served, and one frame of slip is a different pose and a
/// different image.
#[derive(Resource, Default)]
pub struct FreezeAt(pub Option<u64>);

/// Pause the instant the sim reaches the tick asked for, and not a frame later.
pub fn freeze_at_tick(
    at: Res<FreezeAt>,
    tick: Res<saladin_protocol::Tick>,
    mut time: ResMut<Time<Virtual>>,
    mut done: ResMut<FreezeDone>,
) {
    if let Some(want) = at.0
        && tick.0 >= want
        && !time.is_paused()
    {
        time.pause();
        done.0 = true;
    }
}

/// Set once a `pause_at` has fired, so a caller polling `clock` can tell the
/// difference between "not yet" and "stopped".
#[derive(Resource, Default)]
pub struct FreezeDone(pub bool);

/// Freeze or step the animation clock. Pausing stops the fixed-update sim too,
/// which is the point: a frame you can diff is a frame nothing is moving in.
fn clock(world: &mut World, ask: &ClientAsk) -> Value {
    if let Some(at) = ask.req.get("pause_at").and_then(|v| v.as_u64()) {
        world.resource_mut::<FreezeAt>().0 = Some(at);
        world.resource_mut::<FreezeDone>().0 = false;
    }
    let tick = world.resource::<saladin_protocol::Tick>().0;
    let armed = world.resource::<FreezeAt>().0;
    let fired = world.resource::<FreezeDone>().0;
    let mut time = world.resource_mut::<Time<Virtual>>();
    let mut disarm = false;
    if let Some(pause) = ask.flag("pause") {
        if pause {
            time.pause();
        } else {
            time.unpause();
            // only an explicit unpause disarms. Doing it on any reply where the
            // clock happens to be running means a caller POLLING for the freeze
            // cancels the very thing it is waiting for, and waits forever.
            disarm = true;
        }
    }
    let advance = ask.number("advance", 0.0);
    if advance > 0.0 {
        time.advance_by(std::time::Duration::from_secs_f32(advance));
    }
    let paused = time.is_paused();
    let elapsed = time.elapsed_secs();
    if disarm {
        world.resource_mut::<FreezeAt>().0 = None;
        world.resource_mut::<FreezeDone>().0 = false;
    }
    json!({
        "paused": paused,
        "frozen": fired && paused,
        "pause_at": armed,
        "tick": tick,
        "elapsed": elapsed,
    })
}

fn xyz(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

/// How far a drawn thing may sit from the row it is drawing before it is a bug
/// rather than an ease. A figure glides to its place over one tick, and at full
/// speed covers well under a tile in that time.
const DRIFT_MAX: f32 = 3.0;

struct Placed {
    at: Vec2,
    afloat: bool,
    aboard: bool,
    building: Option<saladin_sim::BuildingKind>,
}

fn inventory(world: &mut World) -> Value {
    use saladin_protocol::{Building, GameId, Pos, ResourceNode, Unit};
    let seed = world.resource::<saladin_protocol::WorldConfig>().seed;
    let mut placed: std::collections::BTreeMap<u64, Placed> = Default::default();
    let mut rows = world.query_filtered::<
        (&GameId, &Pos, Option<&Unit>, Option<&Building>),
        Or<(With<Unit>, With<Building>, With<ResourceNode>)>,
    >();
    for (id, pos, unit, building) in rows.iter(world) {
        placed.insert(
            id.0,
            Placed {
                at: Vec2::new(pos.pos.x.to_num(), pos.pos.y.to_num()),
                afloat: unit.is_some_and(|u| saladin_sim::unit_def(u.kind).afloat()),
                aboard: unit.is_some_and(|u| u.garrisoned_in != 0),
                building: building.map(|b| b.kind),
            },
        );
    }

    let mut problems: Vec<Value> = Vec::new();
    let mut note = |id: u64, rule: &str, detail: String| {
        problems.push(json!({ "id": id, "rule": rule, "detail": detail }));
    };
    // Placement refuses a hall in the sea outright, so one here means something
    // went round the rules.
    for (id, row) in &placed {
        if let Some(kind) = row.building
            && !saladin_sim::is_buildable_tile(seed, row.at.x as i32, row.at.y as i32)
        {
            note(*id, "building on ground it could never be founded on", format!("{kind:?} at {:.0}", row.at));
        }
    }

    let field = world.get_resource::<crate::terrain::HeightField>();
    let scene = world.resource::<ActorScene>();
    let mut figures: Vec<(u64, Entity)> = world.resource::<Cast>().figures.iter().map(|(k, v)| (*k, *v)).collect();
    let mut structures: Vec<(u64, Entity)> = world.resource::<Town>().structures.iter().map(|(k, v)| (*k, *v)).collect();
    figures.sort_unstable();
    structures.sort_unstable();
    let mut roots: Vec<Value> = Vec::new();
    for (id, entity) in &figures {
        let (Some(figure), Some(place)) = (world.get::<Figure>(*entity), world.get::<Transform>(*entity)) else {
            note(*id, "drawn thing without its parts", "the entity is gone or bare".into());
            continue;
        };
        let at = place.translation;
        if let Some(row) = placed.get(&row_of(*id)) {
            let drift = at.xz().distance(row.at);
            if drift > DRIFT_MAX {
                note(*id, "drawn away from the row it draws", format!("{drift:.1} tiles from {:.1}", row.at));
            }
            if row.aboard {
                note(*id, "drawn while inside something", "a garrisoned man stands in the open".into());
            }
            if let Some(field) = field {
                let water = float_y(field, seed, at.x, at.z);
                let ground = crate::terrain::bed_height_at(field, at.x, at.z);
                if row.afloat && (at.y - water).abs() > 0.35 {
                    note(*id, "hull off the waterline", format!("y {:.3}, water {water:.3}", at.y));
                }
                if !row.afloat && at.y < ground - 0.35 {
                    note(*id, "unit drawn below its ground", format!("y {:.3}, ground {ground:.3}", at.y));
                }
            }
        }
        roots.push(json!({
            "id": id,
            "look": format!("{:?}", figure.draw.look),
            "pos": xyz(at),
            "yaw": figure.draw.facing,
            "activity": format!("{:?}", figure.draw.activity),
            "clip": format!("{:?}", figure.clip()),
            "speed": figure.speed(),
            "health": figure.draw.health,
            "load": figure.draw.load.map(|good| format!("{good:?}")),
        }));
    }
    for draw in &scene.structures {
        roots.push(json!({
            "id": draw.id,
            "look": format!("{:?}", draw.look),
            "pos": xyz(draw.at),
            "yaw": draw.facing,
            "stage": format!("{:?}", draw.stage),
            "health": draw.health,
            "fire": draw.fire,
            "links": draw.links,
        }));
    }
    for draw in &scene.props {
        roots.push(json!({ "id": draw.id, "look": draw.look, "pos": xyz(draw.at), "scale": xyz(draw.scale) }));
    }

    // Described but not drawn, and drawn but no longer described.
    let drawn: std::collections::HashSet<u64> = figures.iter().chain(&structures).map(|(id, _)| *id).collect();
    let told: std::collections::HashSet<u64> =
        scene.figures.iter().map(|d| d.id).chain(scene.structures.iter().chain(&scene.plans).map(|d| d.id)).collect();
    let mut invisible: Vec<u64> = told.difference(&drawn).copied().collect();
    let mut orphans: Vec<u64> = drawn.difference(&told).copied().collect();
    invisible.sort_unstable();
    orphans.sort_unstable();
    for id in invisible.iter().take(16) {
        note(*id, "described but not drawn", "its model is missing or still loading".into());
    }
    for id in orphans.iter().take(16) {
        note(*id, "drawn but no longer described", "nothing will ever take it away".into());
    }
    let answered: std::collections::HashSet<u64> = told.iter().map(|id| row_of(*id)).collect();
    for (id, _) in placed.iter().filter(|(id, row)| {
        let shown = row.building.is_some() || row.afloat;
        shown && !row.aboard && !answered.contains(*id)
    }) {
        note(*id, "row with nothing drawing it", "the sim has it, the screen does not".into());
    }
    let tallies = json!({
        "roots": roots.len(),
        "figures": figures.len(),
        "structures": structures.len(),
        "props": scene.props.len(),
        "banners": scene.banners.len(),
        "rings": scene.rings.len(),
        "sim_rows": placed.len(),
        "orphans": orphans.len(),
        "invisible": invisible.len(),
        "meshes_loaded": world.resource::<Assets<Mesh>>().len(),
        "materials_loaded": world.resource::<Assets<StandardMaterial>>().len(),
    });
    let wild = world.query::<&Wild>().iter(world).count();
    let terrain_chunks = world.query::<&super::terrain_chunks::TerrainChunk>().iter(world).count();
    let visible_terrain_chunks = world
        .query_filtered::<&ViewVisibility, With<super::terrain_chunks::TerrainChunk>>()
        .iter(world)
        .filter(|visible| visible.get())
        .count();

    let main_terrain_chunks = world.query_filtered::<&bevy::camera::visibility::VisibleEntities, With<crate::camera::GameCamera>>()
        .single(world).map_or(0, |visible| visible.get(std::any::TypeId::of::<Mesh3d>()).iter()
            .filter(|entity| world.get::<super::terrain_chunks::TerrainChunk>(**entity).is_some()).count());
    for (entity, node, text, visibility) in world.query_filtered::<(Entity, Ref<ComputedNode>, &Text, &InheritedVisibility), With<crate::ui::command_center::CommandHeading>>().iter(world) {
        if !node.is_added() && visibility.get() && !text.0.is_empty() && node.size().x <= 0.0 && ui_displayed(world, entity) {
            problems.push(json!({ "rule": "ui_zero_width_heading", "detail": text.0 }));
        }
    }
    json!({
        "tally": tallies,
        "wild": wild,
        "terrain_chunks": terrain_chunks,
        "visible_terrain_chunks": visible_terrain_chunks,
        "main_terrain_chunks": main_terrain_chunks,
        "trails": super::trails::inspection(world),
        "clean": problems.is_empty(),
        "problems": problems,
        "audio": crate::audio::music::inspect(world),
        "orphans": orphans,
        "invisible": invisible,
        "roots": roots,
    })
}

fn ui_displayed(world: &World, entity: Entity) -> bool {
    let mut current = Some(entity);
    while let Some(entity) = current {
        if world.get::<Node>(entity).is_some_and(|node| node.display == Display::None) { return false; }
        current = world.get::<ChildOf>(entity).map(ChildOf::parent);
    }
    true
}
