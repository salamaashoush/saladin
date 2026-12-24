//! GPU rows and the material every vertex-coloured actor shares.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bytemuck::{Pod, Zeroable};

use super::clips::ClipTable;
use crate::render::core::frame::FRAME_PARAMS;

pub const MAX_FIGURES: usize = 8192;
pub const MAX_SCENERY: usize = 32768;

pub const FIGURE_ROWS: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a01");
pub const SCENERY_ROWS: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a02");
const CLIP_HEADERS: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a03");
const CLIP_POSES: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a04");
pub const FIGURE_MATERIAL: Handle<ActorMaterial> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a05");
pub const SCENERY_MATERIAL: Handle<ActorMaterial> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a06");

/// For things too brief to be worth a row of their own; tag zero.
pub const SHOT_MATERIAL: Handle<ActorMaterial> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a15");
const SHOT_ROWS: Handle<ShaderBuffer> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a16");

pub const FLAG_CRUSADER: u32 = 1;
pub const FLAG_MOUNTED: u32 = 2;
pub const FLAG_SCENERY: u32 = 4;
pub const FLAG_PARTS: u32 = 8;
pub const FLAG_CHOSEN: u32 = 1 << 29;
pub const FLAG_OWNED: u32 = 1 << 30;
pub const FLAG_BANNER: u32 = 1 << 31;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Track {
    /// Cycles already gone at `start`.
    pub phase: f32,
    pub start: f32,
    /// Cycles per second.
    pub rate: f32,
    /// On the current track, when it took over; on the previous one, how long
    /// the change takes.
    pub blend: f32,
}

/// Mirrors `Actor` in `actor.wesl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct ActorRow {
    pub now: Track,
    pub before: Track,
    pub clip: u32,
    pub clip_before: u32,
    pub colour: u32,
    pub flags: u32,
    /// World size of one rig unit; for scenery, how high the sway reaches.
    pub unit: f32,
    pub seed: f32,
    /// For scenery, how far a gust moves its tip.
    pub health: f32,
    /// For a banner, how much larger its cloth is than its pole asks for.
    pub cloth: f32,
}

pub fn pack_colour(linear: Vec3) -> u32 {
    let c = (linear.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).round();
    c.x as u32 | (c.y as u32) << 8 | (c.z as u32) << 16 | 255 << 24
}

pub type ActorMaterial = ExtendedMaterial<StandardMaterial, ActorExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct ActorExtension {
    #[storage(100, read_only, visibility(vertex, fragment))]
    frame: Handle<ShaderBuffer>,
    #[storage(110, read_only, visibility(vertex, fragment))]
    rows: Handle<ShaderBuffer>,
    #[storage(111, read_only, visibility(vertex))]
    headers: Handle<ShaderBuffer>,
    #[storage(112, read_only, visibility(vertex))]
    poses: Handle<ShaderBuffer>,
}

const SHADER: &str = "embedded://saladin_client/render/actors/actor.wesl";

impl MaterialExtension for ActorExtension {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

pub struct ActorMaterialPlugin;

impl Plugin for ActorMaterialPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "actor.wesl");
        app.add_plugins(MaterialPlugin::<ActorMaterial>::default());
        let table = ClipTable::bake();
        let world = app.world_mut();
        let mut buffers = world.resource_mut::<Assets<ShaderBuffer>>();
        let mut keep = |handle: &Handle<ShaderBuffer>, mut buffer: ShaderBuffer, label: &'static str| {
            buffer.label = label.into();
            buffers.insert(handle, buffer).expect("a uuid handle always has a slot");
        };
        keep(&CLIP_HEADERS, ShaderBuffer::new(table.headers, RenderAssetUsages::RENDER_WORLD), "clip_headers");
        keep(&CLIP_POSES, ShaderBuffer::new(table.poses, RenderAssetUsages::RENDER_WORLD), "clip_poses");
        let shot = ActorRow { colour: pack_colour(Vec3::splat(0.5)), flags: FLAG_SCENERY, unit: 1.0, seed: 0.5, ..default() };
        keep(&SHOT_ROWS, ShaderBuffer::new(vec![shot], RenderAssetUsages::RENDER_WORLD), "shot_row");
        for (handle, count, label) in
            [(FIGURE_ROWS, MAX_FIGURES, "figure_rows"), (SCENERY_ROWS, MAX_SCENERY, "scenery_rows")]
        {
            keep(&handle, ShaderBuffer::new(vec![ActorRow::default(); count], RenderAssetUsages::all()), label);
        }
        let mut materials = world.resource_mut::<Assets<ActorMaterial>>();
        for (handle, rows) in [(FIGURE_MATERIAL, FIGURE_ROWS), (SCENERY_MATERIAL, SCENERY_ROWS), (SHOT_MATERIAL, SHOT_ROWS)] {
            let material = ActorMaterial {
                base: StandardMaterial::default(),
                extension: ActorExtension { frame: FRAME_PARAMS, rows, headers: CLIP_HEADERS, poses: CLIP_POSES },
            };
            materials.insert(&handle, material).expect("a uuid handle always has a slot");
        }
    }
}

/// Hands out rows of a fixed table and reuses the ones given back.
#[derive(Debug)]
pub struct Rows<T> {
    pub rows: Vec<T>,
    free: Vec<u32>,
    limit: usize,
    dirty: bool,
}

impl<T: Copy + Default + PartialEq + Pod> Rows<T> {
    pub fn new(limit: usize) -> Self {
        Self { rows: Vec::new(), free: Vec::new(), limit, dirty: false }
    }

    pub fn take(&mut self, row: T) -> Option<u32> {
        let index = match self.free.pop() {
            Some(index) => index,
            None if self.rows.len() < self.limit => {
                self.rows.push(T::default());
                self.rows.len() as u32 - 1
            }
            None => return None,
        };
        self.set(index, row);
        Some(index)
    }

    pub fn give_back(&mut self, index: u32) {
        self.free.push(index);
    }

    pub fn set(&mut self, index: u32, row: T) {
        let slot = &mut self.rows[index as usize];
        if *slot != row {
            *slot = row;
            self.dirty = true;
        }
    }

    pub fn upload(&mut self, handle: &Handle<ShaderBuffer>, buffers: &mut Assets<ShaderBuffer>) {
        if !self.dirty {
            return;
        }
        let Some(mut buffer) = buffers.get_mut(handle) else { return };
        if let Some(slots) = buffer.cast_slice_mut::<T>() {
            slots[..self.rows.len()].copy_from_slice(&self.rows);
            self.dirty = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_table_refuses_and_a_returned_row_is_used_again() {
        let mut rows = Rows::new(2);
        let a = rows.take(1u32).unwrap();
        let b = rows.take(2u32).unwrap();
        assert_ne!(a, b);
        assert_eq!(rows.take(3), None);
        rows.give_back(a);
        assert_eq!(rows.take(4), Some(a));
        assert_eq!(rows.rows, [4, 2]);
    }

    #[test]
    fn the_row_matches_what_the_shader_indexes() {
        assert_eq!(size_of::<ActorRow>(), 64);
        let source = include_str!("actor.wesl");
        for (name, value) in [("CRUSADER", 1), ("MOUNTED", 2), ("SCENERY", 4), ("PARTS", 8), ("CHOSEN", FLAG_CHOSEN), ("OWNED", FLAG_OWNED), ("BANNER", FLAG_BANNER)] {
            assert!(source.contains(&format!("const FLAG_{name}: u32 = {value}u;")));
        }
    }
}
