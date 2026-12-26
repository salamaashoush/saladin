//! Every movement in the game, authored as functions of a cycle and sampled
//! once into the table the vertex shader reads.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use super::pose::{Beast, Bone, Man, Quadruped, drape, ease, keyed, step};
use super::rig::cloth::CAPARISON;
use super::rig::{Skeleton, bone, man};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Clip {
    Idle,
    Shift,
    Watch,
    Walk,
    Run,
    Brace,
    Strike,
    Charge,
    Stagger,
    Fall,
    Topple,
    /// Off his feet, on his back and up again.
    Thrown,
    /// Struck dead where he lay.
    Lie,
    Rout,
    CarryIdle,
    CarryWalk,
    Build,
    Chop,
    Dig,
    Reap,
    Hammer,
    Graze,
    Climb,
    Row,
    Haul,
}

pub const CLIPS: [Clip; 25] = [
    Clip::Idle,
    Clip::Shift,
    Clip::Watch,
    Clip::Walk,
    Clip::Run,
    Clip::Brace,
    Clip::Strike,
    Clip::Charge,
    Clip::Stagger,
    Clip::Fall,
    Clip::Topple,
    Clip::Thrown,
    Clip::Lie,
    Clip::Rout,
    Clip::CarryIdle,
    Clip::CarryWalk,
    Clip::Build,
    Clip::Chop,
    Clip::Dig,
    Clip::Reap,
    Clip::Hammer,
    Clip::Graze,
    Clip::Climb,
    Clip::Row,
    Clip::Haul,
];

/// Which body moves, and what it holds while it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Motion {
    Tool,
    Spear,
    Sword,
    Bow,
    Crossbow,
    Pot,
    Staff,
    Lance,
    Sabre,
    HorseBow,
    Deer,
    Boar,
    Ram,
    Mangonel,
    Trebuchet,
    Cart,
    Camel,
    Ox,
    Hull,
    Skiff,
    Gull,
    Fish,
}

pub const MOTIONS: [Motion; 22] = [
    Motion::Tool,
    Motion::Spear,
    Motion::Sword,
    Motion::Bow,
    Motion::Crossbow,
    Motion::Pot,
    Motion::Staff,
    Motion::Lance,
    Motion::Sabre,
    Motion::HorseBow,
    Motion::Deer,
    Motion::Boar,
    Motion::Ram,
    Motion::Mangonel,
    Motion::Trebuchet,
    Motion::Cart,
    Motion::Camel,
    Motion::Ox,
    Motion::Hull,
    Motion::Skiff,
    Motion::Gull,
    Motion::Fish,
];

/// How long the game keeps a thrown man down.
pub const THROWN_SECS: f32 = saladin_sim::combat::THROWN as f32 / saladin_protocol::TICKS_PER_SECOND as f32;
/// Share of that he spends in the air.
pub const THROWN_FLIGHT: f32 = 0.28;

/// How the player steps through a clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub seconds: f32,
    /// Ground covered per cycle in rig units; zero runs on the clock instead.
    pub stride: f32,
    pub looping: bool,
}

impl Motion {
    pub fn skeleton(self) -> Skeleton {
        match self {
            Self::Tool | Self::Spear | Self::Sword | Self::Bow | Self::Crossbow | Self::Pot | Self::Staff => {
                Skeleton::Foot
            }
            Self::Lance | Self::Sabre | Self::HorseBow => Skeleton::Mounted,
            Self::Deer | Self::Boar | Self::Camel | Self::Ox => Skeleton::Beast,
            Self::Ram | Self::Mangonel | Self::Trebuchet | Self::Cart => Skeleton::Cart,
            Self::Hull => Skeleton::Hull,
            Self::Skiff => Skeleton::Boat,
            Self::Gull => Skeleton::Bird,
            Self::Fish => Skeleton::Fish,
        }
    }

    pub fn timing(self, clip: Clip) -> Timing {
        let turning = |seconds, stride| Timing { seconds, stride, looping: true };
        let once = |seconds| Timing { seconds, stride: 0.0, looping: false };
        match self.skeleton() {
            Skeleton::Foot => match clip {
                Clip::Idle => turning(4.0, 0.0),
                Clip::Shift => turning(6.5, 0.0),
                Clip::Watch => turning(8.0, 0.0),
                Clip::Walk => turning(1.0, 0.86),
                Clip::CarryWalk => turning(1.0, 0.78),
                Clip::Run | Clip::Charge => turning(0.6, 1.75),
                Clip::Rout => turning(0.5, 1.95),
                Clip::Brace => turning(3.0, 0.0),
                Clip::Strike => turning(1.6, 0.0),
                Clip::Stagger => once(0.55),
                Clip::Fall => once(1.1),
                Clip::Topple => once(1.3),
                Clip::Thrown => once(THROWN_SECS),
                Clip::Lie => once(0.5),
                Clip::Build | Clip::Hammer => turning(1.1, 0.0),
                Clip::Chop | Clip::Dig => turning(1.5, 0.0),
                Clip::Reap => turning(1.7, 0.0),
                Clip::Climb => turning(0.7, 0.0),
                Clip::Row => turning(STROKE, 0.0),
                Clip::Haul => turning(PULL, 0.0),
                Clip::CarryIdle | Clip::Graze => turning(4.0, 0.0),
            },
            Skeleton::Mounted => match clip {
                Clip::Walk | Clip::CarryWalk => turning(1.1, 1.9),
                Clip::Run | Clip::Charge | Clip::Rout => turning(0.55, 3.4),
                Clip::Strike => turning(1.6, 0.0),
                Clip::Stagger => once(0.8),
                Clip::Fall | Clip::Topple => once(1.4),
                Clip::Watch | Clip::Shift => turning(7.0, 0.0),
                _ => turning(5.0, 0.0),
            },
            Skeleton::Beast if matches!(self, Self::Camel | Self::Ox) => match clip {
                Clip::Walk | Clip::CarryWalk => turning(1.5, if self == Self::Camel { 1.7 } else { 1.05 }),
                Clip::Run | Clip::Charge | Clip::Rout => turning(0.8, if self == Self::Camel { 2.6 } else { 1.6 }),
                Clip::Fall | Clip::Topple => once(1.4),
                _ => turning(6.0, 0.0),
            },
            Skeleton::Beast => match clip {
                Clip::Walk | Clip::CarryWalk => turning(1.0, 0.75),
                Clip::Run | Clip::Charge | Clip::Rout => turning(0.5, 1.9),
                Clip::Fall | Clip::Topple => once(1.0),
                _ => turning(5.0, 0.0),
            },
            Skeleton::Cart => match clip {
                Clip::Walk | Clip::Run | Clip::Charge | Clip::Rout | Clip::CarryWalk => {
                    turning(1.0, TAU * self.running_gear().0)
                }
                Clip::Strike => turning(if self == Self::Trebuchet { 6.0 } else { 4.0 }, 0.0),
                Clip::Fall | Clip::Topple => once(1.6),
                _ => turning(4.0, 0.0),
            },
            Skeleton::Bird => turning(3.2, 0.0),
            Skeleton::Fish => turning(0.62, 0.0),
            Skeleton::Boat => match clip {
                Clip::Row => turning(STROKE, 0.0),
                Clip::Fall | Clip::Topple => once(5.0),
                _ => turning(5.0, 0.0),
            },
            Skeleton::Hull => match clip {
                Clip::Fall | Clip::Topple => once(5.0),
                _ => turning(5.0, 0.0),
            },
            Skeleton::Still => once(0.0),
        }
    }

    /// Radius of its wheels, and how far out and along their hubs sit.
    fn running_gear(self) -> (f32, f32, f32) {
        match self {
            Self::Ram => (0.185, 0.435, 0.418),
            Self::Cart => (0.30, 0.40, 0.0),
            _ => (0.17, 0.35, 0.401),
        }
    }

    pub fn sample(self, clip: Clip, t: f32) -> Vec<Bone> {
        match self.skeleton() {
            Skeleton::Foot => foot(self, clip, t).standing(),
            Skeleton::Mounted => mounted(self, clip, t),
            Skeleton::Beast => {
                let (frame, beast) = match self {
                    Self::Camel => (&CAMEL, burden(self, clip, t)),
                    Self::Ox => (&OX, burden(self, clip, t)),
                    Self::Deer => (&DEER, beast(self, clip, t)),
                    _ => (&BOAR, beast(self, clip, t)),
                };
                frame.pose(&beast).to_vec()
            }
            Skeleton::Cart => cart(self, clip, t).to_vec(),
            Skeleton::Hull => vec![hull(clip, t)],
            Skeleton::Boat => skiff(clip, t).to_vec(),
            Skeleton::Bird => bird(t).to_vec(),
            Skeleton::Fish => fish(t).to_vec(),
            Skeleton::Still => Vec::new(),
        }
    }
}

fn wave(t: f32, turns: f32, offset: f32) -> f32 {
    ((t * turns + offset) * TAU).sin()
}

fn x(angle: f32) -> Quat {
    Quat::from_rotation_x(angle)
}
fn y(angle: f32) -> Quat {
    Quat::from_rotation_y(angle)
}
fn z(angle: f32) -> Quat {
    Quat::from_rotation_z(angle)
}
fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// At ease, with the arms a man of this kind carries.
fn at_ease(motion: Motion) -> Man {
    let mut man = Man::default();
    match motion {
        Motion::Spear => {
            man.hands = [v(0.23, 0.60, 0.14), v(-0.25, 0.60, 0.15)];
            man.held = [y(-0.55) * x(0.12), x(-0.03) * z(0.05)];
        }
        Motion::Sword => {
            man.hands = [v(0.23, 0.60, 0.14), v(-0.23, 0.57, 0.12)];
            man.held = [y(-0.55) * x(0.12), x(-0.55) * z(0.30)];
        }
        Motion::Bow => {
            man.hands[0] = v(0.23, 0.56, 0.10);
            man.held[0] = x(0.22) * z(-0.10);
        }
        Motion::Crossbow => {
            man.hands = [v(0.10, 0.62, 0.20), v(-0.12, 0.60, 0.14)];
            man.held[0] = y(0.75) * x(0.45);
        }
        Motion::Pot => man.hands[1] = v(-0.17, 0.62, 0.17),
        Motion::Staff => {
            man.hands = [v(0.16, 0.64, 0.17), v(-0.26, 0.62, 0.15)];
            man.held[1] = z(0.04);
        }
        _ => {}
    }
    man
}

/// Weight low, weapon presented.
fn on_guard(motion: Motion) -> Man {
    let mut man = at_ease(motion);
    man.hips = v(0.0, -0.045, 0.0);
    man.feet = [v(0.10, 0.03, 0.14), v(-0.13, 0.03, -0.13)];
    man.hips_turn.y = -0.25;
    man.chest = v(0.10, -0.12, 0.0);
    man.head = v(-0.06, 0.34, 0.0);
    match motion {
        Motion::Spear => {
            man.hands = [v(0.12, 0.70, 0.25), v(-0.21, 0.70, 0.04)];
            man.held = [y(-1.2) * x(0.05), x(FRAC_PI_2 - 0.16) * z(0.04)];
        }
        Motion::Sword => {
            man.hands = [v(0.12, 0.70, 0.25), v(-0.23, 0.72, 0.16)];
            man.held = [y(-1.2) * x(0.05), x(0.35) * z(0.10)];
        }
        Motion::Staff | Motion::Tool | Motion::Pot => {
            man.hands = [v(0.15, 0.68, 0.20), v(-0.18, 0.66, 0.20)];
        }
        _ => {}
    }
    man
}

fn foot(motion: Motion, clip: Clip, t: f32) -> Man {
    let breathe = |mut man: Man, depth: f32| {
        man.chest.x += wave(t, 1.0, 0.0) * 0.012 * depth;
        man.hips.y += wave(t, 1.0, 0.1) * 0.003 * depth;
        for hand in &mut man.hands {
            hand.y += wave(t, 1.0, -0.05) * 0.004 * depth;
        }
        man
    };
    match clip {
        Clip::Idle | Clip::Graze => {
            let mut man = at_ease(motion);
            man.head.y = wave(t, 1.0, 0.2) * 0.10;
            breathe(man, 1.0)
        }
        Clip::Shift => {
            let base = at_ease(motion);
            let mut lean = base;
            lean.hips = v(0.035, -0.012, 0.0);
            lean.hips_turn.z = -0.05;
            lean.chest.z = 0.07;
            lean.head = v(0.06, 0.42, 0.0);
            lean.feet[1] = v(-0.12, 0.03, 0.07);
            let mut other = base;
            other.hips = v(-0.035, -0.012, 0.0);
            other.hips_turn.z = 0.05;
            other.chest.z = -0.07;
            other.head = v(-0.04, -0.38, 0.0);
            other.feet[0] = v(0.12, 0.03, 0.06);
            let keys = [(0.0, base), (0.16, lean), (0.44, lean), (0.62, other), (0.86, other), (1.0, base)];
            breathe(keyed(&keys, t), 1.0)
        }
        Clip::Watch => {
            let mut man = at_ease(motion);
            man.hips.z = 0.03;
            man.chest.x = 0.10;
            man.head = v(0.05, wave(t, 1.0, 0.0) * 0.55, 0.0);
            man.chest.y = wave(t, 1.0, -0.06) * 0.14;
            man.feet[0] = v(0.10, 0.03, 0.10);
            if motion == Motion::Tool {
                man.hands = [v(0.17, 0.66, 0.22), v(-0.17, 0.66, 0.22)];
            }
            man
        }
        Clip::Brace => {
            let mut man = on_guard(motion);
            man.hips.y -= 0.045;
            man.hips.z = -0.02;
            man.chest.x += 0.10;
            man.feet = [v(0.10, 0.03, 0.17), v(-0.14, 0.03, -0.18)];
            if motion == Motion::Spear {
                man.held[1] = x(FRAC_PI_2 - 0.36) * z(0.04);
                man.hands[1] = v(-0.21, 0.62, -0.02);
            }
            breathe(man, 1.4)
        }
        Clip::Walk => gait(at_ease(motion), motion, t, &WALK),
        Clip::Run => gait(at_ease(motion), motion, t, &RUN),
        Clip::Charge => {
            let mut man = on_guard(motion);
            man.hips = Vec3::ZERO;
            gait(man, motion, t, &CHARGE)
        }
        Clip::Rout => {
            let mut man = at_ease(motion);
            man.head = v(0.05, 0.85, 0.0);
            man.elbows = [v(0.9, -0.5, -0.2), v(-0.9, -0.5, -0.2)];
            gait(man, motion, t, &ROUT)
        }
        Clip::CarryIdle => breathe(laden(), 1.6),
        Clip::CarryWalk => gait(laden(), Motion::Crossbow, t, &LADEN),
        Clip::Stagger => {
            let base = on_guard(motion);
            let mut hit = base;
            hit.hips = v(0.0, -0.05, -0.09);
            hit.chest = v(-0.38, 0.35, 0.12);
            hit.head = v(-0.30, -0.2, 0.0);
            hit.feet[1] = v(-0.14, 0.03, -0.26);
            hit.hands[0] += v(0.10, 0.12, -0.08);
            hit.hands[1] += v(-0.12, 0.10, -0.10);
            hit.held[1] = z(0.7) * hit.held[1];
            keyed(&[(0.0, base), (0.22, hit), (0.45, hit), (1.0, base)], t)
        }
        Clip::Thrown | Clip::Lie => {
            let base = on_guard(motion);
            let mut air = base;
            air.ground = Bone { turn: x(-0.80), shift: v(0.0, 0.10, 0.06) };
            air.hips = v(0.0, 0.02, -0.06);
            air.chest = v(0.42, 0.15, 0.05);
            air.head = v(0.35, 0.1, 0.0);
            air.feet = [v(0.15, 0.20, 0.30), v(-0.17, 0.12, 0.22)];
            air.hands = [v(0.38, 0.72, 0.30), v(-0.40, 0.78, 0.26)];
            air.held = [x(0.5) * z(-0.7), z(1.0) * x(0.5)];
            let mut lie = air;
            lie.ground = Bone { turn: y(0.12) * x(-FRAC_PI_2 - 0.02), shift: v(0.0, 0.085, 0.42) };
            lie.hips = Vec3::ZERO;
            lie.chest = v(0.03, 0.08, 0.0);
            lie.head = v(0.08, 0.5, 0.0);
            lie.feet = [v(0.15, 0.03, 0.10), v(-0.16, 0.10, 0.20)];
            lie.hands = [v(0.42, 0.80, 0.0), v(-0.40, 0.92, 0.02)];
            lie.held = [x(-FRAC_PI_2), z(1.5)];
            if clip == Clip::Lie {
                return lie;
            }
            // The legs come up when the back hits the ground.
            let mut slam = lie;
            slam.head.x = 0.35;
            slam.feet = [v(0.14, 0.12, 0.30), v(-0.15, 0.18, 0.34)];
            slam.hands = [v(0.42, 0.80, 0.14), v(-0.40, 0.92, 0.16)];
            let mut sit = base;
            sit.ground = Bone { turn: Quat::IDENTITY, shift: v(0.0, 0.0, 0.10) };
            sit.hips = v(-0.03, -0.34, -0.16);
            sit.hips_turn.x = -0.25;
            sit.chest = v(0.55, -0.2, 0.0);
            sit.head = v(0.25, 0.2, 0.0);
            sit.feet = [v(0.14, 0.03, 0.18), v(-0.13, 0.03, 0.10)];
            sit.hands = [v(0.20, 0.56, 0.16), v(-0.32, 0.46, -0.12)];
            let mut kneel = base;
            kneel.hips = v(0.0, -0.18, 0.0);
            kneel.chest.x += 0.42;
            kneel.head = v(-0.15, 0.0, 0.0);
            kneel.feet = [v(0.11, 0.03, 0.16), v(-0.11, 0.05, -0.20)];
            keyed(&[(0.0, base), (0.09, air), (THROWN_FLIGHT, slam), (0.38, lie), (0.58, lie), (0.76, sit), (0.89, kneel), (1.0, base)], t)
        }
        Clip::Fall => {
            let base = on_guard(motion);
            let mut reel = base;
            reel.chest = v(-0.40, 0.2, 0.0);
            reel.hips = v(0.0, -0.10, -0.08);
            reel.head = v(-0.35, 0.2, 0.0);
            reel.ground = Bone { turn: x(-0.25), shift: v(0.0, 0.0, -0.05) };
            reel.hands = [v(0.36, 0.86, 0.10), v(-0.36, 0.84, 0.08)];
            reel.held = [y(-0.4) * z(-0.6), z(0.9) * x(0.4)];
            let mut down = reel;
            down.ground = Bone { turn: y(0.15) * x(-FRAC_PI_2 - 0.02), shift: v(0.02, 0.085, -0.12) };
            down.hips = Vec3::ZERO;
            down.chest = v(0.03, 0.10, 0.0);
            down.head = v(0.1, 0.6, 0.0);
            down.hands = [v(0.42, 0.80, 0.0), v(-0.40, 0.92, 0.02)];
            down.feet = [v(0.13, 0.03, 0.10), v(-0.17, 0.10, 0.20)];
            down.held = [x(-FRAC_PI_2), z(1.5)];
            let mut land = down;
            land.hands = [v(0.42, 0.80, 0.12), v(-0.40, 0.92, 0.14)];
            land.head.x = 0.35;
            keyed(&[(0.0, base), (0.28, reel), (0.72, land), (0.86, down), (1.0, down)], t)
        }
        Clip::Topple => {
            let base = on_guard(motion);
            let mut kneel = base;
            kneel.hips = v(0.0, -0.20, 0.02);
            kneel.feet = [v(0.11, 0.05, -0.17), v(-0.12, 0.05, -0.20)];
            kneel.chest = v(0.45, 0.1, 0.0);
            kneel.head = v(0.45, 0.0, 0.0);
            kneel.hands = [v(0.12, 0.62, 0.16), v(-0.12, 0.66, 0.16)];
            kneel.held = [y(-0.9) * x(0.6), x(1.2) * z(0.5)];
            let mut down = kneel;
            down.ground = Bone { turn: y(-0.35) * x(FRAC_PI_2 + 0.03), shift: v(-0.04, 0.10, -0.10) };
            down.hips = v(0.0, -0.02, 0.0);
            down.chest = v(-0.05, 0.12, 0.0);
            down.head = v(0.05, -0.75, 0.0);
            down.feet = [v(0.14, 0.05, -0.12), v(-0.12, 0.04, -0.02)];
            down.hands = [v(0.34, 1.02, -0.02), v(-0.30, 0.52, -0.02)];
            down.held = [x(FRAC_PI_2), x(0.2) * z(1.3)];
            keyed(&[(0.0, base), (0.36, kneel), (0.5, kneel), (0.86, down), (1.0, down)], t)
        }
        Clip::Climb => {
            let mut man = at_ease(motion);
            let reach = wave(t, 1.0, 0.0);
            man.hips = v(0.02 * reach, 0.012 * wave(t, 2.0, 0.0), 0.06);
            man.hips_turn = v(0.10, 0.0, 0.10 * reach);
            man.chest = v(0.12, -0.12 * reach, 0.0);
            man.head = v(-0.40, 0.08 * reach, 0.0);
            // The hand and the foot of opposite sides go up together.
            man.hands = [v(0.12, 0.88 + 0.15 * reach, 0.27), v(-0.12, 0.88 - 0.15 * reach, 0.27)];
            man.feet = [v(0.08, 0.16 - 0.13 * reach, 0.20), v(-0.08, 0.16 + 0.13 * reach, 0.20)];
            man.held[1] = x(-0.10) * z(-0.12);
            man
        }
        Clip::Row => {
            let mut man = Man::default();
            let (reach, _) = stroke(t);
            // He leans astern to reach for the water and comes back on the pull.
            man.hips = v(0.0, seat() - man::HIPS.y + 0.075, 0.0);
            man.hips_turn = v(0.18 * reach, 0.0, 0.0);
            man.chest = v(0.10 + 0.26 * reach, 0.0, 0.0);
            man.head = v(-0.10 - 0.22 * reach, 0.10 * wave(t, 1.0, 0.3), 0.0);
            // He looks astern: his left hand has the oar on the boat's right.
            man.hands = [-1.0, 1.0].map(|side| {
                let grip = oar(side, t).apply(v(side * GRIP.x, GRIP.y, THOLE.z)) * boat_unit();
                v(-grip.x, grip.y, -grip.z) - man.hips
            });
            man.elbows = [v(0.9, -0.5, -0.5), v(-0.9, -0.5, -0.5)];
            man.feet = [v(0.10, 0.075, 0.36), v(-0.10, 0.075, 0.36)];
            man
        }
        Clip::Haul => {
            let mut out = at_ease(Motion::Tool);
            // Beside the thwart, not on it.
            out.ground.shift = v(0.36, 0.0, -0.06);
            out.feet = [v(0.13, 0.055, 0.10), v(-0.13, 0.055, -0.08)];
            out.hips = v(0.0, -0.09, 0.04);
            out.hips_turn = v(0.30, 0.0, 0.0);
            out.chest = v(0.42, 0.10, 0.0);
            out.head = v(-0.10, 0.0, 0.0);
            out.hands = [v(0.10, 0.52, 0.42), v(-0.10, 0.46, 0.38)];
            let mut up = out;
            up.hips = v(0.0, -0.03, -0.05);
            up.hips_turn = v(0.0, 0.0, 0.0);
            up.chest = v(0.02, -0.10, 0.0);
            up.hands = [v(0.09, 0.70, 0.20), v(-0.09, 0.66, 0.17)];
            keyed(&[(0.0, out), (0.45, up), (0.6, up), (1.0, out)], t)
        }
        Clip::Strike => strike(motion, t),
        Clip::Hammer | Clip::Build => {
            let mut up = on_guard(Motion::Tool);
            up.hips_turn.y = 0.1;
            up.chest = v(0.16, 0.18, 0.0);
            up.head = v(0.12, -0.1, 0.0);
            let high = if clip == Clip::Build { 0.16 } else { 0.0 };
            up.hands = [v(0.12, 0.60 + high, 0.27), v(-0.22, 0.90 + high, 0.10)];
            up.held[1] = x(-0.35);
            let mut down = up;
            down.chest = v(0.26, 0.0, 0.0);
            down.hands[1] = v(-0.03, 0.62 + high, 0.27);
            down.held[1] = x(1.45);
            let mut bounce = down;
            bounce.hands[1].y += 0.04;
            bounce.held[1] = x(1.15);
            keyed(&[(0.0, down), (0.10, bounce), (0.55, up), (0.78, up), (1.0, down)], t)
        }
        Clip::Chop => {
            let mut wind = on_guard(Motion::Tool);
            wind.chest = v(0.05, -0.75, 0.0);
            wind.head = v(0.05, 0.55, 0.0);
            wind.hands = [v(-0.10, 0.80, 0.14), v(-0.28, 0.86, -0.02)];
            wind.held[1] = y(-0.9) * x(-0.7);
            let mut bite = wind;
            bite.chest = v(0.24, 0.35, 0.0);
            bite.head = v(0.05, -0.2, 0.0);
            bite.hips.y = -0.07;
            bite.hands = [v(0.12, 0.60, 0.26), v(0.03, 0.60, 0.30)];
            bite.held[1] = y(0.35) * x(FRAC_PI_2 - 0.1) * y(FRAC_PI_2);
            let mut pull = bite;
            pull.chest = v(0.12, 0.1, 0.0);
            pull.hands = [v(0.08, 0.62, 0.20), v(-0.04, 0.62, 0.22)];
            keyed(&[(0.0, bite), (0.12, bite), (0.3, pull), (0.66, wind), (0.82, wind), (1.0, bite)], t)
        }
        Clip::Dig => {
            let mut wind = on_guard(Motion::Tool);
            wind.chest = v(-0.18, -0.15, 0.0);
            wind.head = v(0.3, 0.1, 0.0);
            wind.hands = [v(-0.02, 0.92, 0.12), v(-0.14, 1.04, 0.0)];
            wind.held[1] = x(-0.75);
            let mut bite = wind;
            bite.hips.y = -0.10;
            bite.chest = v(0.62, 0.05, 0.0);
            bite.head = v(-0.1, 0.0, 0.0);
            bite.hands = [v(0.04, 0.44, 0.33), v(-0.05, 0.42, 0.42)];
            bite.held[1] = x(1.75);
            let mut pry = bite;
            pry.hands = [v(0.04, 0.48, 0.28), v(-0.05, 0.50, 0.36)];
            pry.held[1] = x(1.4);
            keyed(&[(0.0, bite), (0.1, bite), (0.25, pry), (0.66, wind), (0.8, wind), (1.0, bite)], t)
        }
        Clip::Reap => {
            let mut wind = on_guard(Motion::Tool);
            wind.hips.y = -0.11;
            wind.chest = v(0.72, -0.5, 0.0);
            wind.head = v(-0.35, 0.2, 0.0);
            wind.hands = [v(0.12, 0.30, 0.34), v(-0.36, 0.34, 0.22)];
            wind.held[1] = x(1.3) * z(1.1);
            let mut cut = wind;
            cut.chest = v(0.78, 0.35, 0.0);
            cut.hands = [v(0.20, 0.36, 0.26), v(0.08, 0.26, 0.38)];
            cut.held[1] = x(1.3) * z(-0.9);
            let mut lift = cut;
            lift.chest = v(0.55, 0.2, 0.0);
            lift.hands = [v(0.24, 0.50, 0.24), v(-0.04, 0.42, 0.32)];
            keyed(&[(0.0, wind), (0.3, cut), (0.45, cut), (0.65, lift), (1.0, wind)], t)
        }
    }
}

/// Bent under a load on the right shoulder, one hand steadying it.
fn laden() -> Man {
    Man {
        chest: v(0.20, 0.0, 0.07),
        head: v(-0.12, 0.12, 0.10),
        hips: v(0.0, -0.02, 0.0),
        hands: [v(0.215, 0.56, 0.08), v(-0.20, 0.99, 0.13)],
        elbows: [v(0.7, -0.2, -0.8), v(-0.9, -0.3, 0.5)],
        load: v(-0.15, 0.03, -0.02),
        ..default()
    }
}

struct Gait {
    duty: f32,
    lift: f32,
    lean: f32,
    bob: f32,
    twist: f32,
    /// How far the arms swing, and how high the elbows ride.
    swing: f32,
    pump: f32,
    stride: f32,
}

const WALK: Gait =
    Gait { duty: 0.60, lift: 0.075, lean: 0.05, bob: 0.012, twist: 0.12, swing: 0.13, pump: 0.0, stride: 0.86 };
const LADEN: Gait = Gait { stride: 0.78, bob: 0.016, lean: 0.0, duty: 0.64, ..WALK };
const RUN: Gait =
    Gait { duty: 0.38, lift: 0.17, lean: 0.17, bob: 0.028, twist: 0.20, swing: 0.17, pump: 0.12, stride: 1.75 };
const CHARGE: Gait = Gait { lean: 0.20, swing: 0.05, ..RUN };
const ROUT: Gait = Gait { lean: 0.30, lift: 0.20, swing: 0.24, pump: 0.14, stride: 1.95, ..RUN };

fn gait(mut man: Man, motion: Motion, t: f32, gait: &Gait) -> Man {
    let contact = gait.stride * gait.duty;
    for side in 0..2 {
        let (travel, lift) = step(t + side as f32 * 0.5, gait.duty);
        // A runner's heel comes up behind him before the knee drives through.
        let tuck = if travel < 0.0 { 1.35 } else { 0.8 };
        man.feet[side] = v(
            if side == 0 { 0.07 } else { -0.07 },
            0.03 + lift * gait.lift * tuck,
            travel * contact.min(0.62) + 0.01,
        );
        let swing = -wave(t + 0.17 * gait.duty, 1.0, 0.25 + side as f32 * 0.5);
        let free = match (motion, side) {
            (Motion::Tool | Motion::Pot, _) | (Motion::Bow, 1) => 1.0,
            (Motion::Crossbow, _) => 0.0,
            _ => 0.35,
        };
        man.hands[side] += v(0.0, gait.pump * free, swing * gait.swing * free + gait.pump * 0.5 * free);
        man.hands[side].y += swing.max(0.0) * gait.swing * 0.35 * free;
    }
    let sway = wave(t, 1.0, 0.30);
    man.hips += v(-sway * 0.012, -0.018 - gait.bob * wave(t, 2.0, 0.12), 0.0);
    man.hips_turn += v(gait.lean * 0.5, sway * gait.twist, 0.0);
    man.chest += v(gait.lean, -sway * gait.twist * 1.7, 0.0);
    man.head += v(-gait.lean * 1.1, sway * gait.twist * 0.7, 0.0);
    man
}

/// The blow lands, or the shot leaves, at zero.
fn strike(motion: Motion, t: f32) -> Man {
    let guard = on_guard(motion);
    match motion {
        Motion::Spear => {
            let mut back = guard;
            back.chest = v(0.05, -0.45, 0.0);
            back.hips.z = -0.04;
            back.head.y = 0.6;
            back.hands[1] = v(-0.25, 0.80, -0.14);
            back.held[1] = x(FRAC_PI_2 - 0.05);
            let mut out = guard;
            out.chest = v(0.26, 0.30, 0.0);
            out.hips = v(0.0, -0.08, 0.07);
            out.feet[0].z = 0.24;
            out.head.y = 0.0;
            out.hands[1] = v(-0.12, 0.78, 0.36);
            out.hands[0] = v(0.17, 0.70, 0.18);
            out.held[1] = x(FRAC_PI_2 + 0.03);
            keyed(&[(0.0, out), (0.12, out), (0.36, guard), (0.58, guard), (0.84, back), (0.92, back), (1.0, out)], t)
        }
        Motion::Sword | Motion::Staff => {
            let mut high = guard;
            high.chest = v(-0.12, -0.45, 0.0);
            high.head.y = 0.55;
            high.hands[1] = v(-0.26, 1.08, -0.02);
            high.held[1] = x(-0.95) * z(-0.2);
            let mut land = guard;
            land.chest = v(0.30, 0.20, 0.0);
            land.hips = v(0.0, -0.075, 0.06);
            land.feet[0].z = 0.22;
            land.head.y = 0.0;
            land.hands[1] = v(-0.06, 0.78, 0.33);
            land.held[1] = x(1.45) * z(0.25);
            let mut through = land;
            through.chest.y = 0.45;
            through.hands[1] = v(0.10, 0.52, 0.24);
            through.held[1] = y(0.7) * x(2.1);
            let keys = [(0.0, land), (0.14, through), (0.24, through), (0.48, guard), (0.62, guard), (0.86, high), (0.93, high), (1.0, land)];
            keyed(&keys, t)
        }
        Motion::Bow => bowman(guard, t),
        Motion::Crossbow => {
            let mut aim = guard;
            aim.hips_turn.y = -0.45;
            aim.chest = v(0.05, -0.15, 0.0);
            aim.head = v(0.06, 0.55, -0.10);
            aim.hands = [v(-0.02, 0.83, 0.27), v(-0.09, 0.82, 0.10)];
            aim.elbows = [v(0.6, -1.0, 0.0), v(-1.0, -0.3, 0.0)];
            aim.held[0] = x(-0.10);
            let mut kick = aim;
            kick.hands[0] += v(0.0, 0.025, -0.03);
            kick.hands[1] += v(0.0, 0.02, -0.03);
            kick.chest.x = -0.03;
            kick.held[0] = x(-0.20);
            let mut foot = guard;
            foot.chest = v(0.75, 0.0, 0.0);
            foot.head = v(0.1, 0.0, 0.0);
            foot.hips.y = -0.10;
            foot.hands = [v(0.05, 0.40, 0.30), v(-0.05, 0.42, 0.26)];
            foot.held[0] = x(1.45);
            let mut span = foot;
            span.chest.x = 0.30;
            span.hips.y = -0.03;
            span.hands[1] = v(-0.05, 0.62, 0.20);
            let keys = [(0.0, aim), (0.03, kick), (0.12, aim), (0.27, foot), (0.36, foot), (0.55, span), (0.66, span), (0.84, aim), (1.0, aim)];
            keyed(&keys, t)
        }
        Motion::Pot => {
            let mut back = guard;
            back.chest = v(-0.28, -0.65, 0.0);
            back.hips.z = -0.05;
            back.head = v(0.1, 0.7, 0.0);
            back.hands = [v(0.20, 0.88, 0.24), v(-0.30, 1.02, -0.18)];
            back.held[1] = x(-0.6);
            let mut release = guard;
            release.chest = v(0.30, 0.35, 0.0);
            release.hips = v(0.0, -0.06, 0.07);
            release.feet[0].z = 0.25;
            release.head.y = -0.1;
            release.hands = [v(0.26, 0.62, 0.02), v(-0.12, 1.02, 0.26)];
            release.held[1] = x(0.9);
            // Elbow out to the side, or the follow-through turns it inside out.
            release.elbows[1] = v(-0.9, -0.1, -0.2);
            let mut after = release;
            after.chest = v(0.42, 0.55, 0.0);
            after.hands[1] = v(0.06, 0.60, 0.26);
            let keys = [(0.0, release), (0.16, after), (0.26, after), (0.5, guard), (0.64, guard), (0.82, back), (0.90, back), (1.0, release)];
            keyed(&keys, t)
        }
        _ => {
            let mut back = guard;
            back.chest.y = -0.5;
            back.hands[1] = v(-0.24, 0.86, -0.02);
            let mut out = guard;
            out.chest = v(0.2, 0.35, 0.0);
            out.hands[1] = v(-0.05, 0.82, 0.33);
            keyed(&[(0.0, out), (0.2, guard), (0.7, back), (0.9, back), (1.0, out)], t)
        }
    }
}

/// Side on to the target, drawing to the cheek.
/// When the string slips the fingers, a moment before the arrow is away.
const LOOSE: f32 = 0.975;

fn bowman(guard: Man, t: f32) -> Man {
    let mut hold = guard;
    hold.hips_turn.y = -0.70;
    hold.chest = v(-0.03, -0.45, 0.0);
    hold.head = v(0.0, 1.05, 0.0);
    hold.feet = [v(0.06, 0.03, 0.15), v(-0.08, 0.03, -0.15)];
    hold.hands = [v(0.03, 0.96, 0.40), v(-0.05, 0.95, 0.02)];
    hold.elbows = [v(0.5, -0.8, 0.0), v(-0.8, 0.25, -0.6)];
    hold.held[0] = x(-0.16) * z(-0.12);
    hold.draw = 1.0;
    let mut loose = hold;
    loose.draw = 0.0;
    loose.hands[1] = v(-0.10, 0.96, -0.06);
    loose.held[0] = x(0.10) * z(-0.12);
    let mut quiver = loose;
    quiver.hands = [v(0.08, 0.74, 0.30), v(-0.17, 1.02, -0.12)];
    quiver.head = v(0.05, 0.8, 0.0);
    let mut nock = quiver;
    nock.hands = [v(0.05, 0.78, 0.32), v(0.045, 0.79, 0.245)];
    nock.head = v(0.25, 0.8, 0.0);
    let mut raise = hold;
    raise.hands = [v(0.03, 0.90, 0.38), v(0.02, 0.905, 0.27)];
    let mut man = keyed(
        &[(0.0, loose), (0.14, loose), (0.30, quiver), (0.36, quiver), (0.50, nock), (0.56, nock), (0.68, raise), (0.88, hold), (LOOSE, hold), (1.0, loose)],
        t,
    );
    man.draw = if (0.50..LOOSE).contains(&t) { 1.0 } else { 0.0 };
    man
}

pub const HORSE: Quadruped = Quadruped {
    neck: Vec3::new(0.0, 0.916, 0.3625),
    head: Vec3::new(0.0, 1.315, 0.60),
    tail: Vec3::new(0.0, 0.909, -0.479),
    front: [Vec3::new(0.134, 0.85, 0.3025), Vec3::new(0.1475, 0.444, 0.306), Vec3::new(0.1475, 0.03, 0.325)],
    back: [Vec3::new(0.134, 0.825, -0.355), Vec3::new(0.1475, 0.369, -0.4625), Vec3::new(0.1475, 0.03, -0.40)],
    left: 1.0,
};

const DEER: Quadruped = Quadruped {
    neck: Vec3::new(0.0, 0.62, 0.225),
    head: Vec3::new(0.0, 0.905, 0.385),
    tail: Vec3::new(0.0, 0.64, -0.33),
    front: [Vec3::new(0.08, 0.56, 0.18), Vec3::new(0.086, 0.29, 0.185), Vec3::new(0.086, 0.02, 0.197)],
    back: [Vec3::new(0.08, 0.56, -0.215), Vec3::new(0.088, 0.29, -0.30), Vec3::new(0.088, 0.02, -0.245)],
    left: -1.0,
};

const BOAR: Quadruped = Quadruped {
    neck: Vec3::new(0.0, 0.40, 0.21),
    head: Vec3::new(0.0, 0.39, 0.33),
    tail: Vec3::new(0.0, 0.44, -0.35),
    front: [Vec3::new(0.098, 0.30, 0.19), Vec3::new(0.10, 0.15, 0.195), Vec3::new(0.10, 0.02, 0.207)],
    back: [Vec3::new(0.098, 0.30, -0.225), Vec3::new(0.102, 0.155, -0.27), Vec3::new(0.102, 0.02, -0.215)],
    left: -1.0,
};

const CAMEL: Quadruped = Quadruped {
    neck: Vec3::new(0.0, 1.06, 0.42),
    head: Vec3::new(0.0, 1.60, 0.86),
    tail: Vec3::new(0.0, 1.08, -0.55),
    front: [Vec3::new(0.135, 0.98, 0.33), Vec3::new(0.14, 0.52, 0.33), Vec3::new(0.14, 0.03, 0.34)],
    back: [Vec3::new(0.135, 0.98, -0.38), Vec3::new(0.14, 0.50, -0.47), Vec3::new(0.14, 0.03, -0.43)],
    left: -1.0,
};

const OX: Quadruped = Quadruped {
    neck: Vec3::new(0.0, 0.80, 0.42),
    head: Vec3::new(0.0, 0.90, 0.68),
    tail: Vec3::new(0.0, 0.86, -0.56),
    front: [Vec3::new(0.15, 0.62, 0.32), Vec3::new(0.155, 0.30, 0.32), Vec3::new(0.155, 0.03, 0.33)],
    back: [Vec3::new(0.15, 0.64, -0.40), Vec3::new(0.155, 0.31, -0.46), Vec3::new(0.155, 0.03, -0.42)],
    left: -1.0,
};

/// Footfalls of a walk and of a gallop, front left first.
const FOUR_BEAT: [f32; 4] = [0.0, 0.5, 0.75, 0.25];
const GALLOP: [f32; 4] = [0.46, 0.62, 0.0, 0.14];
/// A camel moves both legs of one side together, which is what rolls it.
const PACE: [f32; 4] = [0.0, 0.5, 0.08, 0.58];

fn trot(beats: &[f32; 4], t: f32, duty: f32, contact: f32, lift: f32) -> [Vec3; 4] {
    std::array::from_fn(|leg| {
        let (travel, up) = step(t + beats[leg], duty);
        v(0.0, up * lift, travel * contact)
    })
}

fn horse(clip: Clip, t: f32) -> Beast {
    let mut out = Beast::default();
    let swish = v(0.05 + wave(t, 2.0, 0.0).max(0.0) * 0.2, 0.0, wave(t, 2.0, 0.1) * 0.28);
    match clip {
        Clip::Walk | Clip::CarryWalk => {
            out.feet = trot(&FOUR_BEAT, t, 0.62, 0.66, 0.11);
            out.body = v(0.0, -0.012 + wave(t, 2.0, 0.0) * 0.012, 0.0);
            out.neck = v(0.06 + wave(t, 2.0, 0.2) * 0.05, 0.0, 0.0);
            out.head.x = -0.05;
            out.tail = swish * 0.5;
        }
        Clip::Run | Clip::Charge | Clip::Rout => {
            out.feet = trot(&GALLOP, t, 0.42, 0.82, 0.26);
            let rock = wave(t, 1.0, 0.08);
            out.body = v(0.0, -0.05 + wave(t, 1.0, 0.33) * 0.055, 0.0);
            out.body_turn.x = rock * 0.10;
            out.neck = v(0.34 - rock * 0.16, 0.0, 0.0);
            out.head.x = -0.26;
            out.tail = v(0.95 + rock * 0.2, 0.0, wave(t, 1.0, 0.5) * 0.15);
        }
        Clip::Strike => {
            out.feet[0].y = ease(1.0 - (t - 0.7).abs() * 6.0) * 0.12;
            out.feet[1].z = 0.04;
            out.body = v(0.0, -0.01, wave(t, 1.0, 0.0) * 0.03);
            out.neck = v(0.05 + wave(t, 1.0, 0.1) * 0.12, wave(t, 1.0, 0.4) * 0.12, 0.0);
            out.tail = swish;
        }
        Clip::Stagger => {
            let rear = (t * PI).sin();
            out.body_turn.x = -0.42 * rear;
            out.body = v(0.0, 0.10 * rear, -0.06 * rear);
            out.neck.x = -0.15 * rear;
            out.feet = [v(0.0, 0.42, 0.10) * rear, v(0.0, 0.34, 0.02) * rear, Vec3::ZERO, Vec3::ZERO];
        }
        Clip::Fall | Clip::Topple => {
            let drop = ease(t / 0.7);
            out.neck.x = 0.45 * drop;
            out.feet = std::array::from_fn(|leg| v(0.0, 0.10, if leg < 2 { 0.14 } else { -0.10 }) * drop);
        }
        _ => {
            let graze = if clip == Clip::Graze || clip == Clip::Shift { ease((0.5 - (t - 0.5).abs()) * 5.0) } else { 0.0 };
            out.body.y = wave(t, 1.0, 0.0) * 0.004;
            out.neck = v(0.95 * graze + wave(t, 1.0, 0.2) * 0.04, wave(t, 1.0, 0.0) * 0.08 * (1.0 - graze), 0.0);
            out.head = v(0.35 * graze + wave(t, 3.0, 0.0) * 0.04 * graze, 0.0, 0.0);
            out.feet[2].y = ease(1.0 - (t - 0.2).abs() * 12.0) * 0.05;
            out.tail = swish;
        }
    }
    out
}

fn rider(motion: Motion, clip: Clip, t: f32) -> Man {
    let mut man = Man { chest: v(0.03, 0.0, 0.0), ..default() };
    let rein = v(0.09, 0.60, 0.24);
    man.hands = [rein, v(-0.24, 0.62, 0.14)];
    match motion {
        Motion::Lance => {
            man.held = [y(-0.35), x(0.10) * z(0.06)];
            man.hands[0] = v(0.20, 0.62, 0.16);
        }
        Motion::Sabre => {
            man.held = [y(-0.35), x(-0.45) * z(0.35)];
            man.hands[0] = v(0.20, 0.62, 0.16);
        }
        _ => {
            man.hands[0] = v(0.23, 0.60, 0.14);
            man.held[0] = x(0.25);
        }
    }
    let mut guard = man;
    match motion {
        Motion::Lance => {
            guard.chest = v(0.22, 0.12, 0.0);
            guard.hands = [v(0.12, 0.66, 0.22), v(-0.20, 0.68, 0.10)];
            guard.held = [y(-0.95), x(FRAC_PI_2 - 0.02) * z(0.03)];
        }
        Motion::Sabre => {
            guard.chest = v(0.18, 0.05, 0.0);
            guard.hands[1] = v(-0.27, 0.98, 0.08);
            guard.held[1] = x(-0.1) * z(0.2);
        }
        _ => {}
    }
    match clip {
        Clip::Run | Clip::Rout => {
            man.chest.x += if clip == Clip::Rout { 0.45 } else { 0.24 };
            man.head.x -= 0.2;
            man.hips.y += wave(t, 1.0, 0.45) * 0.03;
        }
        Clip::Charge => {
            man = guard;
            man.chest.x += 0.14;
            man.head.x -= 0.2;
            man.hips.y += wave(t, 1.0, 0.45) * 0.025;
        }
        Clip::Walk | Clip::CarryWalk => {
            man.chest += v(wave(t, 2.0, 0.1) * 0.03, wave(t, 1.0, 0.0) * 0.04, 0.0);
        }
        Clip::Brace => man = guard,
        Clip::Strike => {
            let mut wind = guard;
            let mut land = guard;
            match motion {
                Motion::Lance => {
                    wind.chest = v(0.05, -0.35, 0.0);
                    wind.hands[1] = v(-0.24, 0.74, -0.10);
                    land.chest = v(0.36, 0.30, 0.0);
                    land.hands[1] = v(-0.14, 0.70, 0.30);
                    land.held[1] = x(FRAC_PI_2 + 0.12);
                }
                Motion::Sabre => {
                    wind.chest = v(-0.05, -0.4, 0.0);
                    wind.hands[1] = v(-0.28, 1.12, -0.04);
                    wind.held[1] = x(-0.9);
                    land.chest = v(0.42, 0.1, -0.12);
                    land.hands[1] = v(-0.26, 0.68, 0.28);
                    land.held[1] = x(1.9) * z(0.15);
                }
                _ => {
                    let mut shot = bowman(man, t);
                    shot.hips = Vec3::ZERO;
                    shot.hips_turn = Vec3::ZERO;
                    shot.chest = v(0.0, -0.85, 0.0);
                    return shot;
                }
            }
            man = keyed(&[(0.0, land), (0.12, land), (0.4, guard), (0.6, guard), (0.86, wind), (0.92, wind), (1.0, land)], t);
        }
        Clip::Stagger => {
            man.chest.x += 0.3 * (t * PI).sin();
        }
        Clip::Watch | Clip::Shift => {
            man.head.y = wave(t, 1.0, 0.0) * 0.5;
            man.chest.y = wave(t, 1.0, -0.05) * 0.12;
        }
        _ => {
            man.head.y = wave(t, 1.0, 0.3) * 0.12;
            man.chest.x += wave(t, 1.0, 0.0) * 0.012;
        }
    }
    man
}

fn mounted(motion: Motion, clip: Clip, t: f32) -> Vec<Bone> {
    let mount = HORSE.pose(&horse(clip, t));
    let mut man = rider(motion, clip, t);
    let mut roll = Bone::default();
    let mut thrown = Bone::default();
    if matches!(clip, Clip::Fall | Clip::Topple) {
        let side = if clip == Clip::Fall { 1.0 } else { -1.0 };
        let over = ease(t / 0.75);
        roll = Bone { turn: z(-side * 1.42 * over), shift: v(side * 0.35, 0.16, 0.0) * over };
        let hips = man::HIPS + Vec3::Y * man::SADDLE;
        thrown = Bone::about(hips, hips + v(side * 0.42, -0.62, 0.10) * over, y(side * 0.7 * over) * x(-0.25 * over));
        man.chest.x = 0.35 * over;
        man.hands = [v(0.36, 0.86, 0.10), v(-0.36, 0.84, 0.10)];
    }
    let seat = mount[bone::BARREL];
    let limbs: [_; 4] = std::array::from_fn(|leg| {
        let (joints, upper) = (HORSE.leg(leg), mount[bone::LEGS + leg * 2]);
        [upper.apply(joints[0]), upper.apply(joints[1]), mount[bone::LEGS + leg * 2 + 1].apply(joints[2])]
    });
    let cloth = drape(&CAPARISON, &seat, &limbs);
    let mut out: Vec<Bone> = man.bones(man::SADDLE).iter().map(|b| b.then(&seat).then(&thrown).then(&roll)).collect();
    out.extend(mount.iter().map(|b| b.then(&roll)));
    out.extend(cloth.iter().map(|b| b.then(&roll)));
    out
}

fn beast(motion: Motion, clip: Clip, t: f32) -> Beast {
    let deer = motion == Motion::Deer;
    let size = if deer { 1.0 } else { 0.7 };
    let mut out = Beast { tail: v(0.0, wave(t, 3.0, 0.0) * 0.25, 0.0), ..default() };
    match clip {
        Clip::Walk | Clip::CarryWalk => {
            out.feet = trot(&FOUR_BEAT, t, 0.62, 0.30 * size, 0.08 * size);
            out.body.y = wave(t, 2.0, 0.0) * 0.008 * size;
            out.neck.x = 0.08 + wave(t, 2.0, 0.2) * 0.04;
        }
        Clip::Run | Clip::Charge | Clip::Rout => {
            out.feet = trot(&GALLOP, t, 0.38, 0.42 * size, 0.18 * size);
            out.body.y = wave(t, 1.0, 0.33) * 0.06 * size;
            out.body_turn.x = wave(t, 1.0, 0.08) * 0.14;
            out.neck.x = if deer { 0.15 } else { 0.05 };
        }
        Clip::Graze => {
            let down = ease((0.5 - (t - 0.5).abs()) * 6.0);
            out.neck.x = if deer { 1.9 } else { 0.38 } * down;
            out.head.x = if deer { -0.12 } else { 0.55 } * down + wave(t, 6.0, 0.0) * 0.05 * down;
        }
        Clip::Fall | Clip::Topple => {
            let over = ease(t);
            out.body_turn.z = -1.45 * over;
            out.body = v(0.12, if deer { -0.36 } else { -0.20 }, 0.0) * over;
            out.neck.x = 0.6 * over;
            out.feet = [v(0.5, 0.02, 0.10) * over * size; 4];
        }
        _ => {
            out.neck = v(0.05, wave(t, 1.0, 0.0) * 0.35, 0.0);
            out.body.y = wave(t, 1.0, 0.0) * 0.003;
        }
    }
    out
}

/// A camel under its load, or an ox before a cart.
fn burden(motion: Motion, clip: Clip, t: f32) -> Beast {
    let camel = motion == Motion::Camel;
    let mut out = Beast { tail: v(0.04, 0.0, wave(t, 3.0, 0.0) * 0.22), ..default() };
    match clip {
        Clip::Walk | Clip::CarryWalk | Clip::Run | Clip::Charge | Clip::Rout => {
            let hurry = !matches!(clip, Clip::Walk | Clip::CarryWalk);
            let (beats, contact, lift) = if camel { (&PACE, 0.95, 0.12) } else { (&FOUR_BEAT, 0.60, 0.07) };
            out.feet = trot(beats, t, if hurry { 0.52 } else { 0.62 }, contact, lift * if hurry { 1.5 } else { 1.0 });
            out.body.y = -0.02 + wave(t, 2.0, 0.0) * 0.012;
            out.body_turn.z = wave(t, 1.0, 0.1) * if camel { 0.05 } else { 0.02 };
            out.neck.x = 0.06 + wave(t, 2.0, 0.2) * if camel { 0.09 } else { 0.05 };
            out.head.x = -wave(t, 2.0, 0.2) * 0.06;
        }
        Clip::Fall | Clip::Topple => {
            let over = ease(t);
            out.body_turn.z = -1.4 * over;
            out.body = v(0.15, if camel { -0.72 } else { -0.38 }, 0.0) * over;
            out.neck.x = 0.7 * over;
            out.feet = [v(0.55, 0.04, 0.08) * over; 4];
        }
        Clip::Graze | Clip::Shift => {
            let down = ease((0.5 - (t - 0.5).abs()) * 6.0);
            out.neck.x = if camel { 1.45 } else { 0.62 } * down;
            out.head.x = if camel { 0.1 } else { 0.35 } * down + wave(t, 8.0, 0.0) * 0.04 * down;
        }
        _ => {
            // Chewing, and now and then a look round.
            out.head.x = wave(t, 5.0, 0.0) * 0.03;
            out.neck = v(0.03, wave(t, 1.0, 0.0) * 0.22, 0.0);
            out.body.y = wave(t, 1.0, 0.0) * 0.004;
        }
    }
    out
}

/// The beam falls under its weight and whips the sling over; then a crew
/// winds it down again. It looses at zero.
fn trebuchet(clip: Clip, t: f32) -> [Bone; 6] {
    let mut out = [Bone::default(); 6];
    let pivot = v(0.0, 1.9, 0.0);
    let hanger = v(0.0, 2.202, 0.470);
    let cocked = 0.0;
    let loosed = 2.05;
    let angle = if clip != Clip::Strike {
        cocked
    } else if t < 0.10 {
        loosed + 0.35 * wave(t, 5.0, 0.0)
    } else if t < 0.24 {
        loosed + 0.12 * wave(t - 0.10, 14.0, 0.0) * (1.0 - (t - 0.10) / 0.14)
    } else if t < 0.80 {
        loosed + (cocked - loosed) * ease((t - 0.24) / 0.56)
    } else if t < 0.85 {
        cocked
    } else {
        cocked + (loosed - cocked) * ((t - 0.85) / 0.15).powi(2)
    };
    out[1] = Bone::about(pivot, pivot, x(angle));
    let hangs = out[1].apply(hanger);
    let swing = if clip == Clip::Strike && t < 0.24 { wave(t, 8.0, 0.0) * 0.22 * (1.0 - t / 0.24) } else { 0.0 };
    out[2] = Bone::about(hanger, hangs, x(swing));
    if matches!(clip, Clip::Fall | Clip::Topple) {
        let down = ease(t / 0.8);
        let slump = Bone { turn: z(0.5 * down) * x(0.25 * down), shift: v(0.25, -0.35, 0.0) * down };
        out = out.map(|b| b.then(&slump));
    }
    out
}

fn cart(motion: Motion, clip: Clip, t: f32) -> [Bone; 6] {
    if motion == Motion::Trebuchet {
        return trebuchet(clip, t);
    }
    let mut out = [Bone::default(); 6];
    let (radius, wide, long) = motion.running_gear();
    let moving = matches!(clip, Clip::Walk | Clip::Run | Clip::Charge | Clip::Rout | Clip::CarryWalk);
    let spin = if moving { x(t * TAU) } else { Quat::IDENTITY };
    for (i, (sx, sz)) in [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
        let hub = v(sx * wide, radius, sz * long);
        out[i + 2] = Bone::about(hub, hub, spin);
    }
    let jolt = if moving { wave(t, 3.0, 0.0) * 0.006 } else { 0.0 };
    out[0].shift.y = jolt;
    if motion == Motion::Ram {
        // Draws back slowly, swings in fast; the head meets the gate at zero.
        let swing = if clip != Clip::Strike {
            if moving { wave(t, 1.0, 0.0) * 0.02 } else { 0.0 }
        } else if t < 0.14 {
            0.22 * (1.0 - ease(t / 0.14))
        } else if t < 0.8 {
            -0.30 * ease((t - 0.14) / 0.66)
        } else {
            -0.30 + 0.52 * ((t - 0.8) / 0.2).powi(2)
        };
        out[1] = Bone { turn: Quat::IDENTITY, shift: v(0.0, swing * swing * 0.35 + jolt, swing) };
    } else if motion == Motion::Mangonel {
        let pivot = v(0.0, 0.71, -0.02);
        // The file models the arm at rest pointing up and back.
        let angle = if clip != Clip::Strike {
            -0.65
        } else if t < 0.05 {
            0.55 + 0.35 * (t / 0.05)
        } else if t < 0.16 {
            0.9 - 0.12 * wave(t - 0.05, 9.0, 0.0)
        } else if t < 0.78 {
            0.9 - 1.55 * ease((t - 0.16) / 0.62)
        } else if t < 0.95 {
            -0.65
        } else {
            -0.65 + 1.20 * ((t - 0.95) / 0.05).powi(2)
        };
        out[1] = Bone::about(pivot, pivot + Vec3::Y * jolt, x(angle));
    }
    if matches!(clip, Clip::Fall | Clip::Topple) {
        let down = ease(t / 0.6);
        let slump = Bone { turn: z(0.22 * down) * x(-0.10 * down), shift: v(0.0, -0.13, 0.0) * down };
        out[0] = slump;
        out[1] = out[1].then(&slump);
        for (i, side) in [-1.0f32, 1.0, -1.0, 1.0].into_iter().enumerate() {
            let hub = v(side * wide, radius, if i < 2 { long } else { -long });
            let lies = hub + v(side * 0.16, -radius + 0.06, 0.0) * down;
            out[i + 2] = Bone::about(hub, lies, z(side * 1.35 * down));
        }
    }
    out
}

fn hull(clip: Clip, t: f32) -> Bone {
    if matches!(clip, Clip::Fall | Clip::Topple) {
        let down = ease(t);
        return Bone { turn: x(-0.55 * down) * z(0.5 * down), shift: v(0.0, -1.7 * down, 0.0) };
    }
    let way = if clip == Clip::Walk { 1.0 } else { 0.6 };
    let turn = x(wave(t, 1.0, 0.0) * 0.035 * way - 0.02 * way) * z(wave(t, 2.0, 0.15) * 0.03);
    Bone { turn, shift: v(0.0, wave(t, 1.0, 0.25) * 0.022, 0.0) }
}

/// Seconds from one stroke of the oars to the next, and between two pulls at a net.
pub const STROKE: f32 = 1.9;
pub const PULL: f32 = 1.5;

/// Where the right oar turns, as `scripts/art/people/works.py` made it, how far
/// the hand holds it from there and how high its seat is.
const THOLE: Vec3 = Vec3::new(0.375, 0.300, -0.17);
const GRIP: Vec2 = Vec2::new(0.115, 0.375);
const THWART: f32 = 0.183;

/// What a unit of the boat's model is in the proportions of the man in it.
fn boat_unit() -> f32 {
    use super::catalogue::{CATALOGUE, man as grown};
    use super::scene::FigureLook;
    /// From stem to stern of the file.
    const LONG: f32 = 1.91;
    super::catalogue::drawn(CATALOGUE.figure(FigureLook::Skiff).long.unwrap_or(5.5)) / LONG / (grown() / man::TALL)
}

fn seat() -> f32 {
    THWART * boat_unit()
}

/// How far astern the hands are, 1 at the catch and -1 at the finish, and how
/// far the blades are out of the water.
fn stroke(t: f32) -> (f32, f32) {
    const PULLS: f32 = 0.46;
    let (reach, lift) =
        if t < PULLS { ((t / PULLS * PI).cos(), 0.0) } else { (-((t - PULLS) / (1.0 - PULLS) * PI).cos(), ((t - PULLS) / (1.0 - PULLS) * PI).sin()) };
    (reach, lift)
}

/// Where the blade of an oar goes into the water, in units of the boat's model.
pub fn dips(side: f32) -> Vec3 {
    oar(side, 0.0).apply(v(1.2 * side, 0.0, THOLE.z))
}

/// The oar on one side of the boat, 1 for the side of +x.
fn oar(side: f32, t: f32) -> Bone {
    let (reach, lift) = stroke(t);
    let at = v(THOLE.x * side, THOLE.y, THOLE.z);
    Bone::about(at, at, y(-reach * 0.52 * side) * z((lift * 0.20 - 0.03) * side))
}

fn skiff(clip: Clip, t: f32) -> [Bone; 3] {
    let body = match clip {
        // He stands in her and pulls: she gives to his side.
        Clip::Haul => Bone { turn: z(-0.02 + 0.015 * wave(t, 1.0, 0.0)), shift: Vec3::ZERO },
        _ => hull(clip, t),
    };
    let oars = match clip {
        Clip::Row => {
            // She checks a little between strokes.
            let body = Bone { turn: x(-0.012 * wave(t, 1.0, 0.1)), shift: v(0.0, 0.006 * wave(t, 1.0, 0.3), 0.0) };
            return [body, oar(1.0, t).then(&body), oar(-1.0, t).then(&body)];
        }
        // Drawn in along her sides.
        _ => [1.0, -1.0].map(|side| {
            let at = v(THOLE.x * side, THOLE.y, THOLE.z);
            Bone::about(at, v(0.33 * side, THOLE.y + 0.03, -0.05), y(1.32 * side) * z(0.30 * side))
        }),
    };
    [body, oars[0].then(&body), oars[1].then(&body)]
}

/// Head, middle and tail. The bend runs down it from the head.
fn fish(t: f32) -> [Bone; 3] {
    let bend = |lag: f32, most: f32| y(wave(t, 1.0, -lag) * most);
    let (waist, root) = (v(0.0, 0.0, 0.06), v(0.0, 0.0, -0.24));
    let head = Bone { turn: bend(0.0, 0.07), shift: v(wave(t, 1.0, 0.0) * -0.012, 0.0, 0.0) };
    let middle = Bone::about(waist, waist, bend(0.18, 0.16)).then(&head);
    let tail = Bone::about(root, root, bend(0.38, 0.42)).then(&middle);
    [head, middle, tail]
}

fn bird(t: f32) -> [Bone; 3] {
    // A few beats, then a glide.
    let beat = ease((0.45 - t) * 12.0).min(ease(t * 14.0));
    let flap = wave(t, 9.0, 0.0) * 0.62 * beat + 0.10;
    let shoulder = v(0.05, 0.02, 0.02);
    let body = Bone { turn: Quat::IDENTITY, shift: v(0.0, -wave(t, 9.0, 0.1) * 0.015 * beat, 0.0) };
    let wing = |side: f32| {
        let at = v(shoulder.x * side, shoulder.y, shoulder.z);
        Bone::about(at, at, z(flap * side)).then(&body)
    };
    [body, wing(-1.0), wing(1.0)]
}

/// The whole library in the form the shader indexes.
pub struct ClipTable {
    /// Per motion and clip: first vector, frame count, bones per frame, loops.
    pub headers: Vec<UVec4>,
    /// Two vectors per bone: rotation, then translation in rig units.
    pub poses: Vec<Vec4>,
}

impl ClipTable {
    pub fn bake() -> Self {
        let mut table = Self { headers: Vec::new(), poses: Vec::new() };
        for motion in MOTIONS {
            for clip in CLIPS {
                let timing = motion.timing(clip);
                let rate = if timing.seconds > 3.0 && motion.skeleton() != Skeleton::Bird { 8.0 } else { 26.0 };
                let frames = ((timing.seconds * rate).ceil() as u32).clamp(2, 90);
                let first = table.poses.len() as u32;
                let last = if timing.looping { frames } else { frames - 1 };
                for frame in 0..frames {
                    for b in motion.sample(clip, frame as f32 / last as f32) {
                        table.poses.push(Vec4::from(b.turn));
                        table.poses.push(b.shift.extend(0.0));
                    }
                }
                let bones = motion.skeleton().bones() as u32;
                table.headers.push(UVec4::new(first, frames, bones, u32::from(timing.looping)));
            }
        }
        table
    }

    pub fn index(motion: Motion, clip: Clip) -> u32 {
        motion as u32 * CLIPS.len() as u32 + clip as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_list_every_motion_and_clip_at_its_own_index() {
        assert!(CLIPS.iter().enumerate().all(|(i, c)| *c as usize == i));
        assert!(MOTIONS.iter().enumerate().all(|(i, m)| *m as usize == i));
        let table = ClipTable::bake();
        assert_eq!(table.headers.len(), CLIPS.len() * MOTIONS.len());
        for motion in MOTIONS {
            for clip in CLIPS {
                let header = table.headers[ClipTable::index(motion, clip) as usize];
                assert_eq!(header.z as usize, motion.skeleton().bones(), "{motion:?}");
                assert!((header.x + header.y * header.z * 2) as usize <= table.poses.len());
            }
        }
        assert!(table.poses.iter().all(|v| v.is_finite()));
    }

    /// A loop that does not close pops once per cycle for the whole army.
    #[test]
    fn loops_close_and_nothing_jumps_between_frames() {
        for motion in MOTIONS {
            let bones = motion.skeleton().bones();
            for clip in CLIPS {
                let timing = motion.timing(clip);
                let probe = Vec3::new(0.1, 0.4, 0.1);
                let steps = 400;
                let at = |i: usize| motion.sample(clip, i as f32 / steps as f32);
                let close = |a: &[Bone], b: &[Bone], limit: f32, what: &str| {
                    for k in 0..bones {
                        let gap = a[k].apply(probe).distance(b[k].apply(probe));
                        assert!(gap < limit, "{motion:?} {clip:?} bone {k} {what}: {gap}");
                    }
                };
                let mut before = at(0);
                if timing.looping {
                    close(&at(steps), &before, 0.02, "does not close");
                }
                for i in 1..=steps {
                    let now = at(i);
                    // A bowstring is let go in no time at all.
                    if !matches!(motion, Motion::Bow | Motion::HorseBow) {
                        close(&before, &now, 0.16, "jumps");
                    }
                    before = now;
                }
            }
        }
    }

    #[test]
    fn a_man_keeps_his_feet_on_the_ground_and_his_joints_together() {
        for motion in MOTIONS.into_iter().filter(|m| m.skeleton() == Skeleton::Foot) {
            for clip in CLIPS.into_iter().filter(|c| !matches!(c, Clip::Fall | Clip::Topple | Clip::Thrown | Clip::Lie)) {
                for i in 0..60 {
                    let bones = foot(motion, clip, i as f32 / 60.0).bones(0.0);
                    let mut lowest = f32::MAX;
                    for side in 0..2 {
                        let flip = |mut p: Vec3| {
                            if side == 1 {
                                p.x = -p.x;
                            }
                            p
                        };
                        let joined = |a: usize, b: usize, at: Vec3| {
                            let gap = bones[a].apply(flip(at)).distance(bones[b].apply(flip(at)));
                            assert!(gap < 2e-3, "{motion:?} {clip:?} {a}-{b}: {gap}");
                        };
                        joined(bone::CHEST, bone::ARM[side], man::SHOULDER);
                        joined(bone::ARM[side], bone::FOREARM[side], man::ELBOW);
                        joined(bone::FOREARM[side], bone::HELD[side], man::PALM);
                        joined(bone::HIPS, bone::THIGH[side], man::HIP);
                        joined(bone::THIGH[side], bone::SHIN[side], man::KNEE);
                        lowest = lowest.min(bones[bone::SHIN[side]].apply(flip(man::ANKLE)).y);
                    }
                    assert!(lowest > 0.0, "{motion:?} {clip:?} sinks to {lowest}");
                    let limit = if matches!(clip, Clip::Run | Clip::Charge | Clip::Rout | Clip::Climb | Clip::Row | Clip::Haul) { 0.2 } else { 0.06 };
                    assert!(lowest < limit, "{motion:?} {clip:?} floats at {lowest}");
                }
            }
        }
    }

    #[test]
    fn a_thrown_man_lies_flat_and_ends_on_his_feet() {
        for motion in MOTIONS.into_iter().filter(|m| m.skeleton() == Skeleton::Foot) {
            let head = |t: f32| foot(motion, Clip::Thrown, t).bones(0.0)[bone::HEAD].apply(man::NECK).y;
            assert!(head(0.0) > 0.7 && head(1.0) > 0.7, "{motion:?}");
            assert!(head(0.45) < 0.25, "{motion:?} props himself up at {}", head(0.45));
            let lying = foot(motion, Clip::Thrown, 0.45).bones(0.0);
            let dead = foot(motion, Clip::Lie, 0.0).bones(0.0);
            assert!(lying.iter().zip(&dead).all(|(a, b)| a.shift.distance(b.shift) < 1e-4), "{motion:?} moves when he dies");
        }
    }

    #[test]
    fn the_string_reaches_the_hand_only_while_drawn() {
        let string = man::PALM + man::STRING;
        let gap = |t: f32| {
            let bones = foot(Motion::Bow, Clip::Strike, t).bones(0.0);
            let hand = bones[bone::HELD[1]].apply(Vec3::new(-man::PALM.x, man::PALM.y, 0.0));
            bones[bone::NOCK].apply(string).distance(hand)
        };
        assert!(gap(0.95) < 1e-3);
        assert!(gap(0.05) > 0.1, "a loosed string springs back");
    }
}
