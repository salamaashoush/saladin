use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::{NoAutoAabb, NoCpuCulling};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use saladin_bridge::MatchScoped;
use crate::camera::CameraState;
use crate::render::core::frame::FRAME_PARAMS;
use crate::render::core::ground_kind::SWARD_TALL;
use crate::render::core::quality::ActiveQuality;
use crate::render::core::sim_source::{APRON, LATTICE, TILES, WorldFields};
use crate::render::core::world_maps::{
    COVER_A, HEIGHT_MAP, LAND_MAP, RELIEF_MAP, SITE_MAP, SWARD_MAP, TONE_MAP, WATER_FIELD,
};
use crate::render::stamps::STAMP_MAP;
use crate::render::stamps::crowd::CROWD_MAP;

/// Tiles along the edge of a patch, the unit that is culled and drawn.
const PATCH: usize = 8;
/// Blades to a tile and joints up a blade, by how near the view is.
const LEVELS: [(f32, usize, &[f32]); 4] = [
    (9.0, FULL * 34 / 10, &[0.0, 0.3, 0.58, 0.82, 0.93, 1.0]),
    (15.0, FULL, &[0.0, 0.33, 0.67, 1.0]),
    (30.0, 44, &[0.0, 0.5, 1.0]),
    (f32::MAX, 18, &[0.0, 1.0]),
];
/// Blades to a tile that ranks of one reach to in the two closest meshes.
const FULL: usize = 52;
/// Tiles from the focus within which the closest mesh is worth its blades.
const UNDERFOOT: f32 = 24.0;
/// Tiles a blade may stray from its even place. From high up evenly spaced
/// tufts read as a printed pattern, so there they fall as they please.
const STRAY: [f32; 4] = [0.12, 0.12, 0.7, 1.2];
/// No blade is drawn from here up; the shader has shrunk them all by then.
const GONE: f32 = 74.0;

pub type GrassMaterial = ExtendedMaterial<StandardMaterial, GrassExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[reflect(opaque)]
pub struct GrassExtension {
    #[storage(100, read_only)]
    frame: Handle<ShaderBuffer>,
    #[texture(101)]
    stamps: Handle<Image>,
    #[texture(102)]
    relief: Handle<Image>,
    #[texture(103, sample_type = "float", filterable = false)]
    height: Handle<Image>,
    #[texture(104)]
    #[sampler(108)]
    cover: Handle<Image>,
    #[texture(106)]
    site: Handle<Image>,
    #[texture(107)]
    water: Handle<Image>,
    #[texture(110)]
    tone: Handle<Image>,
    #[texture(111)]
    land: Handle<Image>,
    #[texture(117)]
    sward: Handle<Image>,
    #[texture(118)]
    crowd: Handle<Image>,
}

impl MaterialExtension for GrassExtension {
    fn vertex_shader() -> ShaderRef {
        "embedded://saladin_client/render/flora/grass.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn deferred_vertex_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn enable_shadows() -> bool {
        false
    }
}

pub struct GrassPlugin;

impl Plugin for GrassPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "grass.wesl");
        app.add_plugins(MaterialPlugin::<GrassMaterial>::default()).add_systems(Update, choose_level);
    }
}

/// The patch meshes, densest first.
#[derive(Resource)]
struct GrassMeshes([Handle<Mesh>; 4]);

#[derive(Component)]
struct GrassPatch;

/// SplitMix-style scatter of an index into two draws of 0..1.
fn draws(i: u32) -> Vec2 {
    let mix = |mut v: u32| {
        v = (v ^ (v >> 16)).wrapping_mul(0x45d9_f3b5);
        v = (v ^ (v >> 15)).wrapping_mul(0x2c1b_3c6d);
        (v ^ (v >> 16)) as f32 / u32::MAX as f32
    };
    Vec2::new(mix(i.wrapping_mul(2) + 1), mix(i.wrapping_mul(2) + 0x9e37_79b9))
}

/// Blades spread by a low-discrepancy sequence, so any share of them taken
/// from the front covers the patch evenly. Rank rises along the sequence.
fn patch_mesh(per_tile: usize, joints: &[f32], stray: f32) -> Mesh {
    let segments = joints.len() - 1;
    let blades = per_tile * PATCH * PATCH;
    let (mut positions, mut uv, mut uv_b, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..blades {
        let draw = draws(i as u32);
        let foot = Vec2::new((i as f32 * 0.754_877_7).fract(), (i as f32 * 0.569_840_3).fract()) * PATCH as f32
            + (draws(i as u32 + 77_777) - 0.5) * stray;
        let foot = if stray > 0.5 { foot.rem_euclid(Vec2::splat(PATCH as f32)) } else { foot };
        let rank = (i as f32 + 0.5) / (per_tile.min(FULL) * PATCH * PATCH) as f32;
        let first = positions.len() as u32;
        for (k, &up) in joints.iter().enumerate() {
            let sides: &[f32] = if k == segments { &[0.0] } else { &[-1.0, 1.0] };
            for side in sides {
                positions.push([foot.x, up, foot.y]);
                uv.push([*side, rank]);
                uv_b.push(draw.to_array());
            }
        }
        for k in 0..segments as u32 {
            let a = first + k * 2;
            if k + 1 == segments as u32 {
                indices.extend([a, a + 1, a + 2]);
            } else {
                indices.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
            }
        }
    }
    let up = vec![[0.0f32, 1.0, 0.0]; positions.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, uv_b)
        .with_inserted_indices(Indices::U32(indices))
}

/// Lowest and highest ground of a patch, if anything grows there.
fn growth(fields: &WorldFields, px: usize, pz: usize) -> Option<(f32, f32)> {
    let (x0, z0) = (px * PATCH, pz * PATCH);
    let grows = (z0..z0 + PATCH).any(|z| {
        fields.kind[z * TILES + x0..z * TILES + x0 + PATCH].iter().any(|kind| kind.sward().thick > 0.0)
    });
    grows.then(|| {
        let mut bounds = (f32::MAX, f32::MIN);
        for z in z0 * 2..=(z0 + PATCH) * 2 {
            for x in x0 * 2..=(x0 + PATCH) * 2 {
                let h = fields.ground[z * LATTICE + x];
                bounds = (bounds.0.min(h), bounds.1.max(h));
            }
        }
        bounds
    })
}

/// Neighbouring patches lie at different quarter turns, so the eye finds no
/// repeat between them.
fn quarter_turned(x: f32, z: f32, quarters: usize) -> Transform {
    let turn = Quat::from_rotation_y((quarters % 4) as f32 * std::f32::consts::FRAC_PI_2);
    let middle = Vec3::new(PATCH as f32 * 0.5, 0.0, PATCH as f32 * 0.5);
    Transform::from_translation(Vec3::new(x, 0.0, z) + middle - turn * middle).with_rotation(turn)
}

pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<GrassMaterial>, fields: &WorldFields) {
    let levels = [0, 1, 2, 3].map(|k| meshes.add(patch_mesh(LEVELS[k].1, LEVELS[k].2, STRAY[k])));
    let material = materials.add(GrassMaterial {
        base: StandardMaterial { cull_mode: None, double_sided: false, ..default() },
        extension: GrassExtension {
            frame: FRAME_PARAMS,
            stamps: STAMP_MAP,
            relief: RELIEF_MAP,
            height: HEIGHT_MAP,
            cover: COVER_A,
            site: SITE_MAP,
            water: WATER_FIELD,
            tone: TONE_MAP,
            land: LAND_MAP,
            sward: SWARD_MAP,
            crowd: CROWD_MAP,
        },
    });
    for pz in 0..TILES / PATCH {
        for px in 0..TILES / PATCH {
            let Some((low, high)) = growth(fields, px, pz) else { continue };
            let corner = |p: usize| (p * PATCH) as f32 - APRON as f32;
            let reach = PATCH as f32 + 1.0;
            commands.spawn((
                GrassPatch,
                Mesh3d(levels[3].clone()),
                MeshMaterial3d(material.clone()),
                quarter_turned(corner(px), corner(pz), px * 7 + pz * 13),
                Aabb::from_min_max(Vec3::new(-1.0, low, -1.0), Vec3::new(reach, high + SWARD_TALL, reach)),
                NoAutoAabb,
                NoCpuCulling,
                NotShadowCaster,
                MatchScoped,
            ));
        }
    }
    commands.insert_resource(GrassMeshes(levels));
}

fn choose_level(
    camera: Res<CameraState>,
    quality: Res<ActiveQuality>,
    levels: Option<Res<GrassMeshes>>,
    added: Query<(), Added<GrassPatch>>,
    mut shown: Local<Option<(usize, IVec2)>>,
    mut patches: Query<(&Transform, &mut Mesh3d, &mut Visibility), With<GrassPatch>>,
) {
    let Some(levels) = levels else { return };
    let coarser = usize::from(quality.settings.grass_density < 0.75);
    let level = if camera.view_size >= GONE {
        None
    } else {
        LEVELS.iter().position(|(until, ..)| camera.view_size < *until).map(|level| (level + coarser).min(LEVELS.len() - 1))
    };
    // Only the closest mesh depends on where the view rests.
    let rests = |level| if level == 0 { (camera.center.xz() / 4.0).round().as_ivec2() } else { IVec2::ZERO };
    let now = level.map(|level| (level, rests(level)));
    if *shown == now && added.is_empty() {
        return;
    }
    *shown = now;
    for (place, mut mesh, mut visibility) in &mut patches {
        visibility.set_if_neq(if level.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        if let Some(level) = level {
            let middle = place.transform_point(Vec3::new(PATCH as f32 * 0.5, 0.0, PATCH as f32 * 0.5));
            let far = middle.xz().distance(camera.center.xz()) > UNDERFOOT;
            mesh.set_if_neq(Mesh3d(levels.0[if far { level.max(1) } else { level }].clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thinned_patch_still_covers_all_of_its_ground() {
        let mesh = patch_mesh(18, &[0.0, 1.0], STRAY[3]);
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        assert_eq!(positions.len(), 18 * PATCH * PATCH * 3);
        // The front third of the ranks must leave no bare quarter-patch cell.
        let mut cells = [0; 16];
        for blade in positions.chunks(3).take(positions.len() / 9) {
            let cell = |v: f32| ((v / 2.0) as usize).min(3);
            cells[cell(blade[0][2]) * 4 + cell(blade[0][0])] += 1;
        }
        let even = positions.len() / 9 / 16;
        assert!(cells.iter().all(|n| *n > even * 3 / 4 && *n < even * 5 / 4), "{cells:?}");
    }

    #[test]
    fn grass_is_only_spent_where_something_grows() {
        let fields = crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 3));
        let side = TILES / PATCH;
        let grown = (0..side * side).filter(|i| growth(&fields, i % side, i / side).is_some()).count();
        assert!(grown > side * side / 8 && grown < side * side * 9 / 10, "{grown} of {}", side * side);
    }
}
