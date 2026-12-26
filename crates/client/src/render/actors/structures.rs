//! Buildings and walls: one mesh, one material and one batch per type and
//! culture, with everything that differs between two of a kind in a table row.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::gltf::Gltf;
use bevy::image::{ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Face};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use bytemuck::{Pod, Zeroable};
use saladin_bridge::GraphicsQuality;

use super::catalogue::{CATALOGUE, long, man};
use super::figures::seed;
use super::material::{Rows, SHOT_MATERIAL, pack_colour};
use super::models::{Geometry, Node, load_geometry};
use super::scene::{ActorId, ActorScene, Side, Stage, StructureDraw, StructureLook, colour};
use super::shape::{Shape, class, solid};
use super::view::{Lens, level};
use crate::render::core::frame::{FRAME_PARAMS, Frame};
use crate::render::core::quality::ActiveQuality;

const LEVELS: usize = 3;
/// Footprint in pixels below which each coarser mesh takes over.
const BORDERS: [f32; LEVELS - 1] = [190.0, 74.0];
pub const MAX_PIECES: usize = 8192;
const DIRECTORY: &str = "models_v2/packed";
/// Seconds a gate takes to swing.
const SWING: f32 = 1.4;

pub const STRUCTURE_ROWS: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a07");

const FLAG_PLAN: u32 = 1;
const FLAG_LAID: u32 = 2;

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

struct Baked {
    levels: Vec<Mesh>,
    bounds: Aabb,
    sites: Sites,
}

/// Which page of textures each asset is drawn from.
#[derive(serde::Deserialize)]
struct Pack {
    assets: BTreeMap<String, String>,
}

static PACK: LazyLock<Pack> = LazyLock::new(|| {
    let path = crate::asset_root().join(DIRECTORY).join("pages.json");
    let read = std::fs::read(&path).map_err(|e| e.to_string());
    read.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string())).unwrap_or_else(|problem| {
        error!("{}: {problem}", path.display());
        Pack { assets: BTreeMap::new() }
    })
});

/// The asset a name stands for on this side. Great works differ by faith, and
/// what belongs to neither side has one model.
fn asset(name: &str, side: Side) -> Option<String> {
    let great = match side {
        Side::Ayyubid => "madrasa",
        Side::Crusader => "cathedral",
    };
    let name = name.replace("{great}", great);
    [side.key(), "neutral"].map(|of| format!("{name}_{of}")).into_iter().find(|key| PACK.assets.contains_key(key))
}

/// The asset a piece is drawn from, if there is one for this side.
pub fn asset_of(file: &str, side: Side) -> Option<String> {
    asset(file, side)
}

/// The meshes of an asset that were made, finest first.
pub fn mesh_files(asset: &str) -> Vec<String> {
    let all = ["", "_lod1", "_lod2"].map(|level| format!("{DIRECTORY}/meshes/{asset}{level}.glb"));
    all.into_iter().filter(|path| crate::asset_root().join(path).is_file()).collect()
}

fn folder(tier: GraphicsQuality) -> &'static str {
    match tier {
        GraphicsQuality::Low => "low",
        GraphicsQuality::Medium => "medium",
        GraphicsQuality::High => "high",
        GraphicsQuality::Ultra => "ultra",
    }
}

type Maps = [Handle<Image>; 3];

/// Textures shared by everything drawn from them.
struct Page {
    solid: Handle<StructureMaterial>,
    cut: Handle<StructureMaterial>,
    maps: Maps,
    tier: &'static str,
    /// The same page for another tier, on its way in.
    next: Option<(Maps, &'static str)>,
}

fn maps(server: &AssetServer, page: &str, tier: &str) -> Maps {
    ["basecolor_team", "normal", "orm"].map(|map| {
        server
            .load_builder()
            .with_settings(move |settings: &mut ImageLoaderSettings| {
                settings.is_srgb = map == "basecolor_team";
                settings.asset_usage = RenderAssetUsages::RENDER_WORLD;
                settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    mag_filter: ImageFilterMode::Linear,
                    min_filter: ImageFilterMode::Linear,
                    mipmap_filter: ImageFilterMode::Linear,
                    anisotropy_clamp: 8,
                    ..default()
                });
            })
            .load(format!("{DIRECTORY}/{tier}/{page}_{map}.ktx2"))
    })
}

fn wear(base: &mut StandardMaterial, [colour, normal, data]: &Maps) {
    base.base_color_texture = Some(colour.clone());
    base.normal_map_texture = Some(normal.clone());
    base.metallic_roughness_texture = Some(data.clone());
    base.occlusion_texture = Some(data.clone());
}

enum Entry {
    Absent,
    Loading(Vec<Handle<Gltf>>),
    Baking(Task<Result<Baked, String>>),
    Ready(StructureModel),
}

#[derive(Resource, Default)]
pub struct StructureModels {
    entries: HashMap<String, Entry>,
    wanted: Vec<String>,
    pages: HashMap<String, Page>,
    ahead: super::models::Ahead<String>,
}

impl Entry {
    fn done(&self) -> bool {
        matches!(self, Entry::Ready(_) | Entry::Absent)
    }
}

impl StructureModels {
    pub fn get(&mut self, name: &str, side: Side) -> Option<&StructureModel> {
        let key = asset(name, side)?;
        if !self.entries.contains_key(&key) && !self.wanted.contains(&key) {
            self.wanted.push(key.clone());
        }
        match self.entries.get(&key) {
            Some(Entry::Ready(model)) => Some(model),
            _ => None,
        }
    }

    /// The texture page an asset is drawn from and the files it is read from.
    pub fn page(&self, asset: &str) -> Option<(&'static str, Vec<String>)> {
        let name = PACK.assets.get(asset)?;
        let files = self.pages.get(name).map(|page| {
            ["basecolor_team", "normal", "orm"].map(|map| format!("{DIRECTORY}/{}/{name}_{map}.ktx2", page.tier)).into()
        });
        Some((name, files.unwrap_or_default()))
    }

    pub fn settled(&self) -> bool {
        self.wanted.is_empty() && self.entries.iter().all(|(key, e)| self.ahead.is(key) || e.done())
    }
}

pub struct StructuresPlugin;

impl Plugin for StructuresPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "structure.wesl");
        app.add_plugins(MaterialPlugin::<StructureMaterial>::default())
            .init_resource::<ActorScene>()
            .init_resource::<StructureModels>()
            .init_resource::<Town>()
            .add_systems(Update, (start_loads, bake_loaded, collect_baked, follow_tier).chain())
            .add_systems(OnExit(saladin_bridge::Screen::Playing), let_go)
            .add_systems(Update, (match_structures, come_down, animate_structures).chain().in_set(super::ActorSystems::Draw))
            .add_systems(PostUpdate, upload.before(bevy::asset::AssetEventSystems));
        let left = app.world_mut().resource_mut::<Assets<Mesh>>().add(splinters().to_mesh());
        app.insert_resource(Splinters(left));
        let mut buffer = ShaderBuffer::new(vec![StructureRow::default(); MAX_PIECES], RenderAssetUsages::all());
        buffer.label = "structure_rows".into();
        app.world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .insert(&STRUCTURE_ROWS, buffer)
            .expect("a uuid handle always has a slot");
    }
}

fn start_loads(mut models: ResMut<StructureModels>, server: Res<AssetServer>, scene: Res<ActorScene>) {
    let models = &mut *models;
    models.ahead.tell(&scene.sides, || {
        let shown = |asset: &&String| scene.sides.iter().any(|side| asset.ends_with(side.key()));
        PACK.assets.keys().filter(shown).cloned().collect()
    });
    let idle = !models.entries.is_empty() && models.wanted.is_empty() && models.entries.values().all(Entry::done);
    models.wanted.extend(models.ahead.next(idle, |key| models.entries.contains_key(key)));
    for key in models.wanted.drain(..) {
        let levels = mesh_files(&key).into_iter().map(|path| load_geometry(&server, path)).collect();
        models.entries.insert(key, Entry::Loading(levels));
    }
}

/// Art is kept for one match at a time.
fn let_go(mut models: ResMut<StructureModels>) {
    *models = StructureModels::default();
}

/// Brings in the pages of another tier, and changes to them once they are here.
fn follow_tier(
    quality: Res<ActiveQuality>,
    server: Res<AssetServer>,
    mut models: ResMut<StructureModels>,
    mut materials: ResMut<Assets<StructureMaterial>>,
) {
    let tier = folder(quality.tier);
    for (name, page) in &mut models.pages {
        if page.tier == tier {
            page.next = None;
        } else if page.next.as_ref().is_none_or(|(_, coming)| *coming != tier) {
            page.next = Some((maps(&server, name, tier), tier));
        }
        let here = page.next.as_ref().is_some_and(|(maps, _)| maps.iter().all(|map| server.is_loaded_with_dependencies(map)));
        if here && let Some((maps, tier)) = page.next.take() {
            for handle in [&page.solid, &page.cut] {
                if let Some(mut material) = materials.get_mut(handle) {
                    wear(&mut material.base, &maps);
                }
            }
            (page.maps, page.tier) = (maps, tier);
        }
    }
}

fn bake_loaded(
    mut models: ResMut<StructureModels>,
    server: Res<AssetServer>,
    geometry: Geometry,
    meshes: Res<Assets<Mesh>>,
) {
    for (key, entry) in &mut models.entries {
        let Entry::Loading(loading) = entry else { continue };
        if loading.is_empty() || loading.iter().any(|h| server.load_state(h).is_failed()) {
            error!("{key}: its art could not be loaded");
            *entry = Entry::Absent;
            continue;
        }
        if !loading.iter().all(|h| server.is_loaded_with_dependencies(h)) {
            continue;
        }
        let levels: Option<Vec<Vec<(Node, Vec<Mesh>)>>> = loading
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
        let Some(levels) = levels else {
            error!("{key}: its art is not in the expected layout");
            *entry = Entry::Absent;
            continue;
        };
        *entry = Entry::Baking(AsyncComputeTaskPool::get().spawn(async move { bake(levels) }));
    }
}

fn bake(levels: Vec<Vec<(Node, Vec<Mesh>)>>) -> Result<Baked, String> {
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
    Ok(Baked {
        bounds: Aabb::from_min_max(low - slack, high + slack),
        levels,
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
    quality: Res<ActiveQuality>,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StructureMaterial>>,
) {
    let StructureModels { entries, pages, .. } = &mut *models;
    for (key, entry) in entries {
        let Entry::Baking(task) = entry else { continue };
        let name = &PACK.assets[key];
        let page = pages.entry(name.clone()).or_insert_with(|| {
            let tier = folder(quality.tier);
            let maps = maps(&server, name, tier);
            let mut material = |cut: bool| {
                let mut base = StandardMaterial {
                    perceptual_roughness: 1.0,
                    metallic: 1.0,
                    alpha_mode: if cut { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque },
                    cull_mode: if cut { None } else { Some(Face::Back) },
                    double_sided: cut,
                    ..default()
                };
                wear(&mut base, &maps);
                materials.add(StructureMaterial {
                    base,
                    extension: StructureExtension { frame: FRAME_PARAMS, rows: STRUCTURE_ROWS },
                })
            };
            Page { solid: material(false), cut: material(true), maps, tier, next: None }
        });
        if page.maps.iter().any(|map| server.load_state(map).is_failed()) {
            error!("{name}: its textures could not be loaded");
            *entry = Entry::Absent;
            continue;
        }
        if !page.maps.iter().all(|map| server.is_loaded_with_dependencies(map)) {
            continue;
        }
        let Some(baked) = block_on(poll_once(task)) else { continue };
        *entry = match baked {
            Ok(baked) => {
                let handles: Vec<Handle<Mesh>> = baked.levels.into_iter().map(|m| meshes.add(m)).collect();
                Entry::Ready(StructureModel {
                    solid: page.solid.clone(),
                    cut: page.cut.clone(),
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

/// From the middle of a wall to its face, `FACE` in `scripts/art/fort/tiles.py`.
const FACE: f32 = 0.44;
/// How much wider than the pier of a corner that of a bend is.
const BEND: f32 = 1.4;

/// Depth of a parapet.
const RAIL: f32 = 0.13;
/// How far out from the middle of a wall its coping reaches.
pub const LIP: f32 = FACE + 0.045;
/// How far into its tile the end of a slanting walk is squared off.
const PATCH: f32 = FACE - RAIL;

/// Height of the walk along a wall.
fn walk(high: bool) -> f32 {
    CATALOGUE.structure(if high { StructureLook::HighWall } else { StructureLook::Wall }).deck()
}

/// A cell of wall a tile thick with a walk on top: parapets where it faces
/// open ground, corners where two of those meet.
fn tiles(height: &str, links: u8, torn: u8) -> Vec<Piece> {
    let head = walk(height == "high");
    let raised = |file: &str, turn: Quat| Piece {
        file: file.into(),
        at: Transform::from_xyz(0.0, head, 0.0).with_rotation(turn),
    };
    let mut out = vec![raised("wall_top", Quat::IDENTITY)];
    // Authored on the south edge and the south-east corner.
    for (i, side) in [SOUTH, WEST, NORTH, EAST].into_iter().enumerate() {
        if links & side == 0 {
            let end = if torn & side == 0 { "side" } else { "broken" };
            out.push(Piece {
                file: format!("wall_{end}_{height}"),
                at: Transform::from_rotation(quarter(i as f32 * 2.0)),
            });
        }
    }
    let corners = [(SOUTH, EAST, 3), (SOUTH, WEST, 5), (NORTH, WEST, 7), (NORTH, EAST, 1)];
    for (i, (a, b, diagonal)) in corners.into_iter().enumerate() {
        let turn = quarter(i as f32 * 2.0);
        if (links | torn) & (a | b) == 0 {
            out.push(Piece { file: format!("wall_corner_{height}"), at: Transform::from_rotation(turn) });
        } else if links & a != 0 && links & b != 0 && links & 1 << diagonal == 0 {
            out.push(Piece { file: format!("wall_inner_{height}"), at: Transform::from_rotation(turn) });
        }
    }
    out
}

/// The two ways a length of slanting wall leads out of its tile, as directions on
/// the ground with their bits in `links`.
fn ways(links: u8) -> Option<[(Vec2, u8); 2]> {
    let mut of = [(NORTH, Vec2::NEG_Y), (EAST, Vec2::X), (SOUTH, Vec2::Y), (WEST, Vec2::NEG_X)]
        .into_iter()
        .filter(|(bit, _)| links & bit != 0)
        .map(|(bit, way)| (way, bit));
    Some([of.next()?, of.next()?])
}

/// The middle of the line that a length of slanting wall follows, from the middle
/// of its tile, and which way its outer face looks.
pub fn aslant(links: u8) -> Option<(Vec2, Vec2)> {
    let [(a, _), (b, _)] = ways(links)?;
    Some(((a + b) * 0.25, -(a + b).normalize_or_zero()))
}

/// A step in a wall that runs aslant: from the middle of one edge of its tile to
/// the middle of the next, which in a row of them makes one straight line. Where
/// that line meets a wall that runs straight a pier closes the bend.
fn slanting(height: &str, links: u8, bends: u8, drops: u8) -> Vec<Piece> {
    let (Some([(a, one), (b, other)]), Some((middle, out))) = (ways(links), aslant(links)) else { return Vec::new() };
    let head = walk(height == "high");
    let long = std::f32::consts::FRAC_1_SQRT_2;
    // Authored to look south.
    let facing = |way: Vec2| Quat::from_rotation_y(way.x.atan2(way.y));
    let at = |p: Vec2, y: f32| Vec3::new(p.x, y, p.y);
    let mut pieces = vec![Piece {
        file: "wall_top".into(),
        // The walks of its neighbours run in under it.
        at: Transform::from_translation(at(middle, head + 0.005)).with_rotation(facing(out)).with_scale(Vec3::new(long, 1.0, 0.86)),
    }];
    pieces.extend([out, -out].map(|way| Piece {
        file: format!("wall_side_{height}"),
        at: Transform::from_translation(at(middle, 0.0)).with_rotation(facing(way)).with_scale(Vec3::new(long, 1.0, 1.0)),
    }));
    for (way, bit, beside) in [(a, one, -b), (b, other, -a)] {
        if drops & bit != 0 {
            // The line leaves by the middle of that edge, across it at a bend.
            let turn = facing(if bends & bit != 0 { way } else { (way + beside).normalize() });
            let edge = at(way * 0.5, head) - turn * Vec3::new(0.0, 0.0, 0.5);
            pieces.push(Piece { file: "wall_rise".into(), at: Transform::from_translation(edge).with_rotation(turn) });
        }
        if bends & bit != 0 {
            // Squares off the end of the walk against the edge of the tile.
            pieces.push(Piece {
                file: "wall_top".into(),
                at: Transform::from_translation(at(way * (0.5 - PATCH * 0.5), head)).with_rotation(facing(way)).with_scale(Vec3::new(2.0 * (FACE - RAIL), 1.0, PATCH)),
            });
            let toward = (beside + out).normalize();
            // The pier is authored at the south-east corner of a tile.
            let turn = facing(toward) * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_4);
            let pier = Vec3::new(0.392, 0.0, 0.392);
            let wide = Vec3::new(BEND, 1.0, BEND);
            let foot = at(way * 0.5 + toward * 0.36, 0.0) - turn * (pier * wide);
            pieces.push(Piece {
                file: format!("wall_corner_{height}"),
                at: Transform::from_translation(foot).with_rotation(turn).with_scale(wide),
            });
        }
    }
    pieces
}

/// Stakes that run aslant in one row.
fn slanting_stakes(arm: &str, links: u8) -> Vec<Piece> {
    let (Some([(a, _), (b, _)]), Some((middle, _))) = (ways(links), aslant(links)) else { return Vec::new() };
    let half = std::f32::consts::FRAC_1_SQRT_2;
    [a - b, b - a]
        .map(|way| Piece {
            file: arm.into(),
            // Authored toward the east.
            at: Transform::from_xyz(middle.x, 0.0, middle.y)
                .with_rotation(Quat::from_rotation_y(-way.y.atan2(way.x)))
                .with_scale(Vec3::new(half, 1.0, 1.0)),
        })
        .into()
}

/// Stones over the tiles a piece stood on, no two heaps alike.
fn breach(draw: &StructureDraw) -> Vec<Piece> {
    let spec = CATALOGUE.structure(draw.look);
    let (wide, deep) = (spec.size.round() as i32, spec.depth.unwrap_or(spec.size).round() as i32);
    let one = |n: usize, salt: u64| seed(draw.id + n as u64 * 977, salt);
    // A tower comes down higher in the middle than at its edges.
    let tall = 1.0 + 0.45 * (wide * deep - 1) as f32 / 8.0;
    let cells = (0..wide * deep).map(|n| Vec2::new((n % wide) as f32 - (wide - 1) as f32 * 0.5, (n / wide) as f32 - (deep - 1) as f32 * 0.5));
    let between = (1..wide * deep).map(|n| Vec2::new((n as f32 * 2.4).sin() * (wide - 1) as f32, (n as f32 * 2.4).cos() * (deep - 1) as f32) * 0.36);
    cells
        .chain(between)
        .enumerate()
        .map(|(n, middle)| {
            let size = 1.34 * (0.9 + 0.2 * one(n, 22)) * (tall - (tall - 1.0) * middle.length() * 2.0 / wide as f32).max(0.9);
            let at = Transform::from_xyz(middle.x, -0.02, middle.y)
                .with_rotation(Quat::from_rotation_y(one(n, 21) * std::f32::consts::TAU))
                .with_scale(Vec3::splat(size));
            Piece { file: "breach".into(), at }
        })
        .collect()
}

/// Pieces that make a line, or stand in one, fall into a heap that can be
/// crossed. A house leaves its burnt shell.
fn falls_flat(look: StructureLook) -> bool {
    use StructureLook as L;
    let spec = CATALOGUE.structure(look);
    spec.arm.is_some()
        || spec.tiles.is_some()
        || matches!(look, L::Gatehouse | L::Tower | L::GreatTower | L::Stair | L::HighStair | L::Stakes | L::Postern)
}

fn of_timber(look: StructureLook) -> bool {
    matches!(look, StructureLook::Palisade | StructureLook::Stakes)
}

/// The meshes a building is drawn with, and how many at the end of the list
/// are what the masons work on rather than the work itself.
pub fn pieces(draw: &StructureDraw) -> (Vec<Piece>, usize) {
    let spec = CATALOGUE.structure(draw.look);
    let side = draw.livery.side;
    let shared = spec.ruin.as_ref().unwrap_or(&spec.file);
    let whole = |file: String| Piece { file, at: Transform::IDENTITY };
    if draw.stage == Stage::Rubble && falls_flat(draw.look) {
        return (if of_timber(draw.look) { Vec::new() } else { breach(draw) }, 0);
    }
    if let Some(height) = &spec.tiles {
        let mut out = match draw.slant {
            Some(bends) => slanting(height, draw.links, bends, draw.drops),
            None => tiles(height, draw.links, draw.torn),
        };
        if draw.slant.is_none() {
            out.extend([SOUTH, WEST, NORTH, EAST].into_iter().enumerate().filter(|(_, side)| draw.drops & side != 0).map(|(i, _)| Piece {
                file: "wall_rise".into(),
                at: Transform::from_xyz(0.0, walk(height == "high"), 0.0).with_rotation(quarter(i as f32 * 2.0)),
            }));
        }
        // Towers are round or stand back from the edge of their plot, so the wall
        // goes on under them and closes the gap whatever their shape.
        for (root, (x, z)) in draw.roots.into_iter().zip([(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]) {
            if root != 0 {
                out.extend(tiles(height, root, 0).into_iter().map(|mut piece| {
                    piece.at.translation += Vec3::new(x, 0.0, z);
                    piece
                }));
            }
        }
        return (out, 0);
    }
    if let Some(arm) = &spec.arm {
        let out = if draw.slant.is_some() { slanting_stakes(arm, draw.links) } else { posts(&spec.file, arm, draw.links) };
        return (out, 0);
    }
    if draw.stage == Stage::Rubble {
        let burnt = format!("{shared}_burnt");
        if asset(&burnt, side).is_some() {
            return (vec![whole(burnt)], 0);
        }
    }
    let mut out = vec![whole(spec.file.clone())];
    if matches!(draw.stage, Stage::Rising(_)) {
        let frame = format!("{shared}_frame");
        if asset(&frame, side).is_some() {
            out.push(whole(frame));
        }
        let plot = format!("plot_{}", spec.size.round());
        if spec.depth.is_none() && !falls_flat(draw.look) && asset(&plot, side).is_some() {
            // The building's foot is stretched; the plot is cut to size.
            out.push(Piece { file: plot, at: Transform::from_scale(Vec3::splat(1.0 / spec.stretch())) });
        }
    }
    let works = out.len() - 1;
    (out, works)
}

/// Shares of the frame and of the walls that stand when a site is this far on.
fn risen(done: f32) -> (f32, f32) {
    let done = done.clamp(0.0, 1.0);
    ((0.12 + done * 1.8).min(1.0), ((done - 0.25) / 0.75).clamp(0.0, 0.999))
}

#[derive(Component)]
pub struct Structure {
    pub draw: StructureDraw,
    row: u32,
    /// The row of the frame and the plot, while there are any.
    works: Option<u32>,
    level: usize,
    pieces: Vec<Entity>,
    files: Vec<String>,
    gate: Vec4,
    turn: Vec4,
    pub sites: Sites,
}

/// How the shader has a piece at this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Posture {
    /// Radians the left leaf of a gate has swung; the right one goes the other way.
    pub leaf: f32,
    /// Radians its rotor has turned.
    pub rotor: f32,
    /// Height in the file's own space above which nothing is built yet.
    pub top: f32,
}

/// One mesh of a drawn structure.
#[derive(Clone, Copy, Debug)]
pub struct DrawnPiece<'a> {
    pub entity: Entity,
    pub file: &'a str,
    /// Scaffolding or cleared ground, not the building itself.
    pub works: bool,
}

impl Structure {
    /// Share of the walls that stand when the site is this far on.
    fn walls(&self, done: f32) -> f32 {
        // Without a frame the first courses are there as soon as work begins.
        if self.works.is_some() { risen(done).1 } else { 0.2 + 0.799 * done.clamp(0.0, 1.0) }
    }

    /// Height of what one sees of it now: of a site its walls, and no less than
    /// the men at work on it.
    pub fn stands(&self) -> f32 {
        let crest = CATALOGUE.structure(self.draw.look).crest();
        match self.draw.stage {
            Stage::Rising(done) => (crest * self.walls(done)).max(man() * 1.5).min(crest),
            _ => crest,
        }
    }

    pub fn level(&self) -> usize {
        self.level
    }

    /// Its places in the table the shader reads: its own, and its scaffolding's.
    pub fn table_rows(&self) -> (u32, Option<u32>) {
        (self.row, self.works)
    }

    pub fn drawn_pieces(&self) -> impl Iterator<Item = DrawnPiece<'_>> {
        let walls = self.files.len() - pieces(&self.draw).1.min(self.files.len());
        let own = self.pieces.iter().zip(&self.files).enumerate();
        own.map(move |(n, (entity, file))| DrawnPiece { entity: *entity, file, works: n >= walls })
    }
}

#[derive(Component)]
pub struct PieceOf;

/// Broken and charred stakes, what is left of a palisade.
#[derive(Resource)]
struct Splinters(Handle<Mesh>);

fn splinters() -> Shape {
    let mut out = Shape::default();
    for i in 0..26 {
        let roll = |salt: u64| seed(i, salt);
        let at = Vec3::new(roll(1) - 0.5, 0.03 + 0.10 * roll(2), roll(3) - 0.5) * Vec3::new(0.95, 1.0, 0.95);
        let standing = i < 5;
        let turn = if standing {
            Quat::from_euler(EulerRot::YXZ, roll(4) * 6.3, (roll(5) - 0.5) * 0.7, (roll(6) - 0.5) * 0.7)
        } else {
            Quat::from_euler(EulerRot::YXZ, roll(4) * 6.3, 1.45 + 0.2 * roll(5), 0.0)
        };
        let (long, thick) = (if standing { 0.10 + 0.18 * roll(7) } else { 0.14 + 0.40 * roll(7) }, 0.030 + 0.020 * roll(8));
        let profile = [(thick, 0.0), (thick * 0.96, long * 0.8), (thick * 0.4, long), (0.0, long * 1.05)];
        let tone = Vec3::new(0.115, 0.078, 0.050).lerp(Vec3::splat(0.024), roll(9));
        let log = solid::turned(&profile, 7, tone, class::TIMBER);
        out.append(&log.transformed(Transform::from_translation(at).with_rotation(turn)));
    }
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

impl Town {
    /// `works`: of its scaffolding rather than of the building.
    pub fn posture(&self, structure: &Structure, works: bool, clock: f32) -> Option<Posture> {
        let row = self.rows.rows.get(structure.works.filter(|_| works).unwrap_or(structure.row) as usize)?;
        let since = |start: f32| if clock - start < -1800.0 { clock - start + 3600.0 } else { clock - start };
        let along = (since(row.gate.z) / row.gate.w.max(1e-3)).clamp(0.0, 1.0);
        let open = row.gate.x + (row.gate.y - row.gate.x) * along * along * (3.0 - 2.0 * along);
        let turned = (row.turn.x + since(row.turn.y) * row.turn.z).fract();
        Some(Posture {
            leaf: std::f32::consts::FRAC_PI_2 * open,
            rotor: turned * std::f32::consts::TAU,
            // The working edge is ragged; this is its middle.
            top: if row.built < 1.0 { row.built * (row.head + 0.45) - 0.19 } else { f32::INFINITY },
        })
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
    (scene, frame): (Res<ActorScene>, Res<Frame>),
    mut town: ResMut<Town>,
    mut models: ResMut<StructureModels>,
    splinters: Res<Splinters>,
    mut structures: Query<(&mut Structure, &mut Transform)>,
    mut skins: Query<&mut MeshMaterial3d<StructureMaterial>, With<PieceOf>>,
) {
    let fresh = town.seen != scene.revision || town.plans != scene.plans;
    town.seen = scene.revision;
    if town.plans != scene.plans {
        town.plans = scene.plans.clone();
    }
    for draw in scene.structures.iter().chain(&scene.plans) {
        let mut fall = None;
        let current = town.structures.get(&draw.id).copied();
        if let Some((mut structure, mut place)) = current.and_then(|e| structures.get_mut(e).ok()) {
            let old = structure.draw;
            let same = old.look == draw.look
                && old.livery.side == draw.livery.side
                && (old.links, old.torn, old.drops, old.roots, old.slant) == (draw.links, draw.torn, draw.drops, draw.roots, draw.slant)
                && holed(&old) == holed(draw)
                && std::mem::discriminant(&old.stage) == std::mem::discriminant(&draw.stage);
            if same {
                if old != *draw {
                    structure.draw = *draw;
                    place.set_if_neq(foot(draw));
                }
                continue;
            }
            // Build the new shape before taking the old one away.
            let (pieces, _) = pieces(draw);
            if pieces.iter().any(|p| models.get(&p.file, draw.livery.side).is_none()) {
                continue;
            }
            let current = current.expect("just looked up");
            town.structures.remove(&draw.id);
            if draw.stage == Stage::Rubble && matches!(old.stage, Stage::Standing | Stage::Rising(_)) {
                for (piece, file) in structure.pieces.iter().zip(&structure.files) {
                    if let (Ok(mut skin), Some(model)) = (skins.get_mut(*piece), models.get(file, old.livery.side)) {
                        skin.0 = model.cut.clone();
                    }
                }
                let begun = Falling::new(&old, frame.time.x);
                commands.entity(current).insert(begun);
                fall = Some(begun);
            } else {
                town.rows.give_back(structure.row);
                structure.works.into_iter().for_each(|row| town.rows.give_back(row));
                commands.entity(current).despawn();
            }
        } else if current.is_some() {
            continue;
        }
        let side = draw.livery.side;
        let (pieces, works) = pieces(draw);
        let ready: Option<Vec<StructureModel>> = pieces.iter().map(|p| models.get(&p.file, side).cloned()).collect();
        let Some(ready) = ready else { continue };
        let Some(row) = town.rows.take(StructureRow::default()) else {
            warn_once!("more than {MAX_PIECES} structures at once; the rest are not drawn");
            break;
        };
        let second = if works > 0 { town.rows.take(StructureRow::default()) } else { None };
        let first_work = pieces.len() - works;
        let cut = holed(draw);
        let children: Vec<Entity> = pieces
            .iter()
            .zip(&ready)
            .enumerate()
            .map(|(n, (piece, model))| {
                commands
                    .spawn((
                        PieceOf,
                        Mesh3d(model.levels[1].clone()),
                        MeshMaterial3d(if cut { model.cut.clone() } else { model.solid.clone() }),
                        MeshTag::new(second.filter(|_| n >= first_work).unwrap_or(row)),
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
            works: second,
            level: 1,
            pieces: children.clone(),
            files: pieces.into_iter().map(|p| p.file).collect(),
            gate: Vec4::new(open, open, 0.0, SWING),
            turn: Vec4::new(seed(draw.id, 4), 0.0, 0.0, 0.0),
            sites: ready.first().map(|model| model.sites.clone()).unwrap_or_default(),
        };
        let entity = commands.spawn((structure, foot(draw), Visibility::default())).add_children(&children).id();
        if draw.stage == Stage::Rubble && of_timber(draw.look) {
            commands.entity(entity).with_child((Mesh3d(splinters.0.clone()), MeshMaterial3d(SHOT_MATERIAL), MeshTag::new(0)));
        }
        if let Some(fall) = fall.filter(|_| falls_flat(draw.look)) {
            commands.entity(entity).insert(Heaping(fall));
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
        structure.works.into_iter().for_each(|row| rows.give_back(row));
        commands.entity(*entity).despawn();
        false
    });
}

/// Seconds stone groans before it gives.
const GROAN: f32 = 0.35;
/// How far a heap lies under the ground before the wall above it comes down.
const UNDER: f32 = 0.9;

/// A building on its way down. It is drawn until its heap has taken its place.
#[derive(Component, Clone, Copy, Debug)]
pub struct Falling {
    since: f32,
    /// How long a stone takes from its head to the ground.
    seconds: f32,
    head: f32,
    lean: Quat,
}

impl Falling {
    fn new(draw: &StructureDraw, clock: f32) -> Self {
        let head = CATALOGUE.structure(draw.look).height();
        let way = if draw.links & (EAST | WEST) != 0 {
            Vec3::X
        } else if draw.links & (NORTH | SOUTH) != 0 {
            Vec3::Z
        } else {
            Quat::from_rotation_y(seed(draw.id, 31) * std::f32::consts::TAU) * Vec3::X
        };
        let lean = Quat::from_axis_angle(way, (seed(draw.id, 32) - 0.5) * 0.5);
        Self { since: clock, seconds: (2.0 * head / long("gravity")).sqrt(), head, lean }
    }

    fn age(&self, clock: f32) -> f32 {
        let gone = clock - self.since;
        if gone < -1800.0 { gone + 3600.0 } else { gone }
    }

    /// Share of its height gone, as anything falls: slowly, then all at once.
    pub fn down(&self, clock: f32) -> f32 {
        ((self.age(clock) - GROAN) / self.seconds).clamp(0.0, 1.0).powi(2)
    }

    /// What still stands above the ground.
    pub fn standing(&self, clock: f32) -> f32 {
        self.head * (1.0 - self.down(clock))
    }
}

/// The stones that gather under a falling wall.
#[derive(Component)]
struct Heaping(Falling);

fn come_down(
    mut commands: Commands,
    frame: Res<Frame>,
    mut town: ResMut<Town>,
    mut falling: Query<(Entity, &Structure, &Falling, &mut Transform)>,
    mut heaps: Query<(Entity, &Structure, &Heaping, &mut Transform), Without<Falling>>,
) {
    let clock = frame.time.x;
    for (entity, structure, fall, mut place) in &mut falling {
        let down = fall.down(clock);
        if down >= 1.0 {
            town.rows.give_back(structure.row);
            structure.works.into_iter().for_each(|row| town.rows.give_back(row));
            commands.entity(entity).despawn();
            continue;
        }
        let foot = foot(&structure.draw);
        let shake = Vec3::new((clock * 71.0).sin(), 0.0, (clock * 83.0).cos()) * 0.012 * (1.0 - down);
        place.translation = foot.translation + shake - Vec3::Y * fall.head * down;
        place.rotation = Quat::IDENTITY.slerp(fall.lean, down) * foot.rotation;
    }
    for (entity, structure, Heaping(fall), mut place) in &mut heaps {
        let down = fall.down(clock);
        place.translation = structure.draw.at - Vec3::Y * UNDER * (1.0 - down);
        if down >= 1.0 {
            commands.entity(entity).remove::<Heaping>();
        }
    }
}

fn animate_structures(
    frame: Res<Frame>,
    lens: Lens,
    mut models: ResMut<StructureModels>,
    mut town: ResMut<Town>,
    mut structures: Query<(&mut Structure, Option<&Falling>)>,
    mut pieces: Query<(&mut Mesh3d, &mut Transform), (With<PieceOf>, Without<Structure>)>,
) {
    let clock = frame.time.x;
    let eye = lens.eye();
    let since = |start: f32| if clock - start < -1800.0 { clock - start + 3600.0 } else { clock - start };
    for (mut structure, falling) in &mut structures {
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
            Stage::Laid => (1.0, FLAG_LAID),
            Stage::Rising(done) => (structure.walls(done), 0),
            Stage::Standing | Stage::Rubble => (1.0, 0),
        };
        let row = StructureRow {
            colour: pack_colour(colour(draw.livery.colour)),
            flags,
            seed: seed(draw.id, 3),
            built,
            damage: match draw.stage {
                Stage::Rising(_) => 0.0,
                // A ruin is modelled as it stands: only soot is added to it.
                Stage::Rubble => 0.42,
                _ => (1.0 - draw.health).clamp(0.0, 1.0),
            },
            fire: draw.fire,
            head: spec.height() / spec.stretch(),
            reach: spec.size * 0.5 / spec.stretch(),
            gate: structure.gate,
            turn: structure.turn.truncate().extend(falling.map_or(0.0, |fall| fall.down(clock).max(1e-3))),
        };
        town.rows.set(structure.row, row);
        if let (Some(works), Stage::Rising(done)) = (structure.works, draw.stage) {
            town.rows.set(works, StructureRow { built: risen(done).0, ..row });
        }
        let core = match draw.stage {
            // The rubble core is filled level with the courses around it, and
            // that is where the masons stand.
            Stage::Rising(_) => Some((row.built * (row.head + 0.45) - 0.24).min(walk(draw.look == StructureLook::HighWall))),
            // The core has no height of its own to be veiled by, so of a wall
            // marked out it stays under the ground.
            Stage::Laid => Some(-0.2),
            _ => None,
        };
        if let (Some(core), StructureLook::Wall | StructureLook::HighWall) = (core, draw.look) {
            for (entity, file) in structure.pieces.iter().zip(&structure.files) {
                if matches!(file.as_str(), "wall_top" | "wall_rise")
                    && let Ok((_, mut place)) = pieces.get_mut(*entity)
                {
                    place.translation.y = core;
                }
            }
        }
        let Some(eye) = eye else { continue };
        let finest = level(eye.pixels(draw.at, spec.size.max(1.6)), BORDERS, structure.level);
        if finest != structure.level {
            structure.level = finest;
            for (entity, file) in structure.pieces.iter().zip(&structure.files) {
                if let (Ok((mut mesh, _)), Some(model)) = (pieces.get_mut(*entity), models.get(file, draw.livery.side)) {
                    mesh.0 = model.levels[finest].clone();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::scene::Livery;
    use super::*;

    fn heading(piece: &Piece, authored: Vec3) -> Vec3 {
        (piece.at.rotation * authored).round()
    }

    #[test]
    fn a_tower_takes_longer_to_come_down_than_a_house_and_both_gather_speed() {
        let begun = |look| Falling::new(&StructureDraw::new(7, look, Livery::default(), Vec3::ZERO, 0.0), 3599.0);
        let (house, tower) = (begun(StructureLook::House), begun(StructureLook::GreatTower));
        assert!(tower.seconds > house.seconds);
        for fall in [house, tower] {
            let after = |share: f32| fall.down((3599.0 + GROAN + fall.seconds * share).rem_euclid(3600.0));
            assert_eq!(fall.down(3599.0), 0.0);
            assert!(after(0.5) < 0.3, "it dropped at an even pace");
            assert!((after(1.0) - 1.0).abs() < 1e-3 && fall.standing((3599.0 + 60.0) % 3600.0) == 0.0);
        }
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
        let named = |links: u8, name: &str| tiles("low", links, 0).into_iter().filter(|p| p.file == name).collect::<Vec<_>>();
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
        let inner = named(EAST | SOUTH, "wall_inner_low");
        assert_eq!(inner.len(), 1);
        assert_eq!(heading(&inner[0], Vec3::new(1.0, 0.0, 1.0)), Vec3::new(1.0, 0.0, 1.0));
        assert!(named(255, "wall_inner_low").is_empty() && named(255, "wall_side_low").is_empty());
    }

    #[test]
    fn a_walk_that_steps_down_shows_stone_and_not_the_grass() {
        let livery = Livery { side: Side::Crusader, colour: 0 };
        let rises = |links, drops, slant| {
            let draw = StructureDraw { links, drops, slant, ..StructureDraw::new(1, StructureLook::Wall, livery, Vec3::ZERO, 0.0) };
            let edge = |p: Piece| p.at.transform_point(Vec3::Z * 0.5).xz();
            pieces(&draw).0.into_iter().filter(|p| p.file == "wall_rise").map(edge).collect::<Vec<_>>()
        };
        assert!(rises(EAST | WEST, 0, None).is_empty());
        for (slant, links) in [(None, EAST | WEST), (Some(EAST), EAST | SOUTH), (Some(0), EAST | SOUTH)] {
            let at = rises(links, EAST, slant);
            assert_eq!(at.len(), 1, "{slant:?}");
            assert!(at[0].distance(Vec2::new(0.5, 0.0)) < 1e-4, "{slant:?} hangs at {}", at[0]);
        }
    }

    #[test]
    fn every_way_walls_can_meet_has_its_models() {
        for (height, side) in ["low", "high"].into_iter().flat_map(|h| [(h, Side::Ayyubid), (h, Side::Crusader)]) {
            for links in 0..=u8::MAX {
                let aslant = slanting(height, links, links, links);
                for piece in tiles(height, links, 0).into_iter().chain(tiles(height, links, !links)).chain(aslant) {
                    let key = asset(&piece.file, side).unwrap_or_else(|| panic!("nothing called {}", piece.file));
                    assert!(PACK.assets.contains_key(&key), "{key} is on no page");
                }
            }
        }
    }

    #[test]
    fn every_look_has_a_model_and_a_page_on_both_sides() {
        for (look, spec) in &CATALOGUE.structures {
            for side in [Side::Ayyubid, Side::Crusader] {
                let key = asset(&spec.file, side).unwrap_or_else(|| panic!("{look:?}: nothing called {}", spec.file));
                let page = &PACK.assets[&key];
                assert!(crate::asset_root().join(DIRECTORY).join(format!("meshes/{key}.glb")).is_file(), "{key}");
                for tier in ["low", "medium", "high", "ultra"] {
                    assert!(crate::asset_root().join(DIRECTORY).join(format!("{tier}/{page}_orm.ktx2")).is_file(), "{page}");
                }
            }
        }
        assert_eq!(asset("{great}_stage1", Side::Crusader).unwrap(), "cathedral_stage1_crusader");
        assert_eq!(asset("well", Side::Ayyubid).unwrap(), "well_neutral");
    }

    /// Lowest and highest point of a model as it lies on disk, in its own units.
    fn stands(asset: &str) -> (f32, f32) {
        let path = crate::asset_root().join(&mesh_files(asset)[0]);
        let bytes = std::fs::read(&path).unwrap();
        let file = gltf::Gltf::from_slice(&bytes).unwrap();
        let mut span = (f32::MAX, f32::MIN);
        let mut open: Vec<_> = file.scenes().flat_map(|s| s.nodes()).map(|n| (n, Mat4::IDENTITY)).collect();
        while let Some((node, above)) = open.pop() {
            let pose = above * Mat4::from_cols_array_2d(&node.transform().matrix());
            for part in node.mesh().iter().flat_map(|mesh| mesh.primitives()) {
                let bounds = part.bounding_box();
                for corner in 0..8 {
                    let pick = |axis: usize| if corner >> axis & 1 == 0 { bounds.min[axis] } else { bounds.max[axis] };
                    let y = pose.transform_point3(Vec3::new(pick(0), pick(1), pick(2))).y;
                    span = (span.0.min(y), span.1.max(y));
                }
            }
            open.extend(node.children().map(|child| (child, pose)));
        }
        span
    }

    #[test]
    fn the_models_on_disk_were_made_to_the_sizes_in_the_library() {
        let mut wrong = Vec::new();
        for (look, spec) in CATALOGUE.structures.iter().filter(|(_, spec)| spec.height() > 0.0 && spec.tiles.is_none()) {
            for side in [Side::Ayyubid, Side::Crusader] {
                let name = asset(&spec.file, side).unwrap();
                // Flags rise over the roof the table speaks of.
                let ratio = stands(&name).1 * spec.stretch() / spec.crest();
                if !(0.74..1.75).contains(&ratio) {
                    wrong.push(format!("{look:?} {name} stands {ratio:.2} of its height"));
                }
            }
        }
        for (height, high) in [("low", false), ("high", true)] {
            for side in [Side::Ayyubid, Side::Crusader] {
                let of = |file: &str| stands(&asset(file, side).unwrap());
                let (foot, crown) = of(&format!("wall_side_{height}"));
                let look = if high { StructureLook::HighWall } else { StructureLook::Wall };
                let tall = CATALOGUE.structure(look).height();
                if foot > 0.01 || (crown / tall - 1.0).abs() > 0.1 {
                    wrong.push(format!("wall_side_{height} {side:?} runs from {foot:.2} to {crown:.2}, and a wall is {tall:.2}"));
                }
                let (under, over) = of("wall_top");
                if under > 0.01 || walk(high) + over > crown {
                    wrong.push(format!("the {height} {side:?} walk lies {under:.2} to {over:.2} about its deck"));
                }
            }
        }
        assert!(wrong.is_empty(), "bake the art again (scripts/art/bake.py), it is not to scale:\n{}", wrong.join("\n"));
    }

    #[test]
    fn a_site_shows_its_plot_then_its_frame_then_its_walls() {
        let livery = crate::render::actors::scene::Livery { side: Side::Crusader, colour: 0 };
        let draw = |look, stage| StructureDraw { stage, ..StructureDraw::new(1, look, livery, Vec3::ZERO, 0.0) };
        let named = |look, stage| pieces(&draw(look, stage)).0.into_iter().map(|p| p.file).collect::<Vec<_>>();
        assert_eq!(named(StructureLook::Bakery, Stage::Rising(0.5)), ["bakery", "bakery_frame", "plot_2"]);
        assert_eq!(named(StructureLook::Bakery, Stage::Standing), ["bakery"]);
        assert_eq!(named(StructureLook::Bakery, Stage::Rubble), ["bakery_burnt"]);
        for (look, ground) in [(StructureLook::Gatehouse, "gatehouse"), (StructureLook::GreatTower, "great_tower")] {
            let (wide, deep) = saladin_sim::scale::ground(ground);
            let heaps = named(look, Stage::Rubble);
            assert!(heaps.iter().all(|f| f == "breach"), "it can be crossed");
            assert_eq!(heaps.len() as i32, wide * deep * 2 - 1, "a heap to every tile and one between");
        }
        let torn = StructureDraw { torn: EAST, links: WEST, ..draw(StructureLook::Wall, Stage::Standing) };
        let files: Vec<_> = pieces(&torn).0.into_iter().map(|p| p.file).collect();
        assert_eq!(files.iter().filter(|f| *f == "wall_broken_low").count(), 1);
        assert!(!files.contains(&"wall_corner_low".to_owned()), "no pier is left standing where a wall was torn");
        let (frame, walls) = risen(0.4);
        assert!(frame > walls && risen(0.0).1 == 0.0 && risen(1.0).0 == 1.0);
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
        let handle = load_geometry(app.world().resource::<AssetServer>(), format!("{DIRECTORY}/meshes/gatehouse_crusader.glb"));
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
