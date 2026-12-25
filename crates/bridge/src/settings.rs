use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// What the player chose for this machine. The client keeps it on disk; send
/// `Shell::Settings` to change it.
#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Shown to the other players.
    pub player_name: String,
    /// The relay for rooms over the internet.
    pub relay_addr: String,
    pub edge_scroll: bool,
    pub ui_scale: f32,
    pub master_volume: f32,
    pub temporal_antialiasing: bool,
    /// `None` follows the graphics adapter.
    pub graphics: Option<GraphicsQuality>,
    /// Whether the inspector answers its key and keeps the last seconds.
    pub inspector: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            player_name: String::new(),
            relay_addr: "127.0.0.1:5000".into(),
            edge_scroll: true,
            ui_scale: 1.0,
            master_volume: 1.0,
            temporal_antialiasing: !cfg!(target_arch = "wasm32"),
            graphics: None,
            inspector: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GraphicsQuality {
    Low,
    Medium,
    High,
    Ultra,
}

impl GraphicsQuality {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Ultra => "Ultra",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tier| tier.label().eq_ignore_ascii_case(name))
    }
}
