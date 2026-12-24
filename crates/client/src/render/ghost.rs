//! What the pointer is about to build or pull down: the building itself as a
//! plan, green or red by whether it may stand there, over the tiles it takes.

use crate::LocalPlayer;
use crate::camera::{GameCamera, pick_ground};
use crate::input::{GhostRot, InputMode, PlaceHint, WallDrag, build_cells, build_probe};
use crate::render::actors::scene::{ActorScene, Livery, RingDraw, Side, Stage, StructureDraw};
use crate::render::sync::structure_look;
use crate::terrain::{HeightField, height_at};
use bevy::prelude::*;
use saladin_protocol::{Building, GameId, Owner, Player, Pos, ResourceNode, WorldConfig};
use saladin_sim::{BuildingKind, Fx, Stockpile, V2, building_def};

const ALLOWED: u32 = 0x4FBF6A;
const REFUSED: u32 = 0xD8432E;
const WORK: u32 = 0xE8C46A;
const SUPPLY: u32 = 0xCFE3EA;
const DEFENCE: u32 = 0xE0A030;
/// Above every id the simulation or the map hands out for a building.
const FIRST_PLAN: u64 = 1 << 60;

/// Flat colours for the tiles drawn on the ground.
#[derive(Resource)]
pub struct PlanPaint {
    allowed: Handle<StandardMaterial>,
    refused: Handle<StandardMaterial>,
    berth: Handle<StandardMaterial>,
}

impl FromWorld for PlanPaint {
    fn from_world(world: &mut World) -> Self {
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let mut paint = |srgb: u32| {
            let [_, r, g, b] = srgb.to_be_bytes();
            materials.add(StandardMaterial {
                base_color: Color::srgba_u8(r, g, b, 200),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                depth_bias: 2000.0,
                ..default()
            })
        };
        Self { allowed: paint(ALLOWED), refused: paint(REFUSED), berth: paint(DEFENCE) }
    }
}

#[derive(Component)]
pub struct GhostCell;

#[derive(Component)]
pub struct PlacementPreview {
    pub kind: BuildingKind,
    pub text: String,
}

#[derive(PartialEq)]
pub struct PreviewKey {
    seed: u64,
    kind: BuildingKind,
    faction: saladin_sim::Faction,
    facing: u8,
    terrain_ready: bool,
    cells: Vec<(f32, f32, bool)>,
}

#[derive(Component)]
pub struct DemolishOverlay;

#[derive(Default)]
pub struct GhostCache {
    probe: Option<crate::input::BuildProbe>,
    request: Option<(BuildingKind, u8, Vec<(f32, f32)>)>,
    cells: Vec<(f32, f32, bool)>,
    refused: Option<saladin_sim::PlaceError>,
    facing: u8,
    rendered: Option<PreviewKey>,
}

#[allow(clippy::too_many_arguments)]
pub fn update_ghost(
    mut commands: Commands,
    mode: Res<InputMode>,
    wall_drag: Res<WallDrag>,
    windows: Query<&Window>,
    cam: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    cfg: Res<WorldConfig>,
    (paint, mut scene): (Res<PlanPaint>, ResMut<ActorScene>),
    q_buildings: Query<(&GameId, &Pos, &Building, Option<&Owner>)>,
    q_nodes: Query<&Pos, With<ResourceNode>>,
    q_units: Query<(&GameId, &Owner, &Pos, &saladin_protocol::Unit)>,
    // grouped: bevy caps a system at 16 parameters
    (local, q_players): (Res<LocalPlayer>, Query<&Player>),
    q_cells: Query<Entity, With<GhostCell>>,
    (ghost_rot, mut hint, mut meshes, mut cached, hud, preview_cursor, capture): (
        Res<GhostRot>,
        ResMut<PlaceHint>,
        ResMut<Assets<Mesh>>,
        Local<GhostCache>,
        Res<crate::ui::hud::HudRects>,
        Option<Res<crate::dev::PreviewCursor>>,
        Option<Res<crate::dev::CaptureTarget>>,
    ),
) {
    let field_ref = field.as_deref();
    let target = (|| {
        let InputMode::Build(kind) = *mode else { return None };
        let window = windows.single().ok()?;
        let (camera, cam_tf) = cam.single().ok()?;
        let viewport = capture.as_ref().map_or(Vec2::new(window.width(), window.height()), |c| c.1.as_vec2());
        let cursor = preview_cursor.as_ref()
            .map(|p| viewport * p.0)
            .or_else(|| window.cursor_position())?;
        if hud.hit(cursor) {
            return None;
        }
        Some((kind, pick_ground(camera, cam_tf, cursor, field_ref)?))
    })();
    let Some((kind, g)) = target else {
        for e in &q_cells {
            commands.entity(e).despawn();
        }
        if cached.rendered.take().is_some() {
            scene.plans.clear();
            scene.plan_rings.clear();
        }
        hint.0 = None;
        return;
    };

    let me = q_players.iter().find(|p| p.player_id == local.0);
    let stock: Stockpile = me.map(|p| p.stock).unwrap_or_default();
    let mut snapshot = saladin_sim::PlacementSnapshot {
        seed: cfg.seed, owner: local.0, keep_id: me.map_or(0, |p| p.keep), stock,
        buildings: q_buildings.iter().map(|(id, p, b, o)| saladin_sim::PlacementBuilding {
            id: id.0, owner: o.map_or(0, |o| o.0), kind: b.kind, pos: p.pos, state: b.state,
        }).collect(),
        units: q_units.iter().map(|(id, o, p, u)| saladin_sim::PlacementUnit {
            id: id.0, owner: o.0, kind: u.kind, pos: p.pos, garrisoned: u.garrisoned_in != 0,
        }).collect(),
        nodes: q_nodes.iter().map(|p| p.pos).collect(),
    };
    snapshot.normalize();
    let changed = cached.probe.as_ref().is_none_or(|probe| !probe.matches(&snapshot));
    if changed {
        if let Some(probe) = &mut cached.probe { probe.refresh(snapshot); }
        else { cached.probe = Some(build_probe(snapshot)); }
    }
    let facing = if kind == BuildingKind::Wall { 0 } else { ghost_rot.0 };
    let faction = me.map(|p| p.faction).unwrap_or(saladin_sim::Faction::Ayyubid);
    let def = building_def(kind);
    let positions = build_cells(kind, g.x, g.z, wall_drag.0);
    let request = (kind, facing, positions);
    if changed || cached.request.as_ref() != Some(&request) {
        let plans = cached.probe.as_mut().unwrap().plans(kind, &request.2, facing);
        cached.refused = plans.iter().find_map(|plan| plan.as_ref().err().copied());
        cached.facing = plans.iter().find_map(|plan| plan.as_ref().ok().map(|plan| plan.facing)).unwrap_or(facing);
        cached.cells = request.2.iter().zip(plans).map(|(&(x, y), plan)| (x, y, plan.is_ok())).collect();
        cached.request = Some(request);
    }
    hint.0 = cached.refused;
    let facing = cached.facing;
    let cells = cached.cells.clone();
    let key = PreviewKey {
        seed: cfg.seed,
        kind,
        faction,
        facing,
        terrain_ready: field_ref.is_some(),
        cells,
    };
    if cached.rendered.as_ref() == Some(&key) && !q_cells.is_empty() {
        return;
    }
    for e in &q_cells {
        commands.entity(e).despawn();
    }
    let text = preview_text(&key);
    scene.plans.clear();
    scene.plan_rings.clear();
    let side = match faction {
        saladin_sim::Faction::Ayyubid => Side::Ayyubid,
        saladin_sim::Faction::Crusader => Side::Crusader,
    };
    commands
        .spawn((
            GhostCell,
            PlacementPreview { kind, text },
            Transform::default(),
            Visibility::Inherited,
        ))
        .with_children(|root| {
            for (&(cx, cy, valid), id) in key.cells.iter().zip(FIRST_PLAN..) {
                let y = field_ref.map(|f| height_at(f, cx, cy)).unwrap_or(0.0);
                let at = Vec3::new(cx, y, cy);
                let turn = facing as f32 * std::f32::consts::FRAC_PI_2;
                let livery = Livery { side, colour: if valid { ALLOWED } else { REFUSED } };
                let plan = StructureDraw::new(id, structure_look(kind), livery, at, turn);
                scene.plans.push(StructureDraw { stage: Stage::Plan, ..plan });
                let Some(field) = field_ref else { continue };
                root.spawn((
                    Mesh3d(meshes.add(footprint_mesh(field, cx, cy, def.footprint))),
                    MeshMaterial3d(if valid { paint.allowed.clone() } else { paint.refused.clone() }),
                    Transform::default(),
                ));
                if id == FIRST_PLAN {
                    scene.plan_rings.extend(coverage(kind).into_iter().map(|(label, radius)| {
                        let colour = match label {
                            "Supply" => SUPPLY,
                            "Base defense" => DEFENCE,
                            _ => WORK,
                        };
                        RingDraw { at, radius, colour, dashed: true }
                    }));
                }
                if def.requires_water
                    && let Some(berth) = saladin_sim::berth_of(
                        cfg.seed,
                        def.footprint,
                        V2::new(Fx::from_num(cx), Fx::from_num(cy)),
                    )
                {
                    root.spawn((
                        Mesh3d(meshes.add(footprint_mesh(
                            field,
                            berth.x.to_num(),
                            berth.y.to_num(),
                            1,
                        ))),
                        MeshMaterial3d(paint.berth.clone()),
                        Transform::default(),
                    ));
                }
            }
        });
    cached.rendered = Some(key);
}

fn coverage(kind: BuildingKind) -> Vec<(&'static str, f32)> {
    let def = building_def(kind);
    let mut rings = Vec::new();
    if let Some(aura) = def.aura {
        rings.push(("Work", aura.radius.to_num()));
    }
    if def.attack > 0 {
        rings.push(("Base defense", def.range.to_num()));
    }
    if def.accepts != 0 {
        rings.push(("Supply", saladin_sim::SUPPLY_RADIUS.to_num()));
    }
    rings
}

fn preview_text(key: &PreviewKey) -> String {
    let def = building_def(key.kind);
    let count = key.cells.iter().filter(|(_, _, valid)| *valid).count() as i32;
    let quantity = if key.kind == BuildingKind::Wall { count } else { 1 };
    let mut details = vec![if key.kind == BuildingKind::Wall {
        format!("Wall plan: {count}/{} segments available", key.cells.len())
    } else {
        format!("{} | {} x {} tiles", def.label, def.footprint, def.footprint)
    }];
    let cost: Vec<String> = [
        (def.cost.wood, "wood"),
        (def.cost.stone, "stone"),
        (def.cost.food, "food"),
        (def.cost.gold, "gold"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, label)| format!("{} {label}", n * quantity))
    .collect();
    details.push(cost.join(" + "));
    for (label, radius) in coverage(key.kind) {
        details.push(format!("{label} {radius:.0} tiles"));
    }
    if let Some(&(cx, cy, _)) = key.cells.first() {
        let pos = V2::new(Fx::from_num(cx), Fx::from_num(cy));
        if def.min_fertility > Fx::ZERO {
            let soil = saladin_sim::soil_quality(key.seed, def.footprint, pos.x, pos.y);
            details.push(format!(
                "Soil {:.0}% | Harvest {} food",
                soil.to_num::<f32>() * 100.0,
                saladin_sim::field_cap(soil)
            ));
        }
        if def.requires_water {
            details.push(if saladin_sim::berth_of(key.seed, def.footprint, pos).is_some() {
                "Berth marked at shore".into()
            } else {
                "No launch berth".into()
            });
        }
    }
    details.join(" | ")
}

fn footprint_mesh(field: &HeightField, cx: f32, cz: f32, width: i32) -> Mesh {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let half = width as f32 * 0.5;
    let steps = width * 4;
    for axis in 0..2 {
        for line in 0..=width {
            for step in 0..steps {
                let along = -half + step as f32 * 0.25;
                let across = -half + line as f32;
                let base = positions.len() as u32;
                for (u, v) in [
                    (along, across - 0.035),
                    (along + 0.25, across - 0.035),
                    (along, across + 0.035),
                    (along + 0.25, across + 0.035),
                ] {
                    let (x, z) = if axis == 0 { (cx + u, cz + v) } else { (cx + v, cz + u) };
                    positions.push([x, height_at(field, x, z) + 0.065, z]);
                }
                indices.extend_from_slice(&[
                    base,
                    base + 2,
                    base + 1,
                    base + 1,
                    base + 2,
                    base + 3,
                ]);
            }
        }
    }
    let count = positions.len();
    Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; count])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; count])
    .with_inserted_indices(bevy::mesh::Indices::U32(indices))
}

/// Marks the building that a click would pull down.
#[allow(clippy::too_many_arguments)]
pub fn update_demolish_overlay(
    mut commands: Commands,
    mode: Res<InputMode>,
    windows: Query<&Window>,
    cam: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    local: Res<LocalPlayer>,
    (paint, mut scene): (Res<PlanPaint>, ResMut<ActorScene>),
    mut meshes: ResMut<Assets<Mesh>>,
    q_buildings: Query<(&GameId, &Owner, &Pos, &Building)>,
    q_overlay: Query<Entity, With<DemolishOverlay>>,
) {
    for e in &q_overlay {
        commands.entity(e).despawn();
        scene.plan_rings.clear();
    }
    if *mode != InputMode::Demolish {
        return;
    }
    let Ok(window) = windows.single() else { return };
    let Ok((camera, cam_tf)) = cam.single() else { return };
    let Some(cursor) = window.cursor_position() else { return };
    let field_ref = field.as_deref();
    let Some(g) = pick_ground(camera, cam_tf, cursor, field_ref) else { return };

    for (_, o, p, b) in &q_buildings {
        if o.0 != local.0 {
            continue;
        }
        let def = building_def(b.kind);
        let half = def.footprint as f32 / 2.0;
        let bx = p.pos.x.to_num::<f32>();
        let bz = p.pos.y.to_num::<f32>();
        if (g.x - bx).abs() <= half && (g.z - bz).abs() <= half {
            let Some(field) = field_ref else { return };
            commands.spawn((
                DemolishOverlay,
                Mesh3d(meshes.add(footprint_mesh(field, bx, bz, def.footprint))),
                MeshMaterial3d(paint.refused.clone()),
                Transform::default(),
            ));
            let at = Vec3::new(bx, height_at(field, bx, bz), bz);
            let radius = def.footprint as f32 * 0.8;
            scene.plan_rings.push(RingDraw { at, radius, colour: REFUSED, dashed: true });
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprint_grid_matches_occupied_tiles_and_follows_the_ground() {
        let field = crate::terrain::build_height_field(saladin_sim::compose_seed(11, 1));
        for width in [1, 2, 3, 4] {
            let center = saladin_sim::footprint_center(width, Fx::from_num(42), Fx::from_num(42));
            let tiles = saladin_sim::footprint_tiles(width, center.x, center.y);
            let left = tiles.iter().map(|t| t.tx).min().unwrap() as f32;
            let right = tiles.iter().map(|t| t.tx).max().unwrap() as f32 + 1.0;
            let top = tiles.iter().map(|t| t.ty).min().unwrap() as f32;
            let bottom = tiles.iter().map(|t| t.ty).max().unwrap() as f32 + 1.0;
            let mesh = footprint_mesh(&field, center.x.to_num(), center.y.to_num(), width);
            let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
            assert!(!positions.is_empty());
            for p in positions {
                assert!(p[0] >= left - 0.04 && p[0] <= right + 0.04);
                assert!(p[2] >= top - 0.04 && p[2] <= bottom + 0.04);
                assert!((p[1] - height_at(&field, p[0], p[2]) - 0.065).abs() < 1e-5);
            }
            for x in left as i32..=right as i32 {
                assert!(positions.iter().any(|p| (p[0] - x as f32).abs() < 0.04));
            }
            for z in top as i32..=bottom as i32 {
                assert!(positions.iter().any(|p| (p[2] - z as f32).abs() < 0.04));
            }
        }
    }

    #[test]
    fn wall_plan_prices_only_the_available_segments() {
        let key = PreviewKey {
            seed: 0,
            kind: BuildingKind::Wall,
            faction: saladin_sim::Faction::Ayyubid,
            facing: 0,
            terrain_ready: true,
            cells: vec![(0.5, 0.5, true), (1.5, 0.5, false), (2.5, 0.5, true)],
        };
        let text = preview_text(&key);
        assert!(text.contains("2/3 segments available"));
        let cost = building_def(BuildingKind::Wall).cost;
        assert!(text.contains(&format!("{} stone", cost.stone * 2)));
    }
}
