//! What has happened to the ground: earth worn bare by feet, scorch, blood and
//! churned mud, and the worked yard around every building. The map is only a
//! picture. Nothing in the simulation reads it.

use std::collections::HashMap;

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
use saladin_protocol::{Building, GameId, Pos, Tick, Unit};
use saladin_sim::{BuildState, BuildingKind, Domain, WORLD_SIZE, building_def, unit_def};

use crate::GameState;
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
        Self { square: 1.0, reach: Vec2::splat(half), ..Self::disc(at, half, Vec4::W) }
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
        bevy::asset::embedded_asset!(app, "stamps.wesl");
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(&STAMP_MAP, blank_map())
            .expect("a uuid handle always has a slot");
        app.init_resource::<StampLog>()
            .init_resource::<Outbox>()
            .add_systems(OnEnter(GameState::Playing), |mut log: ResMut<StampLog>| {
                *log = StampLog { cleared: true, ..default() };
            })
            .add_systems(
                Update,
                (press_feet, mark_losses, lay_yards, fade, post).chain().run_if(in_state(GameState::Playing)),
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
    seen: u64,
}

/// Feet, hooves and wheels each wear the turf where they pass.
fn press_feet(
    tick: Res<Tick>,
    field: Option<Res<HeightField>>,
    units: Query<(&GameId, &Pos, &Unit)>,
    mut log: ResMut<StampLog>,
    mut walkers: Local<HashMap<u64, Walker>>,
    mut last: Local<u64>,
) {
    let Some(field) = field else { return };
    if *last == tick.0 {
        return;
    }
    *last = tick.0;
    for (id, pos, unit) in &units {
        let def = unit_def(unit.kind);
        if unit.hp <= 0 || unit.garrisoned_in != 0 || def.domain != Domain::Land {
            continue;
        }
        let at = Vec2::new(pos.pos.x.to_num(), pos.pos.y.to_num());
        let walker = walkers.entry(id.0).or_insert(Walker { marked: at, seen: tick.0 });
        walker.seen = tick.0;
        let gone = walker.marked.distance(at);
        if gone < STRIDE {
            continue;
        }
        walker.marked = at;
        let wading = crate::terrain::height_at(&field, at.x, at.y) > crate::terrain::bed_height_at(&field, at.x, at.y);
        // A jump is a landing or a restore, not a walk.
        if gone < 4.0 && !wading {
            let girth = def.radius.to_num::<f32>();
            log.press(Stamp::wear(at, girth + 0.28, (girth * 0.09).clamp(0.02, 0.10)));
        }
    }
    let now = tick.0;
    walkers.retain(|_, walker| walker.seen == now);
}

/// The ground remembers where men died and where buildings burned down. A
/// building taken down in good repair leaves no scorch.
fn mark_losses(
    tick: Res<Tick>,
    units: Query<(&GameId, &Pos, &Unit)>,
    buildings: Query<(&GameId, &Pos, &Building)>,
    mut log: ResMut<StampLog>,
    mut standing: Local<HashMap<u64, Option<Stamp>>>,
    mut last: Local<u64>,
) {
    if tick.0 < *last || log.cleared {
        standing.clear();
    } else if *last == tick.0 {
        return;
    }
    *last = tick.0;
    let place = |pos: &Pos| Vec2::new(pos.pos.x.to_num(), pos.pos.y.to_num());
    let mut now = HashMap::with_capacity(standing.len());
    for (id, pos, unit) in &units {
        let def = unit_def(unit.kind);
        let at = place(pos);
        let afoot = unit.garrisoned_in == 0 && def.domain == Domain::Land;
        now.insert(id.0, afoot.then(|| Stamp::churn(at, def.radius.to_num::<f32>() + 0.45, 0.35)));
    }
    for (id, pos, building) in &buildings {
        let def = building_def(building.kind);
        let at = place(pos);
        let burning = building.state != BuildState::Site && building.hp * 2 < def.max_hp;
        now.insert(id.0, burning.then(|| Stamp::scorch(at, def.footprint as f32 * 0.5 + 0.9, 0.9)));
    }
    for (id, mark) in standing.drain() {
        if !now.contains_key(&id) && let Some(stamp) = mark {
            log.press(stamp);
        }
    }
    *standing = now;
}

/// Yards are stamped from the building rows, so a restored match has them all.
fn lay_yards(buildings: Query<(&GameId, &Pos, &Building)>, mut log: ResMut<StampLog>, mut known: Local<Vec<(u64, u8)>>) {
    let mut now: Vec<_> = buildings.iter().map(|(id, _, building)| (id.0, building.kind as u8)).collect();
    now.sort_unstable();
    if *known == now && !log.cleared {
        return;
    }
    *known = now;
    log.yards = buildings
        .iter()
        .filter(|(_, _, building)| building.kind != BuildingKind::Farm)
        .map(|(_, pos, building)| {
            let skirt = if building.kind == BuildingKind::Keep { 3.0 } else { 1.7 };
            let half = building_def(building.kind).footprint as f32 * 0.5 + skirt;
            Stamp::yard(Vec2::new(pos.pos.x.to_num(), pos.pos.y.to_num()), half)
        })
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
        let mut world = World::new();
        world.init_resource::<StampLog>();
        world.insert_resource(Tick(1));
        let at = |x: i32| Pos { pos: saladin_sim::V2 { x: saladin_sim::Fx::from_num(x), y: saladin_sim::Fx::from_num(9) }, facing: saladin_sim::Fx::ZERO };
        let rally = at(0).pos;
        let mut row = |id: u64, x: i32, kind: BuildingKind, hp: i32| {
            world.spawn((GameId(id), at(x), Building::new(kind, hp, rally))).id()
        };
        let burnt = row(1, 10, BuildingKind::House, 1);
        let sound = row(2, 20, BuildingKind::House, building_def(BuildingKind::House).max_hp);
        let still_up = row(3, 30, BuildingKind::House, 1);
        let mut losses = IntoSystem::into_system(mark_losses);
        losses.initialize(&mut world);
        losses.run((), &mut world).unwrap();
        assert!(world.resource::<StampLog>().pending.is_empty());
        world.despawn(burnt);
        world.despawn(sound);
        world.insert_resource(Tick(2));
        losses.run((), &mut world).unwrap();
        let marks: Vec<_> = world.resource::<StampLog>().pending.iter().map(|stamp| (stamp.centre.x, stamp.amount.y > 0.0)).collect();
        assert_eq!(marks, [(10.0, true)]);
        assert!(world.get_entity(still_up).is_ok());
    }
}
