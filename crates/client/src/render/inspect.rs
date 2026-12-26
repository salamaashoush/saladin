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
use crate::render::actors::scene::ActorScene;
use crate::render::actors::structures::Town;
use crate::render::core::sim_source::flat;
use crate::render::sync::row_of;

pub fn answer(world: &mut World, ask: ClientAsk) {
    match ask.query.clone().as_str() {
        "render" => {
            let v = inventory(world);
            ask.ok(v);
        }
        "inspect" => match pointed(world, &ask) {
            Ok(v) => ask.ok(v),
            Err(why) => ask.err(why),
        },
        "interface" => {
            let shown = ask.flag("shown").unwrap_or(true);
            let mut roots = world.query_filtered::<&mut Visibility, (With<Node>, Without<ChildOf>)>();
            for mut root in roots.iter_mut(world) {
                *root = if shown { Visibility::Inherited } else { Visibility::Hidden };
            }
            ask.ok(json!({ "shown": shown }));
        }
        "clock" => {
            let v = clock(world, &ask);
            ask.ok(v);
        }
        "hand" => {
            let steps = ask.req.get("do").cloned().unwrap_or(json!([]));
            match crate::control::script::take(world, &steps) {
                Ok(v) => ask.ok(v),
                Err(why) => ask.err(why),
            }
        }
        "panels" => {
            let v = crate::control::script::panels(world);
            ask.ok(v);
        }
        "speak" => match speak(world, &ask) {
            Ok(()) => ask.ok(json!({})),
            Err(why) => ask.err(why),
        },
        "client" => {
            let v = client(world);
            ask.ok(v);
        }
        "stand" => crate::render::actors::gallery::set(world, ask),
        "act" => match act(world, &ask) {
            Ok(v) => ask.ok(v),
            Err(why) => ask.err(why),
        },
        "film" => crate::inspector::film::answer(world, ask),
        "reports" => crate::inspector::report::answer(world, ask),
        "memory" => {
            let v = crate::render::core::memory::report(world);
            ask.ok(v);
        }
        other => ask.err(format!("unknown query: {other} (this side answers render, inspect, clock, interface, client, memory, panels, hand, act, speak, stand, film, reports)")),
    }
}

/// Everything under a pixel of the picture, or everything known of one id.
fn pointed(world: &mut World, ask: &ClientAsk) -> Result<Value, String> {
    use crate::inspector::{Found, Subject, pick, tell};
    let brief = |found: &Found| {
        let Rect { min, max } = found.frame;
        json!({
            "subject": format!("{:?}", found.subject),
            "name": found.name,
            "depth": found.depth,
            "at": found.at.map(|p| p.to_array()),
            "frame": [min.x, min.y, max.x, max.y],
        })
    };
    if let Some(at) = ask.req.get("at") {
        let [x, y]: [f32; 2] = serde_json::from_value(at.clone()).map_err(|_| "at is [x, y] in pixels of the picture")?;
        let under = pick::under(world, Vec2::new(x, y));
        let told = match ask.req.get("deep").map(|deep| deep.as_u64().ok_or("deep is a place in the list")) {
            Some(deep) => {
                let deep = deep? as usize;
                let meant = under.get(deep).ok_or_else(|| format!("only {} things lie there", under.len()))?;
                Some(tell::tell(world, &meant.subject))
            }
            None => None,
        };
        return Ok(json!({ "under": under.iter().map(brief).collect::<Vec<_>>(), "told": told }));
    }
    let id = ask.req.get("id").and_then(Value::as_u64).ok_or("inspect needs at or id")?;
    let subjects = [Subject::Figure(id), Subject::Structure(id), Subject::Prop(id)];
    let found: Vec<Found> = subjects.iter().filter_map(|subject| pick::again(world, subject)).collect();
    let told: Vec<Value> = found.iter().map(|found| tell::tell(world, &found.subject)).collect();
    let rows = saladin_protocol::devctl::rows_of(world, row_of(id));
    if found.is_empty() && rows.is_empty() {
        return Err(format!("nothing is known of {id}"));
    }
    Ok(json!({ "drawn": found.iter().map(brief).collect::<Vec<_>>(), "told": told, "rows": rows }))
}

/// What is wrong with the picture as a whole, each with the id it is about.
pub fn problems(world: &mut World) -> Vec<Value> {
    match inventory(world).get_mut("problems").map(Value::take) {
        Some(Value::Array(all)) => all,
        _ => Vec::new(),
    }
}

/// Gives an order for the other side of a match on this machine alone.
fn speak(world: &mut World, ask: &ClientAsk) -> Result<(), String> {
    let player = ask.req.get("for").and_then(Value::as_u64).ok_or("speak needs the player it is for")?;
    let command = saladin_protocol::devctl::command_from_json(ask.req.get("command").ok_or("speak needs a command")?)?;
    let mut session = world.get_resource_mut::<crate::game::session::Session>().ok_or("no match is running")?;
    let line = session.line.get_mut().expect("held for a moment only");
    if line.speak_for(player, command) { Ok(()) } else { Err("that player speaks for himself".into()) }
}

/// Starts and leaves matches, and picks up a building to place, the way the
/// interface would.
fn act(world: &mut World, ask: &ClientAsk) -> Result<Value, String> {
    use saladin_bridge::{Act, Mode, Plan, Shell};
    let word = |key: &str| ask.req.get(key).and_then(Value::as_str);
    let act = match word("name").unwrap_or_default() {
        "skirmish" => {
            let number = |key: &str| ask.req.get(key).and_then(Value::as_u64);
            let theatre = number("theatre").and_then(|n| saladin_sim::Theatre::from_u8(n as u8)).unwrap_or_default();
            let faction = number("faction").and_then(|n| saladin_sim::Faction::from_u8(n as u8));
            let faction = faction.unwrap_or(saladin_sim::Faction::Ayyubid);
            Act::Shell(Shell::Skirmish(crate::dev::skirmish(number("seed").unwrap_or(1), theatre, faction)))
        }
        "host" => Act::Shell(Shell::Host),
        "join" => Act::Shell(Shell::Join {
            address: word("address").ok_or("join needs an address")?.into(),
            intent: match word("code") {
                Some(code) => saladin_protocol::JoinIntent::JoinRoom { code: code.into() },
                None if ask.flag("room").unwrap_or(false) => saladin_protocol::JoinIntent::CreateRoom,
                None => saladin_protocol::JoinIntent::Direct,
            },
        }),
        // A lobby word as it goes on the wire.
        "tell" => {
            let word = ask.req.get("word").cloned().ok_or("tell needs a word")?;
            Act::Shell(Shell::Tell(serde_json::from_value(word).map_err(|why| why.to_string())?))
        }
        "leave" => Act::Shell(Shell::Leave),
        "save" => Act::Shell(Shell::Match(saladin_bridge::MatchCommand::Save)),
        "load" => Act::Shell(Shell::Match(saladin_bridge::MatchCommand::Load)),
        "pause" => Act::Shell(Shell::Match(saladin_bridge::MatchCommand::Pause(ask.flag("on").unwrap_or(true)))),
        "quit" => Act::Shell(Shell::Quit),
        "report" => {
            let folder = word("folder").ok_or("report needs a folder")?;
            crate::inspector::report::open(world, std::path::Path::new(folder))?;
            return Ok(json!({}));
        }
        "build" => {
            let kind = word("kind").unwrap_or_default();
            let found = saladin_sim::BuildingKind::ALL.iter().find(|k| format!("{k:?}").eq_ignore_ascii_case(kind));
            Act::Mode(Mode::Build(Plan::of(*found.ok_or_else(|| format!("no building is called {kind}"))?)))
        }
        "select" => Act::Mode(Mode::Select),
        other => return Err(format!("no act is called {other}")),
    };
    world.write_message(act);
    Ok(json!({}))
}

/// What this window holds: its screen, the selection and the plan in hand.
fn client(world: &World) -> Value {
    let selection = world.resource::<saladin_bridge::Selection>();
    let hint = world.resource::<saladin_bridge::BuildHint>();
    let hover = world.resource::<saladin_bridge::Hover>();
    let focus = world.resource::<saladin_bridge::InterfaceFocus>();
    let loading = world.resource::<saladin_bridge::Loading>();
    let shown = world.resource::<super::readiness::MatchPresentation>();
    json!({
        "screen": format!("{:?}", world.resource::<State<saladin_bridge::Screen>>().get()),
        "loading": { "share": loading.share, "doing": loading.doing },
        "ready": shown.ready,
        "player": world.resource::<saladin_bridge::LocalPlayer>().id,
        "selection": {
            "companies": selection.companies,
            "men": selection.men,
            "settlers": selection.settlers,
            "commander": selection.commander,
            "building": selection.building,
            "other": selection.other,
        },
        "mode": format!("{:?}", world.resource::<saladin_bridge::Mode>()),
        "hint": {
            "tiles": hint.tiles,
            "refused": hint.refused,
            "cost": hint.cost.0,
            "affordable": hint.affordable,
            "fault": hint.fault.map(|fault| fault.to_string()),
        },
        "hover": { "id": hover.id, "company": hover.company },
        "panels_hold": { "pointer": focus.pointer, "keys": focus.typing },
        "script_left": crate::control::script::left(world),
    })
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
    let speed = ask.number("speed", 0.0);
    if speed > 0.0 {
        time.set_relative_speed(speed.min(16.0));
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
    /// How long a file follows it.
    train: f32,
    /// Whether this side should be looking at it.
    shown: bool,
}

pub fn inventory(world: &mut World) -> Value {
    use bevy::ecs::system::SystemState;
    use saladin_protocol::{Body, Building, GameId, Housed, Node, Owner, Realm, Soldier};
    if !world.contains_resource::<saladin_protocol::Map>() {
        return json!({ "clean": true, "problems": [], "audio": crate::audio::music::inspect(world) });
    }
    let map = world.resource::<saladin_protocol::Map>().clone();
    let mut placed: std::collections::BTreeMap<u64, Placed> = Default::default();
    let mut problems: Vec<Value> = Vec::new();
    let mut note = |id: u64, rule: &str, detail: String| {
        problems.push(json!({ "id": id, "rule": rule, "detail": detail }));
    };
    let mut teams = world.query::<(&GameId, &Realm)>();
    let teams: std::collections::HashMap<u64, u8> = teams.iter(world).map(|(id, realm)| (id.0, realm.team)).collect();
    let mut rows = world.query::<(&GameId, &Owner, &Body, Has<Housed>, Option<&Soldier>, Has<saladin_protocol::Caravan>, Option<&saladin_protocol::Commander>)>();
    let mut buildings = world.query::<(&GameId, &Owner, &Building)>();
    let mut nodes = world.query::<(&GameId, &Node)>();
    let mut eyes: SystemState<crate::game::sight::Eyes> = SystemState::new(world);
    let eyes = eyes.get(world).expect("the match has eyes while its map is here");
    let own = |owner: &Owner| eyes.all() || teams.get(&owner.0).is_some_and(|team| eyes.mine(*team));
    let planned = |owner: &Owner| teams.get(&owner.0).is_some_and(|team| eyes.mine(*team));
    for (id, owner, body, aboard, soldier, leads, commander) in rows.iter(world) {
        placed.insert(id.0, Placed {
            at: flat(body.pos),
            afloat: soldier.is_some_and(|s| saladin_sim::company_def(s.kind).domain == saladin_sim::Domain::Sea),
            aboard,
            train: if leads { crate::render::sync::train() } else { 0.0 },
            // A commander taken captive is off the field.
            shown: own(owner) && commander.is_none_or(|c| c.fate == saladin_protocol::Fate::Free),
        });
    }
    for (id, owner, building) in buildings.iter(world) {
        // Placement refuses a hall in the sea outright, so one here means
        // something went round the rules.
        if saladin_sim::placement::covered(building.kind, building.at, building.facing).any(|t| !map.contains(t)) {
            note(id.0, "building off the map", format!("{:?} at {:?}", building.kind, building.at));
        }
        let drawn = crate::render::sync::structure_look(building.kind, building.level).is_some();
        placed.insert(id.0, Placed {
            at: crate::render::sync::drawn_centre(building.kind, building.at, building.facing),
            afloat: false,
            aboard: false,
            train: 0.0,
            shown: drawn && own(owner) && (building.state != saladin_sim::BuildState::Blueprint || planned(owner)),
        });
    }
    for (id, node) in nodes.iter(world) {
        placed.insert(id.0, Placed { at: flat(node.at), afloat: false, aboard: false, train: 0.0, shown: false });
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
            if drift > DRIFT_MAX + row.train + figure.draw.late {
                note(*id, "drawn away from the row it draws", format!("{drift:.1} tiles from {:.1}", row.at));
            }
            if row.aboard {
                note(*id, "drawn while inside something", "a housed man stands in the open".into());
            }
            if let Some(field) = field {
                let water = crate::terrain::water_height_at(field, at.x, at.z);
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
    for draw in scene.props.iter().chain(scene.standing.iter()) {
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
        row.shown && !row.aboard && !answered.contains(*id)
    }) {
        note(*id, "row with nothing drawing it", "the sim has it, the screen does not".into());
    }
    let tallies = json!({
        "roots": roots.len(),
        "figures": figures.len(),
        "structures": structures.len(),
        "props": scene.props.len() + scene.standing.len(),
        "banners": scene.banners.len(),
        "rings": scene.rings.len(),
        "sim_rows": placed.len(),
        "orphans": orphans.len(),
        "invisible": invisible.len(),
        "meshes_loaded": world.resource::<Assets<Mesh>>().len(),
        "materials_loaded": world.resource::<Assets<StandardMaterial>>().len(),
    });
    let ground_chunks = world.query::<&super::ground::GroundChunk>().iter(world).count();
    let visible_ground_chunks = world
        .query_filtered::<&ViewVisibility, With<super::ground::GroundChunk>>()
        .iter(world)
        .filter(|visible| visible.get())
        .count();
    json!({
        "tally": tallies,
        "ground_chunks": ground_chunks,
        "visible_ground_chunks": visible_ground_chunks,
        "clean": problems.is_empty(),
        "problems": problems,
        "audio": crate::audio::music::inspect(world),
        "orphans": orphans,
        "invisible": invisible,
        "roots": roots,
    })
}
