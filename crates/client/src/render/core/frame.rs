use bevy::asset::{AssetEventSystems, RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use bytemuck::{Pod, Zeroable};

use super::palette::Palette;
use super::quality::ActiveQuality;
use crate::camera::CameraState;
use saladin_bridge::{GraphicsQuality, Mode};

/// Bind this at `@binding(100)` with `#[storage(100, read_only)]`. The buffer
/// behind the handle never changes identity, so a material binds it once.
pub const FRAME_PARAMS: Handle<ShaderBuffer> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a10");

/// Mirrors `FrameParams` in `shaders/lib/frame.wesl`, field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct FrameParams {
    /// Seconds, previous frame's seconds, frame delta, camera view size.
    pub time: Vec4,
    /// Unit direction the wind blows toward (x, z), strength 0..1, gust rate.
    pub wind: Vec4,
    /// Unit direction toward the sun or moon, sine of its elevation.
    pub sun_direction: Vec4,
    /// Linear light colour, illuminance in lux.
    pub sun_color: Vec4,
    /// Sky radiance in cd/m2 straight up.
    pub sky_zenith: Vec4,
    /// Sky radiance in cd/m2 at the horizon.
    pub sky_horizon: Vec4,
    /// Light in cd/m2 that a matt surface gets from the sky and the ground around
    /// it when it faces up, sideways and down.
    pub fill: [Vec4; 3],
    /// Wetness, snow line (world height), snow amount, valley mist amount.
    pub weather: Vec4,
    /// Rain, blown dust and sheet cloud, each 0 to 1.
    pub air: Vec4,
    /// Rows that take a world position to the cloud pattern's texture
    /// coordinates; both zero while there are no cloud shadows.
    pub cloud_u: Vec4,
    pub cloud_v: Vec4,
    /// Linear aerial haze colour as a fraction of the sky horizon, strength at the top edge.
    pub haze: Vec4,
    /// Camera focus, world edge length.
    pub focus: Vec4,
    /// Corner of the window onto who stands where, one over its span.
    pub crowd: Vec4,
    /// Soil survey strength, fog of war strength, world edge fade, map inspection index.
    pub overlay: Vec4,
    /// Contrast, saturation, split-tone strength, vignette strength.
    pub grade: Vec4,
    /// Gain per channel that adapts the eye part of the way to the light's colour.
    pub balance: Vec4,
    /// Lush, dry, soil, sand, rock, shallow water, deep water, snow. Linear.
    pub palette: [Vec4; 8],
    /// Quality tier, then reserved.
    pub flags: UVec4,
}

impl Default for FrameParams {
    fn default() -> Self {
        Self {
            time: Vec4::new(0.0, 0.0, 0.0, 18.0),
            wind: Vec4::new(0.62, 0.78, 0.4, 0.22),
            sun_direction: Vec4::new(0.0, 1.0, 0.0, 1.0),
            sun_color: Vec4::new(1.0, 1.0, 1.0, 10_000.0),
            sky_zenith: Vec4::splat(400.0),
            sky_horizon: Vec4::splat(400.0),
            fill: [Vec4::splat(400.0); 3],
            weather: Vec4::new(0.0, f32::MAX, 0.0, 0.0),
            air: Vec4::ZERO,
            cloud_u: Vec4::ZERO,
            cloud_v: Vec4::ZERO,
            haze: Vec4::ZERO,
            focus: Vec4::new(192.0, 0.0, 192.0, saladin_sim::WORLD_SIZE as f32),
            crowd: Vec4::ZERO,
            overlay: Vec4::ZERO,
            grade: Vec4::new(1.0, 1.0, 0.0, 0.0),
            balance: Vec4::ONE,
            palette: Palette::default().linear(),
            flags: UVec4::ZERO,
        }
    }
}

/// The values every shader reads this frame. Systems edit it during `Update`;
/// `FrameSystems::Upload` copies it to the GPU once.
#[derive(Resource, Clone, Copy, Default, Deref, DerefMut)]
pub struct Frame(pub FrameParams);

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameSystems {
    /// Writes to `Frame` go here or earlier.
    Write,
    Upload,
}

pub struct FrameParamsPlugin;

impl Plugin for FrameParamsPlugin {
    fn build(&self, app: &mut App) {
        let mut buffer = ShaderBuffer::new(vec![FrameParams::default()], RenderAssetUsages::all());
        buffer.label = "frame_params".into();
        app.world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .insert(&FRAME_PARAMS, buffer)
            .expect("a uuid handle always has a slot");
        app.init_resource::<Frame>()
            .configure_sets(
                PostUpdate,
                (FrameSystems::Write, FrameSystems::Upload).chain().before(AssetEventSystems),
            )
            .add_systems(
                PostUpdate,
                (
                    (advance_clock, follow_view, fade_soil_survey).in_set(FrameSystems::Write),
                    upload.in_set(FrameSystems::Upload),
                ),
            );
    }
}

fn advance_clock(time: Res<Time>, mut frame: ResMut<Frame>) {
    let now = time.elapsed_secs_wrapped();
    frame.time.x = now;
    frame.time.y = now - time.delta_secs();
    frame.time.z = time.delta_secs();
}

fn follow_view(camera: Res<CameraState>, quality: Res<ActiveQuality>, mut frame: ResMut<Frame>) {
    frame.time.w = camera.view_size;
    frame.focus = camera.center.extend(saladin_sim::WORLD_SIZE as f32);
    frame.flags.x = match quality.tier {
        GraphicsQuality::Low => 0,
        GraphicsQuality::Medium => 1,
        GraphicsQuality::High => 2,
        GraphicsQuality::Ultra => 3,
    };
}

/// While a field is being sited the ground itself answers where crops grow. A
/// quarter-second wash reads as an answer; an instant switch reads as a fault.
fn fade_soil_survey(mode: Res<Mode>, time: Res<Time>, mut frame: ResMut<Frame>) {
    let wanted = match *mode {
        Mode::Build(plan) => f32::from(saladin_sim::farming::husbandry(plan.kind).is_some()),
        _ => 0.0,
    };
    let step = time.delta_secs() * 4.0;
    let current = frame.overlay.x;
    frame.overlay.x = current + (wanted - current).clamp(-step, step);
}

fn upload(frame: Res<Frame>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let Some(mut buffer) = buffers.get_mut(&FRAME_PARAMS) else { return };
    if let Some(slot) = buffer.cast_slice_mut::<FrameParams>() {
        slot[0] = frame.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_declares_the_same_vectors_in_the_same_order() {
        let source = include_str!("../shaders/lib/frame.wesl");
        let body = source.split("struct FrameParams {").nth(1).unwrap().split('}').next().unwrap();
        let fields: Vec<_> = body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .map(|line| line.trim_end_matches(',').split_once(": ").unwrap())
            .collect();
        let names: Vec<_> = fields.iter().map(|field| field.0).collect();
        assert_eq!(
            names,
            [
                "time", "wind", "sun_direction", "sun_color", "sky_zenith", "sky_horizon", "fill", "weather", "air",
                "cloud_u", "cloud_v", "haze", "focus", "crowd", "overlay", "grade", "balance", "palette", "flags",
            ]
        );
        let vectors: usize = fields
            .iter()
            .map(|(_, kind)| match *kind {
                "vec4<f32>" | "vec4<u32>" => 1,
                "array<vec4<f32>, 3>" => 3,
                "array<vec4<f32>, 8>" => 8,
                other => panic!("{other} has no Rust counterpart"),
            })
            .sum();
        assert_eq!(size_of::<FrameParams>(), vectors * 16);
    }

    #[test]
    fn one_write_per_frame_reaches_the_shared_buffer() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<ShaderBuffer>()
            .init_resource::<CameraState>()
            .init_resource::<ActiveQuality>()
            .insert_resource(Mode::Build(saladin_bridge::Plan::of(saladin_sim::BuildingKind::Farm)))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(50)))
            .add_plugins(FrameParamsPlugin);
        app.world_mut().resource_mut::<CameraState>().view_size = 45.0;
        for _ in 0..4 {
            app.update();
        }
        let world = app.world();
        let buffer = world.resource::<Assets<ShaderBuffer>>().get(&FRAME_PARAMS).unwrap();
        let sent = buffer.cast_slice::<FrameParams>().unwrap()[0];
        assert_eq!(sent, world.resource::<Frame>().0);
        assert_eq!(sent.time.w, 45.0);
        assert!((sent.time.x - sent.time.y - 0.05).abs() < 1e-5);
        assert!(sent.overlay.x > 0.3 && sent.overlay.x < 1.0, "the survey fades in rather than switching");
    }
}
