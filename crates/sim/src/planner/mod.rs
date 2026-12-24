//! The bot's head, as pure functions: the lie of the land, the odds of a fight, a
//! look ahead over a small model of the war, the plan of a town and its walls,
//! how to take a castle, how to lead a battle line, and the words for all of it.
//!
//! Nothing here sees the world. `systems::bot` hands in what one team may know.

pub mod battle;
pub mod breach;
pub mod castle;
pub mod character;
pub mod ground;
pub mod odds;
pub mod town;
pub mod voice;
pub mod war;

pub use character::{Character, Skill, character, skill};
pub use ground::Ground;
