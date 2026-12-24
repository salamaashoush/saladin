use bevy::core_pipeline::{Core3dSystems, FullscreenShader, schedule::Core3d};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, storage_buffer_read_only_sized, texture_2d, texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::storage::GpuShaderBuffer;
use bevy::render::texture::GpuImage;
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};

use super::WorldView;
use super::fullscreen::FullscreenPass;
use crate::GameState;
use crate::camera::CameraState;
use crate::render::core::frame::{FRAME_PARAMS, Frame, FrameParams, FrameSystems};
use crate::render::core::overrides::RenderOverrides;
use crate::render::core::world_maps::{COVER_A, COVER_B, HEIGHT_MAP, SITE_MAP, VISION_MAP, WATER_FIELD, write_vision};
use crate::render::core::sim_source::TILES;
use crate::render::sky::light_rig;

/// Share of the picture the horizon colour takes at the far edge of the view.
const HAZE: f32 = 0.10;

/// How strongly unseen ground is hidden. Zero until something writes
/// `VISION_MAP`.
#[derive(Resource, Default)]
pub struct FogOfWar(pub f32);

pub struct CompositePlugin;

impl Plugin for CompositePlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "composite.wesl");
        app.init_resource::<FogOfWar>()
            .add_systems(PostUpdate, publish.after(light_rig::publish).in_set(FrameSystems::Write))
            .add_systems(
                Update,
                preview_fog.run_if(|overrides: Res<RenderOverrides>| overrides.fog_preview),
            );
        let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
        render
            .add_systems(RenderStartup, init)
            .add_systems(Render, prepare.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                composite.after(Core3dSystems::MainPass).before(Core3dSystems::EarlyPostProcess),
            );
    }
}

fn preview_fog(camera: Res<CameraState>, mut images: ResMut<Assets<Image>>, mut fog: ResMut<FogOfWar>, mut drawn: Local<Option<Vec3>>) {
    if drawn.replace(camera.center) == Some(camera.center) {
        return;
    }
    let mut texels = Vec::with_capacity(TILES * TILES * 2);
    for y in 0..TILES {
        for x in 0..TILES {
            let distance = Vec2::new(x as f32, y as f32).distance(camera.center.xz());
            for reach in [16.0, 30.0] {
                let seen = ((reach - distance) * 0.5 + 0.5).clamp(0.0, 1.0);
                texels.push((seen * 255.0) as u8);
            }
        }
    }
    write_vision(&mut images, texels);
    fog.0 = 1.0;
}

fn publish(
    state: Option<Res<State<GameState>>>,
    fog: Res<FogOfWar>,
    overrides: Res<RenderOverrides>,
    mut frame: ResMut<Frame>,
) {
    let playing = state.is_some_and(|state| matches!(state.get(), GameState::Playing | GameState::GameOver));
    let shown = f32::from(playing);
    frame.overlay.y = fog.0.clamp(0.0, 1.0) * shown;
    frame.overlay.z = shown;
    frame.overlay.w = overrides.map_view as f32 * shown;
    let horizon = frame.sky_horizon.truncate();
    frame.haze = horizon.extend(HAZE * shown);
}

#[derive(Resource)]
struct Composite {
    pass: FullscreenPass,
    linear: Sampler,
}

fn init(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let filtered = texture_2d(TextureSampleType::Float { filterable: true });
    let entries = BindGroupLayoutEntries::sequential(
        ShaderStages::FRAGMENT,
        (
            uniform_buffer::<ViewUniform>(true),
            texture_2d(TextureSampleType::Float { filterable: false }),
            texture_depth_2d(),
            storage_buffer_read_only_sized(false, BufferSize::new(size_of::<FrameParams>() as u64)),
            texture_2d(TextureSampleType::Float { filterable: false }),
            filtered,
            filtered,
            filtered,
            filtered,
            filtered,
            sampler(SamplerBindingType::Filtering),
        ),
    );
    commands.insert_resource(Composite {
        pass: FullscreenPass::new(
            "world_composite",
            &entries,
            assets.load("embedded://saladin_client/render/post/composite.wesl"),
            &fullscreen,
        ),
        linear: device.create_sampler(&SamplerDescriptor {
            label: Some("world_map_sampler"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        }),
    });
}

fn prepare(mut composite: ResMut<Composite>, cache: Res<PipelineCache>, views: Query<&ViewTarget, With<WorldView>>) {
    for target in &views {
        composite.pass.prepare(&cache, target.main_texture_format());
    }
}

fn composite(
    view: ViewQuery<(&ViewTarget, &ViewDepthStencilTexture, &ViewUniformOffset), With<WorldView>>,
    composite: Res<Composite>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    images: Res<RenderAssets<GpuImage>>,
    mut context: RenderContext,
) {
    let (target, depth, offset) = view.into_inner();
    let image = |handle: &Handle<Image>| images.get(handle).map(|image| &image.texture_view);
    let (Some(pipeline), Some(view), Some(depth), Some(frame)) = (
        composite.pass.pipeline(&cache, target.main_texture_format()),
        views.uniforms.binding(),
        depth.attachment.depth_stencil_views().depth_only_view(),
        buffers.get(&FRAME_PARAMS),
    ) else {
        return;
    };
    let (Some(height), Some(water), Some(vision), Some(cover_a), Some(cover_b), Some(site)) = (
        image(&HEIGHT_MAP),
        image(&WATER_FIELD),
        image(&VISION_MAP),
        image(&COVER_A),
        image(&COVER_B),
        image(&SITE_MAP),
    ) else {
        return;
    };
    let write = target.post_process_write();
    let bind_group = context.render_device().create_bind_group(
        "world_composite",
        &cache.get_bind_group_layout(&composite.pass.layout),
        &BindGroupEntries::sequential((
            view,
            write.source,
            depth,
            frame.buffer.as_entire_binding(),
            height,
            water,
            vision,
            cover_a,
            cover_b,
            site,
            &composite.linear,
        )),
    );
    composite.pass.draw(&mut context, pipeline, &bind_group, &[offset.offset], write.destination);
}
