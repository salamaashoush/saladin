//! F3-togglable perf overlay (port of the TS perf HUD): smoothed FPS + frame
//! time, entity tallies and the slowest GPU spans.

use crate::UiFont;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use saladin_protocol::{Building, ResourceNode, Unit};

const GPU_ROWS: usize = 16;

#[derive(Component)]
pub struct PerfText;

/// `SALADIN_PERF=1` starts the overlay on, so the screenshot harness can read
/// a frame time without anyone pressing F3.
#[derive(Resource)]
pub struct PerfVisible(pub bool);

impl Default for PerfVisible {
    fn default() -> Self {
        PerfVisible(std::env::var("SALADIN_PERF").is_ok())
    }
}

pub fn setup_perf(mut commands: Commands, font: Res<UiFont>) {
    commands.spawn((
        PerfText,
        Pickable::IGNORE,
        Text::new(""),
        TextFont { font: font.0.clone().into(), font_size: FontSize::Px(12.0), ..default() },
        TextColor(Color::srgb(0.61, 0.94, 0.42)),
        bevy::text::LineHeight::RelativeToFont(1.35),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(90.0),
            right: Val::Px(20.0),
            padding: UiRect::all(Val::Px(8.0)),
            ..default()
        },
        Visibility::Hidden,
        GlobalZIndex(300),
        BackgroundColor(Color::srgba(0.02, 0.035, 0.04, 0.9)),
    ));
}

pub fn update_perf(
    keys: Res<ButtonInput<KeyCode>>,
    diagnostics: Res<DiagnosticsStore>,
    memory: Res<crate::render::core::memory::VideoMemory>,
    mut visible: ResMut<PerfVisible>,
    q_units: Query<(), With<Unit>>,
    q_buildings: Query<(), With<Building>>,
    q_nodes: Query<(), With<ResourceNode>>,
    mut q: Query<(&mut Text, &mut Visibility), With<PerfText>>,
) {
    if keys.just_pressed(KeyCode::F3) {
        visible.0 = !visible.0;
    }
    let Ok((mut text, mut vis)) = q.single_mut() else { return };
    *vis = if visible.0 { Visibility::Visible } else { Visibility::Hidden };
    if !visible.0 {
        return;
    }
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let mut line = format!(
        "FPS {:.0}  ({:.2}ms)\nunits {}  bld {}  nodes {}",
        fps,
        ms,
        q_units.iter().count(),
        q_buildings.iter().count(),
        q_nodes.iter().count(),
    );
    if let Some(video) = memory.line() {
        line.push('\n');
        line.push_str(&video);
    }
    let spans = crate::render::core::timings::gpu_spans(&diagnostics);
    for (name, ms) in spans.iter().take(GPU_ROWS) {
        line.push_str(&format!("\n{name}  {ms:.2}"));
    }
    // the harness reads a frame time out of a PNG otherwise, which is a poor
    // way to sample five runs
    if std::env::var("SALADIN_PERF").is_ok() {
        eprintln!("PERF {}", line.replace('\n', "  "));
    }
    **text = line;
}
