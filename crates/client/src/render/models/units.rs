//! Detailed procedural unit meshes (port of src/game/meshes/units.ts +
//! unitImpostor.ts). Each kind is baked into ONE mesh with per-vertex colors:
//! team-tintable parts (the TS `tunic` material) are vertex-colored WHITE so the
//! owner's team material tints them; fixed details (wood, metal, skin, hide)
//! keep their baked colors.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::mesh::{Mesh, MeshBuilder, Meshable};
use bevy::prelude::*;
use saladin_sim::{UnitKind, unit_def};

/// Team-tintable parts: pure white, replaced by the owner's color in
/// `bake_team` — the material stays white so every baked detail color
/// (skin, wood, steel, hide) renders true instead of being multiplied
/// toward the team hue.
const TINT: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Animatable part groups of a unit model. Everything not claimed by a span
/// is `Body`; the animator drives the rest procedurally (walk swing, attack
/// chop, wheel spin), so models stay self-contained merged-primitive meshes —
/// no asset pipeline, still one instanced draw per (kind, team, group).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RigGroup {
    Body,
    LegL,
    LegR,
    ArmL,
    ArmR,
    WheelFL,
    WheelFR,
    WheelBL,
    WheelBR,
    ForearmL,
    ForearmR,
    WeaponL,
    WeaponR,
    StringTop,
    StringBottom,
    RiderBody,
    HorseNeck,
    HorseHead,
    HorseTail,
    HorseUpperFL,
    HorseLowerFL,
    HorseUpperFR,
    HorseLowerFR,
    HorseUpperBL,
    HorseLowerBL,
    HorseUpperBR,
    HorseLowerBR,
}

impl RigGroup {
    pub fn is_wheel(self) -> bool {
        matches!(self, RigGroup::WheelFL | RigGroup::WheelFR | RigGroup::WheelBL | RigGroup::WheelBR)
    }
}

/// One animatable piece: mesh vertices are baked RELATIVE to `pivot`, the
/// render child sits at `pivot`, so rotating the child swings the part
/// around its joint.
pub struct RigPart {
    pub group: RigGroup,
    pub pivot: Vec3,
    pub mesh: Mesh,
    pub launch: Option<crate::render::launch::LaunchPoint>,
}

/// Small resource bundle shown on a peasant's back while hauling.
pub fn carry_sack_mesh() -> Mesh {
    let p = pal();
    merge(vec![
        part(
            sphere(0.16, 8, 6),
            p.leather,
            Transform::from_xyz(0.0, 0.0, 0.0).with_scale(Vec3::new(1.0, 0.85, 0.7)),
        ),
        part(
            torus(0.1, 0.02, 4, 8, PI * 2.0),
            p.rope,
            at(0.0, 0.1, 0.0, Quat::from_rotation_x(0.2)),
        ),
    ])
}

/// Clone a unit mesh with its pure-white (team) vertices recolored to `hex`.
pub fn bake_team(mesh: &Mesh, hex: u32) -> Mesh {
    use bevy::mesh::VertexAttributeValues;
    let team = srgb(hex);
    let mut m = mesh.clone();
    if let Some(VertexAttributeValues::Float32x4(colors)) = m.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        for c in colors.iter_mut() {
            if *c == TINT {
                *c = team;
            }
        }
    }
    m
}

/// Clone a mesh with every vertex colour shifted in HSV — hue in degrees,
/// saturation and value as multipliers. The way thousands of props get colour
/// variety without a single per-entity material: K pre-tinted copies of one
/// shared mesh still batch, K materials do not.
pub fn bake_tint(mesh: &Mesh, hue_shift: f32, sat_shift: f32, value_shift: f32) -> Mesh {
    use bevy::mesh::VertexAttributeValues;
    let mut m = mesh.clone();
    if m.attribute(Mesh::ATTRIBUTE_COLOR).is_none() {
        let n = m.count_vertices();
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; n]);
    }
    if let Some(VertexAttributeValues::Float32x4(colors)) = m.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        for c in colors.iter_mut() {
            let mut h = Hsva::from(Srgba::from(LinearRgba::new(c[0], c[1], c[2], c[3])));
            h.hue = (h.hue + hue_shift).rem_euclid(360.0);
            h.saturation = (h.saturation * sat_shift).clamp(0.0, 1.0);
            h.value = (h.value * value_shift).clamp(0.0, 1.0);
            let out = LinearRgba::from(Srgba::from(h));
            *c = [out.red, out.green, out.blue, c[3]];
        }
    }
    m
}

fn srgb(hex: u32) -> [f32; 4] {
    let c = Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8).to_linear();
    [c.red, c.green, c.blue, 1.0]
}

struct Pal {
    skin: [f32; 4],
    metal: [f32; 4],
    steel: [f32; 4],
    iron: [f32; 4],
    wood: [f32; 4],
    wood_dark: [f32; 4],
    leather: [f32; 4],
    rope: [f32; 4],
    gold: [f32; 4],
    white_cloth: [f32; 4],
    green_sash: [f32; 4],
    hide_bay: [f32; 4],
    hide_dark: [f32; 4],
    hide_grey: [f32; 4],
    stone: [f32; 4],
    flame: [f32; 4],
}

fn pal() -> Pal {
    Pal {
        skin: srgb(0xd9a878),
        metal: srgb(0x9aa0a6),
        steel: srgb(0xc4c9cf),
        iron: srgb(0x4a4d52),
        wood: srgb(0x6b4a2b),
        wood_dark: srgb(0x4a3522),
        leather: srgb(0x7a5230),
        rope: srgb(0xb9a06a),
        gold: srgb(0xd6b24a),
        white_cloth: srgb(0xf2efe6),
        green_sash: srgb(0x2f7d4f),
        hide_bay: srgb(0x6a4a2a),
        hide_dark: srgb(0x33251a),
        hide_grey: srgb(0x5a4632),
        stone: srgb(0x7a7a7a),
        flame: srgb(0xf07a1e),
    }
}

fn part(prim: Mesh, color: [f32; 4], tf: Transform) -> Mesh {
    let mut m = prim.transformed_by(tf);
    let n = m.count_vertices();
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![color; n]);
    m
}

fn merge(parts: Vec<Mesh>) -> Mesh {
    let mut it = parts.into_iter();
    let mut base = it.next().expect("at least one part");
    for p in it {
        let _ = base.merge(&p);
    }
    base
}

fn xyz(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

fn at(x: f32, y: f32, z: f32, q: Quat) -> Transform {
    Transform::from_xyz(x, y, z).with_rotation(q)
}

fn boxm(w: f32, h: f32, d: f32) -> Mesh {
    Mesh::from(Cuboid::new(w, h, d))
}

/// THREE CylinderGeometry(rTop, rBottom, h, seg): tapered → conical frustum.
fn cyl(r_top: f32, r_bot: f32, h: f32, seg: u32) -> Mesh {
    if (r_top - r_bot).abs() < 1e-5 {
        Cylinder::new(r_top, h).mesh().resolution(seg).build()
    } else {
        ConicalFrustum { radius_top: r_top, radius_bottom: r_bot, height: h }
            .mesh()
            .resolution(seg)
            .build()
    }
}

fn cone(r: f32, h: f32, seg: u32) -> Mesh {
    Cone { radius: r, height: h }.mesh().resolution(seg).build()
}

fn sphere(r: f32, sectors: u32, stacks: u32) -> Mesh {
    Sphere::new(r).mesh().uv(sectors, stacks)
}

/// Bevy torus lies in the XZ plane (axis Y); THREE's lies in XY (axis Z).
fn torus(major: f32, minor: f32, minor_res: usize, major_res: usize, arc: f32) -> Mesh {
    Torus { minor_radius: minor, major_radius: major }
        .mesh()
        .minor_resolution(minor_res)
        .major_resolution(major_res)
        .angle_range(0.0..=arc)
        .build()
}

/// Rotation that maps a bevy torus into THREE's XY-plane orientation, with the
/// THREE rotation `q` applied on top.
fn three_torus_rot(q: Quat) -> Quat {
    q * Quat::from_rotation_x(FRAC_PI_2)
}

fn is_mounted(k: UnitKind) -> bool {
    matches!(k, UnitKind::Knight | UnitKind::HorseArcher | UnitKind::Mamluk)
}

type Spans = Vec<(RigGroup, std::ops::Range<usize>)>;

/// Rider base height (fraction of unit height). Mounted rider geometry is
/// authored from this base exactly like before, then shrunk by `RIDER_SCALE`
/// about (0, base, 0) — the scaled torso bottom lands on the horse's back
/// (~0.89h), so horse and rider read proportional.
pub const SADDLE_Y: f32 = 0.55;
pub const RIDER_SCALE: f32 = 0.8;

/// A four-legged horse centred on origin, forward = +Z — full horse-sized
/// (back at ~0.9h), not the old pony under a giant rider.
fn push_horse(parts: &mut Vec<Mesh>, spans: &mut Spans, r: f32, h: f32, hide: [f32; 4], p: &Pal) {
    // Rounded barrel + chest + rump.
    parts.push(part(
        sphere(1.0, 10, 8),
        hide,
        Transform::from_xyz(0.0, h * 0.62, 0.0)
            .with_scale(Vec3::new(r * 0.55, h * 0.27, h * 0.62)),
    ));
    parts.push(part(
        sphere(1.0, 9, 7),
        hide,
        Transform::from_xyz(0.0, h * 0.64, h * 0.5)
            .with_scale(Vec3::new(r * 0.48, h * 0.24, h * 0.26)),
    ));
    parts.push(part(
        sphere(1.0, 9, 7),
        hide,
        Transform::from_xyz(0.0, h * 0.65, -h * 0.5)
            .with_scale(Vec3::new(r * 0.5, h * 0.26, h * 0.26)),
    ));
    // Neck + head + muzzle.
    parts.push(part(
        boxm(r * 0.42, h * 0.5, r * 0.45),
        hide,
        at(0.0, h * 0.92, h * 0.58, Quat::from_rotation_x(-0.55)),
    ));
    parts.push(part(
        boxm(r * 0.36, r * 0.42, h * 0.42),
        hide,
        at(0.0, h * 1.12, h * 0.8, Quat::from_rotation_x(0.2)),
    ));
    parts.push(part(boxm(r * 0.28, r * 0.3, h * 0.2), hide, xyz(0.0, h * 1.04, h * 0.98)));
    // Ears.
    for sx in [-1.0f32, 1.0] {
        parts.push(part(cone(r * 0.08, r * 0.18, 4), hide, xyz(sx * r * 0.12, h * 1.28, h * 0.7)));
    }
    // Mane.
    parts.push(part(
        boxm(r * 0.12, h * 0.5, r * 0.12),
        p.hide_dark,
        at(0.0, h * 1.0, h * 0.54, Quat::from_rotation_x(-0.55)),
    ));
    // Tail.
    parts.push(part(
        cone(r * 0.12, h * 0.45, 5),
        p.hide_dark,
        at(0.0, h * 0.6, -h * 0.76, Quat::from_rotation_x(0.7)),
    ));
    // Legs + hooves, slightly splayed for a planted stance. Each leg is its
    // own rig part (wheel-group slots reused) so it swings at its OWN hip —
    // a shared center pivot made the legs sweep in huge sawhorse arcs.
    for sx in [-1.0f32, 1.0] {
        for sz in [-1.0f32, 1.0] {
            let s = parts.len();
            parts.push(part(
                cyl(r * 0.11, r * 0.09, h * 0.5, 5),
                hide,
                xyz(sx * r * 0.3, h * 0.25, sz * h * 0.42),
            ));
            parts.push(part(
                boxm(r * 0.16, r * 0.1, r * 0.2),
                p.iron,
                xyz(sx * r * 0.3, h * 0.04, sz * h * 0.42),
            ));
            spans.push((wheel_group(sx, sz), s..parts.len()));
        }
    }
}

/// A small saddle blanket in the team colour, draped over the horse's back.
fn push_caparison(parts: &mut Vec<Mesh>, r: f32, h: f32) {
    parts.push(part(boxm(r * 1.1, h * 0.06, h * 0.7), TINT, xyz(0.0, h * 0.88, -h * 0.02)));
    for sx in [-1.0f32, 1.0] {
        parts.push(part(boxm(0.04, h * 0.26, h * 0.6), TINT, xyz(sx * r * 0.56, h * 0.74, -h * 0.02)));
    }
}

/// Full-detail unit model as animatable rig parts: every mesh span tagged
/// with a `RigGroup`, untagged spans merged into `Body`. Team parts stay
/// vertex-colored white for `bake_team`.
pub fn unit_rig(kind: UnitKind) -> Vec<RigPart> {
    if is_mounted(kind) { return mounted_rig(kind); }
    let (parts, spans) = build_parts(kind);
    let d = unit_def(kind);
    let h = d.height.to_num::<f32>();
    let r = d.radius.to_num::<f32>();
    let base_y = if is_mounted(kind) { h * SADDLE_Y } else { 0.0 };

    // group index per part (default Body)
    let mut group_of = vec![RigGroup::Body; parts.len()];
    for (g, range) in &spans {
        for i in range.clone() {
            group_of[i] = *g;
        }
    }
    // joint pivots per group
    let pivot_of = |g: RigGroup| -> Vec3 {
        match (kind, g) {
            (_, RigGroup::Body) => Vec3::ZERO,
            (UnitKind::Ram, RigGroup::ArmR) => Vec3::new(0.0, h * 0.78, 0.0),
            (UnitKind::Mangonel, RigGroup::ArmR) => Vec3::new(0.0, h * 0.95, 0.0),
            (UnitKind::Ram, w) if w.is_wheel() => wheel_pivot(w, h * 0.45, r * 0.42, h * 0.32),
            (UnitKind::Mangonel, w) if w.is_wheel() => wheel_pivot(w, h * 0.42, r * 0.4, h * 0.42),
            // mounted: wheel slots are the four horse legs, hip per leg
            (k, w) if is_mounted(k) && w.is_wheel() => wheel_pivot(w, r * 0.3, h * 0.5, h * 0.42),
            (_, RigGroup::LegL) => Vec3::new(-r * 0.32, h * 0.46, 0.0),
            (_, RigGroup::LegR) => Vec3::new(r * 0.32, h * 0.46, 0.0),
            // mounted rider arms are shrunk about the saddle — shoulder pivot
            // moves with them
            (k, RigGroup::ArmL) if is_mounted(k) => {
                Vec3::new(-r * 0.72 * RIDER_SCALE, base_y + h * 0.92 * RIDER_SCALE, 0.0)
            }
            (k, RigGroup::ArmR) if is_mounted(k) => {
                Vec3::new(r * 0.72 * RIDER_SCALE, base_y + h * 0.92 * RIDER_SCALE, 0.0)
            }
            (k, RigGroup::ArmL) if articulated(k) => Vec3::new(-r * 0.62, h * 0.85, 0.0),
            (k, RigGroup::ArmR) if articulated(k) => Vec3::new(r * 0.62, h * 0.85, 0.0),
            (_, RigGroup::ForearmL) => Vec3::new(-r * 0.62, h * 0.68, 0.0),
            (_, RigGroup::ForearmR) => Vec3::new(r * 0.62, h * 0.68, 0.0),
            (_, RigGroup::WeaponL) => Vec3::new(-r * 0.62, h * 0.51, 0.0),
            (_, RigGroup::WeaponR) => Vec3::new(r * 0.62, h * 0.51, 0.0),
            (_, RigGroup::StringTop) => Vec3::new(-r * 0.62, h * 0.85, -h * 0.072),
            (_, RigGroup::StringBottom) => Vec3::new(-r * 0.62, h * 0.17, -h * 0.072),
            (_, RigGroup::ArmL) => Vec3::new(-r * 0.72, base_y + h * 0.92, 0.0),
            (_, RigGroup::ArmR) => Vec3::new(r * 0.72, base_y + h * 0.92, 0.0),
            _ => Vec3::ZERO,
        }
    };

    // merge per group, rebasing vertices onto the group pivot
    let mut by_group: Vec<(RigGroup, Vec<Mesh>)> = Vec::new();
    for (i, m) in parts.into_iter().enumerate() {
        let g = group_of[i];
        match by_group.iter_mut().find(|(gg, _)| *gg == g) {
            Some((_, v)) => v.push(m),
            None => by_group.push((g, vec![m])),
        }
    }
    let mut out: Vec<RigPart> = by_group
        .into_iter()
        .map(|(g, v)| {
            let pivot = pivot_of(g);
            let mesh = merge(v).transformed_by(Transform::from_translation(-pivot));
            RigPart { group: g, pivot, mesh, launch: None }
        })
        .collect();
    // The ram is authored head-out-the-+X; every unit faces +Z when moving,
    // so yaw the whole rig (meshes are pivot-relative: rotating verts AND
    // pivots by the same quat preserves the assembly).
    if kind == UnitKind::Ram {
        let rot = Quat::from_rotation_y(-FRAC_PI_2);
        out = out
            .into_iter()
            .map(|p| RigPart {
                group: p.group,
                pivot: rot * p.pivot,
                mesh: p.mesh.transformed_by(Transform::from_rotation(rot)),
                launch: p.launch.map(|launch|launch.rotated(rot)),
            })
            .collect();
    }
    out
}

fn mounted_rig(kind: UnitKind) -> Vec<RigPart> {
    use RigGroup as G;
    let h=unit_def(kind).height.to_num::<f32>();
    let template=match kind { UnitKind::HorseArcher=>UnitKind::Archer,UnitKind::Mamluk=>UnitKind::Sergeant,_=>UnitKind::Spearman };
    let source=unit_def(template);
    let human=h*0.8;
    let scale=Vec3::new(human*0.3/source.radius.to_num::<f32>(),human/source.height.to_num::<f32>(),human/source.height.to_num::<f32>());
    let offset=Vec3::Y*(h*0.88-human*0.46);
    let mut result=Vec::new();
    for rig in unit_rig(template) {
        if matches!(rig.group,G::LegL|G::LegR) {continue;}
        let mut mesh=rig.mesh.transformed_by(Transform::from_scale(scale));
        let (group,pivot)=if rig.group==G::Body {
            let pivot=Vec3::Y*h*0.88;
            mesh=mesh.transformed_by(Transform::from_translation(offset-pivot));
            (G::RiderBody,pivot)
        } else {(rig.group,rig.pivot*scale+offset)};
        if kind==UnitKind::Knight&&group==G::WeaponR {
            mesh=mesh.transformed_by(Transform::from_scale(Vec3::new(1.0,1.55,1.0)));
        }
        result.push(RigPart {group,pivot,mesh,launch:rig.launch.map(|launch|launch.scaled(scale))});
    }
    let p=pal();
    let hide=srgb(0x70513a);
    let mut add=|group,pivot,parts:Vec<Mesh>| {
        result.push(RigPart {group,pivot,mesh:merge(parts).transformed_by(Transform::from_translation(-pivot)),launch:None});
    };
    let bone=|a:Vec3,b:Vec3,r:f32,color| {
        let d=b-a;
        part(cyl(r,r*0.8,d.length(),10),color,Transform::from_translation((a+b)*0.5)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y,d.normalize())))
    };
    add(G::Body,Vec3::ZERO,vec![part(sphere(h*0.17,16,10),hide,
        Transform::from_xyz(0.0,h*0.65,0.0).with_scale(Vec3::new(0.95,1.1,2.3))),
        part(boxm(h*0.3,h*0.05,h*0.35),p.leather,xyz(0.0,h*0.865,0.0))]);
    let neck=Vec3::new(0.0,h*0.733,h*0.29);
    let head=Vec3::new(0.0,h*1.052,h*0.48);
    add(G::HorseNeck,neck,vec![bone(neck,head,h*0.08,hide)]);
    add(G::HorseHead,head,vec![part(sphere(h*0.065,14,8),hide,
        Transform::from_xyz(0.0,h*1.005,h*0.57).with_scale(Vec3::new(0.9,0.9,2.7))),
        part(cone(h*0.016,h*0.11,8),hide,xyz(-h*0.035,h*1.14,h*0.45)),
        part(cone(h*0.016,h*0.11,8),hide,xyz(h*0.035,h*1.14,h*0.45))]);
    let tail=Vec3::new(0.0,h*0.727,-h*0.383);
    add(G::HorseTail,tail,vec![bone(tail,Vec3::new(h*0.025,h*0.285,-h*0.48),h*0.03,p.hide_dark)]);
    for (leg,(upper,lower)) in [(G::HorseUpperFL,G::HorseLowerFL),(G::HorseUpperFR,G::HorseLowerFR),
        (G::HorseUpperBL,G::HorseLowerBL),(G::HorseUpperBR,G::HorseLowerBR)].into_iter().enumerate() {
        let side=if leg%2==0 {-1.0}else{1.0};let front=leg<2;
        let hip=Vec3::new(side*0.107,if front{0.68}else{0.66},if front{0.242}else{-0.284})*h;
        let knee=Vec3::new(side*0.118,if front{0.355}else{0.295},if front{0.245}else{-0.37})*h;
        let foot=Vec3::new(side*0.122,0.026,if front{0.267}else{-0.284})*h;
        add(upper,hip,vec![bone(hip,knee,h*0.036,hide)]);
        add(lower,knee,vec![bone(knee,foot,h*0.021,hide),part(boxm(h*0.052,h*0.05,h*0.078),p.hide_dark,
            xyz(foot.x,h*0.03,foot.z+h*0.014))]);
    }
    for (side,group) in [(-1.0,G::LegL),(1.0,G::LegR)] {
        let hip=Vec3::new(side*0.063,0.88,0.0)*h;
        let knee=Vec3::new(side*0.215,0.663,0.133)*h;
        let ankle=Vec3::new(side*0.227,0.458,0.051)*h;
        add(group,hip,vec![bone(hip,knee,h*0.035,p.leather),bone(knee,ankle,h*0.03,p.leather),
            part(boxm(h*0.07,h*0.055,h*0.12),p.leather,xyz(side*h*0.235,h*0.437,h*0.095))]);
    }
    result
}

fn wheel_pivot(w: RigGroup, dx: f32, y: f32, dz: f32) -> Vec3 {
    let (sx, sz) = match w {
        RigGroup::WheelFL => (-1.0, 1.0),
        RigGroup::WheelFR => (1.0, 1.0),
        RigGroup::WheelBL => (-1.0, -1.0),
        _ => (1.0, -1.0),
    };
    Vec3::new(sx * dx, y, sz * dz)
}

fn wheel_group(sx: f32, sz: f32) -> RigGroup {
    match (sx > 0.0, sz > 0.0) {
        (false, true) => RigGroup::WheelFL,
        (true, true) => RigGroup::WheelFR,
        (false, false) => RigGroup::WheelBL,
        (true, false) => RigGroup::WheelBR,
    }
}

fn articulated(kind: UnitKind) -> bool {
    matches!(kind, UnitKind::Spearman | UnitKind::Archer | UnitKind::Crossbowman
        | UnitKind::Sergeant | UnitKind::Imam | UnitKind::Chaplain | UnitKind::Naffatun)
}

fn articulated_parts(kind: UnitKind) -> (Vec<Mesh>, Spans) {
    use RigGroup as G;
    let def = unit_def(kind);
    let (h, r) = (def.height.to_num::<f32>(), def.radius.to_num::<f32>());
    let p = pal();
    let mut parts = Vec::new();
    let mut spans = Vec::new();
    let cloth = srgb(if matches!(kind, UnitKind::Imam | UnitKind::Chaplain) { 0xb8aa89 } else { 0xa1a18b });
    let mut push = |group, mesh| {
        let index = parts.len();
        parts.push(mesh);
        spans.push((group, index..index + 1));
    };
    push(G::Body, part(cyl(h * 0.145, h * 0.16, h * 0.43, 16), cloth, xyz(0.0, h * 0.62, 0.0)));
    push(G::Body, part(sphere(h * 0.058, 16, 8), p.skin,
        Transform::from_xyz(0.0, h * 0.975, h * 0.009).with_scale(Vec3::new(0.82, 1.12, 0.94))));
    push(G::Body, part(cyl(h * 0.028, h * 0.033, h * 0.09, 12), p.skin, xyz(0.0, h * 0.885, 0.0)));
    push(G::Body, part(cone(h * 0.066, h * 0.09, 16), p.metal, xyz(0.0, h * 1.045, 0.0)));
    for (side, leg, arm, forearm, weapon) in [(-1.0,G::LegL,G::ArmL,G::ForearmL,G::WeaponL),
        (1.0,G::LegR,G::ArmR,G::ForearmR,G::WeaponR)] {
        let (lx, ax) = (side * r * 0.32, side * r * 0.62);
        push(leg, part(cyl(h * 0.047, h * 0.035, h * 0.39, 12), cloth, xyz(lx, h * 0.27, 0.0)));
        push(leg, part(boxm(h * 0.075, h * 0.06, h * 0.13), p.leather, xyz(lx, h * 0.035, h * 0.022)));
        push(arm, part(cyl(h * 0.038, h * 0.035, h * 0.18, 12), cloth, xyz(ax, h * 0.765, 0.0)));
        push(arm, part(cyl(h * 0.04, h * 0.04, h * 0.018, 12), TINT, xyz(ax, h * 0.75, 0.0)));
        push(forearm, part(cyl(h * 0.036, h * 0.026, h * 0.12, 12), cloth, xyz(ax, h * 0.62, 0.0)));
        push(forearm, part(sphere(h * 0.025, 10, 6), p.skin, xyz(ax, h * 0.51, 0.0)));
        if side > 0.0 {
            match kind {
                UnitKind::Spearman => {
                    push(weapon, part(cyl(h * 0.013,h * 0.013,h * 1.35,8),p.wood,xyz(ax,h * 0.74,0.0)));
                    push(weapon, part(cone(h * 0.027,h * 0.18,8),p.steel,xyz(ax,h * 1.52,0.0)));
                }
                UnitKind::Sergeant => {
                    push(weapon, part(boxm(h * 0.04,h * 0.45,h * 0.013),p.steel,xyz(ax,h * 0.77,0.0)));
                    push(weapon, part(boxm(h * 0.15,h * 0.02,h * 0.025),p.iron,xyz(ax,h * 0.56,0.0)));
                }
                UnitKind::Imam | UnitKind::Chaplain => {
                    push(weapon, part(cyl(h * 0.012,h * 0.012,h * 0.96,8),p.wood,xyz(ax,h * 0.62,0.0)));
                }
                UnitKind::Naffatun => push(weapon,part(sphere(h * 0.05,12,8),srgb(0xa07955),xyz(ax,h * 0.51,0.0))),
                _ => {}
            }
        } else {
            match kind {
                UnitKind::Spearman | UnitKind::Sergeant => push(weapon,
                    part(cyl(h * 0.19,h * 0.19,h * 0.025,20),p.leather,
                        at(ax-h * 0.03,h * 0.605,0.0,Quat::from_rotation_z(FRAC_PI_2)))),
                UnitKind::Archer => {
                    for i in 0..8 {
                        let a = -1.0 + i as f32 * 0.25;
                        let b = a + 0.25;
                        let first = Vec3::new(ax,h * (0.51 + a * 0.34),-h * 0.072 * a * a);
                        let last = Vec3::new(ax,h * (0.51 + b * 0.34),-h * 0.072 * b * b);
                        let delta = last-first;
                        push(weapon,part(cyl(h * 0.008,h * 0.008,delta.length(),6),p.wood,
                            Transform::from_translation((first+last)*0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y,delta.normalize()))));
                    }
                    for (group, middle) in [(G::StringTop,0.68),(G::StringBottom,0.34)] {
                        push(group,part(cyl(h * 0.0015,h * 0.0015,h * 0.34,5),p.rope,xyz(ax,h * middle,-h * 0.072)));
                    }
                }
                UnitKind::Crossbowman => {
                    push(weapon,part(boxm(h * 0.045,h * 0.041,h * 0.40),p.wood,xyz(ax,h * 0.52,h * 0.10)));
                    push(weapon,part(boxm(h * 0.45,h * 0.02,h * 0.03),p.wood_dark,xyz(ax,h * 0.54,h * 0.22)));
                }
                UnitKind::Imam | UnitKind::Chaplain => push(weapon,
                    part(boxm(h * 0.11,h * 0.15,h * 0.05),p.leather,xyz(ax,h * 0.55,h * 0.02))),
                _ => {}
            }
        }
    }
    (parts, spans)
}

fn build_parts(kind: UnitKind) -> (Vec<Mesh>, Spans) {
    if articulated(kind) {
        return articulated_parts(kind);
    }
    let d = unit_def(kind);
    let h = d.height.to_num::<f32>();
    let r = d.radius.to_num::<f32>();
    let p = pal();
    let mut parts: Vec<Mesh> = Vec::new();
    let mut spans: Spans = Vec::new();

    let mounted = is_mounted(kind);
    let siege = matches!(kind, UnitKind::Ram | UnitKind::Mangonel);
    let hull = unit_def(kind).afloat();

    // ---- Infantry / rider body (skipped for siege engines and hulls) ----
    if !siege && !hull {
        let base_y = if mounted { h * SADDLE_Y } else { 0.0 };

        if mounted {
            // Horse + drape first, full-size; the rider that follows is
            // shrunk about the saddle so the pair reads proportional.
            match kind {
                UnitKind::Knight => {
                    push_horse(&mut parts, &mut spans, r, h, p.hide_grey, &p);
                    push_caparison(&mut parts, r, h);
                }
                UnitKind::HorseArcher => {
                    push_horse(&mut parts, &mut spans, r, h, p.hide_bay, &p);
                    // light saddle blanket instead of a full caparison
                    parts.push(part(boxm(r * 0.95, h * 0.05, h * 0.55), TINT, xyz(0.0, h * 0.88, 0.0)));
                }
                _ => {
                    push_horse(&mut parts, &mut spans, r, h, p.hide_dark, &p);
                    push_caparison(&mut parts, r, h);
                }
            }
            // Splayed riding legs hugging the flanks (kept rider-unscaled so
            // they stay on the horse).
            for sx in [-1.0f32, 1.0] {
                parts.push(part(
                    boxm(r * 0.28, h * 0.34, r * 0.32),
                    TINT,
                    at(sx * r * 0.58, base_y + h * 0.12, 0.05, Quat::from_rotation_z(sx * 0.45)),
                ));
                parts.push(part(
                    cyl(r * 0.12, r * 0.1, h * 0.32, 5),
                    p.leather,
                    xyz(sx * r * 0.62, base_y - h * 0.12, 0.0),
                ));
            }
        } else {
            for sx in [-1.0f32, 1.0] {
                let s = parts.len();
                parts.push(part(
                    cyl(r * 0.24, r * 0.2, h * 0.46, 6),
                    p.leather,
                    xyz(sx * r * 0.32, h * 0.23, 0.0),
                ));
                // Boots.
                parts.push(part(
                    boxm(r * 0.28, r * 0.18, r * 0.42),
                    p.wood_dark,
                    xyz(sx * r * 0.32, h * 0.04, r * 0.08),
                ));
                spans.push((if sx < 0.0 { RigGroup::LegL } else { RigGroup::LegR }, s..parts.len()));
            }
        }

        let rider_start = parts.len();

        // Torso: tapered tunic, plus belt.
        parts.push(part(cyl(r * 0.7, r * 0.92, h * 0.6, 8), TINT, xyz(0.0, base_y + h * 0.72, 0.0)));
        parts.push(part(
            cyl(r * 0.74, r * 0.74, h * 0.07, 8),
            p.leather,
            xyz(0.0, base_y + h * 0.46, 0.0),
        ));

        // Shoulders + forward-set arms (omitted for the cloaked Imam).
        if kind != UnitKind::Imam {
            for sx in [-1.0f32, 1.0] {
                let s = parts.len();
                parts.push(part(sphere(r * 0.26, 6, 5), TINT, xyz(sx * r * 0.72, base_y + h * 0.92, 0.0)));
                parts.push(part(
                    cyl(r * 0.16, r * 0.18, h * 0.42, 5),
                    TINT,
                    at(sx * r * 0.78, base_y + h * 0.7, r * 0.08, Quat::from_rotation_x(-0.25)),
                ));
                spans.push((if sx < 0.0 { RigGroup::ArmL } else { RigGroup::ArmR }, s..parts.len()));
            }
        }

        // Head + neck.
        parts.push(part(cyl(r * 0.26, r * 0.3, h * 0.1, 6), p.skin, xyz(0.0, base_y + h * 1.0, 0.0)));
        parts.push(part(
            sphere(r * 0.62, 9, 7),
            p.skin,
            Transform {
                translation: Vec3::new(0.0, base_y + h * 1.12, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::new(0.9, 1.05, 0.95),
            },
        ));

        // ---- Per-unit kit ----
        match kind {
            UnitKind::Peasant => {
                // Wide-brimmed straw hat + jerkin band + hoe held across the body.
                parts.push(part(cone(r * 0.85, r * 0.45, 8), p.rope, xyz(0.0, base_y + h * 1.26, 0.0)));
                parts.push(part(
                    cyl(r * 0.85, r * 0.85, 0.03, 8),
                    p.rope,
                    xyz(0.0, base_y + h * 1.18, 0.0),
                ));
                parts.push(part(
                    cyl(r * 0.72, r * 0.72, h * 0.18, 8),
                    p.leather,
                    xyz(0.0, base_y + h * 0.86, 0.0),
                ));
                let s = parts.len();
                parts.push(part(
                    cyl(0.025, 0.025, h * 1.6, 5),
                    p.wood,
                    at(r * 0.85, base_y + h * 0.8, 0.0, Quat::from_rotation_z(0.12)),
                ));
                parts.push(part(
                    boxm(0.06, r * 0.5, 0.16),
                    p.iron,
                    at(r * 1.02, base_y + h * 1.5, 0.0, Quat::from_rotation_z(0.9)),
                ));
                spans.push((RigGroup::ArmR, s..parts.len()));
            }
            UnitKind::Spearman => {
                // Conical nasal helm + round shield + long spear.
                parts.push(part(cone(r * 0.66, r * 0.7, 8), p.steel, xyz(0.0, base_y + h * 1.34, 0.0)));
                parts.push(part(sphere(0.04, 5, 4), p.steel, xyz(0.0, base_y + h * 1.56, 0.0)));
                parts.push(part(boxm(0.05, r * 0.3, 0.04), p.steel, xyz(0.0, base_y + h * 1.06, r * 0.55)));
                let s = parts.len();
                parts.push(part(
                    cyl(r * 0.7, r * 0.7, 0.07, 14),
                    TINT,
                    at(
                        -r * 1.0,
                        base_y + h * 0.74,
                        r * 0.12,
                        Quat::from_euler(EulerRot::XYZ, FRAC_PI_2, 0.0, 0.15),
                    ),
                ));
                parts.push(part(sphere(r * 0.16, 7, 5), p.steel, xyz(-r * 1.04, base_y + h * 0.74, r * 0.18)));
                spans.push((RigGroup::ArmL, s..parts.len()));
                let s = parts.len();
                parts.push(part(cyl(0.028, 0.032, h * 2.6, 5), p.wood, xyz(r * 0.92, base_y + h * 1.0, 0.0)));
                parts.push(part(cone(0.06, 0.28, 6), p.steel, xyz(r * 0.92, base_y + h * 2.3, 0.0)));
                parts.push(part(boxm(0.02, 0.1, 0.12), p.steel, xyz(r * 0.92, base_y + h * 2.1, 0.0)));
                spans.push((RigGroup::ArmR, s..parts.len()));
            }
            UnitKind::Archer => {
                // Pointed hood (team colour), shouldered bow and a back quiver.
                parts.push(part(cone(r * 0.72, r * 0.85, 7), TINT, xyz(0.0, base_y + h * 1.28, -r * 0.04)));
                // Cowl drape onto the shoulders (TS hemisphere -> full sphere; the
                // lower half hides inside the tunic torso).
                parts.push(part(sphere(r * 0.6, 8, 6), TINT, xyz(0.0, base_y + h * 1.02, -r * 0.06)));
                let s = parts.len();
                parts.push(part(
                    torus(r * 0.95, 0.035, 5, 12, PI * 1.25),
                    p.wood,
                    at(
                        -r * 1.0,
                        base_y + h * 0.85,
                        r * 0.05,
                        three_torus_rot(Quat::from_rotation_z(FRAC_PI_2 - 0.65)),
                    ),
                ));
                parts.push(part(cyl(0.006, 0.006, r * 1.7, 3), p.rope, xyz(-r * 0.86, base_y + h * 0.85, r * 0.05)));
                spans.push((RigGroup::ArmL, s..parts.len()));
                parts.push(part(
                    cyl(r * 0.2, r * 0.24, h * 0.55, 6),
                    p.leather,
                    at(r * 0.5, base_y + h * 0.95, -r * 0.4, Quat::from_rotation_x(0.3)),
                ));
                for dx in [-0.06f32, 0.0, 0.06] {
                    parts.push(part(
                        cyl(0.012, 0.012, h * 0.4, 4),
                        p.wood,
                        xyz(r * 0.5 + dx, base_y + h * 1.32, -r * 0.5),
                    ));
                    parts.push(part(cone(0.04, 0.08, 4), TINT, xyz(r * 0.5 + dx, base_y + h * 1.5, -r * 0.5)));
                }
            }
            UnitKind::Knight => {
                // Heavy mounted lancer: great helm, mail drape, kite shield, lance.
                // Surcoat skirt over the saddle.
                parts.push(part(cone(r * 0.85, h * 0.45, 8), TINT, xyz(0.0, base_y + h * 0.42, 0.0)));
                // Great helm + dome (TS hemisphere -> full sphere) + visor slit.
                parts.push(part(cyl(r * 0.5, r * 0.52, h * 0.42, 8), p.steel, xyz(0.0, base_y + h * 1.18, 0.0)));
                parts.push(part(sphere(r * 0.5, 8, 5), p.steel, xyz(0.0, base_y + h * 1.38, 0.0)));
                parts.push(part(boxm(r * 0.6, 0.04, 0.04), p.iron, xyz(0.0, base_y + h * 1.2, r * 0.5)));
                // Crest in team colour.
                parts.push(part(boxm(0.04, r * 0.4, r * 0.45), TINT, xyz(0.0, base_y + h * 1.6, 0.0)));
                // Mail drape over the shoulders.
                parts.push(part(
                    cyl(r * 0.82, r * 0.86, h * 0.16, 8),
                    p.metal,
                    xyz(0.0, base_y + h * 0.9, 0.0),
                ));
                // Kite shield: 3-sided cone squashed flat, point down.
                let s = parts.len();
                parts.push(part(
                    cone(r * 0.5, h * 0.85, 3),
                    TINT,
                    Transform {
                        translation: Vec3::new(-r * 0.95, base_y + h * 0.6, r * 0.2),
                        rotation: Quat::from_euler(EulerRot::XYZ, PI, 0.2, 0.0),
                        scale: Vec3::new(1.0, 1.0, 0.18),
                    },
                ));
                spans.push((RigGroup::ArmL, s..parts.len()));
                // Couched lance angled forward (+Z), tip + pennon.
                let s = parts.len();
                parts.push(part(
                    cyl(0.03, 0.045, h * 2.9, 6),
                    p.wood,
                    at(r * 0.85, base_y + h * 0.78, h * 0.2, Quat::from_rotation_x(FRAC_PI_2 - 0.12)),
                ));
                parts.push(part(cone(0.07, 0.32, 6), p.steel, xyz(r * 0.85, base_y + h * 0.95, h * 1.65)));
                parts.push(part(boxm(0.02, r * 0.5, r * 0.7), TINT, xyz(r * 0.85, base_y + h * 1.05, h * 0.95)));
                spans.push((RigGroup::ArmR, s..parts.len()));
            }
            UnitKind::HorseArcher => {
                // Light steppe cavalry: turban, recurve bow, minimal armour.
                // Wrapped turban + team-colour band (horizontal ring around the head).
                parts.push(part(
                    sphere(r * 0.5, 8, 6),
                    p.white_cloth,
                    Transform {
                        translation: Vec3::new(0.0, base_y + h * 1.18, 0.0),
                        rotation: Quat::IDENTITY,
                        scale: Vec3::new(1.0, 0.78, 1.0),
                    },
                ));
                parts.push(part(torus(r * 0.5, r * 0.12, 5, 10, PI * 2.0), TINT, xyz(0.0, base_y + h * 1.1, 0.0)));
                // Sash across the chest.
                parts.push(part(
                    boxm(r * 1.4, r * 0.22, 0.04),
                    TINT,
                    at(0.0, base_y + h * 0.75, r * 0.32, Quat::from_rotation_z(0.5)),
                ));
                // Recurve bow held out to the left.
                let s = parts.len();
                parts.push(part(
                    torus(r * 0.85, 0.03, 5, 14, PI * 1.15),
                    p.wood,
                    at(
                        -r * 1.0,
                        base_y + h * 0.92,
                        r * 0.1,
                        three_torus_rot(Quat::from_euler(EulerRot::XYZ, 0.0, 0.3, FRAC_PI_2 - 0.5)),
                    ),
                ));
                parts.push(part(cyl(0.005, 0.005, r * 1.5, 3), p.rope, xyz(-r * 0.88, base_y + h * 0.92, r * 0.1)));
                spans.push((RigGroup::ArmL, s..parts.len()));
                // Quiver at the hip.
                parts.push(part(
                    cyl(r * 0.16, r * 0.2, h * 0.4, 6),
                    p.leather,
                    at(r * 0.6, base_y + h * 0.5, -r * 0.2, Quat::from_rotation_x(0.25)),
                ));
            }
            UnitKind::Mamluk => {
                // Ornate elite cavalry: lamellar coat, plumed helm, raised sabre.
                parts.push(part(cyl(r * 0.78, r * 0.86, h * 0.5, 8), p.metal, xyz(0.0, base_y + h * 0.72, 0.0)));
                parts.push(part(boxm(r * 0.5, h * 0.3, 0.05), p.gold, xyz(0.0, base_y + h * 0.82, r * 0.42)));
                // Pointed helm + gold tip + mail aventail.
                parts.push(part(cone(r * 0.52, h * 0.5, 8), p.steel, xyz(0.0, base_y + h * 1.28, 0.0)));
                parts.push(part(sphere(0.045, 5, 4), p.gold, xyz(0.0, base_y + h * 1.55, 0.0)));
                parts.push(part(cyl(r * 0.46, r * 0.5, h * 0.14, 8), p.metal, xyz(0.0, base_y + h * 1.02, 0.0)));
                // Plume in team colour.
                parts.push(part(
                    cone(r * 0.12, h * 0.55, 5),
                    TINT,
                    at(0.0, base_y + h * 1.75, -r * 0.05, Quat::from_rotation_x(-0.3)),
                ));
                // Raised curved sabre in the right hand + gold hilt.
                let s = parts.len();
                parts.push(part(
                    torus(r * 0.55, 0.03, 5, 10, PI * 0.85),
                    p.steel,
                    at(
                        r * 1.0,
                        base_y + h * 1.2,
                        0.0,
                        three_torus_rot(Quat::from_euler(EulerRot::XYZ, 0.2, 0.0, -0.5)),
                    ),
                ));
                parts.push(part(boxm(0.05, r * 0.22, 0.05), p.gold, xyz(r * 0.95, base_y + h * 0.95, 0.0)));
                spans.push((RigGroup::ArmR, s..parts.len()));
                // Small round shield on the off side.
                let s = parts.len();
                parts.push(part(
                    cyl(r * 0.45, r * 0.45, 0.06, 12),
                    TINT,
                    at(-r * 0.95, base_y + h * 0.8, r * 0.1, Quat::from_rotation_x(FRAC_PI_2)),
                ));
                parts.push(part(sphere(r * 0.12, 6, 5), p.gold, xyz(-r * 0.99, base_y + h * 0.8, r * 0.14)));
                spans.push((RigGroup::ArmL, s..parts.len()));
            }
            UnitKind::Crossbowman => {
                // Kettle helm (TS hemisphere -> squashed sphere) + brim.
                parts.push(part(
                    sphere(r * 0.6, 8, 6),
                    p.steel,
                    Transform {
                        translation: Vec3::new(0.0, base_y + h * 1.18, 0.0),
                        rotation: Quat::IDENTITY,
                        scale: Vec3::new(1.0, 0.7, 1.0),
                    },
                ));
                parts.push(part(cyl(r * 0.75, r * 0.75, 0.05, 12), p.steel, xyz(0.0, base_y + h * 1.12, 0.0)));
                // Crossbow: stock + prod levelled forward, bolt loaded.
                let s = parts.len();
                parts.push(part(boxm(0.07, 0.08, h * 0.95), p.wood, xyz(-r * 0.7, base_y + h * 0.92, r * 0.3)));
                parts.push(part(
                    boxm(r * 1.5, 0.05, 0.07),
                    p.steel,
                    at(-r * 0.7, base_y + h * 0.92, r * 0.7, Quat::from_rotation_y(0.15)),
                ));
                parts.push(part(cyl(0.012, 0.012, h * 0.5, 4), p.iron, xyz(-r * 0.7, base_y + h * 0.94, r * 0.6)));
                spans.push((RigGroup::ArmL, s..parts.len()));
                // Pavise: tall body shield planted beside the soldier, rib + spike.
                parts.push(part(boxm(r * 1.1, h * 1.2, 0.08), TINT, xyz(r * 1.15, base_y + h * 0.35, r * 0.15)));
                parts.push(part(boxm(0.06, h * 1.1, 0.1), p.wood_dark, xyz(r * 1.15, base_y + h * 0.35, r * 0.2)));
                parts.push(part(cone(0.05, h * 0.2, 5), p.iron, xyz(r * 1.15, base_y - h * 0.32, r * 0.15)));
            }
            UnitKind::Imam => {
                // Robed support figure: flowing robe, white turban, prayer staff.
                parts.push(part(cone(r * 1.05, h * 1.15, 10), TINT, xyz(0.0, base_y + h * 0.5, 0.0)));
                parts.push(part(cone(r * 0.78, h * 0.7, 8), p.white_cloth, xyz(0.0, base_y + h * 0.78, r * 0.04)));
                // Wide green sash.
                parts.push(part(
                    cyl(r * 0.7, r * 0.78, h * 0.12, 10),
                    p.green_sash,
                    xyz(0.0, base_y + h * 0.74, 0.0),
                ));
                // Layered turban + wrap + team-colour tail.
                parts.push(part(
                    sphere(r * 0.6, 10, 8),
                    p.white_cloth,
                    Transform {
                        translation: Vec3::new(0.0, base_y + h * 1.18, 0.0),
                        rotation: Quat::IDENTITY,
                        scale: Vec3::new(1.0, 0.7, 1.0),
                    },
                ));
                parts.push(part(
                    torus(r * 0.58, r * 0.14, 6, 10, PI * 2.0),
                    p.white_cloth,
                    xyz(0.0, base_y + h * 1.1, 0.0),
                ));
                parts.push(part(boxm(0.04, h * 0.3, r * 0.3), TINT, xyz(0.0, base_y + h * 1.0, -r * 0.5)));
                // Tall staff with a gilded knob + ring.
                let s = parts.len();
                parts.push(part(cyl(0.022, 0.026, h * 1.7, 5), p.wood, xyz(r * 0.92, base_y + h * 0.78, 0.0)));
                parts.push(part(sphere(0.07, 8, 6), p.gold, xyz(r * 0.92, base_y + h * 1.65, 0.0)));
                parts.push(part(torus(0.06, 0.018, 5, 8, PI * 2.0), p.gold, xyz(r * 0.92, base_y + h * 1.55, 0.0)));
                spans.push((RigGroup::ArmR, s..parts.len()));
            }
            UnitKind::Sergeant => {
                // Professional mail foot: flat-topped great helm, aventail,
                // surcoat over the hauberk, heater shield and a set spear.
                parts.push(part(
                    cyl(r * 0.56, r * 0.56, h * 0.34, 8),
                    p.steel,
                    xyz(0.0, base_y + h * 1.18, 0.0),
                ));
                parts.push(part(
                    cyl(r * 0.6, r * 0.6, 0.04, 8),
                    p.iron,
                    xyz(0.0, base_y + h * 1.36, 0.0),
                ));
                parts.push(part(boxm(r * 0.7, 0.05, 0.05), p.iron, xyz(0.0, base_y + h * 1.2, r * 0.5)));
                parts.push(part(
                    cyl(r * 0.86, r * 0.9, h * 0.18, 8),
                    p.metal,
                    xyz(0.0, base_y + h * 0.94, 0.0),
                ));
                // surcoat: team colour front and back over the mail
                for sz in [-1.0f32, 1.0] {
                    parts.push(part(
                        boxm(r * 1.05, h * 0.5, 0.05),
                        TINT,
                        xyz(0.0, base_y + h * 0.66, sz * r * 0.5),
                    ));
                }
                // Heater shield: flat top, tapered to a point.
                let s = parts.len();
                parts.push(part(
                    boxm(r * 1.0, h * 0.46, 0.07),
                    TINT,
                    at(-r * 1.0, base_y + h * 0.82, r * 0.16, Quat::from_rotation_z(0.12)),
                ));
                parts.push(part(
                    cone(r * 0.5, h * 0.4, 3),
                    TINT,
                    Transform {
                        translation: Vec3::new(-r * 1.0, base_y + h * 0.4, r * 0.16),
                        rotation: Quat::from_euler(EulerRot::XYZ, PI, 0.0, 0.0),
                        scale: Vec3::new(1.0, 1.0, 0.2),
                    },
                ));
                parts.push(part(boxm(0.05, h * 0.42, 0.09), p.iron, xyz(-r * 1.0, base_y + h * 0.82, r * 0.2)));
                spans.push((RigGroup::ArmL, s..parts.len()));
                // Short, thick, broad-headed spear — a wall weapon, not a pike.
                let s = parts.len();
                parts.push(part(
                    cyl(0.036, 0.04, h * 1.9, 6),
                    p.wood_dark,
                    xyz(r * 0.9, base_y + h * 0.85, 0.0),
                ));
                parts.push(part(cone(0.085, 0.34, 6), p.steel, xyz(r * 0.9, base_y + h * 1.8, 0.0)));
                parts.push(part(boxm(0.03, 0.14, 0.16), p.steel, xyz(r * 0.9, base_y + h * 1.58, 0.0)));
                spans.push((RigGroup::ArmR, s..parts.len()));
            }
            UnitKind::Chaplain => {
                // Habit and hood, rope cincture, processional cross. Deliberately
                // NOT a smaller Imam: robe over turban, cross over staff.
                parts.push(part(cone(r * 1.0, h * 1.1, 10), TINT, xyz(0.0, base_y + h * 0.5, 0.0)));
                parts.push(part(
                    cyl(r * 0.6, r * 0.66, h * 0.1, 10),
                    p.rope,
                    xyz(0.0, base_y + h * 0.62, 0.0),
                ));
                parts.push(part(
                    sphere(r * 0.62, 9, 7),
                    p.white_cloth,
                    Transform {
                        translation: Vec3::new(0.0, base_y + h * 1.12, -r * 0.08),
                        rotation: Quat::IDENTITY,
                        scale: Vec3::new(1.0, 0.88, 1.05),
                    },
                ));
                // hood thrown back between the shoulders
                parts.push(part(
                    cone(r * 0.5, h * 0.42, 7),
                    p.white_cloth,
                    at(0.0, base_y + h * 0.98, -r * 0.52, Quat::from_rotation_x(-0.5)),
                ));
                // stole down the chest
                parts.push(part(
                    boxm(r * 0.26, h * 0.72, 0.04),
                    TINT,
                    xyz(0.0, base_y + h * 0.78, r * 0.5),
                ));
                let s = parts.len();
                parts.push(part(
                    cyl(0.024, 0.028, h * 1.5, 5),
                    p.wood,
                    xyz(r * 0.9, base_y + h * 0.74, 0.0),
                ));
                // The cross has to READ as a cross at gameplay zoom — a small
                // gilt nub is indistinguishable from the Imam's staff knob.
                parts.push(part(boxm(0.07, h * 0.5, 0.07), p.gold, xyz(r * 0.9, base_y + h * 1.66, 0.0)));
                parts.push(part(boxm(r * 1.5, 0.07, 0.07), p.gold, xyz(r * 0.9, base_y + h * 1.74, 0.0)));
                spans.push((RigGroup::ArmR, s..parts.len()));
            }
            UnitKind::Naffatun => {
                // Naft thrower: face wrap, quilted coat, a satchel of pots and a
                // lit one already in the hand.
                parts.push(part(
                    sphere(r * 0.56, 8, 6),
                    p.white_cloth,
                    Transform {
                        translation: Vec3::new(0.0, base_y + h * 1.16, 0.0),
                        rotation: Quat::IDENTITY,
                        scale: Vec3::new(1.0, 0.8, 1.0),
                    },
                ));
                // wrap band all the way round the head, not a patch on the face
                parts.push(part(
                    torus(r * 0.5, r * 0.13, 5, 10, PI * 2.0),
                    TINT,
                    xyz(0.0, base_y + h * 1.06, 0.0),
                ));
                parts.push(part(
                    cyl(r * 0.8, r * 0.88, h * 0.16, 8),
                    p.leather,
                    xyz(0.0, base_y + h * 0.6, 0.0),
                ));
                // satchel of pots slung at the off hip
                parts.push(part(
                    boxm(r * 0.5, r * 0.5, r * 0.36),
                    p.leather,
                    xyz(-r * 0.78, base_y + h * 0.45, -r * 0.2),
                ));
                for dx in [-0.05f32, 0.05] {
                    parts.push(part(
                        sphere(r * 0.15, 6, 5),
                        p.wood_dark,
                        xyz(-r * 0.78 + dx, base_y + h * 0.62, -r * 0.2),
                    ));
                }
                // Lit pot cocked to throw: held OUT and UP, or the body hides
                // the only thing that says what this unit is.
                let s = parts.len();
                parts.push(part(
                    sphere(r * 0.36, 8, 6),
                    p.wood_dark,
                    xyz(r * 1.0, base_y + h * 1.02, r * 0.36),
                ));
                parts.push(part(
                    torus(r * 0.34, 0.025, 4, 8, PI * 2.0),
                    p.rope,
                    xyz(r * 1.0, base_y + h * 1.08, r * 0.36),
                ));
                parts.push(part(
                    cone(r * 0.26, r * 0.8, 6),
                    p.flame,
                    xyz(r * 1.0, base_y + h * 1.36, r * 0.36),
                ));
                parts.push(part(
                    sphere(r * 0.14, 6, 5),
                    p.gold,
                    xyz(r * 1.0, base_y + h * 1.24, r * 0.36),
                ));
                spans.push((RigGroup::ArmR, s..parts.len()));
            }
            _ => {}
        }

        // Shrink the rider (body + kit, not horse/legs) about the saddle.
        if mounted {
            let c = Vec3::new(0.0, base_y, 0.0);
            let tf = Transform::from_translation(c * (1.0 - RIDER_SCALE))
                .with_scale(Vec3::splat(RIDER_SCALE));
            for m in parts[rider_start..].iter_mut() {
                *m = m.clone().transformed_by(tf);
            }
        }
    }

    // ---- Siege engines ----
    match kind {
        UnitKind::Ram => {
            // Timber-roofed wheeled battering ram with an iron-capped head.
            parts.push(part(boxm(h * 1.3, h * 0.12, h * 0.7), p.wood_dark, xyz(0.0, r * 0.5, 0.0)));
            // A-frame uprights supporting the roof.
            for sz in [-1.0f32, 1.0] {
                for sx in [-1.0f32, 1.0] {
                    parts.push(part(
                        cyl(r * 0.1, r * 0.12, h * 0.85, 5),
                        p.wood,
                        at(sx * h * 0.5, h * 0.9, sz * h * 0.28, Quat::from_rotation_z(-sx * 0.12)),
                    ));
                }
            }
            // Pitched plank roof in two slabs + ridge beam.
            for sz in [-1.0f32, 1.0] {
                parts.push(part(
                    boxm(h * 1.45, 0.1, h * 0.55),
                    p.wood,
                    at(0.0, h * 1.18, sz * h * 0.2, Quat::from_rotation_x(sz * 0.5)),
                ));
            }
            parts.push(part(boxm(h * 1.5, 0.08, 0.1), p.wood_dark, xyz(0.0, h * 1.32, 0.0)));
            // Team pennon on the ridge. The ram carried NO team colour at all,
            // so the engine at your gate and the one at theirs looked the same.
            parts.push(part(cyl(0.022, 0.022, h * 0.5, 4), p.wood, xyz(-h * 0.6, h * 1.55, 0.0)));
            parts.push(part(boxm(r * 0.7, r * 0.6, 0.02), TINT, xyz(-h * 0.6 + r * 0.4, h * 1.68, 0.0)));
            // The ram beam slung under the roof, with iron rings + sling ropes
            // — the whole swinging assembly is one ArmR rig group.
            let s = parts.len();
            parts.push(part(
                cyl(r * 0.28, r * 0.3, h * 1.5, 8),
                p.wood,
                at(0.0, h * 0.78, 0.0, Quat::from_rotation_z(FRAC_PI_2)),
            ));
            for sx in [-1.0f32, 1.0] {
                parts.push(part(
                    torus(r * 0.32, 0.03, 5, 10, PI * 2.0),
                    p.iron,
                    at(sx * h * 0.3, h * 0.78, 0.0, Quat::from_rotation_z(FRAC_PI_2)),
                ));
            }
            // Iron ram head pointing out the front (+X) + steel collar.
            parts.push(part(
                cone(r * 0.42, r * 0.8, 8),
                p.iron,
                at(h * 0.82, h * 0.78, 0.0, Quat::from_rotation_z(-FRAC_PI_2)),
            ));
            parts.push(part(
                cyl(r * 0.32, r * 0.32, r * 0.2, 8),
                p.steel,
                at(h * 0.7, h * 0.78, 0.0, Quat::from_rotation_z(FRAC_PI_2)),
            ));
            spans.push((RigGroup::ArmR, s..parts.len()));
            // Sling ropes stay with the frame.
            for sx in [-1.0f32, 1.0] {
                parts.push(part(cyl(0.02, 0.02, h * 0.36, 4), p.rope, xyz(sx * h * 0.3, h * 0.98, 0.0)));
            }
            // Four wheels with iron rims.
            for sx in [-1.0f32, 1.0] {
                for sz in [-1.0f32, 1.0] {
                    let s = parts.len();
                    parts.push(part(
                        cyl(r * 0.42, r * 0.42, 0.12, 10),
                        p.wood,
                        at(sx * h * 0.45, r * 0.42, sz * h * 0.32, Quat::from_rotation_x(FRAC_PI_2)),
                    ));
                    parts.push(part(
                        torus(r * 0.42, 0.03, 5, 10, PI * 2.0),
                        p.iron,
                        at(sx * h * 0.45, r * 0.42, sz * h * 0.32, Quat::from_rotation_x(FRAC_PI_2)),
                    ));
                    spans.push((wheel_group(sx, sz), s..parts.len()));
                }
            }
        }
        UnitKind::Mangonel => {
            // Wheeled catapult: arm cocked back, sling loaded, counterweight box.
            parts.push(part(boxm(h * 0.95, 0.18, h * 1.15), p.wood_dark, xyz(0.0, r * 0.55, 0.0)));
            // Side rails.
            for sx in [-1.0f32, 1.0] {
                parts.push(part(boxm(0.1, 0.12, h * 1.1), p.wood, xyz(sx * h * 0.42, r * 0.7, 0.0)));
            }
            // A-frame the arm pivots on.
            for sx in [-1.0f32, 1.0] {
                parts.push(part(
                    boxm(0.08, h * 0.85, 0.08),
                    p.wood,
                    at(sx * r * 0.55, h * 0.62, h * 0.18, Quat::from_rotation_x(0.3)),
                ));
                parts.push(part(
                    boxm(0.08, h * 0.85, 0.08),
                    p.wood,
                    at(sx * r * 0.55, h * 0.62, -h * 0.18, Quat::from_rotation_x(-0.3)),
                ));
            }
            // Pivot axle.
            parts.push(part(
                cyl(0.05, 0.05, h * 0.9, 6),
                p.iron,
                at(0.0, h * 0.95, 0.0, Quat::from_rotation_z(FRAC_PI_2)),
            ));
            // Throwing arm + counterweight + loaded sling: one ArmR rig group
            // rocking on the axle.
            let s = parts.len();
            parts.push(part(
                cyl(0.05, 0.06, h * 1.5, 6),
                p.wood,
                at(0.0, h * 0.78, -h * 0.18, Quat::from_rotation_x(-0.85)),
            ));
            // Counterweight box + lid at the short (rear, low) end.
            parts.push(part(boxm(r * 0.7, r * 0.7, r * 0.7), p.iron, xyz(0.0, h * 0.35, -h * 0.55)));
            parts.push(part(boxm(r * 0.74, 0.06, r * 0.74), p.wood_dark, xyz(0.0, h * 0.7, -h * 0.5)));
            // Sling bucket loaded with a stone at the long (front, high) end.
            parts.push(part(sphere(r * 0.4, 8, 6), p.leather, xyz(0.0, h * 1.18, h * 0.55)));
            parts.push(part(sphere(r * 0.3, 7, 6), p.stone, xyz(0.0, h * 1.22, h * 0.55)));
            spans.push((RigGroup::ArmR, s..parts.len()));
            // Faction banner on a pole at the rear.
            parts.push(part(cyl(0.02, 0.02, h * 0.9, 4), p.wood, xyz(-h * 0.4, h * 1.0, -h * 0.5)));
            parts.push(part(boxm(0.02, r * 0.5, r * 0.6), TINT, xyz(-h * 0.4, h * 1.25, -h * 0.65)));
            // Four wheels with iron rims — axle across the chassis (X), so
            // they roll along the +Z travel direction.
            for sx in [-1.0f32, 1.0] {
                for sz in [-1.0f32, 1.0] {
                    let s = parts.len();
                    parts.push(part(
                        cyl(r * 0.4, r * 0.4, 0.1, 10),
                        p.wood,
                        at(sx * h * 0.42, r * 0.4, sz * h * 0.42, Quat::from_rotation_z(FRAC_PI_2)),
                    ));
                    parts.push(part(
                        torus(r * 0.4, 0.028, 5, 10, PI * 2.0),
                        p.iron,
                        at(sx * h * 0.42, r * 0.4, sz * h * 0.42, Quat::from_rotation_z(FRAC_PI_2)),
                    ));
                    spans.push((wheel_group(sx, sz), s..parts.len()));
                }
            }
        }
        UnitKind::FishingSkiff => push_skiff(&mut parts, &p),
        UnitKind::Barge => push_barge(&mut parts, &p),
        _ => {}
    }

    (parts, spans)
}

// ---- Hulls ----------------------------------------------------------------
// A hull is not a body: no legs, no arms, nothing that walks. It is sized in
// WORLD units rather than off `radius`, because a boat's footprint radius is a
// separation number (the barge shares the ram's, deliberately) and a boat that
// read as 0.9 tiles long would look like flotsam. Everything lands in `Body`,
// so `animate_units` leaves it alone and the bob/wake belong to the water.
// Authored bow-toward +Z, like every other kind.

/// Authored (length, beam) of a hull in world units. ONE table: the rig, the
/// impostor, the selection ring and the wake all size off it, so a boat can
/// never grow a wake wider than itself.
pub fn hull_dims(kind: UnitKind) -> (f32, f32) {
    match kind {
        UnitKind::Barge => (2.5, 1.15),
        _ => (1.7, 0.66),
    }
}

/// Planked deck with a raised gunwale rail; the rail carries the team stripe.
fn push_deck(parts: &mut Vec<Mesh>, p: &Pal, len: f32, beam: f32, y: f32, rail: f32) {
    parts.push(part(boxm(beam * 0.94, 0.05, len * 0.9), p.wood, xyz(0.0, y, 0.0)));
    for sx in [-1.0f32, 1.0] {
        parts.push(part(
            boxm(0.055, rail, len * 0.92),
            TINT,
            xyz(sx * beam * 0.47, y + rail * 0.5, 0.0),
        ));
    }
}

/// Fishing Skiff: an open double-ended boat under one lateen yard, with the
/// net it works over the stern. Small, and it has to read as a BOAT at
/// gameplay zoom, which is what the sail is for.
fn push_skiff(parts: &mut Vec<Mesh>, p: &Pal) {
    let (len, beam) = hull_dims(UnitKind::FishingSkiff);
    // OPEN boat: bottom, two strakes and a pointed prow. A closed rounded hull
    // reads as a lozenge of wood from the iso camera — you have to see INTO it.
    parts.push(part(boxm(beam * 0.82, 0.1, len * 0.7), p.wood, xyz(0.0, 0.07, 0.0)));
    for sx in [-1.0f32, 1.0] {
        parts.push(part(boxm(0.055, 0.24, len * 0.72), p.wood, xyz(sx * beam * 0.4, 0.18, 0.0)));
    }
    // Raked prow and a small transom.
    parts.push(part(
        cone(beam * 0.4, len * 0.3, 6),
        p.wood,
        at(0.0, 0.15, len * 0.42, Quat::from_rotation_x(FRAC_PI_2)),
    ));
    parts.push(part(boxm(beam * 0.8, 0.24, 0.07), p.wood, xyz(0.0, 0.18, -len * 0.36)));
    // Sheer strake in the team colour: the one thing you read at a glance.
    for sx in [-1.0f32, 1.0] {
        parts.push(part(boxm(0.07, 0.07, len * 0.74), TINT, xyz(sx * beam * 0.41, 0.31, 0.0)));
    }
    // Thwarts across the open boat, and the deck boards under them.
    parts.push(part(boxm(beam * 0.78, 0.04, len * 0.66), p.wood_dark, xyz(0.0, 0.13, 0.0)));
    for cz in [0.28f32, -0.24] {
        parts.push(part(boxm(beam * 0.78, 0.05, 0.13), p.wood, xyz(0.0, 0.26, cz)));
    }
    // Mast, raked lateen yard, and the sail hung off it. The sail is canted off
    // the keel line so an overhead camera never catches it edge-on and loses it.
    parts.push(part(cyl(0.026, 0.032, 1.0, 5), p.wood_dark, xyz(0.0, 0.72, 0.16)));
    parts.push(part(
        cyl(0.018, 0.018, 1.05, 5),
        p.wood_dark,
        at(0.0, 1.0, 0.24, Quat::from_rotation_x(-0.9)),
    ));
    parts.push(part(
        boxm(0.05, 0.62, 0.62),
        p.white_cloth,
        at(0.1, 0.7, 0.3, Quat::from_rotation_y(0.5) * Quat::from_rotation_x(-0.22)),
    ));
    // The net over the stern quarter on its float line — this is the JOB.
    parts.push(part(boxm(beam * 0.5, 0.13, 0.26), p.rope, xyz(-0.06, 0.3, -len * 0.26)));
    for (fx_, fz) in [(beam * 0.36, -0.5f32), (beam * 0.36, -0.66)] {
        parts.push(part(sphere(0.05, 6, 5), p.wood_dark, xyz(fx_, 0.36, fz)));
    }
    // Steering oar off the quarter.
    parts.push(part(
        cyl(0.022, 0.022, 0.62, 5),
        p.wood,
        at(beam * 0.46, 0.32, -len * 0.3, Quat::from_rotation_z(0.6)),
    ));
}

/// Barge: a beamy flat-bottomed lighter with a lowering bow ramp, cargo lashed
/// amidships and a steering oar aft. It has to read as CAPACITY next to the
/// skiff, so it is wide, square and loaded.
fn push_barge(parts: &mut Vec<Mesh>, p: &Pal) {
    let (len, beam) = hull_dims(UnitKind::Barge);
    // Flat bottom + slab sides: a barge is built, not carved.
    parts.push(part(boxm(beam, 0.16, len * 0.82), p.wood, xyz(0.0, 0.1, 0.0)));
    for sx in [-1.0f32, 1.0] {
        parts.push(part(boxm(0.08, 0.34, len * 0.82), p.wood, xyz(sx * beam * 0.46, 0.28, 0.0)));
    }
    // Raked bow wedge and a square transom.
    parts.push(part(
        boxm(beam, 0.3, len * 0.24),
        p.wood,
        at(0.0, 0.2, len * 0.46, Quat::from_rotation_x(-0.42)),
    ));
    parts.push(part(boxm(beam, 0.34, 0.09), p.wood_dark, xyz(0.0, 0.26, -len * 0.42)));
    // Wale strake along both sides at the sheer.
    for sx in [-1.0f32, 1.0] {
        parts.push(part(
            boxm(0.06, 0.07, len * 0.84),
            p.wood_dark,
            xyz(sx * beam * 0.49, 0.44, 0.0),
        ));
    }
    push_deck(parts, p, len * 0.8, beam, 0.2, 0.26);
    // Cargo lashed amidships: crates, a barrel, rope over the lot.
    for (cx, cz, w) in [(-0.22f32, 0.1f32, 0.34f32), (0.26, -0.24, 0.3), (-0.06, -0.55, 0.26)] {
        parts.push(part(boxm(w, w * 0.8, w), p.leather, xyz(cx, 0.2 + w * 0.4, cz)));
    }
    parts.push(part(cyl(0.13, 0.13, 0.3, 7), p.wood_dark, xyz(0.3, 0.35, 0.42)));
    parts.push(part(boxm(beam * 0.9, 0.03, 0.03), p.rope, xyz(0.0, 0.5, -0.1)));
    // Short mast with the sail furled to the yard — a ferry under oars.
    parts.push(part(cyl(0.045, 0.05, 0.8, 5), p.wood_dark, xyz(0.0, 0.58, 0.55)));
    parts.push(part(
        cyl(0.055, 0.055, 0.76, 6),
        p.white_cloth,
        at(0.0, 0.92, 0.55, Quat::from_rotation_z(FRAC_PI_2)),
    ));
    // Gaskets round the bundle, so it reads as furled canvas and not a pipe.
    for sx in [-0.24f32, 0.0, 0.24] {
        parts.push(part(
            cyl(0.062, 0.062, 0.035, 6),
            p.rope,
            at(sx, 0.92, 0.55, Quat::from_rotation_z(FRAC_PI_2)),
        ));
    }
    // Steering oar over the transom, and a pole for the shallows.
    parts.push(part(
        cyl(0.03, 0.03, 0.85, 5),
        p.wood,
        at(beam * 0.42, 0.42, -len * 0.4, Quat::from_rotation_z(0.55)),
    ));
    parts.push(part(boxm(0.05, 0.24, 0.22), p.wood_dark, xyz(beam * 0.6, 0.16, -len * 0.5)));
}

/// Low-poly far-zoom impostor: gross shape (foot vs mounted vs siege), team
/// tint on the torso/body, rough height — a fraction of the triangles.
pub fn unit_impostor_mesh(kind: UnitKind) -> Mesh {
    let d = unit_def(kind);
    let h = d.height.to_num::<f32>();
    let r = d.radius.to_num::<f32>();
    let skin = srgb(0xd9a878);
    let hide = srgb(0x5a4632);
    let wood = srgb(0x6b4a2b);
    let mut parts: Vec<Mesh> = Vec::new();

    let mounted = is_mounted(kind);
    if matches!(kind, UnitKind::Ram | UnitKind::Mangonel) {
        // A single tinted block roughly the size of the engine, plus a wood base.
        parts.push(part(boxm(h * 1.1, h * 0.5, h * 0.7), wood, xyz(0.0, r * 0.5, 0.0)));
        parts.push(part(boxm(h * 1.0, h * 0.5, h * 0.6), TINT, xyz(0.0, h * 0.9, 0.0)));
        return merge(parts);
    }
    if d.afloat() {
        // Hull block plus one tinted mark: at far zoom a boat is a long dark
        // shape on the water, and the only thing worth reading is whose it is.
        let (len, beam) = hull_dims(kind);
        parts.push(part(boxm(beam, 0.26, len * 0.9), wood, xyz(0.0, 0.14, 0.0)));
        parts.push(part(boxm(beam * 0.5, 0.2, len * 0.3), TINT, xyz(0.0, 0.36, 0.0)));
        return merge(parts);
    }

    let base_y = if mounted { h * 0.55 } else { 0.0 };
    if mounted {
        // Coarse horse body block + neck/head block + four stubby legs.
        parts.push(part(boxm(r * 0.8, h * 0.4, h * 1.1), hide, xyz(0.0, h * 0.32, 0.0)));
        parts.push(part(boxm(r * 0.4, h * 0.4, r * 0.4), hide, xyz(0.0, h * 0.62, h * 0.55)));
        for sx in [-1.0f32, 1.0] {
            for sz in [-1.0f32, 1.0] {
                parts.push(part(
                    boxm(r * 0.18, h * 0.34, r * 0.18),
                    hide,
                    xyz(sx * r * 0.3, h * 0.14, sz * h * 0.4),
                ));
            }
        }
    } else {
        // Two stubby legs.
        for sx in [-1.0f32, 1.0] {
            parts.push(part(boxm(r * 0.5, h * 0.45, r * 0.5), hide, xyz(sx * r * 0.28, h * 0.22, 0.0)));
        }
    }

    // Tinted torso + skin head: the parts a player tracks at a glance.
    parts.push(part(cyl(r * 0.7, r * 0.92, h * 0.62, 5), TINT, xyz(0.0, base_y + h * 0.72, 0.0)));
    parts.push(part(sphere(r * 0.6, 5, 4), skin, xyz(0.0, base_y + h * 1.12, 0.0)));
    merge(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn tinted(m: &Mesh) -> bool {
        matches!(m.attribute(Mesh::ATTRIBUTE_COLOR), Some(VertexAttributeValues::Float32x4(c)) if c.iter().any(|v| *v == TINT))
    }

    /// Every kind has to build a rig, wear the team colour somewhere, and hang
    /// its parts off finite pivots. A kind with no `build_parts` arm silently
    /// renders as a bare torso, which is how a new unit ships invisible.
    #[test]
    fn every_kind_builds_a_rig_that_can_be_animated_and_team_coloured() {
        for &kind in UnitKind::ALL {
            let rig = unit_rig(kind);
            assert!(!rig.is_empty(), "{kind:?} has no rig at all");
            assert!(rig.iter().any(|p| p.group == RigGroup::Body), "{kind:?} has no Body group");
            assert!(
                rig.iter().any(|p| tinted(&p.mesh)),
                "{kind:?} has nothing in the team colour, so both sides look alike"
            );
            for p in &rig {
                assert!(p.pivot.is_finite(), "{kind:?} {:?} pivot {:?}", p.group, p.pivot);
                assert!(p.mesh.count_vertices() > 0, "{kind:?} {:?} is an empty mesh", p.group);
            }
            assert!(unit_impostor_mesh(kind).count_vertices() > 0, "{kind:?} impostor");
        }
    }

    /// A hull heels as ONE rigid piece about the waterline. `animate_units`
    /// rotates every rig part about that part's OWN pivot, so the moment a hull
    /// part lands in a group whose pivot is off the origin — a leg, an arm, a
    /// wheel slot — the boat shears apart the first time it rolls.
    #[test]
    fn a_hull_is_one_rigid_part_pivoted_on_its_waterline() {
        for &kind in UnitKind::ALL {
            if !unit_def(kind).afloat() {
                continue;
            }
            let rig = unit_rig(kind);
            assert_eq!(rig.len(), 1, "{kind:?} is {} rig parts, not one hull", rig.len());
            assert_eq!(rig[0].group, RigGroup::Body, "{kind:?} hull is not in Body");
            assert_eq!(rig[0].pivot, Vec3::ZERO, "{kind:?} hull pivots at {:?}", rig[0].pivot);
            // and it is sized like a boat: `radius` is a separation number (the
            // barge shares the ram's on purpose) and would draw flotsam
            let (len, beam) = hull_dims(kind);
            let r = unit_def(kind).radius.to_num::<f32>();
            assert!(len > r * 2.0, "{kind:?} is {len} long against a {r} radius");
            assert!(len > beam * 1.6, "{kind:?} is {len}x{beam} — that is a raft");
        }
    }

    /// The animator swings ArmR for a strike and ArmL for a shield or a bow, so
    /// a fighting kind whose weapon lives in `Body` never animates.
    #[test]
    fn everything_that_fights_carries_its_weapon_on_a_moving_joint() {
        for &kind in UnitKind::ALL {
            if unit_def(kind).attack == 0 {
                continue;
            }
            let rig = unit_rig(kind);
            assert!(
                rig.iter().any(|p| p.group == RigGroup::ArmR),
                "{kind:?} has no right arm to strike with"
            );
        }
    }
}
