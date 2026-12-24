//! Joint maths shared by every clip: a posed man, a posed horse, and the
//! skinning transforms they become.

use bevy::prelude::*;

use super::rig::{bone, man};

/// Takes a resting vertex to its posed place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bone {
    pub turn: Quat,
    pub shift: Vec3,
}

impl Default for Bone {
    fn default() -> Self {
        Self { turn: Quat::IDENTITY, shift: Vec3::ZERO }
    }
}

impl Bone {
    /// Turns about a resting pivot that ends up at `at`.
    pub fn about(rest: Vec3, at: Vec3, turn: Quat) -> Self {
        Self { turn, shift: at - turn * rest }
    }

    pub fn apply(&self, point: Vec3) -> Vec3 {
        self.turn * point + self.shift
    }

    pub fn then(&self, outer: &Bone) -> Self {
        Self { turn: outer.turn * self.turn, shift: outer.turn * self.shift + outer.shift }
    }
}

pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Bends a two-segment limb so its end reaches `goal`, with the middle joint
/// toward `pole`, which at rest is toward `resting`. Out of reach means
/// straight.
pub fn bend(rest: [Vec3; 3], resting: Vec3, root: Vec3, goal: Vec3, pole: Vec3) -> ([Bone; 2], Vec3) {
    let (upper, lower) = (rest[1] - rest[0], rest[2] - rest[1]);
    let (a, b) = (upper.length(), lower.length());
    let delta = goal - root;
    let along = delta.normalize_or(Vec3::NEG_Y);
    let distance = delta.length().clamp((a - b).abs() + 1e-3, a + b - 1e-4);
    let side = (pole - along * pole.dot(along)).try_normalize().unwrap_or_else(|| along.any_orthonormal_vector());
    let forward = (a * a + distance * distance - b * b) / (2.0 * distance);
    let out = (a * a - forward * forward).max(0.0).sqrt();
    let middle = root + along * forward + side * out;
    let end = root + along * distance;
    // Turning by the shortest arc would spin a limb raised overhead; keeping
    // the joint's own side as the second axis never does.
    let frame = |way: Vec3, side: Vec3| {
        let way = way.normalize_or(Vec3::NEG_Y);
        let side = side.reject_from_normalized(way).try_normalize().unwrap_or_else(|| way.any_orthonormal_vector());
        Quat::from_mat3(&Mat3::from_cols(side, way.cross(side), way))
    };
    let turn = |from: Vec3, to: Vec3| frame(to, side) * frame(from, resting).inverse();
    (
        [
            Bone::about(rest[0], root, turn(upper, middle - root)),
            Bone::about(rest[1], middle, turn(lower, end - middle)),
        ],
        end,
    )
}

fn turn(euler: Vec3) -> Quat {
    Quat::from_rotation_y(euler.y) * Quat::from_rotation_x(euler.x) * Quat::from_rotation_z(euler.z)
}

/// Where the elbows point when the arms hang.
const ELBOWS: [Vec3; 2] = [Vec3::new(0.7, -0.2, -0.8), Vec3::new(-0.7, -0.2, -0.8)];

/// One instant of a man. Lengths are in units of his proportion, angles in
/// radians. Euler triples are pitch forward, yaw left, roll right.
#[derive(Clone, Copy, Debug)]
pub struct Man {
    pub ground: Bone,
    pub hips: Vec3,
    pub hips_turn: Vec3,
    pub chest: Vec3,
    pub head: Vec3,
    pub feet: [Vec3; 2],
    pub hands: [Vec3; 2],
    pub elbows: [Vec3; 2],
    pub held: [Quat; 2],
    /// Zero leaves the string at rest, one puts it in the right hand.
    pub draw: f32,
    pub load: Vec3,
    pub load_turn: Quat,
}

impl Default for Man {
    fn default() -> Self {
        Self {
            ground: Bone::default(),
            hips: Vec3::ZERO,
            hips_turn: Vec3::ZERO,
            chest: Vec3::ZERO,
            head: Vec3::ZERO,
            feet: [Vec3::new(0.1, 0.03, 0.01), Vec3::new(-0.1, 0.03, -0.01)],
            hands: [Vec3::new(0.215, 0.535, 0.05), Vec3::new(-0.215, 0.535, 0.05)],
            elbows: ELBOWS,
            held: [Quat::IDENTITY; 2],
            draw: 0.0,
            load: Vec3::ZERO,
            load_turn: Quat::IDENTITY,
        }
    }
}

impl Man {
    pub fn mix(&self, other: &Self, t: f32) -> Self {
        let pair = |a: [Vec3; 2], b: [Vec3; 2]| [a[0].lerp(b[0], t), a[1].lerp(b[1], t)];
        Self {
            ground: Bone {
                turn: self.ground.turn.slerp(other.ground.turn, t),
                shift: self.ground.shift.lerp(other.ground.shift, t),
            },
            hips: self.hips.lerp(other.hips, t),
            hips_turn: self.hips_turn.lerp(other.hips_turn, t),
            chest: self.chest.lerp(other.chest, t),
            head: self.head.lerp(other.head, t),
            feet: pair(self.feet, other.feet),
            hands: pair(self.hands, other.hands),
            elbows: pair(self.elbows, other.elbows),
            held: [self.held[0].slerp(other.held[0], t), self.held[1].slerp(other.held[1], t)],
            draw: self.draw + (other.draw - self.draw) * t,
            load: self.load.lerp(other.load, t),
            load_turn: self.load_turn.slerp(other.load_turn, t),
        }
    }

    pub fn bones(&self, saddle: f32) -> [Bone; 15] {
        let lift = Vec3::Y * saddle;
        let rest = |joint: Vec3, side: usize| {
            let mut joint = joint;
            if side == 1 {
                joint.x = -joint.x;
            }
            joint + lift
        };
        let mut out = [Bone::default(); 15];
        let hips = Bone::about(man::HIPS + lift, man::HIPS + lift + self.hips, turn(self.hips_turn));
        let chest = Bone::about(man::WAIST + lift, hips.apply(man::WAIST + lift), hips.turn * turn(self.chest));
        let head = Bone::about(man::NECK + lift, chest.apply(man::NECK + lift), chest.turn * turn(self.head));
        out[bone::HIPS] = hips;
        out[bone::CHEST] = chest;
        out[bone::HEAD] = head;
        let mut palms = [Vec3::ZERO; 2];
        for side in 0..2 {
            let joints = [man::SHOULDER, man::ELBOW, man::PALM].map(|j| rest(j, side));
            let goal = self.hands[side] + lift + self.hips;
            let (arm, palm) = bend(joints, ELBOWS[side], chest.apply(joints[0]), goal, self.elbows[side]);
            out[bone::ARM[side]] = arm[0];
            out[bone::FOREARM[side]] = arm[1];
            out[bone::HELD[side]] = Bone::about(joints[2], palm, self.held[side]);
            palms[side] = palm;
            let joints = [man::HIP, man::KNEE, man::ANKLE].map(|j| rest(j, side));
            let root = hips.apply(joints[0]);
            let toe = Vec3::new(if side == 0 { 0.18 } else { -0.18 }, 0.0, 1.0);
            let (leg, _) = bend(joints, toe, root, self.feet[side] + lift, hips.turn * toe);
            out[bone::THIGH[side]] = leg[0];
            out[bone::SHIN[side]] = leg[1];
        }
        let string = rest(man::PALM, 0) + man::STRING;
        let at_rest = out[bone::HELD[0]].apply(string);
        out[bone::NOCK] = Bone::about(string, at_rest.lerp(palms[1], self.draw), self.held[0]);
        let shoulder = man::NECK + lift;
        out[bone::LOAD] = Bone::about(Vec3::ZERO, chest.apply(shoulder + self.load), chest.turn * self.load_turn);
        out.map(|b| b.then(&self.ground))
    }
}

/// Plays poses in order. Times ascend; the first and last hold beyond their
/// ends.
pub fn keyed(keys: &[(f32, Man)], t: f32) -> Man {
    let next = keys.iter().position(|(at, _)| *at > t).unwrap_or(keys.len());
    if next == 0 {
        return keys[0].1;
    }
    let Some((to, after)) = keys.get(next) else { return keys[next - 1].1 };
    let (from, before) = &keys[next - 1];
    before.mix(after, ease((t - from) / (to - from)))
}

/// Resting joints of a four-legged animal in its rig units. Legs run front
/// left, front right, back left, back right; left is +x once mirrored for a
/// mount, and symmetric either way for a beast.
#[derive(Clone, Copy, Debug)]
pub struct Quadruped {
    pub neck: Vec3,
    pub head: Vec3,
    pub tail: Vec3,
    pub front: [Vec3; 3],
    pub back: [Vec3; 3],
    /// Which way the file's left faces.
    pub left: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Beast {
    pub body: Vec3,
    pub body_turn: Vec3,
    pub neck: Vec3,
    pub head: Vec3,
    pub tail: Vec3,
    pub feet: [Vec3; 4],
}

impl Quadruped {
    pub fn leg(&self, leg: usize) -> [Vec3; 3] {
        let side = if leg % 2 == 0 { self.left } else { -self.left };
        let joints = if leg < 2 { self.front } else { self.back };
        joints.map(|j| Vec3::new(j.x * side, j.y, j.z))
    }

    pub fn pose(&self, beast: &Beast) -> [Bone; 12] {
        let center = Vec3::new(0.0, self.front[0].y, (self.front[0].z + self.back[0].z) * 0.5);
        let mut out = [Bone::default(); 12];
        let body = Bone::about(center, center + beast.body, turn(beast.body_turn));
        let neck = Bone::about(self.neck, body.apply(self.neck), body.turn * turn(beast.neck));
        out[bone::BARREL] = body;
        out[bone::NECK] = neck;
        out[bone::MUZZLE] = Bone::about(self.head, neck.apply(self.head), neck.turn * turn(beast.head));
        out[bone::TAIL] = Bone::about(self.tail, body.apply(self.tail), body.turn * turn(beast.tail));
        for leg in 0..4 {
            let joints = self.leg(leg);
            let knee = if leg < 2 { Vec3::Z } else { Vec3::NEG_Z };
            let (limb, _) = bend(joints, knee, body.apply(joints[0]), joints[2] + beast.feet[leg], body.turn * knee);
            out[bone::LEGS + leg * 2] = limb[0];
            out[bone::LEGS + leg * 2 + 1] = limb[1];
        }
        out
    }
}

/// Ground contact cycle of one foot: how far along the stride it is (+ ahead)
/// and how high it is lifted (0..1).
pub fn step(cycle: f32, duty: f32) -> (f32, f32) {
    let cycle = cycle.rem_euclid(1.0);
    if cycle < duty {
        return (0.5 - cycle / duty, 0.0);
    }
    let swing = (cycle - duty) / (1.0 - duty);
    (ease(swing) - 0.5, (swing * std::f32::consts::PI).sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limbs_stay_joined_and_reach_what_they_can() {
        let rest = [man::SHOULDER, man::ELBOW, man::PALM];
        for i in 0..200 {
            let a = i as f32 * 0.31;
            let goal = man::SHOULDER + Vec3::new(a.sin(), (a * 1.7).cos(), (a * 0.7).sin()) * (0.05 + 0.002 * i as f32);
            let ([upper, lower], end) = bend(rest, Vec3::NEG_Z, man::SHOULDER, goal, Vec3::NEG_Z);
            assert!(upper.apply(rest[1]).distance(lower.apply(rest[1])) < 1e-4);
            assert!(lower.apply(rest[2]).distance(end) < 1e-4);
            if goal.distance(man::SHOULDER) < 0.33 {
                assert!(end.distance(goal) < 1e-3);
            }
        }
    }

    #[test]
    fn a_planted_foot_moves_back_at_an_even_pace() {
        let speed: Vec<_> = (0..10).map(|i| step(i as f32 * 0.05, 0.6).0 - step((i + 1) as f32 * 0.05, 0.6).0).collect();
        assert!(speed.iter().all(|v| (v - speed[0]).abs() < 1e-4));
        assert_eq!(step(0.3, 0.6).1, 0.0);
        assert!(step(0.8, 0.6).1 > 0.9);
    }
}
