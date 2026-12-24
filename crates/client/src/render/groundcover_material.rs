use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

pub type GroundCoverMaterial = ExtendedMaterial<StandardMaterial, GroundCoverExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[reflect(opaque)]
pub struct GroundCoverExtension {
    #[uniform(100)]
    wind: Vec4,
    #[texture(101, visibility(vertex))]
    #[sampler(102, visibility(vertex))]
    pub trail_map: Option<Handle<Image>>,
    #[uniform(103)]
    pub trails: Vec4,
}

impl Default for GroundCoverExtension {
    fn default() -> Self { Self { wind: Vec4::new(0.32, 773.0, 0.62, 0.78), trail_map: None, trails: Vec4::ZERO } }
}

impl MaterialExtension for GroundCoverExtension {
    fn vertex_shader() -> ShaderRef { "embedded://saladin_client/render/groundcover.wesl".into() }
    fn prepass_vertex_shader() -> ShaderRef { Self::vertex_shader() }
    fn deferred_vertex_shader() -> ShaderRef { Self::vertex_shader() }
}

pub struct GroundCoverMaterialPlugin;

impl Plugin for GroundCoverMaterialPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "groundcover.wesl");
        app.add_plugins(MaterialPlugin::<GroundCoverMaterial>::default());
    }
}
