//! Sim → render reconciliation (port of SaladinGame's spawn*/onPos/loop body):
//! shared mesh+material handles per (kind, team) so Bevy auto-instances the
//! draw calls; interpolation + idle bob + facing; LOD impostor swap at far
//! zoom; selection rings; rout markers; wall yaw; node scaling; HP bars.

use crate::camera::CameraState;
use crate::render::models::hull_dims;
use super::surface_material::SurfaceMaterial;
use crate::selection::Selection;
use crate::terrain::{HeightField, height_at, bed_height_at};
use bevy::mesh::{MeshBuilder, Meshable};
use bevy::prelude::*;
use std::collections::HashMap;
use saladin_protocol::{
    BuildState, Building, Crop, FieldOf, GameId, Owner, Player, Pos, ResourceNode, Unit,
    WorldConfig,
};
use saladin_sim::rng::mix_seed;
use saladin_sim::{
    BuildingKind, PLAYER_COLORS, ResourceType, UnitKind, WORLD_SIZE, building_def,
    effective_building_def, footprint_tiles, hash2, tile_key, unit_def,
};
use std::collections::HashSet;

/// Far-zoom threshold above which unit bodies switch to impostor meshes.
const IMPOSTOR_VIEW_SIZE: f32 = 34.0;

/// Render height for anything that floats. Off water (a dev harness lineup, a
/// hull mid-despawn) it falls through to the ground, so a beached boat draws
/// where it is instead of vanishing under the map.
pub fn float_y(field: &HeightField, seed: u64, x: f32, z: f32) -> f32 {
    let g = height_at(field, x, z);
    saladin_sim::water_surface_at(seed, saladin_sim::Fx::from_num(x), saladin_sim::Fx::from_num(z))
        .map_or(g, |level| g.min(level.to_num::<f32>()))
}

/// Zoom past which chaff off a sickle is not drawn — see `field_work_fx`.
const CHAFF_VIEW_SIZE: f32 = 20.0;
pub const BAR_W: f32 = 0.9;
pub const BAR_H: f32 = 0.12;

/// One animatable rig part as stored handles: child entity sits at `pivot`,
/// mesh vertices are pre-translated relative to it.
#[derive(Clone)]
pub struct RigHandle {
    pub launch: Option<super::launch::LaunchPoint>,
    pub group: crate::render::models::RigGroup,
    pub pivot: Vec3,
    pub mesh: Handle<Mesh>,
}

#[derive(Resource)]
pub struct RenderAssets {
    /// Base unit rigs (team parts white), indexed `kind * 2 + faction`;
    /// per-team copies bake lazily into `team_rigs`/`team_impostors` so
    /// detail colors render true.
    pub unit_rigs: Vec<Vec<RigHandle>>,
    pub impostors: Vec<Handle<Mesh>>,
    pub team_rigs: HashMap<(usize, u32), Vec<RigHandle>>,
    pick_bounds: HashMap<usize, Vec<(crate::render::models::RigGroup, super::animal_render::Bounds)>>,
    morphs: HashMap<AssetId<Mesh>, Option<super::deform::MorphInfo>>,
    pub team_impostors: HashMap<(usize, u32), Handle<Mesh>>,
    /// Indexed `kind as usize * 2 + faction as usize` — Ayyubid and Crusader
    /// settlements use distinct baked architecture.
    pub buildings: Vec<Handle<Mesh>>,
    building_launches: Vec<Vec<Vec3>>,
    pub team_buildings: HashMap<(usize, u32), Handle<Mesh>>,
    /// Half-tile wall run (+X) per faction, yawed per connected neighbor by
    /// `update_wall_arms`.
    pub wall_arm: [Handle<Mesh>; 2],
    pub nodes: HashMap<ResourceType, Vec<Handle<Mesh>>>,
    /// Farm crop by lifecycle stage, indexed by the `CROP_*` constants. A
    /// field is never drawn from `nodes[&Food]` — that table is wild game.
    pub crop_stages: Vec<Handle<Mesh>>,
    /// Inshore school and the bigger deep-water shoal — same node type, and the
    /// only thing that tells a player which prize is which is the mesh.
    pub fish_node: Handle<Mesh>,
    pub fish_shoal: Handle<Mesh>,
    /// One shared trapezoid dragged behind every hull afloat.
    pub wake: Handle<Mesh>,
    pub carry_sack: Handle<Mesh>,
    /// [axe, pick, sickle] — peasant hand tools (empty if not baked)
    pub tools: Vec<Handle<Mesh>>,
    pub puff: Handle<Mesh>,
    pub flame: Handle<Mesh>,
    pub ripple: Handle<Mesh>,
    /// Timber frame hung around a construction site (unit footprint).
    pub scaffold: Handle<Mesh>,
    pub scorch: Handle<Mesh>,
    pub rubble_chunk: Handle<Mesh>,
    pub rubble_pile: Handle<Mesh>,
    pub ring: Handle<Mesh>,
    pub bar_quad: Handle<Mesh>,
    pub rout_quad: Handle<Mesh>,
    pub flag_pole: Handle<Mesh>,
    pub flag_cloth: Handle<Mesh>,
}

#[derive(Resource)]
pub struct RenderMaterials {
    team_unit: HashMap<(u32, bool), Handle<SurfaceMaterial>>, // (color, selected)
    team_tint: HashMap<u32, Handle<SurfaceMaterial>>,
    pub node: HashMap<ResourceType, Handle<StandardMaterial>>,
    pub ring: Handle<StandardMaterial>,
    pub ring_building: Handle<StandardMaterial>,
    pub bar_bg: Handle<StandardMaterial>,
    pub bar_green: Handle<StandardMaterial>,
    pub bar_yellow: Handle<StandardMaterial>,
    pub bar_red: Handle<StandardMaterial>,
    pub bar_build: Handle<StandardMaterial>,
    pub rout: Handle<StandardMaterial>,
    pub flag_pole: Handle<StandardMaterial>,
    pub flag_cloth: Handle<StandardMaterial>,
    pub ghost_ok: Handle<StandardMaterial>,
    pub ghost_bad: Handle<StandardMaterial>,
    pub demolish: Handle<StandardMaterial>,
    pub foam: Handle<StandardMaterial>,
    /// Hull wake only — see the note where it is built.
    pub wake: Handle<StandardMaterial>,
    pub aura: Handle<StandardMaterial>,
    pub smoke_light: Handle<StandardMaterial>,
    pub smoke_dark: Handle<StandardMaterial>,
    pub flame: Handle<StandardMaterial>,
    /// Straw dust off a sickle stroke.
    pub chaff: Handle<StandardMaterial>,
}

fn overlay(mats: &mut Assets<StandardMaterial>, color: Color, alpha: f32) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: color.with_alpha(alpha),
        unlit: true,
        alpha_mode: if alpha < 1.0 { AlphaMode::Blend } else { AlphaMode::Opaque },
        cull_mode: None,
        double_sided: true,
        depth_bias: 4.0,
        ..default()
    })
}

/// Unlit alpha-blended quad material carrying a baked UI texture (selection
/// ring dashes, rally cloth).
fn textured_overlay(
    mats: &mut Assets<StandardMaterial>,
    tex: Handle<Image>,
    tint: Color,
) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: tint,
        base_color_texture: Some(tex),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        double_sided: true,
        depth_bias: 4.0,
        ..default()
    })
}

pub fn build_materials(
    mats: &mut Assets<StandardMaterial>,
    ring_tex: Handle<Image>,
    flag_tex: Handle<Image>,
) -> RenderMaterials {
    let mut node = HashMap::new();
    for r in [ResourceType::Wood, ResourceType::Stone, ResourceType::Food, ResourceType::Gold] {
        node.insert(
            r,
            mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, ..default() }),
        );
    }
    RenderMaterials {
        team_unit: HashMap::new(),
        team_tint: HashMap::new(),
        node,
        ring: textured_overlay(mats, ring_tex.clone(), Color::WHITE),
        ring_building: textured_overlay(mats, ring_tex, Color::srgb(0.65, 1.0, 0.55)),
        bar_bg: overlay(mats, Color::srgb_u8(0x14, 0x14, 0x14), 1.0),
        bar_green: overlay(mats, Color::srgb_u8(0x33, 0xdd, 0x44), 1.0),
        bar_yellow: overlay(mats, Color::srgb_u8(0xdd, 0xcc, 0x33), 1.0),
        bar_red: overlay(mats, Color::srgb_u8(0xdd, 0x33, 0x33), 1.0),
        bar_build: overlay(mats, Color::srgb_u8(0x6c, 0xa8, 0xe8), 1.0),
        rout: overlay(mats, Color::srgb_u8(0xff, 0x55, 0x33), 1.0),
        flag_pole: overlay(mats, Color::srgb_u8(0x3a, 0x2a, 0x18), 1.0),
        flag_cloth: mats.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(flag_tex),
            unlit: true,
            cull_mode: None,
            double_sided: true,
            depth_bias: 4.0,
            ..default()
        }),
        ghost_ok: overlay(mats, Color::srgb_u8(0x44, 0xee, 0x55), 0.5),
        ghost_bad: overlay(mats, Color::srgb_u8(0xee, 0x44, 0x33), 0.5),
        demolish: overlay(mats, Color::srgb_u8(0xff, 0x40, 0x30), 0.4),
        foam: overlay(mats, Color::srgb_u8(0xe8, 0xf6, 0xf8), 0.4),
        // Its own material, not `foam`: that one is the shoreline ripple, and a
        // wake bright enough to read behind a hull turns every beach on the map
        // into a ring of scum.
        wake: overlay(mats, Color::srgb_u8(0xc5, 0xd3, 0xcb), 0.42),
        aura: overlay(mats, Color::srgb_u8(0x5f, 0xd6, 0xe8), 0.55),
        smoke_light: overlay(mats, Color::srgb_u8(0xb8, 0xb4, 0xac), 0.5),
        smoke_dark: overlay(mats, Color::srgb_u8(0x45, 0x41, 0x3c), 0.55),
        flame: overlay(mats, Color::srgb_u8(0xff, 0x9a, 0x2e), 0.85),
        chaff: overlay(mats, Color::srgb_u8(0xe3, 0xc8, 0x74), 0.7),
    }
}

impl RenderMaterials {
    /// White-based unit material — team color is baked into the mesh's vertex
    /// colors (`bake_team`), so the material only carries the selection glow.
    pub fn unit_mat(
        &mut self,
        mats: &mut Assets<SurfaceMaterial>,
        _hex: u32,
        selected: bool,
    ) -> Handle<SurfaceMaterial> {
        self.team_unit
            .entry((0, selected))
            .or_insert_with(|| {
                mats.add(SurfaceMaterial {
                    base: StandardMaterial {
                    base_color: Color::WHITE,
                    emissive: if selected { LinearRgba::rgb(0.012, 0.010, 0.003) } else { LinearRgba::BLACK },
                    perceptual_roughness: 0.85,
                    ..default()
                    },
                    extension: default(),
                })
            })
            .clone()
    }

    pub fn tint_mat(&mut self, mats: &mut Assets<SurfaceMaterial>, _hex: u32) -> Handle<SurfaceMaterial> {
        self.team_tint
            .entry(0)
            .or_insert_with(|| {
                mats.add(SurfaceMaterial {
                    base: StandardMaterial {
                    base_color: Color::WHITE,
                    perceptual_roughness: 0.9,
                    ..default()
                    },
                    extension: default(),
                })
            })
            .clone()
    }
}

// ── per-entity render components ─────────────────────────────────────────────

/// Root of one sim entity's render tree (`GameId` value mirrored for cleanup).
#[derive(Component)]
pub struct RenderRoot(#[allow(dead_code)] pub u64);

/// Authoritative target the root eases toward; facing eased separately.
#[derive(Component)]
pub struct Lerp {
    pub target: Vec3,
    pub yaw: f32,
    pub bob_phase: f32,
    /// Smoothly turn toward `yaw` (units + animals; static props never).
    pub turn: bool,
    /// Step-bounce on Y — ONLY while actually moving; a standing army that
    /// bobs in place reads as pulsing.
    pub hop: bool,
}

#[derive(Component)]
pub struct UnitBody {
    pub group: crate::render::models::RigGroup,
    pub pivot: Vec3,
    /// true = the far-zoom merged impostor child (hidden at gameplay zoom).
    pub impostor_part: bool,
    /// Peasant hauling bundle — visibility owned by the animator (shown only
    /// while `AnimState.carrying`).
    pub sack: bool,
}

/// What a harvesting peasant is actually doing — picks the tool in hand, the
/// swing cycle (chop high, mine low, forage bent over, reap in a low sweep) and
/// the sound. Reaping a sown field is NOT foraging a wild herd: a farm that
/// rings like a lumberyard is the noise half of "I dont really see it working".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    None,
    Chop,
    Mine,
    Forage,
    Reap,
    /// Working a crop that is not ready to cut — the committed-crew half of the
    /// season. The sim state is `Constructing`, which raises no harvest flag, so
    /// without this a farmhand stood to attention in his own furrows.
    Tend,
}

impl Activity {
    /// Which `ToolSlot` this activity puts in the hand. A reaper, a forager and
    /// a man tending a crop all carry the sickle, so the slot table stays
    /// [axe, pick, sickle].
    pub fn tool(self) -> Activity {
        match self {
            Activity::Reap | Activity::Tend => Activity::Forage,
            a => a,
        }
    }

    /// Work done bent over the ground rather than swung at something standing.
    pub fn stooped(self) -> bool {
        matches!(self, Activity::Forage | Activity::Reap | Activity::Tend)
    }
}

/// One swappable hand tool on a peasant's right hand; visible only while the
/// matching activity runs (same ownership pattern as the carry sack).
#[derive(Component)]
pub struct ToolSlot(pub Activity);

/// Per-unit animation inputs mirrored from the sim each sync — the animator
/// is pure render math driven by these flags + wall time.
#[derive(Component)]
pub struct AnimState {
    pub kind: UnitKind,
    pub moving: bool,
    pub combat: bool,
    pub attack_cd: i32,
    /// Toe to toe: has an enemy and has stopped walking to deal with it. Feet
    /// plant, the swing owns the pose.
    pub engaged: bool,
    /// Set against cavalry — the sim's own test (`brace && !has_target`), so
    /// the levelled spear on screen is the one the damage model is using.
    pub braced: bool,
    /// A loaded charge going in. Reads as a gallop and a couched lance.
    pub charging: bool,
    /// Broken and running. Overrides every other pose.
    pub routing: bool,
    pub harvest: bool,
    /// Debounce: the sim flaps Harvesting<->ToResource every few ticks at
    /// node edges (separation shoves workers out of range); the work pose
    /// holds until this wall-clock time so the swing never stutters.
    pub work_until: f32,
    pub activity: Activity,
    pub carrying: bool,
    pub phase: f32,
    /// sim walk speed — leg swing cadence scales with it so cavalry gallops
    /// faster than a trundling ram
    pub stride: f32,
}

/// Per-node girth and height jitter fixed at spawn. `sync_render` rewrites
/// `Transform::scale` from the depletion curve every frame, so variety has to
/// survive as a multiplier or it is erased on frame two.
#[derive(Component)]
pub struct NodeBaseScale(pub Vec3);

/// Fish-school food node: the school slowly circles its ripple rings and
/// bobs with the water.
#[derive(Component)]
pub struct FishNode {
    pub base_y: f32,
    pub phase: f32,
}

/// The wake quad astern of a hull. Carries its own length so `animate_units`
/// can ease it out from nothing as the boat gets under way; `grown` is the
/// eased 0..1 the transform is rebuilt from each frame.
#[derive(Component)]
pub struct Wake {
    pub beam: f32,
    pub len: f32,
    pub grown: f32,
}

/// A farm's standing crop. Mirrors the sim numbers that decide which of the
/// five shared stage meshes the field wears, so `animate_crops` never has to
/// look a sim row back up. Never written back to the sim.
#[derive(Component)]
pub struct CropField {
    pub remaining: i32,
    pub cap: i32,
    pub ripe: bool,
    pub standing: i32,
    pub stage: usize,
}

pub use super::animal_render::AnimalNode;

#[derive(Component)]
pub struct SelRing;

#[derive(Component)]
pub struct RoutFlag;

/// Floating HP bar pieces (billboarded each frame).
#[derive(Component)]
pub struct HpBar {
    pub of: u64,
    pub fill: bool,
    /// 0 = health, 1 = construction progress. Two bars because they answer two
    /// questions: a site under fire is both 12% built and 40% burnt.
    pub row: u8,
}

/// Selected-building ring + rally flag markers (one of each at most).
#[derive(Component)]
pub struct BuildingSelRing;
/// Thin world-space circle showing a selected building's work radius
/// (fishing hut aura) — a dedicated mesh, NOT the dashed ring texture
/// scaled up (that blows the dashes into giant blobs). The mesh is rebuilt in
/// place whenever `key` changes, so exactly one lives at a time and its handle
/// is never reallocated.
#[derive(Component)]
pub struct AuraRing {
    /// Centre x, centre z, radius. A flat ring cannot be shared across ground.
    pub key: (f32, f32, f32),
}
#[derive(Component)]
pub struct RallyFlag;

#[derive(Resource, Default)]
pub struct RenderMap(pub HashMap<u64, Entity>);

/// Building occupancy for wall yaw (client-side mirror of stampOccupancy).
#[derive(Resource, Default)]
pub struct OccupiedTiles(pub HashSet<i32>);

/// Wall run orientation: 8-way neighbour double-angle average (wallAngleAt).
/// Per-wall connectivity mask, bit per +X/-X/+Z/-Z neighbor; arms respawn when
/// it changes (new segments, absorbed segments, razed neighbors).
#[derive(Component)]
pub struct WallArms(pub u8);

#[derive(Component)]
pub struct WallArm;

/// What the render root is currently DRESSED as. The sim row's kind and state
/// both change under a standing entity (a Tower becomes a Watchtower in place,
/// a Site becomes a hall) and the mesh handle, the scaffold and the scorch have
/// to follow without the entity — and its batch — ever being rebuilt.
#[derive(Component)]
pub struct BuiltAs {
    pub kind: BuildingKind,
}

/// Timber frame around an unfinished building. Child of the root, so it
/// inherits the site's position and facing.
#[derive(Component)]
pub struct Scaffold;

/// Scorch marks and strewn rubble stamped by `building_damage_fx`. Marked so
/// repair and upgrade can strip them: the dressing is monotonic by design.
#[derive(Component)]
pub struct DamageDressing;

const ARM_DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
// yaw rotating the +X-authored arm toward each ARM_DIRS entry
const ARM_YAWS: [f32; 4] =
    [0.0, std::f32::consts::PI, -std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2];

/// Hang a half-tile wall arm toward every adjacent fortification. Corners,
/// T-junctions and crosses all emerge from the mask — no rotation guessing.
pub fn update_wall_arms(
    mut commands: Commands,
    map: Res<RenderMap>,
    assets: Res<RenderAssets>,
    q_sim: Query<(&GameId, &Pos, &Building, Option<&Owner>)>,
    q_players: Query<&Player>,
    q_mat: Query<(Option<&WallArms>, &MeshMaterial3d<SurfaceMaterial>), With<RenderRoot>>,
    q_arms: Query<(Entity, &ChildOf), With<WallArm>>,
) {
    let owner_faction: HashMap<u64, saladin_sim::Faction> =
        q_players.iter().map(|p| (p.player_id, p.faction)).collect();
    // a wall connects to walls, gates, towers and the keep
    let linkable: HashSet<i32> = q_sim
        .iter()
        .filter(|(_, _, b, _)| {
            matches!(
                b.kind,
                BuildingKind::Wall
                    | BuildingKind::Gatehouse
                    | BuildingKind::Tower
                    | BuildingKind::Watchtower
                    | BuildingKind::Keep
            )
        })
        .flat_map(|(_, p, b, _)| {
            footprint_tiles(building_def(b.kind).footprint, p.pos.x, p.pos.y)
                .into_iter()
                .map(|t| tile_key(t.tx, t.ty))
        })
        .collect();

    for (gid, pos, b, owner) in &q_sim {
        if b.kind != BuildingKind::Wall {
            continue;
        }
        let faction = owner
            .and_then(|o| owner_faction.get(&o.0).copied())
            .unwrap_or(saladin_sim::Faction::Ayyubid);
        let Some(&root) = map.0.get(&gid.0) else { continue };
        let tx = pos.pos.x.to_num::<f32>().floor() as i32;
        let ty = pos.pos.y.to_num::<f32>().floor() as i32;
        let mut mask = 0u8;
        for (i, (dx, dy)) in ARM_DIRS.iter().enumerate() {
            if linkable.contains(&tile_key(tx + dx, ty + dy)) {
                mask |= 1 << i;
            }
        }
        let Ok((arms, mat)) = q_mat.get(root) else { continue };
        if arms.map(|a| a.0) == Some(mask) {
            continue;
        }
        for (e, child_of) in &q_arms {
            if child_of.parent() == root {
                commands.entity(e).despawn();
            }
        }
        let mat_handle = mat.0.clone();
        commands.entity(root).insert(WallArms(mask)).with_children(|p| {
            for i in 0..4 {
                if mask & (1 << i) != 0 {
                    p.spawn((
                        WallArm,
                        Mesh3d(assets.wall_arm[faction as usize].clone()),
                        MeshMaterial3d(mat_handle.clone()),
                        Transform::from_rotation(Quat::from_rotation_y(ARM_YAWS[i])),
                    ));
                }
            }
        });
    }
}

/// Y-scale a site starts at: a poured foundation, not an invisible building.
const SITE_FLOOR: f32 = 0.2;
/// Authored span of `scaffold_mesh` in x/z and y (it is scaled to the building).
const SCAFFOLD_SPAN: f32 = 1.2;
const SCAFFOLD_HEIGHT: f32 = 1.06;

/// Y-scale of a site's shared mesh at `work` progress. Never 0: a founded site
/// is a real target from the tick it is placed, so it has to be visible.
fn site_rise(work: f32) -> f32 {
    SITE_FLOOR + (1.0 - SITE_FLOOR) * work.clamp(0.0, 1.0)
}

fn dressing_stage(ratio: f32) -> u8 {
    if ratio < 0.25 {
        2
    } else if ratio < 0.5 {
        1
    } else {
        0
    }
}

/// The three moments a STANDING building changes its model: a site rising, an
/// upgrade swapping kind in place, and damage being mended. All three keep the
/// entity and the SHARED per-kind handle, so the instanced batch survives —
/// a per-entity mesh or material here would cost one draw call per building.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_building_lifecycle(
    mut commands: Commands,
    mut assets: ResMut<RenderAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    map: Res<RenderMap>,
    q_sim: Query<(&GameId, &Building, Option<&Owner>)>,
    q_players: Query<&Player>,
    mut q_root: Query<
        (
            &mut Mesh3d,
            &mut Transform,
            &mut DamageState,
            &mut BuiltAs,
            &MeshMaterial3d<SurfaceMaterial>,
        ),
        With<RenderRoot>,
    >,
    q_dress: Query<(Entity, &ChildOf), With<DamageDressing>>,
    mut q_scaffold: Query<(Entity, &ChildOf, &mut Transform), (With<Scaffold>, Without<RenderRoot>)>,
) {
    let owner_faction: HashMap<u64, saladin_sim::Faction> =
        q_players.iter().map(|p| (p.player_id, p.faction)).collect();
    let owner_mask: HashMap<u64, u64> =
        q_players.iter().map(|p| (p.player_id, p.tech_mask)).collect();

    let mut want_scaffold: HashMap<Entity, (Vec3, Handle<SurfaceMaterial>)> = HashMap::new();
    for (gid, b, owner) in &q_sim {
        let Some(&root) = map.0.get(&gid.0) else { continue };
        let Ok((mut mesh, mut tf, mut dmg, mut built, mat)) = q_root.get_mut(root) else { continue };
        let faction = owner
            .and_then(|o| owner_faction.get(&o.0).copied())
            .unwrap_or(saladin_sim::Faction::Ayyubid);
        let mask = owner.and_then(|o| owner_mask.get(&o.0).copied()).unwrap_or(0);
        let def = effective_building_def(b.kind, mask);

        let mut strip_dressing = false;
        if built.kind != b.kind {
            let color = owner.and_then(|o| q_players.iter().find(|p| p.player_id == o.0))
                .map(|p| PLAYER_COLORS[p.color as usize % PLAYER_COLORS.len()]).unwrap_or(0x9c958a);
            mesh.0 = assets.team_building(&mut meshes, b.kind, faction, color);
            built.kind = b.kind;
            commands.entity(root).insert(super::launch::LaunchSites(assets.building_launches[b.kind as usize*2+faction as usize].clone()));
            dmg.span = def.footprint as f32 * 0.55;
            dmg.roof = def.height.to_num::<f32>();
            strip_dressing = true;
        }
        if dressing_stage(dmg.ratio) < dmg.applied {
            strip_dressing = true;
        }
        if strip_dressing {
            dmg.applied = 0;
            for (e, child_of) in &q_dress {
                if child_of.parent() == root {
                    commands.entity(e).despawn();
                }
            }
        }

        let raising = b.state == BuildState::Site;
        let rise = if raising { site_rise(b.work.to_num::<f32>()) } else { 1.0 };
        if tf.scale.y != rise {
            tf.scale.y = rise;
        }
        if raising {
            let fp = (def.footprint as f32 + 0.25) / SCAFFOLD_SPAN;
            let h = (def.height.to_num::<f32>() * 0.85).max(0.7) / SCAFFOLD_HEIGHT;
            want_scaffold.insert(root, (Vec3::new(fp, h / rise, fp), mat.0.clone()));
        }
    }

    let mut have: HashSet<Entity> = HashSet::new();
    for (e, child_of, mut tf) in &mut q_scaffold {
        match want_scaffold.get(&child_of.parent()) {
            Some((s, _)) => {
                have.insert(child_of.parent());
                tf.scale = *s;
            }
            None => commands.entity(e).despawn(),
        }
    }
    for (root, (s, mat)) in want_scaffold {
        if have.contains(&root) {
            continue;
        }
        commands.entity(root).with_children(|p| {
            p.spawn((
                Scaffold,
                Mesh3d(assets.scaffold.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_scale(s),
            ));
        });
    }
}

pub fn rebuild_occupancy(
    mut occ: ResMut<OccupiedTiles>,
    q: Query<(&Pos, &Building)>,
) {
    occ.0.clear();
    for (p, b) in &q {
        let f = building_def(b.kind).footprint;
        for t in footprint_tiles(f, p.pos.x, p.pos.y) {
            occ.0.insert(t.ty * WORLD_SIZE + t.tx);
        }
    }
}

/// How big a deposit looks at `remaining` of its OWN `cap`. A hardcoded
/// divisor made a full node render at whatever fraction of that constant its
/// yield happened to be — a 90-cap field was born at 0.875 and could never
/// reach 1.0.
fn node_scale(remaining: i32, cap: i32) -> f32 {
    0.5 + 0.5 * (remaining as f32 / cap.max(1) as f32).clamp(0.0, 1.0)
}

/// Fraction of the season a field is through, by growth band. `prev` supplies
/// the hysteresis: an edge only yields in the direction that would LEAVE the
/// stage the field is already wearing, so a crop parked on a boundary cannot
/// swap mesh every economy tick.
fn crop_band(f: f32, prev: usize) -> usize {
    const EDGES: [f32; 3] = [0.06, 0.34, 0.72];
    const HYST: f32 = 0.04;
    let mut band = 0;
    for (i, e) in EDGES.iter().enumerate() {
        if f >= if prev > i { e - HYST } else { e + HYST } {
            band = i + 1;
        }
    }
    band
}

/// Which shared stage mesh a field wears. The two states the SIM latches win
/// over the growth bands: a ripe crop stays gold while it is being cut, and a
/// crop left standing too long is lodged whatever is left of it.
fn crop_stage(c: &CropField) -> usize {
    use crate::render::models::props::*;
    if c.standing > saladin_sim::FARM_RIPE_GRACE {
        return CROP_LODGED;
    }
    if c.ripe {
        return CROP_RIPE;
    }
    // CROP_STUBBLE..CROP_RIPE are 0..3, so the band IS the stage
    crop_band((c.remaining as f32 / c.cap.max(1) as f32).clamp(0.0, 1.0), c.stage)
}

/// Height within a stage: the crop rises continuously between the five meshes
/// (the `site_rise` idiom) instead of popping from one to the next, and a
/// lodged crop sinks as it bleeds away.
fn crop_rise(stage: usize, remaining: i32, cap: i32) -> f32 {
    use crate::render::models::props::*;
    let f = (remaining as f32 / cap.max(1) as f32).clamp(0.0, 1.0);
    match stage {
        CROP_SHOOTS => 0.55 + 0.45 * (f / 0.38).clamp(0.0, 1.0),
        CROP_GREEN => 0.6 + 0.4 * ((f - 0.3) / 0.46).clamp(0.0, 1.0),
        CROP_LODGED => 0.45 + 0.55 * f,
        _ => 1.0,
    }
}

impl RenderAssets {
    /// Lazily bake the (kind, team color) rig — white team parts recolored,
    /// every other vertex color kept true. One mesh per (kind, color, group),
    /// so Bevy still instances each batch.
    pub fn team_rig(
        &mut self,
        meshes: &mut Assets<Mesh>,
        kind: UnitKind,
        faction: saladin_sim::Faction,
        color: u32,
    ) -> Vec<RigHandle> {
        use crate::render::models::bake_team;
        let slot = kind as usize * 2 + faction as usize;
        self.team_rigs
            .entry((slot, color))
            .or_insert_with(|| {
                self.unit_rigs[slot]
                    .iter()
                    .map(|p| RigHandle {
                        launch: p.launch.clone(),
                        group: p.group,
                        pivot: p.pivot,
                        mesh: match meshes.get(&p.mesh).map(|m| bake_team(m, color)) {
                            Some(m) => meshes.add(m),
                            None => p.mesh.clone(),
                        },
                    })
                    .collect()
            })
            .clone()
    }

    pub fn team_impostor(
        &mut self,
        meshes: &mut Assets<Mesh>,
        kind: UnitKind,
        color: u32,
    ) -> Handle<Mesh> {
        use crate::render::models::bake_team;
        let base = &self.impostors[kind as usize];
        self.team_impostors
            .entry((kind as usize, color))
            .or_insert_with(|| match meshes.get(base).map(|m| bake_team(m, color)) {
                Some(m) => meshes.add(m),
                None => base.clone(),
            })
            .clone()
    }

    pub fn team_building(
        &mut self,
        meshes: &mut Assets<Mesh>,
        kind: BuildingKind,
        faction: saladin_sim::Faction,
        color: u32,
    ) -> Handle<Mesh> {
        let slot = kind as usize * 2 + faction as usize;
        let base = &self.buildings[slot];
        self.team_buildings.entry((slot, color)).or_insert_with(|| {
            meshes.get(base)
                .map(|m| crate::render::models::bake_team(m, color))
                .map(|m| meshes.add(m))
                .unwrap_or_else(|| base.clone())
        }).clone()
    }
}

/// Biome-aware node variant pick: palms at oases, conifers in forest, olives
/// on the dry steppe; boars root in the woods, deer graze the open grass.
pub fn node_variant(res: ResourceType, seed: u64, x: f32, z: f32, roll: usize, len: usize) -> usize {
    use crate::render::models::props::*;
    use saladin_sim::{Biome, Fx, sample_terrain};
    let biome = sample_terrain(seed, Fx::from_num(x), Fx::from_num(z)).biome;
    let idx = match res {
        ResourceType::Wood => match biome {
            Biome::Oasis => TREE_PALM,
            // cedar country: conifer with the odd tall broadleaf in the gullies
            Biome::Pine | Biome::Alpine => [TREE_CONIFER, TREE_CONIFER, TREE_BROADLEAF_TALL, TREE_CONIFER][roll % 4],
            // broadleaf woodland is BROADLEAF; it used to render as pine, which
            // is why every temperate map looked like the same conifer plantation
            Biome::Forest => [TREE_BROADLEAF, TREE_BROADLEAF_TALL, TREE_BROADLEAF, TREE_CONIFER][roll % 4],
            Biome::OliveGrove | Biome::Scrub => [TREE_OLIVE, TREE_OLIVE, TREE_BROADLEAF][roll % 3],
            Biome::Savanna => [TREE_OLIVE, TREE_BROADLEAF, TREE_OLIVE][roll % 3],
            Biome::Marsh => [TREE_BROADLEAF, TREE_BROADLEAF_TALL][roll % 2],
            Biome::Steppe | Biome::Desert | Biome::Dunes | Biome::Sand | Biome::Hills
            | Biome::Hammada | Biome::Wadi => TREE_OLIVE,
            _ => [TREE_BROADLEAF, TREE_BROADLEAF_TALL, TREE_BROADLEAF, TREE_CONIFER][roll % 4],
        },
        ResourceType::Food => match biome {
            Biome::Forest | Biome::Pine => [FOOD_BOAR, FOOD_BERRY, FOOD_BOAR, FOOD_DEER][roll % 4],
            Biome::Oasis => [FOOD_BERRY, FOOD_DEER_GRAZING][roll % 2],
            Biome::Scrub => [FOOD_BERRY, FOOD_BERRY, FOOD_DEER][roll % 3],
            Biome::Marsh => [FOOD_BOAR, FOOD_BERRY][roll % 2],
            // the great herds of the dry grass
            Biome::Savanna => [FOOD_DEER, FOOD_DEER_GRAZING, FOOD_DEER, FOOD_BOAR][roll % 4],
            _ => [FOOD_DEER, FOOD_DEER_GRAZING, FOOD_BOAR, FOOD_BERRY][roll % 4],
        },
        _ => roll % len,
    };
    idx.min(len - 1)
}

/// Reconcile every sim row into a render tree. Shared handles per (mesh,
/// material) mean Bevy batches each kind×team into one instanced draw.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_render(
    mut commands: Commands,
    (mut assets, mut meshes): (ResMut<RenderAssets>, ResMut<Assets<Mesh>>),
    mut rmats: ResMut<RenderMaterials>,
    mut mats: ResMut<Assets<SurfaceMaterial>>,
    mut map: ResMut<RenderMap>,
    field: Res<HeightField>,
    selection: Res<Selection>,
    cam_state: Res<CameraState>,
    time: Res<Time>,
    world_cfg: Res<WorldConfig>,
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
    mut q_roots: Query<
        (&mut Lerp, &mut Visibility, &mut Transform, Option<&mut AnimState>, Option<&mut DamageState>),
        With<RenderRoot>,
    >,
    mut q_bodies: Query<
        (&ChildOf, &UnitBody, &mut Visibility, &mut MeshMaterial3d<SurfaceMaterial>),
        (Without<RenderRoot>, Without<SelRing>, Without<RoutFlag>),
    >,
    (mut q_rings, mut q_routs, mut q_animals, mut q_crops, q_node_scale, mut prop_grid, q_field_ids): (
        Query<(&ChildOf, &mut Visibility), (With<SelRing>, Without<RenderRoot>)>,
        Query<(&ChildOf, &mut Visibility), (With<RoutFlag>, Without<RenderRoot>, Without<SelRing>)>,
        Query<&mut AnimalNode>,
        Query<&mut CropField>,
        Query<&NodeBaseScale>,
        ResMut<crate::PropGrid>,
        Query<(&GameId, &FieldOf)>,
    ),
) {
    let owner_color: HashMap<u64, u32> = q_players
        .iter()
        .map(|p| (p.player_id, PLAYER_COLORS[p.color as usize % PLAYER_COLORS.len()]))
        .collect();
    let owner_faction: HashMap<u64, saladin_sim::Faction> =
        q_players.iter().map(|p| (p.player_id, p.faction)).collect();
    let owner_mask: HashMap<u64, u64> =
        q_players.iter().map(|p| (p.player_id, p.tech_mask)).collect();
    let impostor = cam_state.view_size >= IMPOSTOR_VIEW_SIZE;
    let now = time.elapsed_secs();

    let mut seen: HashSet<u64> = HashSet::new();
    // per-root info gathered for the child passes
    let mut unit_state: HashMap<Entity, (u32, bool, bool, UnitKind)> = HashMap::new(); // (color, selected, routing, kind)
    // Sown fields (so a man cutting wheat is told apart from one gutting a deer)
    // and the plots they belong to (so a man tending one is told apart from a
    // man raising a wall). One archetype-filtered query, a handful of rows.
    let mut sown: HashSet<u64> = HashSet::new();
    let mut plots: HashSet<u64> = HashSet::new();
    for (g, f) in &q_field_ids {
        sown.insert(g.0);
        plots.insert(f.0);
    }

    for (gid, pos, unit, bld, node, owner, field_of, crop) in &q_sim {
        let x = pos.pos.x.to_num::<f32>();
        let z = pos.pos.y.to_num::<f32>();
        let ground = bed_height_at(&field, x, z);
        let team = owner.and_then(|o| owner_color.get(&o.0).copied());

        if let Some(u) = unit {
            seen.insert(gid.0);
            let selected = selection.contains(&gid.0);
            let color = team.unwrap_or(0xdddddd);
            let faction = owner
                .and_then(|o| owner_faction.get(&o.0).copied())
                .unwrap_or(saladin_sim::Faction::Ayyubid);
            let yaw = heading_yaw(u.heading);
            let afloat = unit_def(u.kind).afloat();
            let world = if afloat {
                Vec3::new(x, float_y(&field, world_cfg.seed, x, z), z)
            } else {
                Vec3::new(x, ground, z)
            };
            let root = *map.0.entry(gid.0).or_insert_with(|| {
                spawn_unit_tree(
                    &mut commands,
                    &mut assets,
                    &mut meshes,
                    &mut rmats,
                    &mut mats,
                    gid.0,
                    u.kind,
                    faction,
                    color,
                    world,
                )
            });
            if let Ok((mut lerp, mut vis, _, anim, _)) = q_roots.get_mut(root) {
                lerp.target = world;
                // a hull has no step to bounce on — its heave is the sea's, and
                // the animator owns it
                lerp.hop = u.has_target && !afloat && !matches!(u.kind, UnitKind::Knight | UnitKind::HorseArcher | UnitKind::Mamluk);
                lerp.yaw = yaw;
                *vis = if u.garrisoned_in != 0 { Visibility::Hidden } else { Visibility::Inherited };
                if let Some(mut anim) = anim {
                    let def = unit_def(u.kind);
                    anim.moving = u.has_target;
                    anim.combat = u.attack_target != 0;
                    anim.attack_cd = u.attack_cd;
                    anim.engaged = u.attack_target != 0 && !u.has_target;
                    anim.braced = def.brace && !u.has_target;
                    anim.charging = def.charge_mult > saladin_sim::Fx::ONE
                        && u.charge_cd == 0
                        && u.has_target
                        && (u.attack_target != 0
                            || u.order == saladin_protocol::ORDER_ATTACK
                            || u.order == saladin_protocol::ORDER_ATTACK_MOVE);
                    anim.routing = u.routing;
                    anim.harvest = u.gather_state == saladin_sim::GatherState::Harvesting;
                    // carry_type identifies the node being worked while
                    // harvesting — picks the tool + swing cycle. STICKY: the
                    // sim flaps Harvesting<->ToResource at node edges, so the
                    // last activity is kept between bursts (the tool stays in
                    // hand on the dropoff walk instead of blinking)
                    if anim.harvest {
                        anim.activity = match u.carry_type {
                            ResourceType::Wood => Activity::Chop,
                            ResourceType::Stone | ResourceType::Gold => Activity::Mine,
                            ResourceType::Food if sown.contains(&u.target_node) => Activity::Reap,
                            ResourceType::Food => Activity::Forage,
                        };
                        anim.work_until = now + 0.35;
                    } else if u.gather_state == saladin_sim::GatherState::Constructing
                        && !u.has_target
                        && plots.contains(&u.job_site)
                    {
                        // A hand tending a crop is `Constructing` in the sim, so
                        // he raises no harvest flag and would stand to attention
                        // in his own furrows. `work_until` alone gives him the
                        // pose without telling `crowd_sfx` a sickle just fell.
                        anim.activity = Activity::Tend;
                        anim.work_until = now + 0.35;
                    } else if u.gather_state == saladin_sim::GatherState::Idle {
                        anim.activity = Activity::None;
                        anim.work_until = 0.0;
                    }
                    // sack rule is the sim's own: loaded or not. The sim
                    // holds carrying at 0 for the whole harvest and sets it
                    // once for the dropoff walk — no strobing possible.
                    anim.carrying = u.carrying > 0;
                }
            }
            unit_state.insert(root, (color, selected, u.routing, u.kind));
        } else if let Some(b) = bld {
            seen.insert(gid.0);
            let world = Vec3::new(x, ground, z);
            let faction = owner
                .and_then(|o| owner_faction.get(&o.0).copied())
                .unwrap_or(saladin_sim::Faction::Ayyubid);
            if !map.0.contains_key(&gid.0) && !prop_grid.0.is_empty() {
                // scatter dressing does not survive a foundation being poured.
                // Models overhang their footprint, so anything bigger than a
                // hut clears the ring around it too.
                let fp = building_def(b.kind).footprint;
                let pad = if fp > 1 { 1 } else { 0 };
                let (cx, cz) = (x as i32, z as i32);
                let r = fp / 2 + pad;
                for tz in cz - r..=cz + r {
                    for tx in cx - r..=cx + r {
                        for e in prop_grid.0.remove(&tile_key(tx, tz)).unwrap_or_default() {
                            commands.entity(e).despawn();
                        }
                    }
                }
            }
            let mask = owner.and_then(|o| owner_mask.get(&o.0).copied()).unwrap_or(0);
            let root = *map.0.entry(gid.0).or_insert_with(|| {
                let mat = rmats.tint_mat(&mut mats, team.unwrap_or(0x9c958a));
                let def = effective_building_def(b.kind, mask);
                commands
                    .spawn((
                        RenderRoot(gid.0),
                        Mesh3d(assets.team_building(&mut meshes, b.kind, faction, team.unwrap_or(0x9c958a))),
                        MeshMaterial3d(mat),
                        Transform::from_translation(world),
                        Lerp { target: world, yaw: 0.0, bob_phase: 0.0, turn: false, hop: false },
                        BuiltAs { kind: b.kind },
                        super::launch::LaunchSites(assets.building_launches[b.kind as usize*2+faction as usize].clone()),
                        DamageState {
                            ratio: 1.0,
                            span: def.footprint as f32 * 0.55,
                            roof: def.height.to_num::<f32>(),
                            acc: [0.0; 2],
                            applied: 0,
                        },
                    ))
                    .id()
            });
            if let Ok((mut lerp, _, mut tf, _, dmg)) = q_roots.get_mut(root) {
                lerp.target = world;
                tf.translation = world; // buildings snap
                if let Some(mut dmg) = dmg {
                    // masonry retro-applies to standing buildings, so a teched
                    // hall reads above 1.0 against the base def
                    let max = effective_building_def(b.kind, mask).max_hp.max(1);
                    dmg.ratio = b.hp as f32 / max as f32;
                }
                // player-chosen quarter-turn facing (rides the Build command);
                // walls stay unrotated — connectivity arms carry direction
                let yaw = pos.facing.to_num::<f32>();
                if b.kind != BuildingKind::Wall && yaw != 0.0 {
                    lerp.yaw = yaw;
                    tf.rotation = Quat::from_rotation_y(yaw);
                }
            }
        } else if let (Some(n), Some(f)) = (node, field_of) {
            // A FARM'S CROP. Not wild game: no biome variant roll, no wander
            // brain, no carcass. It is the plot's own five-stage mesh, squared
            // to the furrows the building lays down.
            seen.insert(gid.0);
            let world = Vec3::new(x, ground, z);
            let c = crop.copied().unwrap_or_default();
            let root = *map.0.entry(gid.0).or_insert_with(|| {
                let mut mirror = CropField {
                    remaining: n.remaining,
                    cap: n.cap,
                    ripe: c.ripe,
                    standing: c.standing,
                    stage: crate::render::models::props::CROP_STUBBLE,
                };
                mirror.stage = crop_stage(&mirror);
                // the crop grows in ROWS, so it has to share the plot's yaw —
                // the field row carries none of its own (facing: ZERO)
                let yaw = q_sim
                    .iter()
                    .find(|(g, _, _, b, ..)| g.0 == f.0 && b.is_some())
                    .map(|(_, p, ..)| p.facing.to_num::<f32>())
                    .unwrap_or(0.0);
                commands
                    .spawn((
                        RenderRoot(gid.0),
                        NodeBaseScale(Vec3::ONE),
                        Mesh3d(assets.crop_stages[mirror.stage].clone()),
                        MeshMaterial3d(rmats.node[&ResourceType::Food].clone()),
                        Transform::from_translation(world)
                            .with_rotation(Quat::from_rotation_y(yaw))
                            .with_scale(Vec3::new(
                                1.0,
                                crop_rise(mirror.stage, n.remaining, n.cap),
                                1.0,
                            )),
                        Lerp { target: world, yaw, bob_phase: 0.0, turn: false, hop: false },
                        mirror,
                    ))
                    .id()
            });
            if let Ok(mut mirror) = q_crops.get_mut(root) {
                mirror.remaining = n.remaining;
                mirror.cap = n.cap;
                mirror.ripe = c.ripe;
                mirror.standing = c.standing;
            }
            if let Ok((_, _, mut tf, _, _)) = q_roots.get_mut(root) {
                tf.translation = world;
            }
        } else if let Some(n) = node {
            seen.insert(gid.0);
            // A fishery is whatever the SIM calls water, not whatever the render
            // heightfield happens to dip below zero. Those two disagree — the
            // mesh keyed off render height drew schools with ripple rings on
            // walkable ground, and the sim's own predicate is the one the
            // gather rules, the hut aura and `node_reachable` already use.
            let fishy = n.res_type == ResourceType::Food
                && saladin_sim::is_sailable(world_cfg.seed, x as i32, z as i32);
            let world =
                if fishy { Vec3::new(x, saladin_sim::water_surface_at(world_cfg.seed, saladin_sim::Fx::from_num(x), saladin_sim::Fx::from_num(z)).map_or(ground, |y|y.to_num::<f32>()), z) } else { Vec3::new(x, ground, z) };
            let root = *map.0.entry(gid.0).or_insert_with(|| {
                use crate::render::models::props::*;
                // GameIds are handed out sequentially, so anything derived from
                // one makes a whole patch share a variant and a facing. Species,
                // yaw and girth all read the TILE instead.
                let stream = |salt: u32| {
                    hash2(x as i32, z as i32, mix_seed(world_cfg.seed as u32, salt) as u64).to_num::<f32>()
                };
                let variants = &assets.nodes[&n.res_type];
                let roll = (stream(0x3b17) * 997.0) as usize;
                let idx = node_variant(n.res_type, world_cfg.seed, x, z, roll, variants.len());
                // Deep water carries the offshore rule's fishery: 2.5x the stock
                // of a shelf school and drawn as the bigger boil.
                let deep = fishy
                    && saladin_sim::sample_terrain(
                        world_cfg.seed,
                        saladin_sim::Fx::from_num(x),
                        saladin_sim::Fx::from_num(z),
                    )
                    .biome
                        == saladin_sim::Biome::DeepWater;
                let mesh = match (fishy, deep) {
                    (true, true) => assets.fish_shoal.clone(),
                    (true, false) => assets.fish_node.clone(),
                    _ => variants[idx].clone(),
                };
                let yaw = stream(0x7071) * std::f32::consts::TAU;
                // mineral outcrops settle INTO the slope: slightly embedded,
                // tilted most of the way onto the surface normal — never
                // perched flat on a hillside
                let mineral = matches!(n.res_type, ResourceType::Stone | ResourceType::Gold);
                let (pos, rot) = if mineral {
                    let nrm = crate::terrain::normal_at(&field, x, z);
                    let lean = Quat::from_rotation_arc(Vec3::Y, Vec3::Y.lerp(nrm, 0.75).normalize());
                    (world - Vec3::Y * 0.04, lean * Quat::from_rotation_y(yaw))
                } else {
                    (world - Vec3::Y * 0.01, Quat::from_rotation_y(yaw))
                };
                // Every tree the same height reads as a plantation: a wood wants
                // saplings and veterans, and girth has to vary apart from height
                // or they are one mesh at N sizes.
                let spread = match n.res_type {
                    ResourceType::Wood => 0.45,
                    ResourceType::Food => 0.12,
                    _ => 0.18,
                };
                let base = Vec3::new(
                    1.0 + (stream(0x5231) - 0.5) * spread * 1.2,
                    1.0 + (stream(0x5117) - 0.5) * spread * 2.0,
                    1.0 + (stream(0x5231) - 0.5) * spread * 1.2,
                );
                let mut e = commands.spawn((
                    RenderRoot(gid.0),
                    NodeBaseScale(base),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(rmats.node[&n.res_type].clone()),
                    Transform::from_translation(pos)
                        .with_rotation(rot)
                        .with_scale(base * node_scale(n.remaining, n.cap)),
                    Lerp { target: pos, yaw, bob_phase: 0.0, turn: false, hop: false },
                ));
                if fishy {
                    if let Some(info)=assets.morphs.entry(mesh.id()).or_insert_with(||meshes.get(&mesh).and_then(super::deform::info)) {
                        e.insert((bevy::mesh::morph::MeshMorphWeights::Value { weights:vec![0.0;info.targets] },info.bounds));
                    }
                    e.insert(FishNode { base_y: pos.y, phase: (gid.0 % 628) as f32 * 0.01 });
                }
                // Land game animals get a wander/graze/carcass brain.
                if n.res_type == ResourceType::Food
                    && !fishy
                    && matches!(idx, FOOD_DEER | FOOD_BOAR | FOOD_DEER_GRAZING)
                {
                    let species = if idx == FOOD_BOAR {
                        super::animal_render::AnimalSpecies::Boar
                    } else {
                        super::animal_render::AnimalSpecies::Deer
                    };
                    e.insert(AnimalNode::new(gid.0, species, world, n.remaining, n.cap));
                }
                e.id()
            });
            let base = q_node_scale.get(root).map(|b| b.0).unwrap_or(Vec3::ONE);
            if let Ok((_, _, mut tf, _, _)) = q_roots.get_mut(root) {
                tf.scale = base * node_scale(n.remaining, n.cap);
            }
            if let Ok(mut animal) = q_animals.get_mut(root) {
                animal.remaining = n.remaining;
            } else if let Ok((_, _, mut tf, _, _)) = q_roots.get_mut(root) {
                // static nodes snap to the sim position (same embed the spawn
                // used — snapping to raw `world` would pop minerals back out
                // of the slope); animals own their pose
                let embed = if matches!(n.res_type, ResourceType::Stone | ResourceType::Gold) {
                    0.04
                } else {
                    0.01
                };
                tf.translation = world - Vec3::Y * embed;
            }
        }
    }

    // child passes: body material + impostor LOD visibility, ring + rout
    for (child_of, body, mut vis, mut mat) in &mut q_bodies {
        let Some(&(color, selected, _routing, _)) = unit_state.get(&child_of.parent()) else { continue };
        let want = rmats.unit_mat(&mut mats, color, selected);
        if mat.0 != want {
            mat.0 = want;
        }
        if body.sack {
            // near-zoom visibility owned by the animator (carrying flag)
            if impostor && *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        }
        let show = body.impostor_part == impostor;
        let want_vis = if show { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want_vis {
            *vis = want_vis;
        }
    }
    for (child_of, mut vis) in &mut q_rings {
        let on = unit_state.get(&child_of.parent()).map(|s| s.1).unwrap_or(false);
        *vis = if on { Visibility::Inherited } else { Visibility::Hidden };
    }
    for (child_of, mut vis) in &mut q_routs {
        let on = unit_state.get(&child_of.parent()).map(|s| s.2).unwrap_or(false);
        *vis = if on { Visibility::Inherited } else { Visibility::Hidden };
    }

    // cleanup: dead rows play a render-only death (units tip over, buildings
    // and nodes sink) instead of popping out of existence
    let gone: Vec<u64> = map.0.keys().copied().filter(|id| !seen.contains(id)).collect();
    for id in gone {
        if let Some(e) = map.0.remove(&id) {
            let (fall, rubble) = q_roots
                .get(e)
                .map(|(_, _, _, anim, dmg)| {
                    (anim.is_some(), dmg.map(|d| (d.span * 1.4).max(0.9)).unwrap_or(0.0))
                })
                .unwrap_or((false, 0.0));
            commands
                .entity(e)
                .remove::<(Lerp, AnimState, AnimalNode, CropField)>()
                .insert(Dying { t: 0.0, fall, rubble });
        }
    }
}

/// Render-only death throes: tip forward (units), then sink under the
/// terrain and despawn. Sim rows are already gone; this is pure cosmetics.
#[derive(Component)]
pub struct Dying {
    pub t: f32,
    pub fall: bool,
    /// >0 = a destroyed building: swap to the rubble pile at this scale and
    /// linger before sinking.
    pub rubble: f32,
}

/// Building health mirrored for staged damage FX: light smoke under 75%,
/// dark smoke under 50%, flames join under 25%.
#[derive(Component)]
pub struct DamageState {
    pub ratio: f32,
    pub span: f32,
    pub roof: f32,
    /// spawn-accumulator phases (smoke, flame)
    pub acc: [f32; 2],
    /// highest damage-dressing stage applied (1 = scorch, 2 = rubble+beams)
    pub applied: u8,
}

/// Short-lived cosmetic particle (smoke puff / flame tongue).
#[derive(Component)]
pub struct Particle {
    pub vel: Vec3,
    pub age: f32,
    pub life: f32,
    pub base: f32,
}

/// Emit smoke/flame from damaged buildings at a rate scaled by missing HP.
pub fn building_damage_fx(
    time: Res<Time>,
    mut commands: Commands,
    assets: Res<RenderAssets>,
    rmats: Res<RenderMaterials>,
    mut q: Query<(Entity, &mut DamageState, &Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut d, tf) in &mut q {
        if d.ratio >= 0.75 {
            continue;
        }
        // Damage dressing: stamp scorch marks at 50%, strew rubble + snapped
        // beams at 25%. Children of the root, so they collapse with it.
        let want_stage = dressing_stage(d.ratio);
        if want_stage > d.applied {
            let from = d.applied;
            d.applied = want_stage;
            let span = d.span;
            let salt0 = tf.translation.x * 3.3 + tf.translation.z * 9.1;
            let h01 = |k: f32| ((k * 43758.5453).sin() * 0.5 + 0.5).abs();
            let mat = rmats.node[&ResourceType::Stone].clone();
            commands.entity(entity).with_children(|p| {
                if from < 1 && want_stage >= 1 {
                    for i in 0..3 {
                        let k = salt0 + i as f32 * 2.7;
                        let ang = h01(k) * std::f32::consts::TAU;
                        p.spawn((
                            DamageDressing,
                            Mesh3d(assets.scorch.clone()),
                            MeshMaterial3d(mat.clone()),
                            Transform::from_xyz(ang.cos() * span * 0.8, 0.06 + h01(k + 1.0) * 0.2, ang.sin() * span * 0.8)
                                .with_rotation(Quat::from_rotation_y(ang))
                                .with_scale(Vec3::splat(0.8 + span * 0.4)),
                        ));
                    }
                }
                if want_stage >= 2 {
                    for i in 0..3 {
                        let k = salt0 + 31.7 + i as f32 * 3.9;
                        let ang = h01(k) * std::f32::consts::TAU;
                        p.spawn((
                            DamageDressing,
                            Mesh3d(assets.rubble_chunk.clone()),
                            MeshMaterial3d(mat.clone()),
                            Transform::from_xyz(ang.cos() * span * 1.05, 0.02, ang.sin() * span * 1.05)
                                .with_rotation(Quat::from_rotation_y(h01(k + 5.0) * std::f32::consts::TAU))
                                .with_scale(Vec3::splat(0.9 + span * 0.3)),
                        ));
                    }
                }
            });
        }
        let heavy = d.ratio < 0.25;
        let smoke_rate = if heavy { 3.0 } else if d.ratio < 0.5 { 1.6 } else { 0.7 };
        let flame_rate = if heavy { 1.6 } else if d.ratio < 0.5 { 0.5 } else { 0.0 };
        // deterministic-ish jitter from the spawn position
        let salt = tf.translation.x * 12.9898 + tf.translation.z * 78.233;
        let h01 = |k: f32| ((k * 43758.5453).sin() * 0.5 + 0.5).abs();
        for (slot, rate) in [(0usize, smoke_rate), (1usize, flame_rate)] {
            if rate <= 0.0 {
                continue;
            }
            d.acc[slot] += rate * dt;
            while d.acc[slot] >= 1.0 {
                d.acc[slot] -= 1.0;
                let k = salt + time.elapsed_secs() + slot as f32 * 17.7 + d.acc[slot];
                let off = Vec3::new(
                    (h01(k) - 0.5) * d.span,
                    d.roof * (0.8 + 0.4 * h01(k + 1.3)),
                    (h01(k + 2.6) - 0.5) * d.span,
                );
                if slot == 0 {
                    let mat = if d.ratio < 0.5 { rmats.smoke_dark.clone() } else { rmats.smoke_light.clone() };
                    commands.spawn((
                        Particle {
                            vel: Vec3::new((h01(k + 3.1) - 0.5) * 0.3, 1.4 + h01(k + 4.7) * 0.5, (h01(k + 5.9) - 0.5) * 0.3),
                            age: 0.0,
                            life: 2.0 + h01(k + 6.2) * 0.8,
                            base: 0.24 + h01(k + 7.9) * 0.18,
                        },
                        Mesh3d(assets.puff.clone()),
                        MeshMaterial3d(mat),
                        Transform::from_translation(tf.translation + off).with_scale(Vec3::splat(0.01)),
                    ));
                } else {
                    commands.spawn((
                        Particle {
                            vel: Vec3::new(0.0, 0.25, 0.0),
                            age: 0.0,
                            life: 0.5 + h01(k + 8.3) * 0.3,
                            base: 0.26 + h01(k + 9.1) * 0.18,
                        },
                        Mesh3d(assets.flame.clone()),
                        MeshMaterial3d(rmats.flame.clone()),
                        Transform::from_translation(tf.translation + off * Vec3::new(1.0, 0.5, 1.0))
                            .with_scale(Vec3::splat(0.01)),
                    ));
                }
            }
        }
    }
}

/// Radians per second the reaping arm sweeps at. The chaff has to come off ON
/// the stroke, so `animate_units` and `field_work_fx` MUST read the same clock —
/// they each carried their own copy of it, which is a detachment waiting for
/// whichever one is tuned first.
const REAP_SWING: f32 = 2.6;

/// Whether a sickle stroke completed in the last `dt`, and which way the blade
/// was travelling. A scythe cuts going out AND coming back, so it is the HALF
/// cycle of `REAP_SWING`, not the full one.
fn reap_stroke(tp: f32, dt: f32) -> Option<f32> {
    let phase = |x: f32| (x * REAP_SWING) / std::f32::consts::PI;
    let now = phase(tp);
    (now.floor() > phase(tp - dt).floor()).then(|| if now as i32 % 2 == 0 { 1.0 } else { -1.0 })
}

/// Chaff off a sickle stroke. A completed healthy farm emitted no particle, no
/// bar, no ring and no number — nothing on it moved except the peasant standing
/// in it. The burst rides the reaping arm's own sweep clock, so the straw comes
/// off ON the stroke rather than on a timer of its own.
pub fn field_work_fx(
    time: Res<Time>,
    mut commands: Commands,
    assets: Res<RenderAssets>,
    rmats: Res<RenderMaterials>,
    cam_state: Res<CameraState>,
    q: Query<(&AnimState, &Transform)>,
) {
    // Tighter than the impostor cutoff on purpose. Every fleck is its own
    // alpha-blended draw, and a field of reapers is the one place they come in
    // crowds: measured, three flecks a stroke at the impostor range cost 2.5 ms
    // a frame on a farm-heavy shot, which is not what a cosmetic buys.
    if cam_state.view_size >= CHAFF_VIEW_SIZE {
        return;
    }
    let t = time.elapsed_secs();
    let dt = time.delta_secs();
    for (anim, tf) in &q {
        if anim.activity != Activity::Reap || !(anim.harvest || t < anim.work_until) {
            continue;
        }
        let Some(dir) = reap_stroke(t + anim.phase, dt) else { continue };
        let fwd = tf.rotation * Vec3::Z;
        let side = tf.rotation * Vec3::X;
        for i in 0..2 {
            let lean = (0.55 - i as f32 * 1.0) * dir;
            commands.spawn((
                Particle {
                    vel: fwd * 0.35 + side * lean + Vec3::Y * (0.75 + i as f32 * 0.1),
                    age: 0.0,
                    life: 0.4 + i as f32 * 0.08,
                    base: 0.13,
                },
                Mesh3d(assets.puff.clone()),
                MeshMaterial3d(rmats.chaff.clone()),
                // clear of the standing crop: it comes off the blade, not out
                // of the soil, and the stalks are drawn over the man's shins
                Transform::from_translation(tf.translation + fwd * 0.3 + Vec3::Y * 0.5)
                    .with_scale(Vec3::splat(0.01)),
            ));
        }
    }
}

/// Rise, swell, shrink out, die.
pub fn tick_particles(
    time: Res<Time>,
    mut commands: Commands,
    mut q: Query<(Entity, &mut Particle, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (e, mut p, mut tf) in &mut q {
        p.age += dt;
        if p.age >= p.life {
            commands.entity(e).despawn();
            continue;
        }
        tf.translation += p.vel * dt;
        let k = (p.age / p.life) * std::f32::consts::PI;
        tf.scale = Vec3::splat((p.base * k.sin()).max(0.01));
    }
}

fn ease_out(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    1.0 - (1.0 - k) * (1.0 - k)
}

fn work_tool_transform(activity: Activity, height: f32) -> Transform {
    let angle = if activity.tool() == Activity::Forage { std::f32::consts::FRAC_PI_2 + 0.3 } else { 0.5 };
    Transform::from_xyz(0.0, -height * 0.38, 0.0)
        .with_rotation(Quat::from_rotation_x(angle))
}

pub fn animate_dying(
    time: Res<Time>,
    mut commands: Commands,
    assets: Res<RenderAssets>,
    mut q: Query<(Entity, &mut Dying, &mut Transform, Option<&mut Mesh3d>)>,
) {
    let dt = time.delta_secs();
    for (e, mut d, mut tf, mesh) in &mut q {
        let prev = d.t;
        // destroyed buildings collapse into a rubble pile that lingers
        if d.rubble > 0.0 && prev == 0.0 {
            if let Some(mut mesh) = mesh {
                mesh.0 = assets.rubble_pile.clone();
                tf.scale = Vec3::splat(d.rubble);
                commands.entity(e).despawn_related::<Children>();
            }
        }
        d.t += dt;
        if d.fall {
            // incremental local pitch so the unit falls along its facing
            let pitch = |t: f32| -1.5 * ease_out(t / 0.45);
            tf.rotate_local_x(pitch(d.t) - pitch(prev));
        }
        let (sink_at, end) = if d.rubble > 0.0 { (4.0, 7.0) } else { (0.7, 2.0) };
        if d.t > sink_at {
            tf.translation.y -= 0.55 * dt;
        }
        if d.t > end {
            commands.entity(e).despawn();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_unit_tree(
    commands: &mut Commands,
    assets: &mut RenderAssets,
    meshes: &mut Assets<Mesh>,
    rmats: &mut RenderMaterials,
    mats: &mut Assets<SurfaceMaterial>,
    id: u64,
    kind: UnitKind,
    faction: saladin_sim::Faction,
    color: u32,
    world: Vec3,
) -> Entity {
    let def = unit_def(kind);
    let h = def.height.to_num::<f32>();
    let r = def.radius.to_num::<f32>();
    let mat = rmats.unit_mat(mats, color, false);
    let rig = assets.team_rig(meshes, kind, faction, color);
    let impostor_mesh = assets.team_impostor(meshes, kind, color);
    let shapes = assets.pick_bounds.entry(kind as usize*2+faction as usize)
        .or_insert_with(||super::picking::mesh_bounds(&rig,meshes));
    let mut picks = Vec::with_capacity(shapes.len());


    let mounted = super::mounted::MountedRig::from_parts(kind, &rig, meshes);
    let humanoid = if mounted.is_none() { super::humanoid::HumanoidRig::from_parts(kind, &rig) } else { None };
    let phase = (id % 1000) as f32 / 1000.0 * std::f32::consts::TAU;
    let root = commands
        .spawn((
            RenderRoot(id),
            Transform::from_translation(world),
            Visibility::Inherited,
            Lerp { target: world, yaw: 0.0, bob_phase: phase, turn: true, hop: false },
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
                phase,
                stride: unit_def(kind).speed.to_num::<f32>(),
            },
        ))
        .with_children(|p| {
            for part in rig {
                let mut e = p.spawn((
                    UnitBody { group: part.group, pivot: part.pivot, impostor_part: false, sack: false },
                    Mesh3d(part.mesh.clone()),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_translation(part.pivot),
                ));
                if let Some(launch)=part.launch { e.insert(launch); }
                if let Some(info)=assets.morphs.entry(part.mesh.id()).or_insert_with(||meshes.get(&part.mesh).and_then(super::deform::info)) {
                    e.insert((bevy::mesh::morph::MeshMorphWeights::Value {weights:vec![0.0;info.targets]},info.bounds,super::deform::DeformState::default()));
                }
                if let Some((_,bounds))=shapes.iter().find(|(group,_)|*group==part.group) {
                    picks.push((e.id(),*bounds));
                }
                // peasant right hand carries the activity tools — children of
                // the arm so they swing with it; visibility owned by
                // update_tool_visibility (matching activity only)
                if kind == UnitKind::Peasant
                    && part.group == crate::render::models::RigGroup::ArmR
                    && assets.tools.len() == 3
                {
                    e.with_children(|arm| {
                        for (i, act) in
                            [Activity::Chop, Activity::Mine, Activity::Forage].into_iter().enumerate()
                        {
                            arm.spawn((
                                ToolSlot(act),
                                Mesh3d(assets.tools[i].clone()),
                                MeshMaterial3d(mat.clone()),
                                work_tool_transform(act, h),
                                Visibility::Hidden,
                            ));
                        }
                    });
                }
            }
            if kind == UnitKind::Peasant {
                let def = unit_def(kind);
                let h = def.height.to_num::<f32>();
                let r = def.radius.to_num::<f32>();
                p.spawn((
                    UnitBody {
                        group: crate::render::models::RigGroup::Body,
                        pivot: Vec3::ZERO,
                        impostor_part: false,
                        sack: true,
                    },
                    Mesh3d(assets.carry_sack.clone()),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_xyz(0.0, h * 0.72, -r * 0.85),
                    Visibility::Hidden,
                ));
            }
            p.spawn((
                UnitBody {
                    group: crate::render::models::RigGroup::Body,
                    pivot: Vec3::ZERO,
                    impostor_part: true,
                    sack: false,
                },
                Mesh3d(impostor_mesh),
                MeshMaterial3d(mat),
                Visibility::Hidden,
            ));
            // A hull's `radius` is a SEPARATION number (the barge shares the
            // ram's on purpose), not a footprint: ringing a 2.5-long ferry at
            // 1.4 across draws a circle inside the boat.
            let ring_r =
                if def.afloat() { hull_dims(kind).0 * 1.15 } else { r.max(0.2) * 3.2 };
            p.spawn((
                SelRing,
                Mesh3d(assets.ring.clone()),
                MeshMaterial3d(rmats.ring.clone()),
                Transform::from_xyz(0.0, 0.05, 0.0).with_scale(Vec3::splat(ring_r)),
                Visibility::Hidden,
            ));
            if def.afloat() {
                let (len, beam) = hull_dims(kind);
                p.spawn((
                    Wake { beam: beam * 0.85, len: len * 0.55, grown: 0.0 },
                    Mesh3d(assets.wake.clone()),
                    MeshMaterial3d(rmats.wake.clone()),
                    Transform::from_xyz(0.0, 0.06, -len * 0.42).with_scale(Vec3::ZERO),
                    Visibility::Hidden,
                ));
            }
            p.spawn((
                RoutFlag,
                Mesh3d(assets.rout_quad.clone()),
                MeshMaterial3d(rmats.rout.clone()),
                Transform::from_xyz(0.0, h + r * 2.4 + 0.72, 0.0),
                Visibility::Hidden,
            ));
        })
        .id();
    commands.entity(root).insert(super::picking::UnitPickBounds(picks));
    if let Some(humanoid) = humanoid { commands.entity(root).insert(humanoid); }
    if let Some(mounted) = mounted { commands.entity(root).insert(mounted); }
    if matches!(kind, UnitKind::Ram | UnitKind::Mangonel) { commands.entity(root).insert(super::deform::MechanicalRig::default()); }
    root
}

/// Render yaw for a sim `heading`. The sim keeps facing as one of sixteen
/// compass points counter-clockwise from +X (no trig anywhere in lockstep);
/// models are authored forward = +Z, so the render yaw is a quarter turn minus
/// the compass angle.
///
/// This replaces deriving yaw from `has_target` and the move target, which was
/// wrong the moment a unit stopped to fight: combat clears the walk every
/// strike, so a man kept whatever heading he last WALKED in and swung at
/// enemies standing behind him.
pub fn heading_yaw(heading: u8) -> f32 {
    use std::f32::consts::{FRAC_PI_2, TAU};
    FRAC_PI_2 - (heading % saladin_sim::HEADINGS as u8) as f32 * TAU / saladin_sim::HEADINGS as f32
}

/// Procedural unit animation: walk leg-swing, melee/gather chop, ranged aim,
/// wheel spin, idle sway — all from `AnimState` flags + wall time, zero sim
/// involvement. Skipped entirely at impostor zoom.
pub fn animate_units(
    time: Res<Time>,
    cam_state: Res<CameraState>,
    field: Option<Res<HeightField>>,
    mut q_roots: Query<(&AnimState, &Children, Option<&Transform>, Option<&mut super::humanoid::HumanoidRig>, Option<&mut super::mounted::MountedRig>, Option<&mut super::deform::MechanicalRig>)>,
    mut q_parts: Query<(&UnitBody, &mut Transform, &mut Visibility), Without<AnimState>>,
    mut q_morphs: Query<(&mut bevy::mesh::morph::MeshMorphWeights, &mut super::deform::DeformState)>,
) {
    use crate::render::models::RigGroup as G;
    if cam_state.view_size >= IMPOSTOR_VIEW_SIZE {
        return;
    }
    let t = time.elapsed_secs();
    // pose targets ease in — sim state flips (walk<->chop<->idle) otherwise
    // snap limbs to a new pose in one frame and read as flicker
    let ease = (16.0 * time.delta_secs()).min(1.0);
    for (anim, children, root_transform, humanoid, mounted_rig, mechanism) in &mut q_roots {
        let tp = t + anim.phase;
        // A HULL. Everything it owns is one `Body` part pivoted at the origin,
        // which is the waterline: the whole boat heaves and rolls about the
        // water it floats in, and the root's Y is pinned there by `float_y`.
        if unit_def(anim.kind).afloat() {
            let heave = (tp * 0.9).sin() * 0.028 + (tp * 1.9).sin() * 0.009;
            let roll = (tp * 0.72).sin() * 0.055 + (tp * 1.6 + 0.6).sin() * 0.02;
            // under way she squats by the stern and holds a little lee list
            let pitch = (tp * 1.15 + 1.0).sin() * 0.028 + if anim.moving { 0.05 } else { 0.0 };
            let pose = Quat::from_rotation_z(roll) * Quat::from_rotation_x(-pitch);
            for child in children.iter() {
                let Ok((body, mut tf, _)) = q_parts.get_mut(child) else { continue };
                if body.impostor_part {
                    continue;
                }
                tf.translation = body.pivot + Vec3::Y * heave;
                tf.rotation = tf.rotation.slerp(pose, ease);
                if let Ok((mut weights,mut state))=q_morphs.get_mut(child) {
                    let target=state.boat(t,anim.phase,anim.moving,anim.harvest,ease);
                    super::deform::apply(&mut weights,&target,ease);
                }
            }
            continue;
        }
        if let Some(mut mechanism) = mechanism {
            let pose = mechanism.advance(anim.kind,anim.attack_cd,anim.combat,t,root_transform.copied().unwrap_or_default());
            for child in children.iter() {
                let Ok((body,mut transform,_)) = q_parts.get_mut(child) else { continue };
                if body.impostor_part { continue; }
                transform.translation = body.pivot;
                if body.group.is_wheel() {
                    transform.rotation = Quat::from_rotation_x(pose.wheel);
                } else if body.group == G::ArmR {
                    if anim.kind == UnitKind::Mangonel {
                        transform.rotation = Quat::from_rotation_x(pose.angle);
                    }
                    if let Ok((mut weights,_)) = q_morphs.get_mut(child) {
                        super::deform::apply(&mut weights,&pose.weights,1.0);
                    } else if anim.kind == UnitKind::Ram {
                        transform.translation.z += pose.fallback_ram;
                    }
                }
            }
            continue;
        }
        if let Some(mut mounted) = mounted_rig {
            let pose = mounted.advance(anim,t,time.delta_secs(),root_transform.copied().unwrap_or_default(),field.as_deref());
            for child in children.iter() {
                let Ok((body, mut transform, _)) = q_parts.get_mut(child) else { continue };
                if !body.impostor_part && let Some(next) = pose.transform(body.group,body.pivot) { *transform=next; }
            }
            continue;
        }
        if let Some(mut humanoid) = humanoid {
            let pose = humanoid.advance(anim, t, ease);
            for child in children.iter() {
                let Ok((body, mut transform, _)) = q_parts.get_mut(child) else { continue };
                if !body.impostor_part && let Some(next) = pose.transform(body.group, body.pivot) {
                    *transform = next;
                }
            }
            continue;
        }
        let mounted = matches!(anim.kind, UnitKind::Knight | UnitKind::HorseArcher | UnitKind::Mamluk);
        // read the def, not a hand-kept list: the Mangonel became `ranged` and
        // three kinds were appended, and a stale list poses them wrong
        let ranged = unit_def(anim.kind).ranged;
        let stance = if anim.engaged && !mounted { 0.2 } else { 0.0 };
        // a charge is a gallop and a rout is a sprint — same legs, faster clock
        let urgency = if anim.routing {
            1.6
        } else if anim.charging {
            1.35
        } else {
            1.0
        };
        let gait = (3.5 + anim.stride * 2.4) * urgency;
        let walk = if anim.moving { (tp * gait).sin() } else { 0.0 };
        let swing_amp = (if mounted { 0.38 } else { 0.55 }) * if anim.routing { 1.4 } else { 1.0 };
        // chop / strike cycle: slow raise, sharp fall
        let strike = {
            let s = (tp * 4.0).sin();
            if s > 0.0 { s * s } else { 0.0 }
        };
        // debounced "working" — survives the sim's Harvesting<->ToResource
        // flapping at node edges
        let working = anim.harvest || t < anim.work_until;
        let stooped = anim.kind == UnitKind::Peasant && working && anim.activity.stooped();
        // foragers bow at the hips; arms must FOLLOW the bow (they're rig
        // siblings of the body, not children) or shoulders detach
        let bow = if stooped {
            // a man working a crop is bent further over than a berry-picker:
            // he is at the stalk, not reaching for fruit
            Quat::from_rotation_x(match anim.activity {
                Activity::Reap | Activity::Tend => 0.5,
                _ => 0.3,
            })
        } else if anim.routing || anim.charging {
            // broken men run bent, a lancer leans into the charge
            Quat::from_rotation_x(if anim.routing { 0.24 } else { 0.16 })
        } else {
            Quat::IDENTITY
        };
        let current_bow = if anim.kind == UnitKind::Peasant {
            children.iter().find_map(|child| {
                let (body, transform, _) = q_parts.get(child).ok()?;
                (body.group == G::Body && !body.impostor_part && !body.sack).then_some(transform.rotation)
            }).unwrap_or(Quat::IDENTITY)
        } else {
            Quat::IDENTITY
        };
        let next_bow = current_bow.slerp(bow, ease);
        let hip = Vec3::Y * unit_def(UnitKind::Peasant).height.to_num::<f32>() * 0.46;
        for child in children.iter() {
            let Ok((body, mut tf, mut vis)) = q_parts.get_mut(child) else { continue };
            if body.impostor_part {
                continue;
            }
            if body.sack {
                // visible exactly while loaded (sim: the whole dropoff walk)
                let want = if anim.carrying { Visibility::Inherited } else { Visibility::Hidden };
                if *vis != want {
                    *vis = want;
                }
                continue;
            }
            let rot = match body.group {
                G::Body => bow,
                // toe to toe: one foot forward, one back — a fighting stance
                // instead of a man standing to attention while he swings
                G::LegL => Quat::from_rotation_x(walk * swing_amp + stance),
                G::LegR => Quat::from_rotation_x(-walk * swing_amp - stance),
                // a rout is arms-down flight: no weapon pose survives it
                _ if anim.routing && matches!(body.group, G::ArmL | G::ArmR) => {
                    let side = if body.group == G::ArmL { 1.0 } else { -1.0 };
                    Quat::from_rotation_x(-walk * side * 0.9 - 0.2)
                }
                // set spears: the arm levels the shaft forward and STAYS there
                // while the sim counts this unit as braced
                G::ArmR if anim.braced && !anim.combat => Quat::from_rotation_x(1.2),
                G::ArmR => match anim.kind {
                    UnitKind::Ram => Quat::IDENTITY, // handled via translation below
                    UnitKind::Mangonel => {
                        if anim.combat {
                            Quat::from_rotation_x(strike * 1.25)
                        } else {
                            Quat::IDENTITY
                        }
                    }
                    _ if anim.combat && !ranged => {
                        Quat::from_rotation_x(0.35 - strike * 1.15)
                    }
                    // distinct work cycles per activity: woodcutting is a
                    // high overhead chop, mining a heavy low pick swing,
                    // foraging a slow reach toward the ground
                    _ if working && anim.activity != Activity::None => match anim.activity {
                        Activity::Mine => Quat::from_rotation_x(0.8 - strike * 1.5),
                        Activity::Forage => {
                            Quat::from_rotation_x(-0.65 - (tp * 2.1).sin() * 0.3)
                        }
                        // the sickle cuts SIDEWAYS: a low sweep across the
                        // stalks, not an overhead chop at a trunk
                        Activity::Reap => {
                            Quat::from_rotation_y((tp * REAP_SWING).sin() * 0.9)
                                * Quat::from_rotation_x(-0.85)
                        }
                        // tending is the same stoop at half the pace and a
                        // quarter of the reach: hoeing, not cutting
                        Activity::Tend => {
                            Quat::from_rotation_y((tp * 1.3).sin() * 0.35)
                                * Quat::from_rotation_x(-0.9 - (tp * 1.3).cos() * 0.2)
                        }
                        _ => Quat::from_rotation_x(0.3 - strike * 0.9),
                    },
                    // a levelled lance going in beats a walk swing
                    _ if anim.charging => Quat::from_rotation_x(1.05),
                    _ if anim.moving => Quat::from_rotation_x(-walk * 0.25),
                    _ => Quat::from_rotation_x((tp * 1.6).sin() * 0.06),
                },
                G::ArmL if anim.braced && !anim.combat => Quat::from_rotation_x(0.5),
                G::ArmL => {
                    if anim.combat && ranged {
                        // raise the bow/crossbow to aim
                        Quat::from_rotation_x(-0.45 - (tp * 3.0).sin().max(0.0) * 0.15)
                    } else if anim.moving {
                        Quat::from_rotation_x(walk * 0.25)
                    } else {
                        Quat::from_rotation_x((tp * 1.6 + 1.7).sin() * 0.06)
                    }
                }
                g if g.is_wheel() => {
                    if mounted {
                        // four horse legs in diagonal trot pairs at their own hips
                        if anim.moving {
                            let pair = if matches!(g, G::WheelFL | G::WheelBR) { 1.0 } else { -1.0 };
                            Quat::from_rotation_x((tp * (gait * 1.35)).sin() * 0.45 * pair)
                        } else {
                            Quat::IDENTITY
                        }
                    } else if anim.moving {
                        Quat::from_rotation_x(t * 5.0)
                    } else {
                        tf.rotation // freeze at current spoke angle
                    }
                }
                _ => Quat::IDENTITY,
            };
            if body.group == G::ArmR
                && anim.kind == UnitKind::Peasant
                && std::env::var("SALADIN_ANIM_DEBUG").is_ok()
            {
                let (axis, angle) = rot.to_axis_angle();
                eprintln!(
                    "t={t:.3} target={:.3} cur={:.3} axis_x={:.2} harvest={} act={:?} moving={} combat={}",
                    angle,
                    tf.rotation.to_axis_angle().1,
                    axis.x,
                    anim.harvest,
                    anim.activity,
                    anim.moving,
                    anim.combat
                );
            }
            if anim.kind == UnitKind::Peasant && matches!(body.group, G::Body | G::ArmL | G::ArmR) {
                tf.rotation = if body.group == G::Body {
                    next_bow
                } else {
                    next_bow * (current_bow.inverse() * tf.rotation).slerp(rot, ease)
                };
                tf.translation = hip + next_bow * (body.pivot - hip);
            } else {
                tf.rotation = tf.rotation.slerp(rot, ease);
            }
            // Ram: the slung beam jabs forward (+Z after the rig yaw) on attack.
            if anim.kind == UnitKind::Ram && body.group == G::ArmR {
                let jab = if anim.combat { strike * 0.45 } else { 0.0 };
                tf.translation = body.pivot + Vec3::new(0.0, 0.0, jab);
            }
        }
    }
}

/// Show the tool matching the peasant's current activity; hide the rest.
/// Tools are grandchildren of the rig root (children of the right arm), so
/// climb two parent hops to the AnimState.
pub fn update_tool_visibility(
    time: Res<Time>,
    q_roots: Query<&AnimState>,
    q_arms: Query<&ChildOf, With<UnitBody>>,
    mut q_tools: Query<(&ToolSlot, &ChildOf, &mut Visibility), Without<UnitBody>>,
) {
    let t = time.elapsed_secs();
    for (slot, child_of, mut vis) in &mut q_tools {
        let Ok(arm_parent) = q_arms.get(child_of.parent()) else { continue };
        let Ok(anim) = q_roots.get(arm_parent.parent()) else { continue };
        // shown while working AND on the carry walk, on the same debounced
        // clocks the animator uses — never blinks between swing bursts
        let working = anim.harvest || t < anim.work_until || anim.carrying;
        let want = if working && anim.activity.tool() == slot.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
    }
}

pub fn animate_crops(
    assets: Res<RenderAssets>,
    mut q: Query<(&mut CropField, &mut Mesh3d, &mut Transform)>,
) {
    for (mut c, mut mesh, mut tf) in &mut q {
        let stage = crop_stage(&c);
        if stage != c.stage {
            c.stage = stage;
            mesh.0 = assets.crop_stages[stage].clone();
        }
        let rise = crop_rise(stage, c.remaining, c.cap);
        if tf.scale.y != rise {
            tf.scale.y = rise;
        }
    }
}

/// The wake astern of every hull under way: one shared quad per boat, eased
/// out from nothing so a boat that stops does not leave a rectangle of foam
/// standing on the sea. Scale-only — the mesh and the material are shared, so
/// a hundred hulls are still one batch.
pub fn animate_wakes(
    time: Res<Time>,
    config: Res<WorldConfig>,
    q_roots: Query<(&AnimState, &Transform)>,
    mut q: Query<(&mut Wake, &ChildOf, &mut Transform, &mut Visibility), Without<AnimState>>,
) {
    let k = (2.6 * time.delta_secs()).min(1.0);
    for (mut w, child_of, mut tf, mut vis) in &mut q {
        // afloat is a RENDER fact here: the root is pinned to the waterline by
        // `float_y` exactly when the sim calls this tile water. A hull conjured
        // onto grass by a harness must not plough a wake through the sand.
        let want = q_roots
            .get(child_of.parent())
            .map(|(a, tf)| a.moving && saladin_sim::is_sailable(config.seed, tf.translation.x as i32, tf.translation.z as i32))
            .unwrap_or(false);
        w.grown += ((if want { 1.0 } else { 0.0 }) - w.grown) * k;
        let on = w.grown > 0.02;
        let want_vis = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want_vis {
            *vis = want_vis;
        }
        if on {
            // widens as she gathers way; the length is what actually reads
            tf.scale = Vec3::new(w.beam * (0.45 + w.grown * 0.55), 1.0, w.len * w.grown);
        }
    }
}

/// Fish schools idle: slow circling spin + gentle bob on the water.
pub fn animate_fish(time: Res<Time>, mut q: Query<(&FishNode, &mut Transform, Option<&mut bevy::mesh::morph::MeshMorphWeights>)>) {
    let t = time.elapsed_secs();
    for (f, mut tf, weights) in &mut q {
        if let Some(mut weights)=weights {
            let tail=(t*5.5+f.phase).sin();
            super::deform::apply(&mut weights,&[tail.max(0.0),(-tail).max(0.0)],1.0);
        }
        tf.rotation = Quat::from_rotation_y((t * 0.08 + f.phase) % std::f32::consts::TAU);
        tf.translation.y = f.base_y + ((t * 1.7 + f.phase).sin()) * 0.008;
    }
}

/// Ease roots toward their sim targets, apply yaw + idle bob (TS loop body).
pub fn interpolate(time: Res<Time>, mut q: Query<(&mut Transform, &Lerp), With<RenderRoot>>) {
    let k = (14.0 * time.delta_secs()).min(1.0);
    let bob_t = time.elapsed_secs() * 5.0;
    for (mut tf, l) in &mut q {
        let mut target = l.target;
        if l.hop {
            target.y += (bob_t + l.bob_phase).sin().abs() * 0.07;
        }
        tf.translation = tf.translation.lerp(target, k);
        if l.turn {
            let want = Quat::from_rotation_y(l.yaw);
            tf.rotation = tf.rotation.slerp(want, k);
        }
    }
}

/// Float damaged units'/buildings' HP bars above them, camera-billboarded.
/// Bars exist only while damaged — full-HP entities cost nothing.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hp_bars(
    mut commands: Commands,
    assets: Res<RenderAssets>,
    rmats: Res<RenderMaterials>,
    field: Res<HeightField>,
    map: Res<RenderMap>,
    cam: Query<&Transform, (With<crate::camera::GameCamera>, Without<HpBar>)>,
    q_roots: Query<(&Transform,Option<&super::picking::StaticPickBounds>,Option<&Children>), (With<RenderRoot>, Without<HpBar>, Without<crate::camera::GameCamera>)>,
    scaffolds: Query<(&GlobalTransform,&super::picking::StaticPickBounds),With<Scaffold>>,
    q_units: Query<(&GameId, &Pos, &Unit)>,
    q_buildings: Query<(&GameId, &Pos, &Building, Option<&Owner>)>,
    q_players: Query<&Player>,
    mut q_bars: Query<(Entity, &HpBar, &mut Transform, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Ok(cam_tf) = cam.single() else { return };
    let bill = cam_tf.rotation;
    let owner_mask: HashMap<u64, u64> =
        q_players.iter().map(|p| (p.player_id, p.tech_mask)).collect();

    // anchor bars on the INTERPOLATED render root, not the 20 Hz sim row —
    // a bar stepping at tick rate over a smoothly-gliding body reads as
    // flicker/jitter
    let anchor = |id: u64, sim_x: f32, sim_z: f32| -> Vec3 {
        map.0
            .get(&id)
            .and_then(|e| q_roots.get(*e).ok())
            .map(|(tf,..)| tf.translation)
            .unwrap_or_else(|| Vec3::new(sim_x, height_at(&field, sim_x, sim_z), sim_z))
    };

    // desired bars: (id, row) → (world pos, ratio, progress?)
    let mut want: HashMap<(u64, u8), (Vec3, f32, bool)> = HashMap::new();
    for (g, p, u) in &q_units {
        if u.garrisoned_in != 0 {
            continue;
        }
        let def = unit_def(u.kind);
        if def.max_hp <= 0 {
            continue;
        }
        let ratio = u.hp as f32 / def.max_hp as f32;
        if ratio >= 0.999 {
            continue;
        }
        let base = anchor(g.0, p.pos.x.to_num::<f32>(), p.pos.y.to_num::<f32>());
        let lift = def.height.to_num::<f32>() + def.radius.to_num::<f32>() * 2.4 + 0.35;
        want.insert((g.0, 0), (base + Vec3::Y * lift, ratio.clamp(0.0, 1.0), false));
    }
    for (g, p, b, owner) in &q_buildings {
        let mask = owner.and_then(|o| owner_mask.get(&o.0).copied()).unwrap_or(0);
        let def = effective_building_def(b.kind, mask);
        if def.max_hp <= 0 {
            continue;
        }
        let base = anchor(g.0, p.pos.x.to_num::<f32>(), p.pos.y.to_num::<f32>());
        let drawn_top=map.0.get(&g.0).and_then(|entity|q_roots.get(*entity).ok()).and_then(|(transform,bounds,children)| {
            let root=bounds.map(|bounds|bounds.0.transformed(transform.compute_affine()).max.y);
            children.into_iter().flat_map(|children|children.iter()).filter_map(|child|scaffolds.get(child).ok())
                .map(|(transform,bounds)|bounds.0.transformed(transform.affine()).max.y)
                .chain(root).max_by(f32::total_cmp)
        });
        let top=Vec3::new(base.x,drawn_top.unwrap_or(base.y+def.height.to_num::<f32>())+0.35,base.z);
        let ratio = b.hp as f32 / def.max_hp as f32;
        if ratio < 0.999 {
            want.insert((g.0, 0), (top, ratio.clamp(0.0, 1.0), false));
        }
        // a rising site: the health bar says "frail", the build bar says "how
        // much longer" — without both, a 12%-hp foundation reads as a ruin
        if b.state != BuildState::Complete {
            let work = b.work.to_num::<f32>().clamp(0.0, 1.0);
            want.insert((g.0, 1), (top - Vec3::Y * (BAR_H * 1.9), work, true));
        }
    }

    let mut have: HashSet<(u64, u8)> = HashSet::new();
    for (e, bar, mut tf, mut mat) in &mut q_bars {
        match want.get(&(bar.of, bar.row)) {
            Some(&(pos, ratio, progress)) => {
                have.insert((bar.of, bar.row));
                tf.rotation = bill;
                if bar.fill {
                    // push the fill clearly in front of the backplate — a
                    // 1 mm gap z-fights at ortho distances and shimmers
                    tf.translation = pos + bill * Vec3::new(-(BAR_W * (1.0 - ratio)) / 2.0, 0.0, 0.025);
                    tf.scale = Vec3::new(ratio.max(0.001), 1.0, 1.0);
                    let want_mat = if progress {
                        rmats.bar_build.clone()
                    } else if ratio > 0.5 {
                        rmats.bar_green.clone()
                    } else if ratio > 0.25 {
                        rmats.bar_yellow.clone()
                    } else {
                        rmats.bar_red.clone()
                    };
                    if mat.0 != want_mat {
                        mat.0 = want_mat;
                    }
                } else {
                    tf.translation = pos;
                }
            }
            None => commands.entity(e).despawn(),
        }
    }
    for (&(id, row), &(pos, _, progress)) in &want {
        if have.contains(&(id, row)) {
            continue;
        }
        // backplate slightly oversized: reads as a crisp border
        commands.spawn((
            HpBar { of: id, fill: false, row },
            Mesh3d(assets.bar_quad.clone()),
            MeshMaterial3d(rmats.bar_bg.clone()),
            Transform::from_translation(pos).with_scale(Vec3::new(1.08, 1.45, 1.0)),
        ));
        commands.spawn((
            HpBar { of: id, fill: true, row },
            Mesh3d(assets.bar_quad.clone()),
            MeshMaterial3d(if progress {
                rmats.bar_build.clone()
            } else {
                rmats.bar_green.clone()
            }),
            Transform::from_translation(pos),
        ));
    }
}

/// Half-width of the aura ribbon, and how far it floats over the ground it
/// follows. Wide enough to survive the depth bias at gameplay zoom, thin enough
/// to read as a line rather than a band.
const AURA_HALF_W: f32 = 0.09;
const AURA_LIFT: f32 = 0.05;

/// A work-radius ring that HUGS THE GROUND, built local to `at`.
///
/// It used to be one shared flat torus per kind, pinned to the centre tile's
/// height. Measured on a selected Granary (seed 11, radius 14): the ring sat at
/// y 0.092 while the ground under its rim ran 0.225..0.486 on seven of eight
/// sample points, so it was buried by up to 40cm all the way round and NO
/// PLAYER HAD EVER SEEN ONE. Raising GRANARY_RANGE 8 -> 14 only made a
/// pre-existing hole certain. The terrain grid carries two samples per world
/// unit, so the rim is stepped at 0.5 to land on every one of them.
pub(super) fn aura_ring_mesh(field: &HeightField, at: Vec3, radius: f32) -> Mesh {
    let radius = radius.max(0.5);
    let segs = ((radius * std::f32::consts::TAU / 0.5) as usize).clamp(48, 512);
    let mut pos: Vec<[f32; 3]> = Vec::with_capacity((segs + 1) * 2);
    let mut normal: Vec<[f32; 3]> = Vec::with_capacity((segs + 1) * 2);
    let mut uv: Vec<[f32; 2]> = Vec::with_capacity((segs + 1) * 2);
    let mut idx: Vec<u32> = Vec::with_capacity(segs * 6);
    for i in 0..=segs {
        let a = i as f32 / segs as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        let ground = height_at(field, at.x + c * radius, at.z + s * radius);
        let y = ground - at.y + AURA_LIFT;
        for (j, r) in [radius - AURA_HALF_W, radius + AURA_HALF_W].into_iter().enumerate() {
            pos.push([c * r, y, s * r]);
            normal.push([0.0, 1.0, 0.0]);
            uv.push([i as f32 / segs as f32, j as f32]);
        }
        if i < segs {
            let b = i as u32 * 2;
            idx.extend_from_slice(&[b, b + 2, b + 1, b + 1, b + 2, b + 3]);
        }
    }
    Mesh::new(
        bevy::render::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normal)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(bevy::render::mesh::Indices::U32(idx))
}

/// Ring + rally flag on the selected building (updateBuildingHighlight port).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_building_highlight(
    mut commands: Commands,
    assets: Res<RenderAssets>,
    rmats: Res<RenderMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    field: Res<HeightField>,
    selection: Res<Selection>,
    sel_building: Res<crate::selection::SelectedBuilding>,
    q_buildings: Query<(&GameId, &Pos, &Building)>,
    mut q_ring: Query<(Entity, &mut Transform), (With<BuildingSelRing>, Without<RallyFlag>)>,
    mut q_flag: Query<(Entity, &mut Transform), (With<RallyFlag>, Without<BuildingSelRing>)>,
    mut q_aura: Query<
        (Entity, &mut Transform, &mut AuraRing, &Mesh3d),
        (With<AuraRing>, Without<BuildingSelRing>, Without<RallyFlag>),
    >,
) {
    let sel = selection
        .building
        .and_then(|id| q_buildings.iter().find(|(g, ..)| g.0 == id));

    match sel {
        Some((gid, p, b)) => {
            let def = building_def(b.kind);
            let x = p.pos.x.to_num::<f32>();
            let z = p.pos.y.to_num::<f32>();
            let pos = Vec3::new(x, height_at(&field, x, z) + 0.06, z);
            let scale = Vec3::splat(def.footprint as f32 * 1.5);
            match q_ring.single_mut() {
                Ok((_, mut tf)) => {
                    tf.translation = pos;
                    tf.scale = scale;
                }
                Err(_) => {
                    commands.spawn((
                        BuildingSelRing,
                        Mesh3d(assets.ring.clone()),
                        MeshMaterial3d(rmats.ring_building.clone()),
                        Transform::from_translation(pos).with_scale(scale),
                    ));
                }
            }
            // work-radius circle for any building carrying an aura — the ring
            // is per-kind, so a Granary shows its fields and a hut its fishery.
            // A selected FARM borrows its hub's ring, drawn on the HUB: a farmer
            // needs to see which granary reaches him, and from where.
            let hub = sel_building.hub.filter(|_| sel_building.id == Some(gid.0));
            let (kind, at) = match hub {
                Some((k, p)) => {
                    let (hx, hz) = (p.x.to_num::<f32>(), p.y.to_num::<f32>());
                    (k, Vec3::new(hx, height_at(&field, hx, hz) + 0.06, hz))
                }
                None => (b.kind, pos),
            };
            match building_def(kind).aura.map(|a| a.radius.to_num::<f32>()) {
                Some(radius) => {
                    let key = (at.x, at.z, radius);
                    // The ribbon is baked against the ground it crosses, so it
                    // cannot be moved by a transform: a new centre or radius
                    // needs a new mesh. The HANDLE is swapped rather than the
                    // mesh mutated in place — a rebuild costs one allocation on
                    // a selection change, and never depends on asset-modified
                    // detection reaching the GPU.
                    let stale = match q_aura.single_mut() {
                        Ok((e, _, ring, _)) => (ring.key != key).then_some(e),
                        Err(_) => None,
                    };
                    if q_aura.is_empty() || stale.is_some() {
                        if let Some(e) = stale {
                            commands.entity(e).despawn();
                        }
                        commands.spawn((
                            AuraRing { key },
                            Mesh3d(meshes.add(aura_ring_mesh(&field, at, radius))),
                            MeshMaterial3d(rmats.aura.clone()),
                            Transform::from_translation(at),
                        ));
                    }
                }
                None => {
                    if let Ok((e, ..)) = q_aura.single_mut() {
                        commands.entity(e).despawn();
                    }
                }
            }
            // rally flag when moved off the building
            let rx = b.rally.x.to_num::<f32>();
            let rz = b.rally.y.to_num::<f32>();
            let show_flag = ((rx - x).powi(2) + (rz - z).powi(2)).sqrt() > 1.0;
            if show_flag {
                let fpos = Vec3::new(rx, height_at(&field, rx, rz), rz);
                match q_flag.single_mut() {
                    Ok((_, mut tf)) => tf.translation = fpos,
                    Err(_) => {
                        commands
                            .spawn((RallyFlag, Transform::from_translation(fpos), Visibility::Inherited))
                            .with_children(|p| {
                                p.spawn((
                                    Mesh3d(assets.flag_pole.clone()),
                                    MeshMaterial3d(rmats.flag_pole.clone()),
                                    Transform::from_xyz(0.0, 0.5, 0.0),
                                ));
                                p.spawn((
                                    Mesh3d(assets.flag_cloth.clone()),
                                    MeshMaterial3d(rmats.flag_cloth.clone()),
                                    Transform::from_xyz(0.27, 0.85, 0.0),
                                ));
                            });
                    }
                }
            } else if let Ok((e, _)) = q_flag.single_mut() {
                commands.entity(e).despawn();
            }
        }
        None => {
            if let Ok((e, _)) = q_ring.single_mut() {
                commands.entity(e).despawn();
            }
            if let Ok((e, _)) = q_flag.single_mut() {
                commands.entity(e).despawn();
            }
            if let Ok((e, ..)) = q_aura.single_mut() {
                commands.entity(e).despawn();
            }
        }
    }
}

/// Build the shared mesh handles at match start.
pub fn build_assets(meshes: &mut Assets<Mesh>) -> RenderAssets {
    use crate::render::models::baked::{fish_node_mesh, fish_shoal_mesh, resource_node_meshes};
    let mut nodes = HashMap::new();
    for r in [ResourceType::Wood, ResourceType::Stone, ResourceType::Food, ResourceType::Gold] {
        nodes.insert(r, resource_node_meshes(r).into_iter().map(|m| meshes.add(m)).collect());
    }
    let fish_node = meshes.add(fish_node_mesh());
    let crop_stages: Vec<Handle<Mesh>> = crate::render::models::baked::crop_stage_meshes()
        .into_iter()
        .map(|m| meshes.add(m))
        .collect();
    let (buildings,building_launches):(Vec<_>,Vec<_>)=BuildingKind::ALL.iter().flat_map(|kind| {
        [saladin_sim::Faction::Ayyubid,saladin_sim::Faction::Crusader].map(|faction| {
            let (mesh,launches)=crate::render::models::baked::building_model(*kind,faction);
            (meshes.add(mesh),launches)
        })
    }).unzip();
    RenderAssets {
        unit_rigs: UnitKind::ALL
            .iter()
            .flat_map(|k| {
                [saladin_sim::Faction::Ayyubid, saladin_sim::Faction::Crusader].map(|f| {
                    crate::render::models::unit_rig(*k, f)
                        .into_iter()
                        .map(|p| RigHandle { group: p.group, pivot: p.pivot, mesh: meshes.add(p.mesh), launch:p.launch })
                        .collect()
                })
            })
            .collect(),
        impostors: UnitKind::ALL
            .iter()
            .map(|k| meshes.add(crate::render::models::unit_impostor_mesh(*k)))
            .collect(),
        buildings,
        building_launches,
        wall_arm: [saladin_sim::Faction::Ayyubid, saladin_sim::Faction::Crusader]
            .map(|f| meshes.add(crate::render::models::baked::wall_arm_mesh(f))),
        team_rigs: HashMap::new(),
        pick_bounds: HashMap::new(),
        morphs: HashMap::new(),
        team_impostors: HashMap::new(),
        team_buildings: HashMap::new(),
        nodes,
        crop_stages,
        fish_node,
        fish_shoal: meshes.add(fish_shoal_mesh()),
        wake: meshes.add(crate::render::models::props::wake_mesh()),
        carry_sack: meshes.add(crate::render::models::units::carry_sack_mesh()),
        tools: crate::render::models::baked::tool_meshes().into_iter().map(|m| meshes.add(m)).collect(),
        puff: meshes.add(Sphere::new(1.0).mesh().uv(6, 5)),
        flame: meshes.add(Cone { radius: 0.5, height: 1.0 }.mesh().resolution(5).build()),
        scaffold: meshes.add(crate::render::models::baked::scaffold_mesh()),
        ripple: meshes.add(
            Torus { minor_radius: 0.03, major_radius: 1.0 }
                .mesh()
                .minor_resolution(4)
                .major_resolution(24)
                .build(),
        ),
        scorch: meshes.add(crate::render::models::props::scorch_mesh()),
        rubble_chunk: meshes.add(crate::render::models::props::rubble_chunk_mesh()),
        rubble_pile: meshes.add(crate::render::models::props::rubble_pile_mesh()),
        // flat ground quad; the dashed-ring texture does the shaping
        ring: meshes.add(Plane3d::default().mesh().size(1.0, 1.0).build()),
        bar_quad: meshes.add(Mesh::from(Rectangle::new(BAR_W, BAR_H))),
        rout_quad: meshes.add(Mesh::from(Rectangle::new(0.34, 0.34))),
        flag_pole: meshes.add(Mesh::from(Cylinder::new(0.04, 1.0))),
        flag_cloth: meshes.add(Mesh::from(Rectangle::new(0.5, 0.3))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn farmer_pose(activity: Activity, faction: saladin_sim::Faction) -> (App, Vec<(Entity, UnitBody)>) {
        let mut app = App::new();
        app.init_resource::<Time>().insert_resource(CameraState { view_size: 9.0, ..default() })
            .add_systems(Update, animate_units);
        let root = app.world_mut().spawn(AnimState {
            kind: UnitKind::Peasant,
            moving: false, combat: false, attack_cd: 0, engaged: false, braced: false, charging: false,
            routing: false, harvest: activity != Activity::None, work_until: 0.0,
            activity, carrying: false, phase: 0.0, stride: unit_def(UnitKind::Peasant).speed.to_num(),
        }).id();
        let mut parts = Vec::new();
        for part in crate::render::models::baked::unit_rig(UnitKind::Peasant, faction) {
            let body = UnitBody { group: part.group, pivot: part.pivot, impostor_part: false, sack: false };
            let entity = app.world_mut().spawn((
                ChildOf(root),
                UnitBody { group: body.group, pivot: body.pivot, impostor_part: false, sack: false },
                Transform::from_translation(body.pivot), Visibility::Inherited,
            )).id();
            parts.push((entity, body));
        }
        (app, parts)
    }

    fn advance_farmer(app: &mut App) {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0 / 60.0));
        app.update();
    }

    #[test]
    fn farmer_stooping_keeps_hips_and_shoulders_connected_during_easing() {
        use crate::render::models::RigGroup as G;
        let hip = Vec3::Y * unit_def(UnitKind::Peasant).height.to_num::<f32>() * 0.46;
        for faction in [saladin_sim::Faction::Ayyubid, saladin_sim::Faction::Crusader] {
            for activity in [Activity::Forage, Activity::Reap, Activity::Tend] {
                let (mut app, parts) = farmer_pose(activity, faction);
                let torso = parts.iter().find(|(_, p)| p.group == G::Body).unwrap().0;
                for _ in 0..60 {
                    advance_farmer(&mut app);
                    let body = app.world().get::<Transform>(torso).unwrap();
                    assert!(body.transform_point(hip).distance(hip) < 1e-5, "{activity:?} moved the hip away from the legs");
                    for (entity, part) in &parts {
                        if matches!(part.group, G::ArmL | G::ArmR) {
                            let arm = app.world().get::<Transform>(*entity).unwrap();
                            assert!(body.transform_point(part.pivot).distance(arm.translation) < 1e-5,
                                "{activity:?} detached {:?} from its shoulder", part.group);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn farmer_ground_work_reaches_forward_with_the_blade_below_the_grip() {
        use crate::render::models::RigGroup as G;
        let h = unit_def(UnitKind::Peasant).height.to_num::<f32>();
        for faction in [saladin_sim::Faction::Ayyubid, saladin_sim::Faction::Crusader] {
            for activity in [Activity::Forage, Activity::Reap, Activity::Tend] {
                let (mut app, parts) = farmer_pose(activity, faction);
                let arm = parts.iter().find(|(_, p)| p.group == G::ArmR).unwrap().0;
                let tool = work_tool_transform(activity, h);
                for frame in 0..240 {
                    advance_farmer(&mut app);
                    if frame < 30 { continue; }
                    let pose = app.world().get::<Transform>(arm).unwrap();
                    let hand = pose.transform_point(tool.translation);
                    let blade = pose.transform_point(tool.transform_point(Vec3::new(0.0, 0.15, 0.09)));
                    assert!(hand.z > 0.05, "{activity:?} reaches behind the farmer: {hand:?}");
                    assert!(blade.z > hand.z, "{activity:?} folds the sickle back against the arm");
                    assert!(blade.y < hand.y, "{activity:?} lifts the cutting edge above the grip");
                }
            }
        }
    }

    #[test]
    fn idle_farmer_keeps_the_authored_joint_anchors() {
        for faction in [saladin_sim::Faction::Ayyubid, saladin_sim::Faction::Crusader] {
            let (mut app, parts) = farmer_pose(Activity::None, faction);
            for _ in 0..60 {
                advance_farmer(&mut app);
                for (entity, part) in &parts {
                    assert_eq!(app.world().get::<Transform>(*entity).unwrap().translation, part.pivot);
                }
            }
        }
    }
    use saladin_sim::{WORLD_SIZE, compose_seed, is_sailable};

    /// Which food node draws as a fish school USED to be a render-height test
    /// (`ground < -0.005`). That is not the same question the sim answers:
    /// `surface_height` compares against a fixed `SEA`, while the worldgrid
    /// classifies against `SEA + sea_shift`, so the two disagree over a whole
    /// band of tiles — which is how schools with ripple rings came to be drawn
    /// on walkable ground. The mesh now asks the sim, so the disagreement can
    /// no longer reach the screen.
    ///
    /// Measured over base 11, tiles the old rule labelled wrongly: Continental
    /// 221, River Valley 6793, Highlands 8919, Archipelago 0 — and every one of
    /// them runs the SAME way. Not one water tile on any of the four presets
    /// renders above the waterline; the error is dry ground drawn low, which is
    /// why the symptom was a HERD wearing ripple rings.
    #[test]
    fn the_fish_school_asks_the_sim_what_water_is_not_the_heightfield() {
        let mut wrong = [0u32; 4];
        for preset in 0..4u8 {
            let seed = compose_seed(11, preset);
            let field = crate::terrain::build_height_field(seed);
            for ty in 0..WORLD_SIZE {
                for tx in 0..WORLD_SIZE {
                    let (x, z) = (tx as f32 + 0.5, ty as f32 + 0.5);
                    let wet = is_sailable(seed, tx, ty);
                    if (height_at(&field, x, z) < -0.005) != wet {
                        wrong[preset as usize] += 1;
                    }
                    // the shipped rule is the sim's own answer, by construction
                    assert_eq!(is_sailable(seed, x as i32, z as i32), wet);
                }
            }
        }
        assert!(
            wrong[1] > 2000 && wrong[2] > 2000,
            "the render/sim waterline split has closed on its own ({wrong:?}) — if that \
             is a real terrain fix, say so out loud and retire this test"
        );
    }

    /// A hull is pinned at or below the waterline instead of sampling the ground
    /// under it. Two things would go wrong otherwise, and both happen exactly
    /// where a player is watching a boat unload: `height_at` bilinear-blends the
    /// beach in as a hull closes the last half tile, and the sim calls tiles
    /// water that the height field puts ABOVE the waterline (the same split the
    /// test above measures) — either walks the boat up the sand.
    #[test]
    fn a_hull_rides_the_waterline_instead_of_climbing_the_beach() {
        let seed = 1000 | (3 << 29);
        const WATERLINE_Y: f32 = -0.015;
        let field = crate::terrain::build_height_field(seed);
        let (mut raw_climb, mut checked) = (f32::MIN, 0);
        for ty in 0..WORLD_SIZE {
            for tx in 0..WORLD_SIZE {
                if !is_sailable(seed, tx, ty) {
                    continue;
                }
                // the whole tile, not just its centre — a hull stands anywhere
                for (ox, oz) in [(0.08f32, 0.08f32), (0.92, 0.08), (0.08, 0.92), (0.92, 0.92), (0.5, 0.5)] {
                    let (x, z) = (tx as f32 + ox, ty as f32 + oz);
                    let y = float_y(&field, seed, x, z);
                    assert!(y <= WATERLINE_Y, "hull at ({x}, {z}) floats at {y}");
                    raw_climb = raw_climb.max(height_at(&field, x, z) - WATERLINE_Y);
                    checked += 1;
                }
            }
        }
        assert!(checked > 10_000, "no water on this map to test with");
        assert!(
            raw_climb > 0.1,
            "the ground never rises over the waterline on water here ({raw_climb}) — \
             this map cannot prove the clamp does anything"
        );
    }

    /// The wake is one shared mesh scaled per hull, so it has to be authored
    /// pointing ASTERN (models face +Z) and fade to nothing at the tail, or
    /// every boat on the map drags a solid slab.
    #[test]
    fn the_wake_trails_astern_and_fades_out() {
        let mesh = crate::render::models::props::wake_mesh();
        let pos = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let col = match mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap() {
            bevy::mesh::VertexAttributeValues::Float32x4(v) => v.clone(),
            _ => panic!("the wake needs per-vertex alpha"),
        };
        assert_eq!(pos.len(), col.len());
        let (mut head, mut tail) = (0.0f32, 0.0f32);
        let (mut widest_z, mut widest) = (f32::MAX, 0.0f32);
        for (p, c) in pos.iter().zip(&col) {
            assert!(p[2] <= 0.06, "the wake reaches ahead of the stern: {}", p[2]);
            if p[2] > -0.5 {
                head = head.max(c[3]);
            }
            if p[2] < -2.0 {
                tail = tail.max(c[3]);
                widest = widest.max(p[0].abs());
                widest_z = widest_z.min(p[2]);
            }
        }
        assert!(head > 0.5, "the wake is not bright at the transom: {head}");
        assert_eq!(tail, 0.0, "the wake never fades out: {tail}");
        // and it SPREADS: a wake that stays the width of the transom is a plank
        assert!(widest > 1.0, "the wake does not splay ({widest} at z {widest_z})");
    }

    /// The work-radius ring is the ONLY thing that tells a player how far a farm
    /// hub reaches, and no player had ever seen one: it was a shared FLAT torus
    /// pinned to the centre tile's height, so it lay underground everywhere the
    /// ground rose. Measured on a selected Granary (seed 11, preset 1, radius
    /// 14) the ground under its rim ran 0.225..0.486 against a ring at 0.092.
    #[test]
    fn the_work_radius_ring_follows_the_ground_it_crosses() {
        let field = crate::terrain::build_height_field(saladin_sim::compose_seed(11, 1));
        let at = Vec3::new(92.5, height_at(&field, 92.5, 28.5), 28.5);
        let radius =
            building_def(BuildingKind::Granary).aura.expect("the farm hub carries an aura").radius;
        let radius = radius.to_num::<f32>();
        let mesh = aura_ring_mesh(&field, at, radius);
        let pos = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();

        let (mut hug, mut flat) = (f32::MAX, f32::MAX);
        let (mut rmin, mut rmax) = (f32::MAX, 0.0f32);
        for p in pos {
            let ground = height_at(&field, at.x + p[0], at.z + p[2]);
            hug = hug.min(at.y + p[1] - ground);
            // what the old shared torus would have had here
            flat = flat.min(at.y + 0.02 - ground);
            let r = (p[0] * p[0] + p[2] * p[2]).sqrt();
            rmin = rmin.min(r);
            rmax = rmax.max(r);
        }
        assert!(flat < -0.1, "this ground is too level to prove anything: {flat}");
        assert!(hug > 0.0, "the ring is buried by {} on real ground", -hug);
        // and it still marks the radius the aura actually reaches
        assert!((rmax - radius).abs() <= AURA_HALF_W + 1e-3, "outer rim {rmax} vs {radius}");
        assert!((rmin - radius).abs() <= AURA_HALF_W + 1e-3, "inner rim {rmin} vs {radius}");

        // closed ribbon: every quad is two triangles and the seam joins up
        let segs = pos.len() / 2 - 1;
        assert_eq!(mesh.indices().unwrap().len(), segs * 6);
        let first = pos[0];
        let last = pos[pos.len() - 2];
        assert!(
            (first[0] - last[0]).abs() < 1e-3 && (first[2] - last[2]).abs() < 1e-3,
            "the ring does not close"
        );
    }

    /// The chaff is the only thing that moves on a worked farm, and it is a lie
    /// unless it leaves the blade ON the stroke: one puff per half swing of the
    /// SAME clock the arm uses, leaning the way the sickle is travelling.
    #[test]
    fn chaff_comes_off_on_the_stroke_and_only_on_the_stroke() {
        let dt = 1.0 / 60.0;
        let half = std::f32::consts::PI / REAP_SWING;
        let (mut hits, mut dirs) = (0, Vec::new());
        let mut t = 0.0f32;
        while t < half * 8.0 {
            t += dt;
            if let Some(d) = reap_stroke(t, dt) {
                hits += 1;
                dirs.push(d);
            }
        }
        assert_eq!(hits, 8, "{hits} strokes across eight half swings");
        // out, back, out, back: the straw must not always fall the same way
        assert!(dirs.windows(2).all(|w| w[0] != w[1]), "{dirs:?}");
        // and a frame that spans no boundary emits nothing
        assert!(reap_stroke(half * 0.5, dt).is_none());
        // two men a half swing out of phase never fire on the same frame
        let t = half * 3.0 + dt * 0.5;
        assert!(reap_stroke(t, dt).is_some() && reap_stroke(t + half * 0.5, dt).is_none());
    }

    #[test]
    fn a_site_rises_from_a_visible_foundation_to_full_height() {
        assert_eq!(site_rise(0.0), SITE_FLOOR);
        assert!(site_rise(0.0) > 0.0, "a founded site is a target, so it must be visible");
        assert!((site_rise(1.0) - 1.0).abs() < 1e-5);
        assert!(site_rise(0.5) > site_rise(0.25));
        assert_eq!(site_rise(2.0), 1.0, "banked work never overshoots the model");
    }

    /// A deposit's size has to be read against ITS OWN cap. The old hardcoded
    /// 120 meant a 90-cap field was born at 0.875 and could never render full,
    /// which made "shrinking node" the only crop meter in the game — and a
    /// wrong one.
    #[test]
    fn a_full_node_renders_full_whatever_its_cap_is() {
        for cap in [12, 90, 160, 400] {
            assert_eq!(node_scale(cap, cap), 1.0, "a full {cap}-cap node is not at full size");
            assert_eq!(node_scale(0, cap), 0.5);
            assert!(node_scale(cap / 2, cap) > node_scale(1, cap));
        }
        // regrowth past the cap and a degenerate zero cap both stay in range
        assert_eq!(node_scale(200, 90), 1.0);
        assert_eq!(node_scale(5, 0), 1.0);
    }

    /// `crop_band` returns a band index that is USED DIRECTLY as a stage index,
    /// so the growth stages have to be the first four entries of the table in
    /// growth order.
    #[test]
    fn the_crop_stage_table_is_indexed_by_its_own_constants() {
        use crate::render::models::props::*;
        assert_eq!(crate::render::models::props::crop_stage_meshes().len(), 5);
        assert_eq!([CROP_STUBBLE, CROP_SHOOTS, CROP_GREEN, CROP_RIPE, CROP_LODGED], [0, 1, 2, 3, 4]);
    }

    fn field(remaining: i32, ripe: bool, standing: i32, stage: usize) -> CropField {
        CropField { remaining, cap: 100, ripe, standing, stage }
    }

    /// The two states the SIM latches beat the growth bands: a ripe crop stays
    /// gold while it is being cut (otherwise it would green up at the first
    /// sheaf), and a crop left standing too long is lodged whatever is left.
    #[test]
    fn the_sims_latches_win_over_the_growth_bands() {
        use crate::render::models::props::*;
        assert_eq!(crop_stage(&field(20, true, 0, CROP_RIPE)), CROP_RIPE);
        assert_eq!(crop_stage(&field(1, true, 0, CROP_RIPE)), CROP_RIPE);
        assert_eq!(
            crop_stage(&field(100, true, saladin_sim::FARM_RIPE_GRACE + 1, CROP_RIPE)),
            CROP_LODGED
        );
        // grace is inclusive: standing exactly at it is still a standing crop
        assert_eq!(
            crop_stage(&field(100, true, saladin_sim::FARM_RIPE_GRACE, CROP_RIPE)),
            CROP_RIPE
        );
        // and an unripe field walks its bands
        assert_eq!(crop_stage(&field(0, false, 0, CROP_STUBBLE)), CROP_STUBBLE);
        assert_eq!(crop_stage(&field(20, false, 0, CROP_STUBBLE)), CROP_SHOOTS);
        assert_eq!(crop_stage(&field(50, false, 0, CROP_SHOOTS)), CROP_GREEN);
        assert_eq!(crop_stage(&field(100, false, 0, CROP_GREEN)), CROP_RIPE);
    }

    /// A field parked ON a band edge must not swap its mesh every economy
    /// tick. Every edge has to be sticky in the direction that would leave the
    /// stage the crop is already wearing.
    #[test]
    fn a_crop_on_a_band_edge_does_not_flicker() {
        for (i, edge) in [0.06f32, 0.34, 0.72].into_iter().enumerate() {
            // sitting either side of the edge keeps whichever band the crop
            // was already wearing — that is the whole point
            for f in [edge - 0.001, edge + 0.001] {
                assert_eq!(crop_band(f, i), i, "edge {edge} pushed a crop up at {f}");
                assert_eq!(crop_band(f, i + 1), i + 1, "edge {edge} pulled a crop back at {f}");
            }
            // and it does move once it is clear of the edge, both ways
            assert_eq!(crop_band(edge + 0.05, i), i + 1);
            assert_eq!(crop_band(edge - 0.05, i + 1), i);
        }
        assert_eq!(crop_band(0.0, 0), 0);
        assert_eq!(crop_band(1.0, 0), 3, "a full field is in ear");
    }

    /// Height inside a stage is continuous and monotone, and never inverts the
    /// stage order: a lodged crop is lower than a standing one.
    #[test]
    fn a_crop_rises_continuously_inside_its_stage() {
        use crate::render::models::props::*;
        for stage in [CROP_SHOOTS, CROP_GREEN, CROP_LODGED] {
            let lo = crop_rise(stage, 0, 100);
            let hi = crop_rise(stage, 100, 100);
            assert!(hi > lo, "stage {stage} does not grow");
            assert!(lo > 0.0, "stage {stage} vanishes at empty");
            assert!(hi <= 1.0, "stage {stage} overshoots its mesh");
        }
        assert_eq!(crop_rise(CROP_RIPE, 100, 100), 1.0);
        assert_eq!(crop_rise(CROP_STUBBLE, 0, 100), 1.0, "cut stubble is not a scale of anything");
    }

    #[test]
    fn damage_dressing_stages_are_a_pure_function_of_health() {
        assert_eq!(dressing_stage(1.0), 0);
        assert_eq!(dressing_stage(0.6), 0);
        assert_eq!(dressing_stage(0.49), 1);
        assert_eq!(dressing_stage(0.2), 2);
        // the dressing is stamped monotonically and only ever removed by the
        // lifecycle pass noticing the stage FELL — which is only sound while
        // the stage depends on nothing but the current ratio
        assert!(dressing_stage(0.8) < dressing_stage(0.3));
    }

    #[test]
    fn shared_handle_tables_are_indexed_by_discriminant() {
        // buildings[kind * 2 + faction] and aura_rings[kind] are built by
        // mapping BuildingKind::ALL in order; a kind appended out of
        // discriminant order would silently render as its neighbour.
        for (i, k) in BuildingKind::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i, "{k:?} is not at its own discriminant");
        }
        assert!(
            BuildingKind::ALL.iter().any(|k| building_def(*k).aura.is_some()),
            "the per-kind aura ring table would be dead code otherwise"
        );
        for (i, k) in UnitKind::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i, "{k:?} is not at its own discriminant");
        }
    }

    /// The render yaw has to agree with the sim's own compass, or a man swings
    /// at an enemy standing behind him. The sim keeps `heading` as a sixteenth
    /// of a turn counter-clockwise from +X; models face +Z.
    #[test]
    fn render_facing_agrees_with_the_sims_compass() {
        for h in 0..saladin_sim::HEADINGS as u8 {
            let dir = saladin_sim::heading_dir(h);
            let (sx, sz) = (dir.x.to_num::<f32>(), dir.y.to_num::<f32>());
            // where the model's +Z ends up after the yaw
            let q = Quat::from_rotation_y(heading_yaw(h));
            let fwd = q * Vec3::Z;
            assert!((fwd.x - sx).abs() < 1e-3 && (fwd.z - sz).abs() < 1e-3, "heading {h}: {fwd:?}");
        }
        // and it wraps rather than indexing off the end
        assert!((heading_yaw(16) - heading_yaw(0)).abs() < 1e-6);
    }

    /// Every pose the animator can strike must be reachable from sim state the
    /// client actually mirrors: a flag with no writer is a dead branch.
    #[test]
    fn every_animation_flag_has_a_kind_that_can_raise_it() {
        use saladin_sim::unit_def as ud;
        assert!(UnitKind::ALL.iter().any(|k| ud(*k).brace), "nothing braces");
        assert!(
            UnitKind::ALL.iter().any(|k| ud(*k).charge_mult > saladin_sim::Fx::ONE),
            "nothing charges"
        );
        assert!(UnitKind::ALL.iter().any(|k| ud(*k).ranged), "nothing shoots");
        assert!(UnitKind::ALL.iter().any(|k| ud(*k).splash > saladin_sim::Fx::ZERO));
    }

    /// Cutting wheat used to fire `bank.chop` — an axe hitting a trunk — so a
    /// farm was audibly a lumberyard. `Reap` is its own activity now, and it has
    /// to stay separable from `Forage` (gutting a wild herd) while still landing
    /// on one of the three tool slots a peasant actually carries.
    #[test]
    fn reaping_is_its_own_work_but_shares_the_sickle() {
        assert_ne!(Activity::Reap, Activity::Forage, "a reaper is not a forager");
        assert_ne!(Activity::Tend, Activity::Reap, "tending a crop is not cutting it");
        assert_eq!(Activity::Reap.tool(), Activity::Forage, "the sickle serves both");
        assert_eq!(Activity::Tend.tool(), Activity::Forage);
        // the ToolSlot children are spawned from exactly this table
        let slots = [Activity::Chop, Activity::Mine, Activity::Forage];
        for a in [Activity::Chop, Activity::Mine, Activity::Forage, Activity::Reap, Activity::Tend]
        {
            assert!(slots.contains(&a.tool()), "{a:?} maps to a tool nobody carries");
        }
        assert!(!slots.contains(&Activity::None.tool()), "idle hands hold nothing");
        // every kind of ground work bends the man over; swinging work does not
        assert!(Activity::Reap.stooped() && Activity::Forage.stooped());
        assert!(Activity::Tend.stooped(), "a farmhand who stands to attention is not working");
        assert!(!Activity::Chop.stooped() && !Activity::Mine.stooped());
        assert!(!Activity::None.stooped());
    }
}
