//! Menu screens: Main → Singleplayer (skirmish setup) / Multiplayer (host LAN,
//! join by IP, host internet room, join room) — plus the multiplayer lobby
//! (names, factions, ready flags, AI seats, host map pick) and the game-over
//! overlay. Screens rebuild via the digest pattern; text-input values live in
//! `MpForm` so rebuilds never eat typed text.

use super::press::{Clicked, PressTarget, Touch, clicked};
use super::text_input::{TextInput, text_input};
use super::theme::*;
use super::widgets::Disabled;
use super::navigation::{ScrollContext, scroll_panels};
use crate::{GameState, MenuConfig, UiFont, config};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use saladin_protocol::JoinIntent;
use saladin_sim::{AiDifficulty, Faction};

#[derive(Component)]
pub struct MenuRoot;

/// Which menu page is showing while `GameState::Menu`.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuScreen {
    #[default]
    Main,
    Singleplayer,
    Multiplayer,
    Settings,
}

/// Menu-only actions (kept separate from the HUD's `UiAction`).
#[derive(Component, Clone, Copy, PartialEq)]
pub enum MenuAction {
    Goto(MenuScreen),
    Quit,
    LoadGame,
    // singleplayer setup
    Faction(Faction),
    AddOpponent,
    RemoveOpponent,
    Difficulty(AiDifficulty),
    CycleSeed,
    Preset(u8),
    Start,
    // multiplayer entries
    HostLan,
    JoinIp,
    HostInternet,
    JoinRoom,
}

/// Text-field backing store: survives digest rebuilds of the screen tree.
#[derive(Resource, Default)]
pub struct MpForm {
    pub name: String,
    pub ip: String,
    pub room: String,
    /// Which field held focus (0 none, 1 name, 2 ip, 3 room) — restored on
    /// rebuild so a legitimate rebuild never blurs the field mid-typing.
    pub focus: u8,
}

/// Failure shown on the menu page where the player can recover.
#[derive(Resource, Default)]
pub struct MenuError(pub Option<String>);

/// How we got into the lobby — drives what the lobby screen shows.
#[derive(Resource, Clone, Default, PartialEq, Debug)]
pub enum LobbyMode {
    #[default]
    Joined,
    LanHost { ips: Vec<String> },
    InternetHost,
}

#[derive(Component)]
pub struct NameInput;
#[derive(Component)]
pub struct IpInput;
#[derive(Component)]
pub struct RoomInput;

/// Digest for rebuild-on-change.
#[derive(Resource, Default, PartialEq)]
pub struct MenuDigest(String);

pub const FONT_SIZES: &[f32] = &[11.0, 12.0, 14.0, 16.0, 20.0, 30.0, 48.0, 72.0];
pub(super) const INK: Color = Color::srgb(0.075, 0.095, 0.095);
pub(super) const SURFACE: Color = Color::srgb(0.105, 0.13, 0.13);
pub(super) const RULE: Color = Color::srgb(0.28, 0.34, 0.31);
pub(super) const SAND: Color = Color::srgb(0.78, 0.69, 0.50);

#[derive(Component)]
pub struct MenuScroll;
#[derive(Component)]
pub struct MenuButton { active: bool, primary: bool }

fn page_root() -> Node {
    Node { position_type: PositionType::Absolute, width: Val::Percent(100.0),
        height: Val::Percent(100.0), flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(36.0)), overflow: Overflow::scroll_y(), ..default() }
}

pub fn setup_menu(mut commands: Commands) {
    commands.spawn((MenuRoot, MenuScroll, ScrollContext::default(), ScrollPosition::default(),
        page_root(), BackgroundColor(INK)));
}

pub(super) fn text(p: &mut ChildSpawnerCommands, font: &UiFont, value: impl Into<String>, size: f32, color: Color) {
    p.spawn((Text::new(value.into()), TextFont { font: font.0.clone().into(),
        font_size: FontSize::Px(size), ..default() }, TextColor(color),
        Node { flex_shrink: 0.0, ..default() }));
}

pub(super) fn row(p: &mut ChildSpawnerCommands, children: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn(Node { width: Val::Percent(100.0), flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(8.0), row_gap: Val::Px(8.0), align_items: AlignItems::Center,
        flex_shrink: 0.0, ..default() }).with_children(children);
}

pub(super) fn section(p: &mut ChildSpawnerCommands, title: &str, font: &UiFont, children: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn((Node { width: Val::Percent(100.0), padding: UiRect::all(Val::Px(22.0)),
        flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0), flex_shrink: 0.0,
        border: UiRect::top(Val::Px(1.0)), ..default() }, BackgroundColor(SURFACE), BorderColor::all(RULE)))
        .with_children(|p| { text(p, font, title, 12.0, SAND); children(p); });
}

pub(super) fn control<C: Component>(p: &mut ChildSpawnerCommands, font: &UiFont, action: C,
    title: &str, detail: &str, active: bool, primary: bool, disabled: bool) {
    let style = MenuButton { active, primary };
    let color = button_color(&style, disabled, Touch::Resting);
    p.spawn((PressTarget::default(), action, Disabled(disabled), style,
        Node { min_height: Val::Px(if primary { 58.0 } else { 42.0 }), min_width: Val::Px(84.0),
            flex_grow: 1.0, flex_shrink: 0.0, padding: UiRect::axes(Val::Px(18.0), Val::Px(12.0)),
            flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0),
            border: UiRect::bottom(Val::Px(1.0)), ..default() }, BackgroundColor(color),
        BorderColor::all(if active || primary { SAND } else { RULE })))
        .with_children(|p| {
            text(p, font, title, if primary { 20.0 } else { 14.0 }, if disabled { TEXT_DIM } else { TEXT });
            if !detail.is_empty() { text(p, font, detail, 12.0, TEXT_DIM); }
        });
}

fn button_color(style: &MenuButton, disabled: bool, touch: Touch) -> Color {
    if disabled { INK } else if touch == Touch::Held { Color::srgb(0.30, 0.38, 0.32) }
    else if touch == Touch::Hovered { Color::srgb(0.22, 0.29, 0.26) }
    else if style.primary || style.active { Color::srgb(0.22, 0.29, 0.24) } else { SURFACE }
}

pub fn feedback(mut buttons: Query<(&Hovered, Has<Pressed>, &MenuButton, &Disabled, &mut BackgroundColor)>) {
    for (hovered, held, style, disabled, mut color) in &mut buttons {
        color.set_if_neq(BackgroundColor(button_color(style, disabled.0, Touch::of(hovered, held))));
    }
}

pub fn scroll(
    wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    windows: Query<(Entity, &Window), With<bevy::window::PrimaryWindow>>,
    panels: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility, &mut ScrollPosition, Ref<ScrollContext>), With<MenuScroll>>,
) { scroll_panels::<MenuScroll>(wheel, windows, panels); }

fn viewport(windows: &Query<&Window>, capture: Option<&crate::dev::CaptureTarget>, scale: f32) -> Vec2 {
    let Ok(window) = windows.single() else { return Vec2::new(1280.0, 900.0) };
    capture.map_or(Vec2::new(window.width(), window.height()), |c| c.1.as_vec2()) / scale
}

fn masthead(p: &mut ChildSpawnerCommands, font: &UiFont, title: &str, back: bool) {
    row(p, |p| {
        p.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), ..default() })
            .with_children(|p| {
                text(p, font, "SALADIN / THE CRUSADES", 12.0, SAND);
                text(p, font, title, 30.0, TEXT);
            });
        if back {
            p.spawn(Node { width: Val::Px(120.0), flex_shrink: 0.0, ..default() }).with_children(|p| {
                control(p, font, MenuAction::Goto(MenuScreen::Main), "Back", "", false, false, false);
            });
        }
    });
}

fn map_image(p: &mut ChildSpawnerCommands, preview: Handle<Image>, size: f32) {
    super::preview::preview_node(p, preview, size);
}

pub fn cleanup_menu(
    mut commands: Commands,
    q: Query<Entity, With<MenuRoot>>,
    mut digest: ResMut<MenuDigest>,
) {
    for e in &q {
        commands.entity(e).despawn();
    }
    digest.0.clear();
}

/// Mirror typed text + focus back into `MpForm` so screen rebuilds restore both.
pub fn sync_mp_form(
    mut form: ResMut<MpForm>,
    q_name: Query<&TextInput, (With<NameInput>, Changed<TextInput>)>,
    q_ip: Query<&TextInput, (With<IpInput>, Changed<TextInput>)>,
    q_room: Query<&TextInput, (With<RoomInput>, Changed<TextInput>)>,
) {
    // compare before writing: fresh-spawned inputs count as Changed, and a
    // no-op write would dirty the resource and trigger a rebuild loop
    let mut focus = None;
    if let Ok(t) = q_name.single() {
        if form.name != t.value {
            form.name = t.value.clone();
        }
        if t.focused {
            focus = Some(1);
        }
    }
    if let Ok(t) = q_ip.single() {
        if form.ip != t.value {
            form.ip = t.value.clone();
        }
        if t.focused {
            focus = Some(2);
        }
    }
    if let Ok(t) = q_room.single() {
        if form.room != t.value {
            form.room = t.value.clone();
        }
        if t.focused {
            focus = Some(3);
        }
    }
    // inputs respawn WITH restored focus, so "nothing focused" can only mean
    // the user blurred (Esc/Enter/click-away) — mirror that too
    let f = focus.unwrap_or(0);
    if form.focus != f {
        form.focus = f;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_menu(
    mut commands: Commands,
    font: Res<UiFont>,
    title_font: Option<Res<crate::UiTitleFont>>,
    cfg: Res<MenuConfig>,
    screen: Res<MenuScreen>,
    form: Res<MpForm>,
    err: Res<MenuError>,
    user: Res<config::UserConfig>,
    mut digest: ResMut<MenuDigest>,
    mut q_root: Query<(Entity, &mut ScrollPosition), With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut previews: ResMut<super::preview::PreviewCache>,
    viewport_state: (Query<&Window>, Option<Res<crate::dev::CaptureTarget>>, Res<UiScale>),
    mut previous_screen: Local<Option<MenuScreen>>,
) {
    let title_font = UiFont(title_font.map_or_else(|| font.0.clone(), |font| font.0.clone()));
    let size = viewport(&viewport_state.0, viewport_state.1.as_deref(), viewport_state.2.0);
    let key = format!(
        "{:?}|{:?}|{:?}|{}|{}|{}|{:?}|{}|{:.2}|{:.2}|{}|{:?}|{:?}",
        *screen,
        cfg.faction,
        cfg.opponents,
        cfg.difficulty as u8,
        cfg.seed,
        cfg.preset,
        err.0,
        user.edge_scroll,
        user.ui_scale,
        user.master_volume, user.temporal_antialiasing, user.graphics, size
    );
    if digest.0 == key {
        return;
    }
    let Ok((root, mut scroll)) = q_root.single_mut() else { return };
    if *previous_screen != Some(*screen) {
        scroll.y = 0.0;
        *previous_screen = Some(*screen);
    }
    digest.0 = key;
    commands.entity(root).despawn_related::<Children>();
    let composed = saladin_sim::compose_seed(cfg.seed.max(1), cfg.preset);
    let preview = if *screen == MenuScreen::Singleplayer {
        super::preview::preview_handle(&mut previews, &mut images, composed)
    } else { default() };
    if *screen == MenuScreen::Main {
        commands.entity(root).insert((BackgroundColor(Color::NONE), BackgroundGradient::from(LinearGradient::new(
            LinearGradient::TO_RIGHT, vec![
                ColorStop::percent(Color::srgba(0.025,0.04,0.045,0.98),0.0),
                ColorStop::percent(Color::srgba(0.025,0.04,0.045,0.92),28.0),
                ColorStop::percent(Color::srgba(0.025,0.04,0.045,0.18),70.0),
                ColorStop::percent(Color::srgba(0.025,0.04,0.045,0.05),100.0),
            ]))));
    } else {
        commands.entity(root).insert(BackgroundColor(INK)).remove::<BackgroundGradient>();
    }
    commands.entity(root).with_children(|p| {
        p.spawn(Node { width: Val::Percent(100.0), max_width: Val::Px(1440.0),
            min_height: Val::Percent(100.0), align_self: AlignSelf::Center,
            flex_direction: FlexDirection::Column, row_gap: Val::Px(30.0), flex_shrink: 0.0, ..default() })
            .with_children(|p| match *screen {
                MenuScreen::Main => {
                    if let Some(error) = &err.0 { text(p, &font, error, 14.0, WARN); }
                    main_screen(p, &font, &title_font, size);
                },
                MenuScreen::Singleplayer => sp_screen(p, &font, &cfg, preview, size),
                MenuScreen::Multiplayer => mp_screen(p, &font, &form, &err, size),
                MenuScreen::Settings => settings_screen(p, &font, &user),
            });
    });
}

fn main_screen(p: &mut ChildSpawnerCommands, font: &UiFont, title_font: &UiFont, size: Vec2) {
    text(p, font, "HISTORICAL REAL-TIME STRATEGY", 12.0, SAND);
    p.spawn(Node { width: Val::Percent(100.0), flex_grow: 1.0,
        flex_direction: if size.x < 960.0 { FlexDirection::Column } else { FlexDirection::Row },
        align_items: AlignItems::Center, justify_content: JustifyContent::SpaceBetween,
        column_gap: Val::Px(64.0), row_gap: Val::Px(32.0), ..default() }).with_children(|p| {
        p.spawn(Node { width: Val::Px(440.0), max_width: Val::Percent(100.0), flex_shrink: 0.0,
            flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0), ..default() }).with_children(|p| {
            text(p, title_font, "SALADIN", 72.0, TEXT);
            text(p, font, "The lands of the Crusades", 20.0, SAND);
            p.spawn(Node { height: Val::Px(24.0), flex_shrink: 0.0, ..default() });
            control(p, font, MenuAction::Goto(MenuScreen::Singleplayer), "New skirmish", "Choose your faction and shape the battlefield", false, true, false);
            control(p, font, MenuAction::Goto(MenuScreen::Multiplayer), "Multiplayer", "Host or join a shared battlefield", false, false, false);
            control(p, font, MenuAction::LoadGame, "Continue", if crate::save_exists() { "Resume your saved match" } else { "No saved match" }, false, false, !crate::save_exists());
            row(p, |p| {
                control(p, font, MenuAction::Goto(MenuScreen::Settings), "Settings", "", false, false, false);
                control(p, font, MenuAction::Quit, "Quit", "", false, false, false);
            });
        });
        p.spawn((Node { align_self: AlignSelf::FlexEnd, flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0), max_width: Val::Px(312.0), margin: UiRect::bottom(Val::Px(40.0)),
            padding: UiRect::all(Val::Px(16.0)), ..default() }, BackgroundColor(Color::srgba(0.02, 0.035, 0.04, 0.72)))).with_children(|p| {
            text(p, font, "BUILD YOUR DOMAIN", 12.0, SAND);
            text(p, font, "From the first harvest to the walls of a kingdom.", 20.0, TEXT);
        });
    });
    text(p, font, "AYYUBIDS / CRUSADERS", 11.0, SAND);
}

fn sp_screen(p: &mut ChildSpawnerCommands, font: &UiFont, cfg: &MenuConfig, preview: Handle<Image>, size: Vec2) {
    masthead(p, font, "Prepare a skirmish", true);
    p.spawn(Node { width: Val::Percent(100.0), flex_direction: if size.x < 960.0 { FlexDirection::Column } else { FlexDirection::Row },
        column_gap: Val::Px(32.0), row_gap: Val::Px(24.0), align_items: AlignItems::FlexStart, ..default() }).with_children(|p| {
        p.spawn(Node { width: Val::Percent(if size.x < 960.0 { 100.0 } else { 47.0 }), flex_direction: FlexDirection::Column,
            row_gap: Val::Px(14.0), flex_shrink: 0.0, ..default() }).with_children(|p| {
            let climate = saladin_sim::climate_archetype(saladin_sim::compose_seed(cfg.seed.max(1), cfg.preset));
            text(p, font, "BATTLEFIELD", 12.0, SAND);
            map_image(p, preview, if size.x < 960.0 { (size.x - 100.0).min(470.0) } else { ((size.x - 104.0) * 0.47).min(570.0) });
            text(p, font, climate.label, 20.0, TEXT);
            text(p, font, climate.blurb, 14.0, TEXT_DIM);
            text(p, font, format!("Seed {} / markers show starting positions", cfg.seed), 12.0, TEXT_DIM);
            control(p, font, MenuAction::CycleSeed, "Generate another map", "", false, false, false);
        });
        p.spawn(Node { flex_grow: 1.0, min_width: Val::Px(0.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(18.0), ..default() }).with_children(|p| {
            section(p, "YOUR FACTION", font, |p| { row(p, |p| {
                for (f, title) in [(Faction::Ayyubid, "Ayyubids"), (Faction::Crusader, "Crusaders")] {
                    control(p, font, MenuAction::Faction(f), title, "", cfg.faction == f, false, false);
                }
            }); });
            section(p, "OPPOSITION", font, |p| {
                row(p, |p| {
                    control(p, font, MenuAction::RemoveOpponent, "-", "", false, false, cfg.opponents <= 1);
                    p.spawn(Node { width: Val::Px(144.0), flex_shrink: 0.0, justify_content: JustifyContent::Center, ..default() })
                        .with_children(|p| text(p, font, format!("{} opponent{}", cfg.opponents, if cfg.opponents == 1 { "" } else { "s" }), 16.0, TEXT));
                    control(p, font, MenuAction::AddOpponent, "+", "", false, false, cfg.opponents >= 7);
                });
                row(p, |p| { for (d, name) in [(AiDifficulty::Easy, "Easy"), (AiDifficulty::Normal, "Normal"), (AiDifficulty::Hard, "Hard")] {
                    control(p, font, MenuAction::Difficulty(d), name, "", cfg.difficulty == d, false, false);
                } });
            });
            section(p, "GEOGRAPHY", font, |p| {
                row(p, |p| { for (i, preset) in saladin_sim::MAP_PRESETS.iter().enumerate() {
                    control(p, font, MenuAction::Preset(i as u8), preset.label, "", cfg.preset == i as u8, false, false);
                } });
                text(p, font, saladin_sim::map_preset_by_index(cfg.preset as i32).description, 14.0, TEXT_DIM);
            });
            control(p, font, MenuAction::Start, "Start skirmish", "", false, true, false);
        });
    });
}

fn mp_screen(p: &mut ChildSpawnerCommands, font: &UiFont, form: &MpForm, err: &MenuError, size: Vec2) {
    masthead(p, font, "Multiplayer", true);
    if let Some(error) = &err.0 { text(p, font, error, 14.0, WARN); }
    section(p, "YOUR NAME", font, |p| {
        let id = text_input(p, font, TextInput::new(&form.name, "Player", 24).with_focus(form.focus == 1), 320.0);
        p.commands_mut().entity(id).insert(NameInput);
    });
    p.spawn(Node { width: Val::Percent(100.0), flex_direction: if size.x < 850.0 { FlexDirection::Column } else { FlexDirection::Row },
        column_gap: Val::Px(24.0), row_gap: Val::Px(24.0), align_items: AlignItems::FlexStart, ..default() }).with_children(|p| {
        for internet in [true, false] {
            p.spawn(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), min_width: Val::Px(0.0),
                width: if size.x < 850.0 { Val::Percent(100.0) } else { Val::Auto }, ..default() }).with_children(|p| {
                section(p, if internet { "INTERNET" } else { "LOCAL NETWORK" }, font, |p| {
                    text(p, font, if internet { "Play by room code" } else { "Play by host address" }, 20.0, TEXT);
                    control(p, font, if internet { MenuAction::HostInternet } else { MenuAction::HostLan }, "Host a game", "", false, true, false);
                    text(p, font, if internet { "Join an existing room" } else { "Join an existing host" }, 14.0, TEXT_DIM);
                    let field = if internet { TextInput::new(&form.room, "Room code", 8).with_filter(|c| c.is_ascii_alphanumeric()).with_focus(form.focus == 3) }
                        else { TextInput::new(&form.ip, "Host IP or address", 45).with_filter(|c| c.is_ascii_alphanumeric() || c == '.' || c == ':' || c == '-').with_focus(form.focus == 2) };
                    let id = text_input(p, font, field, 320.0);
                    p.commands_mut().entity(id).insert(Node { width: Val::Percent(100.0), min_height: Val::Px(44.0),
                        padding: UiRect::all(Val::Px(12.0)), border: UiRect::all(Val::Px(1.0)), overflow: Overflow::clip_x(), ..default() });
                    if internet { p.commands_mut().entity(id).insert(RoomInput); } else { p.commands_mut().entity(id).insert(IpInput); }
                    control(p, font, if internet { MenuAction::JoinRoom } else { MenuAction::JoinIp }, "Join game", "", false, false,
                        if internet { form.room.is_empty() } else { form.ip.is_empty() });
                });
            });
        }
    });
}

fn settings_screen(p: &mut ChildSpawnerCommands, font: &UiFont, user: &config::UserConfig) {
    masthead(p, font, "Settings", true);
    settings_controls(p, font, user);
}

pub(super) fn settings_controls(p: &mut ChildSpawnerCommands, font: &UiFont, user: &config::UserConfig) {
    use super::pause::PauseAction;
    section(p, "AUDIO", font, |p| {
        text(p, font, format!("Master volume / {:.0}%", user.master_volume * 100.0), 20.0, TEXT);
        row(p, |p| { for delta in [-1, 1] { control(p, font, PauseAction::Volume(delta), if delta < 0 { "Quieter" } else { "Louder" }, "", false, false,
            if delta < 0 { user.master_volume <= 0.0 } else { user.master_volume >= 1.0 }); } });
    });
    section(p, "DISPLAY AND CAMERA", font, |p| {
        control(p, font, PauseAction::CycleGraphics,
            &format!("Graphics / {}", user.graphics.map_or("Automatic", |tier| tier.label())), "", false, false, false);
        control(p, font, PauseAction::ToggleAntialiasing, if user.temporal_antialiasing { "Antialiasing / Temporal" } else { "Antialiasing / Spatial" }, "", false, false, false);
        control(p, font, PauseAction::ToggleEdgeScroll, if user.edge_scroll { "Edge scrolling / On" } else { "Edge scrolling / Off" }, "", user.edge_scroll, false, false);
        text(p, font, format!("Interface scale / {:.0}%", user.ui_scale * 100.0), 16.0, TEXT);
        row(p, |p| { for delta in [-1, 1] { control(p, font, PauseAction::UiScale(delta), if delta < 0 { "Smaller" } else { "Larger" }, "", false, false,
            if delta < 0 { user.ui_scale <= 0.74 } else { user.ui_scale >= 1.51 }); } });
    });
}

/// The disabled-state of Join buttons depends on live typed text, which the
/// digest doesn't track — refresh ONLY when emptiness flips. Clearing on any
/// form change rebuilt the screen per keystroke and blurred the input.
pub fn refresh_join_buttons(
    form: Res<MpForm>,
    mut digest: ResMut<MenuDigest>,
    screen: Res<MenuScreen>,
    mut prev: Local<Option<(bool, bool)>>,
) {
    if *screen != MenuScreen::Multiplayer {
        *prev = None;
        return;
    }
    let now = (form.ip.is_empty(), form.room.is_empty());
    if *prev != Some(now) {
        if prev.is_some() {
            digest.0.clear();
        }
        *prev = Some(now);
    }
}

fn connect(
    addr: &str,
    name: &str,
    intent: JoinIntent,
) -> Result<saladin_protocol::TcpTransport, String> {
    saladin_protocol::TcpTransport::connect(addr, name, intent).map_err(|e| match e.kind() {
        std::io::ErrorKind::ConnectionRefused => format!("connection refused by {addr}"),
        std::io::ErrorKind::TimedOut => format!("connection to {addr} timed out"),
        _ => e.to_string(),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn menu_actions(
    mut clicks: MessageReader<Clicked>,
    q: Query<(&MenuAction, &Disabled)>,
    mut cfg: ResMut<MenuConfig>,
    mut user: ResMut<config::UserConfig>,
    mut screen: ResMut<MenuScreen>,
    mut form: ResMut<MpForm>,
    mut err: ResMut<MenuError>,
    conn: Res<crate::LobbyConn>,
    mut mode: ResMut<LobbyMode>,
    mut next: ResMut<NextState<GameState>>,
    mut app_exit: MessageWriter<AppExit>,
) {
    for (action, disabled) in clicked(&mut clicks, &q) {
        if disabled.0 {
            continue;
        }
        match action {
            MenuAction::Goto(s) => {
                if *s == MenuScreen::Multiplayer && form.name.is_empty() {
                    form.name = user.player_name.clone();
                }
                err.0 = None;
                *screen = *s;
            }
            MenuAction::Quit => {
                app_exit.write(AppExit::Success);
            }
            MenuAction::LoadGame => {
                cfg.load = true;
                next.set(GameState::Loading);
            }
            MenuAction::Faction(f) => cfg.faction = *f,
            MenuAction::AddOpponent => cfg.opponents = (cfg.opponents + 1).min(7),
            MenuAction::RemoveOpponent => cfg.opponents = cfg.opponents.saturating_sub(1).max(1),
            MenuAction::Difficulty(d) => cfg.difficulty = *d,
            MenuAction::CycleSeed => {
                cfg.seed = cfg.seed.wrapping_mul(1664525).wrapping_add(1013904223) % 100_000
            }
            MenuAction::Preset(i) => cfg.preset = *i,
            MenuAction::Start => {
                cfg.load = false;
                next.set(GameState::Loading);
            }
            MenuAction::HostLan | MenuAction::JoinIp | MenuAction::HostInternet | MenuAction::JoinRoom => {
                remember_name(&mut user, &form);
                let name = display_name(&user);
                let (addr, intent, new_mode) = match action {
                    MenuAction::HostLan => {
                        let bind = format!("0.0.0.0:{}", crate::HOST_PORT);
                        if let Err(e) = saladin_protocol::spawn_host_relay(&bind) {
                            err.0 = Some(format!("could not host: {e}"));
                            continue;
                        }
                        (
                            format!("127.0.0.1:{}", crate::HOST_PORT),
                            JoinIntent::Direct,
                            LobbyMode::LanHost { ips: config::lan_ips() },
                        )
                    }
                    MenuAction::JoinIp => {
                        let ip = form.ip.trim();
                        let addr = if ip.contains(':') { ip.to_string() } else { format!("{ip}:{}", crate::HOST_PORT) };
                        (addr, JoinIntent::Direct, LobbyMode::Joined)
                    }
                    MenuAction::HostInternet => {
                        (user.relay_addr.clone(), JoinIntent::CreateRoom, LobbyMode::InternetHost)
                    }
                    MenuAction::JoinRoom => (
                        user.relay_addr.clone(),
                        JoinIntent::JoinRoom { code: form.room.clone() },
                        LobbyMode::Joined,
                    ),
                    _ => unreachable!(),
                };
                match connect(&addr, &name, intent) {
                    Ok(t) => {
                        *conn.0.lock().unwrap() = Some(t);
                        *mode = new_mode;
                        err.0 = None;
                        next.set(GameState::Lobby);
                    }
                    Err(e) => err.0 = Some(e),
                }
            }
        }
    }
}

fn remember_name(user: &mut config::UserConfig, form: &MpForm) {
    let name = form.name.trim();
    if user.player_name != name {
        user.player_name = name.to_string();
        config::save(user);
    }
}

fn display_name(user: &config::UserConfig) -> String {
    if user.player_name.is_empty() { "Player".into() } else { user.player_name.clone() }
}

/// Game-over overlay with a back-to-menu button.
#[derive(Component)]
pub struct GameOverRoot;

#[derive(Component)]
pub struct GameOverAction;

pub fn setup_gameover(
    mut commands: Commands,
    font: Res<UiFont>,
    local: Res<crate::LocalPlayer>,
    q_players: Query<&saladin_protocol::Player>,
    stats: Res<saladin_protocol::MatchStats>,
    tick: Res<saladin_protocol::Tick>,
) {
    let mut players: Vec<_> = q_players.iter().collect();
    players.sort_by_key(|p| (p.defeated, p.player_id));
    let won = players.iter().find(|p| p.player_id == local.0).is_some_and(|p| !p.defeated);
    let (title, color) = if won { ("Victory", ACCENT) } else { ("Defeat", WARN) };
    let secs = tick.0 / 20;
    commands.spawn((GameOverRoot, MenuScroll, ScrollContext::default(), ScrollPosition::default(),
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0),
            height: Val::Percent(100.0), flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center, padding: UiRect::all(Val::Px(36.0)),
            overflow: Overflow::scroll_y(), ..default() },
        BackgroundColor(Color::srgba(0.035, 0.05, 0.05, 0.94)), GlobalZIndex(1000),
    )).with_children(|p| {
        p.spawn(Node { width: Val::Px(860.0), max_width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column, row_gap: Val::Px(24.0), flex_shrink: 0.0,
            margin: UiRect::vertical(Val::Auto), ..default() }).with_children(|p| {
            text(p, &font, "SALADIN / MATCH RESULTS", 12.0, SAND);
            text(p, &font, title, 48.0, color);
            text(p, &font, format!("Time in the field / {}:{:02}", secs / 60, secs % 60), 16.0, TEXT_DIM);
            for player in players {
                let score = stats.0.get(&player.player_id).copied().unwrap_or_default();
                section(p, if player.player_id == local.0 { "YOUR SETTLEMENT" } else { "OPPONENT" }, &font, |p| {
                    row(p, |p| {
                        text(p, &font, &player.name, 20.0, TEXT);
                        text(p, &font, if player.defeated { "Defeated" } else { "Standing" }, 14.0,
                            if player.defeated { WARN } else { ACCENT });
                    });
                    row(p, |p| {
                        for (name, value) in [("Units trained", u64::from(score.trained)), ("Units lost", u64::from(score.lost)), ("Resources banked", score.gathered)] {
                            p.spawn(Node { flex_grow: 1.0, min_width: Val::Px(150.0), flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(6.0), ..default() }).with_children(|p| {
                                text(p, &font, value.to_string(), 30.0, TEXT);
                                text(p, &font, name, 12.0, TEXT_DIM);
                            });
                        }
                    });
                });
            }
            control(p, &font, GameOverAction, "Return to main menu", "", false, true, false);
        });
    });
}

pub fn cleanup_gameover(mut commands: Commands, q: Query<Entity, With<GameOverRoot>>) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

pub fn gameover_actions(
    mut clicks: MessageReader<Clicked>,
    q: Query<(), With<GameOverAction>>,
    mut next: ResMut<NextState<GameState>>,
) {
    if clicked(&mut clicks, &q).count() > 0 {
        next.set(GameState::Menu);
    }
}

// ── multiplayer lobby ────────────────────────────────────────────────────────

#[derive(Component)]
pub struct LobbyRoot;

#[derive(Component, Clone, Copy, PartialEq)]
pub enum LobbyAction {
    Start,
    Cancel,
    ToggleReady,
    Faction(Faction),
    AddAi,
    AiDiff(AiDifficulty),
    RemoveAi(u64),
    CycleSeed,
    CyclePreset,
}

#[derive(Resource, Default)]
pub struct LobbyDigest(String);

/// Difficulty the host's next "Add AI" uses (picked in the lobby).
#[derive(Resource)]
pub struct AiAddDiff(pub AiDifficulty);

impl Default for AiAddDiff {
    fn default() -> Self {
        AiAddDiff(AiDifficulty::Normal)
    }
}

pub fn setup_lobby(mut commands: Commands) {
    commands.insert_resource(LobbyDigest::default());
    commands.init_resource::<AiAddDiff>();
    commands.spawn((LobbyRoot, MenuScroll, ScrollContext::default(), ScrollPosition::default(), page_root(), BackgroundColor(INK)));
}

pub fn cleanup_lobby(mut commands: Commands, q: Query<Entity, With<LobbyRoot>>) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

pub fn update_lobby(
    mut commands: Commands,
    font: Res<UiFont>,
    conn: Res<crate::LobbyConn>,
    mode: Res<LobbyMode>,
    ai_diff: Res<AiAddDiff>,
    mut digest: ResMut<LobbyDigest>,
    q_root: Query<Entity, With<LobbyRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut previews: ResMut<super::preview::PreviewCache>,
    viewport_state: (Query<&Window>, Option<Res<crate::dev::CaptureTarget>>, Res<UiScale>),
) {
    let guard = conn.0.lock().unwrap();
    let Some(t) = guard.as_ref() else { return };
    let l = t.lobby();
    drop(guard);
    let size = viewport(&viewport_state.0, viewport_state.1.as_deref(), viewport_state.2.0);
    let key = format!("{}|{}|{}|{:?}|{:?}|{:?}|{}|{}|{:?}|{:?}",
        l.connected, l.you, l.host, l.players, l.error, l.room_code, l.seed, l.preset, ai_diff.0, size);
    if digest.0 == key { return; }
    let Ok(root) = q_root.single() else { return };
    digest.0 = key;
    let is_host = l.is_host();
    let me_ready = l.me().map(|m| m.ready).unwrap_or(false);
    let my_faction = l.me().map(|m| m.faction);
    commands.entity(root).despawn_related::<Children>();
    commands.entity(root).with_children(|p| {
        p.spawn(Node { width: Val::Percent(100.0), max_width: Val::Px(1440.0), align_self: AlignSelf::Center,
            flex_direction: FlexDirection::Column, row_gap: Val::Px(28.0), flex_shrink: 0.0, ..default() }).with_children(|p| {
            masthead(p, &font, "Gather your company", false);
            if let Some(error) = &l.error { text(p, &font, error, 14.0, WARN); }
            if !l.connected && l.error.is_none() { text(p, &font, "Connecting to the host...", 16.0, TEXT_DIM); }
            if l.connected {
                match &*mode {
                    LobbyMode::LanHost { ips } => text(p, &font, if ips.is_empty() { "Friends join with your LAN address".into() }
                        else { format!("HOST ADDRESS / {}", ips.join(" or ")) }, 16.0, SAND),
                    LobbyMode::InternetHost => {
                        if let Some(code) = &l.room_code { text(p, &font, format!("ROOM CODE / {code}"), 30.0, SAND); }
                    }
                    LobbyMode::Joined => {}
                }
                p.spawn(Node { width: Val::Percent(100.0), flex_direction: if size.x < 960.0 { FlexDirection::Column } else { FlexDirection::Row },
                    column_gap: Val::Px(28.0), row_gap: Val::Px(24.0), align_items: AlignItems::FlexStart, ..default() }).with_children(|p| {
                    p.spawn(Node { width: Val::Percent(if size.x < 960.0 { 100.0 } else { 43.0 }), flex_shrink: 0.0,
                        flex_direction: FlexDirection::Column, row_gap: Val::Px(16.0), ..default() }).with_children(|p| {
                        let preset = saladin_sim::map_preset_by_index(l.preset as i32);
                        text(p, &font, preset.label, 20.0, TEXT);
                        let composed = saladin_sim::compose_seed(l.seed.max(1), l.preset);
                        map_image(p, super::preview::preview_handle(&mut previews, &mut images, composed),
                            if size.x < 960.0 { (size.x - 100.0).min(440.0) } else { ((size.x - 100.0) * 0.43).min(530.0) });
                        text(p, &font, format!("Seed {} / {}", l.seed, saladin_sim::climate_archetype(composed).label), 12.0, TEXT_DIM);
                        text(p, &font, preset.description, 14.0, TEXT_DIM);
                        if is_host { row(p, |p| {
                            control(p, &font, LobbyAction::CycleSeed, "New map", "", false, false, false);
                            control(p, &font, LobbyAction::CyclePreset, "Change geography", "", false, false, false);
                        }); }
                    });
                    p.spawn(Node { flex_grow: 1.0, min_width: Val::Px(0.0), flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(18.0), ..default() }).with_children(|p| {
                        let humans = l.players.iter().filter(|p| !p.is_ai).count();
                        let ready_n = l.players.iter().filter(|p| !p.is_ai && p.ready).count();
                        section(p, &format!("COMPANY / {ready_n} OF {humans} PLAYERS READY"), &font, |p| {
                            for pl in &l.players {
                                row(p, |p| {
                                    p.spawn(Node { flex_grow: 1.0, min_width: Val::Px(0.0), flex_direction: FlexDirection::Column,
                                        row_gap: Val::Px(4.0), ..default() }).with_children(|p| {
                                        let suffix = if pl.is_ai { format!(" / {:?} AI", pl.ai_difficulty) }
                                            else if pl.id == l.host { " / Host".into() } else if pl.id == l.you { " / You".into() } else { String::new() };
                                        text(p, &font, format!("{}{}", pl.name, suffix), 16.0, TEXT);
                                        text(p, &font, match pl.faction { Faction::Ayyubid => "Ayyubids", Faction::Crusader => "Crusaders" }, 12.0, TEXT_DIM);
                                    });
                                    text(p, &font, if pl.is_ai || pl.ready { "Ready" } else { "Not ready" }, 12.0,
                                        if pl.is_ai || pl.ready { ACCENT } else { SAND });
                                    if pl.is_ai && is_host { control(p, &font, LobbyAction::RemoveAi(pl.id), "Remove", "", false, false, false); }
                                });
                            }
                            if is_host {
                                row(p, |p| { for (d, name) in [(AiDifficulty::Easy, "Easy"), (AiDifficulty::Normal, "Normal"), (AiDifficulty::Hard, "Hard")] {
                                    control(p, &font, LobbyAction::AiDiff(d), name, "", ai_diff.0 == d, false, false);
                                } });
                                control(p, &font, LobbyAction::AddAi, "Add AI opponent", "", false, false, l.players.len() >= 8);
                            }
                        });
                        section(p, "YOUR SEAT", &font, |p| {
                            row(p, |p| { for (f, name) in [(Faction::Ayyubid, "Ayyubids"), (Faction::Crusader, "Crusaders")] {
                                control(p, &font, LobbyAction::Faction(f), name, "", my_faction == Some(f), false, false);
                            } });
                            control(p, &font, LobbyAction::ToggleReady, if me_ready { "Ready / withdraw readiness" } else { "Ready to play" }, "", me_ready, true, false);
                        });
                        if is_host {
                            let can_start = l.players.len() >= 2 && l.all_ready();
                            control(p, &font, LobbyAction::Start, "Start match", "", false, true, !can_start);
                            if !can_start { text(p, &font, if l.players.len() < 2 { "Add an AI or wait for another player." }
                                else { "Every player, including the host, must be ready." }, 12.0, TEXT_DIM); }
                        } else { text(p, &font, if me_ready { "Waiting for the host to start." } else { "Choose your faction, then confirm readiness." }, 14.0, TEXT_DIM); }
                    });
                });
            }
            row(p, |p| { control(p, &font, LobbyAction::Cancel, "Leave lobby", "", false, false, false); });
        });
    });
}

pub fn lobby_actions(
    mut clicks: MessageReader<Clicked>,
    q: Query<(&LobbyAction, &Disabled)>,
    conn: Res<crate::LobbyConn>,
    mut ai_diff: ResMut<AiAddDiff>,
    mut next: ResMut<NextState<GameState>>,
) {
    for (action, disabled) in clicked(&mut clicks, &q) {
        if disabled.0 {
            continue;
        }
        if let LobbyAction::AiDiff(d) = action {
            ai_diff.0 = *d;
            continue;
        }
        let mut guard = conn.0.lock().unwrap();
        let Some(t) = guard.as_mut() else { continue };
        match *action {
            LobbyAction::Start => t.request_start(),
            LobbyAction::ToggleReady => {
                let ready = t.lobby().me().map(|m| m.ready).unwrap_or(false);
                t.set_ready(!ready);
            }
            LobbyAction::Faction(f) => t.set_faction(f),
            LobbyAction::AddAi => {
                let l = t.lobby();
                // alternate AI factions against the host's pick for variety
                let f = match l.me().map(|m| m.faction) {
                    Some(Faction::Ayyubid) => Faction::Crusader,
                    _ => Faction::Ayyubid,
                };
                t.add_ai(ai_diff.0, f);
            }
            LobbyAction::AiDiff(_) => unreachable!(),
            LobbyAction::RemoveAi(id) => t.remove_ai(id),
            LobbyAction::CycleSeed => {
                let l = t.lobby();
                let seed = l.seed.wrapping_mul(1664525).wrapping_add(1013904223) % 100_000;
                t.set_map(seed.max(1), l.preset);
            }
            LobbyAction::CyclePreset => {
                let l = t.lobby();
                let next = (l.preset + 1) % saladin_sim::MAP_PRESETS.len() as u8;
                t.set_map(l.seed, next);
            }
            LobbyAction::Cancel => {
                *guard = None;
                next.set(GameState::Menu);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starting_a_new_skirmish_clears_previous_save_intent_and_keeps_map_settings() {
        let mut app = App::new();
        app.insert_resource(MenuConfig { load: true, seed: 9182, preset: 2, ..default() })
            .init_resource::<config::UserConfig>()
            .init_resource::<MenuScreen>()
            .init_resource::<MpForm>()
            .init_resource::<MenuError>()
            .init_resource::<crate::LobbyConn>()
            .init_resource::<LobbyMode>()
            .init_resource::<NextState<GameState>>()
            .add_message::<AppExit>()
            .add_message::<Clicked>()
            .add_systems(Update, menu_actions);
        let start = app.world_mut().spawn((MenuAction::Start, Disabled(false))).id();
        app.world_mut().write_message(Clicked(start));
        app.update();
        let config = app.world().resource::<MenuConfig>();
        assert!(!config.load, "new skirmish must not silently restore the previous save");
        assert_eq!((config.seed, config.preset), (9182, 2));
        assert!(matches!(app.world().resource::<NextState<GameState>>(), NextState::Pending(GameState::Loading)));
    }

    fn presentation(build: impl FnOnce(&mut ChildSpawnerCommands, &UiFont)) -> World {
        let mut world = World::new();
        world.commands().spawn(Node::default()).with_children(|p| build(p, &UiFont(default())));
        world.flush();
        world
    }

    #[test]
    fn multiplayer_redraw_preserves_text_focus_filters_and_join_validation() {
        let form = MpForm { name: "Salama".into(), ip: "192.168.1.10:5000".into(), room: "AB12CD".into(), focus: 3 };
        for size in [Vec2::new(1920.0, 1080.0), Vec2::new(1500.0, 1650.0), Vec2::new(800.0, 900.0)] {
            let mut world = presentation(|p, font| mp_screen(p, font, &form, &MenuError::default(), size));
            let mut fields = world.query::<(&TextInput, Has<NameInput>, Has<IpInput>, Has<RoomInput>)>();
            let mut seen = [false; 3];
            for (input, name, ip, room) in fields.iter(&world) {
                if name { assert_eq!(input.value, "Salama"); assert!(!input.focused); seen[0] = true; }
                if ip { assert_eq!(input.value, form.ip); assert!((input.filter)(':')); assert!(!(input.filter)(' ')); seen[1] = true; }
                if room { assert_eq!(input.value, form.room); assert!(input.focused); assert!(!(input.filter)(':')); seen[2] = true; }
            }
            assert_eq!(seen, [true; 3]);
            let mut buttons = world.query::<(&MenuAction, &Disabled)>();
            for action in [MenuAction::HostInternet, MenuAction::HostLan, MenuAction::JoinIp, MenuAction::JoinRoom] {
                assert!(buttons.iter(&world).any(|(a, disabled)| *a == action && !disabled.0));
            }
        }
        let mut world = presentation(|p, font| mp_screen(p, font, &MpForm::default(), &MenuError::default(), Vec2::new(1500.0, 1650.0)));
        let mut buttons = world.query::<(&MenuAction, &Disabled)>();
        for action in [MenuAction::JoinIp, MenuAction::JoinRoom] {
            assert!(buttons.iter(&world).any(|(a, disabled)| *a == action && disabled.0));
        }
    }

    #[test]
    fn skirmish_setup_keeps_every_faction_difficulty_and_geography_control() {
        let config = MenuConfig::default();
        let mut world = presentation(|p, font| sp_screen(p, font, &config, default(), Vec2::new(1500.0, 1650.0)));
        let mut buttons = world.query::<(&MenuAction, &Disabled)>();
        for action in [MenuAction::Faction(Faction::Ayyubid), MenuAction::Faction(Faction::Crusader),
            MenuAction::Difficulty(AiDifficulty::Easy), MenuAction::Difficulty(AiDifficulty::Normal),
            MenuAction::Difficulty(AiDifficulty::Hard), MenuAction::Start, MenuAction::CycleSeed] {
            assert!(buttons.iter(&world).any(|(a, disabled)| *a == action && !disabled.0));
        }
        for preset in 0..saladin_sim::MAP_PRESETS.len() {
            assert!(buttons.iter(&world).any(|(a, _)| *a == MenuAction::Preset(preset as u8)));
        }
        assert!(buttons.iter(&world).any(|(a, disabled)| *a == MenuAction::RemoveOpponent && disabled.0));
        let mut labels = world.query::<&Text>();
        assert!(!labels.iter(&world).any(|text| text.0.contains("Campaign")));
    }
}
