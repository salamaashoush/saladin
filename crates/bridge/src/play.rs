use bevy::prelude::*;
use saladin_protocol::systems::Known;
use saladin_protocol::{LobbyState, SignalKind, Why};
use saladin_sim::placement::Fault;
use saladin_sim::prospect::Effect;
use saladin_sim::{BuildingKind, Goods, Shape, Tile, V2};

use crate::Verb;

/// Where the program is. A finished match stays in `Playing` with [`Outcome`]
/// set, so the player can look around his battlefield.
#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Screen {
    #[default]
    Menu,
    Lobby,
    Loading,
    Playing,
}

/// Entities that belong to one match and go with it.
#[derive(Component)]
pub struct MatchScoped;

/// Whose realm this window plays. Player zero watches.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalPlayer {
    pub id: u64,
    pub team: u8,
}

/// What the player has in hand. Companies, settlers and lone men may be held
/// together; a building or somebody else's row is held alone.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// Own companies, by id, ascending.
    pub companies: Vec<u64>,
    /// Single men picked out of one of those companies, for `Detach`.
    pub men: Vec<u64>,
    pub settlers: Vec<u64>,
    /// The player's commander, while he stands alone.
    pub commander: bool,
    pub building: Option<u64>,
    /// A deposit, a site, or a row of another player.
    pub other: Option<u64>,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        *self == Selection::default()
    }

    /// Whether anything here follows a movement order.
    pub fn marches(&self) -> bool {
        !self.companies.is_empty() || self.commander
    }

    pub fn holds(&self, id: u64) -> bool {
        self.companies.contains(&id)
            || self.settlers.contains(&id)
            || self.building == Some(id)
            || self.other == Some(id)
    }
}

/// Companies stored under the number keys.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct Groups(pub [Vec<u64>; 10]);

/// What the next press on the ground means.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Select,
    /// A verb waits for its place or its target.
    Target(Verb),
    Build(Plan),
    /// Take down what is pointed at or drawn over.
    Raze,
    /// Set where a building sends what it raises.
    Rally(u64),
    Signal(SignalKind),
}

/// A building on the end of the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub kind: BuildingKind,
    pub facing: u8,
    /// For pieces drawn in lines.
    pub thick: u8,
    pub level: u8,
    /// Towers along a wall, at its bends and between them.
    pub towers: bool,
}

impl Plan {
    pub fn of(kind: BuildingKind) -> Self {
        Self { kind, facing: 0, thick: 1, level: 1, towers: false }
    }
}

/// The plan under the pointer this frame, while [`Mode::Build`] is on.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildHint {
    /// Tiles this press would mark out, and how many of them are refused.
    pub tiles: usize,
    /// The pointer is on a piece the line can be carried on from.
    pub joins: bool,
    pub refused: usize,
    pub cost: Goods,
    /// The stock covers it now. A plan may be laid regardless.
    pub affordable: bool,
    pub fault: Option<Fault>,
    /// Towers the wall would get.
    pub towers: usize,
    /// Set when this would close the wall round the Keep: the gates it then has.
    pub ring: Option<usize>,
    /// What this place would bring with it, good and bad.
    pub effects: Vec<Effect>,
    /// Tiles that already carry such a piece of his own, passed over in peace.
    pub kept: usize,
    /// Where the plan ends, for a label beside it.
    pub at: Option<Tile>,
}

/// The row under the pointer, hidden rows excepted.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Hover {
    pub id: Option<u64>,
    pub ground: Option<V2>,
    /// The company, when `id` is one of its men.
    pub company: Option<u64>,
}

/// Where the camera looks: enough for a minimap frame.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraView {
    pub center: Vec2,
    /// Corners of the visible ground, clockwise from the far left.
    pub ground: [Vec2; 4],
    pub yaw: f32,
    pub view_size: f32,
}

/// An element of the interface that hangs over a place on the ground, by the
/// middle of its foot. The client puts it there, for it knows camera and hills.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Over {
    pub at: Vec2,
    /// It covers nothing within this many tiles.
    pub around: f32,
}

/// The whole land painted from above, north up, one square picture. It hides
/// nothing: cover what this side has not seen.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct LandPicture(pub Option<Handle<Image>>);

/// All this player's side may know of the others, refreshed with sight. Show
/// other players' rows from here and never from the sim.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct Sighted(pub Known);

/// The room as the relay last described it, and what was said in it.
#[derive(Resource, Clone, Debug, Default)]
pub struct Room {
    pub state: LobbyState,
    /// Sender and words, oldest first.
    pub chat: Vec<(u64, String)>,
    /// Addresses friends on the local network can type in, while hosting.
    pub addresses: Vec<String>,
}

/// How far the coming match is laid out, from 0 to 1.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Loading {
    pub share: f32,
    pub doing: &'static str,
}

/// The state of the line to the other players.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct Link {
    pub networked: bool,
    /// Ticks between an order and its effect.
    pub delay: u64,
    /// Seconds the match has stood still waiting for somebody.
    pub waiting: u32,
    pub away: Vec<u64>,
    /// The match cannot go on, and why.
    pub broken: Option<String>,
}

/// How the match ended for this player.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    #[default]
    Undecided,
    Won,
    Lost,
    /// Somebody else's match is over.
    Watched,
}

/// The interface writes this before the client reads the pointer.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InterfaceFocus {
    /// The pointer is over a panel, so presses and the wheel are not the map's.
    pub pointer: bool,
    /// A text field has the keyboard.
    pub typing: bool,
}

/// Something to tell the player.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Notice {
    /// The sim refused an order, or the client knew it would.
    Refused { why: Why, at: Option<V2> },
    Saved,
    /// Plain words, for faults outside the match.
    Said(String),
}

/// The player gave an order. Sent on the click, before the tick arrives, so a
/// portrait can flash with it.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct OrderGiven {
    pub companies: Vec<u64>,
    pub verb: Option<Verb>,
    pub at: Option<V2>,
    pub queued: bool,
    pub shape: Shape,
}

/// The order the client's frame runs in.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameSet {
    /// The interface sets [`InterfaceFocus`] and sends its [`Act`]s.
    Interface,
    /// The client carries out acts, keys and the pointer.
    Control,
    /// The match advances.
    Advance,
    /// Selection, sight and the camera are published for reading.
    Publish,
}
