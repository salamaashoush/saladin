//! Carries what the interface hangs over the field to where the camera sees that
//! place.

use crate::camera::GameCamera;
use crate::terrain::{HeightField, height_at};
use bevy::prelude::*;
use saladin_bridge::Over;

/// Above the heads of men, and of those on a wall.
const LIFT: f32 = 2.2;
/// Seconds in which half the way to a new place is gone.
const DRIFT: f32 = 0.25;

/// Where it hangs now, on its way to where it belongs.
#[derive(Component)]
pub struct Hung(Vec3);

type Hanging = (Entity, &'static Over, &'static ComputedNode, Option<&'static mut Hung>, &'static mut UiTransform, &'static mut Visibility);

pub fn hang(
    mut commands: Commands,
    time: Res<Time>,
    scale: Res<UiScale>,
    field: Option<Res<HeightField>>,
    camera: Query<(&Camera, &Transform), With<GameCamera>>,
    mut all: Query<Hanging>,
) {
    let (Some(field), Ok((camera, pose))) = (field, camera.single()) else { return };
    let pose = GlobalTransform::from(*pose);
    let Some(view) = camera.logical_viewport_size() else { return };
    let away = pose.forward().xz().normalize_or_zero();
    for (e, over, node, hung, mut moved, mut shown) in &mut all {
        // Beyond them, as the camera looks, is above them on the screen.
        let wanted = over.at.extend(over.around);
        let at = match hung {
            Some(mut hung) => {
                let next = wanted.lerp(hung.0, 0.5_f32.powf(time.delta_secs() / DRIFT));
                hung.0 = next;
                next
            }
            None => {
                commands.entity(e).insert(Hung(wanted));
                wanted
            }
        };
        let at = at.xy() + away * at.z;
        let head = Vec3::new(at.x, height_at(&field, at.x, at.y) + LIFT, at.y);
        let place = camera.world_to_viewport(&pose, head).ok().filter(|p| Rect::from_corners(Vec2::ZERO, view).contains(*p));
        // Before its first layout nobody knows how wide it is.
        let place = place.filter(|_| node.size().x > 0.);
        shown.set_if_neq(if place.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        let Some(place) = place else { continue };
        let size = node.size() * node.inverse_scale_factor();
        let corner = place / scale.0 - Vec2::new(size.x / 2., size.y);
        let wanted = UiTransform::from_translation(Val2::px(corner.x.round(), corner.y.round()));
        if *moved != wanted {
            *moved = wanted;
        }
    }
}
