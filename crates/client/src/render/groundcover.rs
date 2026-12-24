use std::collections::{BTreeMap, BTreeSet};

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::MeshAabb;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use saladin_protocol::WorldConfig;
use saladin_sim::{Fx, WORLD_SIZE, hash2, noise::fbm, seed_base, worldgrid::world_grid};

use crate::camera::CameraState;
use crate::terrain::{HeightField, bed_height_at as height_at};
use crate::vegetation::ground_cover;
use crate::MatchScoped;
use super::sync::OccupiedTiles;
use super::groundcover_material::GroundCoverMaterial;

const CHUNK: i32 = 16;
const BUILD_BUDGET: usize = 4;

#[derive(Component)]
pub struct GroundCoverChunk;

struct Chunk {
    entity: Option<Entity>,
    mesh: Option<Handle<Mesh>>,
    mask: [u64; 4],
    detail: u8,
    occupancy_version: u64,
}

#[derive(Default)]
pub struct CoverCache {
    seed: Option<u64>,
    material: Option<Handle<GroundCoverMaterial>>,
    chunks: BTreeMap<(i32, i32), Chunk>,
    occupied: BTreeSet<i32>,
    occupancy_version: u64,
}

fn foundation_mask(cx: i32, cy: i32, occupied: &OccupiedTiles) -> [u64; 4] {
    let mut mask = [0u64; 4];
    for y in 0..CHUNK {
        for x in 0..CHUNK {
            let blocked = (-1..=1).any(|dy| (-1..=1).any(|dx| {
                let (tx, ty) = (cx * CHUNK + x + dx, cy * CHUNK + y + dy);
                tx >= 0 && ty >= 0 && tx < WORLD_SIZE && ty < WORLD_SIZE
                    && occupied.0.contains(&(ty * WORLD_SIZE + tx))
            }));
            if blocked {
                let i = (y * CHUNK + x) as usize;
                mask[i / 64] |= 1 << (i % 64);
            }
        }
    }
    mask
}

#[derive(Default)]
struct Blades {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    growth: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Blades {
    fn blade(&mut self, root: Vec3, angle: f32, height: f32, width: f32, lean: f32, color: [f32; 3]) {
        let along = Vec3::new(angle.cos(), 0.0, angle.sin());
        let across = Vec3::new(-along.z, 0.0, along.x) * width;
        let start = self.positions.len() as u32;
        for (step, spread) in [(0.0, 1.0), (0.35, 0.87), (0.70, 0.48)] {
            let center = root + Vec3::Y * (height * step) + along * (lean * step * step);
            let normal = (Vec3::Y * (lean * 2.0 * step / height) - along).normalize().to_array();
            let light = 0.76 + step * 0.25;
            let c = Color::srgb(color[0] * light, color[1] * light, color[2] * light).to_linear();
            for point in [center - across * spread, center + across * spread] {
                self.positions.push(point.to_array());
                self.normals.push(normal);
                self.colors.push([c.red, c.green, c.blue, 1.0]);
                self.growth.push([step, height]);
            }
        }
        self.positions.push((root + Vec3::Y * height + along * lean).to_array());
        self.normals.push((Vec3::Y * (lean * 2.0 / height) - along).normalize().to_array());
        let c = Color::srgb(color[0] * 1.06, color[1] * 1.06, color[2] * 1.06).to_linear();
        self.colors.push([c.red, c.green, c.blue, 1.0]);
        self.growth.push([1.0, height]);
        for pair in 0..2 {
            let a = start + pair * 2;
            self.indices.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
        }
        self.indices.extend([start + 4, start + 5, start + 6]);
    }

    fn flower(&mut self, center: Vec3, color: [f32; 3], angle: f32, height: f32) {
        let start = self.positions.len() as u32;
        let c = Color::srgb(color[0], color[1], color[2]).to_linear();
        self.positions.push(center.to_array());
        self.growth.push([1.0, height]);
        self.normals.push(Vec3::Y.to_array());
        self.colors.push([c.red, c.green, c.blue, 1.0]);
        for i in 0..6 {
            let a = angle + i as f32 * std::f32::consts::TAU / 6.0;
            self.positions.push((center + Vec3::new(a.cos(), 0.02, a.sin()) * 0.048).to_array());
            self.growth.push([1.0, height]);
            self.normals.push(Vec3::Y.to_array());
            self.colors.push([c.red, c.green, c.blue, 1.0]);
            self.indices.extend([start, start + 1 + i, start + 1 + (i + 1) % 6]);
        }
    }

    fn mesh(self) -> Option<Mesh> {
        if self.positions.is_empty() { return None; }
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.growth);
        mesh.insert_indices(Indices::U32(self.indices));
        Some(mesh)
    }
}

fn build_chunk(seed: u64, field: &HeightField, cx: i32, cy: i32, mask: [u64; 4], detail: u8) -> Option<Mesh> {
    let grid = world_grid(seed);
    let base = seed_base(seed);
    let mut blades = Blades::default();
    let divisions = 3;
    let leaves = if detail == 0 { 7 } else { 4 };
    for y in 0..CHUNK {
        for x in 0..CHUNK {
            let local = (y * CHUNK + x) as usize;
            if mask[local / 64] & (1 << (local % 64)) != 0 { continue; }
            let (tx, ty) = (cx * CHUNK + x, cy * CHUNK + y);
            let i = (ty * WORLD_SIZE + tx) as usize;
            let fresh_bank = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dy)| {
                let (nx, ny) = (tx + dx, ty + dy);
                nx >= 0 && ny >= 0 && nx < WORLD_SIZE && ny < WORLD_SIZE
                    && saladin_sim::biomes::biome_is_fresh_water(grid.biome[(ny * WORLD_SIZE + nx) as usize])
            });
            let Some(profile) = ground_cover(grid.biome[i], grid.moisture[i].to_num(), grid.fertility[i].to_num(), grid.slope[i].to_num(), fresh_bank) else { continue };
            let patch = fbm(Fx::from_num(tx) * saladin_sim::fx!("0.085"), Fx::from_num(ty) * saladin_sim::fx!("0.085"), base ^ 0x6a55, 3).to_num::<f32>();
            let cover = profile.density * ((patch - 0.25) * 2.5).clamp(0.10, 1.0);
            for sy in 0..divisions {
                for sx in 0..divisions {
                    if detail > 0 && (sx == 1 || sy == 1) { continue; }
                    let gx = tx * 3 + sx;
                    let gy = ty * 3 + sy;
                    let random = |salt| hash2(gx, gy, seed ^ salt).to_num::<f32>();
                    if random(0x9301) > cover { continue; }
                    let px = tx as f32 + (sx as f32 + 0.15 + random(0x8307) * 0.70) / divisions as f32;
                    let pz = ty as f32 + (sy as f32 + 0.15 + random(0x7411) * 0.70) / divisions as f32;
                    if super::channel_surface::depth(seed, px, pz) > 0.06 { continue; }
                    let root = Vec3::new(px - (cx * CHUNK) as f32, height_at(field, px, pz) - 0.008, pz - (cy * CHUNK) as f32);
                    let angle = random(0x6513) * std::f32::consts::TAU;
                    let height = profile.height * (0.65 + random(0x5617) * 0.65);
                    let tint = 0.87 + random(0x4719) * 0.26;
                    let color = profile.color.map(|c| c * tint);
                    for leaf in 0..leaves {
                        let a = angle + leaf as f32 * 2.39996;
                        blades.blade(root, a, height * (1.0 - leaf as f32 * 0.07), profile.width,
                            height * (0.28 + random(0x3821) * 0.55), color);
                    }
                    if detail == 0 && random(0x2923) < profile.flowers {
                        let petal = if random(0x1a27) > 0.35 { [0.85, 0.80, 0.54] } else { [0.58, 0.59, 0.74] };
                        blades.flower(root + Vec3::Y * height, petal, angle, height);
                    }
                }
            }
        }
    }
    blades.mesh()
}

pub fn update_groundcover(
    mut commands: Commands,
    cfg: Res<WorldConfig>,
    field: Option<Res<HeightField>>,
    camera: Res<CameraState>,
    occupied: Res<OccupiedTiles>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<GroundCoverMaterial>>,
    mut cache: Local<CoverCache>,
    mut chunks: Query<&mut Visibility, With<GroundCoverChunk>>,
) {
    let Some(field) = field else { return };
    let stale = cache.seed != Some(cfg.seed)
        || cache.chunks.values().filter_map(|c| c.entity).any(|e| chunks.get(e).is_err());
    if stale {
        for (_, old) in std::mem::take(&mut cache.chunks) {
            if let Some(entity) = old.entity && chunks.get(entity).is_ok() { commands.entity(entity).despawn(); }
            if let Some(mesh) = old.mesh { meshes.remove(mesh.id()); }
        }
        cache.seed = Some(cfg.seed);
        cache.occupied.clear();
    }
    let material = cache.material.get_or_insert_with(|| materials.add(GroundCoverMaterial { base: StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 1.0,
        reflectance: 0.12,
        diffuse_transmission: 0.32,
        opaque_render_method: bevy::material::OpaqueRendererMethod::Forward,
        double_sided: true,
        cull_mode: None,
        ..default()
    }, extension: default() })).clone();
    let changed = cache.occupied.len() != occupied.0.len() || occupied.0.iter().any(|t| !cache.occupied.contains(t));
    if changed {
        cache.occupied = occupied.0.iter().copied().collect();
        cache.occupancy_version = cache.occupancy_version.wrapping_add(1);
    }
    let center = Vec2::new(camera.center.x, camera.center.z);
    let reach = (camera.view_size * 1.8 + CHUNK as f32).clamp(32.0, 96.0);
    let mut wanted = Vec::new();
    if camera.view_size <= 65.0 {
        let lo = ((center - Vec2::splat(reach)) / CHUNK as f32).floor().as_ivec2().max(IVec2::ZERO);
        let hi = ((center + Vec2::splat(reach)) / CHUNK as f32).floor().as_ivec2().min(IVec2::splat(WORLD_SIZE / CHUNK - 1));
        for cy in lo.y..=hi.y {
            for cx in lo.x..=hi.x {
                let distance = center.distance_squared(Vec2::new((cx * CHUNK + CHUNK / 2) as f32, (cy * CHUNK + CHUNK / 2) as f32));
                if distance > reach * reach { continue; }
                let detail = u8::from(camera.view_size > 34.0 || distance > (camera.view_size + CHUNK as f32).powi(2));
                wanted.push((distance, (cx, cy), detail));
            }
        }
    }
    let keep: BTreeSet<_> = wanted.iter().map(|(_, key, _)| *key).collect();
    let expired: Vec<_> = cache.chunks.keys().filter(|k| !keep.contains(k)).copied().collect();
    for key in expired {
        if let Some(old) = cache.chunks.remove(&key) {
            if let Some(entity) = old.entity { commands.entity(entity).despawn(); }
            if let Some(mesh) = old.mesh { meshes.remove(mesh.id()); }
        }
    }
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut built = 0;
    for (_, (cx, cy), detail) in wanted {
        let key = (cx, cy);
        let old = cache.chunks.get(&key);
        let revision = cache.occupancy_version;
        let mask = if old.is_none_or(|c| c.occupancy_version != revision) {
            foundation_mask(cx, cy, &occupied)
        } else {
            old.unwrap().mask
        };
        if old.is_some_and(|c| c.mask == mask && c.detail == detail) {
            if let Some(entity) = old.and_then(|c| c.entity)
                && let Ok(mut visibility) = chunks.get_mut(entity)
                && *visibility != Visibility::Inherited {
                *visibility = Visibility::Inherited;
            }
            cache.chunks.get_mut(&key).unwrap().occupancy_version = revision;
            continue;
        }
        if built >= BUILD_BUDGET {
            if let Some(entity) = old.filter(|c| c.mask != mask).and_then(|c| c.entity)
                && let Ok(mut visibility) = chunks.get_mut(entity) {
                *visibility = Visibility::Hidden;
            }
            continue;
        }
        if let Some(old) = cache.chunks.remove(&key) {
            if let Some(entity) = old.entity { commands.entity(entity).despawn(); }
            if let Some(mesh) = old.mesh { meshes.remove(mesh.id()); }
        }
        let generated = build_chunk(cfg.seed, &field, cx, cy, mask, detail);
        let bounds = generated.as_ref().and_then(|mesh| mesh.compute_aabb()).map(|mut aabb| {
            aabb.half_extents += Vec3A::splat(0.25);
            aabb
        });
        let mesh = generated.map(|m| meshes.add(m));
        let entity = mesh.as_ref().zip(bounds).map(|(mesh, bounds)| commands.spawn((
            Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()),
            Transform::from_xyz((cx * CHUNK) as f32, 0.0, (cy * CHUNK) as f32),
            Visibility::Inherited, GroundCoverChunk, bounds, MatchScoped, bevy::light::NotShadowCaster,
        )).id());
        cache.chunks.insert(key, Chunk { entity, mesh, mask, detail, occupancy_version: revision });
        built += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn vertices_at(world: &mut World, x: i32, y: i32) -> usize {
        let mut query = world.query_filtered::<(&Transform, &Mesh3d, &Visibility), With<GroundCoverChunk>>();
        let meshes = world.resource::<Assets<Mesh>>();
        query.iter(world).filter(|(_, _, v)| **v != Visibility::Hidden).map(|(transform, mesh, _)| {
            let Some(VertexAttributeValues::Float32x3(vertices)) = meshes.get(&mesh.0)
                .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION)) else { return 0 };
            vertices.iter().filter(|v| {
                let p = transform.transform_point(Vec3::from_array(**v));
                p.x.floor() as i32 == x && p.z.floor() as i32 == y
            }).count()
        }).sum()
    }

    #[test]
    fn distant_groundcover_keeps_the_same_roots_as_the_detailed_mesh() {
        let seed = saladin_sim::compose_seed(3, 0);
        let grid = world_grid(seed);
        let i = grid.biome.iter().enumerate().find(|(i, b)| {
            **b == saladin_sim::Biome::Grassland && grid.slope[*i] < saladin_sim::fx!("0.1")
        }).map(|(i, _)| i).unwrap();
        let (cx, cy) = (i as i32 % WORLD_SIZE / CHUNK, i as i32 / WORLD_SIZE / CHUNK);
        let field = crate::terrain::build_height_field(seed);
        let near = build_chunk(seed, &field, cx, cy, [0; 4], 0).unwrap();
        let far = build_chunk(seed, &field, cx, cy, [0; 4], 1).unwrap();
        let positions = |mesh: &Mesh| {
            mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap().iter()
                .map(|p| p.map(f32::to_bits)).collect::<std::collections::HashSet<_>>()
        };
        let detailed = positions(&near);
        let distant = positions(&far);
        assert!(!distant.is_empty());
        assert!(distant.len() < detailed.len());
        assert!(distant.is_subset(&detailed), "LOD transitions must not relocate the grass");
    }

    #[test]
    fn groundcover_clears_a_new_foundation_and_returns_after_demolition() {
        let seed = saladin_sim::compose_seed(3, 0);
        let grid = world_grid(seed);
        let field = crate::terrain::build_height_field(seed);
        let i = grid.biome.iter().enumerate().find(|(i, b)| {
            **b == saladin_sim::Biome::Grassland && grid.slope[*i] < saladin_sim::fx!("0.1")
                && saladin_sim::is_buildable_tile(seed, *i as i32 % WORLD_SIZE, *i as i32 / WORLD_SIZE)
                && {
                    let (x,y) = (*i as i32 % WORLD_SIZE, *i as i32 / WORLD_SIZE);
                    let (cx,cy) = (x/CHUNK,y/CHUNK);
                    build_chunk(seed,&field,cx,cy,[0;4],0).is_some_and(|mesh| {
                        mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap().iter()
                            .any(|p| p[0].floor() as i32+cx*CHUNK == x && p[2].floor() as i32+cy*CHUNK == y)
                    })
                }
        }).map(|(i, _)| i).expect("meadow");
        let (x, y) = (i as i32 % WORLD_SIZE, i as i32 / WORLD_SIZE);
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>().init_resource::<Assets<GroundCoverMaterial>>()
            .init_resource::<OccupiedTiles>()
            .insert_resource(WorldConfig { seed })
            .insert_resource(field)
            .insert_resource(CameraState {
                center: Vec3::new(x as f32 + 0.5, 0.0, y as f32 + 0.5),
                view_size: 4.0,
                ..default()
            })
            .add_systems(Update, update_groundcover);
        for _ in 0..16 { app.update(); }
        assert!(vertices_at(app.world_mut(), x, y) > 0, "meadow has no groundcover");
        app.world_mut().resource_mut::<OccupiedTiles>().0.insert(y * WORLD_SIZE + x);
        app.update();
        assert_eq!(vertices_at(app.world_mut(), x, y), 0, "grass passes through the new foundation");
        app.world_mut().resource_mut::<OccupiedTiles>().0.clear();
        for _ in 0..16 { app.update(); }
        assert!(vertices_at(app.world_mut(), x, y) > 0, "demolition left the chunk permanently bare");
    }
}
