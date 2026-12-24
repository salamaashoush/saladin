//! Pointer + keyboard input (port of SaladinGame.ts bindEvents/onPointer*/
//! command/commitBuild/demolish + input.ts lineTiles/formation). Turns clicks
//! into lockstep `PlayerCommand`s — never mutates sim state directly.

use crate::camera::{GameCamera, pick_ground};
use crate::selection::{ControlGroups, FormationPick, Selection};
use crate::terrain::{HeightField, height_at};
use crate::ui::hud::HudRects;
use crate::{LocalInput, LocalPlayer};
use bevy::prelude::*;
use saladin_protocol::{Building, FieldOf, GameId, Owner, Player, PlayerCommand, Pos, ResourceNode, Unit};
use saladin_sim::{
    BuildingKind, Fx, GatherState, LANDING_REACH, PlaceError, Stance, Stockpile, V2, building_def,
    can_garrison, can_host_garrison,
    footprint_center, garrison_free_slots, operational,
    unit_def,
};
use std::collections::{HashSet, VecDeque};

pub const MAX_WALL_LEN: i32 = 40;

/// What the pointer currently does. Build/Demolish come from the build bar;
/// AttackMove is armed by `ATTACK_MOVE_KEY` (or the card) and spent on the next
/// ground click.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputMode {
    #[default]
    Normal,
    Build(BuildingKind),
    Demolish,
    AttackMove,
}

#[derive(Resource, Default)]
pub struct DragState {
    pub start: Option<Vec2>,
    pub dragging: bool,
}

#[derive(Resource, Default)]
pub struct WallDrag(pub Option<(i32, i32)>);

/// Ghost orientation in quarter turns; R cycles it while placing a building.
#[derive(Resource, Default, Clone, Copy)]
pub struct GhostRot(pub u8);

/// Why the ghost under the cursor is red, published by the placement preview so
/// the mode hint can say it out loud instead of showing one silent red box for
/// ten different refusals.
#[derive(Resource, Default, Clone, Copy)]
pub struct PlaceHint(pub Option<PlaceError>);

#[derive(Resource, Default)]
pub struct DemolishDrag {
    pub painting: bool,
    pub done: HashSet<u64>,
}

/// Double-click detection for select-all-of-kind.
#[derive(Resource, Default)]
pub struct LastClick {
    pub at: f64,
    pub pos: Vec2,
}

/// The on-screen selection rectangle (a UI node toggled during drags).
#[derive(Component)]
pub struct DragBoxUi;

// ── small helpers (ports of input.ts) ────────────────────────────────────────

/// Straight tile line from s to e along the dominant axis (clamped length).
/// Orthogonally-connected staircase line from `s` to `e` (Bresenham with
/// either-or steps, never diagonal jumps) — walls drag in ANY direction and
/// still seal, because every consecutive pair shares an edge.
pub fn line_tiles(s: (i32, i32), e: (i32, i32)) -> Vec<(i32, i32)> {
    let mut out = vec![s];
    let (mut x, mut y) = s;
    let dx = (e.0 - s.0).abs();
    let dy = (e.1 - s.1).abs();
    let sx = (e.0 - s.0).signum();
    let sy = (e.1 - s.1).signum();
    let mut err = dx - dy;
    while (x, y) != e && out.len() <= MAX_WALL_LEN as usize {
        if 2 * err > -dy && x != e.0 {
            err -= dy;
            x += sx;
        } else if y != e.1 {
            err += dx;
            y += sy;
        } else {
            break;
        }
        out.push((x, y));
    }
    out
}

/// One queued leg of a march: who walks it, where to, and how. The FRONT leg is
/// the one being walked; the rest wait. Only the owning client issues these, so
/// they ride the wire as ordinary commands and lockstep never sees a difference
/// between a queued leg and a hand-clicked one.
pub struct MarchLeg {
    pub units: Vec<u64>,
    pub target: V2,
    pub attack_move: bool,
    /// Sim tick the leg was issued on — arrival is not asked about until the
    /// order has had time to reach the sim and be applied.
    pub issued: u64,
}

/// Shift+right-click waypoints. Capped: a queue is a route, not a program.
#[derive(Resource, Default)]
pub struct MarchQueue(pub VecDeque<MarchLeg>);

impl MarchQueue {
    pub fn cancel_units(&mut self, ids: &[u64]) {
        let cancelled: HashSet<_> = ids.iter().copied().collect();
        for leg in &mut self.0 {
            leg.units.retain(|id| !cancelled.contains(id));
        }
        // Keep an empty front as the completion marker that dispatches the
        // next surviving group; removing it would silently skip that leg.
        if self.0.iter().all(|leg| leg.units.is_empty()) {
            self.0.clear();
        }
    }
}

pub const MAX_MARCH_LEGS: usize = 8;
/// Sim ticks a leg is given before its arrival is believed. A command issued
/// this frame has not reached `SimSchedule` yet, so every man still reads
/// `has_target == false` and the whole queue would drain in one frame.
const LEG_SETTLE_TICKS: u64 = 3;

fn unit_world(field: &HeightField, p: V2) -> Vec3 {
    let x = p.x.to_num::<f32>();
    let z = p.y.to_num::<f32>();
    Vec3::new(x, height_at(field, x, z) + 0.5, z)
}

/// What a click resolves to, in priority order.
enum Picked {
    Unit(u64, u64),     // id, owner
    Building(u64, u64), // id, owner
    Node(u64),
    Ground(Vec3),
}

#[allow(clippy::too_many_arguments)]
fn pick(
    cursor: Vec2,
    camera: &Camera,
    cam_tf: &GlobalTransform,
    field: Option<&HeightField>,
    q_units: &Query<(&GameId, &Owner, &Pos, &Unit)>,
    q_buildings: &Query<(&GameId, &Owner, &Pos, &Building)>,
    q_nodes: &Query<(&GameId, &Pos, &ResourceNode, Option<&FieldOf>)>,
    animals: &crate::render::animal_render::AnimalVisuals,
    scene_picking: &crate::render::picking::ScenePicking,
) -> Option<Picked> {
    if let Ok(ray) = camera.viewport_to_world(cam_tf, cursor) {
        let hit = q_units.iter().filter(|(_, _, _, unit)| unit.garrisoned_in == 0)
            .filter_map(|(id, owner, _, _)| scene_picking.intersection(id.0,ray).map(|distance|(distance,id.0,owner.0)))
            .min_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if let Some((_,id,owner))=hit {return Some(Picked::Unit(id,owner));}
    }

    // units first — small targets beat big footprints
    let mut best: Option<(u64, u64)> = None;
    let mut bd = 18.0_f32;
    if let Some(f) = field {
        for (g, o, p, u) in q_units {
            if u.garrisoned_in != 0 {
                continue;
            }
            if let Ok(sp) = camera.world_to_viewport(cam_tf, unit_world(f, p.pos)) {
                let d = sp.distance(cursor);
                if d < bd {
                    bd = d;
                    best = Some((g.0, o.0));
                }
            }
        }
    }
    if let Some((id, o)) = best {
        return Some(Picked::Unit(id, o));
    }
    if let Some(id) = crate::render::animal_render::pick_animal(cursor, camera, cam_tf, animals) {
        return Some(Picked::Node(id));
    }

    let resource_target = |id: u64, field: Option<&FieldOf>| {
        field.and_then(|field| q_buildings.iter().find(|(g, ..)| g.0 == field.0))
            .map_or(Picked::Node(id), |(g, owner, ..)| Picked::Building(g.0, owner.0))
    };
    if let Ok(ray) = camera.viewport_to_world(cam_tf, cursor) {
        let buildings = q_buildings.iter().filter_map(|(id, owner, ..)| {
            scene_picking.static_intersection(id.0, ray).map(|distance|
                (distance, id.0, Picked::Building(id.0, owner.0)))
        });
        let resources = q_nodes.iter().filter(|(id, ..)| !animals.contains(id.0))
            .filter_map(|(id, _, _, field)| {
                scene_picking.static_intersection(id.0, ray).map(|distance|
                    (distance, id.0, resource_target(id.0, field)))
            });
        if let Some((_, _, target)) = buildings.chain(resources)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))) {
            return Some(target);
        }
    }

    let ground = pick_ground(camera, cam_tf, cursor, field)?;
    let (gx, gz) = (ground.x, ground.z);

    for (g, o, p, b) in q_buildings {
        let half = building_def(b.kind).footprint as f32 / 2.0;
        let bx = p.pos.x.to_num::<f32>();
        let bz = p.pos.y.to_num::<f32>();
        if (gx - bx).abs() <= half && (gz - bz).abs() <= half {
            return Some(Picked::Building(g.0, o.0));
        }
    }
    let node = q_nodes.iter().filter_map(|(g, p, _, field)| {
        if animals.contains(g.0) { return None; }
        let dx = gx - p.pos.x.to_num::<f32>();
        let dz = gz - p.pos.y.to_num::<f32>();
        let distance = dx * dx + dz * dz;
        (distance <= NODE_PICK_R * NODE_PICK_R).then_some((distance, g.0, resource_target(g.0, field)))
    }).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if let Some((_, _, target)) = node {
        return Some(target);
    }
    Some(Picked::Ground(ground))
}

/// How close the cursor has to land to grab a resource node. Buildings are
/// tested FIRST, so this only ever picks a node outside every footprint.
const NODE_PICK_R: f32 = 0.8;

/// What a right-click on one of your OWN structures asks the peasants for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hands {
    None,
    /// Raise it, finish the upgrade, or mend it.
    Mend,
    /// Work the crop standing in it.
    Field,
}

/// Mending comes FIRST — a burning farm is put out before it is worked — and a
/// standing farm asks for hands forever after. Both ride `PlayerCommand::Repair`,
/// which has always meant "put this peasant to work on that structure"; the only
/// thing that was missing was a condition under which a whole farm said yes.
fn hands_wanted(kind: BuildingKind, state: saladin_sim::BuildState, hp: i32, max_hp: i32) -> Hands {
    if !operational(state) || state == saladin_sim::BuildState::Upgrading || hp < max_hp {
        return Hands::Mend;
    }
    if building_def(kind).min_fertility > Fx::ZERO {
        return Hands::Field;
    }
    Hands::None
}

/// Voice of the selection: the first selected unit answers for the group.
fn selected_kind(
    selection: &Selection,
    q_units: &Query<(&GameId, &Owner, &Pos, &Unit)>,
) -> Option<saladin_sim::UnitKind> {
    let id = selection.ids().first()?;
    q_units.iter().find(|(g, ..)| g.0 == *id).map(|(_, _, _, u)| u.kind)
}

pub struct BuildProbe {
    placement: saladin_sim::PlacementContext,
}

impl BuildProbe {
    pub fn check(&mut self, kind: BuildingKind, cx: f32, cy: f32) -> Result<(), PlaceError> {
        self.placement.plan(kind, V2::new(Fx::from_num(cx), Fx::from_num(cy)), 0).map(|_| ())
    }

    pub fn matches(&self, snapshot: &saladin_sim::PlacementSnapshot) -> bool {
        self.placement.matches(snapshot)
    }

    pub fn refresh(&mut self, snapshot: saladin_sim::PlacementSnapshot) {
        self.placement.refresh(snapshot);
    }

    pub fn plans(&mut self, kind: BuildingKind, cells: &[(f32, f32)], facing: u8)
        -> Vec<Result<saladin_sim::PlacementPlan, PlaceError>> {
        if kind == BuildingKind::Wall {
            let tiles: Vec<_> = cells.iter().map(|&(x, y)| (x.floor() as i32, y.floor() as i32)).collect();
            self.placement.wall_plan(&tiles)
        } else {
            cells.iter().map(|&(x, y)| self.placement.plan(kind,
                V2::new(Fx::from_num(x), Fx::from_num(y)), facing)).collect()
        }
    }
}

pub fn build_probe(snapshot: saladin_sim::PlacementSnapshot) -> BuildProbe {
    BuildProbe { placement: saladin_sim::PlacementContext::new(snapshot) }
}

/// Placement cells under the cursor: one footprint, or the dragged wall line.
pub fn build_cells(kind: BuildingKind, hx: f32, hz: f32, wall_drag: Option<(i32, i32)>) -> Vec<(f32, f32)> {
    if kind == BuildingKind::Wall {
        let hov = (hx.floor() as i32, hz.floor() as i32);
        let tiles = match wall_drag {
            Some(s) => line_tiles(s, hov),
            None => vec![hov],
        };
        return tiles.iter().map(|&(tx, ty)| (tx as f32 + 0.5, ty as f32 + 0.5)).collect();
    }
    let def = building_def(kind);
    let c = footprint_center(def.footprint, Fx::from_num(hx), Fx::from_num(hz));
    vec![(c.x.to_num::<f32>(), c.y.to_num::<f32>())]
}

fn probe_from_world(
    me: u64,
    seed: u64,
    q_players: &Query<&Player>,
    q_buildings: &Query<(&GameId, &Pos, &Building, Option<&Owner>)>,
    q_nodes: &Query<(&GameId, &Pos, &ResourceNode, Option<&FieldOf>)>,
    q_units: &Query<(&GameId, &Owner, &Pos, &Unit)>,
) -> BuildProbe {
    let player = q_players.iter().find(|p| p.player_id == me);
    let stock: Stockpile = player.map(|p| p.stock).unwrap_or_default();
    build_probe(saladin_sim::PlacementSnapshot {
        seed, owner: me, keep_id: player.map_or(0, |p| p.keep), stock,
        buildings: q_buildings.iter().map(|(id, p, b, o)| saladin_sim::PlacementBuilding {
            id: id.0, owner: o.map_or(0, |o| o.0), kind: b.kind, pos: p.pos, state: b.state,
        }).collect(),
        units: q_units.iter().map(|(id, o, p, u)| saladin_sim::PlacementUnit {
            id: id.0, owner: o.0, kind: u.kind, pos: p.pos, garrisoned: u.garrisoned_in != 0,
        }).collect(),
        nodes: q_nodes.iter().map(|(_, p, _, _)| p.pos).collect(),
    })
}

// ── the main pointer system ──────────────────────────────────────────────────

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn pointer_input(
    (mouse, keys, time): (Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>, Res<Time>),
    windows: Query<&Window>,
    cam: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    local: Res<LocalPlayer>,
    cfg: Res<saladin_protocol::WorldConfig>,
    (mut mode, mut input, mut selection): (ResMut<InputMode>, ResMut<LocalInput>, ResMut<Selection>),
    mut voice: ResMut<crate::audio::VoiceQueue>,
    ghost_rot: Res<GhostRot>,
    (mut drag, mut wall_drag, mut demolish, mut last_click): (
        ResMut<DragState>,
        ResMut<WallDrag>,
        ResMut<DemolishDrag>,
        ResMut<LastClick>,
    ),
    (shape, tick, mut march): (Res<FormationPick>, Res<saladin_protocol::Tick>, ResMut<MarchQueue>),
    (hud, animals, scene_picking): (Res<HudRects>, Res<crate::render::animal_render::AnimalVisuals>, crate::render::picking::ScenePicking),
    (q_units, q_entries, q_pending): (Query<(&GameId, &Owner, &Pos, &Unit)>, Query<(&GameId, &saladin_protocol::EnterTarget)>, Query<&GameId, With<saladin_protocol::PendingRoute>>),
    (q_buildings, planning_buildings): (
        Query<(&GameId, &Owner, &Pos, &Building)>,
        Query<(&GameId, &Pos, &Building, Option<&Owner>)>,
    ),
    q_nodes: Query<(&GameId, &Pos, &ResourceNode, Option<&FieldOf>)>,
    q_players: Query<&Player>,
) {
    let me = local.0;
    let Ok(window) = windows.single() else { return };
    let Ok((camera, cam_tf)) = cam.single() else { return };
    let Some(cursor) = window.cursor_position() else { return };
    let field_ref = field.as_deref();
    // the HUD's OWN measured rects, not a guessed band
    let on_hud = hud.hit(cursor);

    // ── demolish mode ─────────────────────────────────────────────────────────
    if *mode == InputMode::Demolish {
        if mouse.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::Escape) {
            *mode = InputMode::Normal;
            return;
        }
        if mouse.just_pressed(MouseButton::Left) && !on_hud {
            demolish.painting = true;
            demolish.done.clear();
        }
        if mouse.just_released(MouseButton::Left) {
            demolish.painting = false;
        }
        if demolish.painting {
            if let Some(Picked::Building(id, owner)) =
                pick(cursor, camera, cam_tf, field_ref, &q_units, &q_buildings, &q_nodes, &animals, &scene_picking)
            {
                if owner == me && !demolish.done.contains(&id) {
                    demolish.done.insert(id);
                    input.0.push(PlayerCommand::Demolish { player_id: me, building: id });
                }
            }
        }
        return;
    }

    // ── build mode ────────────────────────────────────────────────────────────
    if let InputMode::Build(kind) = *mode {
        if mouse.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::Escape) {
            *mode = InputMode::Normal;
            wall_drag.0 = None;
            return;
        }
        let ground = pick_ground(camera, cam_tf, cursor, field_ref);
        if mouse.just_pressed(MouseButton::Left)
            && !on_hud
            && let Some(g) = ground
        {
            if kind == BuildingKind::Wall {
                wall_drag.0 = Some((g.x.floor() as i32, g.z.floor() as i32));
            } else {
                let crew = selected_builders(&selection, &q_units, me, Vec2::new(g.x, g.z), Some(cfg.seed), &q_entries, &q_pending);
                let mut probe = probe_from_world(me, cfg.seed, &q_players, &planning_buildings, &q_nodes, &q_units);
                commit_build(kind, g.x, g.z, None, me, &mut probe, ghost_rot.0, &crew, &mut march, &mut input);
            }
        }
        if mouse.just_released(MouseButton::Left)
            && kind == BuildingKind::Wall
            && let (Some(start), Some(g)) = (wall_drag.0.take(), ground)
        {
            let crew = selected_builders(
                &selection,
                &q_units,
                me,
                Vec2::new(start.0 as f32 + 0.5, start.1 as f32 + 0.5),
                Some(cfg.seed),
                &q_entries,
                &q_pending,
            );
            let mut probe = probe_from_world(me, cfg.seed, &q_players, &planning_buildings, &q_nodes, &q_units);
            commit_build(kind, g.x, g.z, Some(start), me, &mut probe, ghost_rot.0, &crew, &mut march, &mut input);
        }
        return;
    }

    // ── attack-move mode (armed by A) ─────────────────────────────────────────
    if *mode == InputMode::AttackMove {
        if keys.just_pressed(KeyCode::Escape) || selection.is_empty() {
            *mode = InputMode::Normal;
            return;
        }
        let clicked = mouse.just_pressed(MouseButton::Left) || mouse.just_pressed(MouseButton::Right);
        if clicked && !on_hud {
            *mode = InputMode::Normal;
            if mouse.just_pressed(MouseButton::Left)
                && let Some(Picked::Unit(target, owner)) =
                    pick(cursor, camera, cam_tf, field_ref, &q_units, &q_buildings, &q_nodes, &animals, &scene_picking)
                && owner != me
            {
                command_attack(&selection, me, target, &mut march, &mut input);
                return;
            }
            if let Some(g) = pick_ground(camera, cam_tf, cursor, field_ref) {
                march.cancel_units(selection.ids());
                command_march(&selection, me, g.x, g.z, shape.0, true, &mut input);
                if let Some(k) = selected_kind(&selection, &q_units) {
                    voice.0.push((k, crate::audio::Bark::Attack));
                }
            }
        }
        return;
    }

    // ── normal mode ───────────────────────────────────────────────────────────
    // right-click: rally (building selected) or context command
    if mouse.just_pressed(MouseButton::Right) && !on_hud {
        if let Some(bid) = selection.building {
            let node = match pick(cursor, camera, cam_tf, field_ref, &q_units, &q_buildings, &q_nodes, &animals, &scene_picking) {
                Some(Picked::Node(id)) => q_nodes.iter().find(|(g, _, _, _)| g.0 == id).map(|(_, p, _, _)| p.pos),
                _ => None,
            };
            let target = node.or_else(|| pick_ground(camera, cam_tf, cursor, field_ref)
                .map(|g| V2::new(Fx::from_num(g.x), Fx::from_num(g.z))));
            if let Some(target) = target {
                input.0.push(PlayerCommand::SetRally {
                    player_id: me,
                    building: bid,
                    target,
                });
            }
            return;
        }
        if selection.is_empty() {
            return;
        }
        // Shift+right-click on ground APPENDS a leg instead of replacing the
        // march. Shift used to be read only in the left-click branch, so it was
        // silently identical to a plain right-click.
        let queueing = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        if queueing
            && let Some(Picked::Ground(g)) =
                pick(cursor, camera, cam_tf, field_ref, &q_units, &q_buildings, &q_nodes, &animals, &scene_picking)
        {
            queue_leg(&selection, me, g.x, g.z, shape.0, tick.0, &mut march, &mut input);
            if let Some(k) = selected_kind(&selection, &q_units) {
                voice.0.push((k, crate::audio::Bark::Ack));
            }
            return;
        }
        march.cancel_units(selection.ids());
        match pick(cursor, camera, cam_tf, field_ref, &q_units, &q_buildings, &q_nodes, &animals, &scene_picking) {
            Some(Picked::Unit(target, owner)) if owner != me => {
                command_attack(&selection, me, target, &mut march, &mut input);
                if let Some(k) = selected_kind(&selection, &q_units) {
                    voice.0.push((k, crate::audio::Bark::Attack));
                }
            }
            // Boarding your own hull. Embark ships FIRST and only takes the men
            // already at the gangplank; the march that follows walks the rest
            // over and is refused by everyone now aboard, so one click both
            // loads and fetches.
            Some(Picked::Unit(target, owner))
                if owner == me
                    && q_units
                        .iter()
                        .any(|(g, _, _, u)| g.0 == target && unit_def(u.kind).cargo_cap > 0) =>
            {
                let party: Vec<u64> = selection
                    .iter()
                    .copied()
                    .filter(|id| *id != target)
                    .filter(|id| {
                        q_units.iter().any(|(g, _, _, u)| {
                            g.0 == *id
                                && u.garrisoned_in == 0
                                && unit_def(u.kind).domain == saladin_sim::Domain::Land
                        })
                    })
                    .collect();
                if !party.is_empty() {
                    input.0.push(PlayerCommand::Embark { player_id: me, units: party.clone(), boat: target });
                    if let Some((_, _, p, _)) = q_units.iter().find(|(g, ..)| g.0 == target) {
                        let (gx, gz) = (p.pos.x.to_num(), p.pos.y.to_num());
                        command_march(&selection, me, gx, gz, shape.0, false, &mut input);
                    }
                    if let Some(k) = selected_kind(&selection, &q_units) {
                        voice.0.push((k, crate::audio::Bark::Ack));
                    }
                }
            }
            Some(Picked::Node(node)) => {
                let mut any = false;
                for &id in selection.iter() {
                    if let Some((_, _, _, u)) = q_units.iter().find(|(g, ..)| g.0 == id) {
                        // Anything that can carry a load may be OFFERED the node
                        // — a skiff for a school, a peasant for a seam. The sim
                        // holds the domain rule and refuses the mismatch, so a
                        // mixed selection sorts itself out there and not here.
                        if unit_def(u.kind).carry > 0 {
                            input.0.push(PlayerCommand::Gather { player_id: me, unit: id, node });
                            any = true;
                        }
                    }
                }
                if any {
                    let bark = match q_nodes.iter().find(|(g, ..)| g.0 == node).map(|(_, _, n, _)| n.res_type) {
                        Some(saladin_sim::ResourceType::Wood) => crate::audio::Bark::Wood,
                        Some(saladin_sim::ResourceType::Food) => crate::audio::Bark::Food,
                        Some(saladin_sim::ResourceType::Stone) => crate::audio::Bark::Stone,
                        Some(saladin_sim::ResourceType::Gold) => crate::audio::Bark::Gold,
                        None => crate::audio::Bark::Ack,
                    };
                    voice.0.push((saladin_sim::UnitKind::Peasant, bark));
                }
            }
            Some(Picked::Building(target, owner)) => {
                if owner != me {
                    command_attack(&selection, me, target, &mut march, &mut input);
                    if let Some(k) = selected_kind(&selection, &q_units) {
                        voice.0.push((k, crate::audio::Bark::Attack));
                    }
                } else {
                    // hands first: a structure that is unfinished, rising or
                    // hurt takes the peasants in the selection and puts them on
                    // it — the same right-click that gathers a tree
                    let row = q_buildings.iter().find(|(g, ..)| g.0 == target).map(|(_, _, _, b)| *b);
                    let mask = q_players.iter().find(|p| p.player_id == me).map(|p| p.tech_mask).unwrap_or(0);
                    let want = row
                        .map(|b| {
                            hands_wanted(
                                b.kind,
                                b.state,
                                b.hp,
                                saladin_sim::effective_building_def(b.kind, mask).max_hp,
                            )
                        })
                        .unwrap_or(Hands::None);
                    // the crew is capped against the hands ALREADY on it, exactly
                    // as the Send Farmhands button is. A farm now wants hands
                    // forever, so an uncapped right-click would park the whole
                    // peasant economy in one plot for nothing: `build_rate`
                    // saturates at MAX_BUILDERS and everyone past it stands idle.
                    let free = (saladin_sim::MAX_BUILDERS - row.map(|b| b.builders).unwrap_or(0))
                        .max(0) as usize;
                    let mut crew: HashSet<u64> = HashSet::new();
                    let shelter = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
                    let returning: Vec<_> = if shelter || want != Hands::None { Vec::new() } else {
                        selection.iter().filter_map(|id| q_units.iter().find(|(g, ..)| g.0 == *id)
                            .filter(|(_, _, _, unit)| unit.carrying > 0 && unit.garrisoned_in == 0
                                && row.is_some_and(|building| operational(building.state)
                                    && saladin_sim::accepts(building_def(building.kind), unit.carry_type)))
                            .map(|(id, ..)| id.0)).collect()
                    };
                    if !returning.is_empty() {
                        input.0.push(PlayerCommand::ReturnCargo { player_id: me, units: returning.clone() });
                        crew.extend(returning);
                    }
                    if want != Hands::None && !shelter {
                        for &id in selection.iter() {
                            if crew.contains(&id) { continue; }
                            if crew.len() >= free {
                                break;
                            }
                            if let Some((_, _, _, u)) = q_units.iter().find(|(g, ..)| g.0 == id)
                                && unit_def(u.kind).hands()
                                && u.garrisoned_in == 0
                            {
                                input.0.push(PlayerCommand::Repair { player_id: me, unit: id, building: target });
                                crew.insert(id);
                            }
                        }
                        if !crew.is_empty() {
                            let bark = match want {
                                Hands::Field => crate::audio::Bark::Food,
                                _ => crate::audio::Bark::Ack,
                            };
                            voice.0.push((saladin_sim::UnitKind::Peasant, bark));
                        }
                    }
                    let host = row.filter(|b| operational(b.state)).map(|b| building_def(b.kind)).filter(|d| can_host_garrison(d));
                    if let Some(def) = host {
                        let occupants =
                            q_units.iter().filter(|(_, _, _, u)| u.garrisoned_in == target).count() as i32;
                        let approaching = q_entries.iter().filter(|(_, entry)| entry.host == target).count() as i32;
                        let mut free = garrison_free_slots(def, occupants + approaching);
                        let mut any = false;
                        for &id in selection.iter() {
                            if free <= 0 {
                                break;
                            }
                            // a peasant already sent to the hammer is not also
                            // sent inside — the later order would just win
                            if crew.contains(&id) {
                                continue;
                            }
                            if let Some((_, _, _, u)) = q_units.iter().find(|(g, ..)| g.0 == id)
                                && can_garrison(unit_def(u.kind))
                            {
                                input.0.push(PlayerCommand::Garrison { player_id: me, unit: id, building: target });
                                free -= 1;
                                any = true;
                            }
                        }
                        if !any
                            && crew.is_empty()
                            && let Some((_, _, p, _)) =
                                q_buildings.iter().find(|(g, ..)| g.0 == target)
                        {
                            command_march(
                                &selection, me, p.pos.x.to_num(), p.pos.y.to_num(), shape.0, false,
                                &mut input,
                            );
                        }
                    } else if crew.is_empty()
                        && let Some((_, _, p, _)) = q_buildings.iter().find(|(g, ..)| g.0 == target)
                    {
                        command_march(
                            &selection, me, p.pos.x.to_num(), p.pos.y.to_num(), shape.0, false,
                            &mut input,
                        );
                    }
                }
            }
            Some(Picked::Ground(g)) => {
                // A laden hull told to go to dry land NEARBY is being told to
                // LAND. Far ground is a sailing order and nothing else: the
                // march ships either way, so a hull still out at sea noses in
                // and the next click puts the party ashore.
                //
                // The reach test is the whole rule. Without it every ground
                // click unloaded, and since a hull at its own berth is one tile
                // off the sand, "sail to the far island" landed the party back
                // on the beach it had just boarded from.
                let shore = V2::new(Fx::from_num(g.x), Fx::from_num(g.z));
                for &id in selection.iter() {
                    let lands = q_units.iter().any(|(gg, _, p, u)| {
                        gg.0 == id && puts_ashore(cfg.seed, u.kind, p.pos, shore)
                    }) && q_units.iter().any(|(_, _, _, u)| u.garrisoned_in == id);
                    if lands {
                        input.0.push(PlayerCommand::Disembark { player_id: me, boat: id, target: shore });
                    }
                }
                command_march(&selection, me, g.x, g.z, shape.0, false, &mut input);
                if let Some(k) = selected_kind(&selection, &q_units) {
                    voice.0.push((k, crate::audio::Bark::Ack));
                }
            }
            _ => {}
        }
        return;
    }

    // left: drag-select / click-pick / double-click same-kind
    if mouse.just_pressed(MouseButton::Left) && !on_hud {
        drag.start = Some(cursor);
        drag.dragging = false;
    }
    if let Some(start) = drag.start {
        if mouse.pressed(MouseButton::Left) && !drag.dragging && start.distance(cursor) > 4.0 {
            drag.dragging = true;
        }
    }
    if mouse.just_released(MouseButton::Left) {
        let Some(start) = drag.start.take() else { return };
        let additive = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        if drag.dragging {
            // box select own field units
            let (lo, hi) = (start.min(cursor), start.max(cursor));
            if !additive {
                selection.clear();
            }
            selection.building = None;
            if let Some(f) = field_ref {
                for (g, o, p, u) in &q_units {
                    if o.0 != me || u.garrisoned_in != 0 {
                        continue;
                    }
                    if let Ok(sp) = camera.world_to_viewport(cam_tf, unit_world(f, p.pos)) {
                        if sp.x >= lo.x && sp.x <= hi.x && sp.y >= lo.y && sp.y <= hi.y {
                            selection.insert(g.0);
                        }
                    }
                }
            }
        } else {
            let now = time.elapsed_secs_f64();
            let double = now - last_click.at < 0.35 && last_click.pos.distance(cursor) < 8.0;
            last_click.at = now;
            last_click.pos = cursor;
            match pick(cursor, camera, cam_tf, field_ref, &q_units, &q_buildings, &q_nodes, &animals, &scene_picking) {
                Some(Picked::Unit(id, owner)) if owner == me => {
                    selection.building = None;
                    if double {
                        // select every own unit of the same kind on screen
                        let kind = q_units.iter().find(|(g, ..)| g.0 == id).map(|(_, _, _, u)| u.kind);
                        if let (Some(kind), Some(f)) = (kind, field_ref) {
                            selection.clear();
                            for (g, o, p, u) in &q_units {
                                if o.0 != me || u.kind != kind || u.garrisoned_in != 0 {
                                    continue;
                                }
                                if let Ok(sp) = camera.world_to_viewport(cam_tf, unit_world(f, p.pos)) {
                                    if sp.x >= 0.0
                                        && sp.y >= 0.0
                                        && sp.x <= window.width()
                                        && sp.y <= window.height()
                                    {
                                        selection.insert(g.0);
                                    }
                                }
                            }
                        }
                    } else {
                        if !additive {
                            selection.clear();
                        }
                        selection.insert(id);
                    }
                }
                Some(Picked::Building(id, owner)) if owner == me => {
                    selection.clear();
                    selection.building = Some(id);
                }
                Some(Picked::Node(id)) if !additive => {
                    selection.clear();
                    selection.building = None;
                    selection.resource = Some(id);
                }
                _ => {
                    if !additive {
                        selection.clear();
                        selection.building = None;
                    }
                }
            }
        }
        drag.dragging = false;
    }
}

/// ONE message per click. Every unit used to get its own `Attack`, so ordering
/// forty men onto a keep put forty commands on the wire and ran forty pursuit
/// searches; `GroupAttack` lays one path and shares it. The sim filters out
/// whoever cannot fight, so the client no longer needs the unit query at all.
fn command_attack(selection: &Selection, me: u64, target: u64, march: &mut MarchQueue, input: &mut LocalInput) {
    if selection.is_empty() {
        return;
    }
    march.cancel_units(selection.ids());
    input.0.push(PlayerCommand::GroupAttack {
        player_id: me,
        units: selection.ids().to_vec(),
        target,
    });
}

fn command_march(
    selection: &Selection,
    me: u64,
    gx: f32,
    gz: f32,
    shape: saladin_sim::FormationShape,
    attack_move: bool,
    input: &mut LocalInput,
) {
    if selection.is_empty() {
        return;
    }
    let units = selection.ids().to_vec();
    let target = V2::new(Fx::from_num(gx), Fx::from_num(gz));
    let formation = shape as u8;
    input.0.push(if attack_move {
        PlayerCommand::AttackMove { player_id: me, units, target, formation }
    } else {
        PlayerCommand::GroupMove { player_id: me, units, target, formation }
    });
}

fn command_stop(selection: &Selection, me: u64, input: &mut LocalInput) {
    if selection.is_empty() {
        return;
    }
    input.0.push(PlayerCommand::Stop { player_id: me, units: selection.ids().to_vec() });
}

/// Append a waypoint. The first leg goes out at once; the rest wait for the one
/// in front to finish.
#[allow(clippy::too_many_arguments)]
fn queue_leg(
    selection: &Selection,
    me: u64,
    gx: f32,
    gz: f32,
    shape: saladin_sim::FormationShape,
    tick: u64,
    march: &mut MarchQueue,
    input: &mut LocalInput,
) {
    if selection.is_empty() || march.0.len() >= MAX_MARCH_LEGS {
        return;
    }
    let leg = MarchLeg {
        units: selection.ids().to_vec(),
        target: V2::new(Fx::from_num(gx), Fx::from_num(gz)),
        attack_move: false,
        issued: tick,
    };
    let first = march.0.is_empty();
    march.0.push_back(leg);
    if first {
        command_march(selection, me, gx, gz, shape, false, input);
    }
}

/// Walk the waypoint queue: when everyone on the leg in front has stopped
/// walking, the next leg goes out. Only the owning client runs this, and the
/// order it produces rides the wire exactly like a hand-clicked one.
pub fn advance_march_queue(
    local: Res<LocalPlayer>,
    tick: Res<saladin_protocol::Tick>,
    shape: Res<FormationPick>,
    mut march: ResMut<MarchQueue>,
    mut input: ResMut<LocalInput>,
    q_units: Query<(&GameId, &Owner, &Unit)>,
) {
    let Some(front) = march.0.front() else { return };
    if tick.0 < front.issued + LEG_SETTLE_TICKS {
        return;
    }
    let mut alive = 0;
    let mut walking = 0;
    for (g, o, u) in &q_units {
        if o.0 != local.0 || front.units.binary_search(&g.0).is_err() {
            continue;
        }
        alive += 1;
        if u.has_target {
            walking += 1;
        }
    }
    if alive > 0 && walking > 0 {
        return;
    }
    march.0.pop_front();
    let me = local.0;
    let live: HashSet<_> = q_units.iter().filter(|(_, o, _)| o.0 == me).map(|(g, _, _)| g.0).collect();
    while let Some(next) = march.0.front_mut() {
        next.units.retain(|id| live.contains(id));
        if !next.units.is_empty() { break; }
        march.0.pop_front();
    }
    let Some(next) = march.0.front_mut() else { return };
    next.issued = tick.0;
    let (units, target, attack) = (next.units.clone(), next.target, next.attack_move);
    let formation = shape.0 as u8;
    input.0.push(if attack {
        PlayerCommand::AttackMove { player_id: me, units, target, formation }
    } else {
        PlayerCommand::GroupMove { player_id: me, units, target, formation }
    });
}

/// R rotates the placement ghost a quarter turn (build mode, non-wall).
pub fn rotate_ghost(
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<InputMode>,
    mut rot: ResMut<GhostRot>,
) {
    if matches!(*mode, InputMode::Build(k) if k != BuildingKind::Wall)
        && keys.just_pressed(KeyCode::KeyR)
    {
        rot.0 = (rot.0 + 1) % 4;
    }
}

/// Whether a ground click on `target` means "put the party ashore here" rather
/// than "sail there". Dry ground within a gangplank of the hull, and nothing
/// else: `disembark` lands within `LANDING_REACH` of the HULL whatever it is
/// aimed at, so an unguarded click emitted it every time — and a hull at its own
/// berth is one tile off the sand, which made "sail to the far island" unload
/// the party onto the beach it had just boarded from.
fn puts_ashore(seed: u64, kind: saladin_sim::UnitKind, hull: V2, target: V2) -> bool {
    unit_def(kind).cargo_cap > 0
        && saladin_sim::is_passable(seed, target.x.to_num::<i32>(), target.y.to_num::<i32>())
        && saladin_sim::dist(hull, target) <= Fx::from_num(LANDING_REACH)
}

pub struct CrewRequest<'a> {
    pub position: V2,
    pub site: Option<u64>,
    pub capacity: usize,
    pub automatic_limit: usize,
    pub seed: Option<u64>,
    pub entering: &'a [u64],
}

pub fn construction_crew(
    selection: &Selection,
    units: &Query<(&GameId, &Owner, &Pos, &Unit)>,
    owner: u64,
    request: CrewRequest<'_>,
) -> Vec<u64> {
    if request.capacity == 0 { return Vec::new(); }
    let eligible = |row: &(&GameId, &Owner, &Pos, &Unit)| {
        let (_, unit_owner, pos, unit) = row;
        unit_owner.0 == owner && unit.hp > 0 && unit_def(unit.kind).builds()
            && unit.garrisoned_in == 0 && !unit.routing
            && request.site.is_none_or(|site| unit.job_site != site)
            && request.seed.is_none_or(|seed| saladin_sim::node_reachable(seed, pos.pos, request.position))
    };
    let mut selected: Vec<_> = units.iter().filter(eligible)
        .filter(|(id, ..)| selection.contains(&id.0)).map(|(id, ..)| id.0).collect();
    if !selected.is_empty() {
        selected.sort_unstable();
        selected.truncate(request.capacity);
        return selected;
    }
    let mut available: Vec<_> = units.iter().filter(eligible).filter_map(|(id, _, pos, unit)| {
        if request.entering.contains(&id.0) || unit.job_site != 0 || unit.attack_target != 0
            || matches!(unit.order, saladin_protocol::ORDER_ATTACK | saladin_protocol::ORDER_ATTACK_MOVE) {
            return None;
        }
        let idle = match unit.gather_state {
            GatherState::Idle if !unit.has_target && unit.path_idx >= unit.path.len() => true,
            GatherState::ToResource | GatherState::Harvesting | GatherState::ToStockpile => false,
            _ => return None,
        };
        let priority = if unit.carrying > 0 { 2 } else if idle { 0 } else { 1 };
        Some((priority, saladin_sim::dist2(pos.pos, request.position), id.0))
    }).collect();
    available.sort_unstable();
    available.truncate(request.capacity.min(request.automatic_limit));
    available.into_iter().map(|(_, _, id)| id).collect()
}

fn selected_builders(
    selection: &Selection,
    units: &Query<(&GameId, &Owner, &Pos, &Unit)>,
    owner: u64,
    at: Vec2,
    seed: Option<u64>,
    entries: &Query<(&GameId, &saladin_protocol::EnterTarget)>,
    pending: &Query<&GameId, With<saladin_protocol::PendingRoute>>,
) -> Vec<u64> {
    let entering: Vec<_> = entries.iter().map(|(id, _)| id.0).chain(pending.iter().map(|id| id.0)).collect();
    construction_crew(selection, units, owner, CrewRequest {
        position: V2::new(Fx::from_num(at.x), Fx::from_num(at.y)), site: None,
        capacity: saladin_sim::MAX_BUILDERS as usize, automatic_limit: DEFAULT_CREW, seed, entering: &entering,
    })
}

#[cfg(test)]
mod crew_tests {
    use super::*;
    use saladin_sim::UnitKind;

    #[derive(Resource, Default)]
    struct Crew(Vec<u64>);
    #[derive(Resource)]
    struct Target(Vec2, Option<u64>);

    fn pick(rows: Vec<(u64, u64, V2, Unit)>, selected: &[u64]) -> Vec<u64> {
        pick_at(rows, selected, Vec2::ZERO, None)
    }

    fn pick_at(rows: Vec<(u64, u64, V2, Unit)>, selected: &[u64], at: Vec2, seed: Option<u64>) -> Vec<u64> {
        let mut app = App::new();
        let mut selection = Selection::default();
        selection.set(selected.iter().copied());
        app.insert_resource(selection).insert_resource(Target(at, seed)).init_resource::<Crew>().add_systems(Update,
            |selection: Res<Selection>, target: Res<Target>, units: Query<(&GameId, &Owner, &Pos, &Unit)>, entries: Query<(&GameId, &saladin_protocol::EnterTarget)>, pending: Query<&GameId, With<saladin_protocol::PendingRoute>>, mut crew: ResMut<Crew>| {
                crew.0 = selected_builders(&selection, &units, 1, target.0, target.1, &entries, &pending);
            });
        for (id, owner, pos, unit) in rows { app.world_mut().spawn((GameId(id), Owner(owner), Pos { pos, facing: Fx::ZERO }, unit)); }
        app.update();
        app.world().resource::<Crew>().0.clone()
    }

    fn worker(id: u64, x: i32, state: GatherState) -> (u64, u64, V2, Unit) {
        let pos = V2::new(Fx::from_num(x), Fx::ZERO);
        (id, 1, pos, Unit { gather_state: state, ..Unit::new(UnitKind::Peasant, pos) })
    }

    #[test]
    fn construction_recruits_harvesters_in_every_gathering_phase() {
        let mut returning = worker(4, 1, GatherState::ToStockpile);
        returning.3.carrying = 8;
        assert_eq!(pick(vec![worker(3, 8, GatherState::Harvesting), worker(2, 4, GatherState::ToResource), returning], &[]), [2, 3]);
        assert_eq!(pick(vec![worker(5, 1, GatherState::Harvesting), worker(6, 2, GatherState::Harvesting)], &[]), [5, 6]);
    }

    #[test]
    fn construction_respects_selected_workers_before_automatic_crew() {
        let mut assigned = worker(20, 90, GatherState::Constructing);
        assigned.3.job_site = 900;
        let mut boat = worker(1, 0, GatherState::Idle);
        boat.3.kind = UnitKind::FishingSkiff;
        assert_eq!(pick(vec![worker(2, 1, GatherState::Idle), assigned, worker(10, 30, GatherState::Harvesting), boat], &[20, 1, 10]), [10, 20]);
    }

    #[test]
    fn automatic_crew_protects_jobs_orders_combat_and_embarked_workers() {
        let mut assigned = worker(1, 1, GatherState::ToResource); assigned.3.job_site = 900;
        let mut moving = worker(2, 1, GatherState::Idle); moving.3.has_target = true;
        let mut fighting = worker(3, 1, GatherState::Idle); fighting.3.attack_target = 99;
        let mut routing = worker(4, 1, GatherState::Idle); routing.3.routing = true;
        let mut embarked = worker(5, 1, GatherState::Idle); embarked.3.garrisoned_in = 99;
        let mut attack_order = worker(6, 1, GatherState::Idle); attack_order.3.order = saladin_protocol::ORDER_ATTACK_MOVE;
        let mut other = worker(7, 1, GatherState::Idle); other.1 = 2;
        assert_eq!(pick(vec![assigned, moving, fighting, routing, embarked, attack_order, other, worker(8, 40, GatherState::Harvesting)], &[]), [8]);
    }

    #[test]
    fn automatic_crew_prioritizes_idle_and_stable_ties_before_loaded_hands() {
        let mut loaded = worker(1, 0, GatherState::ToStockpile); loaded.3.carrying = 8;
        let rows = vec![loaded, worker(30, 100, GatherState::Idle), worker(20, 3, GatherState::Harvesting), worker(10, 3, GatherState::Harvesting)];
        let mut reversed = rows.clone(); reversed.reverse();
        assert_eq!(pick(rows, &[]), [30, 10]);
        assert_eq!(pick(reversed, &[]), [30, 10]);
    }

    #[test]
    fn loaded_hands_are_available_after_unladen_gatherers_and_explicit_crew_is_capped() {
        let mut loaded = worker(1, 0, GatherState::ToStockpile); loaded.3.carrying = 8;
        assert_eq!(pick(vec![loaded, worker(20, 10, GatherState::Harvesting)], &[]), [20, 1]);
        let count = saladin_sim::MAX_BUILDERS as u64 + 3;
        let selected: Vec<_> = (1..=count).rev().collect();
        assert_eq!(pick(selected.iter().map(|id| worker(*id, 10, GatherState::Harvesting)).collect(), &selected),
            (1..=saladin_sim::MAX_BUILDERS as u64).collect::<Vec<_>>());
    }

    #[test]
    fn construction_crew_filters_islands_using_the_current_world_seed() {
        let seed = saladin_sim::compose_seed(7, 3);
        let site = saladin_sim::start_point(seed, 0);
        let distant = saladin_sim::region_grid(seed).iter().enumerate().find_map(|(index, region)| {
            if *region == u16::MAX { return None; }
            let pos = V2::new(Fx::from_num(index as i32 % saladin_sim::WORLD_SIZE) + saladin_sim::fx!("0.5"),
                Fx::from_num(index as i32 / saladin_sim::WORLD_SIZE) + saladin_sim::fx!("0.5"));
            (!saladin_sim::node_reachable(seed, pos, site)).then_some(pos)
        }).expect("archipelago has disconnected land");
        let rows = vec![(1, 1, distant, Unit::new(UnitKind::Peasant, distant)),
            (2, 1, site, Unit::new(UnitKind::Peasant, site))];
        let at = Vec2::new(site.x.to_num(), site.y.to_num());
        assert_eq!(pick_at(rows.clone(), &[], at, Some(seed)), [2]);
        assert_eq!(pick_at(rows, &[1, 2], at, Some(seed)), [2]);
    }
}

/// Hands pulled off the fields when a build order names none. Small on purpose:
/// enough that the site rises, few enough that the economy notices it left.
const DEFAULT_CREW: usize = 2;

#[allow(clippy::too_many_arguments)]
fn commit_build(
    kind: BuildingKind,
    hx: f32,
    hz: f32,
    wall_start: Option<(i32, i32)>,
    me: u64,
    probe: &mut BuildProbe,
    facing: u8,
    builders: &[u64],
    march: &mut MarchQueue,
    input: &mut LocalInput,
) {
    let cells = build_cells(kind, hx, hz, wall_start);
    if kind == BuildingKind::Wall {
        // send the whole dragged line — the sim re-validates per segment with
        // the chain-extended anchor set the client cannot predict
        let tiles: Vec<(i32, i32)> =
            cells.iter().map(|&(cx, cy)| (cx.floor() as i32, cy.floor() as i32)).collect();
        if !tiles.is_empty() {
            march.cancel_units(builders);
            input.0.push(PlayerCommand::PlaceWall {
                player_id: me,
                tiles,
                builders: builders.to_vec(),
            });
        }
        return;
    }
    for (cx, cy) in cells {
        if probe.check(kind, cx, cy).is_ok() {
            march.cancel_units(builders);
            input.0.push(PlayerCommand::Build {
                player_id: me,
                kind,
                pos: V2::new(Fx::from_num(cx), Fx::from_num(cy)),
                facing,
                builders: builders.to_vec(),
            });
        }
    }
}

// ── keyboard: orders + control groups ────────────────────────────────────────

/// Every order key, and what it does. Not one keystroke in the game issued an
/// order before this: the whole command surface was the mouse.
///
/// WASD, the arrows, Q and E already pan and rotate the camera, so the usual
/// A-for-attack-move / S-for-stop bindings would fire an order AND scroll the
/// map on the same press.
pub const HOTKEY_HELP: &[(&str, &str)] = &[
    ("V", "advance (click a spot)"),
    ("X", "stop"),
    ("H", "hold ground"),
    ("F", "defend"),
    ("G", "aggressive"),
    ("Shift+RMB", "queue a waypoint"),
];

pub const ATTACK_MOVE_KEY: KeyCode = KeyCode::KeyV;
pub const STOP_KEY: KeyCode = KeyCode::KeyX;
pub const STANCE_KEYS: [(KeyCode, Stance); 3] = [
    (KeyCode::KeyH, Stance::HoldGround),
    (KeyCode::KeyF, Stance::Defensive),
    (KeyCode::KeyG, Stance::Aggressive),
];

#[allow(clippy::too_many_arguments)]
pub fn keyboard_input(
    keys: Res<ButtonInput<KeyCode>>,
    local: Res<LocalPlayer>,
    mut groups: ResMut<ControlGroups>,
    mut selection: ResMut<Selection>,
    mut mode: ResMut<InputMode>,
    mut march: ResMut<MarchQueue>,
    mut input: ResMut<LocalInput>,
    mut voice: ResMut<crate::audio::VoiceQueue>,
    q_units: Query<(&GameId, &Owner, &Pos, &Unit)>,
) {
    let me = local.0;
    if !selection.is_empty() {
        if keys.just_pressed(ATTACK_MOVE_KEY) && !matches!(*mode, InputMode::Build(_)) {
            *mode = InputMode::AttackMove;
        }
        if keys.just_pressed(STOP_KEY) {
            march.cancel_units(selection.ids());
            command_stop(&selection, me, &mut input);
            if let Some(k) = selected_kind(&selection, &q_units) {
                voice.0.push((k, crate::audio::Bark::Ack));
            }
        }
        for (key, stance) in STANCE_KEYS {
            if keys.just_pressed(key) {
                for &unit in selection.iter() {
                    input.0.push(PlayerCommand::SetStance { player_id: me, unit, stance });
                }
            }
        }
    }

    const DIGITS: [KeyCode; 9] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    for (i, key) in DIGITS.iter().enumerate() {
        if !keys.just_pressed(*key) {
            continue;
        }
        if ctrl {
            groups.0[i + 1] = selection.ids().to_vec();
        } else if !groups.0[i + 1].is_empty() {
            selection.building = None;
            selection.set(groups.0[i + 1].iter().copied());
        }
    }
}

/// Sync the on-screen drag rectangle with the active drag.
pub fn update_drag_box(
    drag: Res<DragState>,
    windows: Query<&Window>,
    mut q: Query<(&mut Node, &mut Visibility), With<DragBoxUi>>,
) {
    let Ok((mut node, mut vis)) = q.single_mut() else { return };
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    match (drag.start, cursor, drag.dragging) {
        (Some(start), Some(c), true) => {
            let lo = start.min(c);
            let hi = start.max(c);
            node.left = Val::Px(lo.x);
            node.top = Val::Px(lo.y);
            node.width = Val::Px(hi.x - lo.x);
            node.height = Val::Px(hi.y - lo.y);
            *vis = Visibility::Visible;
        }
        _ => *vis = Visibility::Hidden,
    }
}

/// One world-spawn for the drag rectangle UI node.
pub fn spawn_drag_box(mut commands: Commands) {
    commands.spawn((
        DragBoxUi,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgb_u8(0xff, 0xec, 0x80)),
        BackgroundColor(Color::srgba(1.0, 0.93, 0.5, 0.15)),
        Visibility::Hidden,
        ZIndex(5),
        Pickable::IGNORE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use saladin_sim::Stockpile;

    /// Ordering a laden ferry to the far island used to unload it where it
    /// stood. `disembark` lands within `LANDING_REACH` of the HULL no matter
    /// what it is aimed at, so the client emitting it on every ground click
    /// meant a barge tied up at its own quay — one tile off the sand — put its
    /// whole party back on the beach the instant it was told to sail.
    #[test]
    fn a_ground_click_only_unloads_a_ferry_that_is_already_at_the_shore() {
        use saladin_sim::{UnitKind, WORLD_SIZE, is_passable, is_sailable};
        let seed = saladin_sim::compose_seed(7, 3);
        let centre =
            |tx: i32, ty: i32| V2::new(Fx::from_num(tx) + fx("0.5"), Fx::from_num(ty) + fx("0.5"));
        fn fx(s: &str) -> Fx {
            Fx::from_str(s).unwrap()
        }
        // a berth on the water with dry land right beside it
        let mut anchorage = None;
        'scan: for ty in 20..WORLD_SIZE - 20 {
            for tx in 20..WORLD_SIZE - 20 {
                if !is_sailable(seed, tx, ty) {
                    continue;
                }
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if is_passable(seed, tx + dx, ty + dy) {
                        anchorage = Some((centre(tx, ty), centre(tx + dx, ty + dy)));
                        break 'scan;
                    }
                }
            }
        }
        let (hull, beach) = anchorage.expect("a berth beside dry land");

        assert!(puts_ashore(seed, UnitKind::Barge, hull, beach), "the sand alongside is a landing");
        // the far side of the map is a sailing order and nothing else
        let far = centre(WORLD_SIZE / 2, WORLD_SIZE - 25);
        assert!(
            saladin_sim::dist(hull, far) > Fx::from_num(LANDING_REACH),
            "the probe picked a target that is not actually far"
        );
        assert!(!puts_ashore(seed, UnitKind::Barge, hull, far), "an order to sail away unloaded");
        // open water is never a landing, however close
        assert!(!puts_ashore(seed, UnitKind::Barge, hull, hull), "the party was put into the sea");
        // and nothing that is not a ferry ever lands anybody
        for &k in UnitKind::ALL {
            if unit_def(k).cargo_cap == 0 {
                assert!(!puts_ashore(seed, k, hull, beach), "{k:?} is not a ferry");
            }
        }
    }

    /// You could not order a peasant onto your own farm. `pick` hands the click
    /// to the BUILDING (a farm's half-extent is 1.0, so the field's 0.8 pick disc
    /// is strictly inside it and `Picked::Node` can never fire on one), and the
    /// building branch's predicate only fired on damage — so a healthy farm ate
    /// the right-click and did nothing at all.
    #[test]
    fn a_right_click_on_your_own_farm_puts_peasants_in_the_field() {
        use saladin_sim::BuildState::*;
        let farm = |state, hp| {
            hands_wanted(BuildingKind::Farm, state, hp, building_def(BuildingKind::Farm).max_hp)
        };
        let max = building_def(BuildingKind::Farm).max_hp;
        assert_eq!(farm(Complete, max), Hands::Field, "a whole farm takes farmhands");
        // mending wins: a burning farm is put out before it is worked, and that
        // order still goes out as builders (and barks as builders)
        assert_eq!(farm(Complete, max / 2), Hands::Mend);
        assert_eq!(farm(Site, 10), Hands::Mend);
        assert_eq!(farm(Upgrading, max), Hands::Mend);

        // and nothing else in the game started swallowing peasants
        for &kind in BuildingKind::ALL {
            let d = building_def(kind);
            let want = hands_wanted(kind, Complete, d.max_hp, d.max_hp);
            let expect = if d.min_fertility > Fx::ZERO { Hands::Field } else { Hands::None };
            assert_eq!(want, expect, "{kind:?}");
            assert_eq!(hands_wanted(kind, Site, 1, d.max_hp), Hands::Mend, "{kind:?} site");
        }
    }

    /// A field is spawned at its farm's exact centre, and `pick` tests BUILDINGS
    /// before nodes — so a click on the plot has to reach the FARM. The whole
    /// right-click-your-own-farm order rests on that: routed to the node instead
    /// it would emit `Gather` on a growing crop, which the sim now refuses, and
    /// the click would silently do nothing. A footprint shrunk to 1 would flip it.
    #[test]
    fn a_click_on_a_plot_reaches_the_farm_and_never_its_crop() {
        for &kind in BuildingKind::ALL {
            let d = building_def(kind);
            if d.min_fertility <= Fx::ZERO {
                continue;
            }
            let half = d.footprint as f32 / 2.0;
            assert!(
                half > NODE_PICK_R,
                "{kind:?} half-extent {half} no longer contains a node's {NODE_PICK_R} pick disc"
            );
        }
    }

    #[test]
    fn wall_lines_go_any_direction_and_stay_connected() {
        for end in [(10, 4), (4, 10), (-6, 3), (7, -7), (-5, -9), (0, 8), (9, 0)] {
            let tiles = line_tiles((0, 0), end);
            assert_eq!(*tiles.first().unwrap(), (0, 0));
            assert_eq!(*tiles.last().unwrap(), end, "line reaches {end:?}");
            for w in tiles.windows(2) {
                let (a, b) = (w[0], w[1]);
                let d = (a.0 - b.0).abs() + (a.1 - b.1).abs();
                assert_eq!(d, 1, "orthogonally connected (seals): {a:?} -> {b:?}");
            }
        }
    }

    /// An order key that is also a camera key fires the order on every scroll.
    /// A and S are the RTS-standard attack-move/stop bindings and both pan the
    /// map here, which is why the orders sit on V and X.
    #[test]
    fn no_order_key_is_already_a_camera_key() {
        let bound: Vec<KeyCode> = [ATTACK_MOVE_KEY, STOP_KEY]
            .into_iter()
            .chain(STANCE_KEYS.iter().map(|(k, _)| *k))
            .collect();
        for k in &bound {
            assert!(
                !crate::camera::CAMERA_KEYS.contains(k),
                "{k:?} both issues an order and moves the camera"
            );
            assert_ne!(*k, KeyCode::KeyR, "R already rotates the build ghost");
        }
        assert_eq!(bound.len() + 1, HOTKEY_HELP.len(), "a bound key with no help line");
    }

    #[test]
    fn wall_line_is_capped() {
        let tiles = line_tiles((0, 0), (500, 500));
        assert!(tiles.len() <= super::MAX_WALL_LEN as usize + 1);
    }

    /// The ghost asks the SAME gate the command does, from the same gathering:
    /// a hole in the ground is not a barracks, so it unlocks nothing.
    #[test]
    fn a_site_previews_as_locked_until_it_is_finished() {
        let rich = Stockpile { wood: 999, stone: 999, food: 999, gold: 999 };
        let at = V2::new(Fx::from_num(10), Fx::from_num(10));
        let mut unfinished = build_probe(saladin_sim::PlacementSnapshot {
            seed: 1, owner: 1, keep_id: 0, stock: rich,
            buildings: vec![saladin_sim::PlacementBuilding { id: 1, owner: 1, pos: at,
                kind: BuildingKind::Barracks, state: saladin_sim::BuildState::Site }],
            units: vec![], nodes: vec![],
        });
        assert_eq!(
            unfinished.check(BuildingKind::Stable, 11.5, 10.5),
            Err(PlaceError::MissingPrereq(BuildingKind::Barracks)),
        );
        // and a finished one gets past the prereq gate (terrain may still say no)
        let mut finished = build_probe(saladin_sim::PlacementSnapshot {
            seed: 1, owner: 1, keep_id: 0, stock: rich,
            buildings: vec![saladin_sim::PlacementBuilding { id: 1, owner: 1, pos: at,
                kind: BuildingKind::Barracks, state: saladin_sim::BuildState::Complete }],
            units: vec![], nodes: vec![],
        });
        assert_ne!(
            finished.check(BuildingKind::Stable, 11.5, 10.5),
            Err(PlaceError::MissingPrereq(BuildingKind::Barracks)),
        );
    }

    /// The Watchtower is EARNED on a standing Tower, never bought — the ghost
    /// must refuse it the same way the command does.
    #[test]
    fn the_watchtower_cannot_be_sited() {
        let rich = Stockpile { wood: 999, stone: 999, food: 999, gold: 999 };
        let mut probe = build_probe(saladin_sim::PlacementSnapshot {
            seed: 1, owner: 1, keep_id: 0, stock: rich, buildings: vec![], units: vec![], nodes: vec![],
        });
        assert_eq!(probe.check(BuildingKind::Watchtower, 10.5, 10.5), Err(PlaceError::NotBuildable));
    }

    #[test]
    fn the_ghost_refuses_a_plot_that_would_trap_a_soldier() {
        let at = |x, y| V2::new(Fx::from_num(x) + saladin_sim::fx!("0.5"), Fx::from_num(y) + saladin_sim::fx!("0.5"));
        let mut buildings = vec![saladin_sim::PlacementBuilding {
            id: 10, owner: 1, kind: BuildingKind::Keep, pos: at(353, 25), state: saladin_sim::BuildState::Complete,
        }];
        buildings.extend([(356, 29), (358, 29), (357, 28)].into_iter().enumerate().map(|(i, (x, y))| {
            saladin_sim::PlacementBuilding { id: 20 + i as u64, owner: 1, kind: BuildingKind::Wall,
                pos: at(x, y), state: saladin_sim::BuildState::Complete }
        }));
        let mut probe = build_probe(saladin_sim::PlacementSnapshot {
            seed: 1, owner: 1, keep_id: 10,
            stock: Stockpile { wood: 9000, stone: 9000, food: 9000, gold: 9000 }, buildings,
            units: vec![saladin_sim::PlacementUnit { id: 30, owner: 1, kind: saladin_sim::UnitKind::Knight,
                pos: at(357, 29), garrisoned: false }], nodes: vec![],
        });
        assert_eq!(probe.check(BuildingKind::Tower, 357.5, 30.5), Err(PlaceError::NoApproach));
    }

    #[test]
    fn the_wall_ghost_preserves_an_exit_across_the_whole_drag() {
        let at = |x, y| V2::new(Fx::from_num(x) + saladin_sim::fx!("0.5"), Fx::from_num(y) + saladin_sim::fx!("0.5"));
        let mut buildings = vec![saladin_sim::PlacementBuilding {
            id: 10, owner: 1, kind: BuildingKind::Keep, pos: at(353, 25), state: saladin_sim::BuildState::Complete,
        }];
        buildings.extend([(356, 28), (359, 28), (357, 27), (358, 27)].into_iter().enumerate().map(|(i, (x, y))| {
            saladin_sim::PlacementBuilding { id: 20 + i as u64, owner: 1, kind: BuildingKind::Wall,
                pos: at(x, y), state: saladin_sim::BuildState::Complete }
        }));
        let mut probe = build_probe(saladin_sim::PlacementSnapshot {
            seed: 1, owner: 1, keep_id: 10,
            stock: Stockpile { wood: 9000, stone: 9000, food: 9000, gold: 9000 }, buildings,
            units: vec![saladin_sim::PlacementUnit { id: 30, owner: 1, kind: saladin_sim::UnitKind::Peasant,
                pos: at(357, 28), garrisoned: false }], nodes: vec![],
        });
        let verdicts = probe.plans(BuildingKind::Wall, &[(357.5, 29.5), (358.5, 29.5)], 0);
        assert!(verdicts[0].is_ok());
        assert_eq!(verdicts[1].as_ref().err(), Some(&PlaceError::NoApproach));
    }
}

#[cfg(test)]
mod march_tests {
    use super::*;

    fn leg(units: &[u64], target: i32) -> MarchLeg {
        MarchLeg { units: units.to_vec(), target: V2::new(Fx::from_num(target), Fx::ZERO), attack_move: false, issued: 0 }
    }

    fn marching() -> App {
        let mut app = App::new();
        app.insert_resource(LocalPlayer(1)).insert_resource(saladin_protocol::Tick(10))
            .init_resource::<FormationPick>().init_resource::<MarchQueue>().init_resource::<LocalInput>()
            .add_systems(Update, advance_march_queue);
        for id in [10, 20] {
            app.world_mut().spawn((GameId(id), Owner(1), Unit::new(saladin_sim::UnitKind::Peasant, V2::ZERO)));
        }
        app
    }

    #[test]
    fn replacing_one_units_work_preserves_the_other_units_route() {
        let mut app = marching();
        let mut queue = app.world_mut().resource_mut::<MarchQueue>();
        queue.0.extend([leg(&[10, 20], 10), leg(&[10, 20], 20)]);
        queue.cancel_units(&[10]);
        app.update();
        let commands = &app.world().resource::<LocalInput>().0;
        assert_eq!(commands.len(), 1);
        assert!(matches!(&commands[0], PlayerCommand::GroupMove { units, target, .. }
            if units == &[20] && target.x == Fx::from_num(20)));
    }

    #[test]
    fn cancelling_the_front_group_still_dispatches_an_unrelated_later_group() {
        let mut app = marching();
        let mut queue = app.world_mut().resource_mut::<MarchQueue>();
        queue.0.extend([leg(&[10], 10), leg(&[10], 15), leg(&[20], 20)]);
        queue.cancel_units(&[10]);
        app.update();
        assert!(matches!(&app.world().resource::<LocalInput>().0[..],
            [PlayerCommand::GroupMove { units, target, .. }] if units == &[20] && target.x == Fx::from_num(20)));
    }

    #[test]
    fn attacking_replaces_only_the_selected_units_waypoints() {
        let mut selection = Selection::default(); selection.insert(10);
        let mut queue = MarchQueue(VecDeque::from([leg(&[10, 20], 10), leg(&[10, 20], 20)]));
        let mut input = LocalInput::default();
        command_attack(&selection, 1, 90, &mut queue, &mut input);
        assert!(queue.0.iter().all(|leg| leg.units == [20]));
        assert!(matches!(&input.0[..], [PlayerCommand::GroupAttack { units, target: 90, .. }] if units == &[10]));
    }

    #[test]
    fn building_and_wall_orders_release_only_their_crews_waypoints() {
        use saladin_sim::{PlacementSnapshot, PlacementBuilding, BuildState, Stockpile};
        for kind in [BuildingKind::Barracks, BuildingKind::Wall] {
            let source = PlacementSnapshot { seed: 1, owner: 1, keep_id: 10,
                stock: Stockpile { wood: 9000, stone: 9000, food: 9000, gold: 9000 },
                buildings: vec![PlacementBuilding { id: 10, owner: 1, pos: V2::new(Fx::from_num(353) + saladin_sim::fx!("0.5"), Fx::from_num(25) + saladin_sim::fx!("0.5")), kind: BuildingKind::Keep, state: BuildState::Complete }],
                units: vec![], nodes: vec![] };
            let mut probe = build_probe(source);
            let mut site = None;
            'scan: for y in 20..40 { for x in 345..365 {
                if probe.check(kind, x as f32 + 0.5, y as f32 + 0.5).is_ok() { site = Some((x, y)); break 'scan; }
            }}
            let (x, y) = site.expect("a valid plot beside the fixture keep");
            let mut queue = MarchQueue(VecDeque::from([leg(&[10, 20], 10), leg(&[10, 20], 20)]));
            let mut input = LocalInput::default();
            commit_build(kind, x as f32 + 0.5, y as f32 + 0.5, Some((x, y)), 1, &mut probe, 0, &[10], &mut queue, &mut input);
            assert_eq!(input.0.len(), 1);
            assert!(queue.0.iter().all(|leg| leg.units == [20]));
        }
    }
}

#[cfg(test)]
mod rendered_scene_picking_tests {
    use super::*;
    use saladin_sim::UnitKind;
    use bevy::camera::CameraProjection;
    use bevy::ecs::system::SystemState;
    use crate::render::animal_render::{AnimalVisuals, Bounds};
    use crate::render::picking::{UnitPickBounds, ScenePicking};
    use crate::render::sync::RenderMap;

    #[test]
    fn a_tall_riders_head_is_selectable_without_claiming_nearby_empty_ground() {
        let field=crate::terrain::build_height_field(1);
        let pos=V2::new(saladin_sim::Fx::from_num(30),saladin_sim::Fx::from_num(30));
        let ground=height_at(&field,30.0,30.0);
        let head=Vec3::new(30.0,ground+1.32,30.0);
        let mut world=World::new();
        world.spawn((GameId(91),Owner(1),Pos {pos,facing:saladin_sim::Fx::ZERO},Unit::new(UnitKind::Knight,pos)));
        let part=world.spawn(GlobalTransform::from(Transform::from_translation(head))).id();
        let root=world.spawn(UnitPickBounds(vec![(part,Bounds {min:Vec3::new(-0.075,-0.12,-0.075),max:Vec3::new(0.075,0.07,0.075)})])).id();
        let mut map=RenderMap::default();map.0.insert(91,root);world.insert_resource(map);
        let mut projection=PerspectiveProjection {fov:40.0_f32.to_radians(),..default()};
        projection.update(1200.0,800.0);
        let mut camera=Camera::default();
        camera.computed.target_info=Some(bevy::camera::RenderTargetInfo {physical_size:UVec2::new(1200,800),scale_factor:1.0});
        camera.computed.clip_from_view=projection.get_clip_from_view();
        let camera_transform=GlobalTransform::from(Transform::from_translation(head+Vec3::new(3.0,6.0,7.0))
            .looking_at(Vec3::new(30.0,ground,30.0),Vec3::Y));
        let cursor=camera.world_to_viewport(&camera_transform,head).unwrap();
        let old_anchor=camera.world_to_viewport(&camera_transform,unit_world(&field,pos)).unwrap();
        assert!(cursor.distance(old_anchor)>18.0,"fixture must exceed the old point-picking radius");
        let mut state:SystemState<(Query<(&GameId,&Owner,&Pos,&Unit)>,Query<(&GameId,&Owner,&Pos,&Building)>,
            Query<(&GameId,&Pos,&ResourceNode,Option<&FieldOf>)>,ScenePicking)>=SystemState::new(&mut world);
        let (units,buildings,nodes,picks)=state.get(&world).unwrap();
        let animals=AnimalVisuals::default();
        let selected=super::pick(cursor,&camera,&camera_transform,Some(&field),&units,&buildings,&nodes,&animals,&picks);
        assert!(matches!(selected,Some(Picked::Unit(91,1))),"Salama must be able to select the visible rider");
        let empty=Vec3::new(32.0,height_at(&field,32.0,30.0),30.0);
        let cursor=camera.world_to_viewport(&camera_transform,empty).unwrap();
        assert!(matches!(super::pick(cursor,&camera,&camera_transform,Some(&field),&units,&buildings,&nodes,&animals,&picks),Some(Picked::Ground(_))));
    }
}

#[cfg(test)]
mod static_picking_tests {
    use super::*;
    use bevy::camera::CameraProjection;
    use bevy::ecs::system::SystemState;
    use crate::render::animal_render::{AnimalVisuals, Bounds};
    use crate::render::picking::{StaticPickBounds, ScenePicking};
    use crate::render::sync::RenderMap;

    #[test]
    fn clicking_standing_crops_selects_their_farm_for_tending() {
        let field = crate::terrain::build_height_field(1);
        let mut world = World::new();
        let pos = V2::new(Fx::from_num(30), Fx::from_num(30));
        let ground = height_at(&field, 30.0, 30.0);
        world.spawn((GameId(90), Owner(1), Pos { pos, facing: Fx::ZERO }, Building::new(BuildingKind::Farm, 100, pos)));
        world.spawn((GameId(91), Pos { pos, facing: Fx::ZERO }, FieldOf(90),
            ResourceNode::renewable(saladin_sim::ResourceType::Food, 70, 100, 1)));
        let root = world.spawn((StaticPickBounds(Bounds { min: Vec3::new(-1.2, 0.0, -1.2), max: Vec3::new(1.2, 0.9, 1.2) }),
            GlobalTransform::from(Transform::from_xyz(30.0, ground, 30.0)))).id();
        let mut map = RenderMap::default();
        map.0.insert(91, root);
        world.insert_resource(map);
        let top = Vec3::new(30.0, ground + 0.8, 30.0);
        let mut projection = PerspectiveProjection { fov: 40.0_f32.to_radians(), ..default() };
        projection.update(1200.0, 800.0);
        let mut camera = Camera::default();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo { physical_size: UVec2::new(1200,800), scale_factor: 1.0 });
        camera.computed.clip_from_view = projection.get_clip_from_view();
        let camera_transform = GlobalTransform::from(Transform::from_translation(top + Vec3::new(3.0,6.0,7.0)).looking_at(top,Vec3::Y));
        let cursor = camera.world_to_viewport(&camera_transform, top).unwrap();
        let mut state: SystemState<(Query<(&GameId,&Owner,&Pos,&Unit)>, Query<(&GameId,&Owner,&Pos,&Building)>,
            Query<(&GameId,&Pos,&ResourceNode,Option<&FieldOf>)>, ScenePicking)> = SystemState::new(&mut world);
        let (units, buildings, nodes, picks) = state.get(&world).unwrap();
        let selected = super::pick(cursor,&camera,&camera_transform,Some(&field),&units,&buildings,&nodes,&AnimalVisuals::default(),&picks);
        assert!(matches!(selected,Some(Picked::Building(90,1))), "a crop click must retain the field's farming job");
        assert_eq!(hands_wanted(BuildingKind::Farm,saladin_sim::BuildState::Complete,100,100),Hands::Field);
    }

    #[test]
    fn tree_crowns_and_tower_roofs_are_targets_in_their_drawn_positions() {
        let field = crate::terrain::build_height_field(1);
        for building in [false, true] {
            let mut world = World::new();
            let pos = V2::new(Fx::from_num(30), Fx::from_num(30));
            let ground = height_at(&field, 30.0, 30.0);
            if building {
                world.spawn((GameId(91), Owner(1), Pos { pos, facing: Fx::ZERO },
                    Building::new(BuildingKind::Watchtower, 500, pos)));
            } else {
                world.spawn((GameId(91), Pos { pos, facing: Fx::ZERO },
                    ResourceNode::deposit(saladin_sim::ResourceType::Wood, 100)));
            }
            let root = world.spawn((StaticPickBounds(Bounds {
                min: Vec3::new(-0.6, 0.0, -0.6), max: Vec3::new(0.6, 3.4, 0.6),
            }), GlobalTransform::from(Transform::from_xyz(30.0, ground, 30.0)))).id();
            let mut map = RenderMap::default();
            map.0.insert(91, root);
            world.insert_resource(map);
            let crown = Vec3::new(30.0, ground + 3.1, 30.0);
            let mut projection = PerspectiveProjection { fov: 40.0_f32.to_radians(), ..default() };
            projection.update(1200.0, 800.0);
            let mut camera = Camera::default();
            camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
                physical_size: UVec2::new(1200, 800), scale_factor: 1.0,
            });
            camera.computed.clip_from_view = projection.get_clip_from_view();
            let camera_transform = GlobalTransform::from(Transform::from_translation(crown + Vec3::new(3.0, 6.0, 7.0))
                .looking_at(Vec3::new(30.0, ground, 30.0), Vec3::Y));
            let cursor = camera.world_to_viewport(&camera_transform, crown).unwrap();
            let projected = pick_ground(&camera, &camera_transform, cursor, Some(&field)).unwrap();
            assert!((projected.z - 30.0).abs() > 1.0, "fixture must miss both old ground-based hit regions");
            let mut state: SystemState<(Query<(&GameId, &Owner, &Pos, &Unit)>, Query<(&GameId, &Owner, &Pos, &Building)>,
                Query<(&GameId, &Pos, &ResourceNode, Option<&FieldOf>)>, ScenePicking)> = SystemState::new(&mut world);
            let (units, buildings, nodes, picks) = state.get(&world).unwrap();
            let animals = AnimalVisuals::default();
            let selected = super::pick(cursor, &camera, &camera_transform, Some(&field), &units, &buildings, &nodes, &animals, &picks);
            assert!(matches!((building, selected), (true, Some(Picked::Building(91, 1))) | (false, Some(Picked::Node(91)))),
                "the visible crown or roof must select its own object");
            let empty = Vec3::new(34.0, height_at(&field, 34.0, 30.0), 30.0);
            let cursor = camera.world_to_viewport(&camera_transform, empty).unwrap();
            assert!(matches!(super::pick(cursor, &camera, &camera_transform, Some(&field), &units, &buildings, &nodes, &animals, &picks), Some(Picked::Ground(_))));
        }
    }
}
