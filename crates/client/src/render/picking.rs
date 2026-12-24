use super::animal_render::Bounds;
use super::models::RigGroup;
use super::sync::{RenderMap, RigHandle};
use bevy::ecs::system::SystemParam;
use bevy::camera::{primitives::Aabb, visibility::NoAutoAabb};
use bevy::prelude::*;

#[derive(Component)]
pub struct UnitPickBounds(pub(crate) Vec<(Entity, Bounds)>);

#[derive(Component)]
pub struct StaticPickBounds(pub(crate) Bounds);

pub fn cache_static_bounds(
    mut commands: Commands,
    meshes: Res<Assets<Mesh>>,
    changed: Query<(Entity, &Mesh3d, Option<&Aabb>, Has<NoAutoAabb>),
        (Or<(With<super::sync::RenderRoot>, With<super::sync::Scaffold>)>, Or<(Changed<Mesh3d>, Changed<Aabb>)>)>,
) {
    for (entity, mesh, bounds, controlled) in &changed {
        let posed = bounds.filter(|_| controlled).map(|bounds| Bounds {
            min: Vec3::from(bounds.min()), max: Vec3::from(bounds.max()),
        });
        if let Some(bounds) = posed.or_else(|| meshes.get(&mesh.0).and_then(Bounds::mesh)) {
            commands.entity(entity).insert(StaticPickBounds(bounds));
        }
    }
}

pub(crate) fn mesh_bounds(rig: &[RigHandle], meshes: &Assets<Mesh>) -> Vec<(RigGroup, Bounds)> {
    rig.iter()
        .filter(|part| {
            !matches!(
                part.group,
                RigGroup::WeaponL
                    | RigGroup::WeaponR
                    | RigGroup::StringTop
                    | RigGroup::StringBottom
            )
        })
        .filter_map(|part| Some((part.group, stable_mesh_bounds(meshes.get(&part.mesh)?)?)))
        .collect()
}

fn stable_mesh_bounds(mesh: &Mesh) -> Option<Bounds> {
    let Ok(morphs)=mesh.try_morph_targets() else {return Bounds::mesh(mesh)};
    let Some(positions)=mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).ok().and_then(|values|values.as_float3()) else {return Bounds::mesh(mesh)};
    let mut min=Vec3::splat(f32::INFINITY);
    let mut max=Vec3::splat(f32::NEG_INFINITY);
    for (i,position) in positions.iter().enumerate() {
        if morphs.iter().skip(i).step_by(positions.len()).any(|delta|delta.position.length_squared()>1e-10) { continue; }
        let position=Vec3::from_array(*position);
        min=min.min(position);max=max.max(position);
    }
    if min.is_finite() { Some(Bounds { min,max }) } else { Bounds::mesh(mesh) }
}

#[derive(SystemParam)]
pub struct ScenePicking<'w, 's> {
    map: Res<'w, RenderMap>,
    bounds: Query<'w, 's, &'static UnitPickBounds>,
    static_bounds: Query<'w, 's, &'static StaticPickBounds>,
    children: Query<'w, 's, &'static Children>,
    transforms: Query<'w, 's, &'static GlobalTransform>,
}

impl ScenePicking<'_, '_> {
    pub fn static_intersection(&self, id: u64, ray: Ray3d) -> Option<f32> {
        let root = self.map.0.get(&id)?;
        self.children.get(*root).into_iter().flat_map(|children| children.iter())
            .chain(std::iter::once(*root))
            .filter_map(|entity| {
                let bounds = self.static_bounds.get(entity).ok()?.0;
                let transform = self.transforms.get(entity).ok()?;
                bounds.transformed(transform.affine()).intersection(ray)
            }).min_by(f32::total_cmp)
    }

    pub fn intersection(&self, id: u64, ray: Ray3d) -> Option<f32> {
        let root = self.map.0.get(&id)?;
        self.bounds
            .get(*root)
            .ok()?
            .0
            .iter()
            .filter_map(|(part, bounds)| {
                let transform = self.transforms.get(*part).ok()?;
                bounds.transformed(transform.affine()).intersection(ray)
            })
            .min_by(f32::total_cmp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::SystemState;
    use super::super::sync::{RenderRoot, Scaffold};

    #[test]
    fn a_later_shared_building_keeps_picking_after_mesh_gpu_extraction() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>().add_systems(Update, cache_static_bounds);
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(Cuboid::new(2.0, 6.0, 2.0));
        app.world_mut().spawn((RenderRoot(1), Mesh3d(mesh.clone())));
        app.update();
        app.world_mut().resource_mut::<Assets<Mesh>>().get_mut(&mesh).unwrap().take_gpu_data().unwrap();
        let second = app.world_mut().spawn((RenderRoot(2), Mesh3d(mesh))).id();
        app.update();
        let bounds = app.world().get::<StaticPickBounds>(second).expect("new instance still has its model bounds").0;
        assert!(bounds.intersection(Ray3d::new(Vec3::new(0.0, 2.0, 5.0), Dir3::NEG_Z)).is_some());
        assert!(bounds.intersection(Ray3d::new(Vec3::new(2.0, 2.0, 5.0), Dir3::NEG_Z)).is_none());
    }

    #[test]
    fn an_open_gates_controlled_bounds_remain_pickable_beyond_the_closed_mesh() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>().add_systems(Update, cache_static_bounds);
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(Cuboid::new(1.0, 1.0, 0.2));
        let gate = app.world_mut().spawn((RenderRoot(1), Mesh3d(mesh), NoAutoAabb,
            Aabb::from_min_max(Vec3::new(-0.5, -0.5, -0.1), Vec3::new(0.5, 0.5, 0.1)))).id();
        app.update();
        let ray = Ray3d::new(Vec3::new(2.0, 0.0, 0.8), Dir3::NEG_X);
        assert!(app.world().get::<StaticPickBounds>(gate).unwrap().0.intersection(ray).is_none());
        app.world_mut().entity_mut(gate).insert(Aabb::from_min_max(
            Vec3::new(-0.5, -0.5, -0.1), Vec3::new(0.5, 0.5, 1.0)));
        app.update();
        assert!(app.world().get::<StaticPickBounds>(gate).unwrap().0.intersection(ray).is_some());
    }

    #[test]
    fn rowing_blades_do_not_claim_empty_water_beside_the_hull() {
        use bevy::mesh::morph::MorphAttributes;
        let mut mesh=Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList,bevy::asset::RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION,vec![[-0.3,0.0,-0.8],[0.3,0.8,0.8],[1.3,0.0,0.0]]);
        mesh.set_morph_targets(vec![MorphAttributes::new(Vec3::ZERO,Vec3::ZERO,Vec3::ZERO),
            MorphAttributes::new(Vec3::ZERO,Vec3::ZERO,Vec3::ZERO),
            MorphAttributes::new(Vec3::new(0.0,0.2,0.3),Vec3::ZERO,Vec3::ZERO)]);
        let bounds=stable_mesh_bounds(&mesh).unwrap();
        assert!(bounds.intersection(Ray3d::new(Vec3::new(1.0,0.4,3.0),Dir3::NEG_Z)).is_none());
        assert!(bounds.intersection(Ray3d::new(Vec3::new(0.0,0.4,3.0),Dir3::NEG_Z)).is_some());
    }

    #[test]
    fn upgraded_meshes_and_scaffolds_are_pickable_above_the_old_building() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>().init_resource::<RenderMap>()
            .add_systems(Update, cache_static_bounds);
        let short = app.world_mut().resource_mut::<Assets<Mesh>>().add(Cuboid::new(1.0, 1.0, 1.0));
        let tall = app.world_mut().resource_mut::<Assets<Mesh>>().add(Cuboid::new(1.0, 6.0, 1.0));
        let root = app.world_mut().spawn((RenderRoot(42), Mesh3d(short.clone()), GlobalTransform::IDENTITY)).id();
        app.world_mut().resource_mut::<RenderMap>().0.insert(42, root);
        let ray = Ray3d::new(Vec3::new(0.0, 2.0, 5.0), Dir3::NEG_Z);
        app.update();
        let mut picking = SystemState::<ScenePicking>::new(app.world_mut());
        assert!(picking.get(app.world()).unwrap().static_intersection(42, ray).is_none());
        app.world_mut().entity_mut(root).insert(Mesh3d(tall.clone()));
        app.update();
        assert!(picking.get(app.world()).unwrap().static_intersection(42, ray).is_some());
        app.world_mut().entity_mut(root).insert(Mesh3d(short));
        app.world_mut().spawn((Scaffold, Mesh3d(tall), GlobalTransform::IDENTITY, ChildOf(root)));
        app.update();
        assert!(picking.get(app.world()).unwrap().static_intersection(42, ray).is_some(),
            "the visible scaffold belongs to its construction site");
    }
}
