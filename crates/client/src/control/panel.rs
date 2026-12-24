//! A plain board of facts and buttons, enough to play by until the real
//! interface takes its place. Everything it asks goes through [`Act`].

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use saladin_bridge::{
    Act, BuildHint, FrameSet, InterfaceFocus, Loading, Mode, Notice, Outcome, Plan, Screen, Selection, Shell,
};
use saladin_protocol::{Building, Company, Nerve, Orders, PlayerCommand, Settler, Tick, Treasury, Yard};
use saladin_sim::companies::company_def;
use saladin_sim::structures::structure_def;
use saladin_sim::{BuildingKind, CompanyKind, Goods, Good};

use super::{me, row};
use crate::UiFont;
use crate::dev;

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Lines>()
            .add_systems(Startup, spawn)
            .add_systems(Update, hold_pointer.in_set(FrameSet::Interface))
            .add_systems(Update, (listen, write, stock_buttons).chain().after(FrameSet::Publish));
    }
}

#[derive(Component)]
struct Board;

#[derive(Component)]
struct Drawer;

/// What a button asks for.
#[derive(Component, Clone)]
struct Asks(Act);

/// The last things the player was told.
#[derive(Resource, Default)]
struct Lines(Vec<(String, f32)>);

fn spawn(mut commands: Commands, font: Res<UiFont>) {
    let shade = BackgroundColor(Color::srgba(0.05, 0.05, 0.06, 0.62));
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: Val::Px(10.0),
            top: Val::Px(10.0),
            width: Val::Px(330.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|root| {
            root.spawn((
                Board,
                Text::new(""),
                TextFont { font: font.0.clone().into(), font_size: FontSize::Px(13.0), ..default() },
                TextColor(Color::srgb(0.93, 0.9, 0.82)),
                Node { padding: UiRect::all(Val::Px(8.0)), ..default() },
                shade,
                Pickable::IGNORE,
            ));
            root.spawn((
                Drawer,
                Node { flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(3.0), row_gap: Val::Px(3.0), ..default() },
            ));
        });
}

fn press(press: On<PointerPress>, buttons: Query<&Asks>, mut acts: MessageWriter<Act>) {
    if let Ok(asks) = buttons.get(press.entity) {
        acts.write(asks.0.clone());
    }
}

fn hold_pointer(buttons: Query<&Hovered, With<Asks>>, mut focus: ResMut<InterfaceFocus>) {
    let pointer = buttons.iter().any(|hovered| hovered.0);
    focus.set_if_neq(InterfaceFocus { pointer, typing: false });
}

fn listen(mut notices: MessageReader<Notice>, time: Res<Time<Real>>, mut lines: ResMut<Lines>) {
    for notice in notices.read() {
        let words = match notice {
            Notice::Refused { why, .. } => why.to_string(),
            Notice::Saved => "Saved".into(),
            Notice::Said(words) => words.clone(),
        };
        lines.0.push((words, 4.0));
    }
    if !lines.0.is_empty() {
        lines.0.iter_mut().for_each(|line| line.1 -= time.delta_secs());
        lines.0.retain(|line| line.1 > 0.0);
        let extra = lines.0.len().saturating_sub(4);
        lines.0.drain(..extra);
    }
}

fn goods(goods: &Goods) -> String {
    let some: Vec<String> = Good::ALL
        .iter()
        .filter(|good| goods.get(**good) != 0)
        .map(|good| format!("{} {}", format!("{good:?}").to_lowercase(), goods.get(*good)))
        .collect();
    some.join("  ")
}

fn held(world: &World, selection: &Selection) -> Vec<String> {
    let mut out = Vec::new();
    for id in selection.companies.iter().take(8) {
        let Some(company) = row::<Company>(world, *id) else { continue };
        let men = saladin_protocol::commands::men_of(world, *id).len();
        let nerve = row::<Nerve>(world, *id).map_or(0, |n| n.now.to_num::<i32>());
        let orders = row::<Orders>(world, *id);
        let task = orders.map_or(String::new(), |o| format!("{:?} {:?} +{}", o.now.task, o.now.shape, o.queue.len()));
        out.push(format!("{} {}: {men}/{} men, nerve {nerve}, {task}", company_def(company.kind).label, company.number, company.size));
    }
    if !selection.men.is_empty() {
        out.push(format!("{} men picked out", selection.men.len()));
    }
    if !selection.settlers.is_empty() {
        let idle = selection.settlers.iter().filter(|id| row::<Settler>(world, **id).is_some_and(|s| s.work == 0)).count();
        out.push(format!("{} settlers, {idle} idle", selection.settlers.len()));
    }
    if selection.commander {
        out.push("The commander".into());
    }
    if let Some(building) = selection.building.and_then(|id| Some((id, row::<Building>(world, id)?))) {
        let (id, building) = building;
        let queue = row::<Yard>(world, id).map_or(0, |yard| yard.queue.len());
        out.push(format!("{} ({:?}), {queue} in training", building.def().label, building.state));
    }
    if let Some(id) = selection.other {
        out.push(format!("Row {id}"));
    }
    out
}

fn write(world: &mut World) {
    let text = match world.resource::<State<Screen>>().get() {
        Screen::Menu => "Saladin".to_string(),
        Screen::Lobby => "Waiting in the room".to_string(),
        Screen::Loading => {
            let loading = world.resource::<Loading>();
            format!("{} {:.0}%", loading.doing, loading.share * 100.0)
        }
        Screen::Playing => {
            let selection = world.resource::<Selection>().clone();
            let mut lines = vec![format!("tick {}", world.resource::<Tick>().0)];
            if let Some(stock) = row::<Treasury>(world, me(world)) {
                lines.push(goods(&stock.0));
            }
            lines.extend(held(world, &selection));
            match world.resource::<Mode>() {
                Mode::Select => {}
                Mode::Build(plan) => {
                    let hint = world.resource::<BuildHint>();
                    let fault = hint.fault.map_or(String::new(), |fault| format!(" - {fault}"));
                    let short = if hint.affordable { "" } else { " (not in stock yet)" };
                    lines.push(format!("{} x{}: {}{short}{fault}", structure_def(plan.kind).label, hint.tiles, goods(&hint.cost)));
                }
                mode => lines.push(format!("{mode:?}")),
            }
            if *world.resource::<Outcome>() != Outcome::Undecided {
                lines.push(format!("{:?}", world.resource::<Outcome>()));
            }
            lines.join("\n")
        }
    };
    let told: Vec<String> = world.resource::<Lines>().0.iter().map(|line| line.0.clone()).collect();
    let text = std::iter::once(text).chain(told).collect::<Vec<_>>().join("\n");
    let mut board = world.query_filtered::<&mut Text, With<Board>>();
    if let Ok(mut board) = board.single_mut(world)
        && board.0 != text
    {
        board.0 = text;
    }
}

/// The buttons that make sense now.
fn offers(world: &World) -> Vec<(String, Act)> {
    match world.resource::<State<Screen>>().get() {
        Screen::Menu => vec![
            ("Skirmish".into(), Act::Shell(Shell::Skirmish(dev::from_env()))),
            ("Load".into(), Act::Shell(Shell::Match(saladin_bridge::MatchCommand::Load))),
            ("Quit".into(), Act::Shell(Shell::Quit)),
        ],
        Screen::Lobby | Screen::Loading => vec![("Leave".into(), Act::Shell(Shell::Leave))],
        Screen::Playing => {
            let selection = world.resource::<Selection>();
            if let Some(at) = selection.building.filter(|id| row::<Yard>(world, *id).is_some()) {
                let raises = |kind: &CompanyKind| {
                    let faction = row::<saladin_protocol::Realm>(world, me(world)).map(|r| r.faction);
                    let def = company_def(*kind);
                    let here = row::<Building>(world, at).is_some_and(|b| b.def().raises.contains(kind));
                    here && (def.side.is_none() || def.side == faction)
                };
                return CompanyKind::ALL
                    .iter()
                    .filter(|kind| raises(kind))
                    .map(|kind| {
                        let def = company_def(*kind);
                        let count = def.men;
                        (format!("{} x{count}", def.label), Act::Command(PlayerCommand::Raise { at, kind: *kind, count }))
                    })
                    .collect();
            }
            if selection.is_empty() || !selection.settlers.is_empty() {
                return BuildingKind::ALL
                    .iter()
                    .filter(|kind| **kind != BuildingKind::Keep)
                    .map(|kind| (structure_def(*kind).label.to_string(), Act::Mode(Mode::Build(Plan::of(*kind)))))
                    .collect();
            }
            Vec::new()
        }
    }
}

fn stock_buttons(world: &mut World, mut shown: Local<Option<Vec<String>>>) {
    let offers = offers(world);
    let labels: Vec<String> = offers.iter().map(|offer| offer.0.clone()).collect();
    if shown.as_ref() == Some(&labels) {
        return;
    }
    let mut drawers = world.query_filtered::<Entity, With<Drawer>>();
    let Ok(drawer) = drawers.single(world) else { return };
    *shown = Some(labels);
    let font = world.resource::<UiFont>().0.clone();
    world.entity_mut(drawer).despawn_related::<Children>().with_children(|drawer| {
        for (label, act) in offers {
            drawer
                .spawn((
                    Hovered::default(),
                    Asks(act),
                    Node { padding: UiRect::axes(Val::Px(7.0), Val::Px(4.0)), ..default() },
                    BackgroundColor(Color::srgba(0.17, 0.15, 0.12, 0.85)),
                ))
                .observe(press)
                .with_child((
                    Text::new(label),
                    TextFont { font: font.clone().into(), font_size: FontSize::Px(12.0), ..default() },
                    TextColor(Color::srgb(0.93, 0.9, 0.82)),
                    Pickable::IGNORE,
                ));
        }
    });
}
