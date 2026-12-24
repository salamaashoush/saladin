//! The whole interface on a canvas without a graphics card: what fits, what a
//! press does, what keys reach, and what it costs to stand still.

#[path = "../../examples/gallery/mock.rs"]
mod mock;
#[path = "../../examples/gallery/scenes.rs"]
mod scenes;

mod fit;
mod hands;
mod memory;

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::{AssetPlugin, RenderAssetUsages};
use bevy::camera::{NormalizedRenderTarget, RenderTarget};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::picking::pointer::{Location, PointerAction, PointerButton, PointerId, PointerInput};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::time::TimeUpdateStrategy;
use bevy::window::{ExitCondition, PrimaryWindow, WindowPlugin};
use bevy::winit::WinitPlugin;
use saladin_bridge::{Act, BridgePlugin};
use saladin_interface::InterfacePlugin;
use saladin_interface::mount::{Acts, Stage};
use saladin_protocol::SimPlugin;
use std::time::Duration;

pub struct Table(pub App);

impl Table {
    pub fn new(size: UVec2) -> Table {
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .build()
                .disable::<WinitPlugin>()
                .disable::<bevy::log::LogPlugin>()
                .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
                .set(RenderPlugin {
                    render_creation: RenderCreation::Automatic(Box::new(WgpuSettings { backends: None, ..default() })),
                    ..default()
                })
                .set(AssetPlugin { file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").into(), ..default() }),
        )
        .add_plugins(ScheduleRunnerPlugin::default())
        .add_plugins((SimPlugin, BridgePlugin, InterfacePlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(50)))
        .init_resource::<Asked>()
        .add_systems(Last, |mut acts: MessageReader<Act>, mut all: ResMut<Asked>| all.0.extend(acts.read().cloned()));
        app.finish();
        app.cleanup();
        // Keys reach the focus by way of a window.
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        let mut table = Table(app);
        table.lay(size);
        table
    }

    /// Another screen of this size.
    pub fn lay(&mut self, size: UVec2) {
        let world = self.0.world_mut();
        let cameras: Vec<Entity> = world.query_filtered::<Entity, With<Camera>>().iter(world).collect();
        for e in cameras {
            world.entity_mut(e).despawn();
        }
        // Only its size is ever asked for, so it holds nothing.
        let mut image = Image::new_uninit(
            Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD,
        );
        image.data = None;
        let image = world.resource_mut::<Assets<Image>>().add(image);
        world.spawn((Camera2d, RenderTarget::Image(image.into()), IsDefaultUiCamera));
        self.frames(3);
    }

    pub fn world(&mut self) -> &mut World {
        self.0.world_mut()
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.0.update();
        }
    }

    pub fn show(&mut self, name: &str) {
        let scene = scenes::ALL.iter().find(|s| s.name == name).expect("a scene of this name");
        scenes::clear(self.world());
        self.frames(1);
        (scene.set)(self.world());
        self.frames(4);
        (scene.then)(self.world());
        // Long enough for panels to come to rest.
        self.frames(16);
        self.world().resource_mut::<Asked>().0.clear();
    }

    pub fn asked(&mut self) -> Vec<Act> {
        std::mem::take(&mut self.world().resource_mut::<Asked>().0)
    }

    fn point(&mut self, position: Vec2, action: PointerAction) {
        let world = self.world();
        let mut q = world.query::<&RenderTarget>();
        let Some(RenderTarget::Image(target)) = q.iter(world).next().cloned() else { panic!("no screen") };
        let location = Location { target: NormalizedRenderTarget::Image(target), position };
        world.write_message(PointerInput::new(PointerId::Mouse, location, action));
        self.frames(1);
    }

    pub fn hover(&mut self, at: Vec2) {
        self.point(at, PointerAction::Move { delta: Vec2::ONE });
        self.frames(1);
    }

    pub fn press(&mut self, at: Vec2, button: PointerButton) {
        self.hover(at);
        self.point(at, PointerAction::Press(button));
        self.point(at, PointerAction::Release(button));
        self.frames(2);
    }

    /// Middle of the thing on screen that does this when pressed.
    pub fn find(&mut self, wanted: impl Fn(&saladin_interface::action::UiAction) -> bool) -> Vec2 {
        let world = self.world();
        let mut q = world.query::<(&Acts, &UiGlobalTransform)>();
        q.iter(world)
            .find(|(a, _)| a.left.as_ref().is_some_and(&wanted))
            .map(|(_, t)| t.translation)
            .expect("something to press for it")
    }

    pub fn key(&mut self, key: KeyCode) {
        let logical_key = match key {
            KeyCode::Enter => Key::Enter,
            KeyCode::Tab => Key::Tab,
            KeyCode::Escape => Key::Escape,
            _ => Key::Unidentified(NativeKey::Unidentified),
        };
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.world().write_message(KeyboardInput {
                key_code: key,
                logical_key: logical_key.clone(),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
            self.frames(2);
        }
    }

    pub fn work(&mut self) -> saladin_interface::mount::Work {
        self.world().resource::<Stage>().work
    }
}

#[derive(Resource, Default)]
pub struct Asked(Vec<Act>);
