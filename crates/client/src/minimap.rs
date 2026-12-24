//! Terrain cartography and live markers share world coordinates with map clicks
//! and the camera footprint, without rendering the battlefield meshes twice.

use crate::camera::{CameraState, GameCamera, focus_on, ground_footprint};
use crate::render::core::chart::chart;
use crate::terrain::HeightField;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use saladin_protocol::{Building, Crop, FieldOf, GameId, Owner, Player, Pos, ResourceNode, Unit};
use saladin_sim::{PLAYER_COLORS, ResourceType, WORLD_SIZE, building_def};

const SIZE: u32 = 244;
const MARGIN: u32 = 24;
const TEXTURE_SIZE: u32 = 512;
/// Render layer only the minimap camera sees (world default layer is 0).
pub const MINIMAP_LAYER: usize = 2;

// blip altitudes: units over buildings over resource dots, all over terrain
const BLIP_Y_NODE: f32 = 260.0;
const BLIP_Y_BUILDING: f32 = 262.0;
/// A field sits ON its farm and is smaller than it, so the owner's square
/// frames the crop colour instead of burying it.
const BLIP_Y_FIELD: f32 = 263.0;
const BLIP_Y_UNIT: f32 = 264.0;
const VIEW_RECT_Y: f32 = 268.0;

#[derive(Component)]
pub struct MinimapCam;

#[derive(Resource)]
pub struct MinimapTexture(pub Handle<Image>);

#[derive(Component)]
pub struct MinimapTerrain;

fn map_plane() -> Mesh {
    let edge = WORLD_SIZE as f32;
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 258.0, 0.0], [edge, 258.0, 0.0],
        [0.0, 258.0, edge], [edge, 258.0, edge]]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]);
    mesh.insert_indices(Indices::U32(vec![0, 2, 1, 1, 2, 3]));
    mesh
}

pub fn spawn_minimap(
    mut commands: Commands, mut images: ResMut<Assets<Image>>, mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>, field: Option<Res<HeightField>>,
) {
    let mut image = Image::new_target_texture(
        TEXTURE_SIZE, TEXTURE_SIZE, TextureFormat::Rgba8UnormSrgb, None,
    );
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let texture = images.add(image);
    let map = images.add(match &field {
        Some(field) => Image::new(
            Extent3d { width: TEXTURE_SIZE, height: TEXTURE_SIZE, depth_or_array_layers: 1 },
            TextureDimension::D2,
            chart(field.fields(), TEXTURE_SIZE as usize),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        ),
        None => Image::default(),
    });
    commands.spawn((MinimapTerrain, crate::MatchScoped, Mesh3d(meshes.add(map_plane())),
        MeshMaterial3d(materials.add(StandardMaterial { base_color_texture: Some(map), unlit: true,
            opaque_render_method: bevy::material::OpaqueRendererMethod::Forward, ..default() })),
        RenderLayers::layer(MINIMAP_LAYER), bevy::light::NotShadowCaster, Transform::IDENTITY));
    let c = WORLD_SIZE as f32 / 2.0;
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: -1,
            ..default()
        },
        RenderTarget::Image(texture.clone().into()),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: WORLD_SIZE as f32,
            },
            far: 600.0,
            ..OrthographicProjection::default_3d()
        }),
        // up = -Z so the viewport matches the menu preview image exactly:
        // screen-right = +X, screen-down = +Z (and clicks map 1:1)
        Transform::from_xyz(c, 300.0, c).looking_at(Vec3::new(c, 0.0, c), -Vec3::Z),
        MinimapCam,
        RenderLayers::layer(MINIMAP_LAYER),
    ));
    commands.insert_resource(MinimapTexture(texture));
}

pub fn despawn_minimap(
    mut commands: Commands,
    q: Query<Entity, Or<(With<MinimapCam>, With<Blip>, With<MinimapTerrain>)>>,
    mut map: ResMut<BlipMap>,
) {
    for e in &q {
        commands.entity(e).despawn();
    }
    map.0.clear();
    commands.remove_resource::<MinimapTexture>();
}

// ── blip layer ───────────────────────────────────────────────────────────────

#[derive(Component)]
pub struct Blip;

/// GameId → blip entity (the render map for the marker layer).
#[derive(Resource, Default)]
pub struct BlipMap(pub HashMap<u64, Entity>);

/// Shared quad + per-color unlit materials for the blip layer.
#[derive(Resource)]
pub struct BlipAssets {
    quad: Handle<Mesh>,
    mats: HashMap<u32, Handle<StandardMaterial>>,
}

pub fn init_blip_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut config: ResMut<GizmoConfigStore>,
) {
    commands.insert_resource(BlipAssets {
        quad: meshes.add(Plane3d::default().mesh().size(1.0, 1.0)),
        mats: HashMap::default(),
    });
    // gizmos draw ONLY into the minimap (the view rectangle)
    let (cfg, _) = config.config_mut::<DefaultGizmoConfigGroup>();
    cfg.render_layers = RenderLayers::layer(MINIMAP_LAYER);
    cfg.line.width = 1.5;
}

fn blip_mat(
    assets: &mut BlipAssets,
    mats: &mut Assets<StandardMaterial>,
    color: u32,
) -> Handle<StandardMaterial> {
    assets
        .mats
        .entry(color)
        .or_insert_with(|| {
            mats.add(StandardMaterial {
                base_color: Color::srgb_u8(
                    ((color >> 16) & 0xff) as u8,
                    ((color >> 8) & 0xff) as u8,
                    (color & 0xff) as u8,
                ),
                unlit: true,
                opaque_render_method: bevy::material::OpaqueRendererMethod::Forward,
                ..default()
            })
        })
        .clone()
}

/// What a resource node looks like on the map: AoE-style dots. Wood reads as
/// the forest mass, so its dots stay small and dark. A FARM'S CROP is not wild
/// game and does not share its blip: the strategic view is the one place an
/// agricultural base has to be legible, and a ripe field is the cue that says
/// "send someone".
fn node_blip(res: ResourceType, field: Option<&FieldOf>, crop: Option<&Crop>) -> (u32, f32) {
    if field.is_some() {
        return if crop.is_some_and(|c| c.ripe) { (0xf0d873, 3.6) } else { (0x8f9a4a, 3.0) };
    }
    match res {
        ResourceType::Wood => (0x2e5a2a, 1.4),
        ResourceType::Stone => (0xb8b8b8, 2.6),
        ResourceType::Gold => (0xf2c542, 2.6),
        ResourceType::Food => (0xc4533a, 2.2),
    }
}

/// Upsert a marker per sim row. Units/buildings get their team color (white
/// for unowned), nodes their resource color; markers ride the SIM position, so
/// the minimap is exact even when the 3D layer lerps.
#[allow(clippy::type_complexity)]
pub fn sync_blips(
    mut commands: Commands,
    mut assets: ResMut<BlipAssets>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut map: ResMut<BlipMap>,
    q_sim: Query<(
        &GameId,
        &Pos,
        Option<&Unit>,
        Option<&Building>,
        Option<&ResourceNode>,
        Option<&Owner>,
        Option<&FieldOf>,
        Option<&Crop>,
    )>,
    q_players: Query<&Player>,
    mut q_blips: Query<(&mut Transform, &mut MeshMaterial3d<StandardMaterial>), With<Blip>>,
) {
    let owner_color: HashMap<u64, u32> = q_players
        .iter()
        .map(|p| (p.player_id, PLAYER_COLORS[p.color as usize % PLAYER_COLORS.len()]))
        .collect();

    let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
    for (gid, pos, unit, bld, node, owner, field, crop) in &q_sim {
        let x = pos.pos.x.to_num::<f32>();
        let z = pos.pos.y.to_num::<f32>();
        let team = owner.and_then(|o| owner_color.get(&o.0).copied());
        // a field is the only blip whose COLOUR is live state (sown -> ripe);
        // everything else is spawn-time constant, so nothing else pays for it
        let restyle = field.is_some();
        let (color, size, y, moves) = if let Some(u) = unit {
            if u.garrisoned_in != 0 {
                continue; // sheltered units vanish from the field
            }
            (team.unwrap_or(0xffffff), 3.4, BLIP_Y_UNIT, true)
        } else if let Some(b) = bld {
            (team.unwrap_or(0xdddddd), building_def(b.kind).footprint as f32 + 4.0, BLIP_Y_BUILDING, false)
        } else if let Some(n) = node {
            let (c, s) = node_blip(n.res_type, field, crop);
            (c, s, if field.is_some() { BLIP_Y_FIELD } else { BLIP_Y_NODE }, false)
        } else {
            continue;
        };
        seen.insert(gid.0);
        let world = Vec3::new(x, y, z);
        match map.0.get(&gid.0) {
            Some(&e) => {
                if (moves || restyle) && let Ok((mut t, mut m)) = q_blips.get_mut(e) {
                    if moves {
                        t.translation = world;
                    }
                    if restyle {
                        let want = blip_mat(&mut assets, &mut mats, color);
                        if m.0 != want {
                            m.0 = want;
                            t.scale = Vec3::new(size, 1.0, size);
                        }
                    }
                }
            }
            None => {
                let mat = blip_mat(&mut assets, &mut mats, color);
                let e = commands
                    .spawn((
                        Blip,
                        crate::MatchScoped,
                        Mesh3d(assets.quad.clone()),
                        MeshMaterial3d(mat),
                        Transform::from_translation(world).with_scale(Vec3::new(size, 1.0, size)),
                        RenderLayers::layer(MINIMAP_LAYER),
                    ))
                    .id();
                map.0.insert(gid.0, e);
            }
        }
    }
    // dead rows lose their marker (garrisoned units too — they re-blip on exit)
    map.0.retain(|gid, e| {
        if seen.contains(gid) {
            true
        } else {
            commands.entity(*e).despawn();
            false
        }
    });
}

pub fn draw_view_rect(
    mut gizmos: Gizmos,
    cameras: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    field: Option<Res<HeightField>>,
) {
    let Ok((camera, transform)) = cameras.single() else { return };
    let Some(corners) = ground_footprint(camera, transform, field.as_deref()) else { return };
    for i in 0..4 {
        let from = corners[i];
        let to = corners[(i + 1) % 4];
        gizmos.line(
            Vec3::new(from.x, VIEW_RECT_Y, from.z),
            Vec3::new(to.x, VIEW_RECT_Y, to.z),
            Color::WHITE,
        );
    }
}

/// Keep the displayed map at the same physical size across UI and display scales.
pub fn update_minimap_viewport(
    windows: Query<&Window>,
    capture: Option<Res<crate::dev::CaptureTarget>>,
    ui_scale: Res<UiScale>,
    mut q_frame: Query<&mut Node, With<crate::ui::assets::MinimapFrame>>,
) {
    let Ok(window) = windows.single() else { return };
    let scale = (if capture.is_some() { 1.0 } else { window.scale_factor() }) * ui_scale.0;
    if let Ok(mut node) = q_frame.single_mut() {
        let size = SIZE as f32 / scale;
        let margin = MARGIN as f32 / scale;
        node.position_type = PositionType::Absolute;
        node.right = Val::Px(margin - 2.0);
        node.bottom = Val::Px(margin - 2.0);
        node.width = Val::Px(size + 4.0);
        node.height = Val::Px(size + 4.0);
    }
}

fn map_coordinate(node: &ComputedNode, transform: &UiGlobalTransform, cursor: Vec2) -> Option<Vec2> {
    let local = transform.try_inverse()?.transform_point2(cursor);
    let content = node.content_box();
    if content.size().cmple(Vec2::ZERO).any() {
        return None;
    }
    let uv = (local - content.min) / content.size();
    // UI transforms can move an exact content edge by a fraction of a pixel.
    if uv.min_element() < -1e-6 || uv.max_element() > 1.0 + 1e-6 {
        return None;
    }
    Some(uv.clamp(Vec2::ZERO, Vec2::ONE) * WORLD_SIZE as f32)
}

pub fn minimap_click(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    frames: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<crate::ui::assets::MinimapFrame>>,
    field: Option<Res<HeightField>>,
    mut state: ResMut<CameraState>,
    mut q_main: Query<&mut Transform, With<GameCamera>>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Ok(window) = windows.single() else { return };
    let Some(cursor) = window.physical_cursor_position() else { return };
    let Ok((node, transform, visibility)) = frames.single() else { return };
    if !visibility.get() { return; }
    let Some(world) = map_coordinate(node, transform, cursor) else { return };
    if let Ok(mut tf) = q_main.single_mut() {
        focus_on(&mut state, &mut tf, world.x, world.y, field.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saladin_sim::BuildingKind;

    #[test]
    fn private_map_texture_is_sampled_by_ui_and_supports_readback_in_both_modes() {
        for capture in [false, true] {
            let mut app = App::new();
            app.init_resource::<Assets<Image>>()
                .init_resource::<Assets<Mesh>>().init_resource::<Assets<StandardMaterial>>()
                .init_resource::<saladin_protocol::WorldConfig>()
                .insert_resource(crate::UiFont(Handle::default()))
                .add_systems(Startup, (spawn_minimap, crate::ui::command_center::setup).chain());
            let capture_image = if capture {
                let image = app.world_mut().resource_mut::<Assets<Image>>().add(
                    Image::new_target_texture(1920, 1080, TextureFormat::Rgba8UnormSrgb, None),
                );
                app.insert_resource(crate::dev::CaptureTarget(image.clone(), UVec2::new(1920, 1080)));
                Some(image)
            } else {
                None
            };
            app.update();
            let world = app.world_mut();
            let texture = world.resource::<MinimapTexture>().0.clone();
            assert_ne!(Some(texture.id()), capture_image.as_ref().map(Handle::id));
            let image = world.resource::<Assets<Image>>().get(&texture).unwrap();
            assert_eq!(image.size(), UVec2::splat(TEXTURE_SIZE));
            assert!(image.texture_descriptor.usage.contains(
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
            ));
            let mut cameras = world.query_filtered::<(&Camera, &RenderTarget, &Projection), With<MinimapCam>>();
            let (camera, target, projection) = cameras.single(world).unwrap();
            assert!(camera.viewport.is_none());
            assert!(camera.order < 0, "the map must render before the UI samples it");
            assert!(matches!(target, RenderTarget::Image(image) if image.handle.id() == texture.id()));
            assert!(matches!(projection, Projection::Orthographic(_)));
            let layers = world.query_filtered::<&RenderLayers, With<MinimapCam>>().single(world).unwrap();
            assert!(layers.intersects(&RenderLayers::layer(MINIMAP_LAYER)));
            assert!(!layers.intersects(&RenderLayers::layer(0)), "the minimap must not render the 3D battlefield again");
            assert_eq!(world.query_filtered::<&Mesh3d, With<MinimapTerrain>>().iter(world).count(), 1);
            let mut frames = world.query_filtered::<&ImageNode, With<crate::ui::assets::MinimapFrame>>();
            let image = frames.single(world).unwrap();
            assert_eq!(image.image.id(), texture.id());
            assert!(matches!(image.visual_box, bevy::ui::VisualBox::ContentBox));
            assert!(matches!(image.image_mode, bevy::ui::widget::NodeImageMode::Stretch));
        }
    }

    #[test]
    fn map_click_uses_physical_content_coordinates_at_every_ui_scale() {
        for dpi in [1.0, 1.25, 2.0] {
            for ui_scale in [0.8, 1.0, 1.5] {
                let mut app = App::new();
                app.init_resource::<ButtonInput<MouseButton>>()
                    // Near enough that the camera may stand over the very corner.
                    .insert_resource(CameraState { view_size: 14.0, target_view: 14.0, ..default() })
                    .insert_resource(UiScale(ui_scale))
                    .add_systems(Update, minimap_click);
                let mut window = Window::default();
                window.resolution = bevy::window::WindowResolution::new(2400, 2000);
                window.resolution.set_scale_factor_override(Some(dpi));
                let window = app.world_mut().spawn(window).id();
                app.world_mut().spawn((GameCamera, Transform::default()));
                let scale = dpi * ui_scale;
                let node = ComputedNode {
                    size: Vec2::splat(180.0 * scale),
                    border: bevy::sprite::BorderRect::all(3.0 * scale),
                    inverse_scale_factor: 1.0 / scale,
                    ..default()
                };
                let transform = UiGlobalTransform::from_translation(Vec2::new(400.0, 300.0) * dpi);
                let frame = app.world_mut().spawn((
                    crate::ui::assets::MinimapFrame, node, transform, InheritedVisibility::VISIBLE,
                )).id();
                for uv in [Vec2::ZERO, Vec2::splat(0.5), Vec2::ONE, Vec2::new(0.2, 0.8)] {
                    let local = node.content_box().min + uv * node.content_box().size();
                    let cursor = transform.affine().transform_point2(local);
                    app.world_mut().get_mut::<Window>(window).unwrap()
                        .set_physical_cursor_position(Some(cursor.as_dvec2()));
                    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().reset(MouseButton::Left);
                    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
                    app.update();
                    let center = app.world().resource::<CameraState>().target_center;
                    assert!(Vec2::new(center.x, center.z).distance(uv * WORLD_SIZE as f32) < 0.001,
                        "DPI {dpi}, UI {ui_scale}, UV {uv:?} selected {center:?}");
                }
                let before = app.world().resource::<CameraState>().target_center;
                let border = transform.affine().transform_point2(node.border_box().min + Vec2::splat(scale));
                app.world_mut().get_mut::<Window>(window).unwrap()
                    .set_physical_cursor_position(Some(border.as_dvec2()));
                app.world_mut().resource_mut::<ButtonInput<MouseButton>>().reset(MouseButton::Left);
                app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
                app.update();
                assert_eq!(app.world().resource::<CameraState>().target_center, before,
                    "clicking the frame must not move the camera");
                app.world_mut().get_mut::<InheritedVisibility>(frame).unwrap().set_if_neq(InheritedVisibility::HIDDEN);
                app.world_mut().get_mut::<Window>(window).unwrap()
                    .set_physical_cursor_position(Some(transform.affine().translation.as_dvec2()));
                app.world_mut().resource_mut::<ButtonInput<MouseButton>>().reset(MouseButton::Left);
                app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
                app.update();
                assert_eq!(app.world().resource::<CameraState>().target_center, before);
            }
        }
    }

    #[test]
    fn transformed_map_content_still_maps_to_the_same_world_coordinate() {
        let node = ComputedNode {
            size: Vec2::new(250.0, 180.0),
            border: bevy::sprite::BorderRect::axes(4.0, 7.0),
            padding: bevy::sprite::BorderRect::axes(3.0, 5.0),
            ..default()
        };
        let transform = UiGlobalTransform::from(bevy::math::Affine2 {
            matrix2: Mat2::from_angle(0.3) * Mat2::from_diagonal(Vec2::new(1.4, 0.8)),
            translation: Vec2::new(600.0, 350.0),
        });
        let uv = Vec2::new(0.3, 0.65);
        let cursor = transform.affine().transform_point2(node.content_box().min + node.content_box().size() * uv);
        assert!(map_coordinate(&node, &transform, cursor).unwrap().distance(uv * WORLD_SIZE as f32) < 0.001);
        assert!(map_coordinate(&ComputedNode::default(), &transform, cursor).is_none());
    }

    /// A farm's crop used to draw the SAME dot as a wild deer herd — same
    /// colour, same size — so the one view that should show a player his
    /// agricultural base showed him game instead.
    #[test]
    fn a_field_is_not_a_wild_herd_on_the_map() {
        let wild = node_blip(ResourceType::Food, None, None);
        let sown = node_blip(ResourceType::Food, Some(&FieldOf(1)), Some(&Crop::default()));
        let ripe = node_blip(ResourceType::Food, Some(&FieldOf(1)), Some(&Crop { ripe: true, standing: 0 }));
        assert_ne!(wild, sown, "a sown field draws as wild game");
        assert_ne!(sown, ripe, "a ripe field is not marked as ready");
        // and a field whose crop row is missing still reads as a field
        assert_eq!(node_blip(ResourceType::Food, Some(&FieldOf(1)), None), sown);
        // a field draws OVER its own farm, or the owner square buries it
        const { assert!(BLIP_Y_FIELD > BLIP_Y_BUILDING) };
        assert!(sown.1 < building_def(BuildingKind::Farm).footprint as f32 + 4.0);
    }
}
