//! In-match overlays and app-level screens around the core loop: the Esc
//! pause menu (Resume / Save / Settings / Quit), the settings panel (shared
//! with the main menu), the loading screen between menu and match, and the
//! multiplayer disconnect banner.

use super::assets::UiAssets;
use super::press::{Clicked, clicked};
use super::theme::*;
use super::widgets::{Disabled, label, panel_bg_dark};
use super::menu::{control, text, INK, RULE, SAND};
use super::navigation::ScrollContext;
use crate::render::core::quality::GraphicsQuality;
use crate::{GameState, Multiplayer, PendingSave, UiFont, config};
use bevy::prelude::*;

/// Which overlay is up while `GameState::Playing`.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PauseScreen {
    #[default]
    None,
    Menu,
    Settings,
}

#[derive(Component)]
pub struct PauseRoot;

#[derive(Component, Clone, Copy, PartialEq)]
pub enum PauseAction {
    Resume,
    SaveQuit,
    OpenSettings,
    BackToPause,
    QuitToMenu,
    // settings controls (shared with the main-menu settings screen)
    ToggleEdgeScroll,
    UiScale(i8),
    Volume(i8),
    ToggleAntialiasing,
    CycleGraphics,
}

/// Esc toggles the pause overlay (only from the normal input mode, so it never
/// fights the build/demolish cancel). Singleplayer also pauses the sim via the
/// lockstep Pause command; multiplayer keeps simulating under the overlay.
pub fn pause_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<crate::input::InputMode>,
    mut screen: ResMut<PauseScreen>,
    multiplayer: Res<Multiplayer>,
    local: Res<crate::LocalPlayer>,
    mut input: ResMut<crate::LocalInput>,
    center: Option<ResMut<super::command_center::CommandCenter>>,
    mut drags: (ResMut<crate::input::DragState>, ResMut<crate::input::WallDrag>, ResMut<crate::input::DemolishDrag>),
) {
    if !keys.just_pressed(KeyCode::Escape) || *mode != crate::input::InputMode::Normal {
        return;
    }
    if *screen == PauseScreen::None && let Some(mut center) = center
        && center.panel != super::command_center::Panel::Context {
        center.panel = super::command_center::Panel::Context;
        return;
    }
    match *screen {
        PauseScreen::None => {
            *drags.0 = default();
            *drags.1 = default();
            *drags.2 = default();
            *screen = PauseScreen::Menu;
            if !multiplayer.0 {
                input.0.push(saladin_protocol::PlayerCommand::Pause { player_id: local.0 });
            }
        }
        PauseScreen::Settings => *screen = PauseScreen::Menu,
        PauseScreen::Menu => {
            *screen = PauseScreen::None;
            if !multiplayer.0 {
                input.0.push(saladin_protocol::PlayerCommand::Resume { player_id: local.0 });
            }
        }
    }
}

pub fn accepts_world_input(
    screen: Res<PauseScreen>,
    presentation: Option<Res<crate::render::readiness::MatchPresentation>>,
    failure: Option<Res<MatchFailure>>,
) -> bool {
    *screen == PauseScreen::None && presentation.is_none_or(|p| p.ready)
        && failure.is_none_or(|f| f.0.is_none())
}

#[cfg(test)]
mod escape_tests {
    use super::*;
    use crate::input::{DemolishDrag, DragState, InputMode, WallDrag};
    use super::super::command_center::{CommandCenter, Panel};

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputMode>()
            .init_resource::<PauseScreen>()
            .init_resource::<CommandCenter>()
            .init_resource::<crate::LocalInput>()
            .init_resource::<DragState>()
            .init_resource::<WallDrag>()
            .init_resource::<DemolishDrag>()
            .insert_resource(Multiplayer(false))
            .insert_resource(crate::LocalPlayer(1))
            .add_systems(Update, pause_hotkey);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        app
    }

    #[test]
    fn escape_closes_the_active_command_panel_without_pausing_the_match() {
        for panel in [Panel::Construction, Panel::Research, Panel::Trade, Panel::Help] {
            let mut app = app();
            app.world_mut().resource_mut::<CommandCenter>().panel = panel;
            app.update();
            assert_eq!(app.world().resource::<CommandCenter>().panel, Panel::Context);
            assert_eq!(*app.world().resource::<PauseScreen>(), PauseScreen::None);
            assert!(app.world().resource::<crate::LocalInput>().0.is_empty());
        }
    }

    #[test]
    fn the_graphics_control_visits_every_tier_and_returns_to_automatic() {
        let mut seen = vec![None];
        for _ in 0..GraphicsQuality::ALL.len() {
            seen.push(next_graphics(*seen.last().unwrap()));
        }
        assert!(GraphicsQuality::ALL.iter().all(|tier| seen.contains(&Some(*tier))));
        assert_eq!(next_graphics(*seen.last().unwrap()), None);
    }

    #[test]
    fn opening_pause_releases_drag_state_and_submits_a_pause_command() {
        let mut app = app();
        *app.world_mut().resource_mut::<DragState>() = DragState { start: Some(Vec2::ONE), dragging: true };
        app.world_mut().resource_mut::<WallDrag>().0 = Some((4, 8));
        app.world_mut().resource_mut::<DemolishDrag>().painting = true;
        app.update();
        assert_eq!(*app.world().resource::<PauseScreen>(), PauseScreen::Menu);
        assert!(!app.world().resource::<DragState>().dragging);
        assert!(app.world().resource::<WallDrag>().0.is_none());
        assert!(!app.world().resource::<DemolishDrag>().painting);
        assert!(matches!(app.world().resource::<crate::LocalInput>().0.as_slice(),
            [saladin_protocol::PlayerCommand::Pause { player_id: 1 }]));
    }
}

pub fn update_pause_overlay(
    mut commands: Commands,
    font: Res<UiFont>,
    screen: Res<PauseScreen>,
    user: Res<config::UserConfig>,
    multiplayer: Res<Multiplayer>,
    q_root: Query<Entity, With<PauseRoot>>,
    mut digest: Local<String>,
) {
    let key = format!(
        "{:?}|{}|{}|{:.2}|{:.2}|{}|{:?}",
        *screen, multiplayer.0, user.edge_scroll, user.ui_scale, user.master_volume,
        user.temporal_antialiasing, user.graphics,
    );
    if *digest == key && (*screen == PauseScreen::None || !q_root.is_empty()) {
        return;
    }
    *digest = key;
    for e in &q_root {
        commands.entity(e).despawn();
    }
    if *screen == PauseScreen::None {
        return;
    }
    commands.spawn((PauseRoot, super::hud::HudBlocker,
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0),
            height: Val::Percent(100.0), align_items: AlignItems::Center,
            justify_content: JustifyContent::Center, padding: UiRect::all(Val::Px(24.0)), ..default() },
        BackgroundColor(Color::srgba(0.02, 0.035, 0.035, 0.78)), GlobalZIndex(1000),
    )).with_children(|p| {
        p.spawn((super::menu::MenuScroll, ScrollContext::default(), ScrollPosition::default(),
            Node { width: Val::Px(560.0), max_width: Val::Percent(100.0), max_height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0),
                padding: UiRect::all(Val::Px(28.0)), overflow: Overflow::scroll_y(),
                border: UiRect::top(Val::Px(2.0)), ..default() },
            BackgroundColor(INK), BorderColor::all(RULE),
        )).with_children(|p| {
            text(p, &font, "SALADIN / THE CRUSADES", 12.0, SAND);
            text(p, &font, if *screen == PauseScreen::Settings { "Settings" }
                else if multiplayer.0 { "Match menu" } else { "Game paused" }, 30.0, TEXT);
            if multiplayer.0 {
                text(p, &font, "The multiplayer match continues while this menu is open.", 14.0, TEXT_DIM);
            }
            match *screen {
                PauseScreen::Menu => {
                    control(p, &font, PauseAction::Resume, "Return to the settlement", "Esc to resume", false, true, false);
                    control(p, &font, PauseAction::OpenSettings, "Settings", "Sound, display and camera", false, false, false);
                    control(p, &font, PauseAction::SaveQuit, "Save and quit", if multiplayer.0 {
                        "Saving is available in singleplayer"
                    } else { "Continue this settlement from the main menu" }, false, false, multiplayer.0);
                    control(p, &font, PauseAction::QuitToMenu, "Leave match", "Return to the main menu without saving", false, false, false);
                }
                PauseScreen::Settings => {
                    super::menu::settings_controls(p, &font, &user);
                    control(p, &font, PauseAction::BackToPause, "Back to match menu", "", false, false, false);
                }
                PauseScreen::None => {}
            }
        });
    });
}

/// Automatic, then every tier from the lightest up.
fn next_graphics(current: Option<GraphicsQuality>) -> Option<GraphicsQuality> {
    let tiers = GraphicsQuality::ALL;
    match current {
        None => Some(tiers[0]),
        Some(tier) => tiers.iter().position(|t| *t == tier).and_then(|i| tiers.get(i + 1)).copied(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn pause_actions(
    mut clicks: MessageReader<Clicked>,
    q: Query<(&PauseAction, &Disabled)>,
    mut screen: ResMut<PauseScreen>,
    mut user: ResMut<config::UserConfig>,
    mut ui_scale: ResMut<UiScale>,
    mut pending_save: ResMut<PendingSave>,
    multiplayer: Res<Multiplayer>,
    local: Res<crate::LocalPlayer>,
    mut input: ResMut<crate::LocalInput>,
    mut next: ResMut<NextState<GameState>>,
) {
    for (action, disabled) in clicked(&mut clicks, &q) {
        if disabled.0 {
            continue;
        }
        match action {
            PauseAction::Resume => {
                *screen = PauseScreen::None;
                if !multiplayer.0 {
                    input.0.push(saladin_protocol::PlayerCommand::Resume { player_id: local.0 });
                }
            }
            PauseAction::SaveQuit => {
                // resume first so the save doesn't restore into a paused match
                if !multiplayer.0 {
                    input.0.push(saladin_protocol::PlayerCommand::Resume { player_id: local.0 });
                }
                pending_save.0 = true;
                *screen = PauseScreen::None;
            }
            PauseAction::OpenSettings => *screen = PauseScreen::Settings,
            PauseAction::BackToPause => *screen = PauseScreen::Menu,
            PauseAction::QuitToMenu => {
                *screen = PauseScreen::None;
                next.set(GameState::Menu);
            }
            PauseAction::ToggleEdgeScroll => {
                user.edge_scroll = !user.edge_scroll;
                config::save(&user);
            }
            PauseAction::UiScale(d) => {
                user.ui_scale = (user.ui_scale + 0.25 * *d as f32).clamp(0.75, 1.5);
                ui_scale.0 = user.ui_scale;
                config::save(&user);
            }
            PauseAction::Volume(d) => {
                user.master_volume = (user.master_volume + 0.1 * *d as f32).clamp(0.0, 1.0);
                config::save(&user);
            }
            PauseAction::ToggleAntialiasing => {
                user.temporal_antialiasing = !user.temporal_antialiasing;
                config::save(&user);
            }
            PauseAction::CycleGraphics => {
                user.graphics = next_graphics(user.graphics);
                config::save(&user);
            }
        }
    }
}

pub fn cleanup_pause(mut commands: Commands, q: Query<Entity, With<PauseRoot>>, mut screen: ResMut<PauseScreen>) {
    for e in &q {
        commands.entity(e).despawn();
    }
    *screen = PauseScreen::None;
}

// ── loading screen ───────────────────────────────────────────────────────────

#[derive(Component)]
pub struct LoadingRoot;

/// Frames spent in `GameState::Loading` — the world build runs on the second
/// frame's transition so this screen actually reaches the GPU first.
#[derive(Resource, Default)]
pub struct LoadingFrames(pub u32);

pub fn setup_loading(
    mut commands: Commands,
    font: Res<UiFont>,
    cfg: Res<crate::MenuConfig>,
) {
    commands.insert_resource(LoadingFrames(0));
    let seed = saladin_sim::compose_seed(cfg.seed.max(1), cfg.preset);
    let climate = saladin_sim::climate_archetype(seed);
    commands.spawn((LoadingRoot, super::hud::HudBlocker,
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0),
            height: Val::Percent(100.0), padding: UiRect::all(Val::Px(48.0)),
            flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center,
            align_items: AlignItems::Center, ..default() },
        BackgroundColor(INK), GlobalZIndex(2000),
    )).with_children(|p| {
        p.spawn(Node { width: Val::Px(580.0), max_width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column, row_gap: Val::Px(20.0), ..default() }).with_children(|p| {
            text(p, &font, "SALADIN / THE CRUSADES", 12.0, SAND);
            text(p, &font, "Preparing your settlement", 30.0, TEXT);
            p.spawn((Node { width: Val::Percent(100.0), height: Val::Px(1.0), ..default() }, BackgroundColor(RULE)));
            text(p, &font, climate.label, 20.0, TEXT);
            text(p, &font, climate.blurb, 14.0, TEXT_DIM);
            text(p, &font, "Preparing terrain, armies and the world view...", 14.0, SAND);
        });
    });
}

pub fn tick_loading(world: &mut World) {
    let frames = {
        let mut frames = world.resource_mut::<LoadingFrames>();
        frames.0 += 1;
        frames.0
    };
    if frames >= 2 {
        let next = if crate::prepare_saved_game(world) { GameState::Playing } else { GameState::Menu };
        world.resource_mut::<NextState<GameState>>().set(next);
    }
}

pub fn cleanup_loading(mut commands: Commands, q: Query<Entity, With<LoadingRoot>>) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

// ── multiplayer disconnect banner ────────────────────────────────────────────

/// Names of peers whose connections dropped mid-match.
#[derive(Resource, Default)]
pub struct Disconnects(pub Vec<String>);

#[derive(Component)]
pub struct DisconnectBanner;

pub fn render_disconnect_banner(
    mut commands: Commands,
    font: Res<UiFont>,
    assets: Res<UiAssets>,
    list: Res<Disconnects>,
    q_banner: Query<Entity, With<DisconnectBanner>>,
    mut shown: Local<usize>,
) {
    if list.0.len() == *shown {
        return;
    }
    *shown = list.0.len();
    for e in &q_banner {
        commands.entity(e).despawn();
    }
    if list.0.is_empty() {
        return;
    }
    let text = format!("{} disconnected. The match continues.", list.0.join(", "));
    commands
        .spawn((
            DisconnectBanner,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(28.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(40),
        ))
        .with_children(|p| {
            p.spawn((
                Node {
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(7.0)),
                    ..default()
                },
                {
                    let mut img = panel_bg_dark(&assets);
                    img.color = Color::srgb(1.6, 0.6, 0.5); // blood-tinted parchment
                    img
                },
            ))
            .with_children(|p| label(p, &font, &text, FONT_MD, TEXT));
        });
}

pub fn cleanup_disconnects(
    mut commands: Commands,
    q: Query<Entity, With<DisconnectBanner>>,
    mut list: ResMut<Disconnects>,
) {
    for e in &q {
        commands.entity(e).despawn();
    }
    list.0.clear();
}

#[derive(Resource, Default)]
pub struct MatchFailure(pub Option<saladin_protocol::NetFailure>);

#[derive(Component)]
pub struct MatchFailureRoot;

#[derive(Component)]
pub struct LeaveStoppedMatch;

pub fn match_is_connected(failure: Res<MatchFailure>) -> bool { failure.0.is_none() }

pub fn show_match_failure(
    mut commands: Commands,
    font: Res<UiFont>,
    failure: Res<MatchFailure>,
    roots: Query<Entity, With<MatchFailureRoot>>,
) {
    let Some(failure) = &failure.0 else { return; };
    if !roots.is_empty() { return; }
    commands.spawn((MatchFailureRoot, super::hud::HudBlocker,
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0),
            height: Val::Percent(100.0), align_items: AlignItems::Center,
            justify_content: JustifyContent::Center, padding: UiRect::all(Val::Px(24.0)), ..default() },
        BackgroundColor(Color::srgba(0.015,0.025,0.03,0.85)), GlobalZIndex(3000),
    )).with_children(|p| {
        p.spawn((Node { width: Val::Px(520.0), max_width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column, row_gap: Val::Px(22.0),
            padding: UiRect::all(Val::Px(28.0)), border: UiRect::top(Val::Px(2.0)), ..default() },
            BackgroundColor(INK), BorderColor::all(WARN),
        )).with_children(|p| {
            text(p, &font, "Match stopped", 30.0, TEXT);
            text(p, &font, failure.player_message(), 16.0, TEXT_DIM);
            control(p, &font, LeaveStoppedMatch, "Return to main menu", "", false, true, false);
        });
    });
}

pub fn leave_stopped_match(
    mut clicks: MessageReader<Clicked>,
    buttons: Query<(), With<LeaveStoppedMatch>>,
    mut next: ResMut<NextState<GameState>>,
) {
    if clicked(&mut clicks, &buttons).count() > 0 { next.set(GameState::Menu); }
}

pub fn cleanup_match_failure(
    mut commands: Commands,
    roots: Query<Entity, With<MatchFailureRoot>>,
    mut failure: ResMut<MatchFailure>,
) {
    for entity in &roots { commands.entity(entity).despawn(); }
    failure.0 = None;
}

#[cfg(test)]
mod failure_tests {
    use super::*;

    #[test]
    fn a_fatal_match_blocks_world_orders_and_exposes_a_working_exit() {
        let mut app = App::new();
        app.add_message::<Clicked>()
            .init_resource::<PauseScreen>()
            .init_resource::<MatchFailure>()
            .init_resource::<crate::LocalInput>()
            .init_resource::<NextState<GameState>>()
            .insert_resource(UiFont(default()))
            .add_systems(Update, (show_match_failure, leave_stopped_match).chain())
            .add_systems(Update, (|mut input: ResMut<crate::LocalInput>| {
                input.0.push(saladin_protocol::PlayerCommand::AutoGather { player_id: 1 });
            }).run_if(accepts_world_input));
        app.update();
        assert_eq!(app.world().resource::<crate::LocalInput>().0.len(), 1);
        app.world_mut().resource_mut::<MatchFailure>().0 = Some(saladin_protocol::NetFailure::Disconnected("connection reset".into()));
        app.update();
        assert_eq!(app.world().resource::<crate::LocalInput>().0.len(), 1, "stopped matches must not accept further orders");
        assert_eq!(app.world_mut().query_filtered::<Entity, With<MatchFailureRoot>>().iter(app.world()).count(), 1);
        let exit = app.world_mut().query_filtered::<Entity, With<LeaveStoppedMatch>>().single(app.world()).unwrap();
        app.world_mut().write_message(Clicked(exit));
        app.update();
        assert!(matches!(app.world().resource::<NextState<GameState>>(), NextState::Pending(GameState::Menu)));
        assert_eq!(app.world().resource::<crate::LocalInput>().0.len(), 1);
    }
}
