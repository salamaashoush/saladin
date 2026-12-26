//! Perspective RTS camera with terrain picking and cursor-anchored dolly zoom.

use crate::terrain::{HeightField, height_at};
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::anti_alias::taa::TemporalAntiAliasing;
use saladin_bridge::{CameraView, LocalPlayer, Mode};
use saladin_interface::keys::Binding;
use saladin_interface::state::Preferences;
use saladin_protocol::{Building, Owner};
use saladin_sim::{BuildingKind, WORLD_SIZE};

use crate::control::{build, keys::Kept, pointer::Pointer};
use crate::render::actors::scene::ActorScene;
use crate::render::core::sim_source::flat;

#[derive(Component)]
pub struct GameCamera;

pub const CAMERA_FOV: f32 = 40.0 * std::f32::consts::PI / 180.0;
const CAMERA_FAR: f32 = 6000.0;
/// Half the height of the picture at the nearest and the farthest: a man fills a
/// good part of the one, a whole realm lies in the other.
pub const FARTHEST: f32 = 85.0;
const OPENING: f32 = 14.0;
/// How much of the view one notch of the wheel leaves.
const NOTCH: f32 = 0.86;
/// Nearer than this the camera sinks toward the eyes of those on the ground.
const LOW_VIEW: f32 = 10.0;
/// Room the camera keeps to a wall, and to the ground.
const CLEARANCE: f32 = 0.3;

pub fn nearest_view() -> f32 {
    crate::render::actors::catalogue::man() * 2.0
}
/// The title scene is lit for this; a match sets its own from the light rig.
pub const TITLE_EXPOSURE: f32 = 9.8;

/// `view_size` is half the vertical span on the plane through the focus,
/// perpendicular to the viewing direction. Dolly distance preserves that scale.
#[derive(Resource)]
pub struct CameraState {
    pub center: Vec3,
    pub target_center: Vec3,
    pub view_size: f32,
    pub target_view: f32,
    /// Accumulating yaw in radians; Q/E step it by 90° and the rig glides.
    pub yaw: f32,
    pub target_yaw: f32,
    pub framed: bool,
    pub zoom_anchor: Option<(Vec2, Vec3)>,
    /// How far the rig stands steeper than it would, to see over what is before it.
    pub steeper: f32,
    /// While the inspector looks about, the rig stands at any height and slope.
    pub free: Option<Free>,
}

/// A rig that is not bound to the ground: its slope, and where the player had
/// the camera, for it to go back to.
#[derive(Clone, Copy, Debug)]
pub struct Free {
    /// Radians above the level; under it the camera looks up.
    pub pitch: f32,
    pub target_pitch: f32,
    pub home: (Vec3, f32, f32),
}

/// As near to straight down as still has a way up in the picture.
pub const STEEPEST: f32 = 1.569;

impl Default for CameraState {
    fn default() -> Self {
        let c = WORLD_SIZE as f32 / 2.0;
        CameraState {
            center: Vec3::new(c, 0.0, c),
            target_center: Vec3::new(c, 0.0, c),
            view_size: OPENING,
            target_view: OPENING,
            yaw: 0.0,
            target_yaw: 0.0,
            framed: false,
            zoom_anchor: None,
            steeper: 0.0,
            free: None,
        }
    }
}

impl CameraState {
    /// Jump both live and target (teardown reset, initial framing).
    pub fn snap_center(&mut self, c: Vec3) {
        self.center = c;
        self.target_center = c;
        self.zoom_anchor = None;
    }

    /// Glide to a place on the ground.
    pub fn look(&mut self, at: Vec3) {
        self.target_center = clamp_center(at, self.target_view);
        self.zoom_anchor = None;
    }

    pub fn rig_offset(&self) -> Vec3 {
        arm(self.view_size, self.yaw, self.pitch())
    }

    pub fn pitch(&self) -> f32 {
        self.free.map_or_else(|| slope(self.view_size) + self.steeper, |free| free.pitch)
    }

    /// Lets go of the ground, from where the camera stands now.
    pub fn set_free(&mut self) {
        if self.free.is_none() {
            let pitch = self.pitch();
            self.free = Some(Free { pitch, target_pitch: pitch, home: (self.target_center, self.target_view, self.target_yaw) });
        }
    }

    /// Back over the ground it was taken from.
    pub fn set_down(&mut self) {
        let Some(free) = self.free.take() else { return };
        self.steeper = free.pitch - slope(self.view_size);
        (self.target_center, self.target_view, self.target_yaw) = free.home;
        self.zoom_anchor = None;
    }

    /// Which way the camera looks from, as a turn of the whole picture.
    pub fn facing(&self) -> Quat {
        Transform::IDENTITY.looking_to(-self.rig_offset(), Vec3::Y).rotation
    }

    /// Goes round a place that stays where it is in the picture.
    pub fn turn_about(&mut self, pivot: Vec3, yaw: f32, pitch: f32) {
        let was = self.facing();
        let Some(free) = &mut self.free else { return };
        free.pitch = pitch.clamp(-STEEPEST, STEEPEST);
        free.target_pitch = free.pitch;
        self.yaw = yaw;
        let turned = self.facing() * was.inverse();
        self.center = pivot + turned * (self.center - pivot);
        self.stay();
    }

    /// Ends every glide where it is.
    pub fn stay(&mut self) {
        (self.target_center, self.target_view, self.target_yaw) = (self.center, self.view_size, self.yaw);
        self.zoom_anchor = None;
    }

    /// Camera-forward projected on the ground (pan basis), from yaw.
    pub fn forward_h(&self) -> Vec2 {
        let o = self.rig_offset();
        -Vec2::new(o.x, o.z).normalize()
    }
}

/// How steeply the rig looks down on the ground at this view.
pub fn slope(view_size: f32) -> f32 {
    let high = ((view_size - LOW_VIEW) / (FARTHEST - LOW_VIEW)).clamp(0.0, 1.0);
    let low = ((LOW_VIEW - view_size) / (LOW_VIEW - nearest_view())).clamp(0.0, 1.0);
    (48.0 + high * 12.0 - low * 22.0).to_radians()
}

fn rig_offset(view_size: f32, yaw: f32, steeper: f32) -> Vec3 {
    arm(view_size, yaw, slope(view_size) + steeper)
}

fn arm(view_size: f32, yaw: f32, pitch: f32) -> Vec3 {
    let distance = view_size / half_view();
    let horizontal = distance * pitch.cos();
    let angle = std::f32::consts::FRAC_PI_4 + yaw;
    Vec3::new(horizontal * angle.cos(), distance * pitch.sin(), horizontal * angle.sin())
}

/// How much steeper the rig has to stand, close to the ground, to see its focus
/// over the walls and the hillside before it.
fn clear_rise(state: &CameraState, scene: &ActorScene, field: Option<&HeightField>) -> f32 {
    const STEPS: u8 = 12;
    if state.target_view >= LOW_VIEW {
        return 0.0;
    }
    let foot = rig_offset(state.target_view, state.target_yaw, 0.0);
    let room = 80f32.to_radians() - (foot.y / foot.length()).asin();
    let rise = |step: u8| room * f32::from(step) / f32::from(STEPS);
    let clear = |rise: &f32| {
        let arm = rig_offset(state.target_view, state.target_yaw, *rise);
        let eye = state.target_center + arm;
        let above = field.is_none_or(|field| {
            (1..=4).all(|n| {
                let p = state.target_center + arm * (n as f32 / 4.0);
                p.y > height_at(field, p.x, p.z) + CLEARANCE * n as f32 / 4.0
            })
        });
        let from = state.target_center + Vec3::Y * CLEARANCE;
        let Ok(way) = Dir3::new(eye - from) else { return above };
        above && !scene.stands_between(Ray3d::new(from, way), from.distance(eye) + CLEARANCE)
    };
    (0..=STEPS).map(rise).find(clear).unwrap_or(room)
}

/// Half the height of the picture one tile away.
pub fn half_view() -> f32 {
    (CAMERA_FOV * 0.5).tan()
}

fn perspective_projection() -> Projection {
    Projection::Perspective(PerspectiveProjection {
        fov: CAMERA_FOV,
        far: CAMERA_FAR,
        ..default()
    })
}

/// Tiles the focus stays inside the border. A wide view shows its corner of
/// the world from farther in, which keeps the land nobody can reach a margin
/// of the picture while every tile stays in sight.
fn inset(view_size: f32) -> f32 {
    ((view_size - 14.0) * 0.74).max(-4.0)
}

fn clamp_center(v: Vec3, view_size: f32) -> Vec3 {
    let (low, high) = (inset(view_size), WORLD_SIZE as f32 - inset(view_size));
    Vec3::new(v.x.clamp(low, high), v.y, v.z.clamp(low, high))
}

/// Middle-mouse grab-pan: the ground point seized at press stays under the
/// cursor while dragging.
#[derive(Resource, Default)]
pub struct DragPan(pub Option<Vec3>);

/// Ease the live camera toward its targets and write transform + frustum.
pub fn smooth_camera(
    // The world may stand still, or run at many times its pace. The camera does not.
    time: Res<Time<Real>>,
    (scene, field): (Res<ActorScene>, Option<Res<HeightField>>),
    mut state: ResMut<CameraState>,
    mut q: Query<(&Camera, &mut Transform), With<GameCamera>>,
) {
    let dt = time.delta_secs();
    if state.free.is_some() {
        glide(&mut state, 1.0 - (-14.0 * dt).exp(), field.as_deref());
        if let Ok((_, mut tf)) = q.single_mut() {
            let mut stand = *tf;
            aim(&state, &mut stand);
            tf.set_if_neq(stand);
        }
        return;
    }
    let k_pan = 1.0 - (-12.0 * dt).exp();
    let k_zoom = 1.0 - (-10.0 * dt).exp();
    let k_rot = 1.0 - (-9.0 * dt).exp();
    let dc = state.target_center - state.center;
    let dv = state.target_view - state.view_size;
    let dy = state.target_yaw - state.yaw;
    let ds = clear_rise(&state, &scene, field.as_deref()) - state.steeper;
    if dc.length_squared() < 1e-6 && dv.abs() < 1e-4 && dy.abs() < 1e-5 && ds.abs() < 1e-3 {
        state.zoom_anchor = None;
        return;
    }
    state.center += dc * k_pan;
    state.view_size += dv * k_zoom;
    state.yaw += dy * k_rot;
    state.steeper += ds * k_rot;
    if dc.length_squared() < 4e-4 {
        state.center = state.target_center;
    }
    if dv.abs() < 1e-2 {
        state.view_size = state.target_view;
    }
    if dy.abs() < 1e-3 {
        state.yaw = state.target_yaw;
    }
    state.target_center = clamp_center(state.target_center, state.target_view);
    state.center = clamp_center(state.center, state.view_size);
    if let Ok((camera, mut tf)) = q.single_mut() {
        if let Some((cursor, anchor)) = state.zoom_anchor
            && let Some(center) = anchored_center(camera, cursor, anchor, state.center, state.view_size, (state.yaw, state.steeper))
        {
            state.center = clamp_center(center, state.view_size);
        }
        aim(&state, &mut tf);
    }
}

/// A free rig comes to its targets all at one pace, so that what the wheel goes
/// toward keeps its place in the picture. It stays out of the ground.
fn glide(state: &mut CameraState, k: f32, field: Option<&HeightField>) {
    let come = |now: f32, to: f32| if (to - now).abs() < 1e-4 * now.abs().max(0.1) { to } else { now + (to - now) * k };
    state.center = if state.center.distance_squared(state.target_center) < 1e-8 { state.target_center } else { state.center.lerp(state.target_center, k) };
    state.view_size = come(state.view_size, state.target_view);
    state.yaw = come(state.yaw, state.target_yaw);
    if let Some(free) = &mut state.free {
        free.pitch = come(free.pitch, free.target_pitch);
    }
    let Some(field) = field else { return };
    let sunk = |state: &CameraState| {
        let eye = state.center + state.rig_offset();
        eye.y < height_at(field, eye.x, eye.z) + CLEARANCE * 0.3
    };
    while sunk(state) && state.pitch() < STEEPEST {
        let Some(free) = &mut state.free else { return };
        free.pitch = (free.pitch + 0.01).min(STEEPEST);
        free.target_pitch = free.target_pitch.max(free.pitch);
    }
}

/// Jump the rig onto its targets in one frame. `smooth_camera` early-returns
/// once live == target, so setting both without re-aiming leaves the transform
/// exactly where it was — which is why devctl cannot simply assign and shoot.
pub fn snap_to_targets(state: &mut CameraState, tf: &mut Transform, proj: &mut Projection) {
    state.center = if state.free.is_some() { state.target_center } else { clamp_center(state.target_center, state.target_view) };
    state.target_center = state.center;
    state.view_size = state.target_view;
    state.yaw = state.target_yaw;
    state.zoom_anchor = None;
    state.steeper = 0.0;
    aim(state, tf);
    if !matches!(proj, Projection::Perspective(_)) {
        *proj = perspective_projection();
    }
}

pub fn spawn_camera(world: &mut World) {
    let state = CameraState::default();
    let tf = Transform::from_translation(state.center + state.rig_offset()).looking_at(state.center, Vec3::Y);
    world.spawn((
        crate::render::post::camera_stack::world_camera(),
        bevy::camera::Exposure { ev100: TITLE_EXPOSURE },
        perspective_projection(),
        tf,
        GameCamera,
        bevy::camera::ShadowLodOrigin,
        IsDefaultUiCamera,
    ));
    world.insert_resource(state);
}

fn aim(state: &CameraState, tf: &mut Transform) {
    *tf = Transform::from_translation(state.center + state.rig_offset()).looking_at(state.center, Vec3::Y);
}

pub fn pan_camera(
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window>,
    time: Res<Time<Real>>,
    user: Res<saladin_bridge::Settings>,
    (kept, bound): (Res<Kept>, Res<Preferences>),
    field: Option<Res<HeightField>>,
    mut state: ResMut<CameraState>,
) {
    let pressed = |bind, arrow| !kept.0 && keys.any_pressed([bound.keys.key(bind), arrow]);
    let mut dx = 0.0_f32;
    let mut dz = 0.0_f32;
    if pressed(Binding::PanUp, KeyCode::ArrowUp) {
        dz -= 1.0;
    }
    if pressed(Binding::PanDown, KeyCode::ArrowDown) {
        dz += 1.0;
    }
    if pressed(Binding::PanLeft, KeyCode::ArrowLeft) {
        dx -= 1.0;
    }
    if pressed(Binding::PanRight, KeyCode::ArrowRight) {
        dx += 1.0;
    }
    // edge scroll (toggle in settings)
    // The panels of the inspector lie along the edges, and boxes are drawn up to them.
    if user.edge_scroll && state.free.is_none() && let Ok(window) = windows.single()
        && let Some(c) = window.cursor_position() {
            const EDGE: f32 = 10.0;
            if c.x <= EDGE {
                dx -= 1.0;
            }
            if c.x >= window.width() - EDGE {
                dx += 1.0;
            }
            if c.y <= EDGE {
                dz -= 1.0;
            }
            if c.y >= window.height() - EDGE {
                dz += 1.0;
            }
        }
    if dx == 0.0 && dz == 0.0 {
        return;
    }
    // pan in SCREEN space whatever the yaw: right/forward from the rig
    let fwd = state.forward_h();
    let right = Vec2::new(-fwd.y, fwd.x);
    let m = (right * dx - fwd * dz) * state.view_size * 2.5 * time.delta_secs();
    let mut t = state.target_center + Vec3::new(m.x, 0.0, m.y);
    if let Some(field) = field.filter(|_| state.free.is_none()) {
        t.y = height_at(&field, t.x, t.z);
    }
    state.zoom_anchor = None;
    state.target_center = if state.free.is_some() { t } else { clamp_center(t, state.target_view) };
}

/// Wheel zoom toward the CURSOR: the ground point under the mouse stays put
/// while the camera dollies (from the size of a man to the size of a realm).
pub fn zoom_camera(
    mut wheel: MessageReader<MouseWheel>,
    (pointer, mode): (Res<Pointer>, Res<Mode>),
    keys: Res<ButtonInput<KeyCode>>,
    cam: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    mut state: ResMut<CameraState>,
) {
    if pointer.covered || state.free.is_some() || build::thickens(&mode, &keys) {
        wheel.clear();
        return;
    }
    let mut delta = 0.0_f32;
    for e in wheel.read() {
        let step = match e.unit {
            MouseScrollUnit::Line => e.y,
            MouseScrollUnit::Pixel => e.y / 40.0,
        };
        delta += step;
    }
    if delta == 0.0 {
        return;
    }
    let old = state.target_view;
    let new = (old * NOTCH.powf(delta)).clamp(nearest_view(), FARTHEST);
    if new == old {
        return;
    }
    state.target_view = new;
    state.zoom_anchor = None;
    if let Ok((camera, cam_tf)) = cam.single()
        && let Some(cursor) = pointer.screen
        && let Some(p) = pick_ground(camera, cam_tf, cursor, field.as_deref())
        && let Some(center) = anchored_center(camera, cursor, p, state.target_center, new, (state.target_yaw, state.steeper)) {
            state.target_center = clamp_center(center, new);
            state.zoom_anchor = Some((cursor, p));
        }
}

fn plane_hit(ray: Ray3d, height: f32) -> Option<Vec3> {
    let direction = ray.direction.as_vec3();
    if direction.y.abs() < 1e-6 {
        return None;
    }
    let distance = (height - ray.origin.y) / direction.y;
    (distance >= 0.0).then_some(ray.origin + direction * distance)
}

fn anchored_center(camera: &Camera, cursor: Vec2, anchor: Vec3, center: Vec3, view_size: f32, (yaw, steeper): (f32, f32)) -> Option<Vec3> {
    let pose = Transform::from_translation(center + rig_offset(view_size, yaw, steeper)).looking_at(center, Vec3::Y);
    let ray = camera.viewport_to_world(&GlobalTransform::from(pose), cursor).ok()?;
    let next = plane_hit(ray, anchor.y)?;
    Some(center + Vec3::new(anchor.x - next.x, 0.0, anchor.z - next.z))
}

/// Middle-mouse grab-pan: drag the world; the seized point follows the cursor.
pub fn drag_pan(
    mouse: Res<ButtonInput<MouseButton>>,
    pointer: Res<Pointer>,
    cam: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    mut grab: ResMut<DragPan>,
    mut state: ResMut<CameraState>,
) {
    if !mouse.pressed(MouseButton::Middle) || state.free.is_some() {
        grab.0 = None;
        return;
    }
    let (Some(cursor), Ok((camera, cam_tf))) = (pointer.screen, cam.single()) else { return };
    state.zoom_anchor = None;
    let Some(anchor) = grab.0 else {
        grab.0 = pick_ground(camera, cam_tf, cursor, field.as_deref());
        return;
    };
    let Ok(ray) = camera.viewport_to_world(cam_tf, cursor) else { return };
    let Some(hit) = plane_hit(ray, anchor.y) else { return };
    // Use the live center: adding this correction to an already-leading target
    // counts the same drag twice and makes the view oscillate.
    let delta = anchor - hit;
    let mut target = state.center + Vec3::new(delta.x, 0.0, delta.z);
    if let Some(field) = field {
        target.y = height_at(&field, target.x, target.z);
    }
    state.target_center = clamp_center(target, state.target_view);
}

/// Turns the view in 90-degree steps (the rig glides between them).
pub fn rotate_camera(
    keys: Res<ButtonInput<KeyCode>>,
    kept: Res<Kept>,
    bound: Res<Preferences>,
    mut state: ResMut<CameraState>,
) {
    if kept.0 {
        return;
    }
    if keys.just_pressed(bound.keys.key(Binding::TurnLeft)) {
        state.zoom_anchor = None;
        state.target_yaw += std::f32::consts::FRAC_PI_2;
    }
    if keys.just_pressed(bound.keys.key(Binding::TurnRight)) {
        state.zoom_anchor = None;
        state.target_yaw -= std::f32::consts::FRAC_PI_2;
    }
}

/// One-time framing on the local player's keep when it first appears.
pub fn frame_keep(
    local: Res<LocalPlayer>,
    field: Option<Res<HeightField>>,
    mut state: ResMut<CameraState>,
    q: Query<(&Owner, &Building)>,
    mut cam: Query<(&mut Transform, Option<&mut TemporalAntiAliasing>), With<GameCamera>>,
) {
    if state.framed {
        return;
    }
    let own = |(o, b): &(&Owner, &Building)| (o.0 == local.id || local.id == 0) && b.kind == BuildingKind::Keep;
    let Some((_, keep)) = q.iter().filter(own).min_by_key(|(o, _)| o.0) else { return };
    let c = WORLD_SIZE as f32 / 2.0;
    let Vec2 { x, y: z } = flat(keep.centre());
    let fx = x + (c - x).signum() * 1.5;
    let fz = z + (c - z).signum() * 1.5;
    let fy = field.map(|f| height_at(&f, fx, fz)).unwrap_or(0.0);
    state.snap_center(Vec3::new(fx, fy, fz));
    state.framed = true;
    if let Ok((mut tf, temporal)) = cam.single_mut() {
        aim(&state, &mut tf);
        if let Some(mut temporal) = temporal {
            temporal.reset = true;
        }
    }
}

/// Tells the interface what the camera takes in.
pub fn publish_view(
    state: Res<CameraState>,
    camera: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    mut view: ResMut<CameraView>,
) {
    let seen = camera.single().ok().and_then(|(camera, pose)| ground_footprint(camera, pose, field.as_deref()));
    let ground = seen.map_or(view.ground, |corners| corners.map(|corner| corner.xz()));
    view.set_if_neq(CameraView { center: state.center.xz(), ground, yaw: state.yaw, view_size: state.view_size });
}

/// Ray-march the cursor ray against the height field for an accurate ground
/// pick on hills (the TS client raycast the terrain mesh).
pub fn pick_ground(
    camera: &Camera,
    cam_tf: &GlobalTransform,
    cursor: Vec2,
    field: Option<&HeightField>,
) -> Option<Vec3> {
    let ray = camera.viewport_to_world(cam_tf, cursor).ok()?;
    let o = ray.origin;
    let d = ray.direction.as_vec3();
    if let Some(field) = field {
        if d.y >= -1e-6 {
            return None;
        }
        // The height function bottoms out at -0.215. A ray below -1 cannot
        // meet this terrain; using its height keeps wide, far views pickable.
        let limit = ((o.y + 1.0) / -d.y).min(CAMERA_FAR);
        // coarse march, then a short bisection refine at the crossing
        let mut prev_t = 0.0_f32;
        let mut prev_above = true;
        let mut t = 0.0_f32;
        while t < limit {
            let p = o + d * t;
            let above = p.y > height_at(field, p.x, p.z);
            if !above && prev_above && t > 0.0 {
                let (mut lo, mut hi) = (prev_t, t);
                for _ in 0..12 {
                    let mid = (lo + hi) / 2.0;
                    let pm = o + d * mid;
                    if pm.y > height_at(field, pm.x, pm.z) {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let p = o + d * ((lo + hi) / 2.0);
                return Some(p);
            }
            prev_t = t;
            prev_above = above;
            t += 0.75;
        }
        return None;
    }
    plane_hit(ray, 0.0)
}

pub fn ground_footprint(camera: &Camera, transform: &GlobalTransform, field: Option<&HeightField>) -> Option<[Vec3; 4]> {
    let rect = camera.logical_viewport_rect()?;
    let corners = [rect.min, Vec2::new(rect.max.x, rect.min.y), rect.max, Vec2::new(rect.min.x, rect.max.y)];
    let mut hits = [Vec3::ZERO; 4];
    for (hit, corner) in hits.iter_mut().zip(corners) {
        *hit = pick_ground(camera, transform, corner, field)?;
    }
    Some(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(state: &CameraState, size: Vec2, scale: f32) -> (Camera, GlobalTransform) {
        let mut projection = perspective_projection();
        projection.update(size.x, size.y);
        let mut camera = Camera {
            viewport: Some(bevy::camera::Viewport {
                physical_size: size.as_uvec2(),
                ..default()
            }),
            ..default()
        };
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: size.as_uvec2(),
            scale_factor: scale,
        });
        camera.computed.clip_from_view = projection.get_clip_from_view();
        let mut transform = Transform::default();
        aim(state, &mut transform);
        (camera, transform.into())
    }

    #[test]
    fn perspective_ground_picking_round_trips_at_every_heading_and_zoom() {
        for size in [Vec2::new(1600.0, 900.0), Vec2::new(900.0, 1600.0), Vec2::new(3200.0, 720.0)] {
            for scale in [1.0, 1.5] {
                for yaw in 0..4 {
                    for view_size in [nearest_view(), 4.0, 10.0, 22.0, FARTHEST] {
                        let state = CameraState {
                            yaw: yaw as f32 * std::f32::consts::FRAC_PI_2,
                            view_size,
                            ..default()
                        };
                        let (camera, transform) = view(&state, size, scale);
                        for offset in [Vec3::ZERO, Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
                            let world = state.center + offset * view_size * 0.25;
                            let screen = camera.world_to_viewport(&transform, world).unwrap();
                            let restored = pick_ground(&camera, &transform, screen, None).unwrap();
                            assert!(restored.distance(world) < 0.002,
                                "pick {world:?} became {restored:?}: viewport {size:?}, yaw {yaw}, zoom {view_size}");
                        }
                        let corners = ground_footprint(&camera, &transform, None).unwrap();
                        let rect = camera.logical_viewport_rect().unwrap();
                        let expected = [rect.min, Vec2::new(rect.max.x, rect.min.y), rect.max,
                            Vec2::new(rect.min.x, rect.max.y)];
                        for (world, screen) in corners.into_iter().zip(expected) {
                            let projected = camera.world_to_viewport(&transform, world).unwrap();
                            assert!(projected.distance(screen) < 0.05);
                        }
                        assert!(corners[0].distance(corners[1]) > corners[2].distance(corners[3]),
                            "perspective footprint must widen toward its far edge");
                    }
                }
            }
        }
    }

    #[test]
    fn terrain_footprint_picks_the_same_ground_after_projection() {
        let field = {
            let map = crate::render::core::sim_source::laid(12, 2);
            HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&map)))
        };
        for size in [Vec2::new(1600.0, 900.0), Vec2::new(900.0, 1600.0), Vec2::new(3200.0, 720.0)] {
            for yaw in 0..4 {
                for view_size in [nearest_view(), 4.0, 10.0, 22.0, FARTHEST] {
                    let state = CameraState {
                        center: Vec3::new(192.0, height_at(&field, 192.0, 192.0), 192.0),
                        yaw: yaw as f32 * std::f32::consts::FRAC_PI_2,
                        view_size,
                        ..default()
                    };
                    let (camera, transform) = view(&state, size, 1.0);
                    let corners = ground_footprint(&camera, &transform, Some(&field)).unwrap();
                    for world in corners {
                        // Water stands in a small step at its edge, and a low ray can meet the step.
                        let round = [Vec2::ZERO, Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
                            .map(|way| height_at(&field, world.x + way.x * 0.01, world.z + way.y * 0.01));
                        let (low, high) = round.iter().fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(*y), h.max(*y)));
                        assert!((low - 0.005..high + 0.005).contains(&world.y), "{world} is not on {low}..{high}, view {view_size}");
                        let screen = camera.world_to_viewport(&transform, world).unwrap();
                        let restored = pick_ground(&camera, &transform, screen, Some(&field)).unwrap();
                        assert!(restored.distance(world) < 0.005,
                            "terrain pick diverged: {world:?} vs {restored:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_corner_of_the_world_comes_into_view_at_every_zoom() {
        let size = Vec2::new(1600.0, 900.0);
        let edge = WORLD_SIZE as f32;
        for view_size in [10.0, 18.0, 30.0, 45.0, 65.0, 85.0] {
            for yaw in 0..4 {
                for corner in [Vec3::ZERO, Vec3::X * edge, Vec3::Z * edge, Vec3::new(edge, 0.0, edge)] {
                    let state = CameraState {
                        center: clamp_center(corner, view_size),
                        yaw: yaw as f32 * std::f32::consts::FRAC_PI_2,
                        view_size,
                        ..default()
                    };
                    let (camera, transform) = view(&state, size, 1.0);
                    let screen = camera.world_to_viewport(&transform, corner).unwrap();
                    assert!(Rect::from_corners(Vec2::ZERO, size).contains(screen),
                        "{corner} lies at {screen} from view {view_size}, heading {yaw}");
                }
            }
        }
    }

    #[test]
    fn a_low_view_climbs_over_the_wall_before_it_and_a_high_one_need_not() {
        use crate::render::actors::scene::{Livery, StructureDraw, StructureLook};
        let mut state = CameraState { target_view: nearest_view(), ..default() };
        let mut scene = ActorScene::default();
        assert_eq!(clear_rise(&state, &scene, None), 0.0);
        let before = Vec3::new(1.0, 0.0, 1.0).normalize();
        let tower = |away: f32| StructureDraw::new(1, StructureLook::Tower, Livery::default(), state.target_center + before * away, 0.0);
        scene.structures = vec![tower(2.8)];
        let near = clear_rise(&state, &scene, None);
        assert!(near > 0.2, "{near}");
        scene.structures = vec![tower(-6.0)];
        assert_eq!(clear_rise(&state, &scene, None), 0.0, "what stands behind the focus hides nothing");
        scene.structures = vec![tower(2.8)];
        state.target_view = LOW_VIEW;
        assert_eq!(clear_rise(&state, &scene, None), 0.0);
    }

    #[test]
    fn dolly_zoom_keeps_the_cursor_ground_anchor_through_pitch_changes() {
        for size in [Vec2::new(1600.0, 900.0), Vec2::new(900.0, 1600.0)] {
            for yaw in 0..4 {
                let state = CameraState {
                    yaw: yaw as f32 * std::f32::consts::FRAC_PI_2,
                    ..default()
                };
                let (camera, transform) = view(&state, size, 1.0);
                let cursor = size * Vec2::new(0.68, 0.27);
                let anchor = pick_ground(&camera, &transform, cursor, None).unwrap();
                for view_size in [4.0, 10.0, 40.0, 85.0] {
                    let center = anchored_center(&camera, cursor, anchor, state.center, view_size, (state.yaw, 0.0)).unwrap();
                    let next = CameraState { center, view_size, yaw: state.yaw, ..default() };
                    let (camera, transform) = view(&next, size, 1.0);
                    let projected = camera.world_to_viewport(&transform, anchor).unwrap();
                    assert!(projected.distance(cursor) < 0.03);
                }
            }
        }
    }

    #[test]
    fn wheel_over_hud_neither_zooms_nor_leaks_into_the_next_frame() {
        let mut app = App::new();
        app.add_message::<MouseWheel>()
            .init_resource::<Time>()
            .init_resource::<Time<Real>>()
            .init_resource::<Mode>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(CameraState { view_size: 22.0, target_view: 22.0, ..default() })
            .insert_resource(Pointer { covered: true, ..default() })
            .add_systems(Update, zoom_camera);
        let window = app.world_mut().spawn(Window::default()).id();
        let turn = MouseWheel {
            unit: MouseScrollUnit::Line, x: 0.0, y: -1.0, window,
            phase: bevy::input::touch::TouchPhase::Moved,
        };
        app.world_mut().write_message(turn);
        app.update();
        assert_eq!(app.world().resource::<CameraState>().target_view, 22.0);
        app.world_mut().resource_mut::<Pointer>().covered = false;
        app.update();
        assert_eq!(app.world().resource::<CameraState>().target_view, 22.0);
        app.world_mut().write_message(turn);
        app.update();
        assert_eq!(app.world().resource::<CameraState>().target_view, 22.0 / NOTCH);
    }
}
