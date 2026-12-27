//! What the interface itself remembers: where the player is in it, what he has
//! typed, and how he likes it.

use crate::action::{Barter, Chart, Dial, Drawer, Overlay, Page, PlaybackAsk, ResultsTab, SettingsTab, Trade};
use crate::keys::{Binding, Keymap};
use crate::theme::Dyes;
use bevy::prelude::*;
use saladin_protocol::{Control, Event, MatchSetup, SeatSetup};
use saladin_sim::{Difficulty, Faction, Good, MapSpec, Persona, Rules, Theatre};
use serde::{Deserialize, Serialize};

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Nav {
    pub page: Page,
    /// Where `Settings` returns to.
    pub from: Page,
    pub overlay: Option<Overlay>,
    pub drawer: Option<Drawer>,
    /// The letter that lies open; the others wait under their seals.
    pub letter: Option<crate::action::Letter>,
    /// The build menu is open, and has the letters.
    pub building: bool,
    pub build: Trade,
    pub results: ResultsTab,
    pub chart: Chart,
    pub settings: SettingsTab,
    /// The campaign map lies over the field.
    pub atlas: bool,
    pub chatting: bool,
    /// The binding that waits for its new key.
    pub listening: Option<Binding>,
    pub sell: Good,
    pub buy: Good,
    pub amount: i32,
}

impl Default for Nav {
    fn default() -> Nav {
        Nav {
            page: Page::Title,
            from: Page::Title,
            overlay: None,
            drawer: None,
            letter: None,
            building: false,
            build: Trade::Hearth,
            results: ResultsTab::Story,
            chart: Chart::Cause,
            settings: SettingsTab::Game,
            atlas: false,
            chatting: false,
            listening: None,
            sell: Good::Wood,
            buy: Good::Gold,
            amount: 50,
        }
    }
}

impl Nav {
    pub fn barter(&mut self, b: Barter) {
        match b {
            Barter::Sell(g) => {
                self.sell = g;
                if self.buy == g {
                    self.buy = if g == Good::Gold { Good::Wood } else { Good::Gold };
                }
            }
            Barter::Buy(g) => {
                self.buy = g;
                if self.sell == g {
                    self.sell = if g == Good::Gold { Good::Wood } else { Good::Gold };
                }
            }
            Barter::Amount(n) => self.amount = n,
        }
    }
}

/// The interface's own settings. The client keeps them on disk beside its own.
#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub dyes: Dyes,
    /// Off: things appear and change without moving.
    pub motion: bool,
    pub lessons: bool,
    /// Lessons already seen through, by name.
    pub learned: Vec<String>,
    /// Tips deepen by themselves when the pointer stays.
    pub hold_tips: bool,
    /// The ledger shows every good, not only those that matter now.
    pub all_goods: bool,
    /// Seconds before a tip shows.
    pub tip_delay: f32,
    pub music: f32,
    pub voices: f32,
    pub effects: f32,
    pub keys: Keymap,
}

impl Default for Preferences {
    fn default() -> Preferences {
        Preferences {
            dyes: Dyes::Heraldic,
            motion: true,
            lessons: true,
            learned: Vec::new(),
            hold_tips: true,
            all_goods: false,
            tip_delay: 0.35,
            music: 0.6,
            voices: 0.9,
            effects: 0.8,
            keys: Keymap::default(),
        }
    }
}

impl Preferences {
    pub fn dial(&mut self, dial: Dial) -> Option<&mut f32> {
        Some(match dial {
            Dial::Music => &mut self.music,
            Dial::Voices => &mut self.voices,
            Dial::Effects => &mut self.effects,
            Dial::TipDelay => &mut self.tip_delay,
            _ => return None,
        })
    }
}

/// What has been typed.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Forms {
    pub name: String,
    pub relay: String,
    pub address: String,
    pub code: String,
    pub seed: String,
    pub chat: String,
    pub note: String,
    /// The room and token of a match this player may return to.
    pub absent: Option<(String, u64)>,
}

/// Something laid over the whole interface has the hands: its panels stand as
/// they were, and neither their keys nor their buttons answer.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lent(pub bool);

/// The skirmish being set up. The first seat is the player's.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Drafted(pub MatchSetup);

impl Default for Drafted {
    fn default() -> Drafted {
        Drafted(MatchSetup {
            map: MapSpec { seed: 1187, theatre: Theatre::Outremer, players: 2 },
            rules: Rules::ALL,
            seats: vec![
                SeatSetup {
                    player: 1,
                    name: String::new(),
                    faction: Faction::Ayyubid,
                    team: 0,
                    control: Control::Human,
                },
                lord(2, Faction::Crusader, 1, Persona::Raider, Difficulty::Normal),
            ],
        })
    }
}

/// A seat for a bot, under the name its persona goes by.
pub fn lord(player: u64, faction: Faction, team: u8, persona: Persona, difficulty: Difficulty) -> SeatSetup {
    SeatSetup {
        player,
        name: crate::words::lord_name(faction, persona).into(),
        faction,
        team,
        control: Control::Bot { difficulty, persona },
    }
}

/// Something that happened in the match. The client passes each of a tick's
/// events on, for the chronicle would otherwise be cleared before it is read.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Happened {
    pub tick: u64,
    pub event: Event,
}

/// A recorded match, or one watched as it is played.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Playback {
    /// Recorded, so it can be wound back.
    pub recorded: bool,
    /// Last tick there is.
    pub length: u64,
    pub speed: f32,
    pub paused: bool,
    pub follow: Option<u64>,
}

/// What a watcher asks. The client owns the recording.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum PlaybackRequest {
    Open(String),
    Ask(PlaybackAsk),
}

/// Words for the clipboard, which belongs to the window.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct CopyText(pub String);

/// Coming back to a match: ticks played again, of how many.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatchingUp {
    pub done: u64,
    pub of: u64,
}

/// A saved or recorded match on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Shelf {
    pub path: String,
    pub title: String,
    pub detail: String,
    pub recorded: bool,
    /// This version of the game reads it.
    pub opens: bool,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub kept: Vec<Shelf>,
}

/// The sounds of the interface, by name. The client owns the recordings.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    /// A fingertip on wood.
    Hover,
    /// A wooden latch.
    Press,
    /// A dull knock: it cannot be done.
    Refuse,
    /// A sheet of vellum turned.
    Unroll,
    /// A sheet of vellum laid by.
    Fold,
    /// A seal pressed into wax.
    Seal,
    /// A horn, near: something of yours is attacked.
    Alarm,
    /// One soft bell: something worth knowing.
    Tidings,
    /// Three bells: the City, a Keep or a commander.
    Grave,
    /// Coin counted on a table.
    Coin,
    /// A low drum, once: a call or council waits.
    Summons,
    Won,
    Lost,
}
