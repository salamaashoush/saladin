use super::models::RigGroup as G;
use super::sync::{AnimState, RigHandle};
use bevy::prelude::*;
use saladin_sim::{UnitKind, unit_def};

#[derive(Clone, Copy)]
struct Arm {
    shoulder: Vec3,
    elbow: Vec3,
    palm: Vec3,
}

#[derive(Component)]
pub struct HumanoidRig {
    arms: [Arm; 2],
    string_tips: Option<[Vec3; 2]>,
    attack: f32,
    brace: f32,
    posture: Quat,
    last_cooldown: i32,
    cooldown_at: f32,
    period: i32,
    height: f32,
    hip: Vec3,
    mounted: bool,
    clearance: f32,
    clearance_requested: bool,
}

pub struct HumanPose {
    arms: [[Transform; 3]; 2],
    strings: Option<[Transform; 2]>,
    body: Transform,
    legs: [Quat; 2],
}

impl HumanoidRig {
    pub fn from_parts(kind: UnitKind, parts: &[RigHandle]) -> Option<Self> {
        let pivot = |group| parts.iter().find(|p| p.group == group).map(|p| p.pivot);
        let arm = |upper, lower, weapon| {
            Some(Arm {
                shoulder: pivot(upper)?,
                elbow: pivot(lower)?,
                palm: pivot(weapon).unwrap_or(pivot(lower)? * 2.0 - pivot(upper)?),
            })
        };
        let h = (pivot(G::ArmL)?.y - pivot(G::ForearmL)?.y) / 0.17;
        Some(Self {
            height: h,
            hip: pivot(G::RiderBody).unwrap_or(Vec3::Y * h * 0.46),
            mounted: pivot(G::RiderBody).is_some(),
            clearance:0.0,
            clearance_requested:false,
            arms: [
                arm(G::ArmL, G::ForearmL, G::WeaponL)?,
                arm(G::ArmR, G::ForearmR, G::WeaponR)?,
            ],
            string_tips: pivot(G::StringTop)
                .zip(pivot(G::StringBottom))
                .map(|(a, b)| [a, b]),
            attack: 0.0,
            brace: 0.0,
            posture: Quat::IDENTITY,
            last_cooldown: 0,
            cooldown_at: 0.0,
            period: unit_def(kind).attack_ticks.max(1),
        })
    }

    pub fn request_gate_clearance(&mut self,requested:bool) {
        self.clearance_requested=requested;
    }

    pub fn advance(&mut self, anim: &AnimState, time: f32, ease: f32) -> HumanPose {
        let h = self.height;
        let clear=if self.clearance_requested && !anim.combat && !anim.charging {1.0} else {0.0};
        self.clearance+=(clear-self.clearance)*(ease*1.6).min(1.0);
        let tp = time + anim.phase;
        let attack =
            if anim.combat && !anim.routing && (!anim.moving || anim.kind == UnitKind::HorseArcher)
            {
                1.0
            } else {
                0.0
            };
        let brace = if anim.braced && !anim.routing {
            1.0
        } else {
            0.0
        };
        self.attack += (attack - self.attack) * ease;
        self.brace += (brace - self.brace) * ease;
        let bow = if anim.routing {
            0.24
        } else if anim.charging {
            0.16
        } else {
            0.0
        };
        self.posture = self.posture.slerp(Quat::from_rotation_x(bow), ease);
        let urgency = if anim.routing {
            1.6
        } else if anim.charging {
            1.35
        } else {
            1.0
        };
        let walk = if anim.moving && !self.mounted {
            (tp * (3.5 + anim.stride * 2.4) * urgency).sin()
        } else {
            0.0
        };
        if anim.attack_cd != self.last_cooldown {
            if anim.attack_cd > self.last_cooldown {
                self.period = anim.attack_cd.max(1);
            }
            self.last_cooldown = anim.attack_cd;
            self.cooldown_at = time;
        }
        let remaining = (anim.attack_cd as f32
            - (time - self.cooldown_at) / saladin_sim::COMBAT_DT.to_num::<f32>())
        .max(0.0);
        let progress = (1.0 - remaining / self.period as f32).clamp(0.0, 1.0);
        let strike = (1.0 - progress / 0.22).max(0.0);
        let draw = progress;
        let mut goals = [Vec3::ZERO; 2];
        let mut weapons = [Quat::IDENTITY; 2];
        for side in 0..2 {
            let sign = if side == 0 { 1.0 } else { -1.0 };
            let swing = if anim.moving && !self.mounted {
                walk * sign * if anim.routing { 0.8 } else { 0.25 }
            } else {
                (tp * 1.6 + side as f32 * 1.7).sin() * 0.04
            };
            let rotation = Quat::from_rotation_x(swing);
            let arm = self.arms[side];
            goals[side] = if self.mounted {
                arm.shoulder + Vec3::new(-sign * 0.05, -0.31, 0.1) * h
            } else {
                arm.shoulder + rotation * (arm.palm - arm.shoulder) * 0.975
            };
            weapons[side] = Quat::from_rotation_x(swing * 0.4);
        }
        if anim.kind==UnitKind::Knight && !anim.combat && !anim.charging {
            weapons[1]=weapons[1].slerp(Quat::from_rotation_x(1.05),self.clearance);
        }
        let mut fighting = goals;
        let mut armed = weapons;
        match anim.kind {
            UnitKind::Archer | UnitKind::HorseArcher => {
                fighting[0] = self.arms[0].shoulder + Vec3::new(0.06, 0.015, 0.29) * h;
                fighting[1] = fighting[0] + Vec3::new(0.055, 0.01, -0.072 - draw * 0.16) * h;
                armed[0] = Quat::from_rotation_z(-0.06);
            }
            UnitKind::Crossbowman => {
                fighting[0] = self.arms[0].shoulder + Vec3::new(0.10, -0.07, 0.23) * h;
                fighting[1] = fighting[0] + Vec3::new(0.035, -0.014, -0.09) * h;
                armed[0] = Quat::from_rotation_x(-0.025 + strike * 0.035);
            }
            UnitKind::Spearman => {
                let set = self.attack.max(self.brace);
                fighting[1] = self.arms[1].shoulder
                    + Vec3::new(-0.025, -0.17, 0.17 + strike * 0.09 * self.attack) * h;
                fighting[0] = self.arms[0].shoulder + Vec3::new(0.025, -0.20, 0.12) * h;
                armed[1] = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2 - 0.05);
                armed[0] = Quat::from_rotation_y(1.05);
                for side in 0..2 {
                    goals[side] = goals[side].lerp(fighting[side], set);
                    weapons[side] = weapons[side].slerp(armed[side], set);
                }
            }
            UnitKind::Sergeant | UnitKind::Mamluk => {
                fighting[1] = self.arms[1].shoulder
                    + Vec3::new(0.025, 0.17 - strike * 0.33, 0.14 + strike * 0.1) * h;
                fighting[0] = self.arms[0].shoulder + Vec3::new(0.025, -0.20, 0.12) * h;
                armed[1] = Quat::from_rotation_z(-0.35 + strike * 0.6)
                    * Quat::from_rotation_x(-0.35 + strike * 1.95);
                armed[0] = Quat::from_rotation_y(1.05);
            }
            UnitKind::Knight => {
                let set = self.attack.max(if anim.charging && !anim.routing {
                    1.0
                } else {
                    0.0
                });
                fighting[1] = self.arms[1].shoulder
                    + Vec3::new(0.025, -0.23, 0.17 + strike * 0.06 * self.attack) * h;
                fighting[0] = self.arms[0].shoulder + Vec3::new(-0.035, -0.22, 0.13) * h;
                armed[1] = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2 - 0.04);
                armed[0] = Quat::from_rotation_y(0.65);
                for side in 0..2 {
                    goals[side] = goals[side].lerp(fighting[side], set);
                    weapons[side] = weapons[side].slerp(armed[side], set);
                }
            }
            UnitKind::Naffatun => {
                fighting[1] = self.arms[1].shoulder
                    + Vec3::new(0.025, 0.17 - strike * 0.27, -0.10 + strike * 0.37) * h;
                armed[1] = Quat::from_rotation_x(strike * 0.7);
            }
            _ => {}
        }
        if !matches!(anim.kind, UnitKind::Spearman | UnitKind::Knight) {
            for side in 0..2 {
                goals[side] = goals[side].lerp(fighting[side], self.attack);
                weapons[side] = weapons[side].slerp(armed[side], self.attack);
            }
        }
        let arms = std::array::from_fn(|side| {
            let pole = if side == 0 {
                Vec3::new(-1.0, -0.35, -0.3)
            } else {
                Vec3::new(1.0, 0.1, -0.3)
            };
            solve_arm(self.arms[side], goals[side], pole, weapons[side])
        });
        let strings = self.string_tips.map(|tips| {
            std::array::from_fn(|index| {
                let weapon = arms[0][2];
                let tip = weapon.transform_point(tips[index] - self.arms[0].palm);
                let rest_center =
                    Vec3::new(self.arms[0].palm.x, self.arms[0].palm.y, tips[index].z);
                let resting = weapon.transform_point(rest_center - self.arms[0].palm);
                let draw_point = resting.lerp(arms[1][2].translation, self.attack);
                let delta = draw_point - tip;
                let length = (tips[index].y - self.arms[0].palm.y).abs();
                Transform::from_translation(tip)
                    .with_rotation(Quat::from_rotation_arc(
                        if index == 0 { -Vec3::Y } else { Vec3::Y },
                        delta.normalize_or_zero(),
                    ))
                    .with_scale(Vec3::new(1.0, delta.length() / length, 1.0))
            })
        });
        let hip = self.hip;
        let body =
            Transform::from_translation(hip - self.posture * hip).with_rotation(self.posture);
        let stance = if anim.engaged { 0.2 } else { 0.0 };
        let stride = walk * 0.55 * if anim.routing { 1.4 } else { 1.0 };
        HumanPose {
            arms,
            strings,
            body,
            legs: [
                Quat::from_rotation_x(stride + stance),
                Quat::from_rotation_x(-stride - stance),
            ],
        }
    }
}

fn solve_arm(arm: Arm, goal: Vec3, pole: Vec3, wrist: Quat) -> [Transform; 3] {
    let upper = arm.elbow - arm.shoulder;
    let lower = arm.palm - arm.elbow;
    let (a, b) = (upper.length(), lower.length());
    let delta = goal - arm.shoulder;
    let direction = delta.normalize_or(Vec3::NEG_Y);
    let distance = delta
        .length()
        .clamp((a - b).abs() + 0.00001, a + b - 0.00001);
    let goal = arm.shoulder + direction * distance;
    let projected = pole - direction * pole.dot(direction);
    let perpendicular = projected
        .try_normalize()
        .unwrap_or_else(|| direction.any_orthonormal_vector());
    let along = (a * a + distance * distance - b * b) / (2.0 * distance);
    let altitude = (a * a - along * along).max(0.0).sqrt();
    let elbow = arm.shoulder + direction * along + perpendicular * altitude;
    [
        Transform::from_translation(arm.shoulder).with_rotation(Quat::from_rotation_arc(
            upper / a,
            (elbow - arm.shoulder) / a,
        )),
        Transform::from_translation(elbow)
            .with_rotation(Quat::from_rotation_arc(lower / b, (goal - elbow) / b)),
        Transform::from_translation(goal).with_rotation(wrist),
    ]
}

pub(super) fn solve_chain(joints: [Vec3; 3], goal: Vec3, pole: Vec3) -> [Transform; 3] {
    solve_arm(
        Arm {
            shoulder: joints[0],
            elbow: joints[1],
            palm: joints[2],
        },
        goal,
        pole,
        Quat::IDENTITY,
    )
}

impl HumanPose {
    pub fn transform(&self, group: G, pivot: Vec3) -> Option<Transform> {
        let pose = match group {
            G::Body | G::RiderBody => {
                return Some(self.body.mul_transform(Transform::from_translation(pivot)));
            }
            G::LegL => return Some(Transform::from_translation(pivot).with_rotation(self.legs[0])),
            G::LegR => return Some(Transform::from_translation(pivot).with_rotation(self.legs[1])),
            G::ArmL => self.arms[0][0],
            G::ForearmL => self.arms[0][1],
            G::WeaponL => self.arms[0][2],
            G::ArmR => self.arms[1][0],
            G::ForearmR => self.arms[1][1],
            G::WeaponR => self.arms[1][2],
            G::StringTop => self.strings?[0],
            G::StringBottom => self.strings?[1],
            _ => return None,
        };
        Some(self.body.mul_transform(pose))
    }
}

#[cfg(test)]
mod tests {
    use super::super::sync::Activity;
    use super::*;

    fn rig(kind: UnitKind) -> HumanoidRig {
        let parts = super::super::models::units::unit_rig(kind)
            .into_iter()
            .map(|p| RigHandle {
                launch: p.launch,
                group: p.group,
                pivot: p.pivot,
                mesh: Handle::default(),
            })
            .collect::<Vec<_>>();
        HumanoidRig::from_parts(kind, &parts).expect("Salama's infantry rig must articulate")
    }

    fn animation(kind: UnitKind) -> AnimState {
        AnimState {
            kind,
            moving: false,
            combat: true,
            attack_cd: 0,
            engaged: true,
            braced: false,
            charging: false,
            routing: false,
            harvest: false,
            work_until: 0.0,
            activity: Activity::None,
            carrying: false,
            phase: 0.0,
            stride: 2.5,
        }
    }

    #[test]
    fn infantry_elbows_palms_and_equipment_stay_connected_through_every_pose() {
        for kind in [
            UnitKind::Spearman,
            UnitKind::Archer,
            UnitKind::Crossbowman,
            UnitKind::Sergeant,
            UnitKind::Imam,
            UnitKind::Chaplain,
            UnitKind::Naffatun,
        ] {
            let mut rig = rig(kind);
            let mut state = animation(kind);
            for frame in 0..240 {
                state.routing = frame >= 160;
                state.moving = frame >= 120;
                state.braced = frame >= 80 && frame < 120;
                let pose = rig.advance(&state, frame as f32 * 0.05, 0.6);
                for (side, groups) in [
                    [G::ArmL, G::ForearmL, G::WeaponL],
                    [G::ArmR, G::ForearmR, G::WeaponR],
                ]
                .into_iter()
                .enumerate()
                {
                    let arm = rig.arms[side];
                    let upper = pose.transform(groups[0], arm.shoulder).unwrap();
                    let lower = pose.transform(groups[1], arm.elbow).unwrap();
                    let weapon = pose.transform(groups[2], arm.palm).unwrap();
                    assert!(
                        upper
                            .transform_point(arm.elbow - arm.shoulder)
                            .distance(lower.translation)
                            < 0.00001,
                        "{kind:?} elbow frame{frame}"
                    );
                    assert!(
                        lower
                            .transform_point(arm.palm - arm.elbow)
                            .distance(weapon.translation)
                            < 0.00001,
                        "{kind:?} palm frame{frame}"
                    );
                    assert!(
                        pose.body
                            .transform_point(arm.shoulder)
                            .distance(upper.translation)
                            < 0.00001,
                        "{kind:?} shoulder frame{frame}"
                    );
                }
            }
        }
    }

    #[test]
    fn archers_keep_the_bow_upright_and_draw_both_string_halves_to_the_palm() {
        let mut rig = rig(UnitKind::Archer);
        let mut state = animation(UnitKind::Archer);
        let mut min_draw = f32::INFINITY;
        let mut max_draw = 0.0_f32;
        for frame in 0..100 {
            state.attack_cd = 6 - (frame / 4) % 6;
            let pose = rig.advance(&state, frame as f32 * 0.05, 1.0);
            let bow = pose.arms[0][2];
            assert!((bow.rotation * Vec3::Y).dot(Vec3::Y) > 0.99);
            assert!(bow.translation.z > rig.arms[0].shoulder.z + 0.2);
            let palm = pose.arms[1][2].translation;
            let distance = bow.translation.distance(palm);
            min_draw = min_draw.min(distance);
            max_draw = max_draw.max(distance);
            for index in 0..2 {
                let length = (rig.string_tips.unwrap()[index].y - rig.arms[0].palm.y).abs();
                let point = pose.strings.unwrap()[index]
                    .transform_point(Vec3::Y * length * if index == 0 { -1.0 } else { 1.0 });
                assert!(point.distance(palm) < 0.00001);
            }
        }
        assert!(
            max_draw - min_draw > 0.06,
            "the bowstring must actually draw and release"
        );
    }

    #[test]
    fn braced_spear_points_forward_while_both_hands_remain_in_front() {
        let mut rig = rig(UnitKind::Spearman);
        let mut state = animation(UnitKind::Spearman);
        state.combat = false;
        state.braced = true;
        let pose = rig.advance(&state, 0.0, 1.0);
        assert!((pose.arms[1][2].rotation * Vec3::Y).dot(Vec3::Z) > 0.99);
        assert!(pose.arms[0][2].translation.z > 0.0);
        assert!(pose.arms[1][2].translation.z > 0.0);
    }
}
