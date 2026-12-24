use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use saladin_protocol::{GameId, Pos, Tick, Unit, WorldConfig};
use saladin_sim::{Domain, WORLD_SIZE, unit_def};
use std::collections::HashMap;

use super::{groundcover_material::GroundCoverMaterial, terrain_material::TerrainMaterial};
use crate::GameState;

const RESOLUTION: usize = WORLD_SIZE as usize * 4;
const SPACING: f32 = 0.12;
const RADIUS: f32 = 0.30;
const UPLOAD_TICKS: u64 = 10;

#[derive(Clone, Copy)]
struct Track { position: Vec2, remainder: f32, seen: u64 }

#[derive(Resource)]
struct Trails {
    image: Handle<Image>,
    wear: Vec<u8>,
    tracks: HashMap<u64, Track>,
    tick: u64,
    uploaded: u64,
    faded: u64,
    dirty: bool,
    settings: Vec4,
}

pub struct TrailPlugin;

pub fn inspection(world: &World) -> serde_json::Value {
    let Some(trails) = world.get_resource::<Trails>() else { return serde_json::Value::Null };
    let active = trails.wear.iter().filter(|v| **v > 0).count();
    serde_json::json!({ "walkers": trails.tracks.len(), "active_texels": active,
        "peak": trails.wear.iter().copied().max().unwrap_or(0), "uploaded_tick": trails.uploaded,
        "enabled": trails.settings.w > 0.0,
        "mean_active": trails.wear.iter().map(|v| *v as u64).sum::<u64>() as f64 / active.max(1) as f64 })
}

impl Plugin for TrailPlugin {
    fn build(&self, app: &mut App) {
        bevy::shader::load_shader_library!(app, "trail_field.wesl");
        app.add_systems(OnEnter(GameState::Playing), setup.after(crate::setup_visuals))
            .add_systems(Update, (record, bind_materials).chain().run_if(in_state(GameState::Playing)));
    }
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, tick: Res<Tick>) {
    let mut image = Image::new(
        Extent3d { width: RESOLUTION as u32, height: RESOLUTION as u32, depth_or_array_layers: 1 },
        TextureDimension::D2, vec![0; RESOLUTION * RESOLUTION * 2], TextureFormat::Rg8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    commands.insert_resource(Trails {
        image: images.add(image), wear: vec![0; RESOLUTION * RESOLUTION], tracks: HashMap::new(),
        tick: tick.0, uploaded: tick.0, faded: tick.0, dirty: false,
        settings: Vec4::new(1.0 / WORLD_SIZE as f32, 0.0, 0.5, 0.0),
    });
}

fn stamp(wear: &mut [u8], position: Vec2, seed: u64) {
    let scale = RESOLUTION as f32 / WORLD_SIZE as f32;
    let lo = ((position - Vec2::splat(RADIUS)) * scale).floor().as_ivec2();
    let hi = ((position + Vec2::splat(RADIUS)) * scale).ceil().as_ivec2();
    for z in lo.y.max(0)..=hi.y.min(RESOLUTION as i32 - 1) {
        for x in lo.x.max(0)..=hi.x.min(RESOLUTION as i32 - 1) {
            let at = (Vec2::new(x as f32, z as f32) + Vec2::splat(0.5)) / scale;
            let distance = at.distance(position);
            if distance >= RADIUS || !saladin_sim::is_passable(seed, at.x as i32, at.y as i32) { continue; }
            let strength = (8.0 * (1.0 - distance / RADIUS)).ceil() as u8;
            let index = z as usize * RESOLUTION + x as usize;
            wear[index] = wear[index].saturating_add(strength);
        }
    }
}

fn trace(wear: &mut [u8], previous: Track, position: Vec2, seed: u64, tick: u64) -> Track {
    let delta = position - previous.position;
    let distance = delta.length();
    let mut next = Track { position, remainder: previous.remainder, seen: tick };
    if distance > 4.0 { next.remainder = 0.0; return next; }
    if distance < 0.0001 { return next; }
    let direction = delta / distance;
    let total = previous.remainder + distance;
    let count = ((total + 0.0001) / SPACING).floor() as u32;
    for step in 1..=count {
        let along = (SPACING * step as f32 - previous.remainder).clamp(0.0, distance);
        stamp(wear, previous.position + direction * along, seed);
    }
    next.remainder = (total - count as f32 * SPACING).max(0.0);
    next
}

fn record(
    tick: Res<Tick>, cfg: Res<WorldConfig>, time: Res<Time>,
    units: Query<(&GameId, &Pos, &Unit)>, mut trails: ResMut<Trails>, mut images: ResMut<Assets<Image>>,
) {
    if tick.0 == trails.tick { return; }
    trails.tick = tick.0;
    for (id, pos, unit) in &units {
        if unit.hp <= 0 || unit.garrisoned_in != 0 || unit_def(unit.kind).domain != Domain::Land { continue; }
        let position = Vec2::new(pos.pos.x.to_num(), pos.pos.y.to_num());
        let next = if let Some(previous) = trails.tracks.get(&id.0).copied() {
            trails.dirty |= position.distance_squared(previous.position) > 0.0001;
            trace(&mut trails.wear, previous, position, cfg.seed, tick.0)
        } else { Track { position, remainder: 0.0, seen: tick.0 } };
        trails.tracks.insert(id.0, next);
    }
    trails.tracks.retain(|_, track| track.seen == tick.0);
    if tick.0.saturating_sub(trails.faded) >= 60 {
        for wear in &mut trails.wear { *wear = wear.saturating_sub(1); }
        trails.faded = tick.0;
        trails.dirty = true;
    }
    if !trails.dirty || tick.0.saturating_sub(trails.uploaded) < UPLOAD_TICKS { return; }
    let Some(mut image) = images.get_mut(&trails.image) else { return };
    let Some(data) = image.data.as_mut() else { return };
    for (pixel, wear) in data.chunks_exact_mut(2).zip(&trails.wear) {
        pixel[0] = pixel[1]; pixel[1] = *wear;
    }
    trails.settings.y = time.elapsed_secs_wrapped();
    trails.settings.w = 1.0;
    trails.uploaded = tick.0;
    trails.dirty = false;
}

fn bind_materials(
    trails: Res<Trails>, mut terrain: ResMut<Assets<TerrainMaterial>>, mut cover: ResMut<Assets<GroundCoverMaterial>>,
) {
    let terrain_ids: Vec<_> = terrain.iter().filter(|(_, material)| material.extension.trails != trails.settings
        || material.extension.trail_map.as_ref() != Some(&trails.image)).map(|(id, _)| id).collect();
    for id in terrain_ids {
        let mut material = terrain.get_mut(id).unwrap();
        material.extension.trails = trails.settings; material.extension.trail_map = Some(trails.image.clone());
    }
    let cover_ids: Vec<_> = cover.iter().filter(|(_, material)| material.extension.trails != trails.settings
        || material.extension.trail_map.as_ref() != Some(&trails.image)).map(|(id, _)| id).collect();
    for id in cover_ids {
        let mut material = cover.get_mut(id).unwrap();
        material.extension.trails = trails.settings; material.extension.trail_map = Some(trails.image.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_lane(seed: u64) -> Vec2 {
        for y in 8..WORLD_SIZE - 8 {
            for x in 8..WORLD_SIZE - 8 {
                if (0..5).all(|dx| (-1..=1).all(|dy| saladin_sim::is_passable(seed, x + dx, y + dy))) {
                    return Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                }
            }
        }
        panic!("the world needs an open walking lane");
    }

    #[test]
    fn foot_traffic_marks_distance_without_drawing_stationary_or_teleport_lines() {
        let seed = saladin_sim::compose_seed(11, 1);
        let start = open_lane(seed);
        let track = Track { position: start, remainder: 0.0, seen: 0 };
        let mut wear = vec![0; RESOLUTION * RESOLUTION];
        trace(&mut wear, track, start, seed, 1);
        trace(&mut wear, track, start + Vec2::X * 8.0, seed, 2);
        assert!(wear.iter().all(|v| *v == 0));
        trace(&mut wear, track, start + Vec2::X * 3.0, seed, 3);
        let marked: u32 = wear.iter().map(|v| *v as u32).sum();
        assert!(marked > 0);
        let mut subdivided = vec![0; RESOLUTION * RESOLUTION];
        let mut previous = track;
        for step in 1..=24 {
            previous = trace(&mut subdivided, previous, start + Vec2::X * (step as f32 / 8.0), seed, step);
        }
        let difference: u32 = wear.iter().zip(subdivided).map(|(a, b)| a.abs_diff(b) as u32).sum();
        assert!(difference <= marked / 100 + 1, "render sampling changed path density: {difference}/{marked}");
    }

    #[test]
    fn footpath_stamps_never_paint_impassable_ground() {
        let seed = saladin_sim::compose_seed(1, 0);
        let mut wear = vec![0; RESOLUTION * RESOLUTION];
        for y in 0..WORLD_SIZE {
            for x in 0..WORLD_SIZE {
                if !saladin_sim::is_passable(seed, x, y) {
                    stamp(&mut wear, Vec2::new(x as f32 + 0.5, y as f32 + 0.5), seed);
                }
            }
        }
        assert!(wear.iter().all(|v| *v == 0));
    }
}
