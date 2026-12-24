//! Everything that grows, and the loose stone it grows between.

mod bounds;
pub mod grass;
pub mod models;
pub mod plants;
pub mod ruins;
mod terraces;
mod timber;

use bevy::prelude::*;

pub struct FloraPlugin;

impl Plugin for FloraPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((grass::GrassPlugin, plants::PlantPlugin));
    }
}
