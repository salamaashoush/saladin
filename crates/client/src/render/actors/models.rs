//! Loads the art through the asset server, binds it to its rig, thins it into
//! levels of detail and keeps the result.

use std::collections::HashMap;

use bevy::asset::{AssetPath, RenderAssetUsages};
use bevy::camera::primitives::Aabb;
use bevy::gltf::{Gltf, GltfLoaderSettings, GltfMesh, GltfNode};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};

use super::catalogue::{CATALOGUE, FigureSpec, Kit};
use super::clips::Motion;
use super::rig::{self, Part, Skeleton, bone, man};
use super::scene::{FigureLook, Good, Side};
use super::shape::{Shape, Vertex, class, solid};
use super::simplify::simplify;

pub const LEVELS: usize = 4;
const FIGURE_TRIANGLES: [usize; LEVELS] = [7000, 1700, 560, 190];
/// For every tool and load together; at most two of them show at once.
const KIT_TRIANGLES: [usize; LEVELS] = [2600, 1100, 520, 260];
const PROP_TRIANGLES: [usize; LEVELS] = [9000, 2600, 800, 240];
/// Class of a shield's painted face; its detail coordinates are the device's.
/// Class of ring mail.
const MAIL: f32 = 6.0;
pub const BLAZON: f32 = 8.0;

/// Bits of `FLAG_PARTS`, one-based like `Vertex::part`.
pub mod kit {
    use super::Good;
    pub const AXE: u8 = 1;
    pub const PICK: u8 = 2;
    pub const SICKLE: u8 = 3;
    pub const HAMMER: u8 = 4;
    pub fn good(good: Good) -> u8 {
        5 + good as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Figure(FigureLook, Side),
    Prop(&'static str),
}

#[derive(Clone, Debug)]
pub struct Model {
    pub levels: [Handle<Mesh>; LEVELS],
    pub bounds: Aabb,
    /// World size of one rig unit; for scenery, its height.
    pub unit: f32,
}

struct Baked {
    levels: [Shape; LEVELS],
    unit: f32,
}

enum Entry {
    Loading(Vec<Handle<Gltf>>),
    Baking(Task<Result<Baked, String>>),
    Ready(Model),
    Failed,
}

#[derive(Resource, Default)]
pub struct Models {
    entries: HashMap<Key, Entry>,
    wanted: Vec<Key>,
}

impl Models {
    fn get(&mut self, key: Key) -> Option<&Model> {
        if !self.entries.contains_key(&key) && !self.wanted.contains(&key) {
            self.wanted.push(key);
        }
        match self.entries.get(&key) {
            Some(Entry::Ready(model)) => Some(model),
            _ => None,
        }
    }

    /// The model, or `None` until it has loaded. Asking starts the load.
    pub fn figure(&mut self, look: FigureLook, side: Side) -> Option<&Model> {
        self.get(Key::Figure(look, side))
    }

    pub fn prop(&mut self, name: &'static str) -> Option<&Model> {
        self.get(Key::Prop(name))
    }

    pub fn settled(&self) -> bool {
        self.wanted.is_empty() && self.entries.values().all(|e| matches!(e, Entry::Ready(_) | Entry::Failed))
    }
}

/// Keeps geometry on the CPU: it becomes something else before the GPU sees it.
pub fn load_geometry(server: &AssetServer, path: impl Into<AssetPath<'static>>) -> Handle<Gltf> {
    server
        .load_builder()
        .with_settings(|settings: &mut GltfLoaderSettings| {
            settings.load_meshes = RenderAssetUsages::MAIN_WORLD;
            settings.load_materials = RenderAssetUsages::empty();
            settings.load_cameras = false;
            settings.load_lights = false;
            settings.load_animations = false;
        })
        .load(path)
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct Geometry<'w> {
    pub gltfs: Res<'w, Assets<Gltf>>,
    pub nodes: Res<'w, Assets<GltfNode>>,
    pub gltf_meshes: Res<'w, Assets<GltfMesh>>,
}

pub struct Node {
    pub name: String,
    pub at: Transform,
    pub meshes: Vec<Handle<Mesh>>,
}

/// Blender numbers duplicate names; the number means nothing here.
fn plain(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, digits)) if digits.bytes().all(|b| b.is_ascii_digit()) => stem.into(),
        _ => name.into(),
    }
}

impl Geometry<'_> {
    pub fn nodes(&self, handle: &Handle<Gltf>) -> Option<Vec<Node>> {
        let gltf = self.gltfs.get(handle)?;
        let mut children = Vec::new();
        for node in &gltf.nodes {
            children.extend(self.nodes.get(node)?.children.iter().map(Handle::id));
        }
        let mut out = Vec::new();
        let roots = gltf.nodes.iter().filter(|n| !children.contains(&n.id()));
        let mut open: Vec<_> = roots.map(|n| (n.clone(), Transform::IDENTITY)).collect();
        while let Some((handle, parent)) = open.pop() {
            let node = self.nodes.get(&handle)?;
            let at = parent * node.transform;
            open.extend(node.children.iter().map(|c| (c.clone(), at)));
            let meshes = match &node.mesh {
                Some(mesh) => self.gltf_meshes.get(mesh)?.primitives.iter().map(|p| p.mesh.clone()).collect(),
                None => Vec::new(),
            };
            out.push(Node { name: plain(&node.name), at, meshes });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Some(out)
    }
}

fn parts(nodes: Vec<Node>, meshes: &Assets<Mesh>) -> Option<Vec<Part>> {
    let mut out = Vec::new();
    for node in nodes {
        for mesh in &node.meshes {
            out.push(Part {
                name: node.name.clone(),
                pivot: node.at.translation,
                shape: Shape::from_mesh(meshes.get(mesh)?)?.transformed(node.at),
            });
        }
    }
    Some(out)
}

pub struct ModelsPlugin;

impl Plugin for ModelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Models>().add_systems(Update, (start_loads, bake_loaded, collect_baked).chain());
    }
}

fn start_loads(mut models: ResMut<Models>, server: Res<AssetServer>) {
    let models = &mut *models;
    for key in models.wanted.drain(..) {
        let files = match key {
            Key::Figure(look, side) => {
                let spec = CATALOGUE.figure(look);
                let mut files = vec![spec.file(side)];
                files.extend(spec.join.iter().cloned());
                files.extend(spec.lend(side));
                if spec.kit == Kit::Worker {
                    files.extend(["tool_axe", "tool_pick", "tool_sickle"].map(|t| format!("models/props/{t}")));
                }
                files
            }
            Key::Prop(name) => vec![format!("models/props/{name}")],
        };
        let handles = files.into_iter().map(|file| load_geometry(&server, format!("{file}.glb"))).collect();
        models.entries.insert(key, Entry::Loading(handles));
    }
}

fn bake_loaded(mut models: ResMut<Models>, server: Res<AssetServer>, geometry: Geometry, meshes: Res<Assets<Mesh>>) {
    for (key, entry) in &mut models.entries {
        let Entry::Loading(handles) = entry else { continue };
        if handles.iter().any(|h| server.load_state(h).is_failed()) {
            error!("{key:?}: its art could not be loaded");
            *entry = Entry::Failed;
            continue;
        }
        if !handles.iter().all(|h| server.is_loaded_with_dependencies(h)) {
            continue;
        }
        let files: Option<Vec<_>> =
            handles.iter().map(|h| geometry.nodes(h).and_then(|nodes| parts(nodes, &meshes))).collect();
        let Some(files) = files else {
            error!("{key:?}: its geometry is not in the expected layout");
            *entry = Entry::Failed;
            continue;
        };
        let key = *key;
        *entry = Entry::Baking(AsyncComputeTaskPool::get().spawn(async move {
            match key {
                Key::Figure(look, _) => bake_figure(CATALOGUE.figure(look), files),
                Key::Prop(_) => Ok(bake_prop(files)),
            }
        }));
    }
}

fn collect_baked(mut models: ResMut<Models>, mut meshes: ResMut<Assets<Mesh>>) {
    for (key, entry) in &mut models.entries {
        let Entry::Baking(task) = entry else { continue };
        let Some(baked) = block_on(poll_once(task)) else { continue };
        *entry = match baked {
            Ok(baked) => {
                let (low, high) = baked.levels[0].bounds();
                // Limbs, lances and wings leave the resting box.
                let slack = if matches!(key, Key::Figure(..)) { Vec3::splat(0.45 * baked.unit.max(0.6)) } else { Vec3::ZERO };
                Entry::Ready(Model {
                    levels: baked.levels.map(|shape| meshes.add(shape.to_mesh())),
                    bounds: Aabb::from_min_max(low - slack, high + slack),
                    unit: baked.unit,
                })
            }
            Err(problem) => {
                error!("{key:?}: {problem}");
                Entry::Failed
            }
        };
    }
}

fn levels(full: Shape, targets: [usize; LEVELS]) -> [Shape; LEVELS] {
    let first = simplify(&full, targets[0]);
    let second = simplify(&first, targets[1]);
    let third = simplify(&second, targets[2]);
    let fourth = simplify(&third, targets[3]);
    [first, second, third, fourth]
}

fn bake_prop(files: Vec<Vec<Part>>) -> Baked {
    let mut shape = Shape::default();
    for part in files.into_iter().flatten() {
        shape.append(&part.shape.map(|v| {
            v.livery = 0.0;
            if v.class == 0.0 && v.color.y > v.color.x * 1.08 && v.color.y > v.color.z * 1.25 {
                v.class = class::FOLIAGE;
            }
        }));
    }
    crown(&mut shape);
    let height = shape.bounds().1.y.max(0.05);
    let (solid, leaves) = foliage(&shape);
    if leaves.len() < MANY_LEAVES {
        return Baked { levels: levels(shape, PROP_TRIANGLES), unit: height };
    }
    let mut out = levels(solid, PROP_TRIANGLES.map(|n| n / 3));
    for (level, target) in out.iter_mut().zip(PROP_TRIANGLES) {
        level.append(&thinned(&leaves, target));
    }
    Baked { levels: out, unit: height }
}

/// Below this a loose piece is a detail, not a crown.
const MANY_LEAVES: usize = 30;
const LEAF_TRIANGLES: usize = 48;

/// Separates small loose pieces from everything joined up. Collapsing edges
/// shrinks a leaf to nothing, so crowns are thinned by the leaf instead.
fn foliage(shape: &Shape) -> (Shape, Vec<Shape>) {
    let mut seats = HashMap::new();
    let mut parent: Vec<usize> = (0..shape.vertices.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (i, v) in shape.vertices.iter().enumerate() {
        let seat = (v.position * 4096.0).round().as_ivec3();
        let first = *seats.entry(seat).or_insert(i);
        let (a, b) = (root(&mut parent, first), root(&mut parent, i));
        parent[b] = a;
    }
    for t in shape.indices.chunks_exact(3) {
        for k in 1..3 {
            let (a, b) = (root(&mut parent, t[0] as usize), root(&mut parent, t[k] as usize));
            parent[b] = a;
        }
    }
    let mut pieces: std::collections::BTreeMap<usize, Vec<u32>> = default();
    for t in shape.indices.chunks_exact(3) {
        pieces.entry(root(&mut parent, t[0] as usize)).or_default().extend(t);
    }
    let cut = |indices: &[u32]| {
        let mut out = Shape::default();
        let mut seen = HashMap::new();
        for &i in indices {
            let at = *seen.entry(i).or_insert_with(|| {
                out.vertices.push(shape.vertices[i as usize]);
                out.vertices.len() as u32 - 1
            });
            out.indices.push(at);
        }
        out
    };
    let mut solid = Shape::default();
    let mut leaves = Vec::new();
    for indices in pieces.values() {
        if indices.len() / 3 <= LEAF_TRIANGLES { leaves.push(cut(indices)) } else { solid.append(&cut(indices)) }
    }
    (solid, leaves)
}

/// As many leaves as the budget allows, each grown to cover for the missing.
fn thinned(leaves: &[Shape], triangles: usize) -> Shape {
    let total: usize = leaves.iter().map(Shape::triangles).sum();
    let share = (triangles as f32 / total as f32).min(1.0);
    let grow = (1.0 / share).sqrt().min(2.6);
    let mut out = Shape::default();
    for (i, leaf) in leaves.iter().enumerate() {
        if super::figures::seed(i as u64, 77) > share {
            continue;
        }
        let (low, high) = leaf.bounds();
        let middle = (low + high) * 0.5;
        out.append(&leaf.clone().map(|v| v.position = middle + (v.position - middle) * grow));
    }
    out
}

/// Leaves lit one by one glitter; lit as one rounded mass they read as a tree.
fn crown(shape: &mut Shape) {
    let green = |v: &&mut super::shape::Vertex| v.class == class::FOLIAGE;
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    for v in shape.vertices.iter_mut().filter(green) {
        (low, high) = (low.min(v.position), high.max(v.position));
    }
    let heart = Vec3::new((low.x + high.x) * 0.5, low.y + (high.y - low.y) * 0.25, (low.z + high.z) * 0.5);
    for v in shape.vertices.iter_mut().filter(green) {
        let out = (v.position - heart).normalize_or(Vec3::Y);
        v.normal = v.normal.lerp(out, 0.65).normalize_or(out);
    }
}

fn bake_figure(spec: &FigureSpec, files: Vec<Vec<Part>>) -> Result<Baked, String> {
    let skeleton = spec.motion.skeleton();
    let mut files = files.into_iter();
    let mut own = files.next().ok_or("no file")?;
    for _ in &spec.join {
        own.extend(files.next().into_iter().flatten());
    }
    let mut lent = Shape::default();
    let lender = if spec.lend(Side::Ayyubid).is_some() { files.next() } else { None };
    let mut bound = rig::assemble(skeleton, own)?;
    if let Some(lender) = lender {
        let weapons = rig::assemble(skeleton, lender)?;
        lent = held_only(weapons.shape).transformed(Transform::from_scale(Vec3::splat(bound.unit / weapons.unit)));
    }
    bound.shape.append(&lent);
    if matches!(skeleton, Skeleton::Foot | Skeleton::Mounted) && spec.tunic > 0.0 {
        surcoat(&mut bound.shape, skeleton, bound.unit);
    }
    dress(&mut bound.shape, spec, skeleton, bound.unit);
    let mut levels = levels(bound.shape, FIGURE_TRIANGLES);
    if spec.kit == Kit::Worker {
        let tools: Vec<_> = files.map(|parts| bake_prop(vec![parts]).levels[0].clone()).collect();
        let kits = self::levels(worker_kit(tools, bound.unit), KIT_TRIANGLES);
        for (level, kit) in levels.iter_mut().zip(&kits) {
            level.append(kit);
        }
    }
    Ok(Baked { levels, unit: bound.unit })
}

/// Lays dyed cloth over the mail of the trunk, so a man in armour still shows
/// whose he is from above. Whole triangles change: a surface class must never
/// blend across one.
fn surcoat(shape: &mut Shape, skeleton: Skeleton, unit: f32) {
    let lift = if skeleton == Skeleton::Mounted { man::SADDLE } else { 0.0 };
    let mut covered = HashMap::new();
    for t in 0..shape.indices.len() / 3 {
        let corners: [u32; 3] = std::array::from_fn(|k| shape.indices[t * 3 + k]);
        let trunk = corners.iter().all(|&i| {
            let v = &shape.vertices[i as usize];
            let y = v.position.y / unit - lift;
            let bone = usize::from(if v.weight >= 0.5 { v.bones[0] } else { v.bones[1] });
            v.class == MAIL && (bone <= bone::CHEST || bone::THIGH.contains(&bone)) && (0.30..0.815).contains(&y)
        });
        if !trunk {
            continue;
        }
        for (k, i) in corners.into_iter().enumerate() {
            shape.indices[t * 3 + k] = *covered.entry(i).or_insert_with(|| {
                let mut v = shape.vertices[i as usize];
                v.class = class::CLOTH;
                v.color = Vec3::splat(0.40);
                shape.vertices.push(v);
                shape.vertices.len() as u32 - 1
            });
        }
    }
}

fn held_only(shape: Shape) -> Shape {
    let held = |i: &u32| bone::HELD.contains(&usize::from(shape.vertices[*i as usize].bones[0]));
    let indices = shape.indices.chunks_exact(3).filter(|t| t.iter().all(held)).flatten().copied().collect();
    Shape { indices, vertices: shape.vertices }
}

/// How far cloth stands off what it covers, in rig units.
const CLOTH_EASE: f32 = 0.008;

/// Lifts cloth clear of the mail and hide it was modelled flush against, along
/// normals shared by every corner in one place so that seams stay shut.
fn loosen(shape: &mut Shape, by: f32) {
    let seat = |v: &Vertex| (v.position * 4096.0).round().as_ivec3();
    let mut outward: HashMap<IVec3, Vec3> = HashMap::new();
    let cloth = |v: &&mut Vertex| v.class == class::CLOTH && !bone::HELD.contains(&usize::from(v.bones[0]));
    for v in shape.vertices.iter_mut().filter(cloth) {
        *outward.entry(seat(v)).or_default() += v.normal;
    }
    for v in shape.vertices.iter_mut().filter(cloth) {
        v.position += outward[&seat(v)].normalize_or_zero() * by;
    }
}

/// Marks which cloth is dyed in the owner's colour and gives shields a face.
fn dress(shape: &mut Shape, spec: &FigureSpec, skeleton: Skeleton, unit: f32) {
    let lift = if skeleton == Skeleton::Mounted { man::SADDLE } else { 0.0 };
    let shield = matches!(spec.motion, Motion::Spear | Motion::Sword | Motion::Lance | Motion::Sabre);
    let man_ = matches!(skeleton, Skeleton::Foot | Skeleton::Mounted);
    if man_ {
        loosen(shape, CLOTH_EASE * unit);
    }
    for v in &mut shape.vertices {
        v.detail = v.position / unit;
        let dominant = usize::from(if v.weight >= 0.5 { v.bones[0] } else { v.bones[1] });
        let trim = v.livery > 0.0;
        if man_ && dominant >= bone::MOUNT {
            if v.class == class::CLOTH || (v.class == class::LEATHER && dominant == bone::MOUNT && spec.caparison > 0.8) {
                v.livery = spec.caparison;
                v.class = class::CLOTH;
            }
            continue;
        }
        if man_ && dominant == bone::HELD[0] && shield {
            if v.normal.x > 0.35 && v.class != class::METAL {
                v.class = BLAZON;
                v.livery = 1.0;
                v.color = Vec3::splat(0.42);
                let from = v.position / unit - man::PALM - Vec3::Y * lift;
                v.detail = Vec3::new(from.z / 0.215, (from.y - 0.07) / 0.215, 0.0);
            }
            continue;
        }
        if v.class != class::CLOTH {
            continue;
        }
        let y = v.position.y / unit - lift;
        let body = dominant <= bone::CHEST || bone::THIGH.contains(&dominant) && y > 0.33;
        v.livery = if trim {
            1.0
        } else if !man_ || body && y < 0.87 {
            spec.tunic
        } else if bone::ARM.contains(&dominant) {
            spec.tunic * 0.8
        } else {
            0.0
        };
    }
}

fn worker_kit(tools: Vec<Shape>, unit: f32) -> Shape {
    let mut out = Shape::default();
    let palm = Vec3::new(-man::PALM.x, man::PALM.y, man::PALM.z) * unit;
    let mut hold = |tool: Shape, part: u8| {
        out.append(&tool.transformed(Transform::from_translation(palm)).map(|v| {
            v.bones = [bone::HELD[1] as u8; 2];
            v.part = part;
            v.detail = v.position / unit;
        }));
    };
    let ids = [kit::AXE, kit::PICK, kit::SICKLE];
    for (tool, part) in tools.into_iter().zip(ids) {
        hold(tool, part);
    }
    let wood = Vec3::new(0.24, 0.13, 0.06);
    let mut hammer = solid::rod(Vec3::NEG_Y * 0.05, Vec3::Y * 0.17, 0.011, 6, wood, class::TIMBER);
    hammer.append(&solid::block(Vec3::new(-0.022, 0.15, -0.05), Vec3::new(0.022, 0.20, 0.055), Vec3::splat(0.1), class::METAL));
    hold(hammer, kit::HAMMER);
    for (good, load) in loads() {
        out.append(&load.map(|v| {
            v.bones = [bone::LOAD as u8; 2];
            v.part = kit::good(good);
            v.detail = v.position / unit + Vec3::Y;
        }));
    }
    out
}

/// What a porter has on his shoulder, around the point where it rests.
fn loads() -> Vec<(Good, Shape)> {
    let v = Vec3::new;
    let bark = v(0.17, 0.10, 0.055);
    let cut = v(0.55, 0.38, 0.20);
    let iron = v(0.16, 0.17, 0.19);
    let logs = {
        let mut out = Shape::default();
        for (x, y, r) in [(-0.035, 0.035, 0.034), (0.035, 0.036, 0.031), (0.0, 0.092, 0.032)] {
            out.append(&solid::rod(v(x, y, -0.28), v(x, y, 0.30), r, 9, bark, class::TIMBER));
            for (end, face) in [(-0.281, -1.0), (0.301, 1.0)] {
                let turn = Quat::from_rotation_x(face * std::f32::consts::FRAC_PI_2);
                let disc = solid::turned(&[(r * 0.92, 0.0), (0.0, 0.001)], 9, cut, class::TIMBER);
                out.append(&disc.transformed(Transform::from_xyz(x, y, end).with_rotation(turn)));
            }
        }
        out
    };
    let sack = |colour: Vec3| {
        let profile = [(0.0, 0.0), (0.085, 0.015), (0.105, 0.07), (0.09, 0.14), (0.045, 0.185), (0.03, 0.20), (0.05, 0.225), (0.0, 0.225)];
        solid::turned(&profile, 12, colour, class::CLOTH).transformed(
            Transform::from_xyz(0.0, 0.065, -0.10)
                .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
                .with_scale(v(1.0, 1.0, 0.72)),
        )
    };
    let basket = |heap: Vec3| {
        let weave = v(0.36, 0.22, 0.09);
        let mut out = solid::turned(&[(0.0, 0.0), (0.075, 0.0), (0.11, 0.11), (0.10, 0.11), (0.095, 0.09)], 12, weave, class::TIMBER);
        out.append(&solid::turned(&[(0.10, 0.085), (0.07, 0.135), (0.0, 0.155)], 10, heap, 0.0));
        out
    };
    let ingots = {
        let mut out = Shape::default();
        for (y, x) in [(0.0, -0.035), (0.0, 0.035), (0.045, 0.0)] {
            out.append(&solid::block(v(x - 0.03, y, -0.13), v(x + 0.03, y + 0.042, 0.13), iron, class::METAL));
        }
        out
    };
    let bundle = {
        let mut out = Shape::default();
        for (i, x) in [-0.03f32, -0.01, 0.01, 0.03].into_iter().enumerate() {
            let y = 0.03 + 0.012 * (i % 2) as f32;
            out.append(&solid::rod(v(x, y, -0.45), v(x * 0.7, y, 0.42), 0.009, 5, v(0.30, 0.18, 0.08), class::TIMBER));
            let head = solid::turned(&[(0.018, 0.0), (0.0, 0.09)], 4, Vec3::splat(0.35), class::METAL);
            let turn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            out.append(&head.transformed(Transform::from_xyz(x * 0.7, y, 0.42).with_rotation(turn)));
        }
        out
    };
    let jar = solid::turned(
        &[(0.0, 0.0), (0.05, 0.0), (0.088, 0.07), (0.08, 0.14), (0.035, 0.175), (0.042, 0.20), (0.0, 0.20)],
        12,
        v(0.10, 0.045, 0.025),
        0.0,
    );
    let block = solid::block(v(-0.075, 0.0, -0.11), v(0.075, 0.125, 0.11), v(0.42, 0.37, 0.29), 0.0);
    vec![
        (Good::Wood, logs),
        (Good::Stone, block),
        (Good::Iron, ingots),
        (Good::Gold, basket(v(0.80, 0.48, 0.10))),
        (Good::Grain, basket(v(0.66, 0.45, 0.13))),
        (Good::Flour, sack(v(0.62, 0.55, 0.42))),
        (Good::Food, basket(v(0.45, 0.20, 0.08))),
        (Good::Arms, bundle),
        (Good::Pitch, jar),
    ]
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Everything the art loads through, without a window or a GPU.
    pub fn asset_app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin { file_path: crate::asset_root().to_string_lossy().into_owned(), ..default() },
            bevy::mesh::MeshPlugin,
            bevy::image::ImagePlugin::default(),
            bevy::world_serialization::WorldSerializationPlugin,
            bevy::gltf::GltfPlugin::default(),
        ))
        .init_asset::<StandardMaterial>();
        app
    }

    #[test]
    fn every_figure_and_prop_loads_binds_and_thins() {
        let mut app = asset_app();
        app.add_plugins(ModelsPlugin);
        app.finish();
        app.cleanup();
        let figures = [
            FigureLook::Settler, FigureLook::Levy, FigureLook::Sergeant, FigureLook::SpearGuard, FigureLook::Archer,
            FigureLook::Crossbowman, FigureLook::Naffatun, FigureLook::Priest, FigureLook::Knight,
            FigureLook::Turcopole, FigureLook::Turkmen, FigureLook::Mamluk, FigureLook::Ram, FigureLook::Mangonel,
            FigureLook::Barge, FigureLook::Skiff, FigureLook::Deer, FigureLook::Boar, FigureLook::Gull,
        ];
        let mut models = app.world_mut().resource_mut::<Models>();
        for look in figures {
            for side in [Side::Ayyubid, Side::Crusader] {
                models.figure(look, side);
            }
        }
        for name in CATALOGUE.props.keys() {
            models.prop(name);
        }
        let started = std::time::Instant::now();
        while !app.world().resource::<Models>().settled() {
            app.update();
            assert!(started.elapsed().as_secs() < 240, "the art never finished loading");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let models = app.world().resource::<Models>();
        let meshes = app.world().resource::<Assets<Mesh>>();
        let count = |mesh: &Handle<Mesh>| meshes.get(mesh).and_then(Mesh::indices).map_or(0, |i| i.len() / 3);
        for (key, entry) in &models.entries {
            let Entry::Ready(model) = entry else { panic!("{key:?} failed") };
            let triangles = model.levels.each_ref().map(count);
            assert!(triangles[0] > 0, "{key:?} is empty");
            assert!(triangles.windows(2).all(|t| t[1] <= t[0]), "{key:?} {triangles:?}");
            if let Key::Figure(look, _) = key {
                assert!(triangles[3] < 1600, "{key:?} {triangles:?}");
                if CATALOGUE.figure(*look).motion.skeleton() == Skeleton::Foot {
                    assert!((0.6..1.0).contains(&model.unit), "{key:?} {}", model.unit);
                }
            }
        }
    }
}
