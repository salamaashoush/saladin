//! A ring of birth records on the GPU. A particle's place, size and look are
//! functions of its record and the clock, so nothing is updated after birth.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bytemuck::{Pod, Zeroable};

use crate::render::actors::material::pack_colour;
use crate::render::core::frame::{FRAME_PARAMS, Frame};
use crate::render::core::quality::ActiveQuality;
use crate::render::core::world_maps::{COVER_A, COVER_B};
use crate::render::sky::clouds::CLOUD_PATTERN;

pub const MAX_PARTICLES: usize = 8192;
const RECORDS: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a09");
const SHADER: &str = "embedded://saladin_client/render/effects/particle.wesl";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// Lit, eroding smoke.
    Puff,
    /// The same, in the colour of the ground it rose from.
    Dust,
    Flame,
    /// A glowing streak along its path.
    Spark,
    /// A tumbling solid chip.
    Chunk,
    /// A wet streak along its path.
    Drop,
    /// Lies on the water and spreads.
    Foam,
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub kind: Kind,
    pub at: Vec3,
    pub velocity: Vec3,
    pub seconds: f32,
    /// Radius at birth and at death.
    pub size: Vec2,
    /// How quickly the air stops it, per second.
    pub drag: f32,
    /// Upward acceleration; negative falls.
    pub lift: f32,
    pub colour: Vec3,
    /// Nothing sinks below this.
    pub floor: f32,
}

/// Mirrors `Record` in `particle.wesl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct Record {
    at: Vec3,
    birth: f32,
    velocity: Vec3,
    life: f32,
    size: Vec2,
    drag: f32,
    lift: f32,
    colour: u32,
    kind: u32,
    seed: f32,
    floor: f32,
}

/// The one entity all particles are drawn with.
#[derive(Component)]
pub struct Cloud;

/// A particle in the air at this moment.
#[derive(Clone, Copy, Debug)]
pub struct Aloft {
    pub kind: Kind,
    pub at: Vec3,
    pub radius: f32,
}

#[derive(Resource)]
pub struct Particles {
    records: Vec<Record>,
    next: usize,
    budget: usize,
    clock: f32,
    dirty: bool,
    dice: u32,
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            records: vec![Record::default(); MAX_PARTICLES],
            next: 0,
            budget: MAX_PARTICLES,
            clock: 0.0,
            dirty: true,
            dice: 0x9E37_79B9,
        }
    }
}

impl Particles {
    pub fn add(&mut self, particle: Particle) {
        let seed = self.roll();
        let record = Record {
            at: particle.at,
            birth: self.clock,
            velocity: particle.velocity,
            life: particle.seconds,
            size: particle.size,
            drag: particle.drag.max(0.05),
            lift: particle.lift,
            colour: pack_colour(particle.colour),
            kind: particle.kind as u32,
            seed,
            floor: particle.floor,
        };
        self.records[self.next] = record;
        self.next = (self.next + 1) % self.budget;
        self.dirty = true;
    }

    /// 0..1, the same sequence on every run.
    pub fn roll(&mut self) -> f32 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 17;
        self.dice ^= self.dice << 5;
        (self.dice >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Evenly spread over a ball.
    pub fn scatter(&mut self) -> Vec3 {
        loop {
            let p = Vec3::new(self.roll(), self.roll(), self.roll()) * 2.0 - 1.0;
            if p.length_squared() <= 1.0 {
                return p;
            }
        }
    }

    pub fn clear(&mut self) {
        self.records.fill(Record::default());
        self.dirty = true;
    }

    /// Everything in the air on the clock the shader reads. Gusts are left out,
    /// so smoke is told a little to one side of where a strong wind has it.
    pub fn aloft(&self, frame: &Frame) -> impl Iterator<Item = Aloft> {
        const KINDS: [Kind; 7] = [Kind::Puff, Kind::Dust, Kind::Flame, Kind::Spark, Kind::Chunk, Kind::Drop, Kind::Foam];
        let clock = frame.time.x;
        let wind = Vec3::new(frame.wind.x, 0.0, frame.wind.y) * frame.wind.z * 0.85;
        self.records.iter().filter_map(move |r| {
            let age = clock - r.birth;
            let age = if age < -1800.0 { age + 3600.0 } else { age };
            if r.life <= 0.0 || !(0.0..r.life).contains(&age) {
                return None;
            }
            let loose = if r.kind <= Kind::Flame as u32 { 0.9 } else { 0.0 };
            let settled = Vec3::Y * (r.lift / r.drag) + wind * loose;
            let mut at = r.at + settled * age + (r.velocity - settled) * (1.0 - (-r.drag * age).exp()) / r.drag;
            at.y = at.y.max(r.floor);
            let left = 1.0 - age / r.life;
            let radius = r.size.x + (r.size.y - r.size.x) * (1.0 - left * left);
            Some(Aloft { kind: *KINDS.get(r.kind as usize)?, at, radius })
        })
    }

    #[cfg(test)]
    pub fn alive(&self) -> usize {
        self.records.iter().filter(|r| r.life > 0.0).count()
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
struct ParticleMaterial {
    #[storage(100, read_only, visibility(vertex, fragment))]
    frame: Handle<ShaderBuffer>,
    #[texture(104, visibility(vertex))]
    #[sampler(108, visibility(vertex))]
    cover_a: Handle<Image>,
    #[texture(105, visibility(vertex))]
    cover_b: Handle<Image>,
    #[texture(109, visibility(vertex))]
    clouds: Handle<Image>,
    #[storage(110, read_only, visibility(vertex, fragment))]
    records: Handle<ShaderBuffer>,
}

impl Material for ParticleMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
    fn depth_bias(&self) -> f32 {
        4000.0
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub struct ParticlesPlugin;

impl Plugin for ParticlesPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "particle.wesl");
        app.add_plugins(MaterialPlugin::<ParticleMaterial>::default())
            .init_resource::<Particles>()
            .add_systems(PreUpdate, tick)
            .add_systems(PostUpdate, upload.before(bevy::asset::AssetEventSystems));
        let world = app.world_mut();
        let mut buffer = ShaderBuffer::new(vec![Record::default(); MAX_PARTICLES], RenderAssetUsages::all());
        buffer.label = "particles".into();
        world.resource_mut::<Assets<ShaderBuffer>>().insert(&RECORDS, buffer).expect("a uuid handle always has a slot");
        let mesh = world.resource_mut::<Assets<Mesh>>().add(quads(MAX_PARTICLES as u32));
        let material = world.resource_mut::<Assets<ParticleMaterial>>().add(ParticleMaterial {
            frame: FRAME_PARAMS,
            cover_a: COVER_A,
            cover_b: COVER_B,
            clouds: CLOUD_PATTERN,
            records: RECORDS,
        });
        world.spawn((Cloud, Mesh3d(mesh), MeshMaterial3d(material), NoFrustumCulling, NotShadowCaster, NotShadowReceiver));
    }
}

/// Corners in x and y, the record's index in z: a vertex index would include
/// wherever the allocator put the mesh.
fn quads(count: u32) -> Mesh {
    let corners = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]];
    let positions: Vec<[f32; 3]> =
        (0..count).flat_map(|i| corners.map(|[x, y]| [x, y, i as f32])).collect();
    let indices = (0..count).flat_map(|i| [0, 1, 2, 2, 1, 3].map(|k| i * 4 + k)).collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices))
}

fn tick(frame: Res<Frame>, quality: Option<Res<ActiveQuality>>, mut particles: ResMut<Particles>) {
    // Born on the clock the shader last saw, so nothing starts in the future.
    particles.clock = frame.time.x;
    if let Some(quality) = quality {
        particles.budget = (quality.settings.particle_budget as usize).clamp(1, MAX_PARTICLES);
        particles.next %= particles.budget;
    }
}

fn upload(mut particles: ResMut<Particles>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    if !particles.dirty {
        return;
    }
    let Some(mut buffer) = buffers.get_mut(&RECORDS) else { return };
    if let Some(slots) = buffer.cast_slice_mut::<Record>() {
        slots.copy_from_slice(&particles.records);
        particles.dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_record_makes_way_and_the_budget_is_kept() {
        let mut particles = Particles { budget: 4, ..default() };
        let one = |x: f32| Particle {
            kind: Kind::Puff,
            at: Vec3::X * x,
            velocity: Vec3::ZERO,
            seconds: 1.0,
            size: Vec2::ONE,
            drag: 1.0,
            lift: 0.0,
            colour: Vec3::ONE,
            floor: 0.0,
        };
        for x in 0..6 {
            particles.add(one(x as f32));
        }
        assert_eq!(particles.alive(), 4);
        assert_eq!(particles.records[..4].iter().map(|r| r.at.x).collect::<Vec<_>>(), [4.0, 5.0, 2.0, 3.0]);
    }

    #[test]
    fn the_record_is_the_size_the_shader_steps_by() {
        assert_eq!(size_of::<Record>(), 64);
    }
}
