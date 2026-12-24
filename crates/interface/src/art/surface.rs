use crate::theme::{self, Livery};
use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::ui_render::prelude::{UiMaterial, UiMaterialPlugin};

/// A worked surface. Equal surfaces share one material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub base: Color,
    pub second: Color,
    pub accent: Color,
    kind: f32,
    corner: f32,
    size: f32,
    more: [f32; 4],
}

impl Surface {
    fn new(kind: f32, base: Color, livery: &Livery) -> Surface {
        Surface {
            base,
            second: base,
            accent: livery.accent,
            kind,
            corner: livery.corner(),
            size: 9.,
            more: [0.; 4],
        }
    }

    /// Walnut in a brass frame.
    pub fn panel(livery: &Livery) -> Surface {
        let mut s = Surface::new(0., theme::WALNUT_DARK.with_alpha(0.96), livery);
        s.accent = livery.accent_deep;
        s
    }

    /// With a dyed band of strapwork this high along the top.
    pub fn headed(mut self, height: f32) -> Surface {
        self.more[0] = height;
        self.more[1] = 0.2;
        self
    }

    pub fn jewelled(mut self) -> Surface {
        self.more[2] = 1.;
        self.size = 14.;
        self
    }

    pub fn vellum(livery: &Livery) -> Surface {
        let mut s = Surface::new(1., theme::VELLUM, livery);
        s.size = 20.;
        s
    }

    pub fn illuminated(mut self) -> Surface {
        self.more[0] = 1.;
        self
    }

    pub fn button(livery: &Livery) -> Surface {
        let mut s = Surface::new(2., theme::WALNUT_LIGHT, livery);
        s.size = 6.;
        s
    }

    /// A button whose rim shows only under the hand.
    pub fn quiet(livery: &Livery) -> Surface {
        let mut s = Surface::button(livery);
        s.base = theme::WALNUT;
        s.more[3] = 1.;
        s
    }

    pub fn chosen(mut self, on: bool) -> Surface {
        self.more[2] = f32::from(u8::from(on));
        self
    }

    pub fn dyed(mut self, dye: Color) -> Surface {
        self.accent = dye;
        self
    }

    /// The same button when there is nothing to press.
    pub fn idle(mut self) -> Surface {
        if self.kind == 2. {
            self.base = theme::WALNUT.with_alpha(0.5);
            self.more = [0., 0., 0., 1.];
        }
        self
    }

    /// The same button under the hand, or pressed.
    pub fn touched(mut self, hover: bool, press: bool) -> Surface {
        if self.kind == 2. {
            self.more[0] = f32::from(u8::from(hover));
            self.more[1] = f32::from(u8::from(press));
        }
        if self.kind == 4. && hover {
            self.more[1] = 1.;
        }
        self
    }

    /// Sunk into the wood: a trough for a bar, a field to write in.
    pub fn well(livery: &Livery) -> Surface {
        let mut s = Surface::new(8., Color::srgba(0.02, 0.014, 0.01, 0.72), livery);
        s.accent = theme::BRASS.with_alpha(0.28);
        s.size = 3.;
        s.corner = 0.;
        s
    }

    pub fn band(livery: &Livery, pitch: f32, ink: Color, gilt: bool) -> Surface {
        let mut s = Surface::new(3., ink, livery);
        s.size = pitch;
        s.more = [1.1, 0.12, f32::from(u8::from(gilt)), 0.];
        s
    }

    /// A seat's shield: its dye, its mark, and the shape its people carry.
    pub fn shield(livery: &Livery, dye: Color, mark: u8) -> Surface {
        let mut s = Surface::new(4., theme::field_of(dye), livery);
        s.second = theme::field_of(dye).darker(0.10);
        s.more[0] = f32::from(mark % 8);
        s
    }

    pub fn lit(mut self, on: bool) -> Surface {
        self.more[1] = f32::from(u8::from(on));
        self
    }

    pub fn dimmed(mut self, on: bool) -> Surface {
        self.more[2] = if on { 0.8 } else { 0. };
        self
    }

    /// Part of a ring, clockwise from the top, in sixtieths so that rings are
    /// shared.
    pub fn ring(part: f32, width: f32, lit: Color) -> Surface {
        let mut s = Surface::new(5., lit, &Livery::default());
        s.second = theme::INK.with_alpha(0.55);
        s.more = [(part.clamp(0., 1.) * 60.).round() / 60., width, 0., 0.];
        s
    }

    pub fn medallion(livery: &Livery, dye: Color) -> Surface {
        Surface::new(6., theme::field_of(dye), livery)
    }

    /// Darkness from the left as far as `to`, for words over a picture.
    pub fn dusk(from: f32, to: f32, alpha: f32) -> Surface {
        let mut s = Surface::new(7., theme::NIGHT.with_alpha(alpha), &Livery::default());
        s.more = [from, to, 0.5, 0.];
        s
    }

    /// Dust that drifts in what light is left.
    pub fn dusty(mut self, on: bool) -> Surface {
        self.more[3] = f32::from(u8::from(on));
        self
    }

    /// A wheel of strapwork that turns by itself, or stands.
    pub fn rosette(moves: bool, strength: f32) -> Surface {
        let mut s = Surface::new(9., theme::BRASS, &Livery::default());
        s.more = [f32::from(u8::from(moves)), strength, 0., 0.];
        s
    }

    fn key(&self) -> [u32; 20] {
        let mut out = [0; 20];
        let colours = [self.base, self.second, self.accent].map(|c| c.to_linear().to_f32_array());
        let tail = [self.kind, self.corner, self.size, 0.].into_iter().chain(self.more);
        for (slot, v) in out.iter_mut().zip(colours.into_iter().flatten().chain(tail)) {
            *slot = v.to_bits();
        }
        out
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct SurfaceMaterial {
    #[uniform(0)]
    base: LinearRgba,
    #[uniform(0)]
    second: LinearRgba,
    #[uniform(0)]
    accent: LinearRgba,
    #[uniform(0)]
    form: Vec4,
    #[uniform(0)]
    more: Vec4,
}

impl UiMaterial for SurfaceMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("surface.wesl")).with_source("embedded"),
        )
    }
}

/// One material for each surface in use.
#[derive(Resource)]
pub struct Surfaces {
    made: HashMap<[u32; 20], Handle<SurfaceMaterial>>,
    /// Physical pixels per unit of the design.
    scale: f32,
}

impl Default for Surfaces {
    fn default() -> Surfaces {
        Surfaces { made: HashMap::default(), scale: 1. }
    }
}

/// Past this many, those nothing draws any more are dropped.
const KEEP: usize = 512;

impl Surfaces {
    pub fn get(&mut self, surface: &Surface, materials: &mut Assets<SurfaceMaterial>) -> Handle<SurfaceMaterial> {
        if self.made.len() > KEEP {
            self.made.clear();
        }
        let scale = self.scale;
        self.made
            .entry(surface.key())
            .or_insert_with(|| {
                materials.add(SurfaceMaterial {
                    base: surface.base.to_linear(),
                    second: surface.second.to_linear(),
                    accent: surface.accent.to_linear(),
                    form: Vec4::new(surface.kind, surface.corner, surface.size, scale),
                    more: Vec4::from_array(surface.more),
                })
            })
            .clone()
    }

    pub fn len(&self) -> usize {
        self.made.len()
    }

    pub fn is_empty(&self) -> bool {
        self.made.is_empty()
    }

    pub fn rescale(&mut self, scale: f32, materials: &mut Assets<SurfaceMaterial>) {
        if self.scale == scale {
            return;
        }
        self.scale = scale;
        let ids: Vec<_> = materials.ids().collect();
        for id in ids {
            if let Some(mut m) = materials.get_mut(id) {
                m.form.w = scale;
            }
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    embedded_asset!(app, "surface.wesl");
    app.add_plugins(UiMaterialPlugin::<SurfaceMaterial>::default()).init_resource::<Surfaces>();
}
