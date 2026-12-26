//! Loads the art through the asset server, binds it to its rig, thins it into
//! levels of detail and keeps the result.

use std::collections::HashMap;

use bevy::asset::{AssetPath, RenderAssetUsages};
use bevy::camera::primitives::Aabb;
use bevy::gltf::{Gltf, GltfLoaderSettings, GltfMesh, GltfNode};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};

use super::catalogue::{CATALOGUE, FigureSpec, Kit, drawn, man as grown_man};
use super::clips::Motion;
use super::rig::{self, Part, Skeleton, bone, man};
use super::scene::{FigureDraw, FigureLook, Good, Side};
use super::shape::{Shape, Vertex, class};
use super::simplify::simplify;

pub const LEVELS: usize = 4;
const FIGURE_TRIANGLES: [usize; LEVELS] = [7000, 1700, 560, 190];
/// A hull carries its whole crew, and only a handful are ever in sight.
const SHIP_TRIANGLES: [usize; LEVELS] = [16000, 5200, 1700, 520];
/// For every tool and load together; at most two of them show at once.
const KIT_TRIANGLES: [usize; LEVELS] = [4400, 1500, 620, 280];
const PROP_TRIANGLES: [usize; LEVELS] = [9000, 2600, 800, 240];
const FIELD_TRIANGLES: [usize; LEVELS] = [10_000, 6000, 3000, 1200];
/// Class of ring mail.
const MAIL: f32 = 6.0;
/// Class of a shield's painted face; its detail coordinates are the device's.
pub const BLAZON: f32 = 8.0;

/// Bits of `FLAG_PARTS`, one-based like `Vertex::part`.
pub mod kit {
    use super::Good;
    pub const AXE: u8 = 1;
    pub const PICK: u8 = 2;
    pub const SICKLE: u8 = 3;
    pub const HAMMER: u8 = 4;
    pub const TOOLS: [&str; 4] = ["axe", "pick", "sickle", "hammer"];
    /// In the order of `Good`.
    pub const LOADS: [&str; 9] = ["timber", "stone", "iron", "gold", "grain", "flour", "bread", "arms", "pitch"];
    /// A bearer's own banner.
    pub const STANDARD: u8 = 14;
    pub fn good(good: Good) -> u8 {
        5 + good as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Figure(FigureLook, Side, u8),
    Prop(&'static str),
}

/// What a prop's file is multiplied by, `top` being how high its geometry goes.
/// `level`: it covers its tile whatever its height.
pub fn prop_growth(tall: Option<f32>, level: bool, top: f32) -> Vec3 {
    let grown = tall.map_or(1.0, |tall| tall / top.max(0.05));
    if level { Vec3::new(1.0, grown, 1.0) } else { Vec3::splat(grown) }
}

/// Which of the people that wear a look this one is.
pub fn variant(draw: &FigureDraw) -> u8 {
    let many = CATALOGUE.figure(draw.look).many();
    let which = (super::figures::seed(draw.id, 3) * f32::from(many)) as u8;
    which.min(many - 1)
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

impl Entry {
    fn done(&self) -> bool {
        matches!(self, Entry::Ready(_) | Entry::Failed)
    }
}

#[derive(Resource, Default)]
pub struct Models {
    entries: HashMap<Key, Entry>,
    wanted: Vec<Key>,
    ahead: Ahead<Key>,
}

/// Art nobody has asked for yet, brought in one piece at a time while there is
/// nothing else to load, so that a stranger is there when he comes into sight.
pub struct Ahead<K> {
    coming: Vec<K>,
    now: Option<K>,
    told: Vec<Side>,
}

impl<K> Default for Ahead<K> {
    fn default() -> Self {
        Self { coming: Vec::new(), now: None, told: Vec::new() }
    }
}

impl<K: Clone + PartialEq> Ahead<K> {
    /// The sides in this match, and everything they may show.
    pub fn tell(&mut self, sides: &[Side], all: impl FnOnce() -> Vec<K>) {
        if self.told != sides {
            self.told = sides.to_vec();
            self.coming = all();
        }
    }

    /// What to load next, given what is known already and whether all of it is here.
    pub fn next(&mut self, idle: bool, known: impl Fn(&K) -> bool) -> Option<K> {
        if !idle {
            return None;
        }
        self.now = None;
        while let Some(key) = self.coming.pop() {
            if !known(&key) {
                self.now = Some(key.clone());
                return Some(key);
            }
        }
        None
    }

    /// Whether this is only being loaded ahead, and nobody waits for it.
    pub fn is(&self, key: &K) -> bool {
        self.now.as_ref() == Some(key)
    }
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
    pub fn figure(&mut self, draw: &FigureDraw) -> Option<&Model> {
        self.get(Key::Figure(draw.look, draw.livery.side, variant(draw)))
    }

    pub fn prop(&mut self, name: &'static str) -> Option<&Model> {
        self.get(Key::Prop(name))
    }

    pub fn settled(&self) -> bool {
        self.wanted.is_empty() && self.entries.iter().all(|(key, e)| self.ahead.is(key) || e.done())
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
        app.init_resource::<super::scene::ActorScene>().init_resource::<Models>().add_systems(Update, (start_loads, bake_loaded, collect_baked).chain());
    }
}

fn start_loads(mut models: ResMut<Models>, server: Res<AssetServer>, scene: Res<super::scene::ActorScene>) {
    let models = &mut *models;
    models.ahead.tell(&scene.sides, || {
        let mut all = Vec::new();
        for &side in &scene.sides {
            let other = if side == Side::Ayyubid { Side::Crusader } else { Side::Ayyubid };
            for (look, spec) in CATALOGUE.figures() {
                let theirs = (0..spec.many()).filter(|&which| !spec.file(side, which).contains(other.key()));
                all.extend(theirs.map(|which| Key::Figure(look, side, which)));
            }
        }
        all
    });
    let idle = !models.entries.is_empty() && models.wanted.is_empty() && models.entries.values().all(Entry::done);
    models.wanted.extend(models.ahead.next(idle, |key| models.entries.contains_key(key)));
    for key in models.wanted.drain(..) {
        let files = match key {
            Key::Figure(look, side, which) => {
                let spec = CATALOGUE.figure(look);
                let mut files = vec![spec.file(side, which)];
                files.extend(spec.join.iter().cloned());
                if spec.kit == Kit::Worker {
                    files.extend(kit::TOOLS.map(|t| format!("models_v2/props/tool_{t}")));
                    files.extend(kit::LOADS.map(|l| format!("models_v2/props/load_{l}")));
                }
                files
            }
            Key::Prop(name) => vec![CATALOGUE.prop_file(name)],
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
                Key::Figure(look, ..) => bake_figure(CATALOGUE.figure(look), files),
                Key::Prop(name) => {
                    let spec = CATALOGUE.prop(name);
                    Ok(bake_prop(files, spec.several.max(1), spec.metres.map(drawn), spec.level))
                },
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

/// `several`: how many things of the usual size stand in it.
/// `tall`: the height it is drawn at, or that of its file. `level`: it covers its
/// tile whatever its height.
fn bake_prop(files: Vec<Vec<Part>>, several: usize, tall: Option<f32>, level: bool) -> Baked {
    let mut shape = Shape::default();
    for part in files.into_iter().flatten() {
        shape.append(&part.shape.map(|v| {
            v.livery = 0.0;
            if v.class == 0.0 && v.color.y > v.color.x * 1.08 && v.color.y > v.color.z * 1.25 {
                v.class = class::FOLIAGE;
            }
        }));
    }
    if tall.is_some() {
        let grown = prop_growth(tall, level, shape.bounds().1.y);
        shape = shape.map(|v| v.position *= grown);
    }
    crown(&mut shape);
    let height = shape.bounds().1.y.max(0.05);
    let (solid, leaves) = foliage(&shape);
    if leaves.len() < MANY_LEAVES {
        return Baked { levels: levels(shape, PROP_TRIANGLES.map(|n| n * several)), unit: height };
    }
    let mut out = levels(solid, PROP_TRIANGLES.map(|n| n * several / 3));
    let field = flat(&shape);
    for (level, target) in out.iter_mut().zip(if field { FIELD_TRIANGLES } else { PROP_TRIANGLES }) {
        level.append(&thinned(&leaves, target * several, field));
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
    for t in shape.indices.as_chunks::<3>().0 {
        for k in 1..3 {
            let (a, b) = (root(&mut parent, t[0] as usize), root(&mut parent, t[k] as usize));
            parent[b] = a;
        }
    }
    let mut pieces: std::collections::BTreeMap<usize, Vec<u32>> = default();
    for t in shape.indices.as_chunks::<3>().0 {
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
/// Corn only grows stouter: taller, it would be a thicket of swords.
fn thinned(leaves: &[Shape], triangles: usize, field: bool) -> Shape {
    let total: usize = leaves.iter().map(Shape::triangles).sum();
    let share = (triangles as f32 / total as f32).min(1.0);
    let grow = (1.0 / share).sqrt().min(2.6);
    let grow = if field { Vec3::new(grow, 1.0, grow).min(Vec3::splat(1.9)) } else { Vec3::splat(grow) };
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

/// Wider than tall by far: something sown, not a plant.
fn flat(shape: &Shape) -> bool {
    let (low, high) = shape.bounds();
    let size = high - low;
    size.y < size.x.min(size.z) * 0.4
}

/// Leaves lit one by one glitter; lit as one rounded mass they read as a tree.
fn crown(shape: &mut Shape) {
    let green = |v: &&mut super::shape::Vertex| v.class == class::FOLIAGE;
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    for v in shape.vertices.iter_mut().filter(green) {
        (low, high) = (low.min(v.position), high.max(v.position));
    }
    let size = high - low;
    let heart = (low + high) * 0.5 - Vec3::Y * size.y * 0.25;
    // A field is lit like the ground it covers, not like a bush.
    let field = flat(shape);
    for v in shape.vertices.iter_mut().filter(green) {
        let out = if field { Vec3::Y } else { (v.position - heart).normalize_or(Vec3::Y) };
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
    let neck = own.iter().find(|part| part.name == "Neck").map(|part| part.pivot.y);
    let mut bound = rig::assemble(skeleton, own)?;
    let (low, high) = bound.shape.bounds();
    let grown = match (spec.shoulder, spec.long) {
        (Some(shoulder), _) => drawn(shoulder) / neck.ok_or("no Neck")?,
        (_, Some(long)) => drawn(long) / (high.z - low.z),
        _ if matches!(skeleton, Skeleton::Foot | Skeleton::Mounted) => grown_man() / CATALOGUE.filed_man,
        _ => 1.0,
    };
    if matches!(skeleton, Skeleton::Foot | Skeleton::Mounted) && spec.tunic > 0.0 {
        surcoat(&mut bound.shape, skeleton, bound.unit);
    }
    dress(&mut bound.shape, spec, skeleton, bound.unit);
    if spec.kit == Kit::Standard {
        for v in bound.shape.vertices.iter_mut().filter(|v| usize::from(v.bones[0]) == bone::HELD[1]) {
            v.part = kit::STANDARD;
        }
    }
    let mut levels = levels(bound.shape, if matches!(skeleton, Skeleton::Hull | Skeleton::Boat) { SHIP_TRIANGLES } else { FIGURE_TRIANGLES });
    if spec.kit == Kit::Worker {
        let gear: Vec<_> = files.map(|parts| bake_prop(vec![parts], 1, None, false).levels[0].clone()).collect();
        let kits = self::levels(worker_kit(gear, bound.unit), KIT_TRIANGLES);
        for (level, kit) in levels.iter_mut().zip(&kits) {
            level.append(kit);
        }
    }
    let levels = levels.map(|level| level.map(|v| v.position *= grown));
    Ok(Baked { levels, unit: bound.unit * grown })
}

fn hangs(skeleton: Skeleton, bone: usize) -> bool {
    skeleton == Skeleton::Foot && bone >= bone::TUNIC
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
            v.class == MAIL && (bone <= bone::CHEST || hangs(skeleton, bone)) && (0.30..0.815).contains(&y)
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
        if !man_ {
            // The badge is worn on a man's chest; nothing else has one there.
            v.detail.z += 8.0;
        }
        let dominant = usize::from(if v.weight >= 0.5 { v.bones[0] } else { v.bones[1] });
        let trim = v.livery > 0.0;
        if skeleton == Skeleton::Mounted && dominant >= bone::MOUNT {
            if v.class == class::CLOTH {
                v.livery = if trim { 1.0 } else { spec.caparison };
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
        let body = dominant <= bone::CHEST || hangs(skeleton, dominant) && y > 0.33;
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

fn worker_kit(gear: Vec<Shape>, unit: f32) -> Shape {
    let mut out = Shape::default();
    let palm = Vec3::new(-man::PALM.x, man::PALM.y, man::PALM.z) * unit;
    for (i, shape) in gear.into_iter().enumerate() {
        let part = i as u8 + 1;
        let tool = i < kit::TOOLS.len();
        let at = if tool { palm } else { Vec3::ZERO };
        out.append(&shape.transformed(Transform::from_translation(at)).map(|v| {
            v.bones = [if tool { bone::HELD[1] } else { bone::LOAD } as u8; 2];
            v.part = part;
            v.detail = v.position / unit + if tool { Vec3::ZERO } else { Vec3::Y };
        }));
    }
    out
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
    fn what_may_come_is_loaded_once_and_only_when_nothing_else_is() {
        let mut ahead = Ahead::default();
        ahead.tell(&[Side::Ayyubid], || vec![1, 2, 3]);
        assert_eq!(ahead.next(false, |_| false), None);
        assert_eq!(ahead.next(true, |key| *key == 3), Some(2));
        assert!(ahead.is(&2) && !ahead.is(&1));
        ahead.tell(&[Side::Ayyubid], || panic!("told again of the same sides"));
        assert_eq!((ahead.next(true, |_| false), ahead.next(true, |_| false)), (Some(1), None));
        assert!(!ahead.is(&1));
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
            FigureLook::Trebuchet, FigureLook::Captain, FigureLook::Bearer, FigureLook::Commander, FigureLook::Camel,
            FigureLook::Ox, FigureLook::Cart,
            FigureLook::Barge, FigureLook::Galley, FigureLook::RoundShip, FigureLook::FireGalley, FigureLook::Skiff, FigureLook::Deer, FigureLook::Boar, FigureLook::Gull,
        ];
        let mut models = app.world_mut().resource_mut::<Models>();
        for look in figures {
            for side in [Side::Ayyubid, Side::Crusader] {
                for which in 0..CATALOGUE.figure(look).many() {
                    models.get(Key::Figure(look, side, which));
                }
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
            if let Key::Figure(look, ..) = key {
                assert!(triangles[3] < 1600, "{key:?} {triangles:?}");
                if CATALOGUE.figure(*look).motion.skeleton() == Skeleton::Foot {
                    let stands = model.unit * man::TALL / grown_man();
                    assert!((0.75..1.15).contains(&stands), "{key:?} stands {stands} of a man");
                }
            }
        }
    }
}
