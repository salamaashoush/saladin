//! Fonts, icons and worked surfaces.

mod icon;
mod mips;
pub mod surface;

pub use icon::Icon;
pub use surface::{Surface, SurfaceMaterial, Surfaces};

use crate::theme::Type;
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::text::{FontFeatureTag, FontFeatures};
use saladin_sim::{BuildingKind, Faction};

#[derive(Resource)]
pub struct Art {
    ui: Handle<Font>,
    ui_bold: Handle<Font>,
    small_caps: Handle<Font>,
    title: Handle<Font>,
    voice: Handle<Font>,
    pub icons: Handle<Image>,
    buildings: HashMap<(BuildingKind, Faction), Handle<Image>>,
}

impl Art {
    pub fn font(&self, kind: Type, px: f32) -> TextFont {
        let (font, figures) = match kind {
            Type::Small | Type::Body => (&self.ui, true),
            Type::Strong | Type::Figure | Type::FigureLarge => (&self.ui_bold, true),
            Type::Heading | Type::Title => (&self.small_caps, true),
            Type::Display => (&self.title, false),
            Type::Voice => (&self.voice, true),
        };
        let mut out = TextFont::from(font.clone()).with_font_size(px);
        if figures {
            // Lining figures of one width: a number that ticks must not dance.
            out.font_features =
                FontFeatures::from([FontFeatureTag::LINING_FIGURES, FontFeatureTag::TABULAR_FIGURES]);
        }
        out
    }

    pub fn icon_rect(icon: Icon) -> Rect {
        let i = icon as u32;
        let at = UVec2::new(i % icon::COLUMNS, i / icon::COLUMNS) * icon::CELL;
        Rect::from_corners(at.as_vec2(), (at + UVec2::splat(icon::CELL)).as_vec2())
    }

    pub fn building(&self, kind: BuildingKind, faction: Faction) -> Option<Handle<Image>> {
        self.buildings.get(&(kind, faction)).cloned()
    }
}

/// The render of a building, for the kinds that have one.
fn render_of(kind: BuildingKind) -> Option<&'static str> {
    Some(match kind {
        BuildingKind::Keep => "keep",
        BuildingKind::House => "house",
        BuildingKind::Store => "storehouse",
        BuildingKind::Market => "market",
        BuildingKind::Shrine => "mosque",
        BuildingKind::Farm => "farm",
        BuildingKind::Mill => "mill",
        BuildingKind::Bakery => "bakery",
        BuildingKind::Fishery => "fishing_hut",
        BuildingKind::Smithy => "blacksmith",
        BuildingKind::PitchWorks => "pitch_works",
        BuildingKind::Barracks => "barracks",
        BuildingKind::Stable => "stable",
        BuildingKind::Workshop => "siege_workshop",
        BuildingKind::Harbour => "harbour",
        BuildingKind::Camp => "camp",
        BuildingKind::Palisade => "palisade",
        BuildingKind::Wall => "wall",
        BuildingKind::Stair => "stair_low",
        BuildingKind::Tower => "tower",
        BuildingKind::GreatTower => "great_tower",
        BuildingKind::Gatehouse => "gatehouse",
        BuildingKind::Stakes => "stakes",
        BuildingKind::Road | BuildingKind::Ditch | BuildingKind::PitchTrench => return None,
    })
}

/// Smooth when shrunk: the interface draws the same picture from 20 to 200
/// pixels wide.
fn smooth() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor::linear())
}

fn load(mut commands: Commands, mut fonts: ResMut<Assets<Font>>, mut images: ResMut<Assets<Image>>, server: Res<AssetServer>) {
    let mut font = |bytes: &[u8]| fonts.add(Font::from_bytes(bytes.to_vec()));
    let mut sheet = Image::from_buffer(
        include_bytes!("../../assets/icons/sheet.png"),
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        smooth(),
        RenderAssetUsages::default(),
    )
    .expect("the icon sheet is part of the program");
    mips::add_mips(&mut sheet);
    let mut buildings = HashMap::default();
    for &kind in BuildingKind::ALL {
        let Some(name) = render_of(kind) else { continue };
        for (faction, side) in [(Faction::Ayyubid, "ayyubid"), (Faction::Crusader, "crusader")] {
            buildings.insert((kind, faction), server.load(format!("models_v2/buildings/{name}_{side}.png")));
        }
    }
    commands.insert_resource(Art {
        ui: font(include_bytes!("../../assets/fonts/AlegreyaSans-Medium.ttf")),
        ui_bold: font(include_bytes!("../../assets/fonts/AlegreyaSans-Bold.ttf")),
        small_caps: font(include_bytes!("../../assets/fonts/AlegreyaSC-Bold.ttf")),
        title: font(include_bytes!("../../assets/fonts/AlmendraSC-Regular.ttf")),
        voice: font(include_bytes!("../../assets/fonts/Alegreya-Italic.ttf")),
        icons: images.add(sheet),
        buildings,
    });
}

/// Building renders arrive from disk without smaller copies of themselves.
fn finish_renders(art: Res<Art>, mut arrived: MessageReader<AssetEvent<Image>>, mut images: ResMut<Assets<Image>>) {
    for event in arrived.read() {
        let AssetEvent::Added { id } = event else { continue };
        if art.buildings.values().any(|h| h.id() == *id)
            && let Some(mut image) = images.get_mut(*id)
        {
            image.sampler = smooth();
            mips::add_mips(&mut image);
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.add_plugins(surface::plugin)
        .add_systems(PreStartup, load)
        .add_systems(Update, finish_renders);
}
