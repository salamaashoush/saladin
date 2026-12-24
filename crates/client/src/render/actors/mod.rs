//! People, animals, engines, buildings and scenery, drawn from plain
//! descriptions in [`scene::ActorScene`].

pub mod banners;
pub mod catalogue;
pub mod clips;
pub mod figures;
pub mod marks;
pub mod material;
pub mod models;
pub mod pick;
pub mod pose;
pub mod props;
pub mod rig;
pub mod ladders;
pub mod scaffold;
pub mod scene;
pub mod shape;
pub mod showcase;
pub mod simplify;
pub mod structures;
pub mod texture;
pub mod view;

use bevy::prelude::*;

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActorSystems {
    /// Whoever owns the game state fills the scene here.
    Describe,
    Draw,
}

pub struct ActorsPlugin;

impl Plugin for ActorsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<scene::ActorScene>()
            .configure_sets(Update, (ActorSystems::Describe, ActorSystems::Draw).chain())
            .add_plugins((
                material::ActorMaterialPlugin,
                models::ModelsPlugin,
                figures::FiguresPlugin,
                structures::StructuresPlugin,
                ladders::LaddersPlugin,
                scaffold::ScaffoldPlugin,
                props::PropsPlugin,
                banners::BannersPlugin,
                marks::MarksPlugin,
                showcase::ShowcasePlugin,
            ));
    }
}
