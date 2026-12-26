//! What a press on any part of the interface means. Much of it is the
//! interface's own business; the rest leaves as an `Act`.

use crate::keys::Binding;
use crate::theme::Dyes;
use bevy::prelude::*;
use saladin_bridge::act::Pick;
use saladin_bridge::{GraphicsQuality, Mode, Selection, Verb};
use saladin_protocol::PlayerCommand;
use saladin_sim::{Difficulty, Faction, Persona, Theatre, V2};

/// What somebody waits to hear from the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Letter {
    Council(saladin_sim::Moment),
    Help,
    /// Terms for the garrison of a place.
    Terms(u64),
}

#[derive(Message, Clone, Debug, PartialEq)]
pub enum UiAction {
    // To the match
    Command(PlayerCommand),
    /// Several orders that belong to one press.
    Commands(Vec<PlayerCommand>),
    Verb(Verb),
    Mode(Mode),
    Select { what: Selection, add: bool },
    Pick(Pick),
    Look(V2),
    LookAt(u64),
    Pause(bool),
    Save,
    Load,

    // Around the interface
    Page(Page),
    Back,
    Raise(Overlay),
    Lower,
    Drawer(Drawer),
    ShutDrawer,
    /// Open a letter that waits, or fold up the one that lies open.
    Letter(Option<Letter>),
    BuildTab(Trade),
    ShowBuild(bool),
    ResultsTab(ResultsTab),
    SettingsTab(SettingsTab),
    Chart(Chart),
    Atlas,
    Dismiss(u64),
    /// Skip the lesson on screen, or all of them.
    SkipLesson,
    EndLessons,
    Chat,
    SendChat,
    Barter(Barter),

    // Before a match
    Draft(Draft),
    BeginSkirmish,
    HostHere,
    HostRoom,
    JoinCode,
    JoinAddress,
    WatchCode,
    Rejoin,
    Seat { faction: Faction, team: u8 },
    Ready(bool),
    AddBot { difficulty: Difficulty, persona: Persona, faction: Faction, team: u8 },
    RemoveBot(u64),
    RollRoom(Theatre),
    RoomMap { seed: u64, theatre: Theatre },
    StartRoom,
    CopyCode(String),

    // While watching
    /// A saved or recorded match, by its path.
    Open(String),
    Playback(PlaybackAsk),

    Bench(Bench),

    Set(Setting),
    /// Hear one of the sounds.
    Hear(crate::state::Cue),
    Listen(Binding),
    ResetKeys,
    Leave,
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    Title,
    Skirmish,
    Friends,
    Replays,
    Settings,
}

/// What lies over the match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Overlay {
    Menu,
    Settings,
    Results,
    ConfirmLeave,
}

/// One panel at a time opens beside the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawer {
    Town,
    Allies,
    Chronicle,
    Council,
    Help,
}

/// The build menu by purpose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Trade {
    #[default]
    Hearth,
    Food,
    Industry,
    War,
    Castle,
}

impl Trade {
    pub const ALL: [Trade; 5] = [Trade::Hearth, Trade::Food, Trade::Industry, Trade::War, Trade::Castle];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ResultsTab {
    #[default]
    Story,
    Graphs,
    Minds,
    Companies,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Chart {
    #[default]
    Cause,
    Strength,
    People,
    Food,
    Gold,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    #[default]
    Game,
    Keys,
    Picture,
    Sound,
    Reading,
}

/// The merchants' counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Barter {
    Sell(saladin_sim::Good),
    Buy(saladin_sim::Good),
    Amount(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draft {
    Theatre(Theatre),
    Seed(u64),
    Roll,
    Faction(usize, Faction),
    Team(usize, u8),
    Difficulty(usize, Difficulty),
    Persona(usize, Persona),
    AddLord,
    DropLord(usize),
}

/// What a watcher asks of a recorded or live match.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlaybackAsk {
    Pause(bool),
    /// Times the pace of play.
    Speed(f32),
    Seek(u64),
    /// See with this player's eyes, or everybody's.
    Follow(Option<u64>),
}

/// What is asked at the inspector's bench. The client owns the bench.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bench {
    Close,
    /// To the other side of the screen.
    Swap,
    /// Everything of the bench out of the way, to reach what is under it.
    Aside,
    /// Draw freely, or in boxes.
    Pen(bool),
    /// Take the last mark back.
    Undo,
    /// Pick this one of all that lies under the pointer.
    Pick(usize),
    /// Tell about this one of the things picked, or let it go.
    Tell(usize),
    Drop(usize),
    Fold(String),
    Copy,
    Wish(usize),
    Record,
    Send,
    /// Read what became of this report, or put it away.
    Report(String),
    PutAway(String),
}

/// Values set along a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dial {
    Master,
    Music,
    Voices,
    Effects,
    Scale,
    TipDelay,
    Seek,
    Share(usize),
}

/// Fields that are written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Name,
    Relay,
    Address,
    Code,
    Seed,
    Chat,
    /// What is wrong, in as many lines as it takes.
    Note,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    EdgeScroll(bool),
    Quality(Option<GraphicsQuality>),
    Smoothing(bool),
    Dyes(Dyes),
    Motion(bool),
    Lessons(bool),
    HoldTips(bool),
    /// Every good in the ledger, not only those that matter now.
    AllGoods(bool),
    Dial(Dial, f32),
    /// Take the name, or the relay's address, as typed.
    Name,
    Relay,
}
