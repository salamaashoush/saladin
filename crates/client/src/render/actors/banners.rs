//! Cloth on a pole, moved by the same wind as the grass.

use std::collections::HashMap;

use bevy::asset::uuid_handle;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::figures::{Cast, Figure, seed};
use super::material::{
    ActorRow, FIGURE_MATERIAL, FLAG_BANNER, FLAG_CHOSEN, FLAG_CRUSADER, pack_colour,
};
use super::models::BLAZON;
use super::rig::Skeleton;
use super::scene::{ActorId, ActorScene, BannerDraw, FigureLook, Livery, Side, colour};
use super::view::Lens;
use super::shape::{Shape, Vertex, class, solid};

const CLOTH: Handle<Mesh> = uuid_handle!("0a7b9d11-6d53-4a5e-9a08-51c2f8c90a14");
/// The mesh is a tile tall; the row's `unit` says how tall it is drawn.
const FLY: f32 = 0.46;
const HOIST: f32 = 0.34;

#[derive(Component)]
pub struct Banner {
    row: u32,
    pub of: ActorId,
    /// By somebody in a company, rather than planted in the ground.
    pub carried: bool,
}

impl Banner {
    /// Height of the pole as it is drawn, and how long and how deep the cloth.
    pub fn size(&self, cast: &Cast) -> Option<(f32, Vec2)> {
        let row = cast.row(self.row)?;
        Some((row.unit, Vec2::new(FLY, HOIST) * row.unit * row.cloth))
    }
}

#[derive(Resource, Default)]
struct Banners(HashMap<(bool, ActorId), Entity>);

pub struct BannersPlugin;

impl Plugin for BannersPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<Assets<Mesh>>()
            .insert(&CLOTH, pole_and_cloth().to_mesh())
            .expect("a uuid handle always has a slot");
        app.init_resource::<Banners>().add_systems(Update, fly.after(super::ActorSystems::Draw));
    }
}

fn pole_and_cloth() -> Shape {
    let wood = Vec3::new(0.30, 0.19, 0.10);
    let mut out = solid::rod(Vec3::ZERO, Vec3::Y, 0.009, 6, wood, class::TIMBER);
    let tip = solid::turned(&[(0.0, 0.0), (0.016, 0.01), (0.0, 0.06)], 5, Vec3::new(0.62, 0.46, 0.14), class::METAL);
    out.append(&tip.transformed(Transform::from_translation(Vec3::Y)));
    const COLUMNS: u32 = 14;
    const ROWS: u32 = 5;
    for face in [1.0f32, -1.0] {
        let base = out.vertices.len() as u32;
        for row in 0..=ROWS {
            for column in 0..=COLUMNS {
                let (u, v) = (column as f32 / COLUMNS as f32, row as f32 / ROWS as f32);
                out.vertices.push(Vertex {
                    position: Vec3::new(0.009 + u * FLY, 0.985 - v * HOIST, 0.0),
                    normal: Vec3::Z * face,
                    color: Vec3::splat(0.42),
                    livery: 1.0,
                    class: BLAZON,
                    detail: Vec3::new((u * 2.0 - 1.0) * FLY / HOIST * 1.25, 1.25 - v * 2.5, 0.0),
                    ..default()
                });
            }
        }
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let a = base + row * (COLUMNS + 1) + column;
                let (b, c, d) = (a + 1, a + COLUMNS + 1, a + COLUMNS + 2);
                let quad = if face > 0.0 { [a, c, b, b, c, d] } else { [a, b, c, b, d, c] };
                out.indices.extend(quad);
            }
        }
    }
    out
}

/// A banner is never smaller on the screen than this, in lines of a picture
/// 1080 high: a little more from close by, where men are read one by one.
fn least(pixels: f32) -> f32 {
    58.0 + 24.0 * (pixels / 58.0).min(1.0)
}

/// How tall to draw a pole of a given height, and how much larger the cloth.
fn grown(height: f32, pixels: f32) -> (f32, f32) {
    let more = (least(pixels) / pixels.max(1.0)).max(1.0);
    (height * more, 1.0 + 0.5 * (1.0 - 1.0 / more))
}

/// Whether a pole of so many pixels has to be drawn larger than it is.
pub fn strained(pixels: f32) -> bool {
    pixels < least(pixels)
}

fn row(livery: Livery, id: ActorId, height: f32, cloth: f32, chosen: bool) -> ActorRow {
    ActorRow {
        colour: pack_colour(colour(livery.colour)),
        flags: FLAG_BANNER | if chosen { FLAG_CHOSEN } else { 0 } | if livery.side == Side::Crusader { FLAG_CRUSADER } else { 0 },
        unit: height,
        seed: seed(id, 21),
        health: 1.0,
        cloth,
        ..default()
    }
}

fn fly(
    mut commands: Commands,
    scene: Res<ActorScene>,
    lens: Lens,
    mut cast: ResMut<Cast>,
    mut banners: ResMut<Banners>,
    figures: Query<(&Figure, &Transform), Without<Banner>>,
    mut flying: Query<(&Banner, &mut Transform), Without<Figure>>,
) {
    let mut wanted: HashMap<(bool, ActorId), (BannerDraw, bool)> = HashMap::new();
    for banner in &scene.banners {
        wanted.insert((false, banner.id), (*banner, false));
    }
    for (figure, place) in &figures {
        let draw = figure.draw;
        if !draw.standard || figure.dead() {
            continue;
        }
        // His own banner is part of him.
        let bearer = draw.look == FigureLook::Bearer;
        if bearer && !figure.sign {
            continue;
        }
        let mounted = figure.motion.skeleton() == Skeleton::Mounted;
        let behind = match () {
            () if bearer => Vec3::new(-0.24, 0.0, 0.15),
            () if mounted => Vec3::new(0.10, 0.55, -0.16),
            () => Vec3::new(0.10, 0.05, -0.12),
        } * figure.unit;
        let height = figure.pole();
        let at = place.transform_point(behind);
        wanted.insert((true, draw.id), (BannerDraw { id: draw.id, livery: draw.livery, at, height }, draw.selected));
    }
    banners.0.retain(|key, entity| {
        if wanted.contains_key(key) {
            return true;
        }
        if let Ok((banner, _)) = flying.get(*entity) {
            cast.give_back(banner.row);
        }
        commands.entity(*entity).despawn();
        false
    });
    let eye = lens.eye();
    for (key, (draw, chosen)) in wanted {
        let (height, cloth) = grown(draw.height, eye.map_or(f32::MAX, |eye| eye.lines_of_1080(draw.at, draw.height)));
        let wanted = row(draw.livery, draw.id, height, cloth, chosen);
        if let Some(entity) = banners.0.get(&key) {
            let Ok((banner, mut transform)) = flying.get_mut(*entity) else { continue };
            transform.set_if_neq(Transform::from_translation(draw.at));
            cast.set(banner.row, wanted);
            continue;
        }
        let Some(index) = cast.take(wanted) else { continue };
        let entity = commands
            .spawn((
                Banner { row: index, of: draw.id, carried: key.0 },
                Mesh3d(CLOTH),
                MeshMaterial3d(FIGURE_MATERIAL),
                MeshTag::new(index),
                NoFrustumCulling,
                // Seen from afar it is a sign, not a thing, and its shadow would
                // lie across the whole company.
                NotShadowCaster,
                Transform::from_translation(draw.at),
            ))
            .id();
        banners.0.insert(key, entity);
    }
}
