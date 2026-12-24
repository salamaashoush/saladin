use bevy::camera::CameraUpdateSystems;
use bevy::light::{CascadeShadowConfig, SimulationLightSystems};
use bevy::prelude::*;

use super::light_rig::SunLight;
use saladin_bridge::Screen;
use crate::camera::GameCamera;
use crate::render::core::quality::ActiveQuality;
use crate::render::core::world_maps::{Relief, WorldMaps};

/// Tallest thing that stands on the ground and must receive shadows itself.
const HEADROOM: f32 = 9.0;
/// Adjacent slices share this much depth to cross-fade.
const OVERLAP: f32 = 0.12;
/// Bounds move in steps this large, so ordinary panning never resizes a texel.
const STEP: f32 = 1.06;
/// A ray at or above the horizon has no ground to end on.
const HORIZON: f32 = 600.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthRange {
    pub near: f32,
    pub far: f32,
}

pub struct CascadePlugin;

impl Plugin for CascadePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            fit_cascades
                .after(CameraUpdateSystems)
                .before(SimulationLightSystems::UpdateDirectionalLightCascades)
                .run_if(in_state(Screen::Playing)),
        );
    }
}

/// View-space depth of everything a camera can see between two heights.
fn depth_between(view: &Transform, tan: Vec2, low: f32, high: f32) -> (DepthRange, Vec2, Vec2) {
    let mut range = DepthRange { near: f32::MAX, far: 0.0 };
    let mut min = Vec2::MAX;
    let mut max = Vec2::MIN;
    for corner in [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, 1.0), Vec2::ONE] {
        // Depth along the view axis equals the ray parameter because z is -1.
        let ray = view.rotation * Vec3::new(corner.x * tan.x, corner.y * tan.y, -1.0);
        for plane in [low, high] {
            let depth = if ray.y < -1e-4 { ((plane - view.translation.y) / ray.y).min(HORIZON) } else { HORIZON };
            let depth = depth.max(0.0);
            range.near = range.near.min(depth);
            range.far = range.far.max(depth);
            let hit = view.translation + ray * depth;
            min = min.min(hit.xz());
            max = max.max(hit.xz());
        }
    }
    (range, min, max)
}

/// Depth slice that holds the visible ground and what stands on it. The first
/// pass finds where the view lands, the second uses only that area's relief.
pub fn visible_depth(view: &Transform, tan: Vec2, relief: &Relief) -> DepthRange {
    let (low, high) = relief.bounds(Vec2::splat(f32::MIN), Vec2::splat(f32::MAX));
    let (_, min, max) = depth_between(view, tan, low, high);
    let (low, high) = relief.bounds(min, max);
    depth_between(view, tan, low, high + HEADROOM).0
}

/// Keeps the current bounds while they hold the wanted range without wasting
/// much of the map on empty depth.
pub fn settle(current: Option<DepthRange>, wanted: DepthRange) -> DepthRange {
    if let Some(current) = current
        && current.near <= wanted.near
        && current.far >= wanted.far
        && current.near * STEP.powi(3) >= wanted.near
        && current.far <= wanted.far * STEP.powi(3)
    {
        return current;
    }
    let steps = |v: f32| v.max(0.1).ln() / STEP.ln();
    DepthRange { near: STEP.powf(steps(wanted.near).floor()), far: STEP.powf(steps(wanted.far).ceil()) }
}

/// Equal depth ratios give every slice the same texels per screen pixel.
pub fn slices(range: DepthRange, count: usize) -> CascadeShadowConfig {
    let ratio = range.far / range.near;
    CascadeShadowConfig {
        bounds: (1..=count).map(|i| range.near * ratio.powf(i as f32 / count as f32)).collect(),
        overlap_proportion: OVERLAP,
        minimum_distance: range.near,
    }
}

fn fit_cascades(
    quality: Res<ActiveQuality>,
    maps: Res<WorldMaps>,
    cameras: Query<(&Transform, &Projection), With<GameCamera>>,
    mut suns: Query<&mut CascadeShadowConfig, With<SunLight>>,
    mut current: Local<Option<DepthRange>>,
) {
    let (Ok((view, Projection::Perspective(lens))), Ok(mut config)) = (cameras.single(), suns.single_mut()) else {
        return;
    };
    let tan = (lens.fov * 0.5).tan();
    let tan = Vec2::new(tan * lens.aspect_ratio, tan);
    let unbaked = Relief::flat(-6.0, 24.0);
    let relief = maps.facts().map_or(&unbaked, |facts| &facts.relief);
    let settled = settle(*current, visible_depth(view, tan, relief));
    *current = Some(settled);
    let fitted = slices(settled, quality.settings.shadows.cascades);
    if config.bounds != fitted.bounds || config.minimum_distance != fitted.minimum_distance {
        *config = fitted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::CameraState;

    fn view(view_size: f32, yaw: f32) -> (Transform, Vec2) {
        let state = CameraState { view_size, yaw, ..default() };
        let transform = Transform::from_translation(state.center + state.rig_offset()).looking_at(state.center, Vec3::Y);
        let tan = 20f32.to_radians().tan();
        (transform, Vec2::new(tan * 16.0 / 9.0, tan))
    }

    #[test]
    fn every_visible_surface_point_lands_inside_the_slices() {
        let relief = Relief::flat(-1.0, 12.0);
        for view_size in [4.0, 10.0, 18.0, 45.0, 85.0] {
            for yaw in 0..4 {
                let (camera, tan) = view(view_size, yaw as f32 * std::f32::consts::FRAC_PI_2);
                let range = settle(None, visible_depth(&camera, tan, &relief));
                for ix in -4..=4 {
                    for iy in -4..=4 {
                        for height in [-1.0, 3.0, 12.0, 12.0 + HEADROOM] {
                            let ray = camera.rotation
                                * Vec3::new(ix as f32 / 4.0 * tan.x, iy as f32 / 4.0 * tan.y, -1.0);
                            let depth = (height - camera.translation.y) / ray.y;
                            if depth <= 0.0 { continue; }
                            assert!(range.near <= depth && depth <= range.far,
                                "view {view_size}: {height} high at depth {depth} is outside {range:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn slices_hug_the_ground_instead_of_starting_at_the_lens() {
        let relief = Relief::flat(-1.0, 3.0);
        for (view_size, least) in [(18.0, 0.32), (85.0, 0.48)] {
            let (camera, tan) = view(view_size, 0.0);
            let range = settle(None, visible_depth(&camera, tan, &relief));
            assert!(range.near / range.far > least, "view {view_size}: {range:?}");
            assert!(range.far < view_size * 4.6, "view {view_size}: {range:?}");
        }
    }

    #[test]
    fn local_relief_ignores_a_mountain_the_camera_cannot_see() {
        let (camera, tan) = view(18.0, 0.0);
        let level = Relief::flat(0.0, 2.0);
        let near = visible_depth(&camera, tan, &level);
        let bounds = level.bounds(Vec2::splat(180.0), Vec2::splat(200.0));
        assert_eq!(bounds, (0.0, 2.0));
        assert!(near.near > 24.0);
    }

    #[test]
    fn slices_are_contiguous_and_share_one_depth_ratio() {
        for count in 1..=3 {
            let config = slices(DepthRange { near: 40.0, far: 90.0 }, count);
            assert_eq!(config.bounds.len(), count);
            assert_eq!(config.minimum_distance, 40.0);
            assert!((config.bounds[count - 1] - 90.0).abs() < 1e-3);
            let mut previous = 40.0;
            for bound in &config.bounds {
                assert!((bound / previous - (90.0f32 / 40.0).powf(1.0 / count as f32)).abs() < 1e-4);
                previous = *bound;
            }
        }
    }

    #[test]
    fn small_changes_keep_the_same_bounds_and_large_ones_do_not() {
        let start = settle(None, DepthRange { near: 40.0, far: 70.0 });
        for drift in [0.97, 0.99, 1.0, 1.01, 1.03] {
            let wanted = DepthRange { near: 40.0 * drift, far: 70.0 * drift };
            let next = settle(Some(start), wanted);
            assert!(next.near <= wanted.near && next.far >= wanted.far);
        }
        assert_eq!(settle(Some(start), DepthRange { near: 40.5, far: 69.0 }), start);
        let zoomed = settle(Some(start), DepthRange { near: 90.0, far: 160.0 });
        assert!(zoomed.near > 80.0 && zoomed.far >= 160.0);
    }
}
