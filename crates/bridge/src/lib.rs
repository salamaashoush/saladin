//! What the game client and its interface say to each other: plain resources and
//! messages, no systems. The client owns input, camera, selection and the match;
//! the interface reads those here, reads the player's own rows from the sim, and
//! asks for things with [`Act`].

pub mod act;
pub mod play;
pub mod settings;
pub mod verbs;

pub use act::{Act, MatchCommand, Shell};
pub use play::*;
pub use settings::{GraphicsQuality, Settings};
pub use verbs::Verb;

use bevy::prelude::*;

/// Registers every shared type, so either side runs in a test without the other.
pub struct BridgePlugin;

impl Plugin for BridgePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<Screen>()
            .init_resource::<Settings>()
            .init_resource::<LocalPlayer>()
            .init_resource::<Selection>()
            .init_resource::<Groups>()
            .init_resource::<Mode>()
            .init_resource::<BuildHint>()
            .init_resource::<Hover>()
            .init_resource::<CameraView>()
            .init_resource::<LandPicture>()
            .init_resource::<Sighted>()
            .init_resource::<Room>()
            .init_resource::<Loading>()
            .init_resource::<Link>()
            .init_resource::<Outcome>()
            .init_resource::<InterfaceFocus>()
            .add_message::<Act>()
            .add_message::<Notice>()
            .add_message::<OrderGiven>();
    }
}
