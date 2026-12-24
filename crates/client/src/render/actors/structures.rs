//! Buildings and walls: one mesh, one material and one batch per type and
//! culture, with everything that differs between two of a kind in a table row.

use std::collections::HashMap;

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::gltf::Gltf;
use bevy::image::{CompressedImageFormatSupport, CompressedImageFormats, ImageLoaderSettings};
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Face};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use bytemuck::{Pod, Zeroable};

use super::catalogue::{CATALOGUE, TILE_PIECES};
use super::figures::seed;
use super::material::{Rows, SHOT_MATERIAL, pack_colour};
use super::models::{Geometry, Node, load_geometry};
use super::scene::{ActorId, ActorScene, Side, Stage, StructureDraw, StructureLook, colour};
use super::shape::{Shape, class, solid};
use super::texture::{Purpose, prepare};
use super::view::{Lens, level};
use crate::render::core::frame::{FRAME_PARAMS, Frame};

const LEVELS: usize = 3;
/// Footprint in pixels below which each coarser mesh takes over.
const BORDERS: [f32; LEVELS - 1] = [190.0, 74.0];
pub const MAX_PIECES: usize = 8192;
const DIRECTORY: &str = "models_v2/buildings";
/// Seconds a gate takes to swing.
const SWING: f32 = 1.4;

pub const STRUCTURE_ROWS: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a07");

const FLAG_PLAN: u32 = 1;
const FLAG_RUBBLE: u32 = 2;

/// Mirrors `Structure` in `structure.wesl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct StructureRow {
    colour: u32,
    flags: u32,
    seed: f32,
    built: f32,
    damage: f32,
    fire: f32,
    head: f32,
    reach: f32,
    gate: Vec4,
    turn: Vec4,
}

pub type StructureMaterial = ExtendedMaterial<StandardMaterial, StructureExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct StructureExtension {
    #[storage(100, read_only, visibility(vertex, fragment))]
    frame: Handle<ShaderBuffer>,
    #[storage(110, read_only, visibility(vertex, fragment))]
    rows: Handle<ShaderBuffer>,
}

const SHADER: &str = "embedded://saladin_client/render/actors/structure.wesl";

impl MaterialExtension for StructureExtension {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

/// Named points the art marks on a building, in its own space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sites {
    pub smoke: Vec<Vec3>,
    pub fire: Vec<Vec3>,
    /// Where the roof catches when the building burns, well spread in order.
    pub roof: Vec<Vec3>,
}

#[derive(Clone, Debug)]
pub struct StructureModel {
    levels: [Handle<Mesh>; LEVELS],
    /// Whole walls, and the one that can have holes in it.
    solid: Handle<StructureMaterial>,
    cut: Handle<StructureMaterial>,
    bounds: Aabb,
    pub sites: Sites,
}

struct Loading {
    levels: Vec<Handle<Gltf>>,
    images: [Handle<Image>; 3],
}

struct Baked {
    levels: Vec<Mesh>,
    images: [Option<Image>; 3],
    bounds: Aabb,
    sites: Sites,
}

enum Entry {
    Absent,
    Loading(Loading),
    Baking(Task<Result<Baked, String>>),
    Ready(StructureModel),
}

#[derive(Resource, Default)]
pub struct StructureModels {
    entries: HashMap<String, Entry>,
    wanted: Vec<String>,
}

impl StructureModels {
    pub fn get(&mut self, name: &str, side: Side) -> Option<&StructureModel> {
        let key = format!("{name}_{}", side.key());
        if !self.entries.contains_key(&key) {
            let there = crate::asset_root().join(format!("{DIRECTORY}/{key}.glb")).is_file();
            if there && !self.wanted.contains(&key) {
                self.wanted.push(key.clone());
            } else if !there {
                self.entries.insert(key.clone(), Entry::Absent);
            }
        }
        match self.entries.get(&key) {
            Some(Entry::Ready(model)) => Some(model),
            _ => None,
        }
    }

    fn absent(&mut self, name: &str, side: Side) -> bool {
        self.get(name, side);
        matches!(self.entries.get(&format!("{name}_{}", side.key())), Some(Entry::Absent))
    }

    /// The file a look draws with today: its own, or its stand-in.
    pub fn file(&mut self, look: StructureLook, side: Side) -> &'static str {
        let spec = CATALOGUE.structure(look);
        match &spec.instead {
            Some(instead) if self.absent(&spec.file, side) => instead,
            _ => &spec.file,
        }
    }

    pub fn settled(&self) -> bool {
        self.wanted.is_empty() && self.entries.values().all(|e| matches!(e, Entry::Ready(_) | Entry::Absent))
    }
}

pub struct StructuresPlugin;

impl Plugin for StructuresPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "structure.wesl");
        app.add_plugins(MaterialPlugin::<StructureMaterial>::default())
            .init_resource::<StructureModels>()
            .init_resource::<Town>()
            .add_systems(Update, (start_loads, bake_loaded, collect_baked).chain())
            .add_systems(Update, (match_structures, animate_structures).chain().in_set(super::ActorSystems::Draw))
            .add_systems(PostUpdate, upload.before(bevy::asset::AssetEventSystems));
        let heaps = [1, 2, 3].map(|n| app.world_mut().resource_mut::<Assets<Mesh>>().add(heap(n).to_mesh()));
        app.insert_resource(Heaps(heaps));
        let mut buffer = ShaderBuffer::new(vec![StructureRow::default(); MAX_PIECES], RenderAssetUsages::all());
        buffer.label = "structure_rows".into();
        app.world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .insert(&STRUCTURE_ROWS, buffer)
            .expect("a uuid handle always has a slot");
    }
}

fn start_loads(mut models: ResMut<StructureModels>, server: Res<AssetServer>) {
    let models = &mut *models;
    for key in models.wanted.drain(..) {
        let path = |suffix: &str| format!("{DIRECTORY}/{key}{suffix}");
        let there = |suffix: &str| crate::asset_root().join(path(suffix)).is_file();
        let levels = ["", "_lod1", "_lod2"]
            .iter()
            .map(|level| format!("{level}.glb"))
            .filter(|suffix| there(suffix))
            .map(|suffix| load_geometry(&server, path(&suffix)))
            .collect();
        let images = [("_basecolor_team.png", true), ("_normal.png", false), ("_orm.png", false)].map(|(suffix, is_srgb)| {
            server
                .load_builder()
                .with_settings(move |settings: &mut ImageLoaderSettings| {
                    settings.is_srgb = is_srgb;
                    settings.asset_usage = RenderAssetUsages::MAIN_WORLD;
                })
                .load(path(suffix))
        });
        models.entries.insert(key, Entry::Loading(Loading { levels, images }));
    }
}

fn bake_loaded(
    mut models: ResMut<StructureModels>,
    server: Res<AssetServer>,
    geometry: Geometry,
    meshes: Res<Assets<Mesh>>,
    images: Res<Assets<Image>>,
    support: Option<Res<CompressedImageFormatSupport>>,
) {
    let compress = support.is_some_and(|s| s.0.contains(CompressedImageFormats::BC));
    for (key, entry) in &mut models.entries {
        let Entry::Loading(loading) = entry else { continue };
        if loading.levels.iter().any(|h| server.load_state(h).is_failed())
            || loading.images.iter().any(|h| server.load_state(h).is_failed())
        {
            error!("{key}: its art could not be loaded");
            *entry = Entry::Absent;
            continue;
        }
        if !loading.levels.iter().all(|h| server.is_loaded_with_dependencies(h))
            || !loading.images.iter().all(|h| server.is_loaded_with_dependencies(h))
        {
            continue;
        }
        let levels: Option<Vec<Vec<(Node, Vec<Mesh>)>>> = loading
            .levels
            .iter()
            .map(|h| {
                let nodes = geometry.nodes(h)?;
                nodes
                    .into_iter()
                    .map(|node| {
                        let own = node.meshes.iter().map(|m| meshes.get(m).cloned()).collect::<Option<Vec<_>>>()?;
                        Some((node, own))
                    })
                    .collect()
            })
            .collect();
        let sources: Option<Vec<Image>> = loading.images.iter().map(|h| images.get(h).cloned()).collect();
        let (Some(levels), Some(sources)) = (levels, sources) else {
            error!("{key}: its art is not in the expected layout");
            *entry = Entry::Absent;
            continue;
        };
        *entry = Entry::Baking(AsyncComputeTaskPool::get().spawn(async move { bake(levels, &sources, compress) }));
    }
}

fn bake(levels: Vec<Vec<(Node, Vec<Mesh>)>>, sources: &[Image], compress: bool) -> Result<Baked, String> {
    let mut sites = Sites::default();
    for (node, _) in &levels[0] {
        if node.name.starts_with("Smoke") {
            sites.smoke.push(node.at.translation);
        } else if node.name.starts_with("Fire") {
            sites.fire.push(node.at.translation);
        }
    }
    let levels = levels.into_iter().map(merge).collect::<Result<Vec<_>, _>>()?;
    let points = levels[0].attribute(Mesh::ATTRIBUTE_POSITION).and_then(|p| p.as_float3()).ok_or("no positions")?;
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    for p in points {
        let p = Vec3::from_array(*p);
        (low, high) = (low.min(p), high.max(p));
    }
    sites.roof = roof(&levels[0], points, low, high);
    // Leaves swing and sails turn outside the resting box.
    let slack = Vec3::new(0.35, 0.05, 0.35);
    let purposes = [Purpose::Colour, Purpose::Normal, Purpose::Data];
    Ok(Baked {
        bounds: Aabb::from_min_max(low - slack, high + slack),
        levels,
        images: std::array::from_fn(|i| prepare(&sources[i], purposes[i], compress)),
        sites,
    })
}

/// The highest thing under the sky in each square of a coarse grid.
fn roof(mesh: &Mesh, points: &[[f32; 3]], low: Vec3, high: Vec3) -> Vec<Vec3> {
    const SIDE: usize = 6;
    let normals = mesh.attribute(Mesh::ATTRIBUTE_NORMAL).and_then(|n| n.as_float3()).unwrap_or_default();
    let mut top: [Option<Vec3>; SIDE * SIDE] = [None; SIDE * SIDE];
    for (p, n) in points.iter().zip(normals) {
        let p = Vec3::from_array(*p);
        let across = (p - low) / (high - low).max(Vec3::splat(1e-3));
        if n[1] < 0.35 || across.y < 0.25 {
            continue;
        }
        let cell = |v: f32| ((v * SIDE as f32) as usize).min(SIDE - 1);
        let best = &mut top[cell(across.z) * SIDE + cell(across.x)];
        if best.is_none_or(|b| b.y < p.y) {
            *best = Some(p);
        }
    }
    // A stride with no factor in common with the grid visits it all, far apart.
    (0..SIDE * SIDE).filter_map(|i| top[(i * 13 + 14) % (SIDE * SIDE)]).collect()
}

/// One mesh with the body and its moving parts. The colour channel, which the
/// textures make unnecessary, tells the vertex shader what turns about where.
fn merge(nodes: Vec<(Node, Vec<Mesh>)>) -> Result<Mesh, String> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut tangents: Vec<[f32; 4]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut parts: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for (node, meshes) in nodes {
        for mesh in meshes {
            let base = positions.len() as u32;
            let read3 = |a| mesh.attribute(a).and_then(|v| v.as_float3());
            let (Some(p), Some(n)) = (read3(Mesh::ATTRIBUTE_POSITION), read3(Mesh::ATTRIBUTE_NORMAL)) else {
                return Err(format!("{} has no normals", node.name));
            };
            let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else {
                return Err(format!("{} has no texture coordinates", node.name));
            };
            let Some(VertexAttributeValues::Float32x4(t)) = mesh.attribute(Mesh::ATTRIBUTE_TANGENT) else {
                return Err(format!("{} has no tangents", node.name));
            };
            let part = match node.name.as_str() {
                "GateLeafL" => 1.0,
                "GateLeafR" => 2.0,
                "Rotor" => {
                    let extent = |axis: usize| {
                        let (low, high) =
                            p.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v[axis]), h.max(v[axis])));
                        high - low
                    };
                    // Sails are a flat wheel facing out; a millstone lies down.
                    if extent(2) < extent(0) * 0.35 { 3.0 } else { 4.0 }
                }
                _ => 0.0,
            };
            let pivot = node.at.translation;
            positions.extend(p.iter().map(|v| node.at.transform_point(Vec3::from_array(*v)).to_array()));
            normals.extend(n.iter().map(|v| (node.at.rotation * Vec3::from_array(*v)).to_array()));
            tangents.extend(t.iter().map(|v| {
                let t = Vec4::from_array(*v);
                (node.at.rotation * t.truncate()).extend(t.w).to_array()
            }));
            uvs.extend_from_slice(uv);
            parts.resize(positions.len(), [pivot.x, pivot.y, pivot.z, part]);
            match mesh.indices() {
                Some(Indices::U16(i)) => indices.extend(i.iter().map(|&i| base + u32::from(i))),
                Some(Indices::U32(i)) => indices.extend(i.iter().map(|&i| base + i)),
                None => return Err(format!("{} is not indexed", node.name)),
            }
        }
    }
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    out.insert_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0f32; 2]; positions.len()]);
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    out.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    out.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    out.insert_attribute(Mesh::ATTRIBUTE_COLOR, parts);
    out.insert_indices(Indices::U32(indices));
    Ok(out)
}

fn collect_baked(
    mut models: ResMut<StructureModels>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StructureMaterial>>,
) {
    for (key, entry) in &mut models.entries {
        let Entry::Baking(task) = entry else { continue };
        let Some(baked) = block_on(poll_once(task)) else { continue };
        *entry = match baked {
            Ok(baked) => {
                let handles: Vec<Handle<Mesh>> = baked.levels.into_iter().map(|m| meshes.add(m)).collect();
                let [colour, normal, data] = baked.images.map(|image| image.map(|image| images.add(image)));
                let mut material = |cut: bool| {
                    materials.add(StructureMaterial {
                        base: StandardMaterial {
                            base_color_texture: colour.clone(),
                            normal_map_texture: normal.clone(),
                            metallic_roughness_texture: data.clone(),
                            occlusion_texture: data.clone(),
                            perceptual_roughness: 1.0,
                            metallic: 1.0,
                            alpha_mode: if cut { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque },
                            cull_mode: if cut { None } else { Some(Face::Back) },
                            double_sided: cut,
                            ..default()
                        },
                        extension: StructureExtension { frame: FRAME_PARAMS, rows: STRUCTURE_ROWS },
                    })
                };
                Entry::Ready(StructureModel {
                    solid: material(false),
                    cut: material(true),
                    levels: std::array::from_fn(|i| handles[i.min(handles.len() - 1)].clone()),
                    bounds: baked.bounds,
                    sites: baked.sites,
                })
            }
            Err(problem) => {
                error!("{key}: {problem}");
                Entry::Absent
            }
        };
    }
}

/// One mesh of a structure, relative to its foot.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub file: String,
    pub at: Transform,
}

const NORTH: u8 = 1;
const EAST: u8 = 1 << 2;
const SOUTH: u8 = 1 << 4;
const WEST: u8 = 1 << 6;

/// Clockwise from north, matching the bits of `links`.
fn quarter(turns: f32) -> Quat {
    Quat::from_rotation_y(-turns * std::f32::consts::FRAC_PI_4)
}

/// A post with a stub toward every neighbour.
fn posts(file: &str, arm: &str, links: u8) -> Vec<Piece> {
    let mut out = vec![Piece { file: file.into(), at: Transform::IDENTITY }];
    for bit in 0..8 {
        if links & 1 << bit == 0 {
            continue;
        }
        let diagonal = bit % 2 == 1;
        let reach = if diagonal { std::f32::consts::SQRT_2 } else { 1.0 };
        // The stub is authored toward +x, which is east, two eighths round.
        let at = Transform::from_rotation(quarter(bit as f32 - 2.0)).with_scale(Vec3::new(reach, 1.0, 1.0));
        out.push(Piece { file: arm.into(), at });
    }
    out
}

/// A cell of wall a tile thick with a walk on top: parapets where it faces
/// open ground, corners where two of those meet.
fn tiles(height: &str, links: u8) -> Vec<Piece> {
    let head = if height == "high" { 1.70 } else { 1.05 };
    let raised = |file: &str, turn: Quat| Piece {
        file: file.into(),
        at: Transform::from_xyz(0.0, head, 0.0).with_rotation(turn),
    };
    let mut out = vec![raised("wall_top", Quat::IDENTITY)];
    // Authored on the south edge and the south-east corner.
    for (i, side) in [SOUTH, WEST, NORTH, EAST].into_iter().enumerate() {
        if links & side == 0 {
            out.push(Piece {
                file: format!("wall_side_{height}"),
                at: Transform::from_rotation(quarter(i as f32 * 2.0)),
            });
        }
    }
    let corners = [(SOUTH, EAST, 3), (SOUTH, WEST, 5), (NORTH, WEST, 7), (NORTH, EAST, 1)];
    for (i, (a, b, diagonal)) in corners.into_iter().enumerate() {
        let turn = quarter(i as f32 * 2.0);
        if links & (a | b) == 0 {
            out.push(Piece { file: format!("wall_corner_{height}"), at: Transform::from_rotation(turn) });
        } else if links & a != 0 && links & b != 0 && links & 1 << diagonal == 0 {
            out.push(raised("wall_inner", turn));
        }
    }
    out
}

impl StructureModels {
    pub fn pieces(&mut self, look: StructureLook, side: Side, links: u8) -> Vec<Piece> {
        let spec = CATALOGUE.structure(look);
        if let Some(height) = &spec.tiles {
            let kit: Vec<String> = TILE_PIECES
                .iter()
                .map(|piece| match *piece {
                    "wall_side" | "wall_corner" => format!("{piece}_{height}"),
                    whole => whole.into(),
                })
                .collect();
            if kit.iter().all(|file| !self.absent(file, side)) {
                return tiles(height, links);
            }
        }
        let file = self.file(look, side);
        match &spec.arm {
            Some(arm) if !self.absent(arm, side) => posts(file, arm, links),
            _ if look == StructureLook::Palisade => posts(file, "wall_arm", links),
            _ => vec![Piece { file: file.into(), at: Transform::IDENTITY }],
        }
    }
}

#[derive(Component)]
pub struct Structure {
    pub draw: StructureDraw,
    row: u32,
    level: usize,
    pieces: Vec<Entity>,
    files: Vec<String>,
    gate: Vec4,
    turn: Vec4,
    pub sites: Sites,
}

#[derive(Component)]
pub struct PieceOf;

/// What is left lying when a building has come down, for footprints of one,
/// two and three tiles.
#[derive(Resource)]
struct Heaps([Handle<Mesh>; 3]);

fn heap(tiles: usize) -> Shape {
    let reach = tiles as f32 * 0.5;
    let mut out = Shape::default();
    let count = 44 * tiles * tiles;
    for i in 0..count as u64 {
        let roll = |salt: u64| seed(i + 1000 * tiles as u64, salt);
        let (round, away) = (roll(1) * std::f32::consts::TAU, roll(2).sqrt());
        let at = Vec3::new(round.sin(), 0.0, round.cos()) * away * reach * 1.02;
        let pile = (1.0 - away * away) * 0.30 * reach.sqrt() + 0.25 * reach * roll(9) * f32::from(away < 0.5);
        let turn = Quat::from_euler(EulerRot::YXZ, roll(3) * 6.3, (roll(4) - 0.5) * 1.2, (roll(5) - 0.5) * 1.2);
        let timber = roll(6) < 0.16;
        let piece = if timber {
            let half = Vec3::new(0.022, 0.022, 0.20 + 0.25 * roll(7));
            solid::block(-half, half, Vec3::new(0.10, 0.065, 0.04), class::TIMBER)
        } else {
            let half = Vec3::new(0.03 + 0.07 * roll(7) * roll(13), 0.025 + 0.035 * roll(8), 0.03 + 0.05 * roll(10));
            solid::block(-half, half, Vec3::new(0.36, 0.285, 0.20) * (0.45 + 0.75 * roll(11)), 0.0)
        };
        out.append(&piece.transformed(Transform::from_translation(at + Vec3::Y * pile * roll(12)).with_rotation(turn)));
    }
    let mound = [(0.0, 0.0), (1.0, 0.0), (0.72, 0.10), (0.38, 0.20), (0.0, 0.24)].map(|(r, y)| (r * reach * 0.98, y * reach.sqrt()));
    let profile: Vec<_> = mound[1..].to_vec();
    out.append(&solid::turned(&profile, 18, Vec3::new(0.21, 0.165, 0.115), 0.0));
    out
}

#[derive(Resource)]
pub struct Town {
    pub structures: HashMap<ActorId, Entity>,
    rows: Rows<StructureRow>,
    seen: u64,
    plans: Vec<StructureDraw>,
}

impl Default for Town {
    fn default() -> Self {
        Self { structures: HashMap::new(), rows: Rows::new(MAX_PIECES), seen: 0, plans: Vec::new() }
    }
}

fn upload(mut town: ResMut<Town>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    town.rows.upload(&STRUCTURE_ROWS, &mut buffers);
}

fn holed(draw: &StructureDraw) -> bool {
    !matches!(draw.stage, Stage::Standing) || draw.health < 0.55
}

fn foot(draw: &StructureDraw) -> Transform {
    Transform::from_translation(draw.at)
        .with_rotation(Quat::from_rotation_y(draw.facing))
        .with_scale(Vec3::splat(CATALOGUE.structure(draw.look).stretch()))
}

fn match_structures(
    mut commands: Commands,
    scene: Res<ActorScene>,
    mut town: ResMut<Town>,
    mut models: ResMut<StructureModels>,
    heaps: Res<Heaps>,
    mut structures: Query<(&mut Structure, &mut Transform)>,
) {
    let fresh = town.seen != scene.revision || town.plans != scene.plans;
    town.seen = scene.revision;
    if town.plans != scene.plans {
        town.plans = scene.plans.clone();
    }
    for draw in scene.structures.iter().chain(&scene.plans) {
        let current = town.structures.get(&draw.id).copied();
        if let Some((mut structure, mut place)) = current.and_then(|e| structures.get_mut(e).ok()) {
            let old = structure.draw;
            let same = old.look == draw.look
                && old.livery.side == draw.livery.side
                && old.links == draw.links
                && holed(&old) == holed(draw)
                && (old.stage == Stage::Rubble) == (draw.stage == Stage::Rubble);
            if same {
                if old != *draw {
                    structure.draw = *draw;
                    place.set_if_neq(foot(draw));
                }
                continue;
            }
            // Build the new shape before taking the old one away.
            let pieces = models.pieces(draw.look, draw.livery.side, draw.links);
            if pieces.iter().any(|p| models.get(&p.file, draw.livery.side).is_none()) {
                continue;
            }
            town.rows.give_back(structure.row);
            commands.entity(current.expect("just looked up")).despawn();
            town.structures.remove(&draw.id);
        } else if current.is_some() {
            continue;
        }
        let side = draw.livery.side;
        let pieces = models.pieces(draw.look, side, draw.links);
        let ready: Option<Vec<StructureModel>> = pieces.iter().map(|p| models.get(&p.file, side).cloned()).collect();
        let Some(ready) = ready else { continue };
        let Some(row) = town.rows.take(StructureRow::default()) else {
            warn_once!("more than {MAX_PIECES} structures at once; the rest are not drawn");
            break;
        };
        let cut = holed(draw);
        let children: Vec<Entity> = pieces
            .iter()
            .zip(&ready)
            .map(|(piece, model)| {
                commands
                    .spawn((
                        PieceOf,
                        Mesh3d(model.levels[1].clone()),
                        MeshMaterial3d(if cut { model.cut.clone() } else { model.solid.clone() }),
                        MeshTag::new(row),
                        model.bounds,
                        NoAutoAabb,
                        piece.at,
                    ))
                    .id()
            })
            .collect();
        let open = f32::from(draw.open);
        let structure = Structure {
            draw: *draw,
            row,
            level: 1,
            pieces: children.clone(),
            files: pieces.into_iter().map(|p| p.file).collect(),
            gate: Vec4::new(open, open, 0.0, SWING),
            turn: Vec4::new(seed(draw.id, 4), 0.0, 0.0, 0.0),
            sites: ready[0].sites.clone(),
        };
        let entity = commands.spawn((structure, foot(draw), Visibility::default())).add_children(&children).id();
        if draw.stage == Stage::Rubble {
            let size = CATALOGUE.structure(draw.look).size.round().clamp(1.0, 3.0) as usize;
            commands.entity(entity).with_child((
                Mesh3d(heaps.0[size - 1].clone()),
                MeshMaterial3d(SHOT_MATERIAL),
                MeshTag::new(0),
            ));
        }
        town.structures.insert(draw.id, entity);
    }
    if !fresh {
        return;
    }
    let present: std::collections::HashSet<_> = scene.structures.iter().chain(&scene.plans).map(|s| s.id).collect();
    let Town { structures: entities, rows, .. } = &mut *town;
    entities.retain(|id, entity| {
        if present.contains(id) {
            return true;
        }
        let Ok((structure, _)) = structures.get(*entity) else { return true };
        rows.give_back(structure.row);
        commands.entity(*entity).despawn();
        false
    });
}

fn animate_structures(
    frame: Res<Frame>,
    lens: Lens,
    mut models: ResMut<StructureModels>,
    mut town: ResMut<Town>,
    mut structures: Query<&mut Structure>,
    mut pieces: Query<&mut Mesh3d, With<PieceOf>>,
) {
    let clock = frame.time.x;
    let eye = lens.eye();
    let since = |start: f32| if clock - start < -1800.0 { clock - start + 3600.0 } else { clock - start };
    for mut structure in &mut structures {
        let structure = &mut *structure;
        let draw = structure.draw;
        let spec = CATALOGUE.structure(draw.look);
        let open = f32::from(draw.open);
        if structure.gate.y != open {
            // A gate caught halfway turns back from where it stands.
            let along = (since(structure.gate.z) / SWING).clamp(0.0, 1.0);
            let now = structure.gate.x + (structure.gate.y - structure.gate.x) * along * along * (3.0 - 2.0 * along);
            structure.gate = Vec4::new(now, open, clock, SWING);
        }
        let working = draw.busy && matches!(draw.stage, Stage::Standing);
        let rate = if working { spec.turn * (0.85 + 0.3 * seed(draw.id, 6)) } else { 0.0 };
        if structure.turn.z != rate || since(structure.turn.y) > 600.0 {
            let gone = structure.turn.x + since(structure.turn.y) * structure.turn.z;
            structure.turn = Vec4::new(gone.fract(), clock, rate, 0.0);
        }
        let (built, flags) = match draw.stage {
            Stage::Plan => (1.0, FLAG_PLAN),
            // The first courses are there as soon as work begins.
            Stage::Rising(done) => (0.2 + 0.799 * done.clamp(0.0, 1.0), 0),
            Stage::Standing => (1.0, 0),
            Stage::Rubble => (1.0, FLAG_RUBBLE),
        };
        let row = StructureRow {
            colour: pack_colour(colour(draw.livery.colour)),
            flags,
            seed: seed(draw.id, 3),
            built,
            damage: if matches!(draw.stage, Stage::Rising(_)) { 0.0 } else { (1.0 - draw.health).clamp(0.0, 1.0) },
            fire: draw.fire,
            head: spec.height / spec.stretch(),
            reach: spec.size * 0.5 / spec.stretch(),
            gate: structure.gate,
            turn: structure.turn,
        };
        town.rows.set(structure.row, row);
        let Some(eye) = eye else { continue };
        let finest = level(eye.pixels(draw.at, spec.size.max(1.6)), BORDERS, structure.level);
        if finest != structure.level {
            structure.level = finest;
            for (entity, file) in structure.pieces.iter().zip(&structure.files) {
                if let (Ok(mut mesh), Some(model)) = (pieces.get_mut(*entity), models.get(file, draw.livery.side)) {
                    mesh.0 = model.levels[finest].clone();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading(piece: &Piece, authored: Vec3) -> Vec3 {
        (piece.at.rotation * authored).round()
    }

    #[test]
    fn a_wall_stub_points_at_the_neighbour_it_joins() {
        for (bit, way) in [(0, Vec3::NEG_Z), (2, Vec3::X), (4, Vec3::Z), (6, Vec3::NEG_X)] {
            let pieces = posts("wall", "wall_arm", 1 << bit);
            assert_eq!(pieces.len(), 2);
            assert_eq!(heading(&pieces[1], Vec3::X), way, "bit {bit}");
        }
        let north_east = &posts("wall", "wall_arm", 1 << 1)[1];
        let tip = north_east.at.transform_point(Vec3::X * 0.5);
        assert!(tip.distance(Vec3::new(0.5, 0.0, -0.5)) < 1e-5, "{tip}");
    }

    #[test]
    fn wall_tiles_put_a_parapet_on_open_edges_and_corners_where_they_meet() {
        let named = |links: u8, name: &str| tiles("low", links).into_iter().filter(|p| p.file == name).collect::<Vec<_>>();
        assert_eq!(named(0, "wall_side_low").len(), 4);
        assert_eq!(named(0, "wall_corner_low").len(), 4);
        // A straight run east to west shows its two long faces.
        let run = named(EAST | WEST, "wall_side_low");
        let mut faces: Vec<_> = run.iter().map(|p| heading(p, Vec3::Z).z).collect();
        faces.sort_by(f32::total_cmp);
        assert_eq!(faces, [-1.0, 1.0]);
        assert!(named(EAST | WEST, "wall_corner_low").is_empty());
        // Turning from east to south leaves one outer corner, north-west, and
        // one inner one, south-east.
        let outer = named(EAST | SOUTH, "wall_corner_low");
        assert_eq!(outer.len(), 1);
        assert_eq!(heading(&outer[0], Vec3::new(1.0, 0.0, 1.0)), Vec3::new(-1.0, 0.0, -1.0));
        let inner = named(EAST | SOUTH, "wall_inner");
        assert_eq!(inner.len(), 1);
        assert_eq!(heading(&inner[0], Vec3::new(1.0, 0.0, 1.0)), Vec3::new(1.0, 0.0, 1.0));
        assert!(named(255, "wall_inner").is_empty() && named(255, "wall_side_low").is_empty());
    }

    #[test]
    fn the_row_is_the_size_the_shader_steps_by() {
        assert_eq!(size_of::<StructureRow>(), 64);
    }

    #[test]
    fn a_gatehouse_becomes_one_mesh_whose_leaves_know_their_hinges() {
        let mut app = super::super::models::tests::asset_app();
        app.finish();
        app.cleanup();
        let handle = load_geometry(app.world().resource::<AssetServer>(), format!("{DIRECTORY}/gatehouse_crusader.glb"));
        let started = std::time::Instant::now();
        while !app.world().resource::<AssetServer>().is_loaded_with_dependencies(&handle) {
            app.update();
            assert!(started.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let mut state = bevy::ecs::system::SystemState::<(Geometry, Res<Assets<Mesh>>)>::new(app.world_mut());
        let (geometry, meshes) = state.get(app.world()).unwrap();
        let nodes = geometry.nodes(&handle).unwrap();
        let read = nodes
            .into_iter()
            .map(|n| {
                let own = n.meshes.iter().map(|m| meshes.get(m).unwrap().clone()).collect();
                (n, own)
            })
            .collect();
        let mesh = merge(read).unwrap();
        let Some(VertexAttributeValues::Float32x4(parts)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!() };
        let hinges = |kind: f32| parts.iter().filter(|p| p[3] == kind).map(|p| p[0]).collect::<Vec<_>>();
        assert!(!hinges(1.0).is_empty() && hinges(1.0).iter().all(|&x| x < -0.4));
        assert!(!hinges(2.0).is_empty() && hinges(2.0).iter().all(|&x| x > 0.4));
        assert!(!hinges(0.0).is_empty());
    }
}
