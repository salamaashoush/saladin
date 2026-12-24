use bevy::anti_alias::{contrast_adaptive_sharpening::cas, fxaa::fxaa, smaa::smaa};
use bevy::core_pipeline::{Core3dSystems, FullscreenShader, schedule::Core3d, tonemapping::tonemapping};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{storage_buffer_read_only_sized, texture_2d};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::storage::GpuShaderBuffer;
use bevy::render::view::ViewTarget;
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};

use super::WorldView;
use super::fullscreen::FullscreenPass;
use crate::render::core::frame::{FRAME_PARAMS, Frame, FrameParams, FrameSystems};
use crate::render::core::overrides::RenderOverrides;

/// The picture's final look, applied to tonemapped colour.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub contrast: f32,
    pub saturation: f32,
    /// Cools the darks and warms the lights by this much.
    pub split: f32,
    pub vignette: f32,
}

impl Default for Grade {
    fn default() -> Self {
        Self { contrast: 1.12, saturation: 1.10, split: 0.05, vignette: 0.06 }
    }
}

impl Grade {
    pub const NEUTRAL: Self = Self { contrast: 1.0, saturation: 1.0, split: 0.0, vignette: 0.0 };
}

pub struct GradePlugin;

impl Plugin for GradePlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "grade.wesl");
        app.init_resource::<Grade>().add_systems(PostUpdate, publish.in_set(FrameSystems::Write));
        let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
        render
            .add_systems(RenderStartup, init)
            .add_systems(Render, prepare.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                // Edge filters judge contrast as the eye sees it, so they run
                // on the graded picture.
                grade
                    .in_set(Core3dSystems::PostProcess)
                    .after(tonemapping)
                    .before(fxaa)
                    .before(smaa)
                    .before(cas),
            );
    }
}

fn publish(grade: Res<Grade>, overrides: Res<RenderOverrides>, mut frame: ResMut<Frame>) {
    let grade = if overrides.grade == Some(false) { Grade::NEUTRAL } else { *grade };
    // Rain and dust flatten the light; the picture wins some of it back.
    let murk = frame.air.x * 0.09 + frame.air.y * 0.12;
    let murk = if overrides.grade == Some(false) { 0.0 } else { murk };
    frame.grade = Vec4::new(grade.contrast + murk, grade.saturation + murk * 0.8, grade.split, grade.vignette);
}

#[derive(Resource)]
struct GradePass(FullscreenPass);

fn init(mut commands: Commands, assets: Res<AssetServer>, fullscreen: Res<FullscreenShader>) {
    let entries = BindGroupLayoutEntries::sequential(
        ShaderStages::FRAGMENT,
        (
            texture_2d(TextureSampleType::Float { filterable: false }),
            storage_buffer_read_only_sized(false, BufferSize::new(size_of::<FrameParams>() as u64)),
        ),
    );
    commands.insert_resource(GradePass(FullscreenPass::new(
        "world_grade",
        &entries,
        assets.load("embedded://saladin_client/render/post/grade.wesl"),
        &fullscreen,
    )));
}

fn prepare(mut grade: ResMut<GradePass>, cache: Res<PipelineCache>, views: Query<&ViewTarget, With<WorldView>>) {
    for target in &views {
        grade.0.prepare(&cache, target.main_texture_format());
    }
}

fn grade(
    view: ViewQuery<&ViewTarget, With<WorldView>>,
    grade: Res<GradePass>,
    cache: Res<PipelineCache>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    mut context: RenderContext,
) {
    let target = view.into_inner();
    let (Some(pipeline), Some(frame)) =
        (grade.0.pipeline(&cache, target.main_texture_format()), buffers.get(&FRAME_PARAMS))
    else {
        return;
    };
    let write = target.post_process_write();
    let bind_group = context.render_device().create_bind_group(
        "world_grade",
        &cache.get_bind_group_layout(&grade.0.layout),
        &BindGroupEntries::sequential((write.source, frame.buffer.as_entire_binding())),
    );
    grade.0.draw(&mut context, pipeline, &bind_group, &[], write.destination);
}
