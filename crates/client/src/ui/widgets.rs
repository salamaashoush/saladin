//! Text, cost formatting, notification backgrounds and font atlas preparation.

use super::assets::UiAssets;
use crate::UiFont;
use bevy::prelude::*;
use bevy::ui::widget::NodeImageMode;
use saladin_sim::ResourceCost;

/// Every font size the HUD/menus use — the atlas pre-warm rasterizes the whole
/// charset at each of these once at startup, so the glyph atlas never grows
/// (and never copy-resizes) mid-game. Mid-run atlas resizes corrupt glyphs on
/// this driver, which is what shredded the text.
pub const ALL_FONT_SIZES: [f32; 9] = [10.0, 11.0, 12.0, 13.0, 16.0, 18.0, 20.0, 30.0, 48.0];

/// One hidden text node per size, containing all printable ASCII.
pub fn prewarm_font_atlas(mut commands: Commands, font: Res<UiFont>, title: Option<Res<crate::UiTitleFont>>) {
    let charset: String = (32u8..127).map(|c| c as char).collect();
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, left: Val::Px(-4000.0), ..default() },
            Visibility::Hidden,
        ))
        .with_children(|p| {
            if let Some(title) = title {
                p.spawn((Text::new(charset.clone()), TextFont { font: title.0.clone().into(),
                    font_size: FontSize::Px(72.0), ..default() }));
            }
            let mut sizes = ALL_FONT_SIZES.to_vec();
            sizes.extend_from_slice(super::command_center::FONT_SIZES);
            sizes.extend_from_slice(super::menu::FONT_SIZES);
            sizes.sort_by(f32::total_cmp);
            sizes.dedup();
            for size in sizes {
                p.spawn((
                    Text::new(charset.clone()),
                    TextFont { font: font.0.clone().into(), font_size: FontSize::Px(size), ..default() },
                ));
            }
        });
}

pub fn label(p: &mut ChildSpawnerCommands, font: &UiFont, text: &str, size: f32, color: Color) {
    p.spawn((
        Text::new(text),
        TextFont { font: font.0.clone().into(), font_size: FontSize::Px(size), ..default() },
        TextColor(color),
        bevy::text::LineHeight::RelativeToFont(1.3),
    ));
}

/// "12 Wood, 5 Stone" cost line for a button.
pub fn cost_line(cost: &ResourceCost) -> String {
    let mut parts = Vec::new();
    for (amt, name) in [
        (cost.wood, "W"),
        (cost.stone, "S"),
        (cost.food, "F"),
        (cost.gold, "G"),
    ] {
        if amt > 0 {
            parts.push(format!("{amt}{name}"));
        }
    }
    parts.join(" ")
}

// ── parchment panels ─────────────────────────────────────────────────────────

/// Darker variant (HUD bottom bars, toasts).
pub fn panel_bg_dark(assets: &UiAssets) -> ImageNode {
    ImageNode::new(assets.panel_dark.clone())
        .with_mode(NodeImageMode::Sliced(UiAssets::panel_slicer()))
}

#[derive(Component, Clone, Copy)]
pub struct Disabled(pub bool);
