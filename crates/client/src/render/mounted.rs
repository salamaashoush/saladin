use super::humanoid::{HumanPose, HumanoidRig, solve_chain};
use super::models::RigGroup as G;
use super::sync::{AnimState, RigHandle};
use crate::terrain::{HeightField, bed_height_at as height_at};
use bevy::prelude::*;
use saladin_sim::{UnitKind, unit_def};

pub const HORSE_LEGS: [[G; 2]; 4] = [
    [G::HorseUpperFL, G::HorseLowerFL],
    [G::HorseUpperFR, G::HorseLowerFR],
    [G::HorseUpperBL, G::HorseLowerBL],
    [G::HorseUpperBR, G::HorseLowerBR],
];

#[derive(Component)]
pub struct MountedRig {
    rider: HumanoidRig,
    legs: [[Vec3; 3]; 4],
    neck: Vec3,
    head: Vec3,
    tail: Vec3,
    height: f32,
    phase: f32,
    motion: f32,
    gallop: f32,
    previous: Option<Vec3>,
}

pub struct MountedPose {
    horse: Transform,
    legs: [[Transform; 2]; 4],
    neck: Transform,
    head: Transform,
    tail: Transform,
    rider: HumanPose,
}

impl MountedRig {
    pub fn from_parts(kind: UnitKind, parts: &[RigHandle], meshes: &Assets<Mesh>) -> Option<Self> {
        let find = |group| parts.iter().find(|p| p.group == group);
        find(G::RiderBody)?;
        let mut legs = [[Vec3::ZERO; 3]; 4];
        for leg in 0..4 {
            let upper = find(HORSE_LEGS[leg][0])?;
            let lower = find(HORSE_LEGS[leg][1])?;
            let positions = meshes
                .get(&lower.mesh)?
                .attribute(Mesh::ATTRIBUTE_POSITION)?
                .as_float3()?;
            let floor = positions.iter().map(|p| p[1]).min_by(f32::total_cmp)?;
            let mut hoof = Vec3::ZERO;
            let mut count = 0.0;
            for position in positions.iter().filter(|p| p[1] <= floor + 0.002) {
                hoof += Vec3::from_array(*position);
                count += 1.0;
            }
            legs[leg] = [upper.pivot, lower.pivot, lower.pivot + hoof / count];
        }
        Some(Self {
            rider: HumanoidRig::from_parts(kind, parts)?,
            legs,
            neck: find(G::HorseNeck)?.pivot,
            head: find(G::HorseHead)?.pivot,
            tail: find(G::HorseTail)?.pivot,
            height: unit_def(kind).height.to_num::<f32>(),
            phase: 0.0,
            motion: 0.0,
            gallop: 0.0,
            previous: None,
        })
    }

    pub fn request_gate_clearance(&mut self,requested:bool) {
        self.rider.request_gate_clearance(requested);
    }

    pub fn advance(
        &mut self,
        anim: &AnimState,
        time: f32,
        dt: f32,
        root: Transform,
        field: Option<&HeightField>,
    ) -> MountedPose {
        let h = self.height;
        let dt = dt.min(0.1);
        let ease = (dt * 10.0).min(1.0);
        let distance = self
            .previous
            .map_or(0.0, |last| root.translation.xz().distance(last.xz()))
            .min(anim.stride * dt * 2.0);
        self.previous = Some(root.translation);
        let speed = if dt > 0.0 { distance / dt } else { 0.0 };
        let moving = if distance > h * 0.0001 {
            (speed / (h * 0.7)).min(1.0)
        } else {
            0.0
        };
        self.motion += (moving - self.motion) * ease;
        let gallop = if anim.charging || anim.routing {
            1.0
        } else {
            ((speed / h - 1.5) / 1.3).clamp(0.0, 1.0)
        };
        self.gallop += (gallop - self.gallop) * ease;
        let stride = h * (0.75 + 0.8 * self.gallop);
        self.phase = (self.phase + distance / stride * std::f32::consts::TAU)
            .rem_euclid(std::f32::consts::TAU);
        let phase = self.phase + anim.phase;
        let duty = 0.64 - 0.20 * self.gallop;
        let mut goals = [Vec3::ZERO; 4];
        let mut ground = [0.0; 4];
        for leg in 0..4 {
            let walk_phase = [0.0, 0.5, 0.75, 0.25][leg];
            let run_phase = [0.46, 0.62, 0.0, 0.14][leg];
            let offset = walk_phase + (run_phase - walk_phase) * self.gallop;
            let cycle = (phase / std::f32::consts::TAU + offset).rem_euclid(1.0);
            let (travel, lift) = if cycle < duty {
                (0.5 - cycle / duty, 0.0)
            } else {
                let u = (cycle - duty) / (1.0 - duty);
                (
                    -0.5 + u * u * (3.0 - 2.0 * u),
                    (u * std::f32::consts::PI).sin() * h * (0.08 + 0.065 * self.gallop),
                )
            };
            let mut goal = self.legs[leg][2];
            goal.z += travel * stride * duty * self.motion;
            let world = root.transform_point(goal);
            ground[leg] = field.map_or(root.translation.y, |field| {
                height_at(field, world.x, world.z)
            });
            goal.y = (ground[leg] - root.translation.y) / root.scale.y + lift * self.motion;
            goals[leg] = goal;
        }
        let front = (ground[0] + ground[1]) * 0.5;
        let back = (ground[2] + ground[3]) * 0.5;
        let right = (ground[1] + ground[3]) * 0.5;
        let left = (ground[0] + ground[2]) * 0.5;
        let pitch = -(front - back).atan2(h * 0.55).clamp(-0.28, 0.28)
            + phase.sin() * 0.02 * self.motion * self.gallop;
        let roll = (right - left).atan2(h * 0.244).clamp(-0.22, 0.22);
        let rotation = Quat::from_rotation_z(roll) * Quat::from_rotation_x(pitch);
        let ground_lift = (front + back) * 0.5 - root.translation.y;
        let bob = ground_lift - h * 0.012 - h * self.motion * (0.065 + 0.045 * self.gallop)
            + (phase * 2.0).sin() * h * 0.012 * self.motion
            + (time * 1.3 + anim.phase).sin() * h * 0.002;
        let center = Vec3::Y * h * 0.65;
        let horse = Transform::from_translation(center + Vec3::Y * bob - rotation * center)
            .with_rotation(rotation);
        let legs = std::array::from_fn(|leg| {
            let goal = rotation.inverse() * (goals[leg] - horse.translation);
            let joints = solve_chain(
                self.legs[leg],
                goal,
                if leg < 2 { Vec3::Z } else { Vec3::NEG_Z },
            );
            [
                horse.mul_transform(joints[0]),
                horse.mul_transform(joints[1]),
            ]
        });
        let nod = (time * 1.1 + anim.phase).sin() * 0.018 + phase.sin() * 0.012 * self.motion;
        let neck_rotation = Quat::from_rotation_x(nod)
            * Quat::from_rotation_y((time * 0.7 + anim.phase).sin() * 0.025);
        let neck = Transform::from_translation(self.neck).with_rotation(neck_rotation);
        let head = Transform::from_translation(self.neck + neck_rotation * (self.head - self.neck))
            .with_rotation(
                neck_rotation * Quat::from_rotation_x((time * 2.1 + anim.phase).sin() * 0.012),
            );
        let tail = Transform::from_translation(self.tail).with_rotation(Quat::from_rotation_y(
            (time * 1.5 + anim.phase).sin() * 0.17,
        ));
        MountedPose {
            horse,
            legs,
            neck: horse.mul_transform(neck),
            head: horse.mul_transform(head),
            tail: horse.mul_transform(tail),
            rider: self.rider.advance(anim, time, (dt * 16.0).min(1.0)),
        }
    }
}

impl MountedPose {
    pub fn transform(&self, group: G, pivot: Vec3) -> Option<Transform> {
        match group {
            G::Body => Some(self.horse),
            G::HorseNeck => Some(self.neck),
            G::HorseHead => Some(self.head),
            G::HorseTail => Some(self.tail),
            _ => {
                for (leg, groups) in HORSE_LEGS.iter().enumerate() {
                    for (joint, &candidate) in groups.iter().enumerate() {
                        if group == candidate {
                            return Some(self.legs[leg][joint]);
                        }
                    }
                }
                self.rider
                    .transform(group, pivot)
                    .map(|pose| self.horse.mul_transform(pose))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::sync::Activity;
    use super::*;

    fn setup(kind: UnitKind) -> (MountedRig, Vec<RigHandle>) {
        let mut meshes = Assets::<Mesh>::default();
        let parts = super::super::models::units::unit_rig(kind)
            .into_iter()
            .map(|part| RigHandle {
                launch: part.launch,
                group: part.group,
                pivot: part.pivot,
                mesh: meshes.add(part.mesh),
            })
            .collect::<Vec<_>>();
        (
            MountedRig::from_parts(kind, &parts, &meshes)
                .expect("Salama's mounted rig must have articulated horse legs"),
            parts,
        )
    }

    fn animation(kind: UnitKind) -> AnimState {
        AnimState {
            kind,
            moving: false,
            combat: false,
            attack_cd: 0,
            engaged: false,
            braced: false,
            charging: false,
            routing: false,
            harvest: false,
            work_until: 0.0,
            activity: Activity::None,
            carrying: false,
            phase: 0.0,
            stride: 6.0,
        }
    }

    #[test]
    fn mounted_roster_passes_the_gate_and_lances_return_upright() {
        for faction in [saladin_sim::Faction::Ayyubid,saladin_sim::Faction::Crusader] {
            for kind in [UnitKind::Knight,UnitKind::HorseArcher,UnitKind::Mamluk] {
                let mut meshes=Assets::<Mesh>::default();
                let parts=super::super::models::baked::unit_rig(kind,faction).into_iter().map(|part|RigHandle {
                    group:part.group,pivot:part.pivot,launch:part.launch,mesh:meshes.add(part.mesh),
                }).collect::<Vec<_>>();
                let mut rig=MountedRig::from_parts(kind,&parts,&meshes).unwrap();
                let mut state=animation(kind);state.moving=true;
                let mut crossed=0;let mut last_tip=0.0f32;
                for frame in 0..80 {
                    let along=-4.0+frame as f32*0.12;
                    rig.request_gate_clearance(along.abs()<3.0);
                    let pose=rig.advance(&state,frame as f32*0.05,0.05,Transform::from_xyz(0.0,0.0,along),None);
                    for part in &parts {
                        let Some(transform)=pose.transform(part.group,part.pivot) else { continue };
                        for point in meshes.get(&part.mesh).unwrap().attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap() {
                            let point=transform.transform_point(Vec3::from_array(*point))+Vec3::Z*along;
                            if part.group==G::WeaponR && frame==79 { last_tip=last_tip.max(point.y); }
                            if point.z.abs()>0.25 || point.y<0.03 { continue; }
                            crossed+=1;
                            assert!(point.x.abs()<0.52,"{kind:?} {faction:?} {:?} strikes a gate jamb at {point:?}",part.group);
                            let t=(point.x/0.52).abs();
                            let rise=if faction==saladin_sim::Faction::Ayyubid {0.7072} else {0.52};
                            let curve=if faction==saladin_sim::Faction::Ayyubid {
                                ((4.0-(t+1.0).powi(2)).max(0.0)/3.0).sqrt()
                            } else {(1.0-t*t).max(0.0).sqrt()};
                            let ceiling=0.015+1.88-rise+rise*curve;
                            assert!(point.y<ceiling,"{kind:?} {faction:?} {:?} strikes the gate arch at {point:?}, ceiling {ceiling}",part.group);
                        }
                    }
                }
                assert!(crossed>100);
                if kind==UnitKind::Knight { assert!(last_tip>2.1,"the lance did not return upright: {last_tip}"); }
            }
        }
    }

    #[test]
    fn gate_clearance_does_not_override_an_active_cavalry_attack() {
        let (mut gate_rig,parts)=setup(UnitKind::Knight);
        let (mut plain_rig,_)=setup(UnitKind::Knight);
        let mut state=animation(UnitKind::Knight);
        gate_rig.request_gate_clearance(true);
        for frame in 0..40 {
            state.combat=frame>=20;state.attack_cd=if state.combat {12} else {0};
            let gate=gate_rig.advance(&state,frame as f32*0.05,0.05,Transform::IDENTITY,None);
            let plain=plain_rig.advance(&state,frame as f32*0.05,0.05,Transform::IDENTITY,None);
            if state.combat {
                let pivot=parts.iter().find(|part|part.group==G::WeaponR).unwrap().pivot;
                let a=gate.transform(G::WeaponR,pivot).unwrap();let b=plain.transform(G::WeaponR,pivot).unwrap();
                assert!(a.translation.distance(b.translation)<1e-5);
                assert!(a.rotation.dot(b.rotation).abs()>0.99999);
            }
        }
    }

    #[test]
    fn horse_knees_hocks_and_rider_remain_connected_from_walk_to_gallop() {
        for kind in [UnitKind::Knight, UnitKind::HorseArcher, UnitKind::Mamluk] {
            let (mut rig, parts) = setup(kind);
            let mut state = animation(kind);
            let mut root = Transform::default();
            let mut stride_seen = false;
            for frame in 0..360 {
                let speed = match frame {
                    0..=39 => 0.0,
                    40..=119 => 1.0,
                    120..=239 => 4.0,
                    _ => 0.0,
                };
                state.moving = speed > 0.0;
                state.charging = (160..240).contains(&frame);
                root.translation.z += speed * 0.05;
                let pose = rig.advance(&state, frame as f32 * 0.05, 0.05, root, None);
                for leg in 0..4 {
                    let joints = rig.legs[leg];
                    let upper = pose.legs[leg][0];
                    let lower = pose.legs[leg][1];
                    assert!(
                        upper
                            .transform_point(joints[1] - joints[0])
                            .distance(lower.translation)
                            < 0.00001,
                        "{kind:?} knee/hock detached, leg{leg}, frame{frame}"
                    );
                    assert!(
                        pose.horse
                            .transform_point(joints[0])
                            .distance(upper.translation)
                            < 0.00001,
                        "{kind:?} hip detached, leg{leg}, frame{frame}"
                    );
                    let hoof = lower.transform_point(joints[2] - joints[1]);
                    assert!(hoof.y >= -0.00001, "{kind:?} hoof below land {hoof:?}");
                    if frame > 320 {
                        assert!(
                            hoof.y.abs() < 0.004,
                            "{kind:?} standing hoof must return to land, {hoof:?}"
                        );
                    }
                    stride_seen |= hoof.y > 0.05;
                }
                let saddle = parts
                    .iter()
                    .find(|part| part.group == G::RiderBody)
                    .unwrap()
                    .pivot;
                let rider = pose.transform(G::RiderBody, saddle).unwrap();
                assert!(
                    rider
                        .translation
                        .distance(pose.horse.transform_point(saddle))
                        < 0.00001
                );
                assert!(
                    pose.neck
                        .transform_point(rig.head - rig.neck)
                        .distance(pose.head.translation)
                        < 0.00001
                );
            }
            assert!(stride_seen, "horse must lift its hooves in motion");
        }
    }

    #[test]
    fn horse_motion_follows_distance_and_holds_still_when_a_route_is_blocked() {
        let (mut rig, _) = setup(UnitKind::Knight);
        let mut state = animation(UnitKind::Knight);
        state.moving = true;
        let root = Transform::default();
        for frame in 0..120 {
            rig.advance(&state, frame as f32 * 0.05, 0.05, root, None);
        }
        assert_eq!(rig.phase, 0.0);
        assert_eq!(rig.motion, 0.0);
        let mut moving = root;
        moving.translation.z = 0.1;
        rig.advance(&state, 6.0, 0.05, moving, None);
        assert!(rig.phase > 0.0);
        assert!(rig.motion > 0.0);
    }

    #[test]
    fn mounted_weapons_follow_hands_and_lance_levels_during_a_charge() {
        let (mut rig, parts) = setup(UnitKind::Knight);
        let mut state = animation(UnitKind::Knight);
        state.moving = true;
        state.charging = true;
        let pose = rig.advance(&state, 0.0, 0.1, Transform::default(), None);
        let weapon = parts.iter().find(|p| p.group == G::WeaponR).unwrap();
        let lance = pose.transform(weapon.group, weapon.pivot).unwrap();
        assert!(
            (lance.rotation * Vec3::Y).dot(Vec3::Z) > 0.97,
            "lance must point forward above the horse's neck"
        );
        let forearm = parts.iter().find(|p| p.group == G::ForearmR).unwrap();
        let arm = pose.transform(forearm.group, forearm.pivot).unwrap();
        assert!(
            arm.transform_point(weapon.pivot - forearm.pivot)
                .distance(lance.translation)
                < 0.00001
        );
        assert!(
            !parts.iter().any(|part| part.group.is_wheel()),
            "horse joints cannot be wheel placeholders"
        );
    }
    #[test]
    fn planted_hooves_follow_sloped_ground_at_every_heading() {
        let seed = saladin_sim::compose_seed(3, 2);
        let field = crate::terrain::build_height_field(seed);
        let (x, z) = (8..saladin_sim::WORLD_SIZE - 8)
            .flat_map(|z| (8..saladin_sim::WORLD_SIZE - 8).map(move |x| (x, z)))
            .find(|&(x, z)| {
                (-2..=2).all(|dz| (-2..=2).all(|dx| saladin_sim::is_passable(seed, x + dx, z + dz)))
                    && (height_at(&field, x as f32 + 1.0, z as f32)
                        - height_at(&field, x as f32 - 1.0, z as f32))
                    .abs()
                        > 0.05
            })
            .expect("Salama's horse needs a walkable hillside");
        for heading in 0..4 {
            let (mut rig, _) = setup(UnitKind::Knight);
            let state = animation(UnitKind::Knight);
            let root = Transform::from_xyz(
                x as f32 + 0.5,
                height_at(&field, x as f32 + 0.5, z as f32 + 0.5),
                z as f32 + 0.5,
            )
            .with_rotation(Quat::from_rotation_y(
                heading as f32 * std::f32::consts::FRAC_PI_2,
            ));
            for frame in 0..40 {
                let pose = rig.advance(&state, frame as f32 * 0.05, 0.05, root, Some(&field));
                for leg in 0..4 {
                    let point = root.transform_point(
                        pose.legs[leg][1].transform_point(rig.legs[leg][2] - rig.legs[leg][1]),
                    );
                    assert!(
                        (point.y - height_at(&field, point.x, point.z)).abs() < 0.008,
                        "heading{heading}, leg{leg}: hoof {point:?} misses sloped ground"
                    );
                }
            }
        }
    }
}
