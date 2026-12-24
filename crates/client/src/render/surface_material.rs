use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

pub type SurfaceMaterial = ExtendedMaterial<StandardMaterial, SurfaceExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct SurfaceExtension {
    #[uniform(100)]
    pub detail: Vec4,
}

impl Default for SurfaceExtension {
    fn default() -> Self {
        Self {
            detail: Vec4::new(0.14, 0.075, 0.06, 0.0),
        }
    }
}

impl MaterialExtension for SurfaceExtension {
    fn deferred_fragment_shader() -> ShaderRef { Self::fragment_shader() }

    fn fragment_shader() -> ShaderRef {
        "embedded://saladin_client/render/surface.wgsl".into()
    }
}

pub struct SurfaceMaterialPlugin;

impl Plugin for SurfaceMaterialPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "surface.wgsl");
        app.add_plugins(MaterialPlugin::<SurfaceMaterial>::default());
    }
}
