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
            .add_systems(OnEnter(saladin_bridge::Screen::Menu), begin_presentation)
            .add_systems(Update, reveal_world
                .after(super::actors::ActorSystems::Draw)
                .run_if(|screen: Res<State<saladin_bridge::Screen>>| matches!(screen.get(), saladin_bridge::Screen::Playing | saladin_bridge::Screen::Menu)));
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

/// Whether the world on the screen may be looked at: a match, or the land behind
/// the title.
#[derive(Resource)]
pub struct MatchPresentation {
    pub ready: bool,
    frames: u32,
    /// What has already come, so that each is told of once.
    here: Vec<&'static str>,
}

impl Default for MatchPresentation {
    fn default() -> Self { Self { ready: true, frames: 0, here: Vec::new() } }
}

fn begin_presentation(mut presentation: ResMut<MatchPresentation>, readiness: Res<RenderReadiness>) {
    *presentation = MatchPresentation { ready: false, ..default() };
    readiness.reset();
}

const SHADERS: &str = "shaders";

/// Everything a world is drawn with.
#[derive(bevy::ecs::system::SystemParam)]
struct Art<'w> {
    readiness: Res<'w, RenderReadiness>,
    maps: Option<Res<'w, super::core::world_maps::WorldMaps>>,
    ground: Option<Res<'w, super::ground::layers::GroundArt>>,
    field: Option<Res<'w, crate::terrain::HeightField>>,
    figures: Option<Res<'w, super::actors::models::Models>>,
    structures: Option<Res<'w, super::actors::structures::StructureModels>>,
    sky: Option<Res<'w, super::sky::environment::SkyPainted>>,
}

impl Art<'_> {
    fn parts(&self) -> [(&'static str, bool); 7] {
        let digest = self.field.as_ref().map(|field| field.fields().digest);
        [
            ("land", digest.is_some() || self.maps.is_none()),
            ("maps", self.maps.as_ref().is_none_or(|maps| digest.is_some_and(|digest| maps.ready(digest)))),
            ("ground art", self.ground.as_ref().is_none_or(|art| art.settled)),
            ("figures", self.figures.as_ref().is_none_or(|models| models.settled())),
            ("buildings", self.structures.as_ref().is_none_or(|models| models.settled())),
            ("sky", self.sky.as_ref().is_none_or(|sky| sky.0)),
            (SHADERS, self.readiness.ready()),
        ]
    }
}

fn reveal_world(
    mut presentation: ResMut<MatchPresentation>,
    mut loading: ResMut<saladin_bridge::Loading>,
    local: Res<saladin_bridge::LocalPlayer>,
    realms: Query<&saladin_protocol::GameId, With<saladin_protocol::Realm>>,
    screen: Option<Res<State<saladin_bridge::Screen>>>,
    art: Art,
) {
    if presentation.ready {
        return;
    }
    presentation.frames += 1;
    let begun = presentation.frames > 1;
    let parts = art.parts();
    for (name, here) in parts {
        if !here {
            presentation.here.retain(|n| *n != name);
        } else if begun && !presentation.here.contains(&name) {
            presentation.here.push(name);
            // What has just come has yet to ask for its shaders.
            if name != SHADERS {
                presentation.frames = 1;
                art.readiness.reset();
            }
            debug!("{name} here {:.2} s after the start", BEGAN.elapsed().as_secs_f32());
        }
    }
    let title = screen.is_some_and(|screen| *screen.get() == saladin_bridge::Screen::Menu);
    let seated = title || realms.iter().any(|id| local.id == 0 || id.0 == local.id);
    // The first frames only ask for what is to be drawn.
    if presentation.frames < 6 || !seated || parts.iter().any(|(_, here)| !here) {
        return;
    }
    presentation.ready = true;
    loading.share = 1.0;
    debug!("the world is shown {:.2} s after the start", BEGAN.elapsed().as_secs_f32());
}

/// When the program began.
pub static BEGAN: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);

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
