//! Bone numbering, resting joints and how loaded parts bind to them.

use bevy::prelude::*;

use super::shape::{Shape, Vertex, class};

pub mod bone {
    pub const HIPS: usize = 0;
    pub const CHEST: usize = 1;
    pub const HEAD: usize = 2;
    pub const ARM: [usize; 2] = [3, 4];
    pub const FOREARM: [usize; 2] = [5, 6];
    pub const THIGH: [usize; 2] = [7, 8];
    pub const SHIN: [usize; 2] = [9, 10];
    pub const HELD: [usize; 2] = [11, 12];
    pub const NOCK: usize = 13;
    pub const LOAD: usize = 14;
    /// Four-legged bodies count up from their first bone in this order.
    pub const BARREL: usize = 0;
    pub const NECK: usize = 1;
    pub const MUZZLE: usize = 2;
    pub const TAIL: usize = 3;
    pub const LEGS: usize = 4;
    /// A mount's bones follow its rider's.
    pub const MOUNT: usize = 15;
    /// Panels of hanging cloth come last: a man on foot has a tunic's and a
    /// robe's, a rider his horse's.
    pub const TUNIC: usize = 15;
    pub const ROBE: usize = TUNIC + super::cloth::TUNIC.panels;
    pub const CAPARISON: usize = 27;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skeleton {
    Still,
    Foot,
    Mounted,
    Beast,
    Cart,
    Hull,
    /// A hull and its two oars.
    Boat,
    Bird,
    Fish,
}

impl Skeleton {
    pub fn bones(self) -> usize {
        match self {
            Self::Still => 0,
            Self::Foot => bone::ROBE + cloth::ROBE.panels,
            Self::Mounted => bone::CAPARISON + cloth::CAPARISON.panels,
            Self::Beast => 12,
            Self::Cart => 6,
            Self::Hull => 1,
            Self::Boat | Self::Bird | Self::Fish => 3,
        }
    }
}

/// Resting joints of a standing man in units of his own proportion `h`, left
/// (+x) first. The figure faces +z.
pub mod man {
    use bevy::prelude::Vec3;
    pub const HIPS: Vec3 = Vec3::new(0.0, 0.46, 0.0);
    pub const WAIST: Vec3 = Vec3::new(0.0, 0.60, 0.0);
    /// Top of the head.
    pub const TALL: f32 = 1.12;
    pub const NECK: Vec3 = Vec3::new(0.0, 0.88, 0.0);
    pub const SHOULDER: Vec3 = Vec3::new(0.186, 0.85, 0.0);
    pub const ELBOW: Vec3 = Vec3::new(0.186, 0.68, 0.0);
    pub const PALM: Vec3 = Vec3::new(0.186, 0.51, 0.0);
    pub const HIP: Vec3 = Vec3::new(0.096, 0.46, 0.0);
    pub const KNEE: Vec3 = Vec3::new(0.096, 0.235, 0.0);
    pub const ANKLE: Vec3 = Vec3::new(0.096, 0.03, 0.0);
    /// How far a saddle lifts a rider.
    pub const SADDLE: f32 = 0.64;
    pub const STRING: Vec3 = Vec3::new(0.0, 0.0, -0.0725);
}

/// Cloth that hangs from a ring and swings clear of the limbs under it.
pub mod cloth {
    use bevy::prelude::{Vec2, Vec3};

    #[derive(Clone, Copy, Debug)]
    pub struct Hanging {
        /// Middle of the ring it hangs from, and the ring's half axes.
        pub centre: Vec3,
        pub ring: Vec2,
        /// Distance from ring to hem, and how much it widens on the way.
        pub length: f32,
        pub flare: f32,
        /// Thickness of the limbs it covers.
        pub limb: f32,
        pub panels: usize,
    }

    const BELT: Vec3 = Vec3::new(0.0, 0.54, 0.0);
    const HIPS: Vec2 = Vec2::new(0.124, 0.096);
    pub const TUNIC: Hanging = Hanging { centre: BELT, ring: HIPS, length: 0.29, flare: 0.15, limb: 0.060, panels: 12 };
    pub const ROBE: Hanging = Hanging { length: 0.50, flare: 0.11, ..TUNIC };
    pub const CAPARISON: Hanging = Hanging {
        centre: Vec3::new(0.0, 0.84, -0.07),
        ring: Vec2::new(0.218, 0.565),
        length: 0.44,
        flare: 0.09,
        limb: 0.060,
        panels: 12,
    };

    impl Hanging {
        /// The two panels a resting point lies between, and the share of the first.
        pub fn between(&self, point: Vec3) -> ([usize; 2], f32) {
            let from = (point - self.centre).xz() / self.ring;
            let turn = from.x.atan2(from.y).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * self.panels as f32;
            let first = turn.floor() as usize % self.panels;
            ([first, (first + 1) % self.panels], 1.0 - turn.fract())
        }
    }

    use bevy::prelude::Vec3Swizzles;
}

pub struct Part {
    pub name: String,
    pub pivot: Vec3,
    pub shape: Shape,
}

pub struct Bound {
    pub shape: Shape,
    /// World size of one rig unit.
    pub unit: f32,
}

fn smooth(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn side(name: &str) -> usize {
    usize::from(name.ends_with('R'))
}

fn quadruped_leg(name: &str) -> Option<usize> {
    let name = name.strip_prefix("Horse").unwrap_or(name);
    let (joint, leg) = if let Some(leg) = name.strip_prefix("Upper") {
        (0, leg)
    } else {
        (1, name.strip_prefix("Lower")?)
    };
    let leg = ["FL", "FR", "BL", "BR"].iter().position(|l| *l == leg)?;
    Some(bone::LEGS + leg * 2 + joint)
}

fn quadruped(name: &str) -> Option<usize> {
    match name {
        "Body" => Some(bone::BARREL),
        "Neck" | "HorseNeck" => Some(bone::NECK),
        "Head" | "HorseHead" => Some(bone::MUZZLE),
        "Tail" | "HorseTail" => Some(bone::TAIL),
        _ => quadruped_leg(name),
    }
}

fn wheel(name: &str) -> Option<usize> {
    if name == "Weight" {
        return Some(2);
    }
    let corner = name.strip_prefix("Wheel")?;
    ["FL", "FR", "BL", "BR"].iter().position(|w| *w == corner).map(|i| i + 2)
}

/// The files put a figure's left hand at -x while it faces +z, which makes
/// every swordsman left-handed. Mirroring at load turns them round.
pub fn assemble(skeleton: Skeleton, parts: Vec<Part>) -> Result<Bound, String> {
    let find = |name: &str| parts.iter().find(|p| p.name == name).map(|p| p.pivot);
    let man = matches!(skeleton, Skeleton::Foot | Skeleton::Mounted);
    let unit = if man {
        let shoulder = find("ArmL").ok_or("no ArmL")?;
        match find("ForearmL") {
            Some(elbow) => (shoulder.y - elbow.y) / 0.17,
            None => shoulder.y / man::SHOULDER.y,
        }
    } else {
        1.0
    };
    let mut out = Shape::default();
    let hem = parts.iter().filter(|p| p.name == "Body").map(|p| p.shape.bounds().0.y / unit).fold(1.0, f32::min);
    let hanging = if hem < 0.2 { (cloth::ROBE, bone::ROBE) } else { (cloth::TUNIC, bone::TUNIC) };
    for Part { name, pivot, shape } in parts {
        let bound = match skeleton {
            Skeleton::Still => shape,
            Skeleton::Foot => bind_man(&name, shape, unit, 0.0, hanging)?,
            Skeleton::Mounted => match quadruped(&name) {
                Some(bone::BARREL) => {
                    let ring = cloth::CAPARISON.centre.y;
                    shape.sliced(ring).map(|v| {
                        let at = v.position / unit;
                        if v.class != class::LEATHER && at.y < ring {
                            hang(v, at, cloth::CAPARISON, bone::CAPARISON);
                        } else {
                            v.bones = [(bone::MOUNT + bone::BARREL) as u8; 2];
                        }
                    })
                }
                Some(b) => shape.map(|v| v.bones = [(bone::MOUNT + b) as u8; 2]),
                None => bind_man(&name, shape, unit, man::SADDLE, hanging)?,
            },
            Skeleton::Beast => {
                let b = quadruped(&name).ok_or_else(|| format!("no bone for {name}"))? as u8;
                shape.map(|v| v.bones = [b; 2])
            }
            Skeleton::Cart => match wheel(&name) {
                Some(b) => shape.map(|v| v.bones = [b as u8; 2]),
                None if name == "ArmR" => shape.map(|v| {
                    v.bones = [1, 0];
                    // A ram's slings hang from the frame: their tops stay put.
                    v.weight = if pivot.y > 0.1 { 1.0 } else { 1.0 - smooth(0.62, 0.9, v.position.y) };
                }),
                None => shape,
            },
            Skeleton::Hull => shape,
            Skeleton::Boat => {
                let b = match name.as_str() {
                    "OarL" => 1,
                    "OarR" => 2,
                    _ => 0,
                };
                shape.map(|v| v.bones = [b; 2])
            }
            Skeleton::Fish => shape.map(|v| {
                // Two joints, and the flesh between them bends.
                let (a, b, low, high) = if v.position.z > -0.09 { (0, 1, -0.02, 0.14) } else { (1, 2, -0.34, -0.16) };
                (v.bones, v.weight) = ([a, b], smooth(low, high, v.position.z));
            }),
            Skeleton::Bird => {
                let b = match name.as_str() {
                    "gull_wing_left" => 1,
                    "gull_wing_right" => 2,
                    _ => 0,
                };
                shape.map(|v| v.bones = [b; 2])
            }
        };
        out.append(&bound);
    }
    Ok(Bound { shape: if man { out.mirrored() } else { out }, unit })
}

fn hang(v: &mut Vertex, at: Vec3, cloth: cloth::Hanging, first: usize) {
    // The file's left is the figure's right.
    let (panels, share) = cloth.between(at * Vec3::new(-1.0, 1.0, 1.0));
    v.bones = panels.map(|p| (first + p) as u8);
    v.weight = share;
}

fn bind_man(name: &str, shape: Shape, unit: f32, lift: f32, hanging: (cloth::Hanging, usize)) -> Result<Shape, String> {
    let rest = |y: f32| y / unit - lift;
    let plane = |y: f32| (y + lift) * unit;
    let s = side(name);
    Ok(match name {
        "Body" | "RiderBody" => {
            let seated = name == "RiderBody";
            let mut shape = shape;
            for y in [cloth::TUNIC.centre.y, 0.58, 0.63, 0.68, 0.87, 0.9] {
                shape = shape.sliced(plane(y));
            }
            shape.map(|v| {
                let y = rest(v.position.y);
                if y > 0.8 {
                    (v.bones, v.weight) = ([bone::HEAD as u8, bone::CHEST as u8], smooth(0.865, 0.905, y));
                } else if y > cloth::TUNIC.centre.y || seated {
                    (v.bones, v.weight) = ([bone::CHEST as u8, bone::HIPS as u8], smooth(0.54, 0.69, y));
                } else {
                    hang(v, v.position / unit, hanging.0, hanging.1);
                }
            })
        }
        "ArmL" | "ArmR" => {
            let mut shape = shape;
            for y in [0.70, 0.68, 0.66] {
                shape = shape.sliced(plane(y));
            }
            shape.map(|v| {
                v.bones = [bone::ARM[s] as u8, bone::FOREARM[s] as u8];
                v.weight = smooth(0.655, 0.705, rest(v.position.y));
            })
        }
        "ForearmL" | "ForearmR" => shape.map(|v| v.bones = [bone::FOREARM[s] as u8; 2]),
        "LegL" | "LegR" if lift > 0.0 => shape.map(|v| v.bones = [bone::HIPS as u8; 2]),
        "LegL" | "LegR" => {
            let mut shape = shape;
            for y in [0.27, 0.25, 0.235, 0.22, 0.2] {
                shape = shape.sliced(plane(y));
            }
            shape.map(|v| {
                v.bones = [bone::THIGH[s] as u8, bone::SHIN[s] as u8];
                v.weight = smooth(0.205, 0.265, rest(v.position.y));
            })
        }
        "WeaponL" | "WeaponR" => shape.map(|v| v.bones = [bone::HELD[s] as u8; 2]),
        "StringTop" | "StringBottom" => {
            let (low, high) = shape.bounds();
            let top = name == "StringTop";
            shape.map(|v| {
                let up = (v.position.y - low.y) / (high.y - low.y).max(1e-6);
                v.bones = [bone::HELD[0] as u8, bone::NOCK as u8];
                v.weight = if top { up } else { 1.0 - up };
                v.class = class::CLOTH;
            })
        }
        other => return Err(format!("no bone for {other}")),
    })
}

#[cfg(test)]
mod tests {
    use super::super::shape::solid;
    use super::*;

    fn part(name: &str, pivot: Vec3, low: Vec3, high: Vec3) -> Part {
        Part { name: name.into(), pivot, shape: solid::block(low, high, Vec3::ONE, class::CLOTH) }
    }

    #[test]
    fn a_man_bends_at_joints_that_have_vertices_and_holds_his_weapon_in_the_right_hand() {
        let h = 0.8;
        let at = |x: f32, y: f32| Vec3::new(x, y, 0.0) * h;
        let parts = vec![
            part("Body", Vec3::ZERO, Vec3::new(-0.1, 0.375, -0.1) * h, Vec3::new(0.1, 1.07, 0.1) * h),
            part("ArmL", at(-0.186, 0.85), at(-0.22, 0.68), at(-0.15, 0.87) + Vec3::Z * 0.05),
            part("ForearmL", at(-0.186, 0.68), at(-0.22, 0.5), at(-0.15, 0.68) + Vec3::Z * 0.05),
            part("LegL", at(-0.096, 0.46), at(-0.14, 0.0), at(-0.05, 0.46) + Vec3::Z * 0.05),
            part("WeaponR", at(0.186, 0.51), at(0.18, 0.3), at(0.2, 1.4) + Vec3::Z * 0.02),
        ];
        let bound = assemble(Skeleton::Foot, parts).unwrap();
        assert!((bound.unit - h).abs() < 1e-5);
        let on = |b: usize| bound.shape.vertices.iter().filter(move |v| v.weight > 0.5 && v.bones[0] as usize == b);
        assert!(on(bone::HELD[1]).count() > 0 && on(bone::HELD[1]).all(|v| v.position.x < 0.0), "right is -x facing +z");
        assert!(on(bone::ARM[0]).all(|v| v.position.x > 0.0));
        assert!(on(bone::HEAD).all(|v| v.position.y > 0.86 * h));
        assert!(bound.shape.vertices.iter().any(|v| v.bones[1] as usize == bone::SHIN[0] && (0.1..0.9).contains(&v.weight)));
        let skirt: Vec<_> = bound.shape.vertices.iter().filter(|v| v.bones[0] as usize >= bone::TUNIC).collect();
        assert!(skirt.iter().any(|v| v.position.y < 0.4 * h));
        // A quarter of the way round hangs at +x, three quarters at -x.
        let half = cloth::TUNIC.panels / 2;
        assert!(skirt.iter().all(|v| v.position.x.abs() < 1e-3 || (v.bones[0] as usize - bone::TUNIC < half) == (v.position.x > 0.0)));
    }

    #[test]
    fn a_part_without_a_bone_is_an_error_rather_than_a_limb_stuck_to_the_hips() {
        let parts = vec![part("ArmL", Vec3::Y, Vec3::ZERO, Vec3::ONE), part("Halo", Vec3::ZERO, Vec3::ZERO, Vec3::ONE)];
        assert!(assemble(Skeleton::Foot, parts).err().unwrap().contains("Halo"));
    }
}
