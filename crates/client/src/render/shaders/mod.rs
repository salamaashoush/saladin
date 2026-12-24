use bevy::prelude::*;
use bevy::shader::load_shader_library;

pub struct ShaderLibraryPlugin;

impl Plugin for ShaderLibraryPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "lib/frame.wesl");
        load_shader_library!(app, "lib/world.wesl");
        load_shader_library!(app, "lib/noise.wesl");
        load_shader_library!(app, "lib/palette.wesl");
        load_shader_library!(app, "lib/blend.wesl");
        load_shader_library!(app, "lib/material.wesl");
    }
}

#[cfg(test)]
mod tests {
    use wesl::syntax::{ModulePath, PathOrigin};
    use wesl::{CompileOptions, resolver::VirtualResolver};

    const LIBRARY: [(&str, &str); 6] = [
        ("frame", include_str!("lib/frame.wesl")),
        ("noise", include_str!("lib/noise.wesl")),
        ("palette", include_str!("lib/palette.wesl")),
        ("world", include_str!("lib/world.wesl")),
        ("blend", include_str!("lib/blend.wesl")),
        ("material", include_str!("lib/material.wesl")),
    ];

    /// The game compiles only what a material reaches, so a mistake in a
    /// function nothing calls yet would wait for its first user.
    #[test]
    fn every_library_function_compiles_even_before_something_uses_it() {
        let path = |name: &str| ModulePath { origin: PathOrigin::Absolute, components: vec![name.to_owned()] };
        let mut resolver = VirtualResolver::new();
        for (name, source) in LIBRARY {
            resolver.add_module(path(name), source.into());
        }
        let constants = ModulePath { origin: PathOrigin::Package("constants".to_owned()), components: Vec::new() };
        resolver.add_module(constants, "const MATERIAL_BIND_GROUP = 3;".into());
        for (name, source) in LIBRARY {
            let options = CompileOptions { strip: false, visibility: false, ..Default::default() };
            let compiled = wesl::compile(&path(name), &options, &resolver)
                .unwrap_or_else(|error| panic!("{name}: {error}"))
                .to_string();
            let module = naga::front::wgsl::parse_str(&compiled)
                .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(&compiled)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(&compiled)));
            let declared = source.lines().filter(|line| line.starts_with("fn ")).count();
            assert!(module.functions.len() >= declared, "{name}: {} of {declared} checked", module.functions.len());
        }
    }
}
