//! Everything the program knows of one thing: its rows in the simulation, what
//! the renderer draws for it and from which files, and what is known to be
//! wrong with it.

use bevy::prelude::*;
use bevy::ui::{CalculatedClip, ComputedNode, ComputedStackIndex, UiGlobalTransform};
use saladin_interface::art::SurfaceMaterial;
use saladin_interface::ground::ChartMaterial;
use saladin_interface::mount::{Acts, MadeAt, Mark, Skin, Tipped, View as Mounted};
use saladin_protocol::devctl::rows_of;
use saladin_protocol::{GameIndex, Map, Member, Owner, Realm};
use saladin_sim::{Domain, Tile};
use serde_json::{Map as Json, Value, json};

use super::Subject;
use super::pick::{self, Bounds};
use super::solid::{Probe, Solids, extent, triangles_of};
use crate::render::actors::banners::Banner;
use crate::render::actors::catalogue::{CATALOGUE, drawn, man};
use crate::render::actors::clips::Clip;
use crate::render::actors::figures::Figure;
use crate::render::actors::ladders::Rungs;
use crate::render::actors::marks::{Mark as Laid, Marks};
use crate::render::actors::material::ActorMaterial;
use crate::render::actors::props::Prop;
use crate::render::actors::rig::Skeleton;
use crate::render::actors::scene::{ActorId, Stage};
use crate::render::actors::structures::{Structure, StructureModels, Town, asset_of};
use crate::render::core::frame::Frame;
use crate::render::effects::particles::{Cloud, Particles};
use crate::render::effects::shots::Shot;
use crate::render::flora::grass::GrassMaterial;
use crate::render::flora::models::{Levels, file as plant_file};
use crate::render::flora::plants::{Seat, Sown};
use crate::render::ground::material::GroundMaterial;
use crate::render::stamps::StampLog;
use crate::render::sync::row_of;
use crate::render::water::WaterMaterial;
use crate::terrain::{HeightField, bed_height_at, height_at};

/// How far off a thing may be before somebody would see it: a hand's breadth.
fn seen() -> f32 {
    man() * 0.06
}

fn metres(tiles: f32) -> f32 {
    tiles / drawn(1.0)
}

fn metres_of(size: Vec3) -> [f32; 3] {
    size.to_array().map(metres)
}

/// Collected as they are met. Each says which rule it breaks and by how much.
#[derive(Default)]
struct Findings(Vec<Value>);

impl Findings {
    fn add(&mut self, rule: &str, detail: impl Into<String>) {
        self.0.push(json!({ "rule": rule, "detail": detail.into() }));
    }
}

pub fn tell(world: &mut World, subject: &Subject) -> Value {
    let mut out = Json::new();
    let mut findings = Findings::default();
    out.insert("subject".into(), json!(format!("{subject:?}")));
    let found = pick::again(world, subject);
    if let Some(found) = &found {
        out.insert("name".into(), json!(found.name));
        out.insert("frame".into(), json!([found.frame.min.x, found.frame.min.y, found.frame.max.x, found.frame.max.y]));
        out.insert("at".into(), json!(found.at.map(|at| at.to_array())));
    } else {
        findings.add("gone", "nothing is drawn for it any more");
    }
    if let Subject::Ui(entity) = subject {
        out.insert("interface".into(), interface(world, *entity, &mut findings));
        out.insert("findings".into(), Value::Array(findings.0));
        return Value::Object(out);
    }
    let entity = pick::entity_of(world, subject);
    let drawn_id = drawn_id(world, subject, entity);
    if let Some(id) = drawn_id {
        out.insert("actor".into(), json!(id));
        if row_of(id) != 0 {
            simulated(world, row_of(id), &mut out);
        }
    }
    if let Some(entity) = entity {
        out.insert("entity".into(), flags(world, entity, &mut findings));
        out.insert("material".into(), material(world, entity));
        let mut seen = Json::new();
        match subject {
            Subject::Drawn(_) => match pick::piece_home(world, entity) {
                Some((home, file)) => {
                    piece(world, home, entity, &file, &mut seen, &mut findings);
                    let whole = structure(world, home, &mut findings);
                    out.insert("whole".into(), whole);
                }
                None => other(world, entity, &mut seen, &mut findings),
            },
            Subject::Structure(_) => {
                if let Value::Object(whole) = structure(world, entity, &mut findings) {
                    seen = whole;
                }
            }
            _ if world.get::<Figure>(entity).is_some() => figure(world, entity, &mut seen, &mut findings),
            _ if world.get::<Prop>(entity).is_some() => prop(world, entity, &mut seen, &mut findings),
            _ => other(world, entity, &mut seen, &mut findings),
        }
        out.insert("drawn".into(), Value::Object(seen));
    }
    let at = match subject {
        Subject::Tile(tile) => Some(Vec3::new(tile.x as f32 + 0.5, 0.0, tile.y as f32 + 0.5)),
        _ => found.as_ref().and_then(|found| found.at),
    };
    if let Some(at) = at {
        out.insert("ground".into(), ground(world, at, matches!(subject, Subject::Tile(_))));
    }
    if let Some(id) = drawn_id {
        known_problems(world, id, entity, &mut findings);
    }
    out.insert("findings".into(), Value::Array(findings.0));
    Value::Object(out)
}

/// The id the drawn thing was described under.
fn drawn_id(world: &World, subject: &Subject, entity: Option<Entity>) -> Option<ActorId> {
    match subject {
        Subject::Figure(id) | Subject::Structure(id) | Subject::Prop(id) => return Some(*id),
        Subject::Drawn(_) => {}
        _ => return None,
    }
    let entity = entity?;
    if let Some((home, _)) = pick::piece_home(world, entity) {
        return Some(world.get::<Structure>(home)?.draw.id);
    }
    world.get::<Banner>(entity).map(|banner| banner.of).or_else(|| Some(world.get::<Rungs>(entity)?.of))
}

/// Its rows, its company's and its owner's.
fn simulated(world: &World, id: u64, out: &mut Json<String, Value>) {
    out.insert("id".into(), json!(id));
    out.insert("rows".into(), Value::Object(rows_of(world, id)));
    if !world.contains_resource::<GameIndex>() {
        return;
    }
    if let Some(company) = saladin_protocol::get::<Member>(world, id).map(|member| member.0) {
        out.insert("company".into(), json!({ "id": company, "rows": rows_of(world, company) }));
    }
    if let Some(owner) = saladin_protocol::get::<Owner>(world, id).map(|owner| owner.0).filter(|owner| *owner != 0) {
        let realm = saladin_protocol::get::<Realm>(world, owner);
        out.insert("owner".into(), json!({
            "id": owner,
            "faction": realm.map(|realm| format!("{:?}", realm.faction)),
            "team": realm.map(|realm| realm.team),
            "colour": realm.map(|realm| realm.colour),
        }));
    }
}

/// Where a file lies, whether it is there and what is in it.
fn model(world: &mut World, file: &str, findings: &mut Findings) -> Value {
    let path = crate::asset_root().join(file);
    let read = world.get_resource_or_init::<Solids>().get(file);
    let known = match &read {
        Ok(solid) => json!({ "triangles": solid.triangles(), "low": solid.low.to_array(), "high": solid.high.to_array() }),
        Err(why) => {
            findings.add("model file cannot be read", why.clone());
            json!({ "error": why })
        }
    };
    json!({ "path": path.display().to_string(), "exists": path.is_file(), "holds": known })
}

/// The box round boxes, in the world.
fn around(bounds: &[Bounds]) -> Option<(Vec3, Vec3)> {
    extent(bounds.iter().flat_map(Bounds::corners))
}

fn sizes(bounds: &[Bounds]) -> Value {
    let own: Vec<[f32; 3]> = bounds
        .iter()
        .map(|b| {
            let axes = b.place.affine().matrix3;
            let grown = Vec3::new(axes.x_axis.length(), axes.y_axis.length(), axes.z_axis.length());
            metres_of((b.high - b.low) * grown)
        })
        .collect();
    let world = around(bounds);
    json!({
        "metres": own,
        "low": world.map(|(low, _)| low.to_array()),
        "high": world.map(|(_, high)| high.to_array()),
    })
}

/// The art is measured by eye to about this.
const BY_EYE: std::ops::Range<f32> = 0.85..1.15;
/// Flags and palms may rise over the roof the table speaks of.
const UNDER_FLAGS: std::ops::Range<f32> = 0.74..1.75;

/// Compares a drawn length with the one the tables ask for.
fn measure(what: &str, is: f32, wanted: f32, freedom: std::ops::Range<f32>, findings: &mut Findings) -> Value {
    if wanted > 0.0 && !freedom.contains(&(is / wanted)) {
        findings.add("not the size it should be", format!("{what} is {:.2} m and should be {:.2} m", metres(is), metres(wanted)));
    }
    json!({ "what": what, "metres": metres(is), "wanted": metres(wanted) })
}

fn figure(world: &mut World, entity: Entity, out: &mut Json<String, Value>, findings: &mut Findings) {
    let clock = world.resource::<Frame>().time.x;
    let (Some(figure), Some(place)) = (world.get::<Figure>(entity), world.get::<GlobalTransform>(entity)) else { return };
    let (place, draw) = (*place, figure.draw);
    let at = place.translation();
    let (size, swell) = figure.grown();
    let lag = at.distance(draw.at);
    out.insert("look".into(), json!(format!("{:?}", draw.look)));
    out.insert("side".into(), json!(format!("{:?}", draw.livery.side)));
    out.insert("colour".into(), json!(format!("#{:06x}", draw.livery.colour)));
    out.insert("activity".into(), json!(format!("{:?}", draw.activity)));
    out.insert("beat".into(), json!(draw.beat.map(|beat| format!("{beat:?}"))));
    out.insert("load".into(), json!(draw.load.map(|load| format!("{load:?}"))));
    out.insert("health".into(), json!(draw.health));
    out.insert("selected".into(), json!(draw.selected));
    out.insert("clip".into(), json!(format!("{:?}", figure.clip())));
    out.insert("cycle".into(), json!(figure.cycle(clock)));
    out.insert("speed".into(), json!(figure.speed()));
    out.insert("dead".into(), json!(figure.dead()));
    out.insert("level".into(), json!(figure.level()));
    out.insert("table_row".into(), json!(figure.table_row()));
    out.insert("size".into(), json!({ "own": size, "swell": swell }));
    out.insert("facing".into(), json!({ "drawn": figure.yaw(), "ticked": draw.facing }));
    out.insert("position".into(), json!({ "drawn": at.to_array(), "ticked": draw.at.to_array(), "apart": lag }));
    let (skeleton, dead, still) = (figure.motion.skeleton(), figure.dead(), figure.clip() != Clip::Thrown);
    let files = pick::figure_files(figure);
    let wanted = CATALOGUE.figure(draw.look).long;
    // It glides over one step; more than a man's length behind is a jump.
    let step = world.get_resource::<crate::render::actors::scene::ActorScene>().map_or(0.0, |scene| scene.step);
    let speed = world.get::<Figure>(entity).map_or(0.0, Figure::speed);
    if !dead && lag > man() + speed * step * 2.0 {
        findings.add("drawn far from where it is", format!("{:.2} m from its last ticked place", metres(lag)));
    }
    if !place.affine().is_finite() || !draw.at.is_finite() || !draw.facing.is_finite() {
        findings.add("not a number", "its place or facing is not finite");
    }
    let models: Vec<Value> = files.iter().map(|file| model(world, file, findings)).collect();
    if let Some(metres) = wanted {
        let read: Vec<_> = {
            let mut solids = world.get_resource_or_init::<Solids>();
            files.iter().filter_map(|file| solids.get(file).ok()).collect()
        };
        if let Some((low, high)) = extent(read.iter().flat_map(|s| [s.low, s.high])) {
            let long = (high.z - low.z) * pick::figure_growth(draw.look, high.z - low.z) * place.affine().matrix3.z_axis.length() / (size * swell);
            out.insert("measure".into(), measure("length", long, drawn(metres), BY_EYE, findings));
        }
    }
    out.insert("models".into(), json!(models));
    let bounds = bounds_of(world, &Subject::Drawn(entity), &Subject::Figure(draw.id));
    out.insert("bounds".into(), sizes(&bounds));
    let walks = matches!(skeleton, Skeleton::Foot | Skeleton::Mounted | Skeleton::Cart | Skeleton::Beast);
    if walks && still && row_layer_is_ground(world, row_of(draw.id)) {
        footing(world, at.y, at.xz(), findings);
    }
}

fn row_layer_is_ground(world: &World, id: u64) -> bool {
    id != 0
        && world.contains_resource::<GameIndex>()
        && saladin_protocol::get::<saladin_protocol::Body>(world, id).is_some_and(|body| body.layer == saladin_sim::Layer::Ground)
}

/// How much ground may slope away under a man or the corner of a house.
fn uneven() -> f32 {
    seen() + man() * 0.25
}

/// Whether a foot at this height rests on the ground there.
fn footing(world: &World, foot: f32, at: Vec2, findings: &mut Findings) {
    let Some(field) = world.get_resource::<HeightField>() else { return };
    let (top, bed) = (height_at(field, at.x, at.y), bed_height_at(field, at.x, at.y));
    let slack = uneven();
    if foot > top + slack {
        findings.add("floats", format!("{:.2} m above the ground", metres(foot - top)));
    }
    if foot < bed - slack {
        findings.add("sunk", format!("{:.2} m below the ground", metres(bed - foot)));
    }
}

/// Whether a plant stands in the ground. Its roots go in, the deeper the taller
/// it is.
fn rooted(world: &World, (low, high): (f32, f32), at: Vec2, findings: &mut Findings) {
    let Some(field) = world.get_resource::<HeightField>() else { return };
    let (top, bed) = (height_at(field, at.x, at.y), bed_height_at(field, at.x, at.y));
    if low > top + uneven() {
        findings.add("floats", format!("{:.2} m above the ground", metres(low - top)));
    }
    if low + (high - low) * 0.25 < bed {
        findings.add("sunk", format!("{:.2} m below the ground", metres(bed - low)));
    }
}

fn bounds_of(world: &mut World, first: &Subject, second: &Subject) -> Vec<Bounds> {
    let known = pick::body(world, second).or_else(|| pick::body(world, first));
    known.map(|(_, bounds)| bounds).unwrap_or_default()
}

/// One of the meshes a building is put together from.
#[derive(Clone)]
struct Part {
    entity: Entity,
    works: bool,
    bounds: Bounds,
    file: String,
}

fn parts_of(world: &mut World, home: Entity) -> Vec<Part> {
    let Some(whole) = world.get::<Structure>(home) else { return Vec::new() };
    let (side, level) = (whole.draw.livery.side, whole.level());
    let pieces: Vec<(Entity, String, bool)> = whole.drawn_pieces().map(|p| (p.entity, p.file.to_owned(), p.works)).collect();
    let mut out = Vec::new();
    for (entity, name, works) in pieces {
        let Some(file) = pick::piece_file(&name, side, level) else { continue };
        if let Some(bounds) = pick::piece_bounds(world, home, Some(entity)).first() {
            out.push(Part { entity, works, bounds: *bounds, file });
        }
    }
    out
}

/// Buildings whose ground comes up to this one's.
fn beside(world: &World, home: Entity) -> Vec<Entity> {
    let (Some(town), Some(own)) = (world.get_resource::<Town>(), world.get::<Structure>(home)) else { return Vec::new() };
    let reach = |draw: &crate::render::actors::scene::StructureDraw| CATALOGUE.structure(draw.look).half().length();
    let near = |other: &Structure| other.draw.at.xz().distance(own.draw.at.xz()) < reach(&own.draw) + reach(&other.draw) + 1.0;
    let mut all: Vec<Entity> =
        town.structures.values().copied().filter(|e| *e != home && world.get::<Structure>(*e).is_some_and(near)).collect();
    all.sort_unstable();
    all
}

/// Whether two boxes come within a hand of each other.
fn touch(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    a.0.cmple(b.1 + seen()).all() && b.0.cmple(a.1 + seen()).all()
}

/// Room under the lowest places of a piece, down to the ground or whatever of
/// the other pieces holds it up.
fn room_under(world: &mut World, part: &Part, others: &[Part]) -> Option<f32> {
    let own = world.get_resource_or_init::<Solids>().get(&part.file).ok()?;
    let edge = own.low.y + (own.high.y - own.low.y) * 0.05;
    let affine = part.bounds.place.affine();
    let mut places: Vec<Vec3> = own.corners().filter(|p| p.y <= edge).map(|p| affine.transform_point3(p)).collect();
    // Enough to find a post under a floor without trying every nail of it.
    let every = places.len().div_ceil(48).max(1);
    places = places.into_iter().step_by(every).collect();
    let mut solids = Vec::new();
    for other in others {
        if let Ok(solid) = world.get_resource_or_init::<Solids>().get(&other.file) {
            solids.push((solid, other.bounds.place));
        }
    }
    let field = world.get_resource::<HeightField>();
    let gap = |p: &Vec3| {
        let up = seen();
        let probe = Probe { from: *p + Vec3::Y * up, way: Vec3::NEG_Y, slack: 0.0 };
        let held = solids.iter().filter_map(|(solid, place)| solid.strike(&probe.within(place)?, None, true)).map(|far| far - up);
        let ground = field.map(|field| p.y - bed_height_at(field, p.x, p.z));
        held.chain(ground).min_by(f32::total_cmp)
    };
    places.iter().filter_map(gap).min_by(f32::total_cmp)
}

/// Whether a piece hangs in the air, and what is known of how it is held.
fn hold(world: &mut World, home: Entity, part: &Part, findings: &mut Findings) -> Value {
    let mut others: Vec<Part> = parts_of(world, home).into_iter().filter(|other| other.entity != part.entity).collect();
    for neighbour in beside(world, home) {
        others.extend(parts_of(world, neighbour));
    }
    let Some(own) = around(&[part.bounds]) else { return Value::Null };
    others.retain(|other| {
        around(&[other.bounds]).is_some_and(|(low, high)| low.xz().cmple(own.1.xz() + seen()).all() && own.0.xz().cmple(high.xz() + seen()).all())
    });
    let room = room_under(world, part, &others);
    let touching = others.iter().any(|other| around(&[other.bounds]).is_some_and(|b| touch(own, b)));
    // A slab has no sides to be held by.
    let size = own.1 - own.0;
    let slab = size.y < seen();
    if let Some(room) = room.filter(|room| *room > seen() && (slab || !touching)) {
        let what = part.file.rsplit('/').next().unwrap_or(&part.file);
        findings.add("floats", format!("{what} has {:.2} m of air under it", metres(room)));
    }
    json!({ "room_under_metres": room.map(metres), "touches_another": touching, "slab": slab })
}

fn piece(world: &mut World, home: Entity, entity: Entity, name: &str, out: &mut Json<String, Value>, findings: &mut Findings) {
    let Some(whole) = world.get::<Structure>(home) else { return };
    let (side, level) = (whole.draw.livery.side, whole.level());
    let works = whole.drawn_pieces().any(|p| p.entity == entity && p.works);
    let posture = world.resource::<Town>().posture(whole, works, world.resource::<Frame>().time.x);
    let asset = asset_of(name, side);
    out.insert("piece".into(), json!(name));
    out.insert("asset".into(), json!(asset));
    out.insert("scaffolding".into(), json!(works));
    out.insert("posture".into(), json!(posture.map(|p| json!({
        "leaf": p.leaf, "rotor": p.rotor, "built_up_to": p.top.is_finite().then_some(p.top),
    }))));
    if let Some(place) = world.get::<Transform>(entity) {
        out.insert("in_whole".into(), transform(place));
    }
    let page = asset.as_ref().and_then(|asset| world.get_resource::<StructureModels>()?.page(asset));
    if let Some((page, textures)) = page {
        let textures: Vec<Value> = textures
            .iter()
            .map(|file| {
                let path = crate::asset_root().join(file);
                if !path.is_file() {
                    findings.add("texture file missing", path.display().to_string());
                }
                json!(path.display().to_string())
            })
            .collect();
        out.insert("texture_page".into(), json!({ "page": page, "files": textures }));
    }
    let Some(file) = pick::piece_file(name, side, level) else {
        // The splinters of a palisade are made by the program.
        if name != "splinters" {
            findings.add("model file missing", format!("{name} has no mesh for this side"));
        }
        return;
    };
    out.insert("model".into(), model(world, &file, findings));
    let part = parts_of(world, home).into_iter().find(|part| part.entity == entity);
    if let Some(part) = part {
        out.insert("bounds".into(), sizes(&[part.bounds]));
        out.insert("held".into(), hold(world, home, &part, findings));
    }
}

fn transform(place: &Transform) -> Value {
    json!({
        "at": place.translation.to_array(),
        "turn_degrees": <[f32; 3]>::from(place.rotation.to_euler(EulerRot::YXZ)).map(f32::to_degrees),
        "scale": place.scale.to_array(),
    })
}

fn structure(world: &mut World, home: Entity, findings: &mut Findings) -> Value {
    let Some(whole) = world.get::<Structure>(home) else { return Value::Null };
    let (draw, level) = (whole.draw, whole.level());
    let spec = CATALOGUE.structure(draw.look);
    let rows = whole.table_rows();
    let place = world.get::<Transform>(home).copied().unwrap_or_default();
    let mut names: Vec<(Entity, String)> = whole.drawn_pieces().map(|p| (p.entity, p.file.to_owned())).collect();
    names.dedup();
    let parts = parts_of(world, home);
    for (_, name) in names.iter().filter(|(entity, _)| parts.iter().all(|part| part.entity != *entity)) {
        findings.add("model file missing", format!("{name} is asked for and nothing can be drawn for it"));
    }
    let own: Vec<Bounds> = parts.iter().filter(|part| !part.works).map(|part| part.bounds).collect();
    let measured = around(&own).map(|(low, high)| {
        // Half a wall is as high as it still stands.
        let whole = draw.stage == Stage::Standing;
        let mut ignored = Findings::default();
        measure("height", high.y - low.y, spec.crest(), UNDER_FLAGS, if whole { findings } else { &mut ignored })
    });
    if let (Some((low, high)), Some(field)) = (around(&own), world.get_resource::<HeightField>()) {
        let corners = [low.xz(), Vec2::new(low.x, high.z), Vec2::new(high.x, low.z), high.xz(), draw.at.xz()];
        let lowest = corners.map(|p| bed_height_at(field, p.x, p.y)).into_iter().fold(f32::INFINITY, f32::min);
        if low.y > lowest + uneven() {
            findings.add("floats", format!("its foot is {:.2} m above the lowest ground under it", metres(low.y - lowest)));
        }
    }
    let mut pieces = Vec::new();
    for part in &parts {
        let mut own = Findings::default();
        let held = hold(world, home, part, &mut own);
        findings.0.append(&mut own.0);
        let name = names.iter().find(|(entity, _)| *entity == part.entity).map(|(_, name)| name.clone());
        pieces.push(json!({
            "piece": name,
            "entity": part.entity.to_string(),
            "file": crate::asset_root().join(&part.file).display().to_string(),
            "bounds": sizes(&[part.bounds]),
            "held": held,
        }));
    }
    if !place.is_finite() {
        findings.add("not a number", "its place is not finite");
    }
    const COMPASS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let ways = |bits: u8| COMPASS.iter().enumerate().filter(|(i, _)| bits & 1 << i != 0).map(|(_, way)| *way).collect::<Vec<_>>();
    json!({
        "look": format!("{:?}", draw.look),
        "side": format!("{:?}", draw.livery.side),
        "colour": format!("#{:06x}", draw.livery.colour),
        "stage": format!("{:?}", draw.stage),
        "links": ways(draw.links),
        "torn": ways(draw.torn),
        "facing": draw.facing,
        "health": draw.health,
        "fire": draw.fire,
        "open": draw.open,
        "busy": draw.busy,
        "selected": draw.selected,
        "level": level,
        "table_rows": [Some(rows.0), rows.1],
        "place": transform(&place),
        "ticked": draw.at.to_array(),
        "footprint_tiles": (spec.half() * 2.0).to_array(),
        "stretch": spec.stretch(),
        "deck_metres": metres(spec.deck()),
        "measure": measured,
        "bounds": sizes(&own),
        "pieces": pieces,
    })
}

fn prop(world: &mut World, entity: Entity, out: &mut Json<String, Value>, findings: &mut Findings) {
    let Some(prop) = world.get::<Prop>(entity) else { return };
    let (draw, level, row) = (prop.draw, prop.level(), prop.row());
    let spec = CATALOGUE.prop(draw.look);
    out.insert("look".into(), json!(draw.look));
    out.insert("level".into(), json!(level));
    out.insert("table_row".into(), json!(row));
    out.insert("place".into(), transform(&Transform { translation: draw.at, rotation: draw.turn, scale: draw.scale }));
    out.insert("tint".into(), json!(draw.tint.to_array()));
    out.insert("model".into(), model(world, &format!("{}.glb", CATALOGUE.prop_file(draw.look)), findings));
    let bounds = bounds_of(world, &Subject::Drawn(entity), &Subject::Prop(draw.id));
    if let Some((low, high)) = around(&bounds) {
        if let Some(metres) = spec.metres {
            out.insert("measure".into(), measure("height", high.y - low.y.max(draw.at.y), drawn(metres) * draw.scale.y, BY_EYE, findings));
        }
        footing(world, low.y, draw.at.xz(), findings);
    }
    out.insert("bounds".into(), sizes(&bounds));
}

/// What has an entity and no table of its own.
fn other(world: &mut World, entity: Entity, out: &mut Json<String, Value>, findings: &mut Findings) {
    let bounds = pick::body(world, &Subject::Drawn(entity)).map(|(_, bounds)| bounds).unwrap_or_default();
    if let Some(sown) = world.get::<Sown>(entity).copied() {
        let place = world.get::<Transform>(entity).copied().unwrap_or_default();
        let levels = world.get::<Levels>(entity).map(|levels| levels.0.clone());
        let level = world.get::<Mesh3d>(entity).and_then(|mesh| levels.as_ref()?.iter().position(|level| *level == mesh.0));
        out.insert("species".into(), json!(format!("{:?}", sown.plant)));
        out.insert("seat".into(), json!(format!("{:?}", sown.seat)));
        out.insert("nth_of_its_tile".into(), json!(sown.nth));
        out.insert("place".into(), transform(&place));
        out.insert("level".into(), json!(level));
        // Its model and turn are drawn by lot from where it stands.
        let seed = ((place.translation.x * 8.0) as i32, (place.translation.z * 8.0) as i32);
        out.insert("seed".into(), json!([seed.0, seed.1]));
        let files: Vec<Value> = (0..3)
            .filter_map(|level| {
                let path = plant_file(sown.model, level);
                let there = path.is_file();
                // What has no farthest model is drawn as a blot instead.
                if !there && level < 2 {
                    findings.add("model file missing", path.display().to_string());
                }
                there.then(|| json!(path.display().to_string()))
            })
            .collect();
        out.insert("model".into(), json!({ "name": sown.model, "files": files }));
        if sown.seat != Seat::Beyond && let Some((low, high)) = around(&bounds) {
            rooted(world, (low.y, high.y), place.translation.xz(), findings);
        }
        if let (Some(metres), Some((low, high))) = (sown.plant.metres(), around(&bounds)) {
            // No two of a kind are of one size, so this is told and not judged.
            out.insert("measure".into(), measure("height", high.y - low.y, drawn(metres), BY_EYE, &mut Findings::default()));
        }
    }
    if let Some(shot) = world.get::<Shot>(entity) {
        out.insert("shot".into(), json!({ "draw": format!("{:?}", shot.draw), "age": shot.age }));
    }
    if let Some(rungs) = world.get::<Rungs>(entity) {
        out.insert("ladder".into(), json!({ "of": rungs.of, "metres": metres(rungs.length) }));
    }
    if let Some(banner) = world.get::<Banner>(entity) {
        let size = world.get_resource().and_then(|cast| banner.size(cast));
        out.insert("banner".into(), json!({
            "of": banner.of,
            "carried": banner.carried,
            "pole_metres": size.map(|(pole, _)| metres(pole)),
            "cloth_metres": size.map(|(_, cloth)| cloth.to_array().map(metres)),
        }));
    }
    if world.get::<Laid>(entity).is_some()
        && let Some(mark) = world.get_resource::<Marks>().and_then(|marks| marks.laid().find(|mark| mark.entity == entity))
    {
        let size = world.get::<Transform>(entity).map(|place| place.scale.x);
        out.insert("mark".into(), json!({
            "look": format!("{:?}", mark.look),
            "size": size,
            "wide": mark.wide,
            "value": mark.value,
            "colour": mark.colour,
        }));
    }
    if world.get::<Cloud>(entity).is_some() {
        let mut kinds = std::collections::BTreeMap::<String, usize>::new();
        if let (Some(all), Some(frame)) = (world.get_resource::<Particles>(), world.get_resource::<Frame>()) {
            for puff in all.aloft(frame) {
                *kinds.entry(format!("{:?}", puff.kind)).or_default() += 1;
            }
        }
        out.insert("particles".into(), json!(kinds));
    }
    let triangles = world
        .get::<Mesh3d>(entity)
        .and_then(|mesh| world.get_resource::<Assets<Mesh>>()?.get(&mesh.0))
        .and_then(triangles_of)
        .map(|triangles| triangles.len());
    out.insert("triangles".into(), json!(triangles));
    out.insert("bounds".into(), sizes(&bounds));
}

fn flags(world: &World, entity: Entity, findings: &mut Findings) -> Value {
    let mesh = world.get::<Mesh3d>(entity).map(|mesh| mesh.0.clone());
    let there = mesh.as_ref().map(|mesh| world.get_resource::<Assets<Mesh>>().is_some_and(|all| all.contains(mesh)));
    if there == Some(false) {
        findings.add("mesh missing", "its mesh is not there, or not there yet");
    }
    let place = world.get::<GlobalTransform>(entity);
    if place.is_some_and(|place| !place.affine().is_finite()) {
        findings.add("not a number", "its transform is not finite");
    }
    let shown = world.get::<InheritedVisibility>(entity).map(|v| v.get());
    if shown == Some(false) {
        findings.add("hidden", "it is there and told not to be drawn");
    }
    // Components carry names of their own in debugging builds of Bevy only.
    let registry = world.get_resource::<AppTypeRegistry>().map(|registry| registry.read());
    let mut parts: Vec<&str> = Vec::new();
    let mut unnamed = 0;
    for (_, component) in world.inspect_entity(entity).into_iter().flatten() {
        let known = component.type_id().and_then(|id| registry.as_ref()?.get(id));
        match known {
            Some(known) => parts.push(known.type_info().type_path_table().short_path()),
            None => unnamed += 1,
        }
    }
    parts.sort_unstable();
    json!({
        "id": entity.to_string(),
        "bits": entity.to_bits(),
        "visibility": world.get::<Visibility>(entity).map(|v| format!("{v:?}")),
        "inherited": shown,
        "in_view": world.get::<ViewVisibility>(entity).map(|v| v.get()),
        "mesh_there": there,
        "mesh": mesh.map(|mesh| format!("{:?}", mesh.id())),
        "place": place.map(|place| transform(&place.compute_transform())),
        "parent": world.get::<ChildOf>(entity).map(|c| c.parent().to_string()),
        "components": parts,
        "components_without_a_name": unnamed,
    })
}

/// The material it wears and the file its shader is written in.
fn material(world: &World, entity: Entity) -> Value {
    let wearer = if world.get::<Structure>(entity).is_some() {
        world.get::<Children>(entity).and_then(|kids| kids.first().copied()).unwrap_or(entity)
    } else {
        entity
    };
    let named = |name: &str, shader: &str| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/render/");
        json!({ "name": name, "shader": format!("{path}{shader}") })
    };
    let has = |known: bool, name: &str, shader: &str| known.then(|| named(name, shader));
    let own = world.get::<Laid>(wearer).is_some();
    has(world.get::<MeshMaterial3d<GroundMaterial>>(wearer).is_some(), "GroundMaterial", "ground/ground.wesl")
        .or_else(|| has(world.get::<MeshMaterial3d<WaterMaterial>>(wearer).is_some(), "WaterMaterial", "water/water.wesl"))
        .or_else(|| has(world.get::<MeshMaterial3d<GrassMaterial>>(wearer).is_some(), "GrassMaterial", "flora/grass.wesl"))
        .or_else(|| has(world.get::<Sown>(wearer).is_some(), "PlantMaterial", "flora/plant.wesl"))
        .or_else(|| has(own, "MarkMaterial", "actors/mark.wesl"))
        .or_else(|| has(world.get::<Cloud>(wearer).is_some(), "ParticleMaterial", "effects/particle.wesl"))
        .or_else(|| has(world.get::<MeshMaterial3d<ActorMaterial>>(wearer).is_some(), "ActorMaterial", "actors/actor.wesl"))
        .or_else(|| has(pick::piece_home(world, wearer).is_some(), "StructureMaterial", "actors/structure.wesl"))
        .unwrap_or(Value::Null)
}

/// What the map and the renderer say of a place.
fn ground(world: &World, at: Vec3, whole: bool) -> Value {
    let mut out = Json::new();
    if let Some(field) = world.get_resource::<HeightField>() {
        let (top, bed) = (height_at(field, at.x, at.z), bed_height_at(field, at.x, at.z));
        out.insert("drawn_height".into(), json!(top));
        out.insert("drawn_bed".into(), json!(bed));
        out.insert("drawn_kind".into(), json!(pick::ground_kind(field, at).map(|kind| format!("{kind:?}"))));
    }
    if let Some(yard) = world.get_resource::<StampLog>().and_then(|log| log.yard_at(at.xz())) {
        out.insert("stamp".into(), json!(format!("{yard:?}")));
    }
    let tile = Tile::new(at.x.floor() as i32, at.z.floor() as i32);
    out.insert("tile".into(), json!([tile.tx, tile.ty]));
    let Some(map) = world.get_resource::<Map>() else { return Value::Object(out) };
    if !map.contains(tile) {
        out.insert("off_the_map".into(), json!(true));
        return Value::Object(out);
    }
    let info = map.tile(tile);
    let number = |fx: saladin_sim::Fx| fx.to_num::<f64>();
    let centre = tile.centre();
    let way = |domain: Domain| {
        json!({
            "passable": map.passable(domain, tile),
            "cost": number(map.move_cost(domain, tile)),
            "region": map.region(domain, centre),
        })
    };
    out.insert("cover".into(), json!(format!("{:?}", info.cover)));
    out.insert("facet".into(), json!(format!("{:?}", info.facet)));
    out.insert("province".into(), json!(info.province));
    out.insert("slope".into(), json!(number(info.slope)));
    out.insert("soil".into(), json!(number(info.soil)));
    out.insert("ore".into(), json!(number(info.ore)));
    out.insert("rain".into(), json!(number(info.rain)));
    out.insert("road".into(), json!(info.road));
    out.insert("height".into(), json!(number(map.ground(centre))));
    out.insert("water".into(), json!(map.water(centre).map(number)));
    out.insert("fresh".into(), json!(map.is_fresh_water(tile)));
    out.insert("buildable".into(), json!(map.buildable(tile)));
    out.insert("land".into(), way(Domain::Land));
    out.insert("sea".into(), way(Domain::Sea));
    if let Some(works) = world.get_resource::<saladin_protocol::Works>() {
        let cell = works.cell(tile);
        out.insert("built_on".into(), json!(cell.map(|cell| cell.id)));
        if whole && let Some(cell) = cell {
            out.insert("building".into(), Value::Object(rows_of(world, cell.id)));
        }
    }
    Value::Object(out)
}

/// What the renderer's own check says of it, and whether its row is still there.
fn known_problems(world: &mut World, id: ActorId, entity: Option<Entity>, findings: &mut Findings) {
    let row = row_of(id);
    for problem in crate::render::inspect::problems(world) {
        let about = problem.get("id").and_then(Value::as_u64);
        if about == Some(id) || row != 0 && about == Some(row) {
            let text = |key: &str| problem.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
            findings.add(&text("rule"), text("detail"));
        }
    }
    // A showcase draws what no simulation knows of.
    let playing = world.contains_resource::<Map>() && !world.contains_resource::<crate::render::actors::showcase::Showcase>();
    let Some(index) = world.get_resource::<GameIndex>().filter(|_| playing) else { return };
    if row == 0 || index.get(row).is_some() {
        return;
    }
    let fallen = entity.is_some_and(|entity| {
        world.get::<Figure>(entity).is_some_and(Figure::dead)
            || world.get::<Structure>(entity).is_some_and(|s| matches!(s.draw.stage, Stage::Rubble | Stage::Plan))
            || pick::piece_home(world, entity)
                .and_then(|(home, _)| world.get::<Structure>(home))
                .is_some_and(|s| matches!(s.draw.stage, Stage::Rubble | Stage::Plan))
    });
    let mut eyes: bevy::ecs::system::SystemState<crate::game::sight::Eyes> = bevy::ecs::system::SystemState::new(world);
    let remembered = eyes.get(world).is_ok_and(|eyes| eyes.memory().iter().any(|memory| memory.id == row));
    if fallen || remembered {
        return;
    }
    findings.add("drawn but gone", format!("row {row} is no longer in the simulation"));
}

fn colour(colour: Color) -> String {
    colour.to_srgba().to_hex()
}

/// One piece of the interface without its parents.
fn level(world: &World, entity: Entity) -> Value {
    let mut out = Json::new();
    out.insert("entity".into(), json!(entity.to_string()));
    if let Some(made) = world.get::<MadeAt>(entity) {
        out.insert("built_at".into(), json!(format!("{}:{}:{}", made.0.file(), made.0.line(), made.0.column())));
    }
    if let Some(view) = world.get::<Mounted>(entity) {
        out.insert("view".into(), json!(view.0));
    }
    if let Some(mark) = world.get::<Mark>(entity) {
        out.insert("mark".into(), json!(mark.0));
    }
    if let (Some(node), Some(place)) = (world.get::<ComputedNode>(entity), world.get::<UiGlobalTransform>(entity)) {
        let (half, middle) = (node.size() * 0.5, place.translation);
        out.insert("rect".into(), json!([middle.x - half.x, middle.y - half.y, middle.x + half.x, middle.y + half.y]));
    }
    if let Some(stack) = world.get::<ComputedStackIndex>(entity) {
        out.insert("stack".into(), json!(stack.0));
    }
    if let Some(skin) = world.get::<Skin>(entity) {
        out.insert("skin".into(), json!(format!("{skin:?}")));
    }
    if let Some(fill) = world.get::<BackgroundColor>(entity).filter(|fill| fill.0.alpha() > 0.0) {
        out.insert("fill".into(), json!(colour(fill.0)));
    }
    if let Some(ink) = world.get::<TextColor>(entity) {
        out.insert("ink".into(), json!(colour(ink.0)));
    }
    if let Some(font) = world.get::<TextFont>(entity) {
        out.insert("font_size".into(), json!(format!("{:?}", font.font_size)));
    }
    if let Some(image) = world.get::<ImageNode>(entity) {
        out.insert("picture".into(), json!({ "tint": colour(image.color), "path": image.image.path().map(|path| path.to_string()) }));
    }
    if let Some(acts) = world.get::<Acts>(entity) {
        out.insert("action".into(), json!({
            "left": acts.left.as_ref().map(|act| format!("{act:?}")),
            "right": acts.right.as_ref().map(|act| format!("{act:?}")),
        }));
    }
    if let Some(Tipped(tip)) = world.get::<Tipped>(entity) {
        out.insert("tip".into(), json!({ "title": tip.title, "body": tip.body, "deep": tip.deep }));
    }
    let shader = |crate_path: &str| concat!(env!("CARGO_MANIFEST_DIR"), "/../interface/src/").to_owned() + crate_path;
    if world.get::<MaterialNode<SurfaceMaterial>>(entity).is_some() {
        out.insert("material".into(), json!({ "name": "SurfaceMaterial", "shader": shader("art/surface.wesl") }));
    }
    if world.get::<MaterialNode<ChartMaterial>>(entity).is_some() {
        out.insert("material".into(), json!({ "name": "ChartMaterial", "shader": shader("chart.wesl") }));
    }
    Value::Object(out)
}

fn interface(world: &World, entity: Entity, findings: &mut Findings) -> Value {
    let mut chain = Vec::new();
    let mut at = world.get::<ChildOf>(entity).map(ChildOf::parent);
    while let Some(entity) = at {
        let mut parent = level(world, entity);
        if let Value::Object(parent) = &mut parent {
            let words = pick::words_in(world, entity);
            if words.len() < 200 {
                parent.insert("words".into(), json!(words));
            }
        }
        chain.push(parent);
        at = world.get::<ChildOf>(entity).map(ChildOf::parent);
    }
    if let Some(node) = world.get::<ComputedNode>(entity) {
        let (size, content) = (node.size(), node.content_size());
        let place = world.get::<UiGlobalTransform>(entity).map(|place| place.translation);
        if !size.is_finite() || place.is_some_and(|place| !place.is_finite()) {
            findings.add("not a number", "its place or size is not finite");
        }
        // Layout rounds to whole pixels.
        if (content - size).max_element() > 1.0 && world.get::<ScrollPosition>(entity).is_none_or(|s| s.0 == Vec2::ZERO) {
            findings.add("holds more than fits", format!("{:.0} by {:.0} pixels in {:.0} by {:.0}", content.x, content.y, size.x, size.y));
        }
        if node.is_empty() {
            findings.add("no size", "it takes no room in the picture");
        }
    }
    if world.get::<InheritedVisibility>(entity).is_some_and(|v| !v.get()) {
        findings.add("hidden", "it is there and told not to be drawn");
    }
    if matches!(world.get::<CalculatedClip>(entity), Some(CalculatedClip::FullyClipped)) {
        findings.add("clipped", "its parents cut all of it away");
    }
    json!({ "piece": level(world, entity), "words": pick::words_in(world, entity), "parents": chain })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_in_metres_is_the_one_the_tables_were_read_with() {
        assert!((metres(drawn(3.7)) - 3.7).abs() < 1e-4);
    }

    #[test]
    fn a_length_far_from_its_table_is_a_finding_and_a_near_one_is_not() {
        let mut findings = Findings::default();
        measure("height", drawn(5.2), drawn(5.0), BY_EYE, &mut findings);
        assert!(findings.0.is_empty());
        measure("height", drawn(9.0), drawn(5.0), BY_EYE, &mut findings);
        assert_eq!(findings.0.len(), 1);
    }

    #[test]
    fn boxes_a_wall_apart_do_not_touch() {
        let one = (Vec3::ZERO, Vec3::ONE);
        assert!(touch(one, (Vec3::ONE, Vec3::splat(2.0))));
        assert!(!touch(one, (Vec3::new(0.0, 1.0 + seen() * 2.0, 0.0), Vec3::splat(3.0))));
    }
}
