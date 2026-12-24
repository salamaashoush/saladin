use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

const SCROLL_LINE: f32 = 48.0;

#[derive(Component, Default)]
pub struct ScrollContext(pub u64);

pub fn scroll_panels<Marker: Component>(
    mut wheel: MessageReader<MouseWheel>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut panels: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility, &mut ScrollPosition, Ref<ScrollContext>), With<Marker>>,
) {
    let events: Vec<_> = wheel.read().copied().collect();
    for (node, transform, visibility, mut scroll, context) in &mut panels {
        let mut position = if context.is_changed() { 0.0 } else { scroll.y };
        let hovered = windows.single().ok().and_then(|(entity, window)| {
            let cursor = window.physical_cursor_position()?;
            let local = transform.try_inverse()?.transform_point2(cursor);
            (visibility.get() && Rect::from_center_size(Vec2::ZERO, node.size()).contains(local))
                .then_some(entity)
        });
        for event in &events {
            if hovered != Some(event.window) { continue; }
            position -= event.y * match event.unit {
                MouseScrollUnit::Line => SCROLL_LINE,
                MouseScrollUnit::Pixel => node.inverse_scale_factor(),
            };
        }
        let limit = ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
        let position = position.clamp(0.0, limit);
        if scroll.y != position {
            scroll.y = position;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::DVec2;

    #[derive(Component)]
    struct Panel;

    fn app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_message::<MouseWheel>()
            .insert_resource(UiScale(2.0))
            .add_systems(Update, scroll_panels::<Panel>);
        let mut window = Window::default();
        window.resolution.set_scale_factor_override(Some(2.0));
        window.set_physical_cursor_position(Some(DVec2::new(300.0, 300.0)));
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        let panel = app.world_mut().spawn((
            Panel,
            ScrollContext::default(),
            ComputedNode {
                size: Vec2::splat(200.0),
                content_size: Vec2::new(200.0, 600.0),
                inverse_scale_factor: 0.25,
                ..default()
            },
            UiGlobalTransform::from_translation(Vec2::splat(300.0)),
            InheritedVisibility::VISIBLE,
            ScrollPosition::default(),
        )).id();
        (app, window, panel)
    }

    fn wheel(app: &mut App, window: Entity, unit: MouseScrollUnit, y: f32) {
        app.world_mut().write_message(MouseWheel {
            unit, x: 0.0, y, window, phase: bevy::input::touch::TouchPhase::Moved,
        });
        app.update();
    }

    #[test]
    fn sidebar_scrolling_uses_physical_hit_testing_and_ui_logical_offsets() {
        let (mut app, window, panel) = app();
        wheel(&mut app, window, MouseScrollUnit::Pixel, -40.0);
        assert_eq!(app.world().get::<ScrollPosition>(panel).unwrap().y, 10.0);
        wheel(&mut app, window, MouseScrollUnit::Line, -100.0);
        assert_eq!(app.world().get::<ScrollPosition>(panel).unwrap().y, 100.0);
        app.world_mut().get_mut::<Window>(window).unwrap()
            .set_physical_cursor_position(Some(DVec2::new(100.0, 100.0)));
        wheel(&mut app, window, MouseScrollUnit::Line, 10.0);
        assert_eq!(app.world().get::<ScrollPosition>(panel).unwrap().y, 100.0);
        app.world_mut().get_mut::<ComputedNode>(panel).unwrap().content_size.y = 100.0;
        app.update();
        assert_eq!(app.world().get::<ScrollPosition>(panel).unwrap().y, 0.0);
    }

    #[test]
    fn sidebar_position_survives_content_refresh_but_resets_for_new_context() {
        let (mut app, window, panel) = app();
        wheel(&mut app, window, MouseScrollUnit::Line, -1.0);
        assert_eq!(app.world().get::<ScrollPosition>(panel).unwrap().y, SCROLL_LINE);
        app.world_mut().get_mut::<ComputedNode>(panel).unwrap().content_size.y = 680.0;
        app.update();
        assert_eq!(app.world().get::<ScrollPosition>(panel).unwrap().y, SCROLL_LINE);
        app.world_mut().get_mut::<ScrollContext>(panel).unwrap().0 = 1;
        app.update();
        assert_eq!(app.world().get::<ScrollPosition>(panel).unwrap().y, 0.0);
        wheel(&mut app, window, MouseScrollUnit::Line, -1.0);
        app.world_mut().get_mut::<ScrollContext>(panel).unwrap().0 = 2;
        app.update();
        assert_eq!(app.world().get::<ScrollPosition>(panel).unwrap().y, 0.0);
    }
}
