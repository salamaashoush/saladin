//! Everything between the lit scene and the interface.

pub mod camera_stack;
pub mod composite;
pub mod fullscreen;
pub mod grade;

use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::RenderApp;

/// Cameras that look at the world get the composite and the grade. The
/// minimap renders its own flat scene and must stay untouched.
#[derive(Component, Clone, Copy, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct WorldView;

pub struct PostPlugin;

impl Plugin for PostPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractComponentPlugin::<WorldView>::default(),
            camera_stack::CameraStackPlugin,
            composite::CompositePlugin,
            grade::GradePlugin,
        ));
    }
}
