//! Scenery: deposits, crops and carcasses that come and go with the game. Trees
//! are listed with them and drawn in `flora::timber`, among the rest of the wood.

use std::collections::{HashMap, HashSet};

use bevy::camera::visibility::NoAutoAabb;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;

use super::catalogue::CATALOGUE;
use super::figures::seed;
use super::material::{ActorRow, FLAG_SCENERY, MAX_SCENERY, Rows, SCENERY_MATERIAL, SCENERY_ROWS, pack_colour};
use super::models::{Model, Models};
use super::scene::{ActorId, ActorScene, PropDraw};
use super::view::{Lens, level};

/// Height in pixels below which each coarser mesh takes over.
const BORDERS: [f32; 3] = [210.0, 80.0, 30.0];
/// Things this low throw no shadow worth drawing again for every cascade.
const SHADOW_HEIGHT: f32 = 0.22;

pub fn is_tree(look: &str) -> bool {
    look.starts_with("tree_")
}

#[derive(Component)]
pub struct Prop {
    pub draw: PropDraw,
    row: u32,
    level: usize,
    height: f32,
}

impl Prop {
    pub fn level(&self) -> usize {
        self.level
    }

    /// Its place in the table the shader reads.
    pub fn row(&self) -> u32 {
        self.row
    }
}

#[derive(Resource)]
struct Scenery {
    props: HashMap<ActorId, Entity>,
    rows: Rows<ActorRow>,
    seen: u64,
    /// Told of, but their models were not there yet.
    waiting: HashSet<ActorId>,
    eye: Vec3,
}

impl Default for Scenery {
    fn default() -> Self {
        Self {
            props: HashMap::new(),
            rows: Rows::new(MAX_SCENERY),
            seen: 0,
            waiting: HashSet::new(),
            eye: Vec3::ZERO,
        }
    }
}

pub struct PropsPlugin;

impl Plugin for PropsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Scenery>()
            .add_systems(Update, (match_props, thin).chain().in_set(super::ActorSystems::Draw))
            .add_systems(PostUpdate, upload.before(bevy::asset::AssetEventSystems));
    }
}

fn upload(mut scenery: ResMut<Scenery>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    scenery.rows.upload(&SCENERY_ROWS, &mut buffers);
}

fn row(draw: &PropDraw, model: &Model) -> ActorRow {
    ActorRow {
        // Neutral is one half, so a tint can brighten as well as darken.
        colour: pack_colour(draw.tint * 0.5),
        flags: FLAG_SCENERY,
        unit: model.unit,
        seed: seed(draw.id, 9),
        health: CATALOGUE.prop(draw.look).sway,
        ..default()
    }
}

fn place(draw: &PropDraw) -> Transform {
    Transform { translation: draw.at, rotation: draw.turn, scale: draw.scale }
}

fn raise(commands: &mut Commands, rows: &mut Rows<ActorRow>, draw: &PropDraw, model: &Model) -> Option<Entity> {
    let Some(index) = rows.take(row(draw, model)) else {
        warn_once!("more than {MAX_SCENERY} pieces of scenery; the rest are not drawn");
        return None;
    };
    let mut entity = commands.spawn((
        Prop { draw: *draw, row: index, level: 2, height: model.unit * draw.scale.y },
        Mesh3d(model.levels[2].clone()),
        MeshMaterial3d(SCENERY_MATERIAL),
        MeshTag::new(index),
        model.bounds,
        NoAutoAabb,
        place(draw),
    ));
    if model.unit * draw.scale.y < SHADOW_HEIGHT {
        entity.insert(bevy::light::NotShadowCaster);
    }
    Some(entity.id())
}

fn match_props(
    mut commands: Commands,
    scene: Res<ActorScene>,
    mut scenery: ResMut<Scenery>,
    mut models: ResMut<Models>,
    mut props: Query<(&mut Prop, &mut Transform)>,
) {
    let fresh = scenery.seen != scene.revision;
    let scenery = &mut *scenery;
    let restood = scene.restood(scenery.seen);
    scenery.seen = scene.revision;
    let ids = restood.filter(|_| fresh).unwrap_or(&[]).iter().copied().chain(std::mem::take(&mut scenery.waiting));
    let told: Vec<&PropDraw> = match restood {
        Some(_) => ids.filter_map(|id| scene.standing.get(id)).collect(),
        None => scene.standing.iter().collect(),
    };
    for draw in told.into_iter().chain(&scene.props).filter(|draw| !is_tree(draw.look)) {
        let current = scenery.props.get(&draw.id).copied();
        if let Some((mut prop, mut transform)) = current.and_then(|e| props.get_mut(e).ok()) {
            if prop.draw == *draw {
                continue;
            }
            if prop.draw.look == draw.look {
                transform.set_if_neq(place(draw));
                let mut row = scenery.rows.rows[prop.row as usize];
                row.colour = pack_colour(draw.tint * 0.5);
                scenery.rows.set(prop.row, row);
                prop.draw = *draw;
                continue;
            }
            if models.prop(draw.look).is_none() {
                scenery.waiting.insert(draw.id);
                continue;
            }
            scenery.rows.give_back(prop.row);
            commands.entity(current.expect("just looked up")).despawn();
            scenery.props.remove(&draw.id);
        } else if current.is_some() {
            continue;
        }
        let Some(model) = models.prop(draw.look) else {
            scenery.waiting.insert(draw.id);
            continue;
        };
        if let Some(entity) = raise(&mut commands, &mut scenery.rows, draw, model) {
            scenery.props.insert(draw.id, entity);
            scenery.eye = Vec3::INFINITY;
        }
    }
    if !fresh {
        return;
    }
    let present: HashSet<_> = scene.props.iter().map(|p| p.id).collect();
    let Scenery { props: entities, rows, .. } = scenery;
    entities.retain(|id, entity| {
        if present.contains(id) || scene.standing.get(*id).is_some() {
            return true;
        }
        let Ok((prop, _)) = props.get(*entity) else { return true };
        rows.give_back(prop.row);
        commands.entity(*entity).despawn();
        false
    });
}

fn thin(
    lens: Lens,
    mut scenery: ResMut<Scenery>,
    mut models: ResMut<Models>,
    mut props: Query<(&mut Prop, &mut Mesh3d)>,
) {
    let Some(eye) = lens.eye() else { return };
    if scenery.eye.distance_squared(eye.at) < 0.04 {
        return;
    }
    scenery.eye = eye.at;
    for (mut prop, mut mesh) in &mut props {
        let wanted = level(eye.pixels(prop.draw.at, prop.height.max(0.25)), BORDERS, prop.level);
        if wanted != prop.level && let Some(model) = models.prop(prop.draw.look) {
            mesh.0 = model.levels[wanted].clone();
            prop.level = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_tint_moves_no_entity_and_a_vanished_prop_frees_its_row() {
        let mut app = super::super::models::tests::asset_app();
        app.init_asset::<ShaderBuffer>()
            .init_resource::<ActorScene>()
            .add_plugins((super::super::models::ModelsPlugin, PropsPlugin));
        app.finish();
        app.cleanup();
        let draw = PropDraw { id: 4, look: "lode_stone_1", at: Vec3::X, turn: Quat::IDENTITY, scale: Vec3::ONE, tint: Vec3::ONE };
        let mut scene = app.world_mut().resource_mut::<ActorScene>();
        scene.begin(0.0);
        scene.props.push(draw);
        let started = std::time::Instant::now();
        while app.world().resource::<Scenery>().props.is_empty() {
            app.update();
            assert!(started.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        app.update();
        let entity = app.world().resource::<Scenery>().props[&4];
        let mut scene = app.world_mut().resource_mut::<ActorScene>();
        scene.begin(0.0);
        scene.props.push(PropDraw { tint: Vec3::splat(0.5), ..draw });
        app.update();
        assert_eq!(app.world().resource::<Scenery>().props[&4], entity);
        assert_eq!(app.world().resource::<Scenery>().rows.rows[0].colour, pack_colour(Vec3::splat(0.25)));
        app.world_mut().resource_mut::<ActorScene>().begin(0.0);
        app.update();
        assert!(app.world().get_entity(entity).is_err());

        // What stands is told once and stays until it is taken away.
        let drawn = |app: &App| app.world().resource::<Scenery>().props.len();
        for told in [Some(draw), None, None] {
            let mut scene = app.world_mut().resource_mut::<ActorScene>();
            scene.begin(0.0);
            told.into_iter().for_each(|draw| scene.standing.set(draw));
            app.update();
            assert_eq!(drawn(&app), 1);
        }
        let mut scene = app.world_mut().resource_mut::<ActorScene>();
        scene.begin(0.0);
        scene.standing.take(4);
        app.update();
        assert_eq!(drawn(&app), 0);
        assert_eq!(app.world_mut().resource_mut::<Scenery>().rows.take(ActorRow::default()), Some(0));
    }
}
