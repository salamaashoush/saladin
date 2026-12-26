//! Ditches and trenches are dug out of the land itself, so that men go down into them, grass
//! hangs over their lips and shadow lies in them. The bed lies on the lattice the
//! ground is drawn from: only the chunks a spade has touched are made again.

use std::collections::{BTreeMap, BTreeSet};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use saladin_bridge::{MatchScoped, Screen};

use super::GroundChunk;
use super::mesh::{self, CHUNK};
use crate::render::actors::ActorSystems;
use crate::render::actors::scene::{ActorScene, GroundDraw, GroundLook};
use crate::render::actors::catalogue::long;
use crate::render::core::sim_source::{APRON, LATTICE};
use crate::render::core::world_maps::WorldMaps;
use crate::terrain::{HeightField, Spade};

/// Seconds between two looks at what the diggers have done.
const PAUSE: f32 = 0.4;
/// Steps a ditch is dug in.
const SPITS: f32 = 6.0;

#[derive(Clone, Copy, PartialEq)]
struct Cut {
    spade: Spade,
    fill: Option<Fill>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fill {
    Water,
    Pitch,
}

impl Fill {
    /// From the lip down to it.
    fn under(self) -> f32 {
        long(match self {
            Self::Water => "ditch_water",
            Self::Pitch => "pitch_fill",
        })
    }

    fn look(self) -> StandardMaterial {
        let (base_color, perceptual_roughness) = match self {
            Self::Water => (Color::srgb(0.13, 0.23, 0.25), 0.12),
            Self::Pitch => (Color::srgb(0.045, 0.038, 0.034), 0.30),
        };
        StandardMaterial { base_color, perceptual_roughness, reflectance: 0.5, ..default() }
    }
}

fn cut(ground: &GroundDraw) -> Option<Cut> {
    let (deep, fill) = match ground.look {
        GroundLook::Road => return None,
        GroundLook::Ditch => ("ditch_deep", ground.wet.then_some(Fill::Water)),
        GroundLook::Pitch => ("pitch_deep", (ground.done >= 1.0).then_some(Fill::Pitch)),
    };
    let toward = ground.slant.map(|off| (off.x.signum() as i32, off.y.signum() as i32));
    Some(Cut { spade: Spade { deep: (ground.done * SPITS).ceil() / SPITS * long(deep), toward }, fill })
}

#[derive(Default)]
struct Dug {
    /// The land these were dug in.
    land: u64,
    mapped: bool,
    cuts: BTreeMap<(i32, i32), Cut>,
    drawn: Vec<Entity>,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, dig.after(ActorSystems::Draw).run_if(in_state(Screen::Playing)));
}

fn dig(
    mut commands: Commands,
    time: Res<Time<Real>>,
    scene: Res<ActorScene>,
    field: Option<ResMut<HeightField>>,
    mut maps: ResMut<WorldMaps>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
    chunks: Query<&GroundChunk>,
    (mut dug, mut waited): (Local<Dug>, Local<f32>),
) {
    let Some(mut field) = field else { return };
    *waited += time.delta_secs();
    let land = field.fields().digest;
    if dug.land != land {
        *dug = Dug { land, ..default() };
    } else if *waited < PAUSE {
        return;
    }
    *waited = 0.0;
    let cuts: BTreeMap<(i32, i32), Cut> = scene
        .grounds
        .iter()
        .filter_map(|g| Some(((g.at.x.floor() as i32, g.at.y.floor() as i32), cut(g)?)))
        .collect();
    let mapped = maps.ready(land);
    let same = cuts == dug.cuts;
    if same && (mapped == dug.mapped || cuts.is_empty()) {
        dug.mapped = mapped;
        return;
    }
    if !same {
        let new = |(at, cut): (&(i32, i32), &Cut)| (dug.cuts.get(at) != Some(cut)).then_some(*at);
        let gone = dug.cuts.keys().filter(|at| !cuts.contains_key(at)).copied();
        let touched: BTreeSet<(usize, usize)> = cuts.iter().filter_map(new).chain(gone).flat_map(chunks_about).collect();
        field.dig(&cuts.iter().map(|(at, cut)| (*at, cut.spade)).collect());
        for chunk in chunks.iter().filter(|c| touched.contains(&c.at)) {
            let (cx, cz) = chunk.at;
            for (step, level) in [1, 2].into_iter().zip(&chunk.levels) {
                let _ = meshes.insert(level.id(), mesh::chunk(&field, cx, cz, step));
            }
            if let Some(shade) = &chunk.shade {
                let _ = meshes.insert(shade.id(), mesh::shadow_proxy(&field, cx, cz));
            }
        }
        dug.drawn.drain(..).for_each(|old| commands.entity(old).try_despawn());
        for fill in [Fill::Water, Fill::Pitch] {
            let Some(sheet) = pool(&cuts, fill, &field.fields().ground) else { continue };
            let look = MeshMaterial3d(plain.add(fill.look()));
            dug.drawn.push(commands.spawn((Mesh3d(meshes.add(sheet)), look, NotShadowCaster, MatchScoped)).id());
        }
    }
    maps.show_ground(field.ground(), &mut images);
    (dug.cuts, dug.mapped) = (cuts, mapped);
}

/// Every chunk that draws a corner of this tile, or shades one beside it.
fn chunks_about((x, z): (i32, i32)) -> impl Iterator<Item = (usize, usize)> {
    let of = |v: i32| (v + APRON as i32).max(0) as usize / CHUNK;
    [(-1, -1), (1, -1), (-1, 1), (1, 1)].into_iter().map(move |(dx, dz)| (of(x + dx), of(z + dz)))
}

fn lip(ground: &[f32], x: i32, z: i32) -> f32 {
    let place = |v: i32| ((v + APRON as i32) * 2).clamp(0, LATTICE as i32 - 1) as usize;
    ground[place(z) * LATTICE + place(x)]
}

/// What stands in the tiles filled with this. It lies under the lowest lip of
/// each, and falls evenly from one to the next.
fn pool(cuts: &BTreeMap<(i32, i32), Cut>, fill: Fill, ground: &[f32]) -> Option<Mesh> {
    const CORNERS: [(i32, i32); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];
    let levels: BTreeMap<(i32, i32), f32> = cuts
        .iter()
        .filter(|(_, cut)| cut.fill == Some(fill))
        .map(|(&(x, z), _)| ((x, z), CORNERS.map(|(dx, dz)| lip(ground, x + dx, z + dz)).into_iter().fold(f32::MAX, f32::min)))
        .collect();
    let level = |x: i32, z: i32| {
        let about: Vec<f32> = CORNERS.iter().filter_map(|(dx, dz)| levels.get(&(x - dx, z - dz)).copied()).collect();
        about.iter().sum::<f32>() / about.len() as f32 - fill.under()
    };
    let (mut positions, mut indices) = (Vec::new(), Vec::new());
    for &(x, z) in levels.keys() {
        let first = positions.len() as u32;
        positions.extend(CORNERS.map(|(dx, dz)| [(x + dx) as f32, level(x + dx, z + dz), (z + dz) as f32]));
        indices.extend(mesh::cell(first, first + 1, first + 2, first + 3, false));
    }
    if positions.is_empty() {
        return None;
    }
    let up = vec![[0.0f32, 1.0, 0.0]; positions.len()];
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_indices(Indices::U32(indices)),
    )
}
