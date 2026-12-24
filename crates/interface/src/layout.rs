//! How large everything is. Screens are designed 1080 units high; the scale
//! makes that so on any monitor, times what the player asked for.

use crate::art::{SurfaceMaterial, Surfaces};
use crate::mount::Stage;
use bevy::prelude::*;
use bevy::ui::DefaultUiCamera;
use saladin_bridge::Settings;

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    /// In units of the design.
    pub size: Vec2,
    /// Physical pixels in one of them.
    pub scale: f32,
}

impl Default for Canvas {
    fn default() -> Canvas {
        Canvas { size: Vec2::new(1920., 1080.), scale: 1. }
    }
}

impl Canvas {
    /// The part that is used on a very wide screen, so that what belongs
    /// together is not two monitors apart.
    pub fn span(&self) -> f32 {
        self.size.x.min(self.size.y * 2.2)
    }

    /// Empty space at each side of that part.
    pub fn margin(&self) -> f32 {
        (self.size.x - self.span()) / 2.
    }

    /// Left and right of what hangs from the top middle. On a small screen it
    /// takes what the ledger and the tidings leave.
    pub fn crown(&self) -> (f32, f32) {
        if self.narrow() { (650., 345.) } else { (0., 0.) }
    }

    pub fn narrow(&self) -> bool {
        self.size.x < 1700.
    }
}

/// Text under four fifths of its size cannot be read on a small screen, so
/// there the design gets more room instead.
pub fn scale_for(physical: Vec2, window: f32, asked: f32) -> f32 {
    let wide = physical.x / 1500.;
    ((physical.y / 1080.).min(wide).max(0.8 * window.min(1.)) * asked).clamp(0.5, 6.)
}

fn fit(
    cameras: Query<&Camera>,
    default: DefaultUiCamera,
    settings: Res<Settings>,
    mut canvas: ResMut<Canvas>,
    mut ui: ResMut<UiScale>,
    mut surfaces: ResMut<Surfaces>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
) {
    let Some(camera) = default.get().and_then(|e| cameras.get(e).ok()) else { return };
    let (Some(physical), Some(window)) = (camera.physical_viewport_size(), camera.target_scaling_factor()) else { return };
    let scale = scale_for(physical.as_vec2(), window, settings.ui_scale);
    let next = Canvas { size: physical.as_vec2() / scale, scale };
    if *canvas != next {
        *canvas = next;
        ui.0 = scale / window;
        surfaces.rescale(scale, &mut materials);
    }
}

fn hang(mut commands: Commands, mut stage: ResMut<Stage>) {
    let root = commands
        .spawn((Node { width: percent(100), height: percent(100), position_type: PositionType::Absolute, ..default() }, bevy::picking::Pickable::IGNORE))
        .id();
    stage.root = Some(root);
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Canvas>().init_resource::<Stage>().add_systems(Startup, hang).add_systems(PreUpdate, fit);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_monitor_has_room_for_the_design() {
        for (w, h) in [(1280., 720.), (1366., 768.), (1920., 1080.), (2560., 1440.), (3840., 2160.), (3440., 1440.), (1920., 1200.), (1280., 1024.)] {
            let s = scale_for(Vec2::new(w, h), 1., 1.);
            let size = Vec2::new(w, h) / s;
            assert!(size.x >= 1490. && size.y >= 890., "{w}x{h}: {size}");
            assert!(s >= 0.8 * 0.99, "{w}x{h}: small text at {s}");
        }
    }
}
