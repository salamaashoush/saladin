use bevy::asset::AssetEventSystems;
use bevy::prelude::*;
use bevy::shader::{Shader, Source};

const LIBRARY: &str = "embedded://bevy_core_pipeline/tonemapping/tonemapping_shared.wgsl";
const SHADOW_BLEND: &str = "levels.y = ((level - midtone_range.x) * LEVEL_MARGIN_DIV) + 0.5;\n        levels.z = 1.0 - levels.y;";
const CONTINUOUS_SHADOW_BLEND: &str = "levels.y = ((level - midtone_range.x) * LEVEL_MARGIN_DIV) + 0.5;\n        levels.x = 1.0 - levels.y;";

#[derive(Resource)]
struct GradingLibrary(Handle<Shader>);

pub struct ColorGradingPlugin;

impl Plugin for ColorGradingPlugin {
    fn build(&self, app: &mut App) {
        let handle = app.world().resource::<AssetServer>().load(LIBRARY);
        app.insert_resource(GradingLibrary(handle)).add_systems(
            PostUpdate,
            correct_shadow_blend
                .before(AssetEventSystems)
                .run_if(resource_changed::<Assets<Shader>>),
        );
    }
}

fn correct_shadow_blend(library: Res<GradingLibrary>, mut shaders: ResMut<Assets<Shader>>) {
    let Some(shader) = shaders.get(&library.0) else {
        return;
    };
    let Source::Wgsl(source) = &shader.source else {
        panic!("tonemapping library must be WGSL")
    };
    if let Some(source) = corrected_source(source) {
        // Bevy 0.19.1 blends highlights into the shadow/midtone boundary. Keep
        // its asset ID so every material and camera uses the corrected library.
        shaders.get_mut(&library.0).unwrap().source = Source::Wgsl(source.into());
    }
}

fn corrected_source(source: &str) -> Option<String> {
    if source.contains(CONTINUOUS_SHADOW_BLEND) {
        return None;
    }
    assert_eq!(
        source.matches(SHADOW_BLEND).count(),
        1,
        "upstream color grading changed; review the shadow blend correction"
    );
    Some(source.replacen(SHADOW_BLEND, CONTINUOUS_SHADOW_BLEND, 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        asset::AssetPlugin, core_pipeline::tonemapping::TonemappingPlugin, shader::ShaderLoader,
    };

    fn upstream_library() -> (App, Handle<Shader>, String) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Shader>()
            .init_asset_loader::<ShaderLoader>()
            .init_asset::<Image>()
            .add_plugins(TonemappingPlugin);
        let handle = app
            .world()
            .resource::<AssetServer>()
            .load::<Shader>(LIBRARY);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            app.update();
            if let Some(shader) = app.world().resource::<Assets<Shader>>().get(&handle) {
                let Source::Wgsl(source) = &shader.source else {
                    panic!("expected WGSL")
                };
                let source = source.to_string();
                return (app, handle, source);
            }
            assert!(
                std::time::Instant::now() < deadline,
                "embedded grading library did not load"
            );
            std::thread::yield_now();
        }
    }

    #[test]
    fn the_engine_shadow_transition_blends_shadows_into_midtones() {
        let (mut app, handle, original) = upstream_library();
        app.add_plugins(ColorGradingPlugin);
        app.update();
        let shaders = app.world().resource::<Assets<Shader>>();
        let shader = shaders.get(&handle).unwrap();
        let Source::Wgsl(source) = &shader.source else {
            panic!("expected WGSL")
        };
        assert!(source.contains(CONTINUOUS_SHADOW_BLEND));
        assert_eq!(
            source.as_ref(),
            original.replace(SHADOW_BLEND, CONTINUOUS_SHADOW_BLEND)
        );
        assert_eq!(corrected_source(source), None);

        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .get_mut(&handle)
            .unwrap()
            .source = Source::Wgsl(original.into());
        app.update();
        let shaders = app.world().resource::<Assets<Shader>>();
        let Source::Wgsl(source) = &shaders.get(&handle).unwrap().source else {
            panic!("expected WGSL")
        };
        assert!(
            source.contains(CONTINUOUS_SHADOW_BLEND),
            "hot reload must retain continuous grading"
        );
        let mut cursor = app
            .world()
            .resource::<Messages<AssetEvent<Shader>>>()
            .get_cursor_current();
        for _ in 0..3 {
            app.update();
            let events = app.world().resource::<Messages<AssetEvent<Shader>>>();
            assert!(
                cursor.read(events).all(|event| !matches!(event,
                    AssetEvent::Modified { id } if *id == handle.id()
                )),
                "a corrected library must not keep invalidating pipelines"
            );
        }
    }
}
