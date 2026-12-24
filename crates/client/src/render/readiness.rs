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
            .add_systems(OnEnter(saladin_bridge::Screen::Playing), begin_presentation)
            .add_systems(Update, reveal_world
                .after(super::actors::ActorSystems::Draw)
                .run_if(in_state(saladin_bridge::Screen::Playing)));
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
    mut presentation: ResMut<MatchPresentation>,
    mut loading: ResMut<saladin_bridge::Loading>,
    readiness: Res<RenderReadiness>,
    local: Res<saladin_bridge::LocalPlayer>,
    realms: Query<&saladin_protocol::GameId, With<saladin_protocol::Realm>>,
    maps: Option<Res<super::core::world_maps::WorldMaps>>,
    art: Option<Res<super::ground::layers::GroundArt>>,
    field: Option<Res<crate::terrain::HeightField>>,
    figures: Option<Res<super::actors::models::Models>>,
    structures: Option<Res<super::actors::structures::StructureModels>>,
) {
    if presentation.ready {
        return;
    }
    presentation.frames += 1;
    let mapped = maps.is_none_or(|maps| field.is_some_and(|field| maps.ready(field.fields().digest)));
    let seated = realms.iter().any(|id| local.id == 0 || id.0 == local.id);
    if presentation.frames < 6
        || !readiness.ready()
        || !mapped
        || !seated
        || art.is_some_and(|art| !art.settled)
        || figures.is_some_and(|models| !models.settled())
        || structures.is_some_and(|models| !models.settled())
    {
        return;
    }
    presentation.ready = true;
    loading.share = 1.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_stays_visible_until_the_local_settlement_and_renderer_are_ready() {
        let mut app = App::new();
        app.add_plugins(saladin_protocol::SimPlugin)
            .init_resource::<RenderReadiness>()
            .init_resource::<MatchPresentation>()
            .init_resource::<saladin_bridge::Loading>()
            .insert_resource(saladin_bridge::LocalPlayer { id: 1, team: 0 })
            .add_systems(Startup, begin_presentation)
            .add_systems(Update, reveal_world);
        app.update();
        let ready = |app: &App| app.world().resource::<MatchPresentation>().ready;
        app.world().resource::<RenderReadiness>().0.store(3, Ordering::Release);
        for _ in 0..8 {
            app.update();
        }
        assert!(!ready(&app), "nobody is seated yet");
        let setup = crate::dev::skirmish(3, saladin_sim::Theatre::default(), saladin_sim::Faction::Ayyubid);
        let begin = (0, saladin_protocol::PlayerCommand::Begin(setup));
        app.world_mut().resource_mut::<saladin_protocol::CommandQueue>().0.push(begin);
        saladin_protocol::step(app.world_mut());
        app.world().resource::<RenderReadiness>().reset();
        app.update();
        assert!(!ready(&app));
        app.world().resource::<RenderReadiness>().0.store(3, Ordering::Release);
        app.update();
        assert!(ready(&app));
        assert_eq!(app.world().resource::<saladin_bridge::Loading>().share, 1.0);
    }
}
