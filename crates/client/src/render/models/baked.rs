//! Baked-model loading: GLB files produced by `scripts/bake_models/` parsed
//! straight into vertex-colored `Mesh`es at startup. Every lookup falls back
//! to the procedural builders when the file is missing (assets/models is
//! gitignored, like assets/voices), so a clean checkout still renders.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use saladin_sim::BuildingKind;
use std::path::PathBuf;

fn models_root() -> PathBuf {
    crate::asset_root().join("models")
}

/// Parse a single-mesh GLB (positions/normals/COLOR_0/indices) into a Mesh.
/// Vertex colors are linear floats, same convention as the procedural path.
fn load_glb_mesh(path: &std::path::Path) -> Option<Mesh> {
    let bytes = std::fs::read(path).ok()?;
    let glb = gltf::Gltf::from_slice(&bytes).ok()?;
    let blob = glb.blob.as_deref()?;
    let primitive_mesh = glb.meshes().next()?;
    let prim = primitive_mesh.primitives().next()?;
    mesh_from_primitive(&prim, blob)
}

fn mesh_from_primitive(prim: &gltf::Primitive<'_>, blob: &[u8]) -> Option<Mesh> {
    let reader = prim.reader(|buffer| match buffer.source() {
        gltf::buffer::Source::Bin => Some(blob),
        gltf::buffer::Source::Uri(_) => None,
    });

    let positions: Vec<[f32; 3]> = reader.read_positions()?.collect();
    let normals: Vec<[f32; 3]> = reader.read_normals()?.collect();
    let indices: Vec<u32> = reader.read_indices()?.into_u32().collect();

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    if let Some(uvs) = reader.read_tex_coords(0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs.into_f32().collect::<Vec<_>>());
    }
    if let Some(uvs) = reader.read_tex_coords(1) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, uvs.into_f32().collect::<Vec<_>>());
    }
    if let Some(colors) = reader.read_colors(0) {
        let colors: Vec<[f32; 4]> = colors.into_rgba_f32().collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    }
    mesh.insert_indices(Indices::U32(indices));
    let vertex_count = mesh.count_vertices();
    let mut targets = Vec::new();
    for (positions,normals,tangents) in reader.read_morph_targets() {
        let positions: Vec<_> = positions.map(|v|v.collect()).unwrap_or_else(||vec![[0.0;3];vertex_count]);
        let normals: Vec<_> = normals.map(|v|v.collect()).unwrap_or_else(||vec![[0.0;3];vertex_count]);
        let tangents: Vec<_> = tangents.map(|v|v.collect()).unwrap_or_else(||vec![[0.0;3];vertex_count]);
        if positions.len()!=vertex_count || normals.len()!=vertex_count || tangents.len()!=vertex_count {return None;}
        for ((position,normal),tangent) in positions.into_iter().zip(normals).zip(tangents) {
            let (position,normal,tangent)=(Vec3::from_array(position),Vec3::from_array(normal),Vec3::from_array(tangent));
            if !position.is_finite() || !normal.is_finite() || !tangent.is_finite() {return None;}
            targets.push(bevy::mesh::morph::MorphAttributes::new(position,normal,tangent));
        }
    }
    if targets.len()/vertex_count.max(1)>bevy::mesh::morph::MAX_MORPH_WEIGHTS {return None;}
    if !targets.is_empty() {mesh.set_morph_targets(targets);}
    Some(mesh)
}

fn baked(category: &str, name: &str) -> Option<Mesh> {
    let path = models_root().join(category).join(format!("{name}.glb"));
    let mesh = load_glb_mesh(&path);
    if mesh.is_none() && path.exists() {
        warn!("failed to parse baked model {}", path.display());
    }
    mesh
}

pub fn building_kind_name(kind: BuildingKind) -> &'static str {
    match kind {
        BuildingKind::Keep => "keep",
        BuildingKind::Barracks => "barracks",
        BuildingKind::Tower => "tower",
        BuildingKind::Wall => "wall",
        BuildingKind::Gatehouse => "gatehouse",
        BuildingKind::House => "house",
        BuildingKind::Stable => "stable",
        BuildingKind::Blacksmith => "blacksmith",
        BuildingKind::Market => "market",
        BuildingKind::Granary => "granary",
        BuildingKind::FishingHut => "fishing_hut",
        BuildingKind::SiegeWorkshop => "siege_workshop",
        BuildingKind::Watchtower => "watchtower",
        BuildingKind::Farm => "farm",
        BuildingKind::Storehouse => "storehouse",
        BuildingKind::Mosque => "mosque",
        BuildingKind::Harbour => "harbour",
    }
}

fn faction_name(faction: saladin_sim::Faction) -> &'static str {
    match faction {
        saladin_sim::Faction::Ayyubid => "ayyubid",
        saladin_sim::Faction::Crusader => "crusader",
    }
}

/// Baked faction-variant building mesh, falling back to the unsuffixed bake,
/// then to the procedural builder.
pub fn building_mesh(kind: BuildingKind, faction: saladin_sim::Faction) -> Mesh {
    building_model(kind,faction).0
}

pub fn building_model(kind: BuildingKind, faction: saladin_sim::Faction) -> (Mesh,Vec<Vec3>) {
    let name=building_kind_name(kind);
    for file in [format!("{name}_{}.glb",faction_name(faction)),format!("{name}.glb")] {
        let path=models_root().join("buildings").join(file);
        let Some(model)=load_building_model(&path) else {continue};
        return model;
    }
    (super::buildings::building_mesh(kind),Vec::new())
}

fn load_building_model(path:&std::path::Path)->Option<(Mesh,Vec<Vec3>)> {
    let bytes=std::fs::read(path).ok()?;
    let glb=gltf::Gltf::from_slice(&bytes).ok()?;
    let node=glb.nodes().find(|node|node.mesh().is_some())?;
    let source=node.mesh()?;
    let mesh=mesh_from_primitive(&source.primitives().next()?,glb.blob.as_deref()?)?;
    let sites=node.children().filter(|child|child.name().is_some_and(|name|name.starts_with("LaunchSite")))
        .map(|child|Vec3::from_array(child.transform().decomposed().0)).filter(|point|point.is_finite()).collect();
    Some((mesh,sites))
}

/// Baked construction scaffold, or the procedural fallback. Faction-blind:
/// timber lashed round a half-built wall looks the same in either army.
pub fn scaffold_mesh() -> Mesh {
    baked("buildings", "scaffold").unwrap_or_else(super::buildings::scaffold_mesh)
}

/// Baked faction wall arm, or the procedural fallback.
pub fn wall_arm_mesh(faction: saladin_sim::Faction) -> Mesh {
    baked("buildings", &format!("wall_arm_{}", faction_name(faction)))
        .or_else(|| baked("buildings", "wall_arm"))
        .unwrap_or_else(super::buildings::build_wall_arm)
}

/// Per-`ResourceType` node variant names, index-aligned with the
/// `TREE_*`/`FOOD_*` constants and the procedural variant vecs in props.rs.
fn node_variant_names(res: saladin_sim::ResourceType) -> &'static [&'static str] {
    use saladin_sim::ResourceType;
    match res {
        ResourceType::Wood => {
            &["tree_broadleaf", "tree_conifer", "tree_broadleaf_tall", "tree_olive", "tree_palm"]
        }
        ResourceType::Stone => &["stone_a", "stone_b", "stone_c"],
        ResourceType::Food => &[
            "food_deer",
            "food_boar",
            "food_berry",
            "food_deer_grazing",
            "food_deer_carcass",
            "food_boar_carcass",
        ],
        ResourceType::Gold => &["gold_a", "gold_b"],
    }
}

/// Baked node variants, falling back per-variant to the procedural set.
pub fn resource_node_meshes(res: saladin_sim::ResourceType) -> Vec<Mesh> {
    let mut procedural = super::props::resource_node_meshes(res);
    node_variant_names(res)
        .iter()
        .enumerate()
        .map(|(i, name)| {
            baked("props", name).unwrap_or_else(|| {
                std::mem::replace(&mut procedural[i], Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()))
            })
        })
        .collect()
}

/// Baked fish school, or the procedural fallback.
pub fn fish_node_mesh() -> Mesh {
    baked("props", "fish_school").unwrap_or_else(super::props::fish_node_mesh)
}

pub fn gull_meshes() -> Option<[Mesh; 3]> {
    Some([baked("props", "gull_body")?, baked("props", "gull_wing_left")?, baked("props", "gull_wing_right")?])
}

/// Baked deep-water shoal, or the procedural fallback.
pub fn fish_shoal_mesh() -> Mesh {
    baked("props", "fish_shoal").unwrap_or_else(super::props::fish_shoal_mesh)
}

/// Baked farm-crop stages, index-aligned with the `CROP_*` constants.
pub fn crop_stage_meshes() -> Vec<Mesh> {
    const NAMES: [&str; 5] =
        ["crop_stubble", "crop_shoots", "crop_green", "crop_ripe", "crop_lodged"];
    let mut procedural = super::props::crop_stage_meshes();
    NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            baked("props", name).unwrap_or_else(|| {
                std::mem::replace(&mut procedural[i], Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()))
            })
        })
        .collect()
}

/// Baked cosmetic decoration meshes, per-index fallback to the procedural
/// set (index order = props.rs PROP_* constants).
pub fn prop_meshes() -> Vec<Mesh> {
    const NAMES: [&str; 15] = [
        "prop_shrub",
        "prop_dune_grass",
        "prop_rock",
        "prop_boulder",
        "prop_reeds",
        "prop_palm",
        "prop_pine",
        "prop_flowers",
        "prop_acacia",
        "prop_olive",
        "prop_tussock",
        "prop_fern",
        "prop_deadfall",
        "prop_sapling",
        "prop_pebbles",
    ];
    let mut procedural = super::props::prop_meshes();
    NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            baked("props", name).unwrap_or_else(|| {
                std::mem::replace(&mut procedural[i], Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()))
            })
        })
        .collect()
}

/// Peasant hand tools [axe, pick, sickle] — parented onto the right hand and
/// swapped per activity. Missing bakes → no tools shown (graceful).
pub fn tool_meshes() -> Vec<Mesh> {
    ["tool_axe", "tool_pick", "tool_sickle"]
        .iter()
        .filter_map(|name| baked("props", name))
        .collect()
}

/// Ruin landmark meshes (render-only secrets scattered by vegetation.rs).
/// No procedural fallback — missing bakes simply mean no landmarks.
pub fn landmark_meshes() -> Vec<Mesh> {
    ["ruin_columns", "ruin_arch", "ruin_circle"]
        .iter()
        .filter_map(|name| baked("props", name))
        .collect()
}

pub(crate) fn unit_kind_name(kind: saladin_sim::UnitKind) -> &'static str {
    use saladin_sim::UnitKind;
    match kind {
        UnitKind::Peasant => "peasant",
        UnitKind::Spearman => "spearman",
        UnitKind::Archer => "archer",
        UnitKind::Knight => "knight",
        UnitKind::HorseArcher => "horse_archer",
        UnitKind::Mamluk => "mamluk",
        UnitKind::Crossbowman => "crossbowman",
        UnitKind::Ram => "ram",
        UnitKind::Mangonel => "mangonel",
        UnitKind::Imam => "imam",
        UnitKind::Sergeant => "sergeant",
        UnitKind::Chaplain => "chaplain",
        UnitKind::Naffatun => "naffatun",
        UnitKind::FishingSkiff => "fishing_skiff",
        UnitKind::Barge => "barge",
    }
}

fn rig_group(node_name: &str) -> Option<super::RigGroup> {
    use super::RigGroup as G;
    // Blender suffixes duplicate names ("Body.001") when several units share
    // a bake scene — match on the stem
    Some(match node_name.split('.').next().unwrap_or(node_name) {
        "Body" => G::Body,
        "LegL" => G::LegL,
        "LegR" => G::LegR,
        "ArmL" => G::ArmL,
        "ArmR" => G::ArmR,
        "WheelFL" => G::WheelFL,
        "WheelFR" => G::WheelFR,
        "WheelBL" => G::WheelBL,
        "WheelBR" => G::WheelBR,
        "ForearmL" => G::ForearmL,
        "ForearmR" => G::ForearmR,
        "WeaponL" => G::WeaponL,
        "WeaponR" => G::WeaponR,
        "StringTop" => G::StringTop,
        "StringBottom" => G::StringBottom,
        "RiderBody" => G::RiderBody,
        "HorseNeck" => G::HorseNeck,
        "HorseHead" => G::HorseHead,
        "HorseTail" => G::HorseTail,
        "HorseUpperFL" => G::HorseUpperFL,
        "HorseLowerFL" => G::HorseLowerFL,
        "HorseUpperFR" => G::HorseUpperFR,
        "HorseLowerFR" => G::HorseLowerFR,
        "HorseUpperBL" => G::HorseUpperBL,
        "HorseLowerBL" => G::HorseLowerBL,
        "HorseUpperBR" => G::HorseUpperBR,
        "HorseLowerBR" => G::HorseLowerBR,
        _ => return None,
    })
}

pub(crate) struct NamedMeshPart {
    pub name: String,
    pub pivot: Vec3,
    pub mesh: Mesh,
    pub launch: Option<crate::render::launch::LaunchPoint>,
}

fn launch_point(node: &gltf::Node<'_>) -> Option<crate::render::launch::LaunchPoint> {
    let children: Vec<_> = node.children().collect();
    let position = children.iter().find(|child|child.name().is_some_and(|name|name.split('.').next()==Some("Launch")))?
        .transform().decomposed().0;
    let position=Vec3::from_array(position);
    if !position.is_finite() {return None;}
    let mut deltas=Vec::new();
    for child in children {
        let Some(index)=child.name().and_then(|name|name.split('.').next())
            .and_then(|name|name.strip_prefix("LaunchMorph")).and_then(|name|name.parse::<usize>().ok()) else {continue};
        if index>=bevy::mesh::morph::MAX_MORPH_WEIGHTS {continue;}
        let point=Vec3::from_array(child.transform().decomposed().0);
        if !point.is_finite() {return None;}
        deltas.resize(deltas.len().max(index+1),Vec3::ZERO);
        deltas[index]=point-position;
    }
    Some(crate::render::launch::LaunchPoint {position,deltas})
}

fn load_named_parts(path: &std::path::Path) -> Option<Vec<NamedMeshPart>> {
    let bytes = std::fs::read(path).ok()?;
    let glb = gltf::Gltf::from_slice(&bytes).ok()?;
    let blob = glb.blob.as_deref()?;
    let mut parts = Vec::new();
    for node in glb.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        let Some(name) = node.name() else { continue };
        let (t, _, _) = node.transform().decomposed();
        let prim = mesh.primitives().next()?;
        let m = mesh_from_primitive(&prim, blob)?;
        parts.push(NamedMeshPart {
            name: name.split('.').next().unwrap_or(name).to_owned(),
            pivot: Vec3::new(t[0], t[1], t[2]),
            mesh: m,
            launch: launch_point(&node),
        });
    }
    if parts.is_empty() { None } else { Some(parts) }
}

fn load_glb_rig(path: &std::path::Path) -> Option<Vec<super::units::RigPart>> {
    let parts: Vec<_> = load_named_parts(path)?.into_iter().filter_map(|part| {
        rig_group(&part.name).map(|group| super::units::RigPart { group, pivot: part.pivot, mesh: part.mesh, launch: part.launch })
    }).collect();
    (!parts.is_empty()).then_some(parts)
}

pub(crate) fn animal_parts(name: &str) -> Option<Vec<NamedMeshPart>> {
    load_named_parts(&models_root().join("props").join(format!("{name}.glb")))
}

/// Baked unit rig for the faction, falling back to the unsuffixed bake
/// (shared siege engines), then to the procedural rig.
pub fn unit_rig(kind: saladin_sim::UnitKind, faction: saladin_sim::Faction) -> Vec<super::units::RigPart> {
    let name = unit_kind_name(kind);
    let dir = models_root().join("units");
    let rig = load_glb_rig(&dir.join(format!("{name}_{}.glb", faction_name(faction))))
        .or_else(|| load_glb_rig(&dir.join(format!("{name}.glb"))));
    rig.unwrap_or_else(|| super::units::unit_rig(kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn imported_morphs_preserve_normal_deltas_through_team_baking() {
        let mut blob=Vec::new();
        for values in [[0.0f32,0.0,0.0,1.0,0.0,0.0,0.0,1.0,0.0],
            [0.0,0.0,1.0,0.0,0.0,1.0,0.0,0.0,1.0],
            [0.0,0.0,0.0,-1.0,0.0,1.0,0.0,0.0,0.0],
            [1.0,0.0,-1.0,1.0,0.0,-1.0,1.0,0.0,-1.0]] {
            for value in values { blob.extend_from_slice(&value.to_le_bytes()); }
        }
        for value in 0u32..3 { blob.extend_from_slice(&value.to_le_bytes()); }
        let document=serde_json::json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":blob.len()}],
            "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},
                {"buffer":0,"byteOffset":72,"byteLength":36},{"buffer":0,"byteOffset":108,"byteLength":36},
                {"buffer":0,"byteOffset":144,"byteLength":12}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
                {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},
                {"bufferView":2,"componentType":5126,"count":3,"type":"VEC3","min":[-1,0,0],"max":[0,0,1]},
                {"bufferView":3,"componentType":5126,"count":3,"type":"VEC3"},
                {"bufferView":4,"componentType":5125,"count":3,"type":"SCALAR"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"indices":4,
                "targets":[{"POSITION":2,"NORMAL":3}]}]}]});
        let gltf=gltf::Gltf::from_slice(&serde_json::to_vec(&document).unwrap()).unwrap();
        let mesh=mesh_from_primitive(&gltf.meshes().next().unwrap().primitives().next().unwrap(),&blob).unwrap();
        let mesh=super::super::bake_team(&mesh,0x527944);
        let targets=mesh.morph_targets().unwrap();
        assert_eq!(targets.len(),3);
        assert_eq!(targets[1].position,Vec3::new(-1.0,0.0,1.0));
        assert_eq!(targets[1].normal,Vec3::new(1.0,0.0,-1.0));
        assert_eq!(targets[1].tangent,Vec3::ZERO);
    }

    #[test]
    fn imported_surfaces_preserve_both_uv_channels_and_team_white() {
        let mut blob = Vec::new();
        for value in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0,
                      0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0] {
            blob.extend_from_slice(&value.to_le_bytes());
        }
        for _ in 0..12 { blob.extend_from_slice(&u16::MAX.to_le_bytes()); }
        for value in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 3.0, 0.0, 3.0, 0.0, 3.0, 0.0] {
            blob.extend_from_slice(&value.to_le_bytes());
        }
        for value in 0u32..3 { blob.extend_from_slice(&value.to_le_bytes()); }
        let document = serde_json::json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": blob.len()}],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 36},
                {"buffer": 0, "byteOffset": 72, "byteLength": 24},
                {"buffer": 0, "byteOffset": 96, "byteLength": 24},
                {"buffer": 0, "byteOffset": 120, "byteLength": 24},
                {"buffer": 0, "byteOffset": 144, "byteLength": 12}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0]},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 2, "componentType": 5123, "count": 3, "type": "VEC4", "normalized": true},
                {"bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC2"},
                {"bufferView": 4, "componentType": 5126, "count": 3, "type": "VEC2"},
                {"bufferView": 5, "componentType": 5125, "count": 3, "type": "SCALAR"}
            ],
            "meshes": [{"primitives": [{"attributes": {
                "POSITION": 0, "NORMAL": 1, "COLOR_0": 2, "TEXCOORD_0": 3, "TEXCOORD_1": 4
            }, "indices": 5}]}]
        });
        let gltf = gltf::Gltf::from_slice(&serde_json::to_vec(&document).unwrap()).unwrap();
        let primitive = gltf.meshes().next().unwrap().primitives().next().unwrap();
        let mesh = mesh_from_primitive(&primitive, &blob).unwrap();
        assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_UV_0), Some(VertexAttributeValues::Float32x2(v)) if v == &vec![[0.0,0.0],[1.0,0.0],[0.0,1.0]]));
        assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_UV_1), Some(VertexAttributeValues::Float32x2(v)) if v == &vec![[3.0,0.0];3]));
        assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_COLOR), Some(VertexAttributeValues::Float32x4(v)) if v == &vec![[1.0;4];3]));
        let owned = super::super::bake_team(&mesh, 0x527944);
        assert!(matches!(owned.attribute(Mesh::ATTRIBUTE_COLOR), Some(VertexAttributeValues::Float32x4(v)) if v.iter().all(|c| *c != [1.0;4])));
    }
}
