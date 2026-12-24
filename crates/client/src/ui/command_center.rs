use super::actions::{BuildTab, MARKET_LOT, UiAction};
use super::assets::UiAssets;
use super::navigation::ScrollContext;
use super::theme::{hp_color, morale_color};
use super::hud::{
    FORMATION_NAMES, HudBlocker, HudRoot, cargo_lines, crew_line, crop_stage_line,
    farm_line, hands_line, mode_hint_text, price_line, role_lines,
};
use super::press::{Clicked, PressTarget, Touch, clicked};
use super::widgets::Disabled;
use crate::camera::{CameraState, GameCamera, focus_on};
use crate::input::{InputMode, PlaceHint};
use crate::selection::{FormationPick, SelectedBuilding, Selection, SelectionInfo};
use crate::terrain::HeightField;
use crate::{LocalPlayer, UiFont};
use bevy::input::mouse::MouseWheel;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::window::PrimaryWindow;
use saladin_protocol::{Building, EnterTarget, GameId, Owner, Player, Pos, Research, ResourceNode, Tick, Unit};
use saladin_sim::{
    BUILD_CATEGORIES, BuildState, BuildStatus, BuildingKind, FormationShape, GatherState,
    MAX_BUILDERS, QUEUE_CAP, ResearchProgressRow, ResearchStatus, ResourceCost, ResourceType,
    Stance, UnitKind, UnitRole, V2, building_def, build_panel_state, can_host_garrison,
    cancel_refund, demolish_refund, hall_label, operational,
    research_panel_state, roster_for, unit_def,
};
use std::collections::{BTreeMap, HashSet};

pub const FONT_SIZES: &[f32] = &[9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 19.0, 22.0];

const INK: Color = Color::srgba(0.025, 0.047, 0.054, 0.96);
const PAPER: Color = Color::srgb(0.95, 0.93, 0.87);
const MUTED: Color = Color::srgb(0.62, 0.69, 0.68);
const ACCENT: Color = Color::srgb(0.65, 0.83, 0.73);
const RULE: Color = Color::srgba(0.52, 0.64, 0.59, 0.25);
const ACTION: Color = Color::srgb(0.10, 0.16, 0.17);
const WARNING: Color = Color::srgb(0.91, 0.59, 0.40);

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Context,
    Construction,
    Research,
    Trade,
    Help,
    Economy(ResourceType),
}

#[derive(Resource, Default)]
pub struct CommandCenter {
    pub panel: Panel,
    selection: Vec<u64>,
    building: Option<u64>,
    resource: Option<u64>,
    mode: InputMode,
    tab: usize,
    rendered_panel: Panel,
    refresh_at: f64,
    digest: String,
    scroll_generation: u64,
    census: Census,
    entry_counts: (u32, u32, i32),
}

#[derive(Default, Debug)]
struct Census {
    workers: usize,
    idle: usize,
    army: usize,
    pop: i32,
    cap: i32,
    afield: i32,
    short: i32,
    supply_line: String,
    selected_workers: usize,
    selected_cargo: [i32; 4],
    stance: Option<Stance>,
    mixed_stances: bool,
    jobs: BTreeMap<String, usize>,
    activity: Vec<Activity>,
    resources: [ResourceWork; 4],
}

#[derive(Default, Debug)]
struct ResourceWork {
    gatherers: Vec<u64>,
    tenders: Vec<u64>,
    boats: Vec<u64>,
    haulers: Vec<u64>,
    carried: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkGroup { Gatherers, Tenders, Boats, Haulers }

impl ResourceWork {
    fn group(&self, kind: WorkGroup) -> &[u64] {
        match kind {
            WorkGroup::Gatherers => &self.gatherers, WorkGroup::Tenders => &self.tenders,
            WorkGroup::Boats => &self.boats, WorkGroup::Haulers => &self.haulers,
        }
    }
}

fn idle_worker(unit: &Unit) -> bool {
    unit_def(unit.kind).builds() && unit.hp > 0 && unit.garrisoned_in == 0
        && unit.gather_state == GatherState::Idle && unit.job_site == 0
        && !unit.has_target && unit.attack_target == 0
}

fn resource_job(unit: &Unit, node: Option<&ResourceNode>, site: Option<&Building>) -> Option<(ResourceType, WorkGroup)> {
    if unit.hp <= 0 || unit.garrisoned_in != 0 || unit_def(unit.kind).carry == 0 { return None; }
    match unit.gather_state {
        GatherState::Constructing if site.is_some_and(|b| b.kind == BuildingKind::Farm && b.state == BuildState::Complete) =>
            Some((ResourceType::Food, WorkGroup::Tenders)),
        GatherState::ToStockpile if unit.carrying > 0 => Some((unit.carry_type, WorkGroup::Haulers)),
        GatherState::ToResource | GatherState::Harvesting => node.map(|n| (n.res_type,
            if unit_def(unit.kind).role == UnitRole::Boat { WorkGroup::Boats } else { WorkGroup::Gatherers })),
        _ => None,
    }
}

#[derive(Debug)]
struct Activity {
    id: u64,
    kind: BuildingKind,
    state: BuildState,
    progress: i32,
    builders: i32,
    queue: Vec<UnitKind>,
    training: i32,
}

#[derive(Component, Clone, Copy)]
pub enum ClientAction {
    Overview,
    Construction,
    Research,
    Trade,
    Help,
    Back,
    SelectIdle,
    Focus(u64),
    ChoosePlan,
    Economy(ResourceType),
    SelectWorkers(ResourceType, WorkGroup),
}

#[derive(Component)]
pub struct CommandDeck;
#[derive(Component)]
pub struct CommandCatalogue;
#[derive(Component)]
pub struct CommandScroll;
#[derive(Component)]
pub struct CommandButton;
#[derive(Component)]
pub struct CommandHeading;
#[derive(Component, Clone, Copy)]
pub enum ButtonKind { Primary, Secondary, Quiet, Selected }
#[derive(Component)]
pub struct LedgerValue(usize);
#[derive(Component)]
pub enum PlanLabel { Instruction, Preview }
#[derive(Component, Clone, Copy)]
pub enum Surface { Ledger, Deck, Catalogue }
#[derive(Component, Clone, Copy)]
pub enum Content { Deck, Catalogue }

fn words(p: &mut ChildSpawnerCommands, font: &UiFont, value: impl Into<String>, size: f32, color: Color) -> Entity {
    p.spawn((
        Text::new(value.into()),
        TextFont { font: font.0.clone().into(), font_size: FontSize::Px(size), ..default() },
        TextColor(color),
        Node { min_width: Val::Px(0.0), flex_shrink: 0.0, ..default() },
    )).id()
}

fn heading(p: &mut ChildSpawnerCommands, font: &UiFont, title: &str, detail: &str) {
    let title = words(p, font, title, 22.0, PAPER);
    p.commands().entity(title).insert(CommandHeading);
    if !detail.is_empty() { words(p, font, detail, 12.0, MUTED); }
}

fn separator(p: &mut ChildSpawnerCommands) {
    p.spawn((Node { width: Val::Percent(100.0), height: Val::Px(1.0), flex_shrink: 0.0,
        margin: UiRect::axes(Val::Px(0.0), Val::Px(7.0)), ..default() }, BackgroundColor(RULE)));
}

fn horizontal(p: &mut ChildSpawnerCommands, body: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn(Node { width: Val::Percent(100.0), flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(6.0), row_gap: Val::Px(6.0), ..default() }).with_children(body);
}

fn action<C: Component>(
    p: &mut ChildSpawnerCommands, font: &UiFont, title: &str, detail: &str,
    command: C, disabled: bool,
) -> Entity {
    button(p, font, title, detail, command, disabled, ButtonKind::Secondary)
}

fn button<C: Component>(p: &mut ChildSpawnerCommands, font: &UiFont, title: &str, detail: &str,
    command: C, disabled: bool, kind: ButtonKind) -> Entity {
    let quiet = matches!(kind, ButtonKind::Quiet);
    let primary = matches!(kind, ButtonKind::Primary);
    let mut button = p.spawn((PressTarget::default(), CommandButton, kind, command, Disabled(disabled),
        Node { min_height: Val::Px(if primary { 48.0 } else if quiet { 28.0 } else { 38.0 }),
            min_width: Val::Px(if primary { 156.0 } else if quiet { 0.0 } else if detail.is_empty() { 104.0 } else { 152.0 }),
            max_width: Val::Percent(100.0), flex_shrink: 0.0,
            flex_grow: if matches!(kind, ButtonKind::Secondary | ButtonKind::Selected) { 1.0 } else { 0.0 },
            padding: UiRect::axes(Val::Px(if quiet { 0.0 } else { 12.0 }), Val::Px(if quiet { 4.0 } else { 9.0 })),
            flex_direction: FlexDirection::Column, row_gap: Val::Px(3.0),
            align_items: if primary { AlignItems::Center } else { AlignItems::Stretch },
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(if quiet { 0.0 } else { 1.0 })), ..default() },
        BackgroundColor(button_color(kind, disabled, Touch::Resting)),
        BorderColor::all(if primary || matches!(kind, ButtonKind::Selected) { ACCENT } else { RULE })));
    button.with_children(|p| {
        let title = words(p, font, title, if primary { 16.0 } else if quiet { 12.0 } else { 14.0 },
            if disabled { MUTED } else if quiet { ACCENT } else { PAPER });
        p.commands().entity(title).insert(TextLayout::no_wrap());
        if !detail.is_empty() { words(p, font, detail, 11.0, if disabled { MUTED } else { ACCENT }); }
    });
    button.id()
}

fn portrait(p: &mut ChildSpawnerCommands, image: Option<Handle<Image>>, size: f32) {
    if let Some(image) = image {
        p.spawn((Node { width: Val::Px(size), height: Val::Px(size), flex_shrink: 0.0, ..default() }, ImageNode::new(image)));
    }
}

fn price(cost: &ResourceCost) -> String {
    [(cost.wood, "wood"), (cost.stone, "stone"), (cost.food, "food"), (cost.gold, "gold")]
        .into_iter().filter(|(n, _)| *n > 0).map(|(n, name)| format!("{n} {name}"))
        .collect::<Vec<_>>().join("   ")
}

fn progress(p: &mut ChildSpawnerCommands, ratio: f32) {
    colored_progress(p, ratio, ACCENT);
}

fn colored_progress(p: &mut ChildSpawnerCommands, ratio: f32, color: Color) {
    p.spawn((Node { width: Val::Percent(100.0), height: Val::Px(4.0), flex_shrink: 0.0,
        margin: UiRect::vertical(Val::Px(5.0)), ..default() }, BackgroundColor(ACTION)))
        .with_children(|p| { p.spawn((Node { width: Val::Percent(ratio.clamp(0.0, 1.0) * 100.0),
            height: Val::Percent(100.0), ..default() }, BackgroundColor(color))); });
}

pub fn setup(mut commands: Commands, font: Res<UiFont>, minimap: Res<crate::minimap::MinimapTexture>) {
    commands.insert_resource(CommandCenter::default());
    commands.spawn((HudRoot, HudBlocker, Surface::Ledger, GlobalZIndex(100),
        Node { position_type: PositionType::Absolute, top: Val::Px(18.0), left: Val::Px(20.0),
            max_width: Val::Percent(95.0), padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
            flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(0.0), row_gap: Val::Px(10.0),
            align_items: AlignItems::Center, border: UiRect::bottom(Val::Px(1.0)), ..default() },
        BackgroundColor(INK), BorderColor::all(RULE)))
        .with_children(|p| {
            button(p, &font, "Settlement", "", ClientAction::Overview, false, ButtonKind::Quiet);
            for (i, title) in [(0, "TIMBER"), (1, "STONE"),
                (2, "PROVISIONS"), (3, "GOLD"), (4, "POPULATION")] {
                let mut cell = p.spawn((Node { width: Val::Px(if i == 4 { 136.0 } else { 112.0 }), flex_shrink: 0.0,
                    padding: UiRect::left(Val::Px(20.0)), margin: UiRect::left(Val::Px(if i == 0 { 20.0 } else { 0.0 })),
                    align_items: AlignItems::Center, border: UiRect::left(Val::Px(1.0)), ..default() }, BorderColor::all(RULE)));
                if let Some(resource) = ResourceType::from_u8(i as u8) {
                    cell.insert((PressTarget::default(), CommandButton, ButtonKind::Quiet, Disabled(false),
                        ClientAction::Economy(resource), BackgroundColor(Color::NONE)));
                }
                cell.with_children(|p| {
                        p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(2.0), ..default() })
                            .with_children(|p| {
                                words(p, &font, title, 10.0, MUTED);
                                p.spawn((LedgerValue(i), Text::new("0"), TextFont { font: font.0.clone().into(),
                                    font_size: FontSize::Px(22.0), ..default() }, TextLayout::no_wrap(), TextColor(PAPER)));
                            });
                    });
            }
        });
    for (surface, content) in [(Surface::Deck, Content::Deck), (Surface::Catalogue, Content::Catalogue)] {
        let mut root = commands.spawn((HudRoot, HudBlocker, surface, GlobalZIndex(110),
            Node { position_type: PositionType::Absolute, left: Val::Px(20.0), bottom: Val::Px(20.0),
                width: Val::Px(480.0), max_height: Val::Px(360.0), padding: UiRect::all(Val::Px(18.0)),
                flex_direction: FlexDirection::Column, border: UiRect::top(Val::Px(2.0)),
                display: if matches!(surface, Surface::Catalogue) { Display::None } else { Display::Flex },
                ..default() }, BackgroundColor(INK), BorderColor::all(ACCENT)));
        if matches!(surface, Surface::Deck) { root.insert(CommandDeck); } else { root.insert(CommandCatalogue); }
        root.with_children(|p| {
            p.spawn((content, CommandScroll, ScrollContext::default(), ScrollPosition::default(), Node {
                width: Val::Percent(100.0), flex_grow: 1.0, min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column, row_gap: Val::Px(7.0),
                overflow: Overflow::scroll_y(), ..default()
            }));
        });
    }
    commands.spawn((HudRoot, HudBlocker, super::assets::MinimapFrame,
        Node { position_type: PositionType::Absolute, width: Val::Px(0.0), height: Val::Px(0.0),
            border: UiRect::all(Val::Px(1.0)), ..default() }, BorderColor::all(RULE),
        ImageNode::new(minimap.0.clone()).with_mode(bevy::ui::widget::NodeImageMode::Stretch)));
}

#[derive(Clone, Copy, Debug)]
struct Geometry { deck: Rect, catalogue: Rect, replace_deck: bool }

fn geometry(size: Vec2, scale: f32) -> Geometry {
    let margin = 20.0;
    let map = 268.0 / scale;
    let stacked = size.x < 760.0;
    let bottom = if stacked { map + margin } else { margin };
    let width = if stacked { size.x - 2.0 * margin } else { (size.x - map - 3.0 * margin).min(480.0) }.max(120.0);
    let height = (size.y * 0.34).min(390.0).min((size.y - bottom - 108.0).max(70.0));
    let deck = Rect::from_corners(Vec2::new(margin, size.y - bottom - height), Vec2::new(margin + width, size.y - bottom));
    let room = size.x - deck.max.x - map - margin * 2.0;
    let alongside = size.x > size.y * 1.2 && room >= 420.0;
    let cat_bottom = if alongside { bottom } else { bottom + height + 16.0 };
    let replace_deck = !alongside && size.y - cat_bottom - 108.0 < 180.0;
    let cat_bottom = if replace_deck { bottom } else { cat_bottom };
    let cat_x = if alongside { deck.max.x + 16.0 } else { margin };
    let cat_width = if alongside { room.min(620.0) } else { (size.x - margin * 2.0).min(760.0) };
    let cat_height = (size.y - cat_bottom - 108.0).max(70.0).min(560.0);
    Geometry { deck, catalogue: Rect::from_corners(Vec2::new(cat_x, size.y - cat_bottom - cat_height),
        Vec2::new(cat_x + cat_width, size.y - cat_bottom)), replace_deck }
}

pub fn layout(
    windows: Query<&Window>, capture: Option<Res<crate::dev::CaptureTarget>>, scale: Res<UiScale>,
    state: Res<CommandCenter>, mut roots: Query<(&Surface, &mut Node)>,
) {
    let Ok(window) = windows.single() else { return };
    let pixels = capture.as_ref().map_or(Vec2::new(window.physical_width() as f32, window.physical_height() as f32), |c| c.1.as_vec2());
    let factor = (if capture.is_some() { 1.0 } else { window.scale_factor() }) * scale.0;
    let size = pixels / factor;
    let g = geometry(size, factor);
    for (surface, mut node) in &mut roots {
        let mut desired = node.clone();
        let rect = match surface {
            Surface::Ledger => {
                desired.right = Val::Auto;
                desired.width = Val::Auto;
                desired.max_width = Val::Px((size.x - 40.0 - if size.x >= 1100.0 { 160.0 } else { 0.0 }).max(200.0));
                if *node != desired { *node = desired; }
                continue;
            }
            Surface::Deck => {
                desired.display = if state.panel == Panel::Construction && g.replace_deck { Display::None } else { Display::Flex };
                g.deck
            }
            Surface::Catalogue => {
                desired.display = if state.panel == Panel::Construction { Display::Flex } else { Display::None };
                g.catalogue
            }
        };
        desired.left = Val::Px(rect.min.x);
        desired.top = Val::Auto;
        desired.bottom = Val::Px(size.y - rect.max.y);
        desired.width = Val::Px(rect.width());
        desired.height = Val::Auto;
        desired.max_height = Val::Px(rect.height());
        if *node != desired { *node = desired; }
    }
}

pub fn ledger(
    local: Res<LocalPlayer>, tick: Res<Tick>, center: Res<CommandCenter>,
    players: Query<&Player>, mut text: Query<(&LedgerValue, &mut Text, &mut TextColor)>,
    mut last: Local<Option<(u64, i32, i32)>>,
) {
    let key = (tick.0, center.census.pop, center.census.cap);
    if *last == Some(key) { return; }
    *last = Some(key);
    let Some(p) = players.iter().find(|p| p.player_id == local.0) else { return };
    for (slot, mut text, mut color) in &mut text {
        text.0 = match slot.0 {
            0 => p.stock.wood.to_string(), 1 => p.stock.stone.to_string(),
            2 => p.stock.food.to_string(), 3 => p.stock.gold.to_string(),
            _ => format!("{} / {}", center.census.pop, center.census.cap),
        };
        color.0 = if slot.0 == 4 && center.census.pop >= center.census.cap { WARNING } else { PAPER };
    }
}

pub fn update(
    mut commands: Commands,
    view: (Res<UiFont>, Res<UiAssets>, Res<LocalPlayer>, Res<Time>),
    selection: (Res<Selection>, Res<SelectedBuilding>, Res<SelectionInfo>, Res<FormationPick>),
    input: (Res<InputMode>, Res<BuildTab>, Res<PlaceHint>),
    mut center: ResMut<CommandCenter>,
    data: (Query<&Player>, Query<(&GameId, &Owner, &Pos, &Unit)>, Query<(&GameId, &Owner, &Pos, &Building)>, Query<&Research>, Query<(&GameId, &ResourceNode)>, Query<(&GameId, &EnterTarget)>, Query<&GameId, With<saladin_protocol::PendingRoute>>),
    mut bodies: Query<(Entity, &Content, &mut ScrollContext)>,
) {
    let (font, assets, local, time) = view;
    let (picked, selected, info, formation) = selection;
    let (mode, tab, hint) = input;
    let context_changed = center.selection != picked.ids() || center.building != selected.id
        || center.resource != info.resource.as_ref().map(|r| r.id);
    if context_changed { center.panel = Panel::Context; }
    let transition = context_changed || center.rendered_panel != center.panel || center.tab != tab.0;
    let entry_counts = (info.entering, info.approaching, selected.approaching);
    let immediate = transition || center.mode != *mode || formation.is_changed() || center.entry_counts != entry_counts;
    if !immediate && time.elapsed_secs_f64() < center.refresh_at { return; }
    center.refresh_at = time.elapsed_secs_f64() + 0.15;
    center.selection = picked.ids().to_vec();
    center.building = selected.id;
    center.resource = info.resource.as_ref().map(|r| r.id);
    center.rendered_panel = center.panel;
    center.mode = *mode;
    center.tab = tab.0;
    center.entry_counts = entry_counts;
    let (players, units, buildings, research, nodes, entries, routes) = data;
    let pending: HashSet<_> = routes.iter().map(|id| id.0).collect();
    let entering: HashSet<_> = entries.iter().map(|(id, _)| id.0).collect();
    let node_rows: BTreeMap<_, _> = nodes.iter().map(|(id, node)| (id.0, node)).collect();
    let Some(player) = players.iter().find(|p| p.player_id == local.0) else { return };
    let mut census = Census::default();
    let mut owned = HashSet::new();
    let mut counts = [0i32; BuildingKind::ALL.len()];
    let mut building_rows = BTreeMap::new();
    for (id, owner, _, b) in &buildings {
        if owner.0 != local.0 { continue; }
        counts[b.kind as usize] += 1;
        building_rows.insert(id.0, *b);
        if operational(b.state) {
            owned.insert(b.kind);
            census.cap += building_def(b.kind).pop;
        }
        if b.state != BuildState::Complete || b.queue_len > 0 {
            let queue: Vec<_> = b.queued().iter().filter_map(|&k| UnitKind::from_u8(k)).collect();
            let training = queue.first().map_or(0, |&kind| {
                (b.train_work / unit_def(kind).train_time.max(saladin_sim::Fx::ONE) * saladin_sim::Fx::from_num(100)).to_num::<i32>()
            });
            census.activity.push(Activity { id: id.0, kind: b.kind, state: b.state,
                progress: (b.work.to_num::<f32>() * 100.0) as i32, builders: b.builders, queue, training });
        }
    }
    census.activity.sort_by_key(|a| a.id);
    for (id, owner, _, u) in &units {
        if owner.0 != local.0 { continue; }
        let def = unit_def(u.kind);
        if picked.contains(&id.0) && u.garrisoned_in == 0 {
            census.selected_cargo[u.carry_type as usize] += u.carrying;
        }
        if u.hp > 0 && u.garrisoned_in == 0 && def.carry > 0 {
            census.resources[u.carry_type as usize].carried += u.carrying;
        }
        if let Some((resource, kind)) = resource_job(u, node_rows.get(&u.target_node).copied(), building_rows.get(&u.job_site)) {
            let group = &mut census.resources[resource as usize];
            match kind {
                WorkGroup::Gatherers => group.gatherers.push(id.0), WorkGroup::Tenders => group.tenders.push(id.0),
                WorkGroup::Boats => group.boats.push(id.0), WorkGroup::Haulers => group.haulers.push(id.0),
            }
        }
        census.pop += def.pop_cost;
        if def.attack > 0 && picked.contains(&id.0) {
            if let Some(stance) = census.stance {
                census.mixed_stances |= stance != u.stance;
            } else {
                census.stance = Some(u.stance);
            }
        }
        if def.role == UnitRole::Worker {
            census.workers += 1;
            if idle_worker(u) && !entering.contains(&id.0) && !pending.contains(&id.0) { census.idle += 1; }
            if picked.contains(&id.0) {
                census.selected_workers += 1;
                let job = if pending.contains(&id.0) { "Finding a route".into() } else if entering.contains(&id.0) { "Entering shelter or transport".into() } else { match u.gather_state {
                    GatherState::Constructing => if building_rows.get(&u.job_site).is_some_and(|b| b.kind == BuildingKind::Farm && operational(b.state)) { "Tending fields".into() } else { "Building / repairing".into() },
                    GatherState::Harvesting => format!("Gathering {:?}", u.carry_type),
                    GatherState::ToResource => "Walking to resources".into(),
                    GatherState::ToStockpile => format!("Hauling {:?}", u.carry_type),
                    GatherState::Idle if u.has_target => "Moving".into(),
                    GatherState::Idle => "Awaiting orders".into(),
                }};
                *census.jobs.entry(job).or_default() += 1;
            }
        } else if def.attack > 0 { census.army += 1; }
    }
    for resource in &mut census.resources {
        resource.gatherers.sort_unstable(); resource.tenders.sort_unstable();
        resource.boats.sort_unstable(); resource.haulers.sort_unstable();
    }
    let stores = super::hud::supply_stores(buildings.iter().map(|(_, owner, pos, b)| (owner, pos, b)), local.0);
    let supply = super::hud::supply_readout(units.iter().filter(|(_, owner, _, _)| owner.0 == local.0)
        .map(|(_, _, pos, u)| (u.kind, u.ration, pos.pos)), &stores);
    census.afield = supply.afield;
    census.short = supply.short;
    census.supply_line = supply.line(player.stock.food).0;
    let research: Vec<_> = research.iter().filter(|r| r.owner == local.0)
        .map(|r| ResearchProgressRow { tech: r.tech, progress: r.progress, done: r.done }).collect();
    let digest = format!("{:?}|{:?}|{:?}|{:?}|{}|{:?}|{}|{}|{}|{}|{:?}|{}|{:?}|{:?}|{:?}",
        census, player.stock, center.panel, *mode, tab.0, selected.id, selected.hp,
        (selected.work * 100.0) as i32, (selected.train_progress * 100.0) as i32, selected.builders,
        selected.queue, player.tech_mask, selected.crop, info.resource, hint.0)
        + &format!("|{}|{}|{}|{:?}|{:?}|{}|{}|{}", info.total, (info.avg_hp * 100.0) as i32,
            (info.avg_morale * 100.0) as i32, formation.0, research.iter().map(|r| (r.tech, r.done, (r.progress.to_num::<f32>() * 100.0) as i32)).collect::<Vec<_>>(), info.approaching, info.entering, selected.approaching);
    center.census = census;
    if !immediate && digest == center.digest { return; }
    center.digest = digest;
    if transition { center.scroll_generation = center.scroll_generation.wrapping_add(1); }
    for (entity, content, mut context) in &mut bodies {
        if context.0 != center.scroll_generation { context.0 = center.scroll_generation; }
        commands.entity(entity).despawn_related::<Children>();
        commands.entity(entity).with_children(|p| match content {
            Content::Catalogue => catalogue(p, &font, &assets, player, &owned, &counts, tab.0),
            Content::Deck => {
                if let InputMode::Build(kind) = *mode {
                    planning(p, &font, &assets, player, kind, hint.0);
                } else if center.panel == Panel::Research && selected.id.is_some() {
                    research_view(p, &font, player, &owned, &research);
                } else if center.panel == Panel::Trade && selected.id.is_some() {
                    trade_view(p, &font, player);
                } else if center.panel == Panel::Help {
                    orders_help(p, &font);
                } else if let Panel::Economy(resource) = center.panel {
                    economy_view(p, &font, player, resource, &center.census);
                } else if selected.id.is_some() {
                    building_view(p, &font, &assets, player, &selected, &owned,
                        selected.id.is_some_and(|id| building_rows.contains_key(&id)));
                } else if info.total > 0 {
                    units_view(p, &font, &assets, player, &info, &center.census, formation.0);
                } else if let Some(resource) = &info.resource {
                    heading(p, &font, &format!("{:?} deposit", resource.kind), resource.habitat);
                    words(p, &font, format!("{} / {} available   {} working", resource.remaining, resource.cap, resource.hands), 16.0, PAPER);
                    progress(p, resource.remaining as f32 / resource.cap.max(1) as f32);
                    words(p, &font, if resource.renewable { "This resource replenishes." } else { "This deposit is finite." }, 12.0, MUTED);
                    words(p, &font, if resource.sea { "Select a fishing skiff and right-click this school." }
                        else { "Select workers and right-click this deposit." }, 12.0, MUTED);
                    action(p, &font, "Settlement", "Return to overview", ClientAction::Overview, false);
                } else {
                    overview(p, &font, &assets, player, &center.census);
                }
            }
        });
    }
}

fn economy_view(p: &mut ChildSpawnerCommands, font: &UiFont, player: &Player, resource: ResourceType, census: &Census) {
    let title = match resource { ResourceType::Wood => "Timber", ResourceType::Stone => "Stone",
        ResourceType::Food => "Provisions", ResourceType::Gold => "Gold" };
    let work = &census.resources[resource as usize];
    heading(p, font, title, &format!("{} stored / {} carried by crews", player.stock.get(resource), work.carried));
    button(p, font, "Back to selection", "", ClientAction::Back, false, ButtonKind::Quiet);
    separator(p);
    for (kind, label, detail) in [(WorkGroup::Gatherers, "Gathering crews", "Travelling to or working deposits"),
        (WorkGroup::Tenders, "Field tenders", "Growing the next harvest"),
        (WorkGroup::Boats, "Fishing boats", "Working or waiting over a school"),
        (WorkGroup::Haulers, "Returning crews", "Delivering a load to storage")] {
        let count = work.group(kind).len();
        if count > 0 {
            action(p, font, &format!("{count}  {label}"), detail, ClientAction::SelectWorkers(resource, kind), false);
        }
    }
    if work.gatherers.is_empty() && work.tenders.is_empty() && work.boats.is_empty() && work.haulers.is_empty() {
        words(p, font, "No crews assigned to this resource.", 13.0, WARNING);
    }
    words(p, font, match resource {
        ResourceType::Wood => "Timber stands are finite. Select workers, then right-click a stand to assign them.",
        ResourceType::Stone => "Quarries are finite. Nearby storage shortens the trip between loads.",
        ResourceType::Food => "Tenders grow fields; gatherers reap ripe crops. Fishing boats need a reachable waterfront store.",
        ResourceType::Gold => "Mineral veins and river placers are finite. Place storage near a secure deposit.",
    }, 12.0, MUTED);
    if resource == ResourceType::Food && census.afield > 0 {
        words(p, font, &census.supply_line, 12.0, if census.short > 0 { WARNING } else { MUTED });
    }
    if census.idle > 0 {
        action(p, font, &format!("Select {} idle workers", census.idle), "Right-click a deposit to assign them", ClientAction::SelectIdle, false);
    }
}

fn overview(p: &mut ChildSpawnerCommands, font: &UiFont, assets: &UiAssets, player: &Player, c: &Census) {
    heading(p, font, "Settlement", &format!("{:?}   {} workers   {} soldiers", player.faction, c.workers, c.army));
    p.spawn(Node { width: Val::Percent(100.0), align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween, column_gap: Val::Px(18.0),
        margin: UiRect::vertical(Val::Px(8.0)), ..default() }).with_children(|p| {
            button(p, font, "Build", "", ClientAction::Construction, false, ButtonKind::Primary);
            p.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::FlexEnd,
                row_gap: Val::Px(2.0), ..default() }).with_children(|p| {
                    let idle = words(p, font, format!("{} idle workers", c.idle), 14.0, if c.idle > 0 { WARNING } else { MUTED });
                    p.commands().entity(idle).insert(TextLayout::no_wrap());
                    if c.idle > 0 { button(p, font, "Select idle", "", ClientAction::SelectIdle, false, ButtonKind::Quiet); }
                });
        });
    p.spawn(Node { width: Val::Percent(100.0), justify_content: JustifyContent::SpaceBetween, ..default() })
        .with_children(|p| {
            button(p, font, "Auto-assign idle workers", "", UiAction::GatherAll, c.idle == 0, ButtonKind::Quiet);
            button(p, font, "Orders / keys", "", ClientAction::Help, false, ButtonKind::Quiet);
        });
    separator(p);
    let sites = c.activity.iter().filter(|a| a.state != BuildState::Complete).count();
    let queued: usize = c.activity.iter().map(|a| a.queue.len()).sum();
    if !c.activity.is_empty() { words(p, font, format!("{sites} construction sites   {queued} units in training"), 12.0, MUTED); }
    if c.afield > 0 {
        words(p, font, &c.supply_line, 12.0, if c.short > 0 { WARNING } else { MUTED });
    }
    for a in &c.activity {
        let detail = if a.state != BuildState::Complete {
            format!("{}% complete / {} builders", a.progress, a.builders)
        } else {
            format!("{} queued / {}% {}", a.queue.len(), a.training,
                a.queue.first().map_or("", |&kind| unit_def(kind).label))
        };
        p.spawn(Node { width: Val::Percent(100.0), align_items: AlignItems::Center, column_gap: Val::Px(8.0), ..default() })
            .with_children(|p| {
                portrait(p, assets.building_icon(a.kind, player.faction), 40.0);
                action(p, font, hall_label(a.kind, player.faction), &detail, ClientAction::Focus(a.id), false);
            });
    }
    if c.activity.is_empty() { words(p, font, "No active construction or training orders.", 12.0, MUTED); }
}

fn units_view(p: &mut ChildSpawnerCommands, font: &UiFont, assets: &UiAssets, player: &Player,
    info: &SelectionInfo, census: &Census, shape: FormationShape) {
    let kind = info.by_kind.iter().enumerate().max_by_key(|(_, n)| **n).and_then(|(i, _)| UnitKind::from_u8(i as u8));
    p.spawn(Node { column_gap: Val::Px(14.0), align_items: AlignItems::Center, ..default() }).with_children(|p| {
        portrait(p, kind.and_then(|k| assets.unit_icon(k, player.faction)), 82.0);
        p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0), min_width: Val::Px(0.0), flex_grow: 1.0, flex_basis: Val::Px(0.0), ..default() })
            .with_children(|p| heading(p, font, &format!("{} selected", info.total), kind.map_or("", |k| unit_def(k).label)));
    });
    let health = format!("Health {}%", (info.avg_hp * 100.0) as i32);
    words(p, font, if info.has_combat { format!("{health}   Morale {}%", (info.avg_morale * 100.0) as i32) } else { health }, 13.0, PAPER);
    colored_progress(p, info.avg_hp, hp_color(info.avg_hp));
    if info.has_combat { colored_progress(p, info.avg_morale, morale_color(info.avg_morale)); }
    if let Some(kind) = kind {
        let def = saladin_sim::effective_unit_def(kind, player.tech_mask);
        if def.attack > 0 {
            words(p, font, format!("Attack {} / range {:.1} / {:?} armor", def.attack, def.range.to_num::<f32>(), def.armor_class), 12.0, MUTED);
        } else if def.carry > 0 {
            words(p, font, format!("Hauling capacity {}", def.carry), 12.0, MUTED);
        }
    }
    if info.short > 0 { words(p, font, format!("{} soldiers on reduced rations", info.short), 12.0, WARNING); }
    if info.berths > 0 {
        let (hold, how) = cargo_lines(info.aboard, info.berths);
        words(p, font, hold, 14.0, PAPER);
        words(p, font, how, 12.0, MUTED);
        if info.approaching > 0 {
            words(p, font, format!("{} passengers approaching / {} unreserved places", info.approaching,
                info.berths.saturating_sub(info.aboard + info.approaching)), 12.0, ACCENT);
        }
    }
    if info.entering > 0 { words(p, font, format!("{} approaching shelter or transport", info.entering), 12.0, ACCENT); }
    if census.selected_cargo.iter().any(|amount| *amount > 0) {
        let load = census.selected_cargo.iter().zip(["wood", "stone", "food", "gold"])
            .filter(|(amount, _)| **amount > 0).map(|(amount, name)| format!("{amount} {name}")).collect::<Vec<_>>().join(" / ");
        words(p, font, format!("Carrying {load}"), 13.0, PAPER);
        action(p, font, "Return goods", "Nearest reachable store", UiAction::ReturnCargo, false);
    }
    if census.selected_workers > 0 {
        separator(p);
        for (job, count) in &census.jobs { words(p, font, format!("{count}  {job}"), 13.0, PAPER); }
        horizontal(p, |p| {
            action(p, font, "Build", "Choose a structure", ClientAction::Construction, false);
            if !info.has_combat { action(p, font, "Stop", "Release current work", UiAction::StopSelected, false); }
        });
        words(p, font, "Ctrl + right-click a friendly building to take shelter instead of repairing.", 12.0, MUTED);
    }
    if census.selected_workers == 0 || info.has_combat {
        horizontal(p, |p| {
            action(p, font, "Attack-move", "Choose a destination", UiAction::ArmAttackMove, !info.has_combat);
            action(p, font, "Stop", "Hold current position", UiAction::StopSelected, false);
        });
        separator(p);
        if info.has_combat {
            words(p, font, if census.mixed_stances { "ENGAGEMENT / MIXED ORDERS" } else { "ENGAGEMENT" }, 10.0, MUTED);
            horizontal(p, |p| for (stance, label) in [(Stance::Aggressive, "Advance"), (Stance::Defensive, "Defend"), (Stance::HoldGround, "Hold ground")] {
                button(p, font, label, "", UiAction::Stance(stance), false,
                    if !census.mixed_stances && census.stance == Some(stance) { ButtonKind::Selected } else { ButtonKind::Secondary });
            });
        }
        words(p, font, &format!("FORMATION / {shape:?}"), 10.0, MUTED);
        horizontal(p, |p| for (formation, name) in FORMATION_NAMES {
            button(p, font, name, "", UiAction::Formation(formation), false,
                if shape == formation { ButtonKind::Selected } else { ButtonKind::Secondary });
        });
        if info.by_kind.iter().enumerate().any(|(i, &n)| n > 0 && UnitKind::from_u8(i as u8).is_some_and(|k| unit_def(k).carry > 0)) {
            action(p, font, "Auto-gather", "Assign idle workers and fishing boats", UiAction::GatherAll, false);
        }
    }
    action(p, font, "Settlement", "Clear selection", ClientAction::Overview, false);
    button(p, font, "Orders / keys", "", ClientAction::Help, false, ButtonKind::Quiet);
}

fn building_view(p: &mut ChildSpawnerCommands, font: &UiFont, assets: &UiAssets, player: &Player,
    selected: &SelectedBuilding, owned: &HashSet<BuildingKind>, mine: bool) {
    let def = building_def(selected.kind);
    let live = operational(selected.state);
    p.spawn(Node { column_gap: Val::Px(14.0), align_items: AlignItems::Center, ..default() }).with_children(|p| {
        portrait(p, assets.building_icon(selected.kind, selected.faction), 92.0);
        p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0), min_width: Val::Px(0.0), flex_grow: 1.0, flex_basis: Val::Px(0.0), ..default() })
            .with_children(|p| heading(p, font, hall_label(selected.kind, selected.faction), &format!("{} / {} integrity", selected.hp, selected.max_hp)));
    });
    colored_progress(p, selected.hp as f32 / selected.max_hp.max(1) as f32,
        hp_color(selected.hp as f32 / selected.max_hp.max(1) as f32));
    if !mine {
        words(p, font, "Opponent's structure", 12.0, MUTED);
        action(p, font, "Settlement", "Return to your overview", ClientAction::Overview, false);
        return;
    }
    if selected.state != BuildState::Complete {
        progress(p, selected.work);
        words(p, font, format!("{}% complete / {}", (selected.work * 100.0) as i32, crew_line(selected.builders)), 13.0, PAPER);
    }
    if let Some(crop) = selected.crop {
        progress(p, crop.fill());
        let (stage, color) = crop_stage_line(&crop);
        words(p, font, format!("{stage} / {} of {} crop", crop.remaining, crop.cap), 13.0, color);
        words(p, font, farm_line(&crop), 12.0, MUTED);
        let (hands, color) = hands_line(&crop);
        words(p, font, hands, 12.0, color);
        if crop.tended { words(p, font, "Granary support: faster growth and longer harvest window", 11.0, ACCENT); }
    }
    if !selected.queue.is_empty() {
        separator(p);
        words(p, font, &format!("TRAINING / {} queued", selected.queue.len()), 10.0, MUTED);
        progress(p, selected.train_progress);
        horizontal(p, |p| {
            for (i, &kind) in selected.queue.iter().enumerate() {
                p.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() }).with_children(|p| {
                    portrait(p, assets.unit_icon(kind, selected.faction), 40.0);
                    words(p, font, unit_def(kind).label, 10.0, PAPER);
                    if i == 0 { words(p, font, format!("{}%", (selected.train_progress * 100.0) as i32), 10.0, ACCENT); }
                });
            }
        });
        action(p, font, "Cancel last order", "Refund queued unit", UiAction::CancelTrain, false);
    }
    let roster = roster_for(selected.kind, selected.faction);
    if !roster.is_empty() {
        separator(p);
        words(p, font, "RECRUIT", 10.0, MUTED);
        for kind in roster {
            let u = unit_def(kind);
            let missing = u.requires.filter(|kind| !owned.contains(kind));
            let disabled = !live || missing.is_some() || selected.queue.len() >= QUEUE_CAP || !player.stock.can_afford(&u.cost);
            let detail = if !live { "Finish construction first".into() }
                else if let Some(missing) = missing { format!("Requires {}", building_def(missing).label) }
                else if selected.queue.len() >= QUEUE_CAP { "Training queue full".into() }
                else { price_line(&u.cost, u.train_time) };
            p.spawn(Node { width: Val::Percent(100.0), align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|p| {
                portrait(p, assets.unit_icon(kind, selected.faction), 52.0);
                action(p, font, u.label, &detail, UiAction::TrainAt(kind), disabled);
            });
        }
    }
    separator(p);
    horizontal(p, |p| {
        if selected.wants_work() {
            action(p, font, if selected.crop.is_some() { "Send farmhands" } else { "Send builders" },
                &format!("{} currently assigned", selected.builders), UiAction::SendBuilders, selected.builders >= MAX_BUILDERS);
        }
        if let Some((kind, cost)) = selected.upgrade {
            action(p, font, building_def(kind).label, &price(&cost), UiAction::UpgradeSelected, !player.stock.can_afford(&cost));
        }
        if def.hosts_research && live { action(p, font, "Research", "Improve your forces", ClientAction::Research, false); }
        if def.enables_trade && live { action(p, font, "Trade", "Buy and sell resources", ClientAction::Trade, false); }
        if can_host_garrison(def) {
            action(p, font, "Ungarrison", &format!("{} / {} sheltered / {} approaching", selected.occupants, selected.garrison_cap, selected.approaching), UiAction::Ungarrison, selected.occupants == 0);
        }
        if selected.state == BuildState::Site {
            action(p, font, "Cancel construction", &format!("Refund {}", price(&cancel_refund(&def.cost, saladin_sim::Fx::from_num(selected.work)))), UiAction::CancelSite, false);
        } else if def.buildable {
            action(p, font, "Demolish", &format!("Refund {}", price(&demolish_refund(&def.cost, selected.hp, def.max_hp))), UiAction::DemolishSelected, false);
        }
        action(p, font, "Settlement", "Overview", ClientAction::Overview, false);
    });
    if let Some(rally) = selected.rally {
        words(p, font, format!("Rally point {}, {}", rally.x.to_num::<i32>(), rally.y.to_num::<i32>()), 11.0, MUTED);
    }
    if !def.trains.is_empty() { words(p, font, "Right-click ground to set this building's rally point.", 11.0, MUTED); }
    separator(p);
    for role in role_lines(def, selected) { words(p, font, role, 11.0, MUTED); }
}

fn catalogue(p: &mut ChildSpawnerCommands, font: &UiFont, assets: &UiAssets, player: &Player,
    owned: &HashSet<BuildingKind>, counts: &[i32], tab: usize) {
    p.spawn(Node { width: Val::Percent(100.0), min_height: Val::Px(30.0), flex_shrink: 0.0, align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|p| {
            let title = words(p, font, "Construction", 22.0, PAPER);
            p.commands().entity(title).insert((Node { flex_grow: 1.0, min_width: Val::Px(0.0), ..default() }, TextLayout::no_wrap()));
            button(p, font, "Close", "", ClientAction::Back, false, ButtonKind::Quiet);
        });
    words(p, font, "Choose a structure, then place its footprint in the world.", 12.0, MUTED);
    horizontal(p, |p| {
        for (i, category) in BUILD_CATEGORIES.iter().enumerate() {
            button(p, font, category.label, "", UiAction::Tab(i), false,
                if i == tab { ButtonKind::Selected } else { ButtonKind::Secondary });
        }
    });
    separator(p);
    for row in build_panel_state(tab, owned, counts, &player.stock) {
        let disabled = row.status != BuildStatus::Available;
        p.spawn(Node { width: Val::Percent(100.0), column_gap: Val::Px(14.0), align_items: AlignItems::Center,
            padding: UiRect::vertical(Val::Px(8.0)), border: UiRect::bottom(Val::Px(1.0)), ..default() })
            .insert(BorderColor::all(RULE)).with_children(|p| {
                portrait(p, assets.building_icon(row.kind, player.faction), 88.0);
                p.spawn(Node { flex_grow: 1.0, min_width: Val::Px(0.0), flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(5.0), ..default() }).with_children(|p| {
                    words(p, font, hall_label(row.kind, player.faction), 17.0, PAPER);
                    words(p, font, building_def(row.kind).blurb, 11.0, MUTED);
                    words(p, font, price_line(&row.cost, row.build_time), 12.0, ACCENT);
                    if let Some(note) = &row.note { words(p, font, note, 11.0, WARNING); }
                    let button = action(p, font, "Plan placement", "", UiAction::Build(row.kind), disabled);
                    p.commands().entity(button).insert(ClientAction::ChoosePlan);
                });
            });
    }
    action(p, font, "Demolition mode", "Select structures in the world", UiAction::ToggleDemolish, false);
}

fn planning(p: &mut ChildSpawnerCommands, font: &UiFont, assets: &UiAssets, player: &Player,
    kind: BuildingKind, hint: Option<saladin_sim::PlaceError>) {
    heading(p, font, "Place construction", hall_label(kind, player.faction));
    portrait(p, assets.building_icon(kind, player.faction), 100.0);
    words(p, font, price(&building_def(kind).cost), 15.0, ACCENT);
    let instruction = words(p, font, mode_hint_text(InputMode::Build(kind), hint), 13.0,
        if hint.is_some() { WARNING } else { PAPER });
    p.commands().entity(instruction).insert(PlanLabel::Instruction);
    let preview = words(p, font, "", 13.0, ACCENT);
    p.commands().entity(preview).insert(PlanLabel::Preview);
    words(p, font, if kind == BuildingKind::Wall { "Drag to draw a connected wall. Right-click cancels." }
        else { "R rotates. Shift places another. Right-click cancels." }, 12.0, MUTED);
    horizontal(p, |p| {
        action(p, font, "Choose another", "Construction catalogue", ClientAction::Construction, false);
        action(p, font, "Cancel placement", "Return to selection", ClientAction::Back, false);
    });
}

fn research_view(p: &mut ChildSpawnerCommands, font: &UiFont, player: &Player,
    owned: &HashSet<BuildingKind>, rows: &[ResearchProgressRow]) {
    heading(p, font, "Research", "Improvements apply to current and future forces.");
    action(p, font, "Back", "Building orders", ClientAction::Back, false);
    for row in research_panel_state(player.tech_mask, rows, &player.stock, owned) {
        let detail = match row.status {
            ResearchStatus::Done => "Complete".into(),
            ResearchStatus::InProgress => format!("{}% researched", (row.progress.to_num::<f32>() * 100.0) as i32),
            ResearchStatus::Locked => row.lock_note.unwrap_or_default(),
            _ => price(&row.cost),
        };
        action(p, font, row.label, &detail, UiAction::Research(row.tech as u8), row.status != ResearchStatus::Available);
    }
}

fn trade_view(p: &mut ChildSpawnerCommands, font: &UiFont, player: &Player) {
    heading(p, font, "Market", "Trade from the settlement stockpile.");
    action(p, font, "Back", "Building orders", ClientAction::Back, false);
    for (kind, title) in [(ResourceType::Wood, "Timber"), (ResourceType::Stone, "Stone"), (ResourceType::Food, "Provisions")] {
        separator(p);
        words(p, font, format!("{title} / {} available", player.stock.get(kind)), 16.0, PAPER);
        horizontal(p, |p| {
            action(p, font, &format!("Sell {MARKET_LOT}"), &format!("Receive {} gold", MARKET_LOT / saladin_sim::MARKET_RATE), UiAction::Sell(kind), player.stock.get(kind) < MARKET_LOT);
            let cost = MARKET_LOT * saladin_sim::MARKET_BUY_RATE;
            action(p, font, &format!("Buy {MARKET_LOT}"), &format!("Pay {cost} gold"), UiAction::Buy(kind), player.stock.gold < cost);
        });
    }
}

pub fn handle_client_actions(
    mut clicks: MessageReader<Clicked>, buttons: Query<(&ClientAction, &Disabled)>,
    local: Res<LocalPlayer>, mut center: ResMut<CommandCenter>,
    mut selection: ResMut<Selection>, mut mode: ResMut<InputMode>,
    mut camera: (ResMut<CameraState>, Query<&mut Transform, With<GameCamera>>, Option<Res<HeightField>>),
    units: Query<(&GameId, &Owner, &Pos, &Unit)>, positions: Query<(&GameId, &Pos), Without<Unit>>,
    entries: Query<(&GameId, &EnterTarget)>,
    pending: Query<&GameId, With<saladin_protocol::PendingRoute>>,
) {
    for (action, disabled) in clicked(&mut clicks, &buttons) {
        if disabled.0 { continue; }
        let mut focus: Option<V2> = None;
        match *action {
            ClientAction::Overview => {
                selection.clear(); selection.building = None; center.panel = Panel::Context; *mode = InputMode::Normal;
            }
            ClientAction::Construction => { center.panel = Panel::Construction; *mode = InputMode::Normal; }
            ClientAction::Research => center.panel = Panel::Research,
            ClientAction::Trade => center.panel = Panel::Trade,
            ClientAction::Help => center.panel = Panel::Help,
            ClientAction::Back => { center.panel = Panel::Context; *mode = InputMode::Normal; }
            ClientAction::ChoosePlan => center.panel = Panel::Context,
            ClientAction::Economy(resource) => { center.panel = Panel::Economy(resource); *mode = InputMode::Normal; }
            ClientAction::SelectWorkers(resource, kind) => {
                let assigned = center.census.resources[resource as usize].group(kind);
                let mut workers: Vec<_> = units.iter().filter(|(id, owner, _, unit)| owner.0 == local.0
                    && unit.hp > 0 && unit.garrisoned_in == 0 && assigned.binary_search(&id.0).is_ok())
                    .map(|(id, _, pos, _)| (id.0, pos.pos)).collect();
                workers.sort_by_key(|(id, _)| *id);
                focus = workers.first().map(|(_, pos)| *pos);
                selection.set(workers.into_iter().map(|(id, _)| id)); selection.building = None;
                center.panel = Panel::Context; *mode = InputMode::Normal;
            }
            ClientAction::Focus(id) => {
                selection.clear(); selection.building = Some(id); center.panel = Panel::Context;
                focus = positions.iter().find(|(g, _)| g.0 == id).map(|(_, p)| p.pos);
            }
            ClientAction::SelectIdle => {
                let mut idle: Vec<_> = units.iter().filter(|(g, o, _, u)| o.0 == local.0
                    && idle_worker(u) && !entries.iter().any(|(id, _)| id.0 == g.0)
                    && !pending.iter().any(|id| id.0 == g.0))
                    .map(|(g, _, p, _)| (g.0, p.pos)).collect();
                idle.sort_by_key(|(id, _)| *id);
                focus = idle.first().map(|(_, p)| *p);
                selection.set(idle.into_iter().map(|(id, _)| id)); selection.building = None;
                center.panel = Panel::Context; *mode = InputMode::Normal;
            }
        }
        center.refresh_at = 0.0;
        center.digest.clear();
        if let Some(at) = focus && let Ok(mut transform) = camera.1.single_mut() {
            focus_on(&mut camera.0, &mut transform, at.x.to_num(), at.y.to_num(), camera.2.as_deref());
        }
    }
}

fn button_color(kind: ButtonKind, disabled: bool, touch: Touch) -> Color {
    if matches!(kind, ButtonKind::Quiet) {
        return if disabled { Color::NONE } else { match touch {
            Touch::Hovered => Color::srgba(0.18, 0.34, 0.28, 0.5),
            Touch::Held => Color::srgba(0.18, 0.34, 0.28, 0.8),
            Touch::Resting => Color::NONE,
        }};
    }
    if disabled { return INK; }
    match (kind, touch) {
        (_, Touch::Held) => Color::srgb(0.17, 0.29, 0.25),
        (_, Touch::Hovered) => Color::srgb(0.23, 0.38, 0.33),
        (ButtonKind::Primary | ButtonKind::Selected, _) => Color::srgb(0.18, 0.34, 0.28),
        _ => ACTION,
    }
}

pub fn feedback(mut buttons: Query<(&Hovered, Has<Pressed>, &Disabled, &ButtonKind, &mut BackgroundColor), With<CommandButton>>) {
    for (hovered, held, disabled, kind, mut fill) in &mut buttons {
        fill.set_if_neq(BackgroundColor(button_color(*kind, disabled.0, Touch::of(hovered, held))));
    }
}

fn orders_help(p: &mut ChildSpawnerCommands, font: &UiFont) {
    heading(p, font, "Field orders", "Mouse and keyboard controls");
    button(p, font, "Back to selection", "", ClientAction::Back, false, ButtonKind::Quiet);
    separator(p);
    for (key, action) in crate::input::HOTKEY_HELP {
        words(p, font, format!("{key}   {action}"), 13.0, PAPER);
    }
    separator(p);
    words(p, font, "Ctrl + 1-9 saves a control group. 1-9 recalls it.", 12.0, MUTED);
    words(p, font, "Ctrl + right-click a friendly building orders shelter, including workers carrying goods.", 12.0, MUTED);
}

pub fn scroll(
    wheel: MessageReader<MouseWheel>, windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    panels: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility, &mut ScrollPosition, Ref<ScrollContext>), With<CommandScroll>>,
) {
    super::navigation::scroll_panels::<CommandScroll>(wheel, windows, panels);
}

pub fn placement_feedback(
    mode: Res<InputMode>, hint: Res<PlaceHint>,
    preview: Query<&crate::render::ghost::PlacementPreview>,
    mut labels: Query<(&PlanLabel, &mut Text, &mut TextColor)>,
) {
    let instruction = mode_hint_text(*mode, hint.0);
    let preview = preview.iter().find(|p| *mode == InputMode::Build(p.kind))
        .map_or("", |p| p.text.as_str());
    for (kind, mut text, mut color) in &mut labels {
        let value = match kind { PlanLabel::Instruction => instruction.as_str(), PlanLabel::Preview => preview };
        if text.0 != value { text.0 = value.into(); }
        let tint = if matches!(kind, PlanLabel::Instruction) && hint.0.is_some() { WARNING } else { ACCENT };
        if color.0 != tint { color.0 = tint; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn economy_crews_follow_their_actual_node_field_or_delivery() {
        let mut unit = Unit::new(UnitKind::Peasant, V2::ZERO);
        unit.carry_type = ResourceType::Wood;
        unit.gather_state = GatherState::ToResource;
        let ore = ResourceNode::deposit(ResourceType::Gold, 300);
        assert_eq!(resource_job(&unit, Some(&ore), None), Some((ResourceType::Gold, WorkGroup::Gatherers)));
        unit.gather_state = GatherState::ToStockpile;
        unit.carrying = 7;
        assert_eq!(resource_job(&unit, Some(&ore), None), Some((ResourceType::Wood, WorkGroup::Haulers)));
        let farm = Building::new(BuildingKind::Farm, building_def(BuildingKind::Farm).max_hp, V2::ZERO);
        unit.gather_state = GatherState::Constructing;
        assert_eq!(resource_job(&unit, None, Some(&farm)), Some((ResourceType::Food, WorkGroup::Tenders)));
        let site = Building::site(BuildingKind::Farm, building_def(BuildingKind::Farm).max_hp, V2::ZERO);
        assert_eq!(resource_job(&unit, None, Some(&site)), None);
        unit.garrisoned_in = 90;
        assert_eq!(resource_job(&unit, None, Some(&farm)), None);
        let mut boat = Unit::new(UnitKind::FishingSkiff, V2::ZERO);
        boat.gather_state = GatherState::Harvesting;
        assert_eq!(resource_job(&boat, Some(&ResourceNode::renewable(ResourceType::Food, 0, 200, 2)), None),
            Some((ResourceType::Food, WorkGroup::Boats)));
    }

    #[test]
    fn workers_walking_or_fighting_are_not_advertised_as_idle() {
        let mut unit = Unit::new(UnitKind::Peasant, V2::ZERO);
        assert!(idle_worker(&unit));
        unit.has_target = true;
        assert!(!idle_worker(&unit));
        unit.has_target = false;
        unit.attack_target = 60;
        assert!(!idle_worker(&unit));
        unit.attack_target = 0;
        unit.hp = 0;
        assert!(!idle_worker(&unit));
    }

    #[test]
    fn a_workforce_button_selects_only_living_owned_crews_without_issuing_orders() {
        let mut app = App::new();
        app.add_message::<Clicked>();
        let mut center = CommandCenter::default();
        center.census.resources[ResourceType::Food as usize].gatherers = vec![1, 2, 3, 4];
        app.insert_resource(center).insert_resource(LocalPlayer(1))
            .init_resource::<Selection>().init_resource::<InputMode>()
            .init_resource::<CameraState>().init_resource::<saladin_protocol::CommandQueue>()
            .add_systems(Update, handle_client_actions);
        for (id, owner, hp, aboard) in [(1, 1, 50, 0), (2, 2, 50, 0), (3, 1, 0, 0), (4, 1, 50, 90)] {
            let mut unit = Unit::new(UnitKind::Peasant, V2::ZERO);
            unit.hp = hp; unit.garrisoned_in = aboard;
            app.world_mut().spawn((GameId(id), Owner(owner), Pos { pos: V2::ZERO, facing: saladin_sim::ZERO }, unit));
        }
        let button = app.world_mut().spawn((Disabled(false),
            ClientAction::SelectWorkers(ResourceType::Food, WorkGroup::Gatherers))).id();
        app.world_mut().write_message(Clicked(button));
        app.update();
        assert_eq!(app.world().resource::<Selection>().ids(), &[1]);
        assert_eq!(app.world().resource::<CommandCenter>().panel, Panel::Context);
        assert!(app.world().resource::<saladin_protocol::CommandQueue>().0.is_empty());
    }

    #[test]
    fn command_surfaces_fit_wide_and_native_portrait_viewports() {
        for pixels in [Vec2::new(1920.0, 1080.0), Vec2::new(1500.0, 1650.0)] {
            for scale in [1.0, 1.25, 1.5] {
                let size = pixels / scale;
                let g = geometry(size, scale);
                for rect in [g.deck, g.catalogue] {
                    assert!(rect.min.x >= 0.0 && rect.min.y >= 100.0, "{pixels:?}/{scale}: {g:?}");
                    assert!(rect.max.x <= size.x && rect.max.y <= size.y, "{pixels:?}/{scale}: {g:?}");
                    assert!(rect.width() > 250.0 && rect.height() > 150.0);
                }
                assert!(!g.deck.intersect(g.catalogue).is_empty() == g.replace_deck);
                let map = Rect::from_corners(size - Vec2::splat(268.0 / scale), size);
                assert!(g.deck.intersect(map).is_empty());
                assert!(g.catalogue.intersect(map).is_empty());
            }
        }
    }

    #[test]
    fn catalogue_is_explicit_and_placement_remains_a_client_mode() {
        let mut app = App::new();
        app.add_message::<Clicked>();
        app.init_resource::<CommandCenter>()
            .init_resource::<Selection>()
            .init_resource::<SelectedBuilding>()
            .init_resource::<InputMode>()
            .init_resource::<BuildTab>()
            .init_resource::<FormationPick>()
            .init_resource::<crate::input::MarchQueue>()
            .init_resource::<crate::LocalInput>()
            .init_resource::<CameraState>()
            .insert_resource(LocalPlayer(1))
            .add_systems(Update, (handle_client_actions, super::super::actions::handle_actions).chain());
        app.world_mut().resource_mut::<Selection>().set([10]);
        let button = app.world_mut().spawn((ClientAction::Construction, Disabled(false))).id();
        app.world_mut().write_message(Clicked(button));
        app.update();
        assert_eq!(app.world().resource::<CommandCenter>().panel, Panel::Construction);
        assert_eq!(app.world().resource::<Selection>().ids(), [10]);
        assert!(app.world().resource::<crate::LocalInput>().0.is_empty());
        let button = app.world_mut().spawn((ClientAction::ChoosePlan,
            UiAction::Build(BuildingKind::Farm), Disabled(false))).id();
        app.world_mut().write_message(Clicked(button));
        app.update();
        assert_eq!(app.world().resource::<CommandCenter>().panel, Panel::Context);
        assert_eq!(*app.world().resource::<InputMode>(), InputMode::Build(BuildingKind::Farm));
        assert!(app.world().resource::<crate::LocalInput>().0.is_empty(), "planning must not bypass a world placement click");
        app.world_mut().resource_mut::<SelectedBuilding>().id = Some(42);
        let button = app.world_mut().spawn((UiAction::TrainAt(UnitKind::Peasant), Disabled(false))).id();
        app.world_mut().write_message(Clicked(button));
        app.update();
        assert!(matches!(app.world().resource::<crate::LocalInput>().0.as_slice(),
            [saladin_protocol::PlayerCommand::TrainAt { player_id: 1, building: 42, kind: UnitKind::Peasant }]));
    }

    #[test]
    fn planning_reads_the_live_ghost_details_without_waiting_for_a_census() {
        let mut app = App::new();
        app.insert_resource(InputMode::Build(BuildingKind::Farm))
            .init_resource::<PlaceHint>()
            .add_systems(Update, placement_feedback);
        let label = app.world_mut().spawn((PlanLabel::Preview, Text::new(""), TextColor(ACCENT))).id();
        let ghost = app.world_mut().spawn(crate::render::ghost::PlacementPreview {
            kind: BuildingKind::Farm, text: "Fertility 72% / crop capacity 155".into(),
        }).id();
        app.update();
        assert_eq!(app.world().get::<Text>(label).unwrap().0, "Fertility 72% / crop capacity 155");
        app.world_mut().get_mut::<crate::render::ghost::PlacementPreview>(ghost).unwrap().text =
            "Fertility 84% / crop capacity 174".into();
        app.update();
        assert_eq!(app.world().get::<Text>(label).unwrap().0, "Fertility 84% / crop capacity 174");
        *app.world_mut().resource_mut::<InputMode>() = InputMode::Build(BuildingKind::Harbour);
        app.update();
        assert!(app.world().get::<Text>(label).unwrap().0.is_empty(), "a harbour must not show the previous farm's soil");
    }
}
