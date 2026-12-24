//! A fixed set of point lights lent to whatever burns nearest the view.

use bevy::prelude::*;

use super::emit::Hearths;
use crate::render::core::frame::Frame;
use crate::render::core::quality::ActiveQuality;

const MOST: usize = 24;
/// Fires closer together than this share one light.
const MERGE: f32 = 1.6;

#[derive(Component)]
struct FireLight(usize);

pub struct FireLightsPlugin;

impl Plugin for FireLightsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, light_pool).add_systems(Update, lend.after(super::emit::keep_burning));
    }
}

fn light_pool(mut commands: Commands) {
    for i in 0..MOST {
        commands.spawn((
            FireLight(i),
            PointLight {
                color: Color::srgb(1.0, 0.56, 0.22),
                intensity: 0.0,
                range: 9.0,
                radius: 0.15,
                shadow_maps_enabled: false,
                ..default()
            },
            Visibility::Hidden,
        ));
    }
}

fn lend(
    hearths: Res<Hearths>,
    frame: Res<Frame>,
    quality: Res<ActiveQuality>,
    mut lights: Query<(&FireLight, &mut PointLight, &mut Transform, &mut Visibility)>,
) {
    let focus = frame.focus.truncate();
    let mut fires: Vec<(Vec3, f32)> = Vec::new();
    for &(at, heat) in &hearths.0 {
        match fires.iter_mut().find(|f| f.0.distance(at) < MERGE) {
            Some(near) => near.1 = (near.1 + heat * 0.4).min(2.5),
            None => fires.push((at, heat)),
        }
    }
    let far = |at: Vec3| at.distance_squared(focus);
    fires.sort_by(|a, b| far(a.0).total_cmp(&far(b.0)));
    fires.truncate(quality.settings.fire_lights as usize);
    for (slot, mut light, mut transform, mut visibility) in &mut lights {
        let Some(&(at, heat)) = fires.get(slot.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let t = frame.time.x + at.x * 3.1 + at.z * 1.7;
        let flicker = 0.82 + 0.10 * (t * 9.7).sin() + 0.08 * (t * 23.0 + (t * 5.1).sin() * 2.0).sin();
        light.intensity = 95_000.0 * heat * flicker;
        transform.translation = at + Vec3::Y * 0.35;
        visibility.set_if_neq(Visibility::Inherited);
    }
}
