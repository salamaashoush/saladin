use super::models::baked::{self, NamedMeshPart};
use super::models::props::{FOOD_BOAR_CARCASS, FOOD_DEER_CARCASS};
use super::sync::{Lerp, OccupiedTiles, RenderAssets, RenderMaterials};
use crate::terrain::{HeightField, bed_height_at as height_at};
use bevy::camera::primitives::MeshAabb;
use bevy::math::Affine3A;
use bevy::mesh::Meshable;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use saladin_protocol::{Unit, WorldConfig};
use saladin_sim::{
    Fx, GatherState, ResourceType, V2, WORLD_SIZE, clear_straight_line, is_passable, tile_key,
};

const JOINT_NAMES: [&str; 12] = [
    "Body", "Neck", "Head", "Tail", "UpperFL", "LowerFL", "UpperFR", "LowerFR", "UpperBL",
    "LowerBL", "UpperBR", "LowerBR",
];
const ROAM_RADIUS: f32 = 1.15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimalSpecies {
    Deer,
    Boar,
}

impl AnimalSpecies {
    fn index(self) -> usize {
        usize::from(self == Self::Boar)
    }
    fn stride(self) -> f32 {
        if self == Self::Deer { 0.56 } else { 0.38 }
    }
}

#[derive(Component)]
pub struct AnimalNode {
    pub id: u64,
    pub species: AnimalSpecies,
    pub anchor: Vec3,
    pub remaining: i32,
    pub full: i32,
    pub carcass: bool,
    waypoint: Vec3,
    pause: f32,
    pub(crate) phase: f32,
    pub(crate) gait: f32,
    pub(crate) feeding: f32,
    rng: u32,
    attached: bool,
    corpse_attached: bool,
}

impl AnimalNode {
    pub fn new(id: u64, species: AnimalSpecies, anchor: Vec3, remaining: i32, cap: i32) -> Self {
        let full = cap.max(remaining);
        Self {
            id,
            species,
            anchor,
            remaining,
            full,
            carcass: remaining < full,
            waypoint: anchor,
            pause: 0.5 + (id % 31) as f32 * 0.1,
            phase: (id % 101) as f32 * 0.061,
            gait: 0.0,
            feeding: 0.0,
            rng: (id as u32).wrapping_mul(747796405) | 1,
            attached: false,
            corpse_attached: false,
        }
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / 16_777_215.0
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    pub(crate) min: Vec3,
    pub(crate) max: Vec3,
}

impl Bounds {
    pub(crate) fn mesh(mesh: &Mesh) -> Option<Self> {
        let points = match mesh.try_attribute(Mesh::ATTRIBUTE_POSITION) {
            Ok(values) => values.as_float3()?,
            Err(_) => {
                let cached = mesh.compute_aabb()?;
                let bounds = Self { min: Vec3::from(cached.min()), max: Vec3::from(cached.max()) };
                return (bounds.min.is_finite() && bounds.max.is_finite()).then_some(bounds);
            }
        };
        let mut bounds = Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        };
        for point in points {
            let point = Vec3::from_array(*point);
            if !point.is_finite() {
                return None;
            }
            bounds.min = bounds.min.min(point);
            bounds.max = bounds.max.max(point);
        }
        (!points.is_empty()).then_some(bounds)
    }

    pub(crate) fn transformed(self, transform: Affine3A) -> Self {
        let center = (self.min + self.max) * 0.5;
        let half = (self.max - self.min) * 0.5;
        let matrix = transform.matrix3;
        let extent = Vec3::from(matrix.x_axis.abs()) * half.x
            + Vec3::from(matrix.y_axis.abs()) * half.y
            + Vec3::from(matrix.z_axis.abs()) * half.z;
        let center = transform.transform_point3(center);
        Self {
            min: center - extent,
            max: center + extent,
        }
    }

    pub(crate) fn intersection(self, ray: Ray3d) -> Option<f32> {
        let direction = ray.direction.as_vec3();
        let (mut enter, mut leave) = (0.0_f32, f32::INFINITY);
        for axis in 0..3 {
            if direction[axis].abs() < 1e-6 {
                if ray.origin[axis] < self.min[axis] || ray.origin[axis] > self.max[axis] {
                    return None;
                }
                continue;
            }
            let a = (self.min[axis] - ray.origin[axis]) / direction[axis];
            let b = (self.max[axis] - ray.origin[axis]) / direction[axis];
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
            if leave < enter {
                return None;
            }
        }
        Some(enter)
    }
}

struct PartAsset {
    mesh: Handle<Mesh>,
    pivot: Vec3,
    bounds: Bounds,
}
struct AnimalRig {
    parts: Vec<PartAsset>,
    feet: [Vec3; 4],
    carcass: Handle<Mesh>,
    dead_bounds: Bounds,
}

#[derive(Resource)]
pub struct AnimalAssets {
    rigs: [AnimalRig; 2],
    material: Handle<StandardMaterial>,
}

#[derive(Clone)]
struct AnimalVisual {
    parts: [Bounds; 12],
    count: usize,
}

#[derive(Resource, Default)]
pub struct AnimalVisuals {
    nodes: HashMap<u64, AnimalVisual>,
}

impl AnimalVisuals {
    pub fn contains(&self, id: u64) -> bool {
        self.nodes.contains_key(&id)
    }
}

pub fn pick_animal(
    cursor: Vec2,
    camera: &Camera,
    transform: &GlobalTransform,
    visuals: &AnimalVisuals,
) -> Option<u64> {
    let ray = camera.viewport_to_world(transform, cursor).ok()?;
    visuals
        .nodes
        .iter()
        .filter_map(|(&id, visual)| {
            visual.parts[..visual.count]
                .iter()
                .filter_map(|bounds| bounds.intersection(ray))
                .min_by(f32::total_cmp)
                .map(|distance| (distance, id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map(|(_, id)| id)
}

fn fallback_parts(species: AnimalSpecies) -> Vec<NamedMeshPart> {
    let boar = species == AnimalSpecies::Boar;
    let mut pivots = [Vec3::ZERO; 12];
    pivots[1] = Vec3::new(0.0, if boar { 0.4 } else { 0.54 }, 0.27);
    pivots[2] = Vec3::new(
        0.0,
        if boar { 0.37 } else { 0.87 },
        if boar { 0.4 } else { 0.38 },
    );
    pivots[3] = Vec3::new(0.0, if boar { 0.36 } else { 0.56 }, -0.35);
    let mut feet = [Vec3::ZERO; 4];
    for leg in 0..4 {
        let side = if leg % 2 == 0 { -1.0 } else { 1.0 };
        let front = leg < 2;
        pivots[4 + leg * 2] = if boar {
            Vec3::new(
                side * 0.14,
                if front { 0.35 } else { 0.32 },
                if front { 0.21 } else { -0.27 },
            )
        } else {
            Vec3::new(side * 0.112, 0.515, if front { 0.215 } else { -0.255 })
        };
        pivots[5 + leg * 2] = Vec3::new(
            side * if boar { 0.145 } else { 0.115 },
            if boar { 0.165 } else { 0.285 },
            if front {
                if boar { 0.24 } else { 0.165 }
            } else {
                if boar { -0.19 } else { -0.17 }
            },
        );
        feet[leg] = Vec3::new(
            side * if boar { 0.15 } else { 0.12 },
            0.025,
            if front { 0.23 } else { -0.29 },
        );
    }
    JOINT_NAMES
        .iter()
        .enumerate()
        .map(|(i, &name)| {
            let (scale, center, rotation) = match i {
                0 => (
                    Vec3::new(if boar { 0.2 } else { 0.15 }, 0.18, 0.35),
                    Vec3::new(0.0, if boar { 0.38 } else { 0.49 }, -0.025),
                    Quat::IDENTITY,
                ),
                1 => {
                    let d = pivots[2] - pivots[1];
                    (
                        Vec3::new(0.055, d.length() * 0.65, 0.055),
                        d * 0.5,
                        Quat::from_rotation_arc(Vec3::Y, d.normalize()),
                    )
                }
                2 => (
                    Vec3::new(if boar { 0.08 } else { 0.05 }, 0.06, 0.13),
                    Vec3::new(0.0, -0.015, 0.08),
                    Quat::IDENTITY,
                ),
                3 => (
                    Vec3::new(0.025, 0.03, 0.075),
                    Vec3::new(0.0, 0.0, -0.035),
                    Quat::IDENTITY,
                ),
                _ => {
                    let leg = (i - 4) / 2;
                    let end = if i % 2 == 0 { pivots[i + 1] } else { feet[leg] };
                    let d = end - pivots[i];
                    (
                        Vec3::new(0.025, d.length() * 0.6, 0.025),
                        d * 0.5,
                        Quat::from_rotation_arc(Vec3::Y, d.normalize()),
                    )
                }
            };
            let mut mesh = Sphere::new(1.0).mesh().uv(10, 6).transformed_by(
                Transform::from_translation(center)
                    .with_rotation(rotation)
                    .with_scale(scale),
            );
            let color = if boar {
                [0.16, 0.12, 0.09, 1.0]
            } else {
                [0.31, 0.19, 0.085, 1.0]
            };
            let count = mesh.count_vertices();
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![color; count]);
            NamedMeshPart {
                name: name.to_owned(),
                pivot: pivots[i],
                mesh,
                launch: None,
            }
        })
        .collect()
}

fn rig(species: AnimalSpecies, meshes: &mut Assets<Mesh>, corpse: Handle<Mesh>) -> AnimalRig {
    let name = if species == AnimalSpecies::Deer {
        "animal_deer"
    } else {
        "animal_boar"
    };
    let loaded = baked::animal_parts(name).filter(|parts| {
        JOINT_NAMES
            .iter()
            .all(|name| parts.iter().filter(|p| p.name == *name).count() == 1)
            && parts.iter().all(|p| Bounds::mesh(&p.mesh).is_some())
    });
    let mut raw = loaded.unwrap_or_else(|| fallback_parts(species));
    raw.sort_by_key(|p| {
        JOINT_NAMES
            .iter()
            .position(|name| *name == p.name)
            .unwrap_or(usize::MAX)
    });
    raw.truncate(12);
    let feet = std::array::from_fn(|leg| {
        let part = &raw[5 + leg * 2];
        let bounds = Bounds::mesh(&part.mesh).unwrap();
        let points = part
            .mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let mut foot = Vec3::ZERO;
        let mut count = 0.0;
        for point in points {
            if point[1] <= bounds.min.y + 0.003 {
                foot += Vec3::from_array(*point);
                count += 1.0;
            }
        }
        part.pivot + foot / count
    });
    let dead_bounds = meshes
        .get(&corpse)
        .and_then(Bounds::mesh)
        .unwrap_or(Bounds {
            min: Vec3::new(-0.65, 0.0, -0.6),
            max: Vec3::new(0.65, 0.3, 0.7),
        });
    let parts = raw
        .into_iter()
        .map(|part| {
            let bounds = Bounds::mesh(&part.mesh).unwrap();
            PartAsset {
                pivot: part.pivot,
                bounds,
                mesh: meshes.add(part.mesh),
            }
        })
        .collect();
    AnimalRig {
        parts,
        feet,
        carcass: corpse,
        dead_bounds,
    }
}

pub fn init_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    render: Res<RenderAssets>,
    materials: Res<RenderMaterials>,
) {
    let food = &render.nodes[&ResourceType::Food];
    commands.insert_resource(AnimalAssets {
        rigs: [
            rig(
                AnimalSpecies::Deer,
                &mut meshes,
                food[FOOD_DEER_CARCASS].clone(),
            ),
            rig(
                AnimalSpecies::Boar,
                &mut meshes,
                food[FOOD_BOAR_CARCASS].clone(),
            ),
        ],
        material: materials.node[&ResourceType::Food].clone(),
    });
}

#[derive(Component)]
pub struct AnimalPart(usize);

impl AnimalPart {
    pub fn name(&self) -> &'static str {
        JOINT_NAMES[self.0]
    }
}

fn walkable(seed: u64, occupied: &OccupiedTiles, x: f32, z: f32) -> bool {
    let radius = 0.45;
    for tz in (z - radius).floor() as i32..=(z + radius).floor() as i32 {
        for tx in (x - radius).floor() as i32..=(x + radius).floor() as i32 {
            let nearest = Vec2::new(
                x.clamp(tx as f32, tx as f32 + 1.0),
                z.clamp(tz as f32, tz as f32 + 1.0),
            );
            if nearest.distance_squared(Vec2::new(x, z)) < radius * radius
                && (tx < 0
                    || tz < 0
                    || tx >= WORLD_SIZE
                    || tz >= WORLD_SIZE
                    || !is_passable(seed, tx, tz)
                    || occupied.0.contains(&tile_key(tx, tz)))
            {
                return false;
            }
        }
    }
    true
}

fn clear_route(seed: u64, occupied: &OccupiedTiles, from: Vec3, to: Vec3) -> bool {
    let distance = Vec2::new(to.x - from.x, to.z - from.z).length();
    let steps = (distance / 0.1).ceil().max(1.0) as usize;
    (0..=steps).all(|i| {
        let p = from.lerp(to, i as f32 / steps as f32);
        walkable(seed, occupied, p.x, p.z)
    }) && clear_straight_line(
        &|x, y| is_passable(seed, x, y) && !occupied.0.contains(&tile_key(x, y)),
        V2::new(Fx::from_num(from.x), Fx::from_num(from.z)),
        V2::new(Fx::from_num(to.x), Fx::from_num(to.z)),
    )
}

fn safe_position(seed: u64, occupied: &OccupiedTiles, anchor: Vec3, current: Vec3) -> Option<Vec3> {
    if walkable(seed, occupied, current.x, current.z) {
        return Some(current);
    }
    let nearby = (-4..=4).flat_map(|z| {
        (-4..=4).map(move |x| anchor + Vec3::new(x as f32 * 0.25, 0.0, z as f32 * 0.25))
    });
    let centers = (-1..=1).flat_map(|z| {
        (-1..=1).map(move |x| {
            Vec3::new(
                anchor.x.floor() + x as f32 + 0.5,
                anchor.y,
                anchor.z.floor() + z as f32 + 0.5,
            )
        })
    });
    nearby
        .chain(centers)
        .filter(|p| {
            p.xz().distance_squared(anchor.xz()) <= ROAM_RADIUS * ROAM_RADIUS
                && walkable(seed, occupied, p.x, p.z)
        })
        .min_by(|a, b| {
            a.distance_squared(current)
                .total_cmp(&b.distance_squared(current))
        })
}

fn limb_pose(hip: Vec3, knee: Vec3, foot: Vec3, goal: Vec3, front: bool) -> (Transform, Transform) {
    let upper = knee - hip;
    let lower = foot - knee;
    let target = goal - hip;
    let l1 = upper.yz().length();
    let l2 = lower.yz().length();
    let distance = target
        .yz()
        .length()
        .clamp((l1 - l2).abs() + 1e-5, l1 + l2 - 1e-5);
    let direction = (-target.z).atan2(-target.y);
    let bend = if front { 1.0 } else { -1.0 };
    let upper_angle = direction
        + bend
            * ((l1 * l1 + distance * distance - l2 * l2) / (2.0 * l1 * distance))
                .clamp(-1.0, 1.0)
                .acos();
    let lower_angle = direction
        - bend
            * ((l2 * l2 + distance * distance - l1 * l1) / (2.0 * l2 * distance))
                .clamp(-1.0, 1.0)
                .acos();
    let upper_rotation = Quat::from_rotation_x(upper_angle - (-upper.z).atan2(-upper.y));
    let lower_rotation = Quat::from_rotation_x(lower_angle - (-lower.z).atan2(-lower.y));
    (
        Transform::from_translation(hip).with_rotation(upper_rotation),
        Transform::from_translation(hip + upper_rotation * upper).with_rotation(lower_rotation),
    )
}

fn poses(
    rig: &AnimalRig,
    animal: &AnimalNode,
    root: Transform,
    field: &HeightField,
    time: f32,
    collision: (u64, &OccupiedTiles),
) -> [Transform; 12] {
    let mut poses = std::array::from_fn(|i| Transform::from_translation(rig.parts[i].pivot));
    let breathe = (time * 1.4 + animal.id as f32).sin() * 0.003;
    poses[0].translation.y += breathe;
    let neck_angle = animal.feeding
        * if animal.species == AnimalSpecies::Deer {
            1.9
        } else {
            0.38
        };
    let head_angle = animal.feeding
        * if animal.species == AnimalSpecies::Deer {
            -0.12
        } else {
            0.55
        };
    let neck = Quat::from_rotation_x(neck_angle);
    poses[1].translation.y += breathe;
    poses[1].rotation = neck;
    poses[2].translation = poses[1].translation + neck * (rig.parts[2].pivot - rig.parts[1].pivot);
    poses[2].rotation =
        neck * Quat::from_rotation_x(head_angle + animal.feeding * (time * 3.0).sin() * 0.035);
    poses[3].translation.y += breathe;
    poses[3].rotation = Quat::from_rotation_y((time * 1.2 + animal.id as f32).sin() * 0.16);
    for leg in 0..4 {
        let phase = (animal.phase
            + [
                0.0,
                std::f32::consts::PI,
                std::f32::consts::PI * 1.5,
                std::f32::consts::FRAC_PI_2,
            ][leg])
            .rem_euclid(std::f32::consts::TAU)
            / std::f32::consts::TAU;
        let (travel, lift) = if phase < 0.64 {
            (0.5 - phase / 0.64, 0.0)
        } else {
            let t = (phase - 0.64) / 0.36;
            (
                -0.5 + t * t * (3.0 - 2.0 * t),
                (t * std::f32::consts::PI).sin() * 0.065,
            )
        };
        let mut goal = rig.feet[leg];
        goal.z += travel * animal.species.stride() * 0.64 * animal.gait;
        let mut world = root.transform_point(goal);
        let (tx, tz) = (world.x.floor() as i32, world.z.floor() as i32);
        if !is_passable(collision.0, tx, tz) || collision.1.0.contains(&tile_key(tx, tz)) {
            goal = rig.feet[leg];
            world = root.transform_point(goal);
        }
        goal.y = (height_at(field, world.x, world.z) - root.translation.y) / root.scale.y
            + lift * animal.gait;
        let hip = rig.parts[4 + leg * 2].pivot + Vec3::Y * breathe;
        let (upper, lower) = limb_pose(
            hip,
            rig.parts[5 + leg * 2].pivot + Vec3::Y * breathe,
            rig.feet[leg] + Vec3::Y * breathe,
            goal,
            leg < 2,
        );
        poses[4 + leg * 2] = upper;
        poses[5 + leg * 2] = lower;
    }
    poses
}

pub fn animate_animals(
    mut commands: Commands,
    time: Res<Time>,
    cfg: Res<WorldConfig>,
    field: Res<HeightField>,
    occupied: Res<OccupiedTiles>,
    assets: Res<AnimalAssets>,
    mut visuals: ResMut<AnimalVisuals>,
    mut hunters: Local<HashSet<u64>>,
    workers: Query<&Unit>,
    mut roots: Query<
        (
            Entity,
            &mut AnimalNode,
            &mut Lerp,
            &mut Transform,
            &mut Visibility,
            Option<&Children>,
        ),
        Without<AnimalPart>,
    >,
    mut parts: Query<(&AnimalPart, &mut Transform, &mut Visibility), Without<AnimalNode>>,
) {
    let dt = time.delta_secs().min(0.1);
    hunters.clear();
    if !roots.is_empty() {
        hunters.extend(
            workers
                .iter()
                .filter(|u| {
                    u.garrisoned_in == 0
                        && u.target_node != 0
                        && matches!(
                            u.gather_state,
                            GatherState::ToResource | GatherState::Harvesting
                        )
                })
                .map(|u| u.target_node),
        );
    }
    visuals.nodes.clear();
    for (entity, mut animal, mut lerp, mut transform, mut visibility, children) in &mut roots {
        let rig = &assets.rigs[animal.species.index()];
        lerp.hop = false;
        lerp.turn = false;
        let Some(safe) = safe_position(cfg.seed, &occupied, animal.anchor, transform.translation)
        else {
            *visibility = Visibility::Hidden;
            let bounds = rig.dead_bounds.transformed(transform.compute_affine());
            visuals.nodes.insert(
                animal.id,
                AnimalVisual {
                    parts: [bounds; 12],
                    count: 0,
                },
            );
            continue;
        };
        *visibility = Visibility::Inherited;
        if safe != transform.translation {
            transform.translation = Vec3::new(safe.x, height_at(&field, safe.x, safe.z), safe.z);
            animal.waypoint = transform.translation;
        }
        if animal.remaining < animal.full {
            animal.carcass = true;
        }
        if animal.carcass {
            if !animal.corpse_attached {
                let at = safe_position(cfg.seed, &occupied, animal.anchor, animal.anchor)
                    .unwrap_or(transform.translation);
                transform.translation = Vec3::new(at.x, height_at(&field, at.x, at.z), at.z);
                commands.entity(entity).insert(Mesh3d(rig.carcass.clone()));
                animal.corpse_attached = true;
                if let Some(children) = children {
                    for child in children.iter() {
                        if let Ok((_, _, mut part_visibility)) = parts.get_mut(child) {
                            *part_visibility = Visibility::Hidden;
                        }
                    }
                }
            }
            lerp.target = transform.translation;
            let bounds = rig.dead_bounds.transformed(transform.compute_affine());
            visuals.nodes.insert(
                animal.id,
                AnimalVisual {
                    parts: [bounds; 12],
                    count: 1,
                },
            );
            continue;
        }
        if !animal.attached {
            commands
                .entity(entity)
                .remove::<Mesh3d>()
                .with_children(|root| {
                    for (i, part) in rig.parts.iter().enumerate() {
                        root.spawn((
                            AnimalPart(i),
                            Mesh3d(part.mesh.clone()),
                            MeshMaterial3d(assets.material.clone()),
                            Transform::from_translation(part.pivot),
                            Visibility::Inherited,
                        ));
                    }
                });
            animal.attached = true;
        }
        let returning = hunters.contains(&animal.id);
        if returning {
            animal.waypoint = animal.anchor;
        }
        let here = transform.translation;
        let delta = animal.waypoint - here;
        let distance = delta.xz().length();
        let mut moved = 0.0;
        if distance > 0.025 {
            let step = (dt * if returning { 1.8 } else { 0.55 }).min(distance);
            let next = here + Vec3::new(delta.x, 0.0, delta.z) * (step / distance);
            if clear_route(cfg.seed, &occupied, here, next) {
                transform.translation =
                    Vec3::new(next.x, height_at(&field, next.x, next.z), next.z);
                transform.rotation = transform.rotation.slerp(
                    Quat::from_rotation_y(delta.x.atan2(delta.z)),
                    (dt * 8.0).min(1.0),
                );
                moved = step;
                animal.phase +=
                    step / transform.scale.z / animal.species.stride() * std::f32::consts::TAU;
            } else {
                animal.waypoint = here;
                animal.pause = 0.7;
            }
        } else {
            animal.pause -= dt;
            if animal.pause <= 0.0 && !returning {
                for _ in 0..8 {
                    let angle = animal.random() * std::f32::consts::TAU;
                    let radius = animal.random() * ROAM_RADIUS;
                    let target =
                        animal.anchor + Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius);
                    if clear_route(cfg.seed, &occupied, here, target) {
                        animal.waypoint = target;
                        break;
                    }
                }
                animal.pause = 1.0 + animal.random() * 3.0;
            }
        }
        animal.gait += (if moved > 0.0 { 1.0 } else { 0.0 } - animal.gait) * (dt * 8.0).min(1.0);
        animal.feeding += (if moved == 0.0 && !returning { 1.0 } else { 0.0 } - animal.feeding)
            * (dt * 3.0).min(1.0);
        lerp.target = transform.translation;
        let pose = poses(
            rig,
            &animal,
            *transform,
            &field,
            time.elapsed_secs(),
            (cfg.seed, &occupied),
        );
        if let Some(children) = children {
            for child in children.iter() {
                if let Ok((part, mut local, mut visible)) = parts.get_mut(child) {
                    *local = pose[part.0];
                    *visible = Visibility::Inherited;
                }
            }
        }
        let boxes = std::array::from_fn(|i| {
            rig.parts[i]
                .bounds
                .transformed(transform.compute_affine() * pose[i].compute_affine())
        });
        visuals.nodes.insert(
            animal.id,
            AnimalVisual {
                parts: boxes,
                count: 12,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;
    use saladin_protocol::{GameId, MatchId, Owner, Pos, ResourceNode, SimPlugin, StateHash};
    use saladin_sim::{UnitKind, fx};
    use std::time::Duration;

    fn clearing(seed: u64) -> Vec3 {
        for z in 8..WORLD_SIZE - 8 {
            for x in 8..WORLD_SIZE - 8 {
                if (-3..=3).all(|dz| (-3..=3).all(|dx| is_passable(seed, x + dx, z + dz))) {
                    return Vec3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5);
                }
            }
        }
        panic!("Salama's animal fixture needs a land clearing");
    }

    #[test]
    fn picking_bounds_enclose_articulated_parts_under_nonuniform_body_scaling() {
        let bounds = Bounds {
            min: Vec3::new(-0.1, -0.3, -0.2),
            max: Vec3::new(0.2, 0.1, 0.3),
        };
        let parent = Transform::from_xyz(2.0, 1.0, 3.0)
            .with_scale(Vec3::new(0.95, 1.12, 0.95))
            .with_rotation(Quat::from_rotation_y(0.7));
        let limb = Transform::from_xyz(0.1, 0.5, 0.2).with_rotation(Quat::from_rotation_x(1.1));
        let matrix = parent.compute_affine() * limb.compute_affine();
        let actual = bounds.transformed(matrix);
        let mut minimum = Vec3::splat(f32::INFINITY);
        let mut maximum = Vec3::splat(f32::NEG_INFINITY);
        for x in [bounds.min.x, bounds.max.x] {
            for y in [bounds.min.y, bounds.max.y] {
                for z in [bounds.min.z, bounds.max.z] {
                    let corner = matrix.transform_point3(Vec3::new(x, y, z));
                    minimum = minimum.min(corner);
                    maximum = maximum.max(corner);
                }
            }
        }
        assert!(actual.min.distance(minimum) < 1e-6);
        assert!(actual.max.distance(maximum) < 1e-6);
    }

    #[test]
    fn articulated_legs_reach_the_ground_without_open_knee_joints() {
        for species in [AnimalSpecies::Deer, AnimalSpecies::Boar] {
            let parts = fallback_parts(species);
            for leg in 0..4 {
                let hip = parts[4 + leg * 2].pivot;
                let knee = parts[5 + leg * 2].pivot;
                let foot = Vec3::new(knee.x, 0.025, if leg < 2 { 0.23 } else { -0.29 });
                for step in -4..=4 {
                    let goal = foot + Vec3::new(0.0, 0.035, step as f32 * 0.012);
                    let (upper, lower) = limb_pose(hip, knee, foot, goal, leg < 2);
                    assert!(
                        upper
                            .transform_point(knee - hip)
                            .distance(lower.translation)
                            < 1e-5
                    );
                    assert!(
                        lower.transform_point(foot - knee).distance(goal) < 1e-4,
                        "{species:?}, leg {leg}, step {step}: hoof misses ground target"
                    );
                }
            }
        }
    }

    #[test]
    fn roaming_cannot_cross_water_or_foundations_and_recovers_from_new_sites() {
        let seed = 1;
        let anchor = clearing(seed);
        let mut occupied = OccupiedTiles::default();
        let target = anchor + Vec3::X;
        assert!(clear_route(seed, &occupied, anchor, target));
        occupied
            .0
            .insert(tile_key(target.x.floor() as i32, target.z.floor() as i32));
        assert!(!clear_route(seed, &occupied, anchor, target));
        let restored = safe_position(seed, &occupied, anchor, target).unwrap();
        assert!(walkable(seed, &occupied, restored.x, restored.z));
        assert!(restored.xz().distance(anchor.xz()) <= ROAM_RADIUS);
        let shore = (1..WORLD_SIZE - 1)
            .flat_map(|z| (1..WORLD_SIZE - 1).map(move |x| (x, z)))
            .find(|&(x, z)| is_passable(seed, x, z) && !is_passable(seed, x + 1, z))
            .unwrap();
        let land = Vec3::new(shore.0 as f32 + 0.5, 0.0, shore.1 as f32 + 0.5);
        assert!(!clear_route(
            seed,
            &OccupiedTiles::default(),
            land,
            land + Vec3::X
        ));
    }

    #[test]
    fn generated_land_food_keeps_a_visible_pose_within_its_gathering_patch() {
        let rules = saladin_sim::node_kinds();
        for preset in 0..4 {
            let seed = saladin_sim::compose_seed(3, preset);
            let occupied = OccupiedTiles::default();
            let nodes = saladin_sim::scatter_nodes(seed, &rules);
            let mut herds = 0;
            for node in nodes.iter().filter(|node| {
                node.res_type == ResourceType::Food
                    && is_passable(
                        seed,
                        node.pos.x.floor().to_num(),
                        node.pos.y.floor().to_num(),
                    )
            }) {
                let anchor = Vec3::new(node.pos.x.to_num(), 0.0, node.pos.y.to_num());
                assert!(
                    safe_position(seed, &occupied, anchor, anchor).is_some(),
                    "preset {preset}: edible land node at {anchor:?} must remain visible and clickable"
                );
                herds += 1;
            }
            assert!(herds > 0);
        }
    }

    #[test]
    fn picking_uses_the_visible_body_away_from_its_sim_anchor() {
        let center = Vec3::new(1.1, 0.5, 0.0);
        let bounds = Bounds {
            min: center - Vec3::new(0.2, 0.25, 0.35),
            max: center + Vec3::new(0.2, 0.25, 0.35),
        };
        let mut visuals = AnimalVisuals::default();
        visuals.nodes.insert(
            91,
            AnimalVisual {
                parts: [bounds; 12],
                count: 1,
            },
        );
        let mut projection = PerspectiveProjection::default();
        projection.update(1200.0, 800.0);
        let mut camera = Camera::default();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(1200, 800),
            scale_factor: 1.0,
        });
        camera.computed.clip_from_view = projection.get_clip_from_view();
        let transform = GlobalTransform::from(
            Transform::from_xyz(3.0, 5.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
        );
        let cursor = camera.world_to_viewport(&transform, center).unwrap();
        assert_eq!(pick_animal(cursor, &camera, &transform, &visuals), Some(91));
        let old_anchor = camera.world_to_viewport(&transform, Vec3::ZERO).unwrap();
        assert_eq!(pick_animal(old_anchor, &camera, &transform, &visuals), None);
        visuals.nodes.get_mut(&91).unwrap().count = 0;
        assert_eq!(pick_animal(cursor, &camera, &transform, &visuals), None);
    }

    fn sim_world(seed: u64, anchor: Vec3) -> App {
        let mut app = App::new();
        app.add_plugins(SimPlugin);
        app.finish();
        app.cleanup();
        app.insert_resource(WorldConfig { seed });
        app.world_mut().spawn((
            GameId(91),
            MatchId(1),
            Pos {
                pos: V2::new(Fx::from_num(anchor.x), Fx::from_num(anchor.z)),
                facing: Fx::ZERO,
            },
            ResourceNode::deposit(ResourceType::Food, 120),
        ));
        app
    }

    #[test]
    fn articulated_animation_and_harvest_leave_every_simulation_tick_hash_identical() {
        let seed = 1;
        let field = crate::terrain::build_height_field(seed);
        let mut anchor = clearing(seed);
        anchor.y = height_at(&field, anchor.x, anchor.z);
        let (mut rendered, mut plain) = (sim_world(seed, anchor), sim_world(seed, anchor));
        let mut meshes = Assets::<Mesh>::default();
        let corpse = meshes.add(Cuboid::new(0.3, 0.15, 0.6));
        let assets = AnimalAssets {
            rigs: [
                rig(AnimalSpecies::Deer, &mut meshes, corpse.clone()),
                rig(AnimalSpecies::Boar, &mut meshes, corpse),
            ],
            material: Handle::default(),
        };
        rendered
            .insert_resource(assets)
            .insert_resource(field)
            .insert_resource(OccupiedTiles::default())
            .init_resource::<Time>()
            .init_resource::<AnimalVisuals>()
            .add_systems(Update, animate_animals);
        let mut animal = AnimalNode::new(91, AnimalSpecies::Deer, anchor, 120, 120);
        animal.waypoint = anchor + Vec3::X;
        let entity = rendered
            .world_mut()
            .spawn((
                animal,
                Transform::from_translation(anchor),
                Visibility::Inherited,
                Lerp {
                    target: anchor,
                    yaw: 0.0,
                    bob_phase: 0.0,
                    turn: false,
                    hop: false,
                },
            ))
            .id();
        let mut moved = false;
        let mut carcass = false;
        for tick in 1..=260 {
            if tick == 150 {
                let pos = V2::new(Fx::from_num(anchor.x), Fx::from_num(anchor.z));
                for world in [rendered.world_mut(), plain.world_mut()] {
                    world.spawn((
                        GameId(92),
                        MatchId(1),
                        Owner(1),
                        Pos {
                            pos,
                            facing: Fx::ZERO,
                        },
                        Unit {
                            target_node: 91,
                            gather_state: GatherState::Harvesting,
                            harvest_timer: fx!("10"),
                            ..Unit::new(UnitKind::Peasant, pos)
                        },
                    ));
                }
            }
            saladin_protocol::step(rendered.world_mut());
            saladin_protocol::step(plain.world_mut());
            let remaining = rendered
                .world_mut()
                .query::<&ResourceNode>()
                .single(rendered.world())
                .unwrap()
                .remaining;
            rendered
                .world_mut()
                .get_mut::<AnimalNode>(entity)
                .unwrap()
                .remaining = remaining;
            rendered
                .world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            rendered.world_mut().run_schedule(Update);
            assert_eq!(
                rendered.world().resource::<StateHash>().0,
                plain.world().resource::<StateHash>().0,
                "tick {tick}"
            );
            let transform = rendered.world().get::<Transform>(entity).unwrap();
            assert!(walkable(
                seed,
                rendered.world().resource::<OccupiedTiles>(),
                transform.translation.x,
                transform.translation.z
            ));
            let animal = rendered.world().get::<AnimalNode>(entity).unwrap();
            if !animal.carcass {
                moved |= transform.translation.xz().distance(anchor.xz()) > 0.2;
            }
            carcass |= animal.carcass;
        }
        assert!(moved, "live animals must actually walk");
        assert!(carcass, "harvesting must switch to the carcass");
        assert!(rendered.world().get::<Mesh3d>(entity).is_some());
        let children = rendered.world().get::<Children>(entity).unwrap();
        assert_eq!(children.len(), 12);
        for child in children.iter() {
            assert_eq!(
                *rendered.world().get::<Visibility>(child).unwrap(),
                Visibility::Hidden
            );
        }
        assert_eq!(
            rendered.world().resource::<AnimalVisuals>().nodes[&91].count,
            1
        );
        assert!(
            AnimalNode::new(91, AnimalSpecies::Deer, anchor, 90, 120).carcass,
            "loading a partially harvested herd must preserve its carcass state"
        );
    }
}
