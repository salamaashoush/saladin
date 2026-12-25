//! Questions about the match. Every handler reads through `&World`, because a
//! read that could change something is a read that could part two peers.

use super::wire::{at, readable, v2_from};
use crate::commands::check_build;
use crate::rows::Rows;
use crate::*;
use saladin_sim::{AStar, Spot, BuildingKind, CompanyKind, Tile};
use serde_json::{Map as Json, Value, json};

type Answer = Result<Value, String>;

const NAMES: &str = "tick, state, probe, path, terrain, invariants, mind, hashes, feedback";

pub(super) fn query(world: &mut World, v: &Value, req: &Json<String, Value>, reply: super::Reply) {
    let Some(name) = v.as_str() else { return reply.err("query takes a name") };
    let answer = match name {
        "tick" => Ok(tick(world)),
        "feedback" => Ok(json!({ "feedback": super::drain_feedback(world) })),
        "state" => state(world, req),
        "probe" => probe(world, req),
        "path" => path(world, req),
        "terrain" => terrain(world, req),
        "invariants" => Ok(json!({ "broken": invariants::check(world) })),
        "mind" => mind(world, req),
        "hashes" => Ok(rows::digests(world).into_iter().map(|(n, h)| (n.to_string(), json!(h))).collect::<Json<_, _>>().into()),
        other if world.resource::<super::DevctlLink>().renders => return super::ask_host(world, other, req, reply),
        other => Err(format!("unknown query: {other} (one of: {NAMES}; drawing questions need a client)")),
    };
    match answer {
        Ok(v) => reply.ok(v),
        Err(e) => reply.err(e),
    }
}

fn tick(world: &World) -> Value {
    let link = *world.resource::<super::DevctlLink>();
    let m = world.resource::<Match>();
    json!({
        "tick": world.resource::<Tick>().0,
        "hash": world.resource::<StateHash>().0,
        "phase": m.phase,
        "winner": m.winner,
        "map": world.get_resource::<Map>().map(|m| m.spec()),
        "submit_tick": link.submit_tick,
        "may_step": link.may_step,
        "renders": link.renders,
    })
}

fn number(req: &Json<String, Value>, key: &str) -> Result<Option<u64>, String> {
    match req.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().map(Some).ok_or(format!("{key} takes a whole number")),
    }
}

/// Every row by type and id. `types` narrows to some, `player` to what one owns,
/// `ids` to a few.
pub(super) fn state(world: &World, req: &Json<String, Value>) -> Answer {
    let rows = &world.resource::<Rows>().0;
    let wanted: Option<Vec<&str>> = match req.get("types") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_array().and_then(|a| a.iter().map(Value::as_str).collect()).ok_or("types takes a list of names")?),
    };
    if let Some(unknown) = wanted.iter().flatten().find(|n| rows.iter().all(|r| r.name != **n)) {
        let names: Vec<&str> = rows.iter().map(|r| r.name).collect();
        return Err(format!("unknown type: {unknown} (one of: {})", names.join(", ")));
    }
    let player = number(req, "player")?;
    let ids: Option<Vec<u64>> = match req.get("ids") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_array().and_then(|a| a.iter().map(Value::as_u64).collect()).ok_or("ids takes a list of ids")?),
    };
    let admits = |id: u64| {
        ids.as_ref().is_none_or(|ids| ids.contains(&id))
            && player.is_none_or(|p| id == p || get::<Owner>(world, id).is_some_and(|o| o.0 == p))
    };
    let mut out = Json::new();
    for r in rows.iter().filter(|r| wanted.as_ref().is_none_or(|w| w.contains(&r.name))) {
        let mut all = (r.dump)(world);
        if let [(0, _)] = all[..] {
            out.insert(r.name.into(), readable(all.remove(0).1));
            continue;
        }
        let kept = all.into_iter().filter(|(id, _)| admits(*id)).map(|(id, v)| (id.to_string(), readable(v)));
        out.insert(r.name.into(), Value::Object(kept.collect()));
    }
    out.insert("tick".into(), json!(world.resource::<Tick>().0));
    Ok(out.into())
}

/// Every row one id has, by type, written as `state` writes them.
pub fn rows_of(world: &World, id: u64) -> Json<String, Value> {
    let rows = world.get_resource::<Rows>().map_or(&[][..], |rows| &rows.0);
    rows.iter().filter_map(|r| Some((r.name.to_string(), readable((r.one)(world, id)?)))).collect()
}

fn parsed<T: serde::de::DeserializeOwned>(req: &Json<String, Value>, key: &str) -> Result<T, String> {
    serde_json::from_value(at(req, key)?.clone()).map_err(|e| format!("{key}: {e}"))
}

fn asker(world: &World, req: &Json<String, Value>) -> Result<(u64, u8), String> {
    let player = number(req, "player")?.unwrap_or(1);
    let realm = get::<Realm>(world, player).ok_or(format!("no player {player}"))?;
    Ok((player, realm.team))
}

/// Would this be allowed here? The command asks the very same function.
fn probe(world: &World, req: &Json<String, Value>) -> Answer {
    let (player, _) = asker(world, req)?;
    let kind: BuildingKind = parsed(req, "kind")?;
    let tile: Tile = parsed(req, "at")?;
    let facing = number(req, "facing")?.unwrap_or(0) as u8 % 4;
    Ok(match check_build(world, player, kind, tile, facing) {
        Ok(()) => json!({ "fits": true }),
        Err(fault) => json!({ "fits": false, "why": fault, "text": fault.to_string() }),
    })
}

fn path(world: &World, req: &Json<String, Value>) -> Answer {
    let (_, team) = asker(world, req)?;
    let kind = if req.contains_key("kind") { parsed(req, "kind")? } else { CompanyKind::Levy };
    let (from, to) = (v2_from(at(req, "from")?)?, v2_from(at(req, "to")?)?);
    // Its own scratch: borrowing the sim's would be a write.
    let points = systems::path_between(world, &mut AStar::new(), team, kind, Spot::ground(from), Spot::ground(to));
    let points: Vec<V2> = points.into_iter().map(|p| p.at).collect();
    Ok(json!({ "reaches": !points.is_empty(), "points": readable(json!(points)) }))
}

/// The ground around a tile, one character each, as `GameMap::from_ascii` reads it.
fn terrain(world: &World, req: &Json<String, Value>) -> Answer {
    let map = world.get_resource::<Map>().ok_or("no match yet")?;
    let works = world.resource::<Works>();
    let middle: Tile = parsed(req, "at")?;
    let r = number(req, "radius")?.unwrap_or(20).min(64) as i32;
    let rows: Vec<String> = (-r..=r)
        .map(|dy| {
            (-r..=r)
                .map(|dx| {
                    let t = middle.step(dx, dy);
                    match works.cell(t) {
                        _ if !map.contains(t) => ' ',
                        Some(c) if c.kind == BuildingKind::Wall => 'W',
                        Some(_) => 'B',
                        None if map.is_fresh_water(t) => '=',
                        None if map.is_water(t) => '~',
                        None if !map.passable(saladin_sim::Domain::Land, t) => '#',
                        None if !map.buildable(t) => '^',
                        None => '.',
                    }
                })
                .collect()
        })
        .collect();
    Ok(json!({ "corner": middle.step(-r, -r), "rows": rows }))
}

fn mind(world: &World, req: &Json<String, Value>) -> Answer {
    let (player, _) = asker(world, req)?;
    let mind = get::<Mind>(world, player).ok_or(format!("player {player} thinks for himself"))?;
    Ok(json!({ "mind": readable(json!(mind)) }))
}
