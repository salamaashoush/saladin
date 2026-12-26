//! What lies under a point of the picture, all of it, without the leanings the
//! player's own hand has.
//!
//! Everything drawn is tried first against its box and then, where there is
//! any, against its geometry, in the pose it was last drawn in. Men are posed by
//! the shader alone, so of them the box is all there is.

use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemState;
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::{CalculatedClip, ComputedNode, ComputedStackIndex, UiGlobalTransform};
use saladin_interface::art::SurfaceMaterial;
use saladin_interface::ground::ChartMaterial;
use saladin_interface::mount::{Acts, Mark as Named};
use saladin_interface::words;
use saladin_protocol::{Building, Caravan, Commander, Company, GameIndex, Member, Node as Deposit, Owner, Realm, Settler, Site, Soldier, Works};
use saladin_sim::{BuildState, Tile};

use super::solid::{Probe, Solids, extent, triangles_of};
use super::{Found, Subject};
use crate::camera::GameCamera;
use crate::render::actors::banners::Banner;
use crate::render::actors::catalogue::{CATALOGUE, drawn, man};
use crate::render::actors::clips::Clip;
use crate::render::actors::figures::{Cast, Figure};
use crate::render::actors::ladders::Rungs;
use crate::render::actors::marks::{Mark as Laid, MarkLook, Marks};
use crate::render::actors::models::{prop_growth, variant};
use crate::render::actors::pick::figure_size;
use crate::render::actors::props::Prop;
use crate::render::actors::rig::Skeleton;
use crate::render::actors::scene::{ActorId, FigureLook, Side, Stage};
use crate::render::actors::structures::{PieceOf, Structure, Town, asset_of, mesh_files};
use crate::render::core::frame::Frame;
use crate::render::core::sim_source::{APRON, GroundKind, TILES};
use crate::render::effects::particles::{Aloft, Cloud, Particles};
use crate::render::effects::shots::Shot;
use crate::render::flora::grass::GrassMaterial;
use crate::render::flora::models::Levels;
use crate::render::flora::plants::{Seat, Sown};
use crate::render::ground::material::GroundMaterial;
use crate::render::sync::row_of;
use crate::render::water::WaterMaterial;
use crate::terrain::{HeightField, bed_height_at, height_at};

/// How many pixels beside a leaf, a rope or an edge still mean it.
const SLACK: f32 = 1.5;
/// Pieces of the interface whose mark begins like this belong to the inspector,
/// and so does all they hold. It never finds itself.
pub const OWN: &str = "inspector";

/// An upright box in the space of something drawn.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub place: GlobalTransform,
    pub low: Vec3,
    pub high: Vec3,
}

impl Bounds {
    fn of(place: &GlobalTransform, (low, high): (Vec3, Vec3)) -> Bounds {
        Bounds { place: *place, low, high }
    }

    /// The box round points of the world.
    fn round(points: impl Iterator<Item = Vec3>) -> Option<Bounds> {
        Some(Bounds::of(&GlobalTransform::IDENTITY, extent(points)?))
    }

    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            let pick = |bit: usize, low: f32, high: f32| if i & bit == 0 { low } else { high };
            let local = Vec3::new(pick(1, self.low.x, self.high.x), pick(2, self.low.y, self.high.y), pick(4, self.low.z, self.high.z));
            self.place.transform_point(local)
        })
    }

    pub fn middle(&self) -> Vec3 {
        self.place.transform_point((self.low + self.high) * 0.5)
    }
}

/// The picture and the eye it is seen with.
#[derive(Clone, Copy)]
pub struct View {
    pub eye: GlobalTransform,
    pub size: Vec2,
    clip: Mat4,
    /// Pixels a tile covers a tile away.
    focal: f32,
    scale: f32,
}

impl View {
    pub fn of(world: &mut World) -> Option<View> {
        let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<GameCamera>>();
        let (camera, eye) = cameras.single(world).ok()?;
        let size = camera.physical_target_size()?.as_vec2();
        let lens = camera.clip_from_view();
        Some(View {
            eye: *eye,
            size,
            clip: lens * Mat4::from(eye.affine().inverse()),
            focal: lens.y_axis.y * size.y * 0.5,
            scale: camera.target_scaling_factor()?,
        })
    }

    fn probe(&self, world: &mut World, pixel: Vec2) -> Option<Probe> {
        let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<GameCamera>>();
        let (camera, eye) = cameras.single(world).ok()?;
        let ray = camera.viewport_to_world(eye, pixel / self.scale).ok()?;
        Some(Probe { from: ray.origin, way: *ray.direction, slack: SLACK / self.focal })
    }

    /// Where a place lies in the picture, if it is before the eye.
    pub fn pixel(&self, at: Vec3) -> Option<Vec2> {
        let seen = self.clip * at.extend(1.0);
        let ndc = seen.truncate() / seen.w;
        let pixel = Vec2::new(ndc.x + 1.0, 1.0 - ndc.y) * 0.5 * self.size;
        (seen.w > 0.0 && Rect::from_corners(Vec2::ZERO, self.size).contains(pixel)).then_some(pixel)
    }

    fn away(&self, at: Vec3) -> f32 {
        self.eye.translation().distance(at)
    }

    /// The part of the picture some boxes cover. Empty when none is in sight.
    pub fn frame(&self, bounds: &[Bounds]) -> Rect {
        const NEAR: f32 = 0.05;
        let mut found: Option<Rect> = None;
        let mut take = |p: Vec4| {
            let ndc = p.truncate() / p.w;
            let at = Vec2::new(ndc.x + 1.0, 1.0 - ndc.y) * 0.5 * self.size;
            found = Some(found.map_or(Rect { min: at, max: at }, |r| r.union_point(at)));
        };
        for one in bounds {
            let corners = one.corners().map(|p| self.clip * p.extend(1.0));
            for i in 0..8 {
                if corners[i].w >= NEAR {
                    take(corners[i]);
                }
                // An edge that runs behind the eye ends where it leaves the view.
                for bit in [1, 2, 4] {
                    let j = i | bit;
                    if j != i && (corners[i].w < NEAR) != (corners[j].w < NEAR) {
                        let share = (NEAR - corners[i].w) / (corners[j].w - corners[i].w);
                        take(corners[i].lerp(corners[j], share));
                    }
                }
            }
        }
        let clipped = found.unwrap_or_default().intersect(Rect::from_corners(Vec2::ZERO, self.size));
        if clipped.is_empty() { Rect::default() } else { clipped }
    }
}

/// A name out of the code as words: `SpearGuard` is a spear guard.
pub fn plain(name: impl std::fmt::Debug) -> String {
    let mut out = String::new();
    for c in format!("{name:?}").chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    out
}

fn owner_of(world: &World, id: u64) -> u64 {
    saladin_protocol::get::<Owner>(world, id).map_or(0, |owner| owner.0)
}

/// Whose it is, by number: a player's own name is not to be trusted in prose.
fn whose(owner: u64) -> String {
    if owner == 0 { String::new() } else { format!(" of player {owner}") }
}

/// What a row of the simulation is called.
fn title(world: &World, id: u64) -> Option<String> {
    use saladin_protocol::get;
    if id == 0 {
        return None;
    }
    world.get_resource::<GameIndex>()?.get(id)?;
    let whose = whose(owner_of(world, id));
    if let Some(soldier) = get::<Soldier>(world, id) {
        let label = saladin_sim::company_def(soldier.kind).label;
        let company = get::<Member>(world, id).and_then(|m| Some((m.0, get::<Company>(world, m.0)?)));
        let company = company.map(|(id, c)| format!(", {} ({id})", words::company_name(c.kind, c.number)));
        return Some(format!("{label} {id}{}{whose}", company.unwrap_or_default()));
    }
    if let Some(settler) = get::<Settler>(world, id) {
        return Some(format!("{} {id}{whose}", words::calling(settler.calling).1));
    }
    if let Some(building) = get::<Building>(world, id) {
        let faction = get::<Realm>(world, owner_of(world, id)).map_or_else(Default::default, |realm| realm.faction);
        return Some(format!("{} {id}{whose}", words::building_name(building.kind, faction)));
    }
    if let Some(node) = get::<Deposit>(world, id) {
        return Some(format!("{} {id}", plain(node.kind)));
    }
    if let Some(site) = get::<Site>(world, id) {
        return Some(format!("{} {id}{whose}", words::site(site.kind).1));
    }
    if get::<Commander>(world, id).is_some() {
        return Some(format!("commander {id}{whose}"));
    }
    if get::<Caravan>(world, id).is_some() {
        return Some(format!("caravan {id}{whose}"));
    }
    Some(format!("row {id}{whose}"))
}

/// The files one figure is put together from.
pub fn figure_files(figure: &Figure) -> Vec<String> {
    let spec = CATALOGUE.figure(figure.draw.look);
    let own = spec.file(figure.draw.livery.side, variant(&figure.draw));
    std::iter::once(own).chain(spec.join.iter().cloned()).map(|file| format!("{file}.glb")).collect()
}

/// What the files of an engine or a hull are multiplied by.
pub fn figure_growth(look: FigureLook, long: f32) -> f32 {
    CATALOGUE.figure(look).long.map_or(1.0, |metres| drawn(metres) / long.max(1e-3))
}

fn figure_name(world: &World, figure: &Figure) -> String {
    let look = plain(figure.draw.look);
    let row = title(world, row_of(figure.draw.id));
    let dead = if figure.dead() { "dead " } else { "" };
    match row {
        Some(row) if row.to_lowercase().contains(&look) => format!("{dead}{row}"),
        Some(row) => format!("{dead}{look}, {row}"),
        None => format!("{dead}{look} {}", figure.draw.id),
    }
}

/// The box of a figure as it is drawn, before it is placed.
fn figure_box(world: &World, figure: &Figure, bounds: Option<&Aabb>) -> (Vec3, Vec3) {
    let (half, height) = figure_size(&figure.draw);
    match figure.motion.skeleton() {
        Skeleton::Bird | Skeleton::Still => {
            // The box it is culled by leaves room for its wings to beat.
            bounds.map_or((Vec3::ZERO, Vec3::ZERO), |b| (Vec3::from(b.center - b.half_extents * 0.6), Vec3::from(b.center + b.half_extents * 0.6)))
        }
        Skeleton::Foot if matches!(figure.clip(), Clip::Lie | Clip::Fall | Clip::Topple | Clip::Thrown) => {
            let flat = man() * 0.35;
            // Until he is down he is somewhere between standing and lying.
            let tall = if figure.clip() == Clip::Lie || figure.cycle(world.resource::<Frame>().time.x) > 0.6 { flat } else { height };
            (Vec3::new(-half.x, 0.0, -man()), Vec3::new(half.x, tall, man()))
        }
        _ => (Vec3::new(-half.x, 0.0, -half.y), Vec3::new(half.x, height, half.y)),
    }
}

fn strike_figure(world: &mut World, figure: Entity, probe: &Probe) -> Option<f32> {
    let place = *world.get::<GlobalTransform>(figure)?;
    let near = probe.within(&place)?;
    let known = world.get::<Figure>(figure)?;
    let (low, high) = figure_box(world, known, world.get::<Aabb>(figure));
    if !matches!(known.motion.skeleton(), Skeleton::Hull | Skeleton::Boat | Skeleton::Cart) {
        return near.enters(low, high);
    }
    let (look, files) = (known.draw.look, figure_files(known));
    let read: Vec<_> = {
        let mut solids = world.get_resource_or_init::<Solids>();
        files.iter().filter_map(|file| solids.get(file).ok()).collect()
    };
    let Some((back, front)) = extent(read.iter().flat_map(|s| [s.low, s.high])) else { return near.enters(low, high) };
    let grown = figure_growth(look, front.z - back.z);
    let near = Probe { from: near.from / grown, way: near.way / grown, slack: near.slack / grown };
    read.iter().filter_map(|solid| solid.strike(&near, None, false)).min_by(f32::total_cmp)
}

/// One mesh of a drawn building, with what is needed to try it.
struct Tried {
    entity: Entity,
    file: String,
    works: bool,
}

fn pieces_of(structure: &Structure) -> Vec<Tried> {
    structure.drawn_pieces().map(|p| Tried { entity: p.entity, file: p.file.into(), works: p.works }).collect()
}

/// The file a piece is drawn from at the level it is drawn at.
pub fn piece_file(file: &str, side: Side, level: usize) -> Option<String> {
    let mut levels = mesh_files(&asset_of(file, side)?);
    (!levels.is_empty()).then(|| levels.swap_remove(level.min(levels.len() - 1)))
}

fn strike_piece(world: &mut World, structure: Entity, piece: &Tried, probe: &Probe) -> Option<f32> {
    let place = *world.get::<GlobalTransform>(piece.entity)?;
    if !shown(world, piece.entity) {
        return None;
    }
    let whole = world.get::<Structure>(structure)?;
    let draw = whole.draw;
    let posture = world.resource::<Town>().posture(whole, piece.works, world.resource::<Frame>().time.x);
    let file = piece_file(&piece.file, draw.livery.side, whole.level())?;
    // Only walls that can have holes in them are drawn from the inside too.
    let both = !matches!(draw.stage, Stage::Standing) || draw.health < 0.55;
    let solid = world.get_resource_or_init::<Solids>().get(&file).ok()?;
    solid.strike(&probe.within(&place)?, posture, both)
}

/// The boxes round the pieces of a building as far as it is built.
pub fn piece_bounds(world: &mut World, structure: Entity, only: Option<Entity>) -> Vec<Bounds> {
    let Some(whole) = world.get::<Structure>(structure) else { return Vec::new() };
    let (side, level) = (whole.draw.livery.side, whole.level());
    let clock = world.resource::<Frame>().time.x;
    let posture = |works| world.resource::<Town>().posture(whole, works, clock);
    let tops = [false, true].map(|works| posture(works).map_or(f32::INFINITY, |p| p.top));
    let pieces = pieces_of(whole);
    let mut out = Vec::new();
    for piece in pieces.into_iter().filter(|piece| only.is_none_or(|entity| entity == piece.entity)) {
        let Some(place) = world.get::<GlobalTransform>(piece.entity).copied() else { continue };
        let Some(file) = piece_file(&piece.file, side, level) else { continue };
        let Ok(solid) = world.get_resource_or_init::<Solids>().get(&file) else { continue };
        let top = tops[usize::from(piece.works)];
        out.push(Bounds::of(&place, (solid.low, solid.high.with_y(solid.high.y.min(top).max(solid.low.y)))));
    }
    out
}

fn structure_name(world: &World, structure: &Structure) -> String {
    let look = plain(structure.draw.look);
    let name = title(world, row_of(structure.draw.id));
    let state = match structure.draw.stage {
        Stage::Plan => "plan of ",
        Stage::Laid => "marked-out ",
        Stage::Rising(_) => "rising ",
        Stage::Standing => "",
        Stage::Rubble => "rubble of ",
    };
    match name {
        Some(name) if name.to_lowercase().contains(&look) => format!("{state}{name}"),
        Some(name) => format!("{state}{look}, {name}"),
        None => format!("{state}{look} {}", structure.draw.id),
    }
}

/// The building a piece belongs to, and which of its files the piece is.
pub fn piece_home(world: &World, piece: Entity) -> Option<(Entity, String)> {
    let home = world.get::<ChildOf>(piece)?.parent();
    let structure = world.get::<Structure>(home)?;
    let file = structure.drawn_pieces().find(|p| p.entity == piece).map_or("splinters", |p| p.file);
    Some((home, file.into()))
}

/// Whether the camera is given it at all. Things made for the sun's eye only
/// are not.
fn shown(world: &World, entity: Entity) -> bool {
    let layers = world.get::<RenderLayers>(entity).is_none_or(|layers| layers.intersects(&RenderLayers::default()));
    layers && world.get::<InheritedVisibility>(entity).is_some_and(|v| v.get())
}

fn strike_mesh(world: &World, entity: Entity, probe: &Probe) -> Option<f32> {
    let near = probe.within(world.get::<GlobalTransform>(entity)?)?;
    let mesh = world.get::<Mesh3d>(entity).and_then(|mesh| world.get_resource::<Assets<Mesh>>()?.get(&mesh.0));
    match mesh.and_then(triangles_of) {
        // Leaves are drawn from one side but nobody points at a side of a leaf.
        Some(triangles) => near.strikes(triangles.iter().copied(), true, f32::INFINITY),
        None => {
            let b = world.get::<Aabb>(entity)?;
            near.enters(b.min().into(), b.max().into())
        }
    }
}

fn strike_prop(world: &mut World, entity: Entity, probe: &Probe) -> Option<f32> {
    let near = probe.within(world.get::<GlobalTransform>(entity)?)?;
    let look = world.get::<Prop>(entity)?.draw.look;
    let (spec, file) = (CATALOGUE.prop(look), format!("{}.glb", CATALOGUE.prop_file(look)));
    let solid = world.get_resource_or_init::<Solids>().get(&file).ok()?;
    let grown = prop_growth(spec.metres.map(drawn), spec.level, solid.high.y);
    let near = Probe { from: near.from / grown, way: near.way / grown, slack: near.slack / grown.max_element() };
    solid.strike(&near, None, false)
}

fn prop_name(world: &World, look: &str, id: ActorId) -> String {
    let look = look.replace('_', " ");
    title(world, row_of(id)).map_or_else(|| format!("{look} {id}"), |row| format!("{look}, {row}"))
}

fn sown_name(world: &World, sown: &Sown) -> String {
    let plant = plain(sown.plant);
    match sown.seat {
        Seat::Wild(tile) => format!("wild {plant} {} on {}, {}", sown.nth, tile.x, tile.y),
        Seat::Beyond => format!("{plant} beyond the border"),
        Seat::Timber(id) => prop_name(world, &plant, id),
    }
}

/// Everything a mark or a banner needs that is not in its mesh.
fn mark_strike(world: &World, entity: Entity, probe: &Probe, view: &View, ground: Option<Vec3>) -> Option<(f32, MarkLook)> {
    let laid = world.get_resource::<Marks>()?.laid().find(|m| m.entity == entity)?;
    let place = world.get::<GlobalTransform>(entity)?;
    let (centre, size) = (place.translation(), place.affine().matrix3.x_axis.length());
    let away = view.away(centre);
    // The widths below are the ones `mark.wesl` gives them.
    let hit = match laid.look {
        MarkLook::Bar => {
            let facing = view.eye.back();
            let far = (centre - probe.from).dot(*facing) / probe.way.dot(*facing);
            let off = probe.at(far) - centre;
            let tall = (away * 0.0042).clamp(0.035, 0.16);
            (off.dot(*view.eye.right()).abs() <= size * 0.5 && off.dot(*view.eye.up()).abs() <= tall * 0.5).then_some(far)
        }
        MarkLook::Stroke | MarkLook::Plate => {
            let at = ground?;
            let along = place.affine().matrix3.x_axis.normalize();
            let off = at - centre;
            let band = laid.wide.max(away * 0.0042);
            let across = off.dot(Vec3::new(-along.z, 0.0, along.x));
            (off.dot(Vec3::from(along)).abs() <= size * 0.5 && across.abs() <= band * 0.5).then(|| probe.from.distance(at))
        }
        MarkLook::Ring | MarkLook::Area => {
            // One on a wall walk lies flat at its own height.
            let raised = ground.is_none_or(|at| centre.y - at.y > 0.25);
            let at = if raised { probe.at((centre.y - probe.from.y) / probe.way.y) } else { ground? };
            let band = (away * 0.0044).clamp(0.05, 0.42);
            let off = at.xz().distance(centre.xz());
            let filled = size < 1.0 && laid.look == MarkLook::Ring;
            (off <= size + band * 0.5 && (filled || off >= size - band * 0.5)).then(|| probe.from.distance(at))
        }
    };
    hit.filter(|far| far.is_finite() && *far > 0.0).map(|far| (far, laid.look))
}

/// The pole and the outstretched cloth of a banner.
fn banner_lines(world: &World, entity: Entity) -> Option<(Vec3, Vec3, Vec3, Vec2)> {
    let foot = world.get::<GlobalTransform>(entity)?.translation();
    let (pole, cloth) = world.get::<Banner>(entity)?.size(world.get_resource::<Cast>()?)?;
    let wind = world.resource::<Frame>().wind;
    let out = Vec3::new(wind.x, 0.0, wind.y).normalize_or(Vec3::X) * cloth.x;
    let head = foot + Vec3::Y * pole;
    Some((foot, head, out, cloth))
}

fn strike_banner(world: &World, entity: Entity, probe: &Probe) -> Option<f32> {
    let (foot, head, out, cloth) = banner_lines(world, entity)?;
    // It waves, so the middle of the cloth is tried as a thick bar.
    let middle = head - Vec3::Y * cloth.y * 0.5;
    let hits = [probe.passes(foot, head, 0.02), probe.passes(middle, middle + out, cloth.y * 0.5)];
    hits.into_iter().flatten().min_by(f32::total_cmp)
}

fn aloft(world: &World) -> Vec<Aloft> {
    let (Some(particles), Some(frame)) = (world.get_resource::<Particles>(), world.get_resource::<Frame>()) else { return Vec::new() };
    particles.aloft(frame).collect()
}

fn round(puffs: &[Aloft]) -> Vec<Bounds> {
    puffs.iter().filter_map(|p| Bounds::round([p.at - p.radius, p.at + p.radius].into_iter())).collect()
}

fn effects(world: &mut World, view: &View, probe: &Probe) -> Vec<Found> {
    let mut clouds = world.query_filtered::<Entity, With<Cloud>>();
    let Ok(cloud) = clouds.single(world) else { return Vec::new() };
    let mut kinds: Vec<(f32, Vec<Aloft>)> = Vec::new();
    for puff in aloft(world) {
        let far = (puff.at - probe.from).dot(probe.way);
        if far <= 0.0 || probe.at(far).distance(puff.at) > puff.radius + probe.slack * far {
            continue;
        }
        match kinds.iter_mut().find(|(_, those)| those[0].kind == puff.kind) {
            Some((near, those)) => {
                *near = near.min(far);
                those.push(puff);
            }
            None => kinds.push((far, vec![puff])),
        }
    }
    let found = kinds.into_iter().map(|(far, those)| Found {
        subject: Subject::Drawn(cloud),
        name: format!("{}, {} here", plain(those[0].kind), words::count(those.len() as i32, "particle", "particles")),
        depth: far,
        at: Some(probe.at(far)),
        frame: view.frame(&round(&those)),
    });
    found.collect()
}

/// Walks down the ray to where it goes under a surface.
fn dip(probe: &Probe, height: impl Fn(f32, f32) -> f32) -> Option<f32> {
    // Nothing that is drawn lies deeper, and the camera is never farther off.
    const DEEPEST: f32 = 40.0;
    if probe.way.y >= -1e-4 {
        return None;
    }
    let end = (probe.from.y + DEEPEST) / -probe.way.y;
    let over = |far: f32| {
        let p = probe.at(far);
        p.y - height(p.x, p.z)
    };
    let (mut before, mut far) = (0.0, 0.0);
    while far < end {
        let gap = over(far);
        if gap <= 0.0 {
            for _ in 0..24 {
                let middle = (before + far) * 0.5;
                if over(middle) > 0.0 { before = middle } else { far = middle }
            }
            return Some(far);
        }
        before = far;
        // Slopes are seldom steeper than two to one.
        far += (gap * 0.4).clamp(0.04, 4.0);
    }
    None
}

pub fn ground_kind(field: &HeightField, at: Vec3) -> Option<GroundKind> {
    let tile = (at.xz() + APRON as f32).floor();
    let inside = tile.min_element() >= 0.0 && tile.max_element() < TILES as f32;
    inside.then(|| field.fields().kind[tile.y as usize * TILES + tile.x as usize])
}

/// The piece of a sheet of ground, water or grass that lies at a place.
fn sheet_at<M: Material>(world: &mut World, at: Vec3) -> Option<Entity> {
    let mut sheets = world.query_filtered::<(Entity, &GlobalTransform, &Aabb), (With<MeshMaterial3d<M>>, Without<Levels>)>();
    let over = |(entity, place, bounds): (Entity, &GlobalTransform, &Aabb)| {
        let local = place.affine().inverse().transform_point3(at);
        let off = (Vec3::from(bounds.center) - local).abs() - Vec3::from(bounds.half_extents);
        (off.x <= 1e-3 && off.z <= 1e-3).then_some((off.x.max(off.z), entity))
    };
    let mut all: Vec<_> = sheets.iter(world).filter_map(over).collect();
    all.retain(|(_, entity)| shown(world, *entity));
    all.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, entity)| entity)
}

fn tile_bounds(field: Option<&HeightField>, tile: IVec2) -> Bounds {
    let corners = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dz)| {
        let (x, z) = ((tile.x + dx) as f32, (tile.y + dz) as f32);
        Vec3::new(x, field.map_or(0.0, |field| height_at(field, x, z)), z)
    });
    let (low, high) = extent(corners.into_iter()).unwrap_or_default();
    Bounds::of(&GlobalTransform::IDENTITY, (low, high))
}

fn drawn_name(world: &World, entity: Entity) -> String {
    if let Some((home, file)) = piece_home(world, entity).filter(|_| world.get::<Structure>(entity).is_none()) {
        let whole = world.get::<Structure>(home).map(|s| structure_name(world, s)).unwrap_or_default();
        return format!("{file} of {whole}");
    }
    if let Some(banner) = world.get::<Banner>(entity) {
        let of = title(world, row_of(banner.of)).unwrap_or_else(|| banner.of.to_string());
        return format!("banner {} {of}", if banner.carried { "carried by" } else { "planted for" });
    }
    if let Some(rungs) = world.get::<Rungs>(entity) {
        return format!("ladder {}", rungs.of);
    }
    if let Some(shot) = world.get::<Shot>(entity) {
        return format!("{} {}", plain(shot.draw.look), if shot.age < shot.draw.seconds { "in flight" } else { "come down" });
    }
    if world.get::<Laid>(entity).is_some() {
        let look = world.get_resource::<Marks>().and_then(|marks| marks.laid().find(|m| m.entity == entity));
        return look.map_or("mark".into(), |m| format!("{} on the ground", plain(m.look)));
    }
    if world.get::<Cloud>(entity).is_some() {
        return "particles".into();
    }
    if let Some(sown) = world.get::<Sown>(entity) {
        return sown_name(world, sown);
    }
    if world.get::<MeshMaterial3d<WaterMaterial>>(entity).is_some() {
        return "water".into();
    }
    if world.get::<MeshMaterial3d<GrassMaterial>>(entity).is_some() {
        return "grass".into();
    }
    if world.get::<MeshMaterial3d<GroundMaterial>>(entity).is_some() {
        return if world.get::<Levels>(entity).is_some() { "fallen rock".into() } else { "ground".into() };
    }
    let mesh = world.get::<Mesh3d>(entity).and_then(|mesh| mesh.0.path().map(|path| path.to_string()));
    world.get::<Name>(entity).map(|name| name.to_string()).or(mesh).unwrap_or_else(|| format!("drawn thing {entity}"))
}

fn drawn_bounds(world: &mut World, entity: Entity) -> Vec<Bounds> {
    if let Some((home, _)) = piece_home(world, entity) {
        let known = piece_bounds(world, home, Some(entity));
        if !known.is_empty() {
            return known;
        }
    }
    if let Some((foot, head, out, cloth)) = banner_lines(world, entity) {
        let low = head - Vec3::Y * cloth.y;
        return Bounds::round([foot, head, head + out, low + out].into_iter()).into_iter().collect();
    }
    if world.get::<Cloud>(entity).is_some() {
        return round(&aloft(world));
    }
    let Some(place) = world.get::<GlobalTransform>(entity).copied() else { return Vec::new() };
    if world.get::<Laid>(entity).is_some() {
        let look = world.get_resource::<Marks>().and_then(|marks| marks.laid().find(|m| m.entity == entity));
        let axis = Vec3::from(place.affine().matrix3.x_axis);
        let reach = match look.map(|m| (m.look, m.wide)) {
            Some((MarkLook::Bar, _)) => world.query_filtered::<&GlobalTransform, With<GameCamera>>().single(world).map_or(axis, |eye| *eye.right() * axis.length()) * 0.5,
            Some((MarkLook::Stroke | MarkLook::Plate, wide)) => axis * 0.5 + axis.normalize_or_zero().cross(Vec3::Y).abs() * wide * 0.5,
            _ => Vec3::new(axis.length(), 0.0, axis.length()),
        };
        let mut middle = place.translation();
        if let Some(field) = world.get_resource::<HeightField>().filter(|_| matches!(look.map(|m| m.look), Some(MarkLook::Stroke | MarkLook::Plate))) {
            middle.y = height_at(field, middle.x, middle.z);
        }
        return Bounds::round([middle - reach, middle + reach].into_iter()).into_iter().collect();
    }
    let known = world.get::<Aabb>(entity).map(|b| Bounds::of(&place, (b.min().into(), b.max().into())));
    known.into_iter().collect()
}

/// The entity something of the world is drawn with.
pub fn entity_of(world: &mut World, subject: &Subject) -> Option<Entity> {
    match subject {
        Subject::Figure(id) => {
            let mut figures = world.query::<(Entity, &Figure)>();
            let of = figures.iter(world).filter(|(_, figure)| figure.draw.id == *id);
            // One who fell and one who took his id may both be there.
            of.min_by_key(|(_, figure)| figure.dead()).map(|(entity, _)| entity)
        }
        Subject::Structure(id) => world.get_resource::<Town>()?.structures.get(id).copied().filter(|e| world.get_entity(*e).is_ok()),
        Subject::Prop(id) => {
            let mut props = world.query::<(Entity, &Prop)>();
            let known = props.iter(world).find(|(_, prop)| prop.draw.id == *id).map(|(entity, _)| entity);
            known.or_else(|| sown_at(world, |sown| sown.seat == Seat::Timber(*id)))
        }
        Subject::Plant(tile, nth) => sown_at(world, |sown| sown.seat == Seat::Wild(*tile) && sown.nth == *nth),
        Subject::Drawn(entity) | Subject::Ui(entity) => world.get_entity(*entity).is_ok().then_some(*entity),
        Subject::Tile(_) => None,
    }
}

fn sown_at(world: &mut World, is: impl Fn(&Sown) -> bool) -> Option<Entity> {
    let mut plants = world.query::<(Entity, &Sown)>();
    plants.iter(world).find(|(_, sown)| is(sown)).map(|(entity, _)| entity)
}

/// The tiles of a row that is drawn as worked ground, or not at all.
fn footprint(world: &World, id: u64) -> Option<Vec<Bounds>> {
    let building = saladin_protocol::get::<Building>(world, id).filter(|_| world.contains_resource::<GameIndex>())?;
    let field = world.get_resource::<HeightField>();
    let tiles = saladin_sim::placement::covered(building.kind, building.at, building.facing);
    Some(tiles.map(|t| tile_bounds(field, IVec2::new(t.tx, t.ty))).collect())
}

/// Its name and the space it fills, as it was last drawn.
pub fn body(world: &mut World, subject: &Subject) -> Option<(String, Vec<Bounds>)> {
    if let Subject::Tile(tile) = subject {
        let kind = world.get_resource::<HeightField>().and_then(|f| ground_kind(f, Vec3::new(tile.x as f32 + 0.5, 0.0, tile.y as f32 + 0.5)));
        let name = kind.map_or("tile".into(), |kind| format!("{} tile", plain(kind)));
        return Some((format!("{name} {}, {}", tile.x, tile.y), vec![tile_bounds(world.get_resource::<HeightField>(), *tile)]));
    }
    let entity = entity_of(world, subject);
    if let (Subject::Structure(id), None) = (subject, entity) {
        world.get_resource::<GameIndex>()?;
        return Some((title(world, row_of(*id))?, footprint(world, row_of(*id))?));
    }
    let entity = entity?;
    match subject {
        Subject::Figure(_) => {
            let place = *world.get::<GlobalTransform>(entity)?;
            let figure = world.get::<Figure>(entity)?;
            let size = figure_box(world, figure, world.get::<Aabb>(entity));
            Some((figure_name(world, figure), vec![Bounds::of(&place, size)]))
        }
        Subject::Structure(_) => {
            let name = structure_name(world, world.get::<Structure>(entity)?);
            let mut bounds = piece_bounds(world, entity, None);
            if bounds.is_empty() {
                bounds = world.get::<GlobalTransform>(entity).map(|p| Bounds::of(p, (Vec3::ZERO, Vec3::ZERO))).into_iter().collect();
            }
            Some((name, bounds))
        }
        Subject::Prop(id) if world.get::<Prop>(entity).is_some() => {
            let name = prop_name(world, world.get::<Prop>(entity)?.draw.look, *id);
            Some((name, drawn_bounds(world, entity)))
        }
        _ => Some((drawn_name(world, entity), drawn_bounds(world, entity))),
    }
}

/// The subject a drawn entity stands for.
fn subject_of(world: &World, entity: Entity) -> Subject {
    if let Some(figure) = world.get::<Figure>(entity) {
        return Subject::Figure(figure.draw.id);
    }
    if let Some(prop) = world.get::<Prop>(entity) {
        return Subject::Prop(prop.draw.id);
    }
    match world.get::<Sown>(entity).map(|sown| (sown.seat, sown.nth)) {
        Some((Seat::Wild(tile), nth)) => Subject::Plant(tile, nth),
        Some((Seat::Timber(id), _)) => Subject::Prop(id),
        _ => Subject::Drawn(entity),
    }
}

/// Every mesh whose box the ray comes near.
fn near(world: &mut World, probe: &Probe) -> Vec<Entity> {
    type Drawn<'a> = (Entity, &'a GlobalTransform, &'a Aabb, &'a InheritedVisibility, Option<&'a RenderLayers>, Has<Laid>, Has<Banner>, Has<Cloud>);
    let mut all = world.query_filtered::<Drawn, With<Mesh3d>>();
    let mine = RenderLayers::default();
    let hits = all.iter(world).filter_map(|(entity, place, bounds, shown, layers, mark, banner, cloud)| {
        if !shown.get() || mark || banner || cloud || layers.is_some_and(|layers| !layers.intersects(&mine)) {
            return None;
        }
        let affine = place.affine();
        let middle = affine.transform_point3a(bounds.center);
        let size = affine.matrix3.x_axis.length_squared().max(affine.matrix3.y_axis.length_squared()).max(affine.matrix3.z_axis.length_squared()).sqrt();
        let reach = bounds.half_extents.length() * size;
        let far = (Vec3::from(middle) - probe.from).dot(probe.way).max(0.0);
        (probe.at(far).distance_squared(middle.into()) <= (reach + probe.slack * far).powi(2)).then_some(entity)
    });
    hits.collect()
}

fn is_sheet(world: &World, entity: Entity) -> bool {
    world.get::<Levels>(entity).is_none()
        && (world.get::<MeshMaterial3d<GroundMaterial>>(entity).is_some()
            || world.get::<MeshMaterial3d<WaterMaterial>>(entity).is_some()
            || world.get::<MeshMaterial3d<GrassMaterial>>(entity).is_some())
}

/// Everything under that pixel, nearest first; the tile comes last.
pub fn under(world: &mut World, pixel: Vec2) -> Vec<Found> {
    let mut out = interface_under(world, pixel);
    let Some(view) = View::of(world) else { return out };
    let Some(probe) = view.probe(world, pixel) else { return out };
    let mut hits: Vec<(f32, Subject)> = Vec::new();
    let mut homes: Vec<(f32, Entity)> = Vec::new();
    for entity in near(world, &probe) {
        if is_sheet(world, entity) {
            continue;
        }
        if world.get::<PieceOf>(entity).is_some() || world.get::<ChildOf>(entity).is_some_and(|c| world.get::<Structure>(c.parent()).is_some()) {
            let Some((home, file)) = piece_home(world, entity) else { continue };
            let works = world.get::<Structure>(home).is_some_and(|s| s.drawn_pieces().any(|p| p.entity == entity && p.works));
            let modelled = world.get::<PieceOf>(entity).is_some();
            let piece = Tried { entity, file, works };
            let far = if modelled { strike_piece(world, home, &piece, &probe) } else { strike_mesh(world, entity, &probe) };
            let Some(far) = far else { continue };
            hits.push((far, Subject::Drawn(entity)));
            match homes.iter_mut().find(|(_, known)| *known == home) {
                Some((near, _)) => *near = near.min(far),
                None => homes.push((far, home)),
            }
            continue;
        }
        let far = match subject_of(world, entity) {
            Subject::Figure(_) => strike_figure(world, entity, &probe),
            Subject::Prop(_) if world.get::<Prop>(entity).is_some() => strike_prop(world, entity, &probe),
            _ => strike_mesh(world, entity, &probe),
        };
        if let Some(far) = far {
            hits.push((far, subject_of(world, entity)));
        }
    }
    for (far, home) in homes {
        if let Some(structure) = world.get::<Structure>(home) {
            hits.push((far, Subject::Structure(structure.draw.id)));
        }
    }
    let banners: Vec<Entity> = world.query_filtered::<Entity, With<Banner>>().iter(world).collect();
    hits.extend(banners.into_iter().filter_map(|e| Some((strike_banner(world, e, &probe)?, Subject::Drawn(e)))));

    let field = world.get_resource::<HeightField>().cloned();
    let top = field.as_ref().and_then(|field| dip(&probe, |x, z| height_at(field, x, z)));
    let bed = field.as_ref().and_then(|field| dip(&probe, |x, z| bed_height_at(field, x, z)));
    let surface = top.map(|far| probe.at(far));
    let marks: Vec<Entity> = world.query_filtered::<Entity, With<Laid>>().iter(world).collect();
    for mark in marks.into_iter().filter(|e| shown(world, *e)).collect::<Vec<_>>() {
        if let Some((far, look)) = mark_strike(world, mark, &probe, &view, surface) {
            // It lies on the ground and not in it.
            hits.push((if look == MarkLook::Bar { far } else { far - 0.03 }, Subject::Drawn(mark)));
        }
    }
    if let (Some(field), Some(far), Some(at)) = (&field, top, surface) {
        let wet = height_at(field, at.x, at.z) > bed_height_at(field, at.x, at.z) + 1e-3;
        if wet && let Some(sheet) = sheet_at::<WaterMaterial>(world, at) {
            hits.push((far, Subject::Drawn(sheet)));
        }
        let grows = ground_kind(field, at).is_some_and(|kind| kind.sward().thick > 0.0);
        if !wet && grows && let Some(patch) = sheet_at::<GrassMaterial>(world, at) {
            hits.push((far - 0.01, Subject::Drawn(patch)));
        }
    }
    let bottom = bed.or(top);
    if let Some(far) = bottom {
        let at = probe.at(far);
        if let Some(id) = worked(world, at) {
            hits.push((far - 0.005, Subject::Structure(id)));
        }
        if let Some(sheet) = sheet_at::<GroundMaterial>(world, at) {
            hits.push((far, Subject::Drawn(sheet)));
        }
    }
    let mut found = effects(world, &view, &probe);
    // A piece and the whole it belongs to are met at once: the piece comes first.
    let rank = |subject: &Subject| u8::from(matches!(subject, Subject::Structure(_)));
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(rank(&a.1).cmp(&rank(&b.1))));
    for (far, subject) in hits {
        if let Some((name, bounds)) = body(world, &subject) {
            found.push(Found { subject, name, depth: far, at: Some(probe.at(far)), frame: view.frame(&bounds) });
        }
    }
    found.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    out.append(&mut found);
    if let Some(far) = bottom {
        let at = probe.at(far);
        let subject = Subject::Tile(at.xz().floor().as_ivec2());
        if let Some((name, bounds)) = body(world, &subject) {
            out.push(Found { subject, name, depth: far, at: Some(at), frame: view.frame(&bounds) });
        }
    }
    out
}

/// A road, a ditch or a plan on this ground: rows with no model of their own.
fn worked(world: &World, at: Vec3) -> Option<u64> {
    let tile = Tile::new(at.x.floor() as i32, at.z.floor() as i32);
    let works = world.get_resource::<Works>()?;
    let me = world.get_resource::<saladin_bridge::LocalPlayer>().map_or(0, |me| me.id);
    let id = works.cell(tile).map(|cell| cell.id).or_else(|| works.plan(me, tile))?;
    let undrawn = world.get_resource::<Town>().is_none_or(|town| !town.structures.contains_key(&id));
    let building = saladin_protocol::get::<Building>(world, id)?;
    let laid = crate::render::sync::structure_look(building.kind, building.level).is_none();
    (undrawn && (laid || building.state == BuildState::Blueprint)).then_some(id)
}

/// The same thing again after the camera or the thing itself has moved. `None`
/// once it is gone.
pub fn again(world: &mut World, subject: &Subject) -> Option<Found> {
    if let Subject::Ui(entity) = subject {
        return interface_piece(world, *entity);
    }
    let view = View::of(world)?;
    let (name, bounds) = body(world, subject)?;
    let middle = bounds.iter().map(Bounds::middle).sum::<Vec3>() / bounds.len().max(1) as f32;
    let at = (!bounds.is_empty()).then_some(middle);
    Some(Found { subject: subject.clone(), name, depth: view.away(middle), at, frame: view.frame(&bounds) })
}

type Piece<'a> = (Entity, &'a ComputedNode, &'a UiGlobalTransform, &'a InheritedVisibility, &'a ComputedStackIndex, Option<&'a CalculatedClip>);
type Looks<'a> = (Option<&'a BackgroundColor>, Option<&'a BorderColor>, Option<&'a Pickable>);
/// Whether it wears words, a picture or a surface.
type Wears = (Has<Text>, Has<ImageNode>, Has<EditableText>, Has<MaterialNode<SurfaceMaterial>>, Has<MaterialNode<ChartMaterial>>);

/// Draws something itself or stops the pointer. The rest only hold others.
fn is_something(node: &ComputedNode, (fill, border, pick): Looks, wears: [bool; 5]) -> bool {
    let edged = node.border().max_inset.max(node.border().min_inset).max_element() > 0.0;
    wears.contains(&true)
        || fill.is_some_and(|fill| fill.0.alpha() > 0.0)
        || edged && border.is_some_and(|b| [b.top, b.right, b.bottom, b.left].iter().any(|c| c.alpha() > 0.0))
        || pick.is_some_and(|pick| *pick != Pickable::IGNORE)
}

pub fn is_own(world: &World, entity: Entity) -> bool {
    let mut at = Some(entity);
    while let Some(entity) = at {
        if world.get::<Named>(entity).is_some_and(|mark| mark.0.starts_with(OWN)) {
            return true;
        }
        at = world.get::<ChildOf>(entity).map(ChildOf::parent);
    }
    false
}

fn interface_under(world: &mut World, pixel: Vec2) -> Vec<Found> {
    let mut state: SystemState<Query<(Piece, Looks, Wears)>> = SystemState::new(world);
    let Ok(pieces) = state.get(world) else { return Vec::new() };
    let mut hits: Vec<(u32, Entity, bool)> = pieces
        .iter()
        .filter(|((_, node, at, shown, _, clip), ..)| {
            shown.get() && !node.is_empty() && node.contains_point(**at, pixel) && clip.is_none_or(|clip| clip.contains_point(pixel))
        })
        .map(|((entity, node, _, _, stack, _), looks, (a, b, c, d, e))| (stack.0, entity, is_something(node, looks, [a, b, c, d, e])))
        .collect();
    hits.retain(|(_, entity, _)| !is_own(world, *entity));
    // An empty holder is only worth telling when something in it was met.
    let mut holders = std::collections::HashSet::new();
    for (_, entity, _) in hits.iter().filter(|hit| hit.2) {
        let mut at = Some(*entity);
        while let Some(entity) = at {
            holders.insert(entity);
            at = world.get::<ChildOf>(entity).map(ChildOf::parent);
        }
    }
    hits.retain(|(_, entity, _)| holders.contains(entity));
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.0));
    hits.into_iter().filter_map(|(_, entity, _)| interface_piece(world, entity)).collect()
}

/// Everything written in a piece of the interface.
pub fn words_in(world: &World, entity: Entity) -> String {
    let mut words = Vec::new();
    let mut open = vec![entity];
    while let Some(entity) = open.pop() {
        words.extend(world.get::<Text>(entity).map(|text| text.0.clone()));
        words.extend(world.get::<TextSpan>(entity).map(|text| text.0.clone()));
        words.extend(world.get::<EditableText>(entity).map(|text| text.value().to_string()));
        if let Some(kids) = world.get::<Children>(entity) {
            open.extend(kids.iter().rev());
        }
    }
    words.join(" ")
}

fn interface_name(world: &World, entity: Entity) -> String {
    let words = words_in(world, entity);
    let told = if words.chars().count() > 40 { words.chars().take(37).chain("...".chars()).collect() } else { words };
    let what = if let Some(mark) = world.get::<Named>(entity) {
        mark.0.to_string()
    } else if world.get::<Acts>(entity).is_some_and(|acts| acts.left.is_some() || acts.right.is_some()) {
        "button".into()
    } else if world.get::<EditableText>(entity).is_some() {
        "entry".into()
    } else if world.get::<Text>(entity).is_some() {
        "words".into()
    } else if world.get::<ImageNode>(entity).is_some() {
        "picture".into()
    } else if world.get::<MaterialNode<ChartMaterial>>(entity).is_some() {
        "chart".into()
    } else if world.get::<MaterialNode<SurfaceMaterial>>(entity).is_some() {
        "panel".into()
    } else {
        "holder".into()
    };
    if told.is_empty() { what } else { format!("{what} \"{told}\"") }
}

/// The part of the picture a piece of the interface shows itself in.
fn interface_frame(world: &World, entity: Entity) -> Option<Rect> {
    let (node, place) = (world.get::<ComputedNode>(entity)?, world.get::<UiGlobalTransform>(entity)?);
    let round = |half: Vec2, middle: Vec2, at: &bevy::math::Affine2| {
        let corners = [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, 1.0), Vec2::ONE];
        let corners = corners.map(|c| at.transform_point2(middle + c * half));
        corners.into_iter().skip(1).fold(Rect { min: corners[0], max: corners[0] }, |r, p| r.union_point(p))
    };
    let mut frame = round(node.size() * 0.5, Vec2::ZERO, place);
    match world.get::<CalculatedClip>(entity) {
        Some(CalculatedClip::FullyClipped) => return Some(Rect::default()),
        Some(CalculatedClip::Rects(rects)) => {
            for clip in rects.iter() {
                frame = frame.intersect(round(clip.rect.half_size(), clip.rect.center(), &clip.world_to_clip_local.inverse()));
            }
        }
        None => {}
    }
    Some(frame)
}

fn interface_piece(world: &mut World, entity: Entity) -> Option<Found> {
    let stack = world.get::<ComputedStackIndex>(entity)?.0;
    let picture = View::of(world).map(|view| Rect::from_corners(Vec2::ZERO, view.size));
    let frame = interface_frame(world, entity)?;
    let frame = picture.map_or(frame, |picture| frame.intersect(picture));
    let frame = if frame.is_empty() { Rect::default() } else { frame };
    Some(Found { subject: Subject::Ui(entity), name: interface_name(world, entity), depth: -1.0 - stack as f32, at: None, frame })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ui::CalculatedClipRect;

    const PICTURE: Vec2 = Vec2::new(800.0, 600.0);

    fn view(eye: Transform) -> View {
        let lens = bevy::math::proj::perspective_infinite_reverse(0.7, PICTURE.x / PICTURE.y, 0.1);
        View {
            eye: eye.into(),
            size: PICTURE,
            clip: lens * eye.to_matrix().inverse(),
            focal: lens.y_axis.y * PICTURE.y * 0.5,
            scale: 1.0,
        }
    }

    fn cube(at: Vec3) -> [Bounds; 1] {
        [Bounds { place: GlobalTransform::from_translation(at), low: Vec3::splat(-0.5), high: Vec3::splat(0.5) }]
    }

    #[test]
    fn a_frame_is_as_wide_as_the_thing_looks() {
        let view = view(Transform::from_xyz(0.0, 0.0, 10.0));
        let frame = view.frame(&cube(Vec3::ZERO));
        assert!((frame.center() - PICTURE * 0.5).length() < 0.01);
        // Its near face lies nine and a half tiles off.
        assert!((frame.width() - view.focal / 9.5).abs() < 0.01);
    }

    #[test]
    fn a_frame_ends_with_the_picture() {
        let view = view(Transform::from_xyz(0.0, 0.0, 10.0));
        let picture = Rect::from_corners(Vec2::ZERO, PICTURE);
        assert_eq!(view.frame(&cube(Vec3::Z * 10.0)), picture, "the eye is inside it");
        assert!(view.frame(&cube(Vec3::Z * 20.0)).is_empty(), "it lies behind the eye");
        assert!(view.frame(&cube(Vec3::X * 90.0)).is_empty(), "it lies beside the picture");
        let half = view.frame(&cube(Vec3::new(-0.5, 0.0, 9.7)));
        assert!(half.min.x == 0.0 && half.max.x <= PICTURE.x && !half.is_empty());
    }

    #[test]
    fn a_ray_meets_a_hillside_where_it_goes_under() {
        let probe = Probe { from: Vec3::new(0.0, 10.0, 0.0), way: Vec3::new(1.0, -1.0, 0.0).normalize(), slack: 0.0 };
        let at = probe.at(dip(&probe, |x, _| x * 0.25).unwrap());
        assert!((at - Vec3::new(8.0, 2.0, 0.0)).length() < 1e-2);
        let up = Probe { way: Vec3::Y, ..probe };
        assert!(dip(&up, |_, _| 0.0).is_none());
    }

    #[test]
    fn a_name_out_of_the_code_reads_as_words() {
        assert_eq!(plain(FigureLook::SpearGuard), "spear guard");
    }

    fn node(world: &mut World, under: Option<Entity>, stack: u32, at: Rect, fill: Option<Color>) -> Entity {
        let piece = (
            ComputedNode { size: at.size(), ..default() },
            UiGlobalTransform::from_translation(at.center()),
            ComputedStackIndex(stack),
            InheritedVisibility::VISIBLE,
            Pickable::IGNORE,
        );
        let entity = world.spawn(piece).id();
        if let Some(fill) = fill {
            world.entity_mut(entity).insert(BackgroundColor(fill));
        }
        if let Some(under) = under {
            world.entity_mut(entity).insert(ChildOf(under));
        }
        entity
    }

    fn pieces(world: &mut World, at: Vec2) -> Vec<Entity> {
        let found = under(world, at).into_iter().map(|found| match found.subject {
            Subject::Ui(entity) => entity,
            other => panic!("{other:?} is no piece of the interface"),
        });
        found.collect()
    }

    #[test]
    fn the_topmost_piece_comes_first_and_an_empty_holder_only_with_what_it_holds() {
        let mut world = World::new();
        let all = Rect::from_corners(Vec2::ZERO, PICTURE);
        let screen = node(&mut world, None, 0, all, None);
        let card = node(&mut world, Some(screen), 1, Rect::new(100.0, 100.0, 300.0, 300.0), Some(Color::WHITE));
        let button = node(&mut world, Some(card), 2, Rect::new(150.0, 150.0, 200.0, 200.0), Some(Color::BLACK));
        assert_eq!(pieces(&mut world, Vec2::new(160.0, 160.0)), [button, card, screen]);
        assert_eq!(pieces(&mut world, Vec2::new(250.0, 250.0)), [card, screen]);
        assert!(pieces(&mut world, Vec2::new(500.0, 500.0)).is_empty(), "nothing is drawn there");
        world.entity_mut(button).insert(InheritedVisibility::HIDDEN);
        assert_eq!(pieces(&mut world, Vec2::new(160.0, 160.0)), [card, screen]);
    }

    #[test]
    fn what_a_list_has_scrolled_away_is_not_met() {
        let mut world = World::new();
        let line = node(&mut world, None, 0, Rect::new(0.0, 0.0, 100.0, 100.0), Some(Color::WHITE));
        let window = CalculatedClipRect { rect: Rect::new(0.0, 0.0, 100.0, 40.0), ..default() };
        world.entity_mut(line).insert(CalculatedClip::Rects([window].into_iter().collect()));
        assert_eq!(pieces(&mut world, Vec2::new(50.0, 20.0)), [line]);
        assert!(pieces(&mut world, Vec2::new(50.0, 60.0)).is_empty());
        assert_eq!(again(&mut world, &Subject::Ui(line)).unwrap().frame, Rect::new(0.0, 0.0, 100.0, 40.0));
    }

    #[test]
    fn the_inspector_never_finds_itself() {
        let mut world = World::new();
        let game = node(&mut world, None, 0, Rect::new(0.0, 0.0, 100.0, 100.0), Some(Color::WHITE));
        let bench = node(&mut world, None, 1, Rect::new(0.0, 0.0, 100.0, 100.0), Some(Color::WHITE));
        world.entity_mut(bench).insert(Named("inspector.card"));
        node(&mut world, Some(bench), 2, Rect::new(0.0, 0.0, 100.0, 100.0), Some(Color::WHITE));
        assert_eq!(pieces(&mut world, Vec2::splat(50.0)), [game]);
    }
}
