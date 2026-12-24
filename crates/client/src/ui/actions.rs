//! Central HUD action dispatch: every button carries a `UiAction`; one system
//! turns presses into lockstep commands / input-mode changes / state moves.

use super::press::{Clicked, clicked};
use super::widgets::Disabled;
use crate::input::{InputMode, MarchQueue};
use crate::selection::{FormationPick, SelectedBuilding, Selection};
use crate::{LocalInput, LocalPlayer};
use bevy::prelude::*;
use saladin_protocol::{GameId, Owner, PlayerCommand, Pos, Unit};
use saladin_sim::{
    BuildingKind, FormationShape, MAX_BUILDERS, ResourceType, Stance, UnitKind,
};

pub const MARKET_LOT: i32 = 20;

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum UiAction {
    Tab(usize),
    Build(BuildingKind),
    ToggleDemolish,
    GatherAll,
    Sell(ResourceType),
    Buy(ResourceType),
    Research(u8),
    Ungarrison,
    DemolishSelected,
    Stance(Stance),
    /// Queue a unit at the SELECTED hall — "which barracks" is addressed by
    /// GameId, not left to whichever one the sim happens to iterate first.
    TrainAt(UnitKind),
    CancelTrain,
    /// Put hands on the selected structure: found it, finish it or mend it.
    SendBuilders,
    UpgradeSelected,
    CancelSite,
    /// Shape the next group order marches in.
    Formation(FormationShape),
    /// Arm attack-move; the next ground click spends it.
    ArmAttackMove,
    StopSelected,
    ReturnCargo,
}

/// Which build-bar tab is open.
#[derive(Resource, Default)]
pub struct BuildTab(pub usize);

fn crew_for(
    selection: &Selection,
    building: &SelectedBuilding,
    units: &Query<(&GameId, &Owner, &Pos, &Unit)>,
    owner: u64,
    seed: Option<u64>,
    entries: &Query<(&GameId, &saladin_protocol::EnterTarget)>,
    pending: &Query<&GameId, With<saladin_protocol::PendingRoute>>,
) -> Vec<u64> {
    let capacity = (MAX_BUILDERS - building.builders).max(0) as usize;
    let entering: Vec<_> = entries.iter().map(|(id, _)| id.0).chain(pending.iter().map(|id| id.0)).collect();
    crate::input::construction_crew(selection, units, owner, crate::input::CrewRequest {
        position: building.pos, site: building.id, capacity, automatic_limit: capacity, seed, entering: &entering,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn handle_actions(
    mut clicks: MessageReader<Clicked>,
    q: Query<(&UiAction, &Disabled)>,
    local: Res<LocalPlayer>,
    selection: Res<Selection>,
    sel_building: Res<SelectedBuilding>,
    (q_units, q_entries, q_pending): (Query<(&GameId, &Owner, &Pos, &Unit)>, Query<(&GameId, &saladin_protocol::EnterTarget)>, Query<&GameId, With<saladin_protocol::PendingRoute>>),
    mut tab: ResMut<BuildTab>,
    mut mode: ResMut<InputMode>,
    mut input: ResMut<LocalInput>,
    mut shape: ResMut<FormationPick>,
    mut march: ResMut<MarchQueue>,
    world: Option<Res<saladin_protocol::WorldConfig>>,
) {
    let me = local.0;
    for (action, disabled) in clicked(&mut clicks, &q) {
        if disabled.0 {
            continue;
        }
        match *action {
            UiAction::Tab(i) => tab.0 = i,
            UiAction::Build(kind) => {
                *mode = if *mode == InputMode::Build(kind) { InputMode::Normal } else { InputMode::Build(kind) };
            }
            UiAction::ToggleDemolish => {
                *mode = if *mode == InputMode::Demolish { InputMode::Normal } else { InputMode::Demolish };
            }
            UiAction::GatherAll => {
                let hands: Vec<_> = q_units.iter()
                    .filter(|(id, owner, _, u)| owner.0 == me && u.garrisoned_in == 0
                        && u.gather_state == saladin_sim::GatherState::Idle
                        && !u.has_target && u.attack_target == 0 && u.job_site == 0
                        && !q_entries.iter().any(|(entry_id, _)| entry_id.0 == id.0)
                        && !q_pending.iter().any(|pending_id| pending_id.0 == id.0)
                        && saladin_sim::unit_def(u.kind).carry > 0)
                    .map(|(id, ..)| id.0).collect();
                march.cancel_units(&hands);
                input.0.push(PlayerCommand::AutoGather { player_id: me });
            }
            UiAction::Sell(res) => {
                input.0.push(PlayerCommand::MarketTrade { player_id: me, res, amount: MARKET_LOT })
            }
            UiAction::Buy(res) => {
                input.0.push(PlayerCommand::MarketBuy { player_id: me, res, amount: MARKET_LOT })
            }
            UiAction::TrainAt(kind) => {
                if let Some(b) = sel_building.id {
                    input.0.push(PlayerCommand::TrainAt { player_id: me, building: b, kind });
                }
            }
            UiAction::CancelTrain => {
                if let Some(b) = sel_building.id {
                    input.0.push(PlayerCommand::CancelTrain { player_id: me, building: b });
                }
            }
            UiAction::SendBuilders => {
                if let Some(b) = sel_building.id {
                    for unit in crew_for(&selection, &sel_building, &q_units, me, world.as_ref().map(|cfg| cfg.seed), &q_entries, &q_pending) {
                        march.cancel_units(&[unit]);
                        input.0.push(PlayerCommand::Repair { player_id: me, unit, building: b });
                    }
                }
            }
            UiAction::UpgradeSelected => {
                if let Some(b) = sel_building.id {
                    input.0.push(PlayerCommand::UpgradeBuilding { player_id: me, building: b });
                }
            }
            UiAction::CancelSite => {
                if let Some(b) = sel_building.id {
                    input.0.push(PlayerCommand::CancelSite { player_id: me, building: b });
                }
            }
            UiAction::Research(tech) => {
                if let Some(b) = sel_building.id {
                    input.0.push(PlayerCommand::StartResearch { player_id: me, building: b, tech });
                }
            }
            UiAction::Ungarrison => {
                if let Some(b) = sel_building.id {
                    input.0.push(PlayerCommand::Ungarrison { player_id: me, building: b });
                }
            }
            UiAction::DemolishSelected => {
                if let Some(b) = sel_building.id {
                    input.0.push(PlayerCommand::Demolish { player_id: me, building: b });
                }
            }
            UiAction::Stance(stance) => {
                for &unit in selection.iter() {
                    input.0.push(PlayerCommand::SetStance { player_id: me, unit, stance });
                }
            }
            UiAction::Formation(s) => shape.0 = s,
            UiAction::ArmAttackMove => {
                *mode = if *mode == InputMode::AttackMove {
                    InputMode::Normal
                } else {
                    InputMode::AttackMove
                };
            }
            UiAction::StopSelected => {
                if !selection.is_empty() {
                    march.cancel_units(selection.ids());
                    input.0.push(PlayerCommand::Stop {
                        player_id: me,
                        units: selection.ids().to_vec(),
                    });
                }
            }
            UiAction::ReturnCargo => {
                let carriers: Vec<_> = q_units.iter().filter(|(id, owner, _, unit)| selection.contains(&id.0)
                    && owner.0 == me && unit.hp > 0 && unit.garrisoned_in == 0 && unit.carrying > 0)
                    .map(|(id, ..)| id.0).collect();
                march.cancel_units(&carriers);
                input.0.push(PlayerCommand::ReturnCargo { player_id: me, units: carriers });
            }
        }
    }
}

#[cfg(test)]
mod crew_tests {
    use super::*;
    use saladin_sim::{Fx, GatherState, V2};

    fn press(app: &mut App, action: UiAction) {
        let button = app.world_mut().spawn((action, Disabled(false))).id();
        app.world_mut().write_message(Clicked(button));
    }

    #[test]
    fn automatic_crew_assignment_preserves_pending_orders_but_explicit_selection_can_replace_them() {
        for (explicit, route) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut app = App::new();
        app.add_message::<Clicked>();
            let mut selection = Selection::default();
            if explicit { selection.set([10]); }
            app.insert_resource(LocalPlayer(1)).insert_resource(selection)
                .insert_resource(SelectedBuilding { id: Some(90), builders: MAX_BUILDERS - 1, ..default() })
                .init_resource::<BuildTab>().init_resource::<InputMode>().init_resource::<LocalInput>()
                .init_resource::<FormationPick>().init_resource::<MarchQueue>().add_systems(Update, handle_actions);
            for id in [10, 20] {
                let mut entity = app.world_mut().spawn((GameId(id), Owner(1), Pos { pos: V2::ZERO, facing: Fx::ZERO }, Unit::new(UnitKind::Peasant, V2::ZERO)));
                if id == 10 {
                    if route { entity.insert(saladin_protocol::PendingRoute { goal: V2::ZERO, retry_at: 20, attempt: 0 }); }
                    else { entity.insert(saladin_protocol::EnterTarget { host: 100, retry_at: 20, attempt: 0 }); }
                }
            }
            press(&mut app, UiAction::SendBuilders);
            app.update();
            let orders = &app.world().resource::<LocalInput>().0;
            let expected = if explicit { 10 } else { 20 };
            assert!(matches!(&orders[..], [PlayerCommand::Repair { unit, building: 90, .. }] if *unit == expected));
        }
    }

    #[test]
    fn send_builders_recruits_harvesters_without_reassigning_existing_crew() {
        let mut app = App::new();
        app.add_message::<Clicked>();
        app.insert_resource(LocalPlayer(1))
            .init_resource::<Selection>()
            .insert_resource(SelectedBuilding { id: Some(90), builders: MAX_BUILDERS - 2, ..default() })
            .init_resource::<BuildTab>()
            .init_resource::<InputMode>()
            .init_resource::<LocalInput>()
            .init_resource::<FormationPick>()
            .init_resource::<MarchQueue>()
            .add_systems(Update, handle_actions);
        for id in [30, 10, 20] {
            let pos = V2::new(Fx::from_num(3), Fx::ZERO);
            app.world_mut().spawn((GameId(id), Owner(1), Pos { pos, facing: Fx::ZERO },
                Unit { gather_state: GatherState::Harvesting, ..Unit::new(UnitKind::Peasant, pos) }));
        }
        app.world_mut().spawn((GameId(1), Owner(1), Pos { pos: V2::ZERO, facing: Fx::ZERO },
            Unit { job_site: 90, gather_state: GatherState::Constructing, ..Unit::new(UnitKind::Peasant, V2::ZERO) }));
        press(&mut app, UiAction::SendBuilders);
        app.world_mut().resource_mut::<MarchQueue>().0.push_back(crate::input::MarchLeg {
            units: vec![10, 20, 30], target: V2::new(Fx::from_num(20), Fx::ZERO), attack_move: false, issued: 0,
        });
        app.update();
        let commands = &app.world().resource::<LocalInput>().0;
        assert_eq!(commands.len(), 2);
        assert!(matches!(commands[0], PlayerCommand::Repair { player_id: 1, unit: 10, building: 90 }));
        assert!(matches!(commands[1], PlayerCommand::Repair { player_id: 1, unit: 20, building: 90 }));
        assert_eq!(app.world().resource::<MarchQueue>().0.front().unwrap().units, [30],
            "recruited builders retained obsolete waypoints");
    }

    #[test]
    fn gather_all_releases_carriers_routes_but_preserves_soldiers() {
        let mut app = App::new();
        app.add_message::<Clicked>();
        app.insert_resource(LocalPlayer(1)).init_resource::<Selection>()
            .init_resource::<SelectedBuilding>().init_resource::<BuildTab>()
            .init_resource::<InputMode>().init_resource::<LocalInput>()
            .init_resource::<FormationPick>().init_resource::<MarchQueue>()
            .add_systems(Update, handle_actions);
        for (id, kind) in [(10, UnitKind::Peasant), (20, UnitKind::Spearman)] {
            app.world_mut().spawn((GameId(id), Owner(1), Pos { pos: V2::ZERO, facing: Fx::ZERO }, Unit::new(kind, V2::ZERO)));
        }
        app.world_mut().resource_mut::<MarchQueue>().0.push_back(crate::input::MarchLeg {
            units: vec![10, 20], target: V2::new(Fx::from_num(20), Fx::ZERO), attack_move: false, issued: 0,
        });
        press(&mut app, UiAction::GatherAll);
        app.update();
        assert_eq!(app.world().resource::<MarchQueue>().0.front().unwrap().units, [20]);
        assert!(matches!(&app.world().resource::<LocalInput>().0[..], [PlayerCommand::AutoGather { player_id: 1 }]));
    }

}
