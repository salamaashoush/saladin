use crate::enums::u8_enum;
use crate::math::{Fx, V2};
use serde::{Deserialize, Serialize};

pub const ORDER_QUEUE: usize = 8;

u8_enum!(Task {
    /// Stand on the target ground and keep the line.
    Hold = 0,
    March = 1,
    /// March, fight what is met, then resume.
    Advance = 2,
    Attack = 3,
    Patrol = 4,
    Guard = 5,
    /// Go into or onto `subject`: a wall, tower, gate, ship or site.
    Occupy = 6,
    /// Fill the ditch at the target.
    Fill = 7,
    /// Run for the nearest store, out of control for a while.
    Withdraw = 8,
} default Hold);

u8_enum!(Shape { Line = 0, Column = 1, Wedge = 2, Square = 3 } default Line);

u8_enum!(Drill { None = 0, Brace = 1, Charge = 2, Feign = 3 } default None);

/// What a player asks of the companies he names. The same value drives the
/// ghost under the cursor and the simulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    pub task: Task,
    pub at: V2,
    /// What to attack, guard or occupy; zero for ground.
    pub subject: u64,
    /// Compass heading, or `None` to face the way the march goes.
    pub facing: Option<u8>,
    /// Front of the whole line in tiles; zero keeps each company's own width.
    pub width: Fx,
    pub shape: Shape,
}

impl Intent {
    pub fn to(task: Task, at: V2) -> Intent {
        Intent { task, at, subject: 0, facing: None, width: Fx::ZERO, shape: Shape::Line }
    }
}

/// One company's own part of an intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub task: Task,
    pub at: V2,
    pub subject: u64,
    pub facing: u8,
    /// Men abreast.
    pub files: u8,
    pub shape: Shape,
    /// Pace of the slowest company marching along; zero means its own.
    pub pace: Fx,
    pub issued: u64,
}

impl Order {
    pub fn stand(at: V2, facing: u8, tick: u64) -> Order {
        Order {
            task: Task::Hold,
            at,
            subject: 0,
            facing,
            files: 0,
            shape: Shape::Line,
            pace: Fx::ZERO,
            issued: tick,
        }
    }
}
