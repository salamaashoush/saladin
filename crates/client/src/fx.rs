//! Projectile arcs (port of the SaladinGame `arrows` loop): each ranged strike
//! from the sim's ShotEvents spawns a short-lived arrow that flies a parabolic
//! arc from shooter to target over 0.22 s. Mangonel shots fly a slow boulder
//! on a high arc instead, and every projectile bursts into dust on impact.

use crate::render::sync::Particle;
use crate::terrain::{HeightField, height_at};
use bevy::mesh::{Meshable, MeshBuilder};
use bevy::prelude::*;
use saladin_protocol::ShotEvents;

#[derive(Component)]
pub struct Arrow {
    pub from: Vec3,
    pub to: Vec3,
    pub t: f32,
    pub stone: bool,
    pub fire: bool,
    pub crossbow: bool,
}

#[derive(Resource)]
pub struct ArrowAssets {
    pub mesh: Handle<Mesh>,
    pub stone: Handle<Mesh>,
    pub stone_mat: Handle<StandardMaterial>,
    pub arrow_mat: Handle<StandardMaterial>,
    pub firepot: Handle<Mesh>,
    pub firepot_mat: Handle<StandardMaterial>,
}

pub fn build_arrow_assets(
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
) -> ArrowAssets {
    ArrowAssets {
        mesh: meshes.add(arrow_mesh()),
        arrow_mat: mats.add(StandardMaterial { perceptual_roughness:0.7, ..default() }),
        firepot: meshes.add(Sphere::new(0.075).mesh().uv(12,8)),
        firepot_mat: mats.add(StandardMaterial { base_color:Color::srgb_u8(0x91,0x54,0x35),perceptual_roughness:0.9,..default() }),
        stone: meshes.add(Sphere::new(0.22).mesh().uv(8, 6)),
        stone_mat: mats.add(StandardMaterial {
            base_color: Color::srgb_u8(0x7a, 0x76, 0x70),
            perceptual_roughness: 0.95,
            ..default()
        }),
    }
}

fn arrow_mesh() -> Mesh {
    let mut parts=vec![(Cylinder::new(0.009,0.48).mesh().resolution(8).build(),Transform::IDENTITY,0x80603eu32),
        (Cone { radius:0.022,height:0.075 }.mesh().resolution(8).build(),Transform::from_xyz(0.0,0.273,0.0),0x777b7a)];
    for angle in [0.0,std::f32::consts::TAU/3.0,std::f32::consts::TAU*2.0/3.0] {
        parts.push((Mesh::from(Cuboid::new(0.04,0.09,0.003)),
            Transform::from_rotation(Quat::from_rotation_y(angle))*Transform::from_xyz(0.018,-0.19,0.0),0xbbb8a6));
    }
    let mut result=None;
    for (mut mesh,transform,color) in parts {
        let c=Color::srgb_u8((color>>16) as u8,(color>>8) as u8,color as u8).to_linear().to_f32_array();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR,vec![c;mesh.count_vertices()]);
        mesh.transform_by(transform);
        if let Some(result)=&mut result { Mesh::merge(result,&mesh).unwrap(); } else { result=Some(mesh); }
    }
    result.unwrap()
}

/// Drain the sim's per-combat-tick shot list into projectile entities.
pub fn spawn_arrows(
    mut commands: Commands,
    mut shots: ResMut<ShotEvents>,
    assets: Res<ArrowAssets>,
    field: Res<HeightField>,
    map: Res<crate::render::sync::RenderMap>,
    roots: Query<(&Transform, Option<&Children>, Option<&crate::render::launch::LaunchSites>, Option<&crate::render::sync::AnimState>)>,
    points: Query<(&Transform, &crate::render::launch::LaunchPoint, Option<&bevy::mesh::morph::MeshMorphWeights>)>,
) {
    for s in shots.0.drain(..) {
        let to = Vec3::new(s.to.x.to_num(), height_at(&field, s.to.x.to_num(), s.to.y.to_num()) + 0.5, s.to.y.to_num());
        let fallback = Vec3::new(s.from.x.to_num(), height_at(&field, s.from.x.to_num(), s.from.y.to_num()) + 0.6, s.from.y.to_num());
        let root=map.0.get(&s.shooter).and_then(|entity|roots.get(*entity).ok());
        let fire=root.and_then(|(_,_,_,anim)|anim).is_some_and(|anim|anim.kind==saladin_sim::UnitKind::Naffatun);
        let from = root
            .and_then(|(root, children, sites, _)| {
                if let Some(sites) = sites {
                    return sites.0.iter().map(|site| root.transform_point(*site))
                        .min_by(|a,b| a.distance_squared(to).total_cmp(&b.distance_squared(to)));
                }
                children?.iter().find_map(|child| {
                    let (part, point, weights) = points.get(child).ok()?;
                    Some(root.transform_point(part.transform_point(point.position(weights))))
                })
            }).unwrap_or(fallback);
        let (mesh, mat) = if s.stone {
            (assets.stone.clone(), assets.stone_mat.clone())
        } else if fire {
            (assets.firepot.clone(),assets.firepot_mat.clone())
        } else {
            (assets.mesh.clone(), assets.arrow_mat.clone())
        };
        commands.spawn((
            Arrow {
                from,
                to,
                t: 0.0,
                stone: s.stone,
                fire,
                crossbow: root.and_then(|(_, _, _, anim)| anim)
                    .is_some_and(|anim| anim.kind == saladin_sim::UnitKind::Crossbowman),
            },
            Mesh3d(mesh),
            MeshMaterial3d(mat),
            Transform::from_translation(from),
        ));
    }
}

pub fn fly_arrows(
    mut commands: Commands,
    time: Res<Time>,
    field: Res<HeightField>,
    assets: Res<crate::render::sync::RenderAssets>,
    rmats: Res<crate::render::sync::RenderMaterials>,
    mut q: Query<(Entity, &mut Arrow, &mut Transform)>,
) {
    for (e, mut a, mut tf) in &mut q {
        let (dur, peak) = if a.stone { (0.8, 3.2) } else if a.fire { (0.4,1.6) } else { (0.22, 1.1) };
        a.t += time.delta_secs() / dur;
        if a.t >= 1.0 {
            // impact burst: dust ring for stones, a small puff for arrows
            let ty = height_at(&field, a.to.x, a.to.z);
            let n = if a.stone || a.fire { 7 } else { 2 };
            let h01 = |x: f32| ((x * 43758.5453).sin() * 0.5 + 0.5).abs();
            for i in 0..n {
                let k = a.to.x * 3.7 + a.to.z * 5.1 + i as f32 * 1.618;
                let ang = h01(k) * std::f32::consts::TAU;
                let r = if a.stone { 0.5 } else { 0.2 };
                commands.spawn((
                    Particle {
                        vel: Vec3::new(ang.cos() * r * 1.4, 0.9 + h01(k + 1.0) * 0.6, ang.sin() * r * 1.4),
                        age: 0.0,
                        life: 0.35 + h01(k + 2.0) * 0.3,
                        base: if a.stone { 0.2 + h01(k + 3.0) * 0.14 } else { 0.1 },
                    },
                    Mesh3d(if a.fire { assets.flame.clone() } else { assets.puff.clone() }),
                    MeshMaterial3d(if a.fire { rmats.flame.clone() } else { rmats.smoke_light.clone() }),
                    Transform::from_xyz(a.to.x + ang.cos() * r, ty + 0.15, a.to.z + ang.sin() * r)
                        .with_scale(Vec3::splat(0.01)),
                ));
            }
            commands.entity(e).despawn();
            continue;
        }
        let (position, tangent) = flight(a.from, a.to, a.t, peak);
        tf.translation = position;
        tf.rotation = if a.stone || a.fire {
            Quat::from_rotation_x(a.t * 7.0)
        } else {
            Quat::from_rotation_arc(Vec3::Y, tangent.normalize_or(Vec3::Y))
        };
    }
}

fn flight(from: Vec3, to: Vec3, t: f32, peak: f32) -> (Vec3, Vec3) {
    let angle = t * std::f32::consts::PI;
    (from.lerp(to, t) + Vec3::Y * angle.sin() * peak,
        to - from + Vec3::Y * angle.cos() * std::f32::consts::PI * peak)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevated_shots_begin_at_the_weapon_and_land_at_the_target() {
        let from = Vec3::new(2.0, 8.0, 3.0);
        let to = Vec3::new(12.0, 1.0, 6.0);
        assert!(flight(from, to, 0.0, 3.2).0.distance(from) < 1e-5);
        assert!(flight(from, to, 1.0, 3.2).0.distance(to) < 1e-5);
        for i in 1..99 {
            let t = i as f32 / 100.0;
            let (point, tangent) = flight(from, to, t, 3.2);
            let next = flight(from, to, t + 0.0001, 3.2).0;
            assert!(tangent.normalize().dot((next-point).normalize()) > 0.999);
        }
    }
}

/// Dust kicked up at a melee strike's apex — the same cycle math as the
/// animator's ArmR swing, so the puff lands on the beat of the chop.
pub fn melee_strike_dust(
    time: Res<Time>,
    mut commands: Commands,
    assets: Res<crate::render::sync::RenderAssets>,
    rmats: Res<crate::render::sync::RenderMaterials>,
    cam_state: Res<crate::camera::CameraState>,
    q: Query<(&crate::render::sync::AnimState, &Transform)>,
) {
    if cam_state.view_size >= 34.0 {
        return;
    }
    let t = time.elapsed_secs();
    let dt = time.delta_secs();
    for (anim, tf) in &q {
        if !anim.combat {
            continue;
        }
        // the def is the truth: the Mangonel became `ranged` (its shots fly as
        // boulders now) and three kinds were appended since this was a list
        let def = saladin_sim::unit_def(anim.kind);
        if def.ranged {
            continue;
        }
        // strike apex = sin(tp*4) peaking; fire once per swing cycle
        let tp = t + anim.phase;
        let cycles_now = ((tp * 4.0) / std::f32::consts::TAU + 0.25).floor();
        let cycles_prev = (((tp - dt) * 4.0) / std::f32::consts::TAU + 0.25).floor();
        if cycles_now <= cycles_prev {
            continue;
        }
        let fwd = tf.rotation * Vec3::Z;
        let splash = def.splash.to_num::<f32>();
        if splash > 0.0 {
            // naft: the burst is the WEAPON, so it is drawn at its real radius
            let at = tf.translation + fwd * def.range.to_num::<f32>();
            for i in 0..6 {
                let ang = i as f32 / 6.0 * std::f32::consts::TAU + anim.phase;
                commands.spawn((
                    Particle {
                        vel: Vec3::new(ang.cos() * splash * 1.6, 1.1, ang.sin() * splash * 1.6),
                        age: 0.0,
                        life: 0.45,
                        base: 0.18,
                    },
                    Mesh3d(assets.flame.clone()),
                    MeshMaterial3d(rmats.flame.clone()),
                    Transform::from_translation(at + Vec3::Y * 0.35).with_scale(Vec3::splat(0.01)),
                ));
            }
            continue;
        }
        let at = tf.translation + fwd * 0.7;
        commands.spawn((
            Particle {
                vel: Vec3::new(fwd.x * 0.3, 0.7, fwd.z * 0.3),
                age: 0.0,
                life: 0.3,
                base: 0.12,
            },
            Mesh3d(assets.puff.clone()),
            MeshMaterial3d(rmats.smoke_light.clone()),
            Transform::from_translation(at + Vec3::Y * 0.3).with_scale(Vec3::splat(0.01)),
        ));
    }
}
