//! Flat marks laid over the world: selection rings that hug the ground, area
//! rings, strokes, and health and building bars that face the camera.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bytemuck::{Pod, Zeroable};

use super::catalogue::CATALOGUE;
use super::figures::Figure;
use super::material::{Rows, pack_colour};
use super::scene::{ActorId, ActorScene, LineDraw, Stage, colour};
use super::structures::Structure;
use crate::render::core::frame::FRAME_PARAMS;
use crate::render::core::world_maps::HEIGHT_MAP;

const MAX_MARKS: usize = 4096;
const MARK_ROWS: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a08");
const SHADER: &str = "embedded://saladin_client/render/actors/mark.wesl";
const SEGMENTS: u32 = 56;

const DASHED: u32 = 1;
const BAR: u32 = 2;
const LINE: u32 = 4;
const PLATE: u32 = 8;
const UNDERFOOT: u32 = 16;
/// What is in hand. No realm wears it, and it stands out on every ground.
const CHOSEN: u32 = 0xFFF0B4;

const HEALTHY: Vec3 = Vec3::new(0.18, 0.62, 0.20);
const HURT: Vec3 = Vec3::new(0.78, 0.45, 0.06);
const DYING: Vec3 = Vec3::new(0.70, 0.06, 0.04);
const BUILDING: Vec3 = Vec3::new(0.80, 0.56, 0.16);

/// Mirrors `Mark` in `mark.wesl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct MarkRow {
    colour: u32,
    flags: u32,
    /// How full a bar is.
    value: f32,
    /// How wide a stroke is.
    wide: f32,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
struct MarkMaterial {
    #[storage(100, read_only, visibility(vertex, fragment))]
    frame: Handle<ShaderBuffer>,
    #[texture(103, sample_type = "float", filterable = false, visibility(vertex, fragment))]
    heights: Handle<Image>,
    #[storage(110, read_only, visibility(vertex, fragment))]
    rows: Handle<ShaderBuffer>,
}

impl Material for MarkMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
    /// Marks are never lost in the grass: the shader itself measures how deep a
    /// thing they lie behind and gives way only to trees and houses.
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_compare = Some(CompareFunction::Always);
        }
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Resource)]
pub struct Marks {
    pool: Vec<Entity>,
    rows: Rows<MarkRow>,
    mesh: Handle<Mesh>,
    material: Handle<MarkMaterial>,
}

#[derive(Component)]
pub struct Mark;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkLook {
    Ring,
    /// An area hemmed with travelling dashes.
    Area,
    Bar,
    Stroke,
    Plate,
}

/// One mark as it lies now.
#[derive(Clone, Copy, Debug)]
pub struct Laid {
    pub entity: Entity,
    pub look: MarkLook,
    /// How wide a stroke is.
    pub wide: f32,
    /// How full a bar is.
    pub value: f32,
    pub colour: [u8; 4],
}

impl Marks {
    /// Every mark there is room for; the ones not in use are hidden. The scale of
    /// one is the radius of a ring, the length of a stroke or the width of a bar.
    pub fn laid(&self) -> impl Iterator<Item = Laid> {
        self.pool.iter().zip(&self.rows.rows).map(|(entity, row)| {
            let look = match row.flags {
                flags if flags & BAR != 0 => MarkLook::Bar,
                flags if flags & PLATE != 0 => MarkLook::Plate,
                flags if flags & LINE != 0 => MarkLook::Stroke,
                flags if flags & DASHED != 0 => MarkLook::Area,
                _ => MarkLook::Ring,
            };
            Laid { entity: *entity, look, wide: row.wide, value: row.value, colour: row.colour.to_le_bytes() }
        })
    }
}

pub struct MarksPlugin;

impl Plugin for MarksPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "mark.wesl");
        app.add_plugins(MaterialPlugin::<MarkMaterial>::default())
            .add_systems(Update, lay_marks.after(super::ActorSystems::Draw))
            .add_systems(PostUpdate, upload.before(bevy::asset::AssetEventSystems));
        let world = app.world_mut();
        let mut buffer = ShaderBuffer::new(vec![MarkRow::default(); MAX_MARKS], RenderAssetUsages::all());
        buffer.label = "mark_rows".into();
        world.resource_mut::<Assets<ShaderBuffer>>().insert(&MARK_ROWS, buffer).expect("a uuid handle always has a slot");
        let mesh = world.resource_mut::<Assets<Mesh>>().add(ribbon());
        let material = world.resource_mut::<Assets<MarkMaterial>>().add(MarkMaterial {
            frame: FRAME_PARAMS,
            heights: HEIGHT_MAP,
            rows: MARK_ROWS,
        });
        app.insert_resource(Marks { pool: Vec::new(), rows: Rows::new(MAX_MARKS), mesh, material });
    }
}

/// A strip of quads. The shader closes it into a ring or lays it out as a bar;
/// x runs along it, y across it, both 0..1.
fn ribbon() -> Mesh {
    let positions: Vec<[f32; 3]> =
        (0..=SEGMENTS).flat_map(|i| [0.0, 1.0].map(|side| [i as f32 / SEGMENTS as f32, side, 0.0])).collect();
    let indices = (0..SEGMENTS).flat_map(|i| [0, 1, 2, 2, 1, 3].map(|k| i * 2 + k)).collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices))
}

fn upload(mut marks: ResMut<Marks>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    marks.rows.upload(&MARK_ROWS, &mut buffers);
}

fn ring(at: Vec3, radius: f32, tint: Vec3, dashed: bool) -> (Transform, MarkRow) {
    let flags = if dashed { DASHED } else { 0 };
    let row = MarkRow { colour: pack_colour(tint), flags, value: 0.0, wide: 0.0 };
    (Transform::from_translation(at).with_scale(Vec3::splat(radius)), row)
}

fn line(draw: &LineDraw) -> (Transform, MarkRow) {
    let along = draw.to - draw.from;
    let middle = (draw.from + draw.to) * 0.5;
    let row = MarkRow { colour: pack_colour(colour(draw.colour)), flags: LINE | if draw.plate { PLATE } else { 0 }, value: 0.0, wide: draw.wide };
    let turn = Quat::from_rotation_y(-along.y.atan2(along.x));
    let at = Transform::from_xyz(middle.x, 0.0, middle.y).with_rotation(turn).with_scale(Vec3::splat(along.length()));
    (at, row)
}

fn bar(at: Vec3, width: f32, tint: Vec3, value: f32) -> (Transform, MarkRow) {
    let row = MarkRow { colour: pack_colour(tint), flags: BAR, value, wide: 0.0 };
    (Transform::from_translation(at).with_scale(Vec3::splat(width)), row)
}

fn health_colour(health: f32) -> Vec3 {
    if health > 0.5 { HURT.lerp(HEALTHY, (health - 0.5) * 2.0) } else { DYING.lerp(HURT, health * 2.0) }
}

/// A length of wall is one job of many pieces. Of pieces that touch, only the
/// one furthest along carries a bar, so that no two bars lie over each other.
#[derive(Default)]
struct Masonry(HashMap<IVec2, (f32, ActorId)>);

impl Masonry {
    fn tile(at: Vec3) -> IVec2 {
        at.xz().floor().as_ivec2()
    }

    fn leads(&self, at: Vec3) -> bool {
        let tile = Self::tile(at);
        let Some(own) = self.0.get(&tile) else { return true };
        let round = (-1..=1).flat_map(|y| (-1..=1).map(move |x| IVec2::new(x, y)));
        round.filter_map(|by| self.0.get(&(tile + by))).all(|other| other <= own)
    }
}

fn lay_marks(
    mut commands: Commands,
    scene: Res<ActorScene>,
    mut marks: ResMut<Marks>,
    figures: Query<(&Figure, &Transform), Without<Mark>>,
    structures: Query<(&Structure, &Transform), Without<Mark>>,
    mut pool: Query<(&mut Transform, &mut Visibility), With<Mark>>,
) {
    let mut wanted = Vec::new();
    for draw in scene.rings.iter().chain(&scene.plan_rings) {
        wanted.push(ring(draw.at, draw.radius, colour(draw.colour), draw.dashed));
    }
    wanted.extend(scene.plan_lines.iter().filter(|draw| draw.from != draw.to).map(line));
    for (figure, transform) in &figures {
        if !figure.draw.selected || figure.dead() {
            continue;
        }
        let (at, row) = ring(transform.translation, figure.radius(), colour(CHOSEN), false);
        wanted.push((at, MarkRow { flags: row.flags | UNDERFOOT, ..row }));
        if figure.draw.health < 0.995 {
            let at = transform.translation + Vec3::Y * (figure.height() + 0.14);
            wanted.push(bar(at, figure.radius() * 1.5, health_colour(figure.draw.health), figure.draw.health));
        }
    }
    let mut masonry = Masonry::default();
    for (structure, _) in &structures {
        let draw = &structure.draw;
        if let Stage::Rising(done) = draw.stage
            && CATALOGUE.structure(draw.look).size <= 1.0
        {
            masonry.0.insert(Masonry::tile(draw.at), (done, draw.id));
        }
    }
    for (structure, transform) in &structures {
        let draw = &structure.draw;
        let spec = CATALOGUE.structure(draw.look);
        if draw.selected {
            wanted.push(ring(transform.translation, spec.size * 0.74, colour(CHOSEN), false));
        }
        let over = transform.translation + Vec3::Y * (structure.stands() + 0.3);
        let width = 0.5 + spec.size * 0.35;
        match draw.stage {
            Stage::Rising(done) if draw.selected || masonry.leads(draw.at) => {
                wanted.push(bar(over, width, BUILDING, done));
            }
            Stage::Standing if draw.selected || draw.health < 0.995 => {
                wanted.push(bar(over, width, health_colour(draw.health), draw.health));
            }
            _ => {}
        }
    }
    wanted.truncate(MAX_MARKS);
    let marks = &mut *marks;
    while marks.pool.len() < wanted.len() {
        let row = marks.rows.take(MarkRow::default()).expect("the pool is no longer than the table");
        let entity = commands
            .spawn((
                Mark,
                Mesh3d(marks.mesh.clone()),
                MeshMaterial3d(marks.material.clone()),
                MeshTag::new(row),
                NoFrustumCulling,
                NotShadowCaster,
                NotShadowReceiver,
                Visibility::Hidden,
                Transform::default(),
            ))
            .id();
        marks.pool.push(entity);
    }
    for (i, entity) in marks.pool.iter().enumerate() {
        let Ok((mut transform, mut visibility)) = pool.get_mut(*entity) else { continue };
        let Some((at, row)) = wanted.get(i) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        transform.set_if_neq(*at);
        visibility.set_if_neq(Visibility::Inherited);
        marks.rows.set(i as u32, *row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_runs_from_end_to_end() {
        let draw = LineDraw { from: Vec2::new(3.0, 8.0), to: Vec2::new(5.0, 2.0), wide: 0.1, colour: 0, plate: false };
        let (at, _) = line(&draw);
        for (x, end) in [(-0.5, draw.from), (0.5, draw.to)] {
            assert!(at.transform_point(Vec3::X * x).xz().distance(end) < 1e-4);
        }
    }

    #[test]
    fn a_length_of_wall_carries_one_bar_where_the_work_is_furthest() {
        let at = |x: i32| Vec3::new(x as f32 + 0.5, 2.0, 7.5);
        let mut masonry = Masonry::default();
        for (x, done) in [(1, 0.2), (2, 0.2), (3, 0.6), (4, 0.1), (9, 0.0)] {
            masonry.0.insert(Masonry::tile(at(x)), (done, x as ActorId));
        }
        let leading: Vec<i32> = (0..12).filter(|&x| masonry.0.contains_key(&Masonry::tile(at(x))) && masonry.leads(at(x))).collect();
        assert_eq!(leading, [3, 9]);
    }

    #[test]
    fn a_bar_reddens_as_health_falls() {
        assert_eq!(health_colour(1.0), HEALTHY);
        assert_eq!(health_colour(0.5), HURT);
        assert_eq!(health_colour(0.0), DYING);
    }
}
