//! Drawing a part of the picture again so that it fills the whole of it. The
//! eye stays where it was and so does the detail of every model: what is seen
//! is the same picture, with many more pixels to it.

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::SubCameraView;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::{Frame, Look, NotFilmed, Sitting, Sittings, shoot};
use crate::camera::GameCamera;

/// Frames before a picture is taken, for what gathers over time to gather.
const SETTLE: u32 = 14;
/// Nearer than this shows nothing but the grain of the textures.
const NEAREST: f32 = 24.0;
/// Air round what was pointed at.
const ROOM: f32 = 1.5;
/// A part that is most of the picture gains nothing.
const MOST: f32 = 0.8;
/// Parts of a pixel the cut is laid to.
const FINE: f32 = 64.0;
const COVER: i32 = 290;

/// The window that shows all of `round`, in the shape of the picture, or
/// nothing if the picture itself is as near.
pub fn window(round: Rect, picture: Vec2) -> Option<Rect> {
    let whole = Rect::from_corners(Vec2::ZERO, picture);
    let seen = round.intersect(whole);
    if round.is_empty() && !whole.contains(round.center()) || !round.is_empty() && seen.is_empty() {
        return None;
    }
    let seen = if round.is_empty() { round } else { seen };
    let share = (seen.size() * ROOM / picture).max_element().max(1.0 / NEAREST);
    if share > MOST {
        return None;
    }
    let half = picture * share * 0.5;
    let centre = seen.center().clamp(half, picture - half);
    Some(Rect::from_center_half_size(centre, half))
}

/// What the camera does while it looks at a part.
#[derive(Resource)]
pub struct Near {
    sitting: u64,
    view: SubCameraView,
    pose: Transform,
    before: Transform,
    frames: u32,
    cover: Entity,
    raised: Vec<Entity>,
}

/// Every part in turn, each of them whole, and then what became of them. The
/// player goes on seeing `shown` meanwhile.
pub fn close_ups(
    world: &mut World,
    shown: Frame,
    pose: Transform,
    parts: Vec<Rect>,
    then: impl FnOnce(&mut World, Vec<Option<Frame>>) + Send + Sync + 'static,
) {
    next(world, shown, pose, parts.into_iter(), Vec::new(), Box::new(then));
}

type Done = Box<dyn FnOnce(&mut World, Vec<Option<Frame>>) + Send + Sync>;

fn next(world: &mut World, shown: Frame, pose: Transform, mut parts: std::vec::IntoIter<Rect>, mut got: Vec<Option<Frame>>, then: Done) {
    let Some(part) = parts.next() else { return then(world, got) };
    let asked = Closer { part, shown: shown.clone(), pose };
    shoot(world, &[Look::Bare], Some(asked), move |world, mut shots| {
        got.push(shots.pop().map(|(_, frame)| frame));
        next(world, shown, pose, parts, got, then);
    });
}

pub struct Closer {
    part: Rect,
    shown: Frame,
    pose: Transform,
}

/// Goes near for the sitting whose turn it is, and comes back after it.
pub(super) fn go(world: &mut World) {
    let turn = world.resource::<Sittings>().waiting.front().filter(|sitting| sitting.closer.is_some()).map(|sitting| sitting.number);
    if let Some(near) = world.get_resource::<Near>() {
        if Some(near.sitting) == turn {
            world.resource_mut::<Near>().frames += 1;
            return;
        }
        come_back(world);
    }
    if let Some(number) = turn {
        come_near(world, number);
    }
}

pub(super) fn settled(near: Option<&Near>, sitting: &Sitting) -> bool {
    sitting.closer.is_none() || near.is_some_and(|near| near.sitting == sitting.number && near.frames >= SETTLE)
}

fn come_near(world: &mut World, number: u64) {
    let sittings = world.resource::<Sittings>();
    let Some(closer) = sittings.waiting.front().and_then(|sitting| sitting.closer.as_ref()) else { return };
    let (shown, part, pose) = (closer.shown.clone(), closer.part, closer.pose);
    let Ok((before, mut temporal)) =
        world.query_filtered::<(&Transform, Option<&mut TemporalAntiAliasing>), With<GameCamera>>().single_mut(world)
    else {
        return;
    };
    if let Some(temporal) = &mut temporal {
        temporal.reset = true;
    }
    let before = *before;
    let fine = |v: Vec2| (v * FINE).round().as_uvec2();
    let view = SubCameraView { full_size: fine(shown.size.as_vec2()), offset: part.min * FINE, size: fine(part.size()) };
    let size = Extent3d { width: shown.size.x, height: shown.size.y, depth_or_array_layers: 1 };
    let picture =
        Image::new(size, TextureDimension::D2, shown.pixels.to_vec(), TextureFormat::Rgba8UnormSrgb, bevy::asset::RenderAssetUsages::RENDER_WORLD);
    let picture = world.resource_mut::<Assets<Image>>().add(picture);
    let raised: Vec<Entity> = world.query_filtered::<Entity, (With<NotFilmed>, With<Node>, Without<GlobalZIndex>)>().iter(world).collect();
    for own in &raised {
        world.entity_mut(*own).insert(GlobalZIndex(COVER + 1));
    }
    let cover = world
        .spawn((
            Name::new("shown while the camera looks closer"),
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
            ImageNode::new(picture),
            GlobalZIndex(COVER),
            Pickable::IGNORE,
        ))
        .id();
    world.insert_resource(Near { sitting: number, view, pose, before, frames: 0, cover, raised });
}

fn come_back(world: &mut World) {
    let Some(near) = world.remove_resource::<Near>() else { return };
    world.despawn(near.cover);
    for own in near.raised {
        if let Ok(mut own) = world.get_entity_mut(own) {
            own.remove::<GlobalZIndex>();
        }
    }
    let mut cameras = world.query_filtered::<(&mut Camera, &mut Transform, Option<&mut TemporalAntiAliasing>), With<GameCamera>>();
    if let Ok((mut camera, mut place, temporal)) = cameras.single_mut(world) {
        camera.sub_camera_view = None;
        *place = near.before;
        if let Some(mut temporal) = temporal {
            temporal.reset = true;
        }
    }
}

type Eye<'w, 's> = Query<'w, 's, (&'static mut Camera, &'static mut Transform, &'static Projection), With<GameCamera>>;

/// The renderer sees the part.
pub(super) fn narrow(mut near: ResMut<Near>, mut eye: Eye) {
    let Ok((mut camera, mut place, lens)) = eye.single_mut() else { return };
    near.before = *place;
    *place = near.pose;
    camera.sub_camera_view = Some(near.view);
    camera.computed.clip_from_view = lens.get_clip_from_view_for_sub(&near.view);
}

/// The player goes on pointing at the whole.
pub(super) fn widen(near: Res<Near>, mut eye: Eye) {
    let Ok((mut camera, mut place, lens)) = eye.single_mut() else { return };
    *place = near.before;
    camera.computed.clip_from_view = lens.get_clip_from_view();
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Vec2 = Vec2::new(1600.0, 900.0);

    #[test]
    fn a_small_thing_fills_the_window_and_the_window_keeps_its_shape() {
        let round = Rect::new(700.0, 640.0, 760.0, 680.0);
        let part = window(round, PICTURE).unwrap();
        assert!(part.contains(round.min) && part.contains(round.max));
        assert!((part.width() / part.height() - 16.0 / 9.0).abs() < 1e-3);
        assert!(round.height() / part.height() > 0.6);
    }

    #[test]
    fn at_the_edge_it_stays_in_the_picture() {
        let part = window(Rect::new(1580.0, -20.0, 1640.0, 30.0), PICTURE).unwrap();
        assert!(part.max.x <= 1600.01 && part.min.y >= -0.01, "{part:?}");
        assert!(window(Rect::new(1700.0, 10.0, 1750.0, 60.0), PICTURE).is_none());
    }

    #[test]
    fn a_point_is_looked_at_and_the_whole_is_not_taken_twice() {
        assert_eq!(window(Rect { min: Vec2::splat(400.0), max: Vec2::splat(400.0) }, PICTURE).unwrap().center(), Vec2::splat(400.0));
        assert!(window(Rect::from_corners(Vec2::ZERO, PICTURE), PICTURE).is_none());
    }
}
