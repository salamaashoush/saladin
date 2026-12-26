//! The side of the film that runs on the graphics card: draws the finished
//! picture smaller, or one of the renderer's own buffers, and fetches it back
//! without anybody waiting for it.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::core_pipeline::upscaling::upscaling;
use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::tasks::AsyncComputeTaskPool;

use super::{Frame, Look, Packed};
use crate::render::post::WorldView;

/// Copies of each size that may be under way at once. With all of them out a
/// picture is left out, for nothing here is worth waiting for.
const POOL: usize = 6;
/// Rows of a copied texture begin at multiples of this.
const ALIGN: u32 = wgpu_types::COPY_BYTES_PER_ROW_ALIGNMENT;
const PIXEL: u32 = 4;
const JPEG_QUALITY: u8 = 88;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Before,
    Reel,
    /// For the sitting of this number.
    Full(u64, Look),
}

#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub purpose: Purpose,
    /// Zero for the size of the picture itself.
    pub width: u32,
    pub seconds: f64,
    pub tick: u64,
}

/// What the main world asks of the next picture.
#[derive(Resource, Clone, Default)]
pub struct Order(pub Vec<Shot>);

pub enum Developed {
    Before(Packed),
    Reel(Packed),
    Full(u64, Look, Frame),
}

/// Shared by both worlds and the tasks between them.
#[derive(Resource, Clone, Default)]
pub struct Darkroom(Arc<Shelves>);

#[derive(Default)]
struct Shelves {
    ready: AtomicBool,
    done: Mutex<Vec<Developed>>,
    /// Memory of pictures nobody holds any more.
    spare: Mutex<Vec<Arc<Vec<u8>>>>,
    /// Tasks with a buffer of the graphics card in hand.
    busy: AtomicUsize,
    closed: AtomicBool,
}

/// Counts one task for as long as it lives.
struct Busy(Darkroom);

impl Busy {
    fn begin(darkroom: &Darkroom) -> Option<Self> {
        darkroom.0.busy.fetch_add(1, Ordering::SeqCst);
        let busy = Self(darkroom.clone());
        (!darkroom.0.closed.load(Ordering::SeqCst)).then_some(busy)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.0.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Darkroom {
    pub fn ready(&self) -> bool {
        self.0.ready.load(Ordering::Acquire)
    }

    pub fn collect(&self, into: &mut Vec<Developed>) {
        into.append(&mut held(&self.0.done));
    }

    pub fn give_back(&self, pixels: Arc<Vec<u8>>) {
        if Arc::strong_count(&pixels) == 1 {
            let mut spare = held(&self.0.spare);
            if spare.len() < POOL * 2 {
                spare.push(pixels);
            }
        }
    }

    /// No task may outlive the program with a buffer in hand: the last one to
    /// let go takes the graphics device down, and the driver is gone by then.
    pub fn close(&self) {
        const PATIENCE: Duration = Duration::from_secs(2);
        self.0.closed.store(true, Ordering::SeqCst);
        let began = Instant::now();
        while self.0.busy.load(Ordering::SeqCst) > 0 && began.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn empty(&self) -> Arc<Vec<u8>> {
        held(&self.0.spare).pop().unwrap_or_default()
    }
}

struct Stage {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedRenderPipelineId,
    format: TextureFormat,
}

#[derive(Resource)]
struct Lens {
    shrink: Stage,
    depth: Stage,
    normals: Stage,
    unlit: Stage,
    smooth: Sampler,
}

impl Lens {
    fn stage(&self, look: Look) -> &Stage {
        match look {
            Look::Clean | Look::Bare => &self.shrink,
            Look::Depth => &self.depth,
            Look::Normals => &self.normals,
            Look::Unlit => &self.unlit,
        }
    }
}

const FREE: u8 = 0;
const FILLING: u8 = 1;
const MAPPED: u8 = 2;
const COPYING: u8 = 3;
const LOST: u8 = 4;

struct Tray {
    buffer: Buffer,
    bytes: u64,
    state: Arc<AtomicU8>,
    load: Option<Load>,
    mapping: bool,
}

#[derive(Clone, Copy)]
struct Load {
    shot: Shot,
    size: UVec2,
    /// Turns a stored depth into tiles from the camera.
    unproject: Vec4,
}

#[derive(Resource, Default)]
struct Trays {
    trays: Vec<Tray>,
    /// The small pictures are drawn into the same two textures for ever.
    canvases: Vec<(UVec2, Texture, TextureView)>,
}

#[derive(Resource, Default)]
struct Taking(Vec<Shot>);

pub fn build(app: &mut App) {
    bevy::asset::embedded_asset!(app, "lens.wesl");
    if app.get_sub_app_mut(RenderApp).is_none() {
        return;
    }
    let darkroom = Darkroom::default();
    app.insert_resource(darkroom.clone());
    let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
    render
        .insert_resource(darkroom)
        .init_resource::<Trays>()
        .init_resource::<Taking>()
        .add_systems(RenderStartup, init)
        .add_systems(ExtractSchedule, take_order)
        .add_systems(
            Core3d,
            (
                expose_land.after(Core3dSystems::PostProcess).before(bevy::ui_render::ui_pass),
                expose_picture.after(bevy::ui_render::ui_pass).before(upscaling),
            ),
        )
        .add_systems(Render, (fetch, develop).chain().in_set(RenderSystems::Cleanup));
}

fn init(
    mut commands: Commands,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
) {
    let shader: Handle<Shader> = assets.load("embedded://saladin_client/inspector/film/lens.wesl");
    let stage = |label: &'static str, format, entries: &[BindGroupLayoutEntry]| {
        let layout = BindGroupLayoutDescriptor::new(label, entries);
        let pipeline = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(label.into()),
            layout: vec![layout.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(label.into()),
                targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                ..default()
            }),
            ..default()
        });
        Stage { layout, pipeline, format }
    };
    let seen = ShaderStages::FRAGMENT;
    let one = |binding, entry: BindGroupLayoutEntryBuilder| [entry.build(binding, seen)];
    let raw = TextureSampleType::Float { filterable: false };
    commands.insert_resource(Lens {
        shrink: stage("shrink", TextureFormat::Rgba8UnormSrgb, &[
            texture_2d(TextureSampleType::Float { filterable: true }).build(0, seen),
            sampler(SamplerBindingType::Filtering).build(1, seen),
        ]),
        depth: stage("depth", TextureFormat::R32Float, &one(2, texture_depth_2d())),
        normals: stage("normals", TextureFormat::Rgba8Unorm, &one(3, texture_2d(raw))),
        unlit: stage("unlit", TextureFormat::Rgba8Unorm, &one(4, texture_2d(TextureSampleType::Uint))),
        smooth: device.create_sampler(&SamplerDescriptor {
            label: Some("film"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        }),
    });
}

fn take_order(main: Res<MainWorld>, mut taking: ResMut<Taking>) {
    taking.0.clear();
    if let Some(order) = main.get_resource::<Order>() {
        taking.0.extend(&order.0);
    }
}

type Seen = (&'static ViewTarget, &'static ExtractedView, Option<&'static ViewPrepassTextures>);

fn expose_land(
    view: ViewQuery<Seen, With<WorldView>>,
    bench: (Res<Lens>, Res<PipelineCache>, Res<Darkroom>),
    taking: Res<Taking>,
    trays: ResMut<Trays>,
    context: RenderContext,
) {
    let (lens, cache, darkroom) = &bench;
    let made = |stage: &Stage| cache.get_render_pipeline(stage.pipeline).is_some();
    let ready = [&lens.shrink, &lens.depth, &lens.normals, &lens.unlit].into_iter().all(made);
    darkroom.0.ready.store(ready, Ordering::Release);
    let before = |shot: &Shot| matches!(shot.purpose, Purpose::Full(_, look) if look != Look::Clean);
    expose(view.into_inner(), lens, cache, taking.0.iter().filter(|shot| before(shot)), trays, context);
}

fn expose_picture(
    view: ViewQuery<Seen, With<WorldView>>,
    bench: (Res<Lens>, Res<PipelineCache>),
    taking: Res<Taking>,
    trays: ResMut<Trays>,
    context: RenderContext,
) {
    let (lens, cache) = &bench;
    let after = |shot: &Shot| !matches!(shot.purpose, Purpose::Full(_, look) if look != Look::Clean);
    expose(view.into_inner(), lens, cache, taking.0.iter().filter(|shot| after(shot)), trays, context);
}

/// The size of a picture of this width, or the largest that needs no padding
/// between its rows and is not wider than the picture it is made from.
fn size_for(width: u32, picture: UVec2) -> UVec2 {
    if width == 0 || picture.x <= width {
        return picture;
    }
    let height = (picture.y as f32 * width as f32 / picture.x as f32).round() as u32;
    UVec2::new(width, height.max(1))
}

fn expose<'a>(
    (target, view, prepass): (&ViewTarget, &ExtractedView, Option<&ViewPrepassTextures>),
    lens: &Lens,
    cache: &PipelineCache,
    shots: impl Iterator<Item = &'a Shot>,
    mut trays: ResMut<Trays>,
    mut context: RenderContext,
) {
    for shot in shots {
        let look = if let Purpose::Full(_, look) = shot.purpose { look } else { Look::Clean };
        let stage = lens.stage(look);
        let Some(pipeline) = cache.get_render_pipeline(stage.pipeline) else { continue };
        let source = match look {
            Look::Clean | Look::Bare => Some(target.main_texture_view()),
            Look::Depth => prepass.and_then(|made| made.depth_only_view()),
            Look::Normals => prepass.and_then(|made| made.normal_view()),
            Look::Unlit => prepass.and_then(|made| made.deferred_view()),
        };
        let Some(source) = source else { continue };
        let picture = target.main_texture();
        let size = size_for(shot.width, UVec2::new(picture.width(), picture.height()));
        let device = context.render_device().clone();
        let row = (size.x * PIXEL).next_multiple_of(ALIGN);
        let kept = shot.width != 0;
        let Some(tray) = trays.take(&device, u64::from(row) * u64::from(size.y), kept) else { continue };
        let (texture, canvas) = trays.canvas(&device, size, stage.format, kept);
        let layout = cache.get_bind_group_layout(&stage.layout);
        let bound = match look {
            Look::Clean | Look::Bare => device.create_bind_group("film", &layout, &[
                BindGroupEntry { binding: 0, resource: BindingResource::TextureView(source) },
                BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&lens.smooth) },
            ]),
            Look::Depth | Look::Normals | Look::Unlit => device.create_bind_group("film", &layout, &[BindGroupEntry {
                binding: match look {
                    Look::Depth => 2,
                    Look::Normals => 3,
                    _ => 4,
                },
                resource: BindingResource::TextureView(source),
            }]),
        };
        let recorder = context.diagnostic_recorder();
        let recorder = recorder.as_deref();
        let encoder = context.command_encoder();
        let span = recorder.time_span(encoder, "film");
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("film"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &canvas,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations::default(),
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bound, &[]);
            pass.draw(0..3, 0..1);
        }
        let extent = Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 };
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &trays.trays[tray].buffer,
                layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            extent,
        );
        span.end(encoder);
        let back = view.clip_from_view.inverse();
        trays.trays[tray].load = Some(Load {
            shot: *shot,
            size,
            unproject: Vec4::new(back.z_axis.z, back.w_axis.z, back.z_axis.w, back.w_axis.w),
        });
    }
}

impl Trays {
    /// A free buffer of this size, unless there are as many of them out as may be.
    fn take(&mut self, device: &RenderDevice, bytes: u64, kept: bool) -> Option<usize> {
        let free = |tray: &Tray| tray.load.is_none() && tray.state.load(Ordering::Acquire) == FREE;
        if let Some(i) = self.trays.iter().position(|tray| tray.bytes == bytes && free(tray)) {
            return Some(i);
        }
        if kept && self.trays.iter().filter(|tray| tray.bytes == bytes).count() >= POOL {
            return None;
        }
        self.trays.push(Tray {
            buffer: device.create_buffer(&BufferDescriptor {
                label: Some("film"),
                size: bytes,
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            bytes,
            state: Arc::new(AtomicU8::new(FREE)),
            load: None,
            mapping: false,
        });
        Some(self.trays.len() - 1)
    }

    fn canvas(&mut self, device: &RenderDevice, size: UVec2, format: TextureFormat, kept: bool) -> (Texture, TextureView) {
        if kept && let Some((_, texture, view)) = self.canvases.iter().find(|(at, ..)| *at == size) {
            return (texture.clone(), view.clone());
        }
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("film"),
            size: Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        if kept {
            // A window that changed its shape leaves the old ones behind.
            if self.canvases.len() >= 2 {
                self.canvases.remove(0);
            }
            self.canvases.push((size, texture.clone(), view.clone()));
        }
        (texture, view)
    }
}

/// Asks for the buffers filled this frame, now that the work is handed in.
fn fetch(mut trays: ResMut<Trays>) {
    for tray in trays.trays.iter_mut().filter(|tray| tray.load.is_some() && !tray.mapping) {
        tray.mapping = true;
        tray.state.store(FILLING, Ordering::Release);
        let state = tray.state.clone();
        tray.buffer.slice(..).map_async(MapMode::Read, move |mapped| {
            state.store(if mapped.is_ok() { MAPPED } else { LOST }, Ordering::Release);
        });
    }
}

/// Hands filled buffers to a task that copies and packs them.
fn develop(mut trays: ResMut<Trays>, darkroom: Res<Darkroom>) {
    trays.trays.retain(|tray| tray.state.load(Ordering::Acquire) != LOST);
    let sizes: [Option<u64>; 2] = std::array::from_fn(|i| {
        let (size, ..) = trays.canvases.get(i)?;
        Some(u64::from((size.x * PIXEL).next_multiple_of(ALIGN)) * u64::from(size.y))
    });
    for tray in &mut trays.trays {
        if tray.state.load(Ordering::Acquire) != MAPPED {
            continue;
        }
        let Some(busy) = Busy::begin(&darkroom) else { return };
        let Some(load) = tray.load.take() else { continue };
        tray.mapping = false;
        tray.state.store(COPYING, Ordering::Release);
        let (buffer, state, darkroom) = (tray.buffer.clone(), tray.state.clone(), darkroom.clone());
        AsyncComputeTaskPool::get()
            .spawn(async move {
                let mut pixels = darkroom.empty();
                match buffer.slice(..).get_mapped_range() {
                    Ok(range) => tighten(&range, load.size, Arc::make_mut(&mut pixels)),
                    Err(problem) => warn!("a picture was lost: {problem}"),
                }
                buffer.unmap();
                state.store(FREE, Ordering::Release);
                drop(buffer);
                drop(busy);
                if let Some(developed) = print(load, pixels, &darkroom) {
                    held(&darkroom.0.done).push(developed);
                }
            })
            .detach();
    }
    let still_used = |tray: &Tray| tray.load.is_some() || tray.state.load(Ordering::Acquire) != FREE;
    trays.trays.retain(|tray| still_used(tray) || sizes.contains(&Some(tray.bytes)));
}

/// Leaves out what pads the rows.
fn tighten(from: &[u8], size: UVec2, into: &mut Vec<u8>) {
    let row = (size.x * PIXEL) as usize;
    into.clear();
    into.reserve(row * size.y as usize);
    for line in from.chunks(row.next_multiple_of(ALIGN as usize)).take(size.y as usize) {
        into.extend_from_slice(&line[..row.min(line.len())]);
    }
}

fn print(load: Load, mut pixels: Arc<Vec<u8>>, darkroom: &Darkroom) -> Option<Developed> {
    let Load { shot, size, unproject } = load;
    if pixels.len() != (size.x * size.y * PIXEL) as usize {
        return None;
    }
    let Shot { purpose, seconds, tick, .. } = shot;
    if !matches!(purpose, Purpose::Full(..)) {
        let mut jpeg = Vec::new();
        let packed = jpeg_encoder::Encoder::new(&mut jpeg, JPEG_QUALITY).encode(
            &pixels,
            u16::try_from(size.x).ok()?,
            u16::try_from(size.y).ok()?,
            jpeg_encoder::ColorType::Rgba,
        );
        darkroom.give_back(pixels);
        if let Err(problem) = packed {
            warn!("a picture of the film was lost: {problem}");
            return None;
        }
        let packed = Packed { size, jpeg: Arc::new(jpeg), seconds, tick };
        return Some(if purpose == Purpose::Reel { Developed::Reel(packed) } else { Developed::Before(packed) });
    }
    let Purpose::Full(sitting, look) = purpose else { return None };
    if look == Look::Depth {
        super::super::report::ink::shade_depth(Arc::make_mut(&mut pixels), size, |stored| {
            let [a, b, c, d] = unproject.to_array();
            (stored > 0.0).then(|| -(a * stored + b) / (c * stored + d))
        });
    }
    let frame = Frame { size, pixels, seconds, tick };
    Some(Developed::Full(sitting, look, frame))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_pictures_keep_the_shape_of_the_picture() {
        assert_eq!(size_for(640, UVec2::new(1920, 1080)), UVec2::new(640, 360));
        assert_eq!(size_for(640, UVec2::new(3440, 1440)), UVec2::new(640, 268));
        assert_eq!(size_for(640, UVec2::new(600, 480)), UVec2::new(600, 480));
        assert_eq!(size_for(0, UVec2::new(1366, 768)), UVec2::new(1366, 768));
    }

    #[test]
    fn padding_between_rows_is_left_out() {
        let size = UVec2::new(3, 2);
        let mut from = vec![9u8; 512];
        from[..12].copy_from_slice(&[1; 12]);
        from[256..268].copy_from_slice(&[2; 12]);
        let mut into = Vec::new();
        tighten(&from, size, &mut into);
        assert_eq!(into, [[1u8; 12], [2; 12]].concat());
    }
}
