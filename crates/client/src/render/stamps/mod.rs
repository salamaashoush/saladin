//! What has happened to the ground: earth worn bare by feet, scorch, blood and
//! churned mud, and the worked yard around every building. The map is only a
//! picture. Nothing in the simulation reads it.

pub mod crowd;

use std::collections::{HashMap, HashSet};

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::core_pipeline::schedule::camera_driver;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::storage_buffer_read_only_sized;
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderGraph, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, RenderApp, RenderStartup};
use bytemuck::{Pod, Zeroable};
use saladin_bridge::Screen;
use saladin_protocol::Tick;
use saladin_sim::WORLD_SIZE;

use crate::render::actors::ActorSystems;
use crate::render::actors::catalogue::CATALOGUE;
use crate::render::actors::scene::{PropDraw, ActorId, ActorScene, FigureLook, GroundLook, Stage, StructureDraw, StructureLook};
use crate::terrain::HeightField;

/// Rgba8Unorm over the playable square: wear, scorch, churned mud, yard.
pub const STAMP_MAP: Handle<Image> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a22");
const TEXELS_PER_TILE: u32 = 4;
/// Stamps reach the GPU this often.
const INTERVAL: f32 = 0.1;
/// Ticks between steps of the fade. A path nobody uses lasts about ten minutes.
const FADE_TICKS: u64 = 48;
/// Tiles a walker covers between two marks.
const STRIDE: f32 = 0.45;

/// Mirrors `Stamp` in `stamps.wesl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Stamp {
    pub centre: Vec2,
    pub reach: Vec2,
    pub turn: Vec2,
    pub square: f32,
    pub seed: f32,
    pub amount: Vec4,
}

/// Ground kept bare, as the shader reads the last channel; twice that is a road.
const TRODDEN: Vec4 = Vec4::new(0.0, 0.0, 0.0, 0.5);

impl Stamp {
    fn disc(at: Vec2, radius: f32, amount: Vec4) -> Self {
        let seed = (at.x * 12.9898 + at.y * 78.233).sin().abs();
        Self { centre: at, reach: Vec2::splat(radius), turn: Vec2::X, square: 0.0, seed, amount }
    }

    pub fn wear(at: Vec2, radius: f32, strength: f32) -> Self {
        Self::disc(at, radius, Vec4::new(strength, 0.0, 0.0, 0.0))
    }

    pub fn scorch(at: Vec2, radius: f32, strength: f32) -> Self {
        Self::disc(at, radius, Vec4::new(0.0, strength, 0.0, 0.0))
    }

    pub fn churn(at: Vec2, radius: f32, strength: f32) -> Self {
        Self::disc(at, radius, Vec4::new(0.0, 0.0, strength, 0.0))
    }

    fn yard(at: Vec2, half: f32) -> Self {
        Self { square: 1.0, reach: Vec2::splat(half), ..Self::disc(at, half, TRODDEN) }
    }

    /// Stones laid edge to edge on a bed of earth.
    fn paving(at: Vec2, half: f32) -> Self {
        Self { amount: Vec4::W * 1.4, ..Self::yard(at, half) }
    }
}

/// Marks waiting to be pressed into the ground. Anything in the client may add
/// one; they show within a tenth of a second.
#[derive(Resource, Default)]
pub struct StampLog {
    pending: Vec<Stamp>,
    yards: Vec<Stamp>,
    yards_changed: bool,
    fades: u32,
    cleared: bool,
}

impl StampLog {
    pub fn press(&mut self, stamp: Stamp) {
        self.pending.push(stamp);
    }

    /// Worked ground about a building that takes in this place.
    pub fn yard_at(&self, at: Vec2) -> Option<&Stamp> {
        self.yards.iter().find(|yard| (at - yard.centre).abs().cmple(yard.reach).all())
    }

    /// Nobody has set foot here.
    pub fn wipe(&mut self) {
        *self = Self { cleared: true, ..Self::default() };
    }
}

/// What one trip to the GPU carries.
#[derive(Default)]
struct Batch {
    stamps: Vec<Stamp>,
    /// Every yard, when any of them changed.
    yards: Option<Vec<Stamp>>,
    fades: u32,
    clear: bool,
}

#[derive(Resource, Default)]
struct Outbox {
    batch: Option<Batch>,
}

pub struct StampPlugin;

impl Plugin for StampPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(crowd::CrowdPlugin);
        bevy::asset::embedded_asset!(app, "stamps.wesl");
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(&STAMP_MAP, blank_map())
            .expect("a uuid handle always has a slot");
        app.init_resource::<StampLog>()
            .init_resource::<Outbox>()
            .add_systems(OnEnter(Screen::Playing), |mut log: ResMut<StampLog>| {
                log.wipe();
            })
            .add_systems(
                Update,
                (press_feet, scorch, lay_yards, fade, post)
                    .chain()
                    .after(ActorSystems::Draw)
                    .run_if(in_state(Screen::Playing)),
            );
        let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
        render
            .init_resource::<Press>()
            .add_systems(RenderStartup, init)
            .add_systems(ExtractSchedule, collect)
            .add_systems(RenderGraph, press.before(camera_driver));
    }
}

fn blank_map() -> Image {
    let size = WORLD_SIZE as u32 * TEXELS_PER_TILE;
    let mut image = Image::new_fill(
        Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0; 4],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage =
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    image.sampler = ImageSampler::linear();
    image
}

struct Walker {
    marked: Vec2,
    at: Vec2,
    seen: u64,
}

/// How broad a track it leaves; nothing for what swims or flies.
fn girth(look: FigureLook) -> Option<f32> {
    use FigureLook::*;
    match look {
        Barge | Galley | RoundShip | FireGalley | Skiff | Gull | Tunny | Carp => None,
        Knight | Turcopole | Turkmen | Mamluk => Some(0.38),
        Ram | Mangonel => Some(0.5),
        _ => Some(0.26),
    }
}

/// Feet, hooves and wheels each wear the turf where they pass, and churn it
/// where they fall.
fn press_feet(
    scene: Res<ActorScene>,
    field: Option<Res<HeightField>>,
    mut log: ResMut<StampLog>,
    mut walkers: Local<HashMap<ActorId, Walker>>,
    mut last: Local<u64>,
) {
    let Some(field) = field else { return };
    if *last == scene.revision {
        return;
    }
    *last = scene.revision;
    for id in &scene.fallen {
        if let Some(walker) = walkers.get(id) {
            log.press(Stamp::churn(walker.at, 0.71, 0.35));
        }
    }
    for draw in &scene.figures {
        let Some(girth) = girth(draw.look) else { continue };
        let at = draw.at.xz();
        let walker = walkers.entry(draw.id).or_insert(Walker { marked: at, at, seen: 0 });
        (walker.at, walker.seen) = (at, scene.revision);
        let gone = walker.marked.distance(at);
        if gone < STRIDE {
            continue;
        }
        walker.marked = at;
        let ground = crate::terrain::bed_height_at(&field, at.x, at.y);
        let wading = crate::terrain::height_at(&field, at.x, at.y) > ground;
        let aloft = draw.at.y > ground + 0.4;
        // A jump is a landing or a restore, not a walk.
        if gone < 4.0 && !wading && !aloft {
            log.press(Stamp::wear(at, girth + 0.28, (girth * 0.09).clamp(0.02, 0.10)));
        }
    }
    walkers.retain(|_, walker| walker.seen == scene.revision);
}

/// A building that burned down leaves its scorch.
fn scorch(scene: Res<ActorScene>, mut log: ResMut<StampLog>, mut marked: Local<HashSet<ActorId>>) {
    if !scene.is_changed() {
        return;
    }
    let burnt = scene.structures.iter().filter(|draw| draw.stage == Stage::Rubble && draw.health < 0.5);
    let mut now = HashSet::new();
    for draw in burnt {
        now.insert(draw.id);
        if !marked.contains(&draw.id) {
            log.press(Stamp::scorch(draw.at.xz(), CATALOGUE.structure(draw.look).size * 0.5 + 0.9, 0.9));
        }
    }
    *marked = now;
}

/// How far bare earth reaches past a building's walls; the last tile of it is
/// ragged. Nobody treads a yard
/// along a wall, but stones that fall from one bury the grass.
fn skirt(draw: &StructureDraw) -> Option<f32> {
    use StructureLook::*;
    match draw.look {
        CityGround | CityWall | CityTower | Palisade | Stakes => None,
        Wall | HighWall | Stair | HighStair => (draw.stage == Stage::Rubble).then_some(0.25),
        Farm | Orchard => Some(0.35),
        // Bare earth would give it away.
        Postern => None,
        Gallery | Spoil => Some(0.6),
        LowKeep | Keep | HighKeep => Some(3.0),
        _ => Some(1.7),
    }
}

/// Ground that is ploughed or dug: no grass grows through it.
fn dug_up(draw: &PropDraw) -> Option<Stamp> {
    if draw.look.starts_with("crop_") {
        return Some(Stamp::yard(draw.at.xz(), 1.45));
    }
    draw.look.starts_with("lode_").then(|| Stamp::disc(draw.at.xz(), 1.15 * draw.scale.x, TRODDEN))
}

/// Yards are stamped from what stands, so a restored match has them all.
fn lay_yards(scene: Res<ActorScene>, mut log: ResMut<StampLog>, mut known: Local<Vec<ActorId>>) {
    if !scene.is_changed() && !log.cleared {
        return;
    }
    let trodden = || {
        let begun = scene.structures.iter().filter(|draw| !matches!(draw.stage, Stage::Plan | Stage::Laid));
        begun.filter_map(|draw| skirt(draw).map(|skirt| (draw, skirt)))
    };
    let dug = || scene.props.iter().chain(scene.standing.iter()).filter_map(|draw| Some((draw.id, dug_up(draw)?)));
    let mut now: Vec<ActorId> = trodden().map(|(draw, _)| draw.id).chain(dug().map(|(id, _)| id)).collect();
    now.extend(scene.grounds.iter().map(|dug| (dug.look as u64) << 40 | ((dug.at.y * 4.0) as u64) << 20 | (dug.at.x * 4.0) as u64));
    now.sort_unstable();
    if *known == now && !log.cleared {
        return;
    }
    *known = now;
    log.yards = trodden()
        .map(|(draw, skirt)| Stamp::yard(draw.at.xz(), CATALOGUE.structure(draw.look).size * 0.5 + skirt))
        .chain(dug().map(|(_, stamp)| stamp))
        .chain(scene.grounds.iter().map(|dug| {
            let laid = match dug.look {
                GroundLook::Road => Stamp::paving(dug.at, 0.98),
                GroundLook::Ditch => Stamp { amount: Vec4::new(0.0, 0.0, 0.45, 0.6), ..Stamp::yard(dug.at, 1.0) },
                GroundLook::Pitch => Stamp { amount: Vec4::new(0.0, 0.55, 0.0, 0.6), ..Stamp::yard(dug.at, 0.9) },
            };
            Stamp { turn: dug.slant.map_or(laid.turn, Vec2::normalize), ..laid }
        }))
        .collect();
    log.yards_changed = true;
}

fn fade(tick: Res<Tick>, mut log: ResMut<StampLog>, mut last: Local<u64>) {
    if tick.0 < *last {
        *last = tick.0;
    }
    if tick.0 - *last >= FADE_TICKS {
        *last = tick.0;
        log.fades += 1;
    }
}

fn post(time: Res<Time>, mut log: ResMut<StampLog>, mut outbox: ResMut<Outbox>, mut waited: Local<f32>) {
    *waited += time.delta_secs();
    let idle = log.pending.is_empty() && !log.yards_changed && log.fades == 0 && !log.cleared;
    if *waited < INTERVAL || idle || outbox.batch.is_some() {
        return;
    }
    *waited = 0.0;
    outbox.batch = Some(Batch {
        stamps: std::mem::take(&mut log.pending),
        yards: std::mem::take(&mut log.yards_changed).then(|| log.yards.clone()),
        fades: std::mem::take(&mut log.fades),
        clear: std::mem::take(&mut log.cleared),
    });
}

#[derive(Resource)]
struct StampPipelines {
    layout: BindGroupLayoutDescriptor,
    stamp: CachedRenderPipelineId,
    fade: CachedRenderPipelineId,
    wipe_yards: CachedRenderPipelineId,
}

#[derive(Resource, Default)]
struct Press {
    batch: Option<Batch>,
}

fn collect(mut main: ResMut<MainWorld>, mut press: ResMut<Press>) {
    if press.batch.is_none() {
        press.batch = main.resource_mut::<Outbox>().batch.take();
    }
}

fn init(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let layout = BindGroupLayoutDescriptor::new(
        "ground_stamps",
        &BindGroupLayoutEntries::single(
            ShaderStages::VERTEX_FRAGMENT,
            storage_buffer_read_only_sized(false, BufferSize::new(size_of::<Stamp>() as u64)),
        ),
    );
    let shader: Handle<Shader> = assets.load("embedded://saladin_client/render/stamps/stamps.wesl");
    let pipeline = |label: &'static str, vertex: &'static str, fragment: &'static str, blend, write_mask, layout| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(label.into()),
            layout,
            vertex: VertexState { shader: shader.clone(), entry_point: Some(vertex.into()), ..default() },
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(fragment.into()),
                targets: vec![Some(ColorTargetState { format: TextureFormat::Rgba8Unorm, blend, write_mask })],
                ..default()
            }),
            ..default()
        })
    };
    let component = |operation| BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation };
    let marks = BlendState { color: component(BlendOperation::Add), alpha: component(BlendOperation::Max) };
    let lift = BlendState { color: component(BlendOperation::ReverseSubtract), alpha: component(BlendOperation::Add) };
    commands.insert_resource(StampPipelines {
        stamp: pipeline("ground_stamp", "vertex", "fragment", Some(marks), ColorWrites::ALL, vec![layout.clone()]),
        fade: pipeline("ground_fade", "everywhere", "fade", Some(lift), ColorWrites::COLOR, vec![]),
        wipe_yards: pipeline("ground_wipe_yards", "everywhere", "wipe", None, ColorWrites::ALPHA, vec![]),
        layout,
    });
}

fn press(
    mut context: RenderContext,
    mut press: ResMut<Press>,
    pipelines: Option<Res<StampPipelines>>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    if press.batch.is_none() {
        return;
    }
    let (Some(pipelines), Some(map)) = (pipelines, images.get(&STAMP_MAP)) else { return };
    let ready = [pipelines.stamp, pipelines.fade, pipelines.wipe_yards].map(|id| cache.get_render_pipeline(id));
    let [Some(stamp), Some(fade), Some(wipe)] = ready else { return };
    let Some(batch) = press.batch.take() else { return };
    let marks: Vec<Stamp> = batch.yards.iter().flatten().chain(&batch.stamps).copied().collect();
    let bind_group = (!marks.is_empty()).then(|| {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("ground_stamps"),
            size: size_of_val(marks.as_slice()) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&marks));
        device.create_bind_group(
            "ground_stamps",
            &cache.get_bind_group_layout(&pipelines.layout),
            &BindGroupEntries::single(buffer.as_entire_binding()),
        )
    });
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let load = if batch.clear { LoadOp::Clear(Default::default()) } else { LoadOp::Load };
    let mut pass = context.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("ground_stamps"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: &map.texture_view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations { load, store: StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = recorder.pass_span(&mut pass, "ground_stamps");
    if batch.fades > 0 {
        pass.set_pipeline(fade);
        pass.draw(0..3, 0..batch.fades);
    }
    if batch.yards.is_some() {
        pass.set_pipeline(wipe);
        pass.draw(0..3, 0..1);
    }
    if let Some(bind_group) = &bind_group {
        pass.set_pipeline(stamp);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..marks.len() as u32);
    }
    span.end(&mut pass);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_reads_a_stamp_the_way_rust_writes_it() {
        let source = include_str!("stamps.wesl");
        let body = source.split("struct Stamp {").nth(1).unwrap().split('}').next().unwrap();
        let fields: Vec<_> = body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .map(|line| line.trim_end_matches(',').split_once(": ").unwrap())
            .collect();
        assert_eq!(fields.iter().map(|f| f.0).collect::<Vec<_>>(), ["centre", "reach", "turn", "square", "seed", "amount"]);
        assert_eq!(std::mem::offset_of!(Stamp, amount), 32);
        assert_eq!(size_of::<Stamp>(), 48);
        assert!(source.contains(&format!("const EDGE: f32 = {:.1};", WORLD_SIZE as f32)));
    }

    #[test]
    fn marks_wait_for_the_interval_and_leave_once() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(40)))
            .init_resource::<StampLog>()
            .init_resource::<Outbox>()
            .add_systems(Update, post);
        app.world_mut().resource_mut::<StampLog>().press(Stamp::scorch(Vec2::splat(20.0), 2.0, 0.5));
        app.update();
        app.update();
        assert!(app.world().resource::<Outbox>().batch.is_none());
        app.update();
        app.update();
        let batch = app.world_mut().resource_mut::<Outbox>().batch.take().expect("the marks go out together");
        assert_eq!(batch.stamps.len(), 1);
        assert!(batch.yards.is_none() && !batch.clear);
        for _ in 0..5 {
            app.update();
        }
        assert!(app.world().resource::<Outbox>().batch.is_none(), "nothing new, nothing sent");
    }

    #[test]
    fn only_the_fallen_and_the_burnt_leave_a_mark() {
        use crate::render::actors::scene::{FigureDraw, Livery, StructureDraw};
        let mut app = App::new();
        let map = crate::render::core::sim_source::laid(11, 1);
        let field = HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&map)));
        app.insert_resource(field)
            .init_resource::<StampLog>()
            .init_resource::<ActorScene>()
            .add_systems(Update, (press_feet, scorch).chain());
        let man = |id: u64, x: f32| FigureDraw::new(id, FigureLook::Archer, Livery::default(), Vec3::new(x, 0.0, 9.0), 0.0);
        let house = |id: u64, health: f32, stage| {
            let at = Vec3::new(id as f32, 0.0, 30.0);
            StructureDraw { health, stage, ..StructureDraw::new(id, StructureLook::House, Livery::default(), at, 0.0) }
        };
        let mut scene = app.world_mut().resource_mut::<ActorScene>();
        scene.begin(0.05);
        scene.figures.extend([man(1, 10.0), man(2, 20.0)]);
        scene.structures.extend([house(50, 0.1, Stage::Standing), house(60, 1.0, Stage::Standing)]);
        app.update();
        assert!(app.world().resource::<StampLog>().pending.is_empty());
        let mut scene = app.world_mut().resource_mut::<ActorScene>();
        scene.begin(0.05);
        scene.fallen.push(1);
        scene.structures.extend([house(50, 0.1, Stage::Rubble), house(60, 1.0, Stage::Rubble)]);
        app.update();
        let marks: Vec<_> =
            app.world().resource::<StampLog>().pending.iter().map(|m| (m.centre.x, m.amount.y > 0.0)).collect();
        assert_eq!(marks, [(10.0, false), (50.0, true)], "stepping out of sight and being pulled down leave nothing");
    }
}
