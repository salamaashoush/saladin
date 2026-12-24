use std::sync::{Arc, atomic::{AtomicU32, Ordering}};

use bevy::prelude::*;
use bevy::render::{Render, RenderApp, RenderSystems, render_resource::PipelineCache};

#[derive(Resource, Clone, Default)]
pub struct RenderReadiness(Arc<AtomicU32>);

impl RenderReadiness {
    pub fn ready(&self) -> bool { self.0.load(Ordering::Acquire) >= 3 }

    pub fn reset(&self) { self.0.store(0, Ordering::Release); }
}

pub struct RenderReadinessPlugin;

impl Plugin for RenderReadinessPlugin {
    fn build(&self, app: &mut App) {
        let readiness = RenderReadiness::default();
        app.insert_resource(readiness.clone())
            .init_resource::<MatchPresentation>()
            .add_systems(OnEnter(crate::GameState::Playing), begin_presentation)
            .add_systems(Update, reveal_world
                .after(super::actors::ActorSystems::Draw)
                .run_if(in_state(crate::GameState::Playing)));
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.insert_resource(readiness)
                .add_systems(Render, publish_readiness.in_set(RenderSystems::Cleanup));
        }
    }
}

fn publish_readiness(cache: Res<PipelineCache>, readiness: Res<RenderReadiness>) {
    if cache.waiting_pipelines().next().is_some() {
        readiness.reset();
    } else {
        let _ = readiness.0.try_update(Ordering::AcqRel, Ordering::Acquire, |n| Some(n.saturating_add(1)));
    }
}

#[derive(Resource)]
pub struct MatchPresentation {
    pub ready: bool,
    frames: u32,
}

impl Default for MatchPresentation {
    fn default() -> Self { Self { ready: true, frames: 0 } }
}

fn begin_presentation(mut presentation: ResMut<MatchPresentation>, readiness: Res<RenderReadiness>) {
    presentation.ready = false;
    presentation.frames = 0;
    readiness.reset();
}

fn reveal_world(
    mut commands: Commands,
    mut presentation: ResMut<MatchPresentation>,
    readiness: Res<RenderReadiness>,
    local: Res<crate::LocalPlayer>,
    players: Query<&saladin_protocol::Player>,
    maps: Option<Res<super::core::world_maps::WorldMaps>>,
    art: Option<Res<super::ground::layers::GroundArt>>,
    world: Res<saladin_protocol::WorldConfig>,
    figures: Option<Res<super::actors::models::Models>>,
    structures: Option<Res<super::actors::structures::StructureModels>>,
    overlay: Query<Entity, With<crate::ui::pause::LoadingRoot>>,
) {
    if presentation.ready { return; }
    presentation.frames += 1;
    if presentation.frames < 6 || !readiness.ready()
        || maps.is_some_and(|maps| !maps.ready(world.seed))
        || art.is_some_and(|art| !art.settled)
        || figures.is_some_and(|models| !models.settled())
        || structures.is_some_and(|models| !models.settled())
        || !players.iter().any(|p| p.player_id == local.0) {
        return;
    }
    presentation.ready = true;
    for entity in &overlay { commands.entity(entity).despawn(); }
}

pub fn presentation_ready(presentation: Res<MatchPresentation>) -> bool { presentation.ready }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_stays_visible_until_the_local_settlement_and_renderer_are_ready() {
        let mut app = App::new();
        app.add_plugins(saladin_protocol::SimPlugin)
            .init_resource::<RenderReadiness>()
            .init_resource::<MatchPresentation>()
            .insert_resource(crate::LocalPlayer(1))
            .add_systems(Startup, begin_presentation)
            .add_systems(Update, reveal_world);
        let overlay = app.world_mut().spawn(crate::ui::pause::LoadingRoot).id();
        app.update();
        app.world().resource::<RenderReadiness>().0.store(3, Ordering::Release);
        for _ in 0..8 { app.update(); }
        assert!(!app.world().resource::<MatchPresentation>().ready);
        assert!(app.world().get_entity(overlay).is_ok());
        app.world_mut().resource_mut::<saladin_protocol::CommandQueue>().0.push(saladin_protocol::PlayerCommand::Join {
            player_id: 1, name: "Salama".into(), faction: saladin_sim::Faction::Ayyubid, match_id: 1,
        });
        saladin_protocol::step(app.world_mut());
        app.world().resource::<RenderReadiness>().reset();
        app.update();
        assert!(!app.world().resource::<MatchPresentation>().ready);
        assert!(app.world().get_entity(overlay).is_ok());
        app.world().resource::<RenderReadiness>().0.store(3, Ordering::Release);
        app.update();
        assert!(app.world().resource::<MatchPresentation>().ready);
        assert!(app.world().get_entity(overlay).is_err());
    }
}
