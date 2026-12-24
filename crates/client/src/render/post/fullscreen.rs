use bevy::core_pipeline::FullscreenShader;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_resource::*;
use bevy::render::renderer::RenderContext;

/// One fullscreen draw, specialised by the format it writes.
pub struct FullscreenPass {
    pub layout: BindGroupLayoutDescriptor,
    label: &'static str,
    vertex: VertexState,
    shader: Handle<Shader>,
    variants: HashMap<TextureFormat, CachedRenderPipelineId>,
}

impl FullscreenPass {
    pub fn new(
        label: &'static str,
        entries: &[BindGroupLayoutEntry],
        shader: Handle<Shader>,
        fullscreen: &FullscreenShader,
    ) -> Self {
        Self {
            layout: BindGroupLayoutDescriptor::new(label, entries),
            label,
            vertex: fullscreen.to_vertex_state(),
            shader,
            variants: HashMap::default(),
        }
    }

    pub fn prepare(&mut self, cache: &PipelineCache, format: TextureFormat) {
        self.variants.entry(format).or_insert_with(|| {
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some(self.label.into()),
                layout: vec![self.layout.clone()],
                vertex: self.vertex.clone(),
                fragment: Some(FragmentState {
                    shader: self.shader.clone(),
                    targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                    ..default()
                }),
                ..default()
            })
        });
    }

    pub fn pipeline<'a>(&self, cache: &'a PipelineCache, format: TextureFormat) -> Option<&'a RenderPipeline> {
        cache.get_render_pipeline(*self.variants.get(&format)?)
    }

    pub fn draw(
        &self,
        context: &mut RenderContext,
        pipeline: &RenderPipeline,
        bind_group: &BindGroup,
        offsets: &[u32],
        target: &TextureView,
    ) {
        let recorder = context.diagnostic_recorder();
        let recorder = recorder.as_deref();
        let mut pass = context.command_encoder().begin_render_pass(&RenderPassDescriptor {
            label: Some(self.label),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: Operations::default(),
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let span = recorder.pass_span(&mut pass, self.label);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, offsets);
        pass.draw(0..3, 0..1);
        span.end(&mut pass);
    }
}
