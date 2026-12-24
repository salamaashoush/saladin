use bevy::camera::primitives::Aabb;
use bevy::mesh::morph::MeshMorphWeights;
use bevy::prelude::*;
use saladin_sim::{UnitKind, unit_def};

use bevy::camera::visibility::{NoAutoAabb, VisibilitySystems};
use saladin_protocol::{BuildState, Building, GameIndex, Owner, Pos, Tick, Unit};
use std::collections::HashMap;

pub struct DeformationPlugin;

impl Plugin for DeformationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            gate_approach
                .after(super::sync::sync_render)
                .after(super::sync::interpolate)
                .before(super::sync::animate_units),
        );
        app.add_systems(
            PostUpdate,
            (initialize_morphs, animate_gates)
                .chain()
                .after(bevy::asset::AssetEventSystems)
                .after(bevy::mesh::mark_3d_meshes_as_changed_if_their_assets_changed)
                .before(VisibilitySystems::CalculateBounds),
        );
    }
}

#[derive(Default)]
struct GateApproaches {
    tick: Option<u64>,
    sites: Vec<(u64, Vec2)>,
}

fn gate_approach(
    index: Option<Res<GameIndex>>,
    tick: Option<Res<Tick>>,
    mut approaches: Local<GateApproaches>,
    buildings: Query<(&Owner, &Pos, &Building)>,
    owners: Query<&Owner, With<Unit>>,
    mut mounted: Query<(
        &super::sync::RenderRoot,
        &Transform,
        &mut super::mounted::MountedRig,
    )>,
) {
    if mounted.is_empty() {
        approaches.tick = None;
        approaches.sites.clear();
        return;
    }
    let (Some(index), Some(tick)) = (index, tick) else {
        return;
    };
    if approaches.tick != Some(tick.0) || tick.is_changed() || index.is_changed() {
        approaches.tick = Some(tick.0);
        approaches.sites.clear();
        approaches.sites.extend(
            buildings
                .iter()
                .filter(|(_, _, building)| {
                    building.kind == saladin_sim::BuildingKind::Gatehouse
                        && building.state == BuildState::Complete
                })
                .map(|(owner, pos, _)| {
                    (owner.0, Vec2::new(pos.pos.x.to_num(), pos.pos.y.to_num()))
                }),
        );
    }
    for (root, transform, mut rig) in &mut mounted {
        let owner = index
            .0
            .get(&root.0)
            .and_then(|entity| owners.get(*entity).ok());
        let nearby = owner.is_some_and(|owner| {
            approaches.sites.iter().any(|(gate_owner, point)| {
                *gate_owner == owner.0 && transform.translation.xz().distance_squared(*point) < 9.0
            })
        });
        rig.request_gate_clearance(nearby);
    }
}

#[derive(Component, Default)]
struct GateOpenness(f32);

fn initialize_morphs(
    mut commands: Commands,
    meshes: Res<Assets<Mesh>>,
    mut events: MessageReader<AssetEvent<Mesh>>,
    changed: Query<
        (
            Entity,
            &Mesh3d,
            Option<&MeshMorphWeights>,
            Option<&super::sync::BuiltAs>,
            Option<&GateOpenness>,
        ),
        (Changed<Mesh3d>, Without<bevy::mesh::skinning::SkinnedMesh>),
    >,
    mut cache: Local<HashMap<AssetId<Mesh>, Option<MorphInfo>>>,
    mut gates: Local<HashMap<AssetId<Mesh>, Aabb>>,
) {
    // Shared GPU-only meshes can gain their first instance after CPU extraction.
    for event in events.read() {
        match *event {
            AssetEvent::Added { id } | AssetEvent::Modified { id } => {
                if let Some(mesh) = meshes.get(id)
                    && mesh.try_has_morph_targets().is_ok()
                {
                    cache.insert(id, info(mesh));
                    if let Some(bounds) = hinge_bounds(mesh) {
                        gates.insert(id, bounds);
                    } else {
                        gates.remove(&id);
                    }
                }
            }
            AssetEvent::Removed { id } => {
                cache.remove(&id);
                gates.remove(&id);
            }
            _ => {}
        }
    }
    for (entity, mesh, weights, built, opened) in &changed {
        let Some(info) = cache
            .entry(mesh.id())
            .or_insert_with(|| meshes.get(&mesh.0).and_then(info))
        else {
            if weights.is_some() {
                commands
                    .entity(entity)
                    .remove::<(MeshMorphWeights, NoAutoAabb, GateOpenness)>();
            }
            continue;
        };
        let gate = built.is_some_and(|built| built.kind == saladin_sim::BuildingKind::Gatehouse);
        let bounds = if gate {
            *gates.entry(mesh.id()).or_insert_with(|| {
                meshes
                    .get(&mesh.0)
                    .and_then(hinge_bounds)
                    .unwrap_or(info.bounds)
            })
        } else {
            info.bounds
        };
        let mut entity = commands.entity(entity);
        entity.insert((bounds, NoAutoAabb));
        if weights.is_none()
            || matches!(weights,Some(MeshMorphWeights::Value { weights }) if weights.len()!=info.targets)
        {
            entity.insert(MeshMorphWeights::Value {
                weights: vec![0.0; info.targets],
            });
        }
        if gate && opened.is_none() {
            entity.insert(GateOpenness::default());
        }
    }
}

#[derive(Default)]
struct GateTraffic {
    tick: Option<u64>,
    cells: HashMap<(u64, i32, i32), Vec<Vec2>>,
    spare: Vec<Vec<Vec2>>,
}

impl GateTraffic {
    fn clear(&mut self) {
        for (_, mut points) in self.cells.drain() {
            points.clear();
            self.spare.push(points);
        }
    }

    fn insert(&mut self, owner: u64, point: Vec2) {
        let cell = (point / 2.0).floor().as_ivec2();
        self.cells
            .entry((owner, cell.x, cell.y))
            .or_insert_with(|| self.spare.pop().unwrap_or_default())
            .push(point);
    }

    fn nearby(&self, owner: u64, at: Vec2) -> bool {
        let cell = (at / 2.0).floor().as_ivec2();
        (-2..=2).any(|dy| {
            (-2..=2).any(|dx| {
                self.cells
                    .get(&(owner, cell.x + dx, cell.y + dy))
                    .is_some_and(|points| {
                        points.iter().any(|point| point.distance_squared(at) <= 9.0)
                    })
            })
        })
    }
}

fn hinge_bounds(mesh: &Mesh) -> Option<Aabb> {
    let positions = mesh
        .try_attribute(Mesh::ATTRIBUTE_POSITION)
        .ok()?
        .as_float3()?;
    let targets = mesh.try_morph_targets().ok()?;
    if targets.len() != positions.len() * 2 {
        return None;
    }
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = Vec3::splat(f32::NEG_INFINITY);
    for (i, position) in positions.iter().enumerate() {
        let base = Vec3::from_array(*position);
        let quarter = base + targets[i].position;
        let centre = base + targets[positions.len() + i].position * 0.5;
        let cosine = base - centre;
        let sine = quarter - centre;
        low = low.min(base).min(quarter);
        high = high.max(base).max(quarter);
        for axis in 0..3 {
            let angle = sine[axis]
                .atan2(cosine[axis])
                .rem_euclid(std::f32::consts::PI);
            if angle <= std::f32::consts::FRAC_PI_2 {
                let value = centre[axis] + cosine[axis] * angle.cos() + sine[axis] * angle.sin();
                low[axis] = low[axis].min(value);
                high[axis] = high[axis].max(value);
            }
        }
    }
    Some(Aabb::from_min_max(
        low - Vec3::splat(0.00002),
        high + Vec3::splat(0.00002),
    ))
}

// Signed weights reconstruct rigid rotation from quarter- and half-turn poses.
fn hinge_weights(open: f32) -> [f32; 2] {
    let angle = open.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    [angle.sin(), (1.0 - angle.cos() - angle.sin()) * 0.5]
}

fn animate_gates(
    time: Res<Time>,
    tick: Option<Res<Tick>>,
    index: Option<Res<GameIndex>>,
    units: Query<(&Owner, &Pos, &Unit)>,
    buildings: Query<(&Owner, &Building)>,
    mut gates: Query<(
        &super::sync::RenderRoot,
        &Transform,
        &mut MeshMorphWeights,
        &mut GateOpenness,
    )>,
    mut traffic: Local<GateTraffic>,
) {
    if gates.is_empty() {
        traffic.tick = None;
        traffic.clear();
        return;
    }
    let (Some(tick), Some(index)) = (tick, index) else {
        return;
    };
    if traffic.tick != Some(tick.0) || tick.is_changed() || index.is_changed() {
        traffic.tick = Some(tick.0);
        traffic.clear();
        for (owner, pos, unit) in &units {
            if unit.hp <= 0 || unit.garrisoned_in != 0 || unit_def(unit.kind).afloat() {
                continue;
            }
            let point = Vec2::new(pos.pos.x.to_num(), pos.pos.y.to_num());
            traffic.insert(owner.0, point);
        }
    }
    for (root, transform, mut weights, mut opened) in &mut gates {
        let Some(entity) = index.0.get(&root.0) else {
            continue;
        };
        let Ok((owner, building)) = buildings.get(*entity) else {
            continue;
        };
        let want = building.state == BuildState::Complete
            && traffic.nearby(owner.0, transform.translation.xz());
        let speed = if want { 3.2 } else { 1.4 };
        opened.0 += ((if want { 1.0 } else { 0.0 }) - opened.0)
            .clamp(-time.delta_secs() * speed, time.delta_secs() * speed);
        apply(&mut weights, &hinge_weights(opened.0), 1.0);
    }
}

#[derive(Clone)]
pub struct MorphInfo {
    pub targets: usize,
    pub bounds: Aabb,
}

pub fn info(mesh: &Mesh) -> Option<MorphInfo> {
    let morphs = mesh.try_morph_targets().ok()?;
    let positions = mesh
        .try_attribute(Mesh::ATTRIBUTE_POSITION)
        .ok()?
        .as_float3()?;
    if positions.is_empty() || morphs.is_empty() || morphs.len() % positions.len() != 0 {
        return None;
    }
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = Vec3::splat(f32::NEG_INFINITY);
    for (index, base) in positions.iter().enumerate() {
        let base = Vec3::from_array(*base);
        low = low.min(base);
        high = high.max(base);
        for delta in morphs.iter().skip(index).step_by(positions.len()) {
            low = low.min(base + delta.position);
            high = high.max(base + delta.position);
        }
    }
    Some(MorphInfo {
        targets: morphs.len() / positions.len(),
        bounds: Aabb::from_min_max(low, high),
    })
}

#[derive(Component, Default)]
pub struct DeformState {
    motion: f32,
    last_cd: i32,
    changed_at: f32,
    period: i32,
}

impl DeformState {
    pub fn boat(
        &mut self,
        time: f32,
        phase: f32,
        moving: bool,
        harvest: bool,
        ease: f32,
    ) -> [f32; 6] {
        self.motion += ((if moving { 1.0 } else { 0.0 }) - self.motion) * ease;
        let cycle = (time * 0.7 + phase).rem_euclid(1.0) * 4.0;
        let stage = cycle.floor() as usize;
        let blend = cycle.fract();
        let blend = blend * blend * (3.0 - 2.0 * blend);
        let mut weights = [0.0; 6];
        weights[stage] = (1.0 - blend) * self.motion;
        weights[(stage + 1) % 4] = blend * self.motion;
        weights[4] = 0.25 + self.motion * 0.5 + (time * 1.1 + phase).sin() * 0.1;
        weights[5] = if harvest {
            (0.55 + (time * 1.6 + phase).sin() * 0.45) * (1.0 - self.motion)
        } else {
            0.0
        };
        weights
    }

    pub fn attack_progress(&mut self, kind: UnitKind, cooldown: i32, time: f32) -> f32 {
        if cooldown != self.last_cd {
            if cooldown > self.last_cd {
                self.period = cooldown;
            }
            self.last_cd = cooldown;
            self.changed_at = time;
        }
        let period = self.period.max(unit_def(kind).attack_ticks).max(1) as f32;
        let left = (cooldown as f32
            - (time - self.changed_at) / saladin_sim::COMBAT_DT.to_num::<f32>())
        .max(0.0);
        (1.0 - left / period).clamp(0.0, 1.0)
    }
}

#[derive(Component, Default)]
pub struct MechanicalRig {
    last_position: Option<Vec3>,
    wheel: f32,
    cycle: DeformState,
}

pub struct MechanicalPose {
    pub wheel: f32,
    pub angle: f32,
    pub weights: [f32; 2],
    pub fallback_ram: f32,
}

impl MechanicalRig {
    pub fn advance(
        &mut self,
        kind: UnitKind,
        cooldown: i32,
        combat: bool,
        time: f32,
        root: Transform,
    ) -> MechanicalPose {
        let radius = if kind == UnitKind::Ram { 0.185 } else { 0.17 };
        if let Some(last) = self.last_position {
            let delta = root.translation - last;
            if delta.length_squared() < 4.0 {
                self.wheel += delta.dot(root.rotation * Vec3::Z) / radius;
            }
        }
        self.last_position = Some(root.translation);
        let phase = self.cycle.attack_progress(kind, cooldown, time);
        let stroke = if combat {
            (1.0 - phase / 0.18).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let drawn = if combat {
            ((phase - 0.18) / 0.67).clamp(0.0, 1.0)
        } else {
            0.0
        };
        MechanicalPose {
            wheel: self.wheel,
            angle: if combat {
                0.9 - ((phase - 0.08) / 0.7).clamp(0.0, 1.0) * 1.55
            } else {
                -0.65
            },
            weights: if kind == UnitKind::Ram {
                [drawn, stroke]
            } else {
                [if phase < 0.55 && combat { 1.0 } else { 0.0 }, 0.0]
            },
            fallback_ram: stroke * 0.16 - drawn * 0.15,
        }
    }
}

pub fn apply(weights: &mut MeshMorphWeights, target: &[f32], ease: f32) {
    if let MeshMorphWeights::Value { weights } = weights {
        for (current, target) in weights.iter_mut().zip(target) {
            *current += (*target - *current) * ease;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{PrimitiveTopology, morph::MorphAttributes};

    #[test]
    fn restored_tick_refreshes_friendly_gate_traffic_even_when_its_number_matches() {
        use super::super::sync::{BuiltAs, RenderRoot};
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            DeformationPlugin,
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(50),
        ))
        .insert_resource(Tick(5))
        .init_resource::<GameIndex>();
        let mut mesh = Mesh::from(Cuboid::new(1.0, 2.0, 0.2));
        mesh.set_morph_targets(vec![
            MorphAttributes::new(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
            mesh.count_vertices() * 2
        ]);
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        let kind = saladin_sim::BuildingKind::Gatehouse;
        let gate = app
            .world_mut()
            .spawn((
                Owner(7),
                Building::new(
                    kind,
                    500,
                    saladin_sim::V2::new(saladin_sim::ZERO, saladin_sim::ZERO),
                ),
            ))
            .id();
        app.world_mut()
            .resource_mut::<GameIndex>()
            .0
            .insert(100, gate);
        let root = app
            .world_mut()
            .spawn((
                RenderRoot(100),
                BuiltAs { kind },
                Mesh3d(mesh),
                Transform::IDENTITY,
            ))
            .id();
        let point = saladin_sim::V2::new(saladin_sim::Fx::from_num(1), saladin_sim::ZERO);
        let unit = app
            .world_mut()
            .spawn((
                Owner(7),
                Pos {
                    pos: point,
                    facing: saladin_sim::ZERO,
                },
                Unit::new(UnitKind::Peasant, point),
            ))
            .id();
        for _ in 0..10 {
            app.update();
        }
        assert!(app.world().get::<GateOpenness>(root).unwrap().0 > 0.99);
        app.world_mut().entity_mut(unit).insert(Owner(8));
        app.world_mut().insert_resource(Tick(5));
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(app.world().get::<GateOpenness>(root).unwrap().0, 0.0);
        let mesh = app.world().get::<Mesh3d>(root).unwrap().0.clone();
        app.world_mut().despawn(root);
        app.world_mut().entity_mut(unit).insert(Owner(7));
        app.world_mut().insert_resource(Tick(5));
        app.update();
        app.update();
        let replacement = app
            .world_mut()
            .spawn((
                RenderRoot(100),
                BuiltAs { kind },
                Mesh3d(mesh),
                Transform::IDENTITY,
            ))
            .id();
        for _ in 0..10 {
            app.update();
        }
        assert!(app.world().get::<GateOpenness>(replacement).unwrap().0 > 0.99);
    }

    #[test]
    fn shared_gpu_only_morphs_keep_metadata_before_the_first_instance() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            DeformationPlugin,
        ));
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]],
        );
        mesh.set_morph_targets(vec![
            MorphAttributes::new(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO),
            MorphAttributes::new(Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO, Vec3::ZERO),
        ]);
        let handle = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        app.update();
        let gpu_data = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .get_mut(&handle)
            .unwrap()
            .take_gpu_data()
            .unwrap();
        assert!(
            app.world()
                .resource::<Assets<Mesh>>()
                .get(&handle)
                .unwrap()
                .try_attribute(Mesh::ATTRIBUTE_POSITION)
                .is_err()
        );
        let first = app.world_mut().spawn(Mesh3d(handle.clone())).id();
        app.update();
        let second = app.world_mut().spawn(Mesh3d(handle)).id();
        app.update();
        for entity in [first, second] {
            assert!(
                matches!(app.world().get::<MeshMorphWeights>(entity),Some(MeshMorphWeights::Value { weights }) if weights==&vec![0.0])
            );
            assert_eq!(
                Vec3::from(app.world().get::<Aabb>(entity).unwrap().max()).x,
                4.0
            );
        }
        assert_eq!(gpu_data.count_vertices(), 2);
    }

    #[test]
    fn gate_traffic_keeps_all_nearby_points_and_crosses_cell_edges() {
        let mut traffic = GateTraffic::default();
        traffic.insert(7, Vec2::new(4.1, 0.0));
        assert!(traffic.nearby(7, Vec2::new(1.6, 0.0)));
        assert!(!traffic.nearby(8, Vec2::new(1.6, 0.0)));
        traffic.clear();
        traffic.insert(7, Vec2::new(2.1, 0.0));
        traffic.insert(7, Vec2::new(3.9, 1.9));
        assert!(traffic.nearby(7, Vec2::ZERO));
        traffic.clear();
        assert!(!traffic.nearby(7, Vec2::ZERO));
    }

    #[test]
    fn gate_hinges_keep_rigid_lengths_and_bounds_cover_the_entire_sweep() {
        let base = Vec3::new(0.5, 1.0, 0.06);
        let pivot = Vec3::new(-0.52, 0.0, 0.0);
        let quarter = pivot + Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * (base - pivot);
        let half = pivot + Quat::from_rotation_y(std::f32::consts::PI) * (base - pivot);
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![base.to_array()]);
        mesh.set_morph_targets(vec![
            MorphAttributes::new(quarter - base, Vec3::ZERO, Vec3::ZERO),
            MorphAttributes::new(half - base, Vec3::ZERO, Vec3::ZERO),
        ]);
        let bounds = hinge_bounds(&mesh).unwrap();
        for i in 0..=360 {
            let open = i as f32 / 360.0;
            let weights = hinge_weights(open);
            let point = base + (quarter - base) * weights[0] + (half - base) * weights[1];
            let expected =
                pivot + Quat::from_rotation_y(open * std::f32::consts::FRAC_PI_2) * (base - pivot);
            assert!(point.distance(expected) < 1e-5);
            assert!((point.distance(pivot) - base.distance(pivot)).abs() < 1e-5);
            assert!(point.cmpge(Vec3::from(bounds.min())).all());
            assert!(point.cmple(Vec3::from(bounds.max())).all());
        }
    }

    #[test]
    fn morph_setup_survives_bevys_bounds_calculation_and_static_mesh_replacement() {
        use bevy::camera::visibility::calculate_bounds;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            DeformationPlugin,
        ))
        .add_systems(
            PostUpdate,
            calculate_bounds.in_set(VisibilitySystems::CalculateBounds),
        );
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]],
        );
        mesh.set_morph_targets(vec![
            MorphAttributes::new(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO),
            MorphAttributes::new(Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO, Vec3::ZERO),
        ]);
        let morph = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        let static_mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::new(1.0, 1.0, 1.0));
        let entity = app.world_mut().spawn(Mesh3d(morph)).id();
        app.update();
        app.update();
        assert!(app.world().get::<NoAutoAabb>(entity).is_some());
        assert_eq!(
            Vec3::from(app.world().get::<Aabb>(entity).unwrap().max()).x,
            4.0
        );
        assert!(
            matches!(app.world().get::<MeshMorphWeights>(entity),Some(MeshMorphWeights::Value { weights }) if weights==&vec![0.0])
        );
        app.world_mut()
            .entity_mut(entity)
            .insert(Mesh3d(static_mesh));
        app.update();
        assert!(app.world().get::<MeshMorphWeights>(entity).is_none());
        assert!(app.world().get::<NoAutoAabb>(entity).is_none());
        assert_eq!(
            Vec3::from(app.world().get::<Aabb>(entity).unwrap().max()),
            Vec3::splat(0.5)
        );
    }

    #[test]
    fn morph_bounds_include_every_extreme_and_do_not_move_the_basis() {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]],
        );
        mesh.set_morph_targets(vec![
            MorphAttributes::new(Vec3::new(-2.0, 0.0, 0.0), Vec3::ZERO, Vec3::ZERO),
            MorphAttributes::new(Vec3::new(0.0, 3.0, 0.0), Vec3::ZERO, Vec3::ZERO),
            MorphAttributes::new(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO, Vec3::ZERO),
            MorphAttributes::new(Vec3::new(4.0, 0.0, 0.0), Vec3::ZERO, Vec3::ZERO),
        ]);
        let result = info(&mesh).unwrap();
        assert_eq!(result.targets, 2);
        assert_eq!(Vec3::from(result.bounds.min()), Vec3::new(-2.0, 0.0, -4.0));
        assert_eq!(Vec3::from(result.bounds.max()), Vec3::new(5.0, 4.0, 1.0));
        assert_eq!(
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap()[0],
            [0.0; 3]
        );
    }

    #[test]
    fn engine_wheels_follow_distance_and_firing_follows_the_real_cooldown() {
        let mut rig = MechanicalRig::default();
        let first = rig.advance(UnitKind::Ram, 0, false, 0.0, Transform::IDENTITY);
        let moved = rig.advance(
            UnitKind::Ram,
            0,
            false,
            0.1,
            Transform::from_xyz(0.0, 0.0, 0.185),
        );
        let stopped = rig.advance(
            UnitKind::Ram,
            0,
            false,
            4.0,
            Transform::from_xyz(0.0, 0.0, 0.185),
        );
        assert_eq!(first.wheel, 0.0);
        assert!((moved.wheel - 1.0).abs() < 1e-5);
        assert_eq!(moved.wheel, stopped.wheel);
        let cooldown = unit_def(UnitKind::Ram).attack_ticks;
        let fired = rig.advance(UnitKind::Ram, cooldown, true, 4.0, Transform::IDENTITY);
        assert_eq!(fired.weights, [0.0, 1.0]);
        let drawn = rig.advance(UnitKind::Ram, 1, true, 8.0, Transform::IDENTITY);
        assert_eq!(drawn.weights[1], 0.0);
        assert!(drawn.weights[0] > 0.8);
        let idle = rig.advance(UnitKind::Ram, 0, false, 10.0, Transform::IDENTITY);
        assert_eq!(idle.weights, [0.0, 0.0]);
    }

    #[test]
    fn rowing_blends_continuously_and_stops_without_changing_the_sail() {
        let mut state = DeformState::default();
        for frame in 0..200 {
            let weights = state.boat(frame as f32 * 0.01, 0.0, true, false, 1.0);
            assert!((weights[..4].iter().sum::<f32>() - 1.0).abs() < 1e-6);
            assert!(weights.iter().all(|w| (0.0..=1.0).contains(w)));
        }
        for _ in 0..80 {
            state.boat(2.0, 0.0, false, true, 0.2);
        }
        let weights = state.boat(2.0, 0.0, false, true, 0.2);
        assert!(weights[..4].iter().sum::<f32>() < 1e-6);
        assert!(weights[4] > 0.0);
        assert!(weights[5] > 0.0);
    }
}
