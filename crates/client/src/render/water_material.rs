use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>;

#[derive(Clone, Debug, ShaderType)]
pub struct WaterUniform {
    pub absorption: Vec4,
    pub scattering: Vec4,
    pub flow: Vec4,
    pub scene: Vec4,
    pub sky: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[reflect(opaque)]
pub struct WaterExtension {
    #[uniform(100)]
    pub settings: WaterUniform,
    #[texture(101, sample_type = "float", filterable = false)]
    pub flow_map: Option<Handle<Image>>,
}

impl MaterialExtension for WaterExtension {
    fn fragment_shader() -> ShaderRef {
        "embedded://saladin_client/render/water.wgsl".into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub fn material(seed: u64, flow_map: Option<Handle<Image>>) -> WaterMaterial {
    let wind = saladin_sim::worldgrid::world_grid(seed).wind;
    let direction = Vec2::new(wind.0 as f32, wind.1 as f32).normalize_or_zero();
    let diagnostic = match std::env::var("SALADIN_WATER_VIEW").ok().as_deref() {
        Some("depth") => 1.0,
        Some("flow") => 2.0,
        Some("reflection") => 3.0,
        Some("transmission") => 4.0,
        Some("scattering") => 5.0,
        Some("optical-length") => 6.0,
        Some("receiver") => 7.0,
        _ => 0.0,
    };
    WaterMaterial {
        base: StandardMaterial {
            // This selects Bevy's post-opaque pass; the extension integrates the water volume.
            specular_transmission: 1.0,
            opaque_render_method: bevy::material::OpaqueRendererMethod::Forward,
            reflectance: 0.35355,
            ior: 1.333,
            perceptual_roughness: 0.18,
            ..default()
        },
        extension: WaterExtension {
            flow_map,
            settings: WaterUniform {
                absorption: Vec4::new(1.20, 0.35, 0.18, 0.0),
                scattering: Vec4::new(0.20, 0.35, 0.28, 0.20),
                flow: Vec4::new(0.0, direction.x, direction.y, 0.7),
                scene: Vec4::new(saladin_sim::WORLD_SIZE as f32, 24.0, 0.18, diagnostic),
                sky: Vec4::new(90.0, 110.0, 135.0, 0.0),
            },
        },
    }
}

fn advance_water(time: Res<Time>, mut materials: ResMut<Assets<WaterMaterial>>) {
    for (_, material) in materials.iter_mut() {
        material.extension.settings.flow.x = time.elapsed_secs_wrapped();
    }
}

pub struct WaterMaterialPlugin;
impl Plugin for WaterMaterialPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "water.wgsl");
        app.add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .add_systems(Update, advance_water);
    }
}
