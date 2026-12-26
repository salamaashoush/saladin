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

/// Room left between it and a panel it steps out from under.
const GAP: f32 = 4.0;

/// Moves something clear of the panels that would cover it, up or down, by no
/// more than twice its height. What lies deeper under one is meant to be hidden.
fn step_clear(mark: Rect, panels: &[Rect]) -> f32 {
    let tall = mark.height();
    let covered = |by: f32| {
        let there = Rect { min: mark.min + Vec2::Y * by, max: mark.max + Vec2::Y * by };
        panels.iter().any(|p| !p.intersect(there).is_empty())
    };
    if !covered(0.0) {
        return 0.0;
    }
    let edges = panels.iter().flat_map(|p| [p.max.y + GAP - mark.min.y, p.min.y - GAP - mark.max.y]);
    let near = edges.filter(|by| by.abs() <= tall * 2.0 && !covered(*by));
    near.min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0)
}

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
    panels: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility, &Pickable), Without<Over>>,
    mut all: Query<Hanging>,
) {
    let (Some(field), Ok((camera, pose))) = (field, camera.single()) else { return };
    let pose = GlobalTransform::from(*pose);
    let Some(view) = camera.logical_viewport_size() else { return };
    let away = pose.forward().xz().normalize_or_zero();
    if all.is_empty() {
        return;
    }
    let panels: Vec<Rect> = panels
        .iter()
        .filter(|(node, _, seen, hand)| seen.get() && hand.should_block_lower && node.size().min_element() > 0.0)
        .map(|(node, at, ..)| {
            let turned = node.inverse_scale_factor();
            Rect::from_center_size(at.translation * turned, node.size() * turned)
        })
        .collect();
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
        let corner = corner + Vec2::Y * step_clear(Rect::from_corners(corner, corner + size), &panels);
        let wanted = UiTransform::from_translation(Val2::px(corner.x.round(), corner.y.round()));
        if *moved != wanted {
            *moved = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_steps_out_from_under_a_small_panel_and_stays_under_a_large_one() {
        let mark = Rect::new(100.0, 100.0, 200.0, 120.0);
        assert_eq!(step_clear(mark, &[Rect::new(300.0, 90.0, 400.0, 130.0)]), 0.0);
        let notice = Rect::new(150.0, 90.0, 400.0, 110.0);
        assert_eq!(step_clear(mark, &[notice]), 110.0 + GAP - 100.0);
        // Not out of one and under the next.
        let below = Rect::new(150.0, 112.0, 400.0, 135.0);
        assert_eq!(step_clear(mark, &[notice, below]), 90.0 - GAP - 120.0);
        assert_eq!(step_clear(mark, &[Rect::new(0.0, 0.0, 600.0, 600.0)]), 0.0);
    }
}
