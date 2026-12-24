use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;

use saladin_bridge::GraphicsQuality;
use crate::render::sky::light_rig::LightKey;
use crate::render::sky::weather::Sky;

/// Environment switches for screenshots and shader inspection.
#[derive(Resource, Clone, Default)]
pub struct RenderOverrides {
    pub quality: Option<GraphicsQuality>,
    /// Bytes the card pretends to have, to see how the game copes with fewer.
    pub video_memory: Option<u64>,
    /// Holds the light and the sky still.
    pub light: Option<LightKey>,
    pub sky: Option<Sky>,
    pub tonemapping: Option<Tonemapping>,
    /// Paints one baked world map over the frame; see `composite.wesl`.
    pub map_view: u32,
    pub clouds: Option<f32>,
    pub cloud_drift: Option<f32>,
    pub grade: Option<bool>,
    /// Pretends the player sees only the land around the middle of the view.
    pub fog_preview: bool,
    /// Off for scripted runs: their clock freezes while temporal jitter keeps
    /// moving, so only spatial antialiasing repeats.
    pub temporal_antialiasing: Option<bool>,
}

impl RenderOverrides {
    pub fn from_env() -> Self {
        let read = |key: &str| std::env::var(key).ok();
        let number = |key: &str| read(key).and_then(|v| v.parse::<f32>().ok());
        Self {
            quality: read("SALADIN_QUALITY").and_then(|v| GraphicsQuality::parse(&v)),
            video_memory: number("SALADIN_VIDEO_MB").map(|v| v as u64 * super::memory::MB),
            light: read("SALADIN_LIGHT").and_then(|v| LightKey::parse(&v)),
            sky: read("SALADIN_SKY").and_then(|v| Sky::parse(&v)),
            tonemapping: read("SALADIN_TONEMAP").and_then(|v| match v.as_str() {
                "agx" => Some(Tonemapping::AgX),
                "tony" => Some(Tonemapping::TonyMcMapface),
                "none" => Some(Tonemapping::None),
                _ => None,
            }),
            map_view: number("SALADIN_MAP_VIEW").map_or(0, |v| v as u32),
            clouds: number("SALADIN_CLOUDS"),
            cloud_drift: number("SALADIN_CLOUD_DRIFT"),
            grade: number("SALADIN_GRADE").map(|v| v > 0.0),
            fog_preview: read("SALADIN_FOG").is_some(),
            temporal_antialiasing: if read("SALADIN_TAA").is_some() {
                Some(true)
            } else if ["SALADIN_AUTO", "SALADIN_CAPTURE", crate::devctl_client::FIXED_DT_ENV]
                .iter()
                .any(|key| std::env::var_os(key).is_some())
            {
                Some(false)
            } else {
                None
            },
        }
    }
}
