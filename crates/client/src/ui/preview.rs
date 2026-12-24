//! Seed-based terrain cartography shared by setup previews and the match map.

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use saladin_sim::{Fx, WORLD_SIZE, WaterClass, biome_def, sample_terrain, start_point, surface_height, seed_bias, water_class};

pub const PREVIEW_PX: u32 = 384;

/// seed → generated preview image (tiny RGBA, fine to keep for a session).
#[derive(Resource, Default)]
pub struct PreviewCache(pub HashMap<u64, Handle<Image>>);

pub fn preview_handle(
    cache: &mut PreviewCache,
    images: &mut Assets<Image>,
    seed: u64,
) -> Handle<Image> {
    if let Some(h) = cache.0.get(&seed) {
        return h.clone();
    }
    let h = images.add(terrain_map(seed, PREVIEW_PX, true));
    cache.0.insert(seed, h.clone());
    h
}

pub fn terrain_map(seed: u64, resolution: u32, show_starts: bool) -> Image {
    let px = resolution as usize;
    let mut data = vec![0u8; px * px * 4];
    let mut heights = vec![0.0; px * px];
    let mut land = vec![false; px * px];
    let step = Fx::from_num(WORLD_SIZE) / Fx::from_num(resolution);
    let half = step / Fx::from_num(2);
    let gain = seed_bias(seed).elev_gain;
    for py in 0..px {
        for pxx in 0..px {
            let s = sample_terrain(seed, Fx::from_num(pxx) * step + half, Fx::from_num(py) * step + half);
            let c = biome_def(s.biome).color;
            let i = (py * px + pxx) * 4;
            heights[py * px + pxx] = surface_height(s.height, gain).to_num::<f32>();
            land[py * px + pxx] = water_class(s.biome) == WaterClass::None;
            data[i] = (c >> 16) as u8;
            data[i + 1] = (c >> 8) as u8;
            data[i + 2] = c as u8;
            data[i + 3] = 255;
        }
    }
    let light = Vec3::new(-0.5, 1.0, -0.35).normalize();
    for y in 0..px {
        for x in 0..px {
            if !land[y * px + x] { continue; }
            let dx = heights[y * px + x.saturating_sub(1)] - heights[y * px + (x + 1).min(px - 1)];
            let dz = heights[y.saturating_sub(1) * px + x] - heights[(y + 1).min(px - 1) * px + x];
            let normal = Vec3::new(dx, 2.0 * step.to_num::<f32>(), dz).normalize();
            let shade = 0.68 + 0.38 * normal.dot(light).clamp(0.0, 1.0);
            for channel in &mut data[(y * px + x) * 4..(y * px + x) * 4 + 3] {
                *channel = (*channel as f32 * shade).clamp(0.0, 255.0) as u8;
            }
        }
    }
    // gold start markers (all 8 slots)
    for slot in 0..if show_starts { 8 } else { 0 } {
        let p = start_point(seed, slot);
        let mx = (p.x.to_num::<i32>() * px as i32 / WORLD_SIZE).clamp(1, px as i32 - 2);
        let my = (p.y.to_num::<i32>() * px as i32 / WORLD_SIZE).clamp(1, px as i32 - 2);
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let i = (((my + dy) as usize) * px + (mx + dx) as usize) * 4;
                data[i] = 255;
                data[i + 1] = 209;
                data[i + 2] = 74;
            }
        }
    }
    Image::new(
        Extent3d { width: resolution, height: resolution, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    )
}

/// UI node: framed preview image.
pub fn preview_node(p: &mut ChildSpawnerCommands, handle: Handle<Image>, size: f32) {
    p.spawn((
        Node {
            width: Val::Px(size),
            height: Val::Px(size),
            max_width: Val::Percent(100.0),
            flex_shrink: 0.0,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(super::theme::PANEL_BORDER),
        ImageNode::new(handle),
    ));
}
