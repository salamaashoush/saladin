//! Build-placement ghost + demolish overlay (port of updateGhost /
//! updateDemolishGhost): the actual building model, tinted translucent green or
//! red by validity, following the cursor; wall drags show the whole line.

use crate::LocalPlayer;
use crate::camera::{GameCamera, pick_ground};
use crate::input::{GhostRot, InputMode, PlaceHint, WallDrag, build_cells, build_probe};
use crate::render::sync::{RenderAssets, RenderMaterials, aura_ring_mesh};
use crate::terrain::{HeightField, height_at};
use bevy::prelude::*;
use saladin_protocol::{Building, GameId, Owner, Player, Pos, ResourceNode, WorldConfig};
use saladin_sim::{BuildingKind, Fx, Stockpile, V2, building_def};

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
    assets: Res<RenderAssets>,
    rmats: Res<RenderMaterials>,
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
        cached.rendered = None;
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
    commands
        .spawn((
            GhostCell,
            PlacementPreview { kind, text },
            Transform::default(),
            Visibility::Inherited,
        ))
        .with_children(|root| {
            for &(cx, cy, valid) in &key.cells {
                let y = field_ref.map(|f| height_at(f, cx, cy)).unwrap_or(0.0);
                root.spawn((
                    Mesh3d(assets.buildings[kind as usize * 2 + faction as usize].clone()),
                    MeshMaterial3d(if valid {
                        rmats.ghost_ok.clone()
                    } else {
                        rmats.ghost_bad.clone()
                    }),
                    Transform::from_xyz(cx, y, cy).with_rotation(Quat::from_rotation_y(
                        facing as f32 * std::f32::consts::FRAC_PI_2,
                    )),
                ));
                let Some(field) = field_ref else { continue };
                root.spawn((
                    Mesh3d(meshes.add(footprint_mesh(field, cx, cy, def.footprint))),
                    MeshMaterial3d(if valid {
                        rmats.aura.clone()
                    } else {
                        rmats.ghost_bad.clone()
                    }),
                    Transform::default(),
                ));
                let at = Vec3::new(cx, y, cy);
                for (label, radius) in coverage(kind) {
                    root.spawn((
                        Mesh3d(meshes.add(aura_ring_mesh(field, at, radius))),
                        MeshMaterial3d(match label {
                            "Supply" => rmats.foam.clone(),
                            "Base defense" => rmats.bar_yellow.clone(),
                            _ => rmats.aura.clone(),
                        }),
                        Transform::from_translation(at),
                    ));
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
                        MeshMaterial3d(rmats.bar_yellow.clone()),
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

/// Red translucent box over the own building under the cursor in demolish mode.
#[allow(clippy::too_many_arguments)]
pub fn update_demolish_overlay(
    mut commands: Commands,
    mode: Res<InputMode>,
    windows: Query<&Window>,
    cam: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    local: Res<LocalPlayer>,
    rmats: Res<RenderMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    q_buildings: Query<(&GameId, &Owner, &Pos, &Building)>,
    q_overlay: Query<Entity, With<DemolishOverlay>>,
) {
    for e in &q_overlay {
        commands.entity(e).despawn();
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
            let h = def.height.to_num::<f32>() + 0.4;
            let y = field_ref.map(|f| height_at(f, bx, bz)).unwrap_or(0.0);
            commands.spawn((
                DemolishOverlay,
                Mesh3d(meshes.add(Mesh::from(Cuboid::new(
                    def.footprint as f32 * 1.05,
                    h,
                    def.footprint as f32 * 1.05,
                )))),
                MeshMaterial3d(rmats.demolish.clone()),
                Transform::from_xyz(bx, y + h / 2.0, bz),
            ));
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
