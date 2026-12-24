//! Sea, lakes and rivers: one sheet that runs in under the land and lets the
//! ground cut the shoreline.

mod mesh;

use bevy::asset::{AssetEventSystems, RenderAssetUsages, uuid_handle};
use bevy::light::NotShadowCaster;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::core::frame::FRAME_PARAMS;
use super::core::world_maps::{LAND_MAP, WATER_FIELD};
use super::ground::mesh::CHUNKS;
use super::sky::clouds::CLOUD_PATTERN;
use saladin_bridge::MatchScoped;
use crate::terrain::HeightField;

const MARKS: Handle<ShaderBuffer> = uuid_handle!("6d0f3a52-1f0e-4c53-9d0a-1f6a4f1f7a23");
/// Rings the surface can carry at once.
pub const MARK_LIMIT: usize = 64;

/// A ring spreading on the water.
#[derive(Clone, Copy, Debug)]
pub struct WaterMark {
    pub at: Vec2,
    pub radius: f32,
    /// 0..1; fade it out as the ring grows.
    pub strength: f32,
}

/// Rings to draw this frame. Whoever owns a ring adds it again every frame
/// during `Update`; past `MARK_LIMIT` the faintest are dropped.
#[derive(Resource, Default)]
pub struct WaterMarks(pub Vec<WaterMark>);

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[reflect(opaque)]
pub struct WaterExtension {
    #[storage(100, read_only)]
    frame: Handle<ShaderBuffer>,
    #[texture(107)]
    #[sampler(108)]
    water: Handle<Image>,
    #[texture(109)]
    clouds: Handle<Image>,
    #[texture(111)]
    land: Handle<Image>,
    #[storage(116, read_only)]
    marks: Handle<ShaderBuffer>,
}

impl MaterialExtension for WaterExtension {
    fn fragment_shader() -> ShaderRef {
        "embedded://saladin_client/render/water/water.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

fn water_material() -> WaterMaterial {
    WaterMaterial {
        base: StandardMaterial {
            // Any transmission selects the pass that can see the finished
            // opaque scene; the shader does the rest itself.
            specular_transmission: 1.0,
            opaque_render_method: bevy::material::OpaqueRendererMethod::Forward,
            ..default()
        },
        extension: WaterExtension {
            frame: FRAME_PARAMS,
            water: WATER_FIELD,
            clouds: CLOUD_PATTERN,
            land: LAND_MAP,
            marks: MARKS,
        },
    }
}

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "water.wesl");
        app.world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .insert(&MARKS, ShaderBuffer::new(vec![Vec4::ZERO; MARK_LIMIT + 1], RenderAssetUsages::all()))
            .expect("a uuid handle always has a slot");
        app.init_resource::<WaterMarks>()
            .add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .add_systems(PostUpdate, send_marks.before(AssetEventSystems));
    }
}

/// The first entry counts the rings that follow it.
fn packed(marks: &mut Vec<WaterMark>) -> [Vec4; MARK_LIMIT + 1] {
    marks.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    marks.truncate(MARK_LIMIT);
    let mut out = [Vec4::ZERO; MARK_LIMIT + 1];
    out[0].x = marks.len() as f32;
    for (slot, mark) in out[1..].iter_mut().zip(marks.drain(..)) {
        *slot = Vec4::new(mark.at.x, mark.at.y, mark.radius, mark.strength);
    }
    out
}

fn send_marks(mut marks: ResMut<WaterMarks>, mut buffers: ResMut<Assets<ShaderBuffer>>, mut shown: Local<bool>) {
    if marks.0.is_empty() && !*shown {
        return;
    }
    *shown = !marks.0.is_empty();
    let packed = packed(&mut marks.0);
    if let Some(mut buffer) = buffers.get_mut(&MARKS)
        && let Some(slots) = buffer.cast_slice_mut::<Vec4>()
    {
        slots.copy_from_slice(&packed);
    }
}

pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<WaterMaterial>,
    field: &HeightField,
) {
    let fields = field.fields();
    let levels = mesh::levels(fields);
    let material = materials.add(water_material());
    super::ground::beyond::spawn(commands, meshes, &material, None, |cx, cz| mesh::sheet(fields, &levels, cx, cz));
    for cz in 0..CHUNKS {
        for cx in 0..CHUNKS {
            let Some(sheet) = mesh::sheet(fields, &levels, cx, cz) else { continue };
            commands.spawn((
                Mesh3d(meshes.add(sheet)),
                MeshMaterial3d(material.clone()),
                Transform::IDENTITY,
                NotShadowCaster,
                MatchScoped,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crowded_surface_keeps_its_strongest_rings() {
        let mut marks: Vec<_> = (0..100)
            .map(|i| WaterMark { at: Vec2::splat(i as f32), radius: 1.0, strength: i as f32 / 100.0 })
            .collect();
        let packed = packed(&mut marks);
        assert_eq!(packed[0].x, MARK_LIMIT as f32);
        assert_eq!(packed[1].w, 0.99);
        assert!(packed[1..].iter().all(|mark| mark.w >= 0.36));
        assert!(marks.is_empty(), "rings are drawn once and forgotten");
    }
}
