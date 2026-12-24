//! Perspective RTS camera with terrain picking and cursor-anchored dolly zoom.

use crate::terrain::{HeightField, height_at};
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::camera::Hdr;
use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::post_process::bloom::Bloom;
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::pbr::{ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel};
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};
use crate::LocalPlayer;
use saladin_protocol::{Building, Owner, Pos};
use saladin_sim::{BuildingKind, WORLD_SIZE};

#[derive(Component)]
pub struct GameCamera;

const CAMERA_FOV: f32 = 40.0 * std::f32::consts::PI / 180.0;
const CAMERA_FAR: f32 = 6000.0;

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
}

impl Default for CameraState {
    fn default() -> Self {
        let c = WORLD_SIZE as f32 / 2.0;
        CameraState {
            center: Vec3::new(c, 0.0, c),
            target_center: Vec3::new(c, 0.0, c),
            view_size: 18.0,
            target_view: 18.0,
            yaw: 0.0,
            target_yaw: 0.0,
            framed: false,
            zoom_anchor: None,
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

    pub fn rig_offset(&self) -> Vec3 {
        rig_offset(self.view_size, self.yaw)
    }

    /// Camera-forward projected on the ground (pan basis), from yaw.
    pub fn forward_h(&self) -> Vec2 {
        let o = self.rig_offset();
        -Vec2::new(o.x, o.z).normalize()
    }
}

fn rig_offset(view_size: f32, yaw: f32) -> Vec3 {
    let t = ((view_size - 10.0) / 75.0).clamp(0.0, 1.0);
    let pitch = (48.0 + t * 12.0).to_radians();
    let distance = view_size / (CAMERA_FOV * 0.5).tan();
    let horizontal = distance * pitch.cos();
    let angle = std::f32::consts::FRAC_PI_4 + yaw;
    Vec3::new(horizontal * angle.cos(), distance * pitch.sin(), horizontal * angle.sin())
}

fn perspective_projection() -> Projection {
    Projection::Perspective(PerspectiveProjection {
        fov: CAMERA_FOV,
        far: CAMERA_FAR,
        ..default()
    })
}

fn clamp_center(v: Vec3) -> Vec3 {
    let m = WORLD_SIZE as f32;
    Vec3::new(v.x.clamp(-10.0, m + 10.0), v.y, v.z.clamp(-10.0, m + 10.0))
}

/// Middle-mouse grab-pan: the ground point seized at press stays under the
/// cursor while dragging.
#[derive(Resource, Default)]
pub struct DragPan(pub Option<Vec3>);

/// Ease the live camera toward its targets and write transform + frustum.
pub fn smooth_camera(
    time: Res<Time>,
    mut state: ResMut<CameraState>,
    mut q: Query<(&Camera, &mut Transform), With<GameCamera>>,
) {
    let dt = time.delta_secs();
    let k_pan = 1.0 - (-12.0 * dt).exp();
    let k_zoom = 1.0 - (-10.0 * dt).exp();
    let k_rot = 1.0 - (-9.0 * dt).exp();
    let dc = state.target_center - state.center;
    let dv = state.target_view - state.view_size;
    let dy = state.target_yaw - state.yaw;
    if dc.length_squared() < 1e-6 && dv.abs() < 1e-4 && dy.abs() < 1e-5 {
        state.zoom_anchor = None;
        return;
    }
    state.center += dc * k_pan;
    state.view_size += dv * k_zoom;
    state.yaw += dy * k_rot;
    if dc.length_squared() < 4e-4 {
        state.center = state.target_center;
    }
    if dv.abs() < 1e-2 {
        state.view_size = state.target_view;
    }
    if dy.abs() < 1e-3 {
        state.yaw = state.target_yaw;
    }
    if let Ok((camera, mut tf)) = q.single_mut() {
        if let Some((cursor, anchor)) = state.zoom_anchor
            && let Some(center) = anchored_center(camera, cursor, anchor, state.center, state.view_size, state.yaw)
        {
            state.center = clamp_center(center);
        }
        aim(&state, &mut tf);
    }
}

/// Jump the rig onto its targets in one frame. `smooth_camera` early-returns
/// once live == target, so setting both without re-aiming leaves the transform
/// exactly where it was — which is why devctl cannot simply assign and shoot.
pub fn snap_to_targets(state: &mut CameraState, tf: &mut Transform, proj: &mut Projection) {
    state.center = clamp_center(state.target_center);
    state.target_center = state.center;
    state.view_size = state.target_view;
    state.yaw = state.target_yaw;
    state.zoom_anchor = None;
    aim(state, tf);
    if !matches!(proj, Projection::Perspective(_)) {
        *proj = perspective_projection();
    }
}

pub fn spawn_camera(world: &mut World) {
    let state = CameraState::default();
    let tf = Transform::from_translation(state.center + state.rig_offset()).looking_at(state.center, Vec3::Y);
    world.spawn((
        Camera3d::default(),
        // HDR + a restrained bloom: the sun glints off water and armour
        // instead of the whole frame blooming into soup
        Hdr,
        Bloom { intensity: 0.035, ..Bloom::NATURAL },
        bevy::camera::Exposure { ev100: 10.7 },
        Tonemapping::AgX,
        ColorGrading {
            global: ColorGradingGlobal { post_saturation: 1.02, ..default() },
            shadows: ColorGradingSection { contrast: 1.02, ..default() },
            midtones: ColorGradingSection { contrast: 1.09, ..default() },
            highlights: ColorGradingSection { contrast: 1.06, ..default() },
        },
        perspective_projection(),
        tf,
        GameCamera,
        bevy::camera::ShadowLodOrigin,
        IsDefaultUiCamera,
        Msaa::Off,
        (bevy::pbr::ScreenSpaceReflections::default(),
        bevy::pbr::ScreenSpaceTransmission::default()),
        Smaa { preset: SmaaPreset::High },
        ScreenSpaceAmbientOcclusion {
            quality_level: ScreenSpaceAmbientOcclusionQualityLevel::Medium,
            ..default()
        },
    ));
    world.insert_resource(state);
}

pub fn apply_antialiasing(
    mut commands: Commands,
    config: Res<crate::config::UserConfig>,
    cameras: Query<(Entity, Has<TemporalAntiAliasing>, Has<Smaa>, &Msaa), With<GameCamera>>,
) {
    for (entity, temporal, spatial, msaa) in &cameras {
        if temporal == config.temporal_antialiasing && spatial != temporal && *msaa == Msaa::Off {
            continue;
        }
        if config.temporal_antialiasing {
            commands.entity(entity).remove::<Smaa>()
                .insert((Msaa::Off, TemporalAntiAliasing::default()));
        } else {
            commands.entity(entity)
                .remove::<TemporalAntiAliasing>()
                .remove::<bevy::core_pipeline::prepass::MotionVectorPrepass>()
                .remove::<bevy::render::camera::TemporalJitter>()
                .remove::<bevy::render::camera::MipBias>()
                .insert((Msaa::Off, Smaa { preset: SmaaPreset::High }));
        }
    }
}

fn aim(state: &CameraState, tf: &mut Transform) {
    *tf = Transform::from_translation(state.center + state.rig_offset()).looking_at(state.center, Vec3::Y);
}

/// WASD/arrows + screen-edge pan, in iso screen space (TS panCamera mapping).
/// Keys the camera already owns, mirrored from `pan_camera`/`rotate_camera` for
/// `input`'s collision test: WASD both pans and, if an order took the same
/// letter, would fire that order on every scroll.
#[cfg(test)]
pub const CAMERA_KEYS: &[KeyCode] = &[
    KeyCode::KeyW,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::KeyQ,
    KeyCode::KeyE,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
];

pub fn pan_camera(
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window>,
    time: Res<Time>,
    user: Res<crate::config::UserConfig>,
    field: Option<Res<HeightField>>,
    mut state: ResMut<CameraState>,
) {
    let mut dx = 0.0_f32;
    let mut dz = 0.0_f32;
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        dz -= 1.0;
    }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        dz += 1.0;
    }
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        dx -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        dx += 1.0;
    }
    // edge scroll (toggle in settings)
    if user.edge_scroll && let Ok(window) = windows.single() {
        if let Some(c) = window.cursor_position() {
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
    }
    if dx == 0.0 && dz == 0.0 {
        return;
    }
    // pan in SCREEN space whatever the yaw: right/forward from the rig
    let fwd = state.forward_h();
    let right = Vec2::new(-fwd.y, fwd.x);
    let m = (right * dx - fwd * dz) * state.view_size * 2.5 * time.delta_secs();
    let mut t = state.target_center + Vec3::new(m.x, 0.0, m.y);
    if let Some(field) = field {
        t.y = height_at(&field, t.x, t.z);
    }
    state.zoom_anchor = None;
    state.target_center = clamp_center(t);
}

/// Wheel zoom toward the CURSOR: the ground point under the mouse stays put
/// while the camera dollies (clamped 10..85 world half-height).
pub fn zoom_camera(
    mut wheel: MessageReader<MouseWheel>,
    windows: Query<&Window>,
    hud: Res<crate::ui::hud::HudRects>,
    cam: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    mut state: ResMut<CameraState>,
) {
    if windows.single().ok().and_then(Window::cursor_position).is_some_and(|cursor| hud.hit(cursor)) {
        wheel.clear();
        return;
    }
    let mut delta = 0.0_f32;
    for e in wheel.read() {
        let step = match e.unit {
            MouseScrollUnit::Line => e.y,
            MouseScrollUnit::Pixel => e.y / 40.0,
        };
        delta -= step.signum() * 2.5;
    }
    if delta == 0.0 {
        return;
    }
    let old = state.target_view;
    let new = (old + delta).clamp(10.0, 85.0);
    if new == old {
        return;
    }
    state.target_view = new;
    state.zoom_anchor = None;
    if let (Ok(window), Ok((camera, cam_tf))) = (windows.single(), cam.single())
        && let Some(cursor) = window.cursor_position()
        && let Some(p) = pick_ground(camera, cam_tf, cursor, field.as_deref())
    {
        if let Some(center) = anchored_center(camera, cursor, p, state.target_center, new, state.target_yaw) {
            state.target_center = clamp_center(center);
            state.zoom_anchor = Some((cursor, p));
        }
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

fn anchored_center(camera: &Camera, cursor: Vec2, anchor: Vec3, center: Vec3, view_size: f32, yaw: f32) -> Option<Vec3> {
    let pose = Transform::from_translation(center + rig_offset(view_size, yaw)).looking_at(center, Vec3::Y);
    let ray = camera.viewport_to_world(&GlobalTransform::from(pose), cursor).ok()?;
    let next = plane_hit(ray, anchor.y)?;
    Some(center + Vec3::new(anchor.x - next.x, 0.0, anchor.z - next.z))
}

/// Middle-mouse grab-pan: drag the world; the seized point follows the cursor.
pub fn drag_pan(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    cam: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
    mut grab: ResMut<DragPan>,
    mut state: ResMut<CameraState>,
) {
    if !mouse.pressed(MouseButton::Middle) {
        grab.0 = None;
        return;
    }
    let (Ok(window), Ok((camera, cam_tf))) = (windows.single(), cam.single()) else { return };
    let Some(cursor) = window.cursor_position() else { return };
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
    state.target_center = clamp_center(target);
}

/// Q/E rotate the view in 90-degree steps (the rig glides between them).
pub fn rotate_camera(keys: Res<ButtonInput<KeyCode>>, mut state: ResMut<CameraState>) {
    if keys.just_pressed(KeyCode::KeyQ) {
        state.zoom_anchor = None;
        state.target_yaw += std::f32::consts::FRAC_PI_2;
    }
    if keys.just_pressed(KeyCode::KeyE) {
        state.zoom_anchor = None;
        state.target_yaw -= std::f32::consts::FRAC_PI_2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::hud::HudRects;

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
                    for view_size in [4.0, 10.0, 22.0, 85.0] {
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
        let field = crate::terrain::build_height_field(saladin_sim::compose_seed(12, 2));
        for size in [Vec2::new(1600.0, 900.0), Vec2::new(900.0, 1600.0), Vec2::new(3200.0, 720.0)] {
            for yaw in 0..4 {
                for view_size in [4.0, 10.0, 22.0, 85.0] {
                    let state = CameraState {
                        center: Vec3::new(192.0, height_at(&field, 192.0, 192.0), 192.0),
                        yaw: yaw as f32 * std::f32::consts::FRAC_PI_2,
                        view_size,
                        ..default()
                    };
                    let (camera, transform) = view(&state, size, 1.0);
                    let corners = ground_footprint(&camera, &transform, Some(&field)).unwrap();
                    for world in corners {
                        assert!((world.y - height_at(&field, world.x, world.z)).abs() < 0.005);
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
                    let center = anchored_center(&camera, cursor, anchor, state.center, view_size, state.yaw).unwrap();
                    let next = CameraState { center, view_size, yaw: state.yaw, ..default() };
                    let (camera, transform) = view(&next, size, 1.0);
                    let projected = camera.world_to_viewport(&transform, anchor).unwrap();
                    assert!(projected.distance(cursor) < 0.03);
                }
            }
        }
    }

    #[test]
    fn switching_antialiasing_keeps_occlusion_prepasses_and_disables_msaa() {
        use bevy::core_pipeline::prepass::{DepthPrepass, NormalPrepass};
        let mut app = App::new();
        app.init_resource::<crate::config::UserConfig>()
            .add_systems(Update, apply_antialiasing);
        spawn_camera(app.world_mut());
        for want in [true, false, true] {
            app.world_mut().resource_mut::<crate::config::UserConfig>().temporal_antialiasing = want;
            app.update();
            let world = app.world_mut();
            let mut query = world.query_filtered::<Entity, With<GameCamera>>();
            let entity = query.single(world).unwrap();
            assert_eq!(world.get::<TemporalAntiAliasing>(entity).is_some(), want);
            assert_eq!(world.get::<Smaa>(entity).is_some(), !want);
            assert_eq!(world.get::<Msaa>(entity), Some(&Msaa::Off));
            assert!(world.get::<DepthPrepass>(entity).is_some());
            assert!(world.get::<NormalPrepass>(entity).is_some());
            assert!(world.get::<ScreenSpaceAmbientOcclusion>(entity).is_some());
        }
    }

    #[test]
    fn wheel_over_hud_neither_zooms_nor_leaks_into_the_next_frame() {
        let mut app = App::new();
        app.add_message::<MouseWheel>()
            .insert_resource(CameraState { view_size: 22.0, target_view: 22.0, ..default() })
            .insert_resource(HudRects(vec![Rect::new(80.0, 80.0, 120.0, 120.0)]))
            .add_systems(Update, zoom_camera);
        let mut window = Window::default();
        window.set_cursor_position(Some(Vec2::splat(100.0)));
        let window = app.world_mut().spawn(window).id();
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line, x: 0.0, y: -1.0, window,
            phase: bevy::input::touch::TouchPhase::Moved,
        });
        app.update();
        assert_eq!(app.world().resource::<CameraState>().target_view, 22.0);
        app.world_mut().get_mut::<Window>(window).unwrap()
            .set_cursor_position(Some(Vec2::new(400.0, 300.0)));
        app.update();
        assert_eq!(app.world().resource::<CameraState>().target_view, 22.0);
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line, x: 0.0, y: -1.0, window,
            phase: bevy::input::touch::TouchPhase::Moved,
        });
        app.update();
        assert_eq!(app.world().resource::<CameraState>().target_view, 24.5);
    }
}

/// One-time framing on the local player's keep when it first appears.
pub fn frame_keep(
    local: Res<LocalPlayer>,
    field: Option<Res<HeightField>>,
    mut state: ResMut<CameraState>,
    q: Query<(&Owner, &Pos, &Building)>,
    mut cam: Query<(&mut Transform, Option<&mut TemporalAntiAliasing>), With<GameCamera>>,
) {
    if state.framed {
        return;
    }
    let Some((_, pos, _)) =
        q.iter().find(|(o, _, b)| o.0 == local.0 && b.kind == BuildingKind::Keep)
    else {
        return;
    };
    let c = WORLD_SIZE as f32 / 2.0;
    let x = pos.pos.x.to_num::<f32>();
    let z = pos.pos.y.to_num::<f32>();
    let fx = x + (c - x).signum() * 5.0;
    let fz = z + (c - z).signum() * 5.0;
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

/// Move the camera focus (minimap click navigation).
pub fn focus_on(state: &mut CameraState, _tf: &mut Transform, x: f32, z: f32, field: Option<&HeightField>) {
    let y = field.map(|f| height_at(f, x, z)).unwrap_or(0.0);
    state.target_center = clamp_center(Vec3::new(x, y, z));
    state.zoom_anchor = None;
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
