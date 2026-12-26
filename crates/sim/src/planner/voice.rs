//! What a commander says of his own plans, in plain words. Every line is made
//! from the reason the plan was chosen for; there is no other source.

use super::character::{Character, character};
use crate::enums::{Faction, Persona};
use crate::mind::{Goal, Method, Plan, Reason, Spot, Step, Thought, Turn};
use crate::map::{SiteKind, Tile};
use crate::rng::hash2_u32;

/// Names the voice needs and only the match knows.
pub struct Names<'a> {
    pub player: &'a dyn Fn(u64) -> String,
    /// Side of the map a place lies on, seen from home.
    pub side: &'a dyn Fn(Tile) -> &'static str,
}

pub fn speaker(side: Faction, persona: Persona) -> &'static Character {
    character(side, persona)
}

/// Compass word for the way from one place to another.
pub fn bearing(from: Tile, to: Tile) -> &'static str {
    let (dx, dy) = (to.tx - from.tx, to.ty - from.ty);
    let (ax, ay) = (dx.abs(), dy.abs());
    let ns = if dy < 0 { "north" } else { "south" };
    let we = if dx < 0 { "west" } else { "east" };
    match () {
        () if ax * 5 < ay * 2 => ns,
        () if ay * 5 < ax * 2 => we,
        () => match (dy < 0, dx < 0) {
            (true, true) => "north-west",
            (true, false) => "north-east",
            (false, true) => "south-west",
            (false, false) => "south-east",
        },
    }
}

fn place(spot: Spot, at: Tile, against: u64, n: &Names) -> String {
    let side = (n.side)(at);
    let whose = |thing: &str| if against == 0 { format!("the {thing}") } else { format!("{}'s {thing}", (n.player)(against)) };
    match spot {
        Spot::Site(SiteKind::City) => "the City".into(),
        Spot::Site(SiteKind::Village) => format!("the {side} village"),
        Spot::Site(SiteKind::Well) => format!("the {side} wells"),
        Spot::Site(SiteKind::Khan) => format!("the {side} khan"),
        Spot::Seat => whose("castle"),
        Spot::Camp => whose("camp"),
        Spot::Pass => format!("the {side} pass"),
        Spot::Ford => format!("the {side} ford"),
        Spot::Home => "home".into(),
        Spot::Field => match against {
            0 => format!("the {side} country"),
            _ => format!("{}'s men in the {side}", (n.player)(against)),
        },
    }
}

fn count(n: u8, one: &str, many: &str) -> String {
    let word = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    let n = usize::from(n);
    let number = word.get(n).map_or_else(|| n.to_string(), |w| (*w).to_string());
    format!("{number} {}", if n == 1 { one } else { many })
}

fn companies(n: u8) -> String {
    count(n, "company", "companies")
}

fn upper(s: String) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_ascii_uppercase().to_string() + c.as_str())
}

pub fn why(r: &Reason, against: u64, n: &Names) -> String {
    match *r {
        Reason::Undefended { .. } => "nobody is guarding it".into(),
        Reason::Outnumbered { ours, theirs } if ours < theirs => {
            format!("he has {theirs} companies to our {ours}, but ours are the better men")
        }
        Reason::Outnumbered { ours, theirs } => format!("we are {ours} to his {theirs}"),
        Reason::Stronger { ours, theirs } if ours >= theirs => {
            format!("{} of mine, as they are, would not beat his {theirs}", companies(ours))
        }
        Reason::Stronger { ours, theirs } => format!("he has {theirs} there and I have {ours}"),
        Reason::Divided { near, far } => {
            format!("he has split his army: {} here and {} too far off to help", companies(near), companies(far))
        }
        Reason::Away { secs } => format!("his army is {} away", span(secs)),
        Reason::WeakGate => "the gate is the weakest part of his wall".into(),
        Reason::WeakWall => "his wall is thin on that side".into(),
        Reason::NoWall => "I have seen no wall in our way".into(),
        Reason::TooStrong => "his walls would cost us too many men".into(),
        Reason::Thirsty => "the men need water".into(),
        Reason::Hungry => "the men are hungry".into(),
        Reason::BlindSince { tick, .. } => match tick {
            0 => "nobody has looked there yet".into(),
            _ => "I have heard nothing from there for too long".into(),
        },
        Reason::CameThisWayBefore { .. } if against == 0 => "they came this way before".into(),
        Reason::CameThisWayBefore { .. } => format!("{} came this way before", (n.player)(against)),
        Reason::AllyAsked { player } => format!("{} asked for it", (n.player)(player)),
        Reason::AllyPressed { player } => format!("{} is hard pressed", (n.player)(player)),
        Reason::HomeThreatened { theirs } => format!("{} {} close to home", companies(theirs), if theirs == 1 { "is" } else { "are" }),
        Reason::CauseRunningOut => "our Cause will not last if I wait".into(),
        Reason::CityBleeds => "every day he holds the City costs us".into(),
        Reason::CityOpen => "the war is decided there, and only townsmen hold it".into(),
        Reason::Riches => "it will feed and pay us".into(),
        Reason::SeaHeld => "his ships hold the sea, and I need more of my own first".into(),
        Reason::WaterOnTheWay => "there is water on that road".into(),
        Reason::NarrowGround { width } => format!("the way is only {} wide there", count(width, "man", "men")),
        Reason::Bait => "it looks like bait, with more of them close behind".into(),
        Reason::Weary { lost } => format!("we lost {} and must rest", companies(lost)),
        Reason::CityOurs => "the City is ours, and every day there costs him".into(),
        Reason::Growing => "we grow faster than we could win by fighting now".into(),
        Reason::Better => "something else matters more now".into(),
        Reason::StepFailed { step } => format!("{} did not work", doing(&step)),
    }
}

fn span(secs: u16) -> String {
    match secs {
        0..=50 => "less than a minute".into(),
        51..=90 => "a minute".into(),
        _ => count(((secs + 30) / 60).min(99) as u8, "minute", "minutes"),
    }
}

fn doing(s: &Step) -> &'static str {
    match s {
        Step::Scout { .. } => "scouting it",
        Step::Muster { .. } => "gathering in time",
        Step::Move { .. } => "the march",
        Step::Pitch { .. } => "the camp",
        Step::Feint { .. } => "the feint",
        Step::Turn { .. } => "riding round him",
        Step::Lurk { .. } => "the ambush",
        Step::Breach { .. } => "breaking in",
        Step::Storm { .. } => "the storm",
        Step::Strike { .. } => "the attack",
        Step::Hold { .. } => "holding there",
        Step::Raise { .. } => "raising them",
        Step::Draw { .. } => "the wall",
        Step::Offer { .. } => "asking for his surrender",
        Step::Drink { .. } => "watering the men",
        Step::Withdraw => "getting away",
    }
}

/// What he is after, without the reason.
fn aim(goal: Goal, method: Method, where_: &str) -> String {
    match (goal, method) {
        (Goal::Settle, _) => "I stay and build".into(),
        (Goal::Fortify, _) => "I am strengthening the walls".into(),
        (Goal::Learn, _) => format!("I am sending riders to look at {where_}"),
        (Goal::Claim, _) => format!("I am taking {where_}"),
        (Goal::Raid, _) => format!("I am raiding {where_}"),
        (Goal::Meet, Method::Ambush) => format!("I will lie in wait at {where_}"),
        (Goal::Meet, Method::Flank) => format!("I will hold {where_} in front and ride round behind"),
        (Goal::Meet, Method::Stand) => format!("I will stand at {where_} and let him come"),
        (Goal::Meet, _) => format!("I am going to fight {where_}"),
        (Goal::Besiege, Method::Starve) => format!("I will shut in {where_} and wait"),
        (Goal::Besiege, Method::Escalade) => format!("I will put ladders on {where_}"),
        (Goal::Besiege, Method::Sap) => format!("I will dig under the wall of {where_}"),
        (Goal::Besiege, Method::FeintAndBreach) => format!("I will make a noise at one gate of {where_} and break in elsewhere"),
        (Goal::Besiege, _) => format!("I am marching on {where_}"),
        (Goal::Relieve, _) if where_ == "home" => "I am coming home".into(),
        (Goal::Relieve, _) => format!("I am coming to {where_}"),
        (Goal::Recover, _) => "I am pulling back".into(),
    }
}

/// The present plan in a sentence or two, for allies.
pub fn plan(p: &Plan, n: &Names) -> String {
    let at = place(p.spot, p.place, p.against, n);
    let head = aim(p.goal, p.method, &at);
    format!("{head}: {}.", why(&p.reason, p.against, n))
}

/// One entry of the journal. `who` flavours the opening and nothing else.
pub fn thought(t: &Thought, n: &Names) -> String {
    let at = place(t.spot, t.place, t.against, n);
    let because = why(&t.reason, t.against, n);
    match t.turn {
        Turn::Began => format!("{}: {because}.", aim(t.goal, t.method, &at)),
        Turn::Went => format!("{} next.", upper(because)),
        Turn::Won => match t.goal {
            Goal::Claim => format!("We hold {at}."),
            Goal::Raid => format!("The raid on {at} is done."),
            Goal::Meet => format!("We hold the field in the {}.", (n.side)(t.place)),
            Goal::Besiege => format!("{} has fallen.", upper(at)),
            Goal::Learn => format!("I have seen {at} and know enough."),
            Goal::Relieve => format!("{} is out of danger.", upper(at)),
            Goal::Recover => "The men are rested and whole again.".into(),
            Goal::Settle | Goal::Fortify => "That is built.".into(),
        },
        Turn::Failed => format!("I gave up on {at}: {because}."),
        // What he does instead is said next, with its own reason.
        Turn::Dropped if t.reason == Reason::Better => format!("{} can wait.", upper(at)),
        Turn::Dropped => format!("I changed my mind about {at}: {because}."),
        Turn::Noted => format!("{}.", upper(because)),
    }
}

/// A shout across the field, at most now and then, never told to do harm to
/// what the enemy should not know.
pub fn bark(side: Faction, persona: Persona, turn: Turn, salt: u32) -> &'static str {
    let set: [&str; 3] = match (persona, turn) {
        (Persona::Raider, Turn::Won) => ["Too slow. Again.", "Your roads belong to me.", "Count your wagons."],
        (Persona::Raider, Turn::Failed | Turn::Dropped) => ["Keep it. I will be back.", "Not worth the horses.", "Another road, then."],
        (Persona::Raider, _) => ["Who guards your roads tonight?", "Fast horses, long nights.", "I never knock."],
        (Persona::Besieger, Turn::Won) => ["Every wall has an end.", "Stone by stone.", "As I reckoned."],
        (Persona::Besieger, Turn::Failed | Turn::Dropped) => ["A good wall. I respect that.", "Then we do it slowly.", "I can wait."],
        (Persona::Besieger, _) => ["I have looked at your walls.", "Bring up the timber.", "Time is on my side."],
        (Persona::Steward, Turn::Won) => ["That was needed. No more than that.", "Let it end here.", "See to the wounded, both sides."],
        (Persona::Steward, Turn::Failed | Turn::Dropped) => ["Enough. Bring them home.", "I will not spend men on pride.", "We have fields to tend."],
        (Persona::Steward, _) => ["I would rather trade with you.", "You leave me no choice.", "Think of your people."],
        (Persona::Zealot, Turn::Won) => ["It was written.", "Who stands next?", "Forward, while they run."],
        (Persona::Zealot, Turn::Failed | Turn::Dropped) => ["We will come again, and again.", "I am not finished.", "The day is not over."],
        (Persona::Zealot, _) => ["No walls. No waiting.", "Meet me in the open.", "Pray, then ride."],
    };
    set[(hash2_u32(salt as i32, side as i32, 0x5a1) % 3) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Fx;

    fn names() -> (impl Fn(u64) -> String, impl Fn(Tile) -> &'static str) {
        (|p| format!("Salama {p}"), |t| bearing(Tile::new(50, 50), t))
    }

    fn a_plan(goal: Goal, method: Method, spot: Spot, reason: Reason) -> Plan {
        Plan {
            goal,
            method,
            subject: 7,
            against: 2,
            spot,
            place: Tile::new(90, 48),
            reason,
            doubts: Vec::new(),
            steps: Vec::new(),
            at: 0,
            made: 0,
            since: 0,
            hope: 60,
            worth: Fx::ONE,
        }
    }

    #[test]
    fn a_plan_reads_like_something_a_person_would_say() {
        let (player, side) = names();
        let n = Names { player: &player, side: &side };
        let p = a_plan(Goal::Besiege, Method::Sap, Spot::Seat, Reason::Divided { near: 2, far: 5 });
        assert_eq!(
            plan(&p, &n),
            "I will dig under the wall of Salama 2's castle: he has split his army: two companies here and five companies too far off to help."
        );
        let p = a_plan(Goal::Claim, Method::Direct, Spot::Site(SiteKind::Village), Reason::Undefended { subject: 7, seen: 0 });
        assert_eq!(plan(&p, &n), "I am taking the east village: nobody is guarding it.");
    }

    #[test]
    fn every_line_is_short_plain_ascii() {
        let (player, side) = names();
        let n = Names { player: &player, side: &side };
        let at = Tile::new(1, 1);
        let reasons = [
            Reason::Undefended { subject: 1, seen: 1 }, Reason::Outnumbered { ours: 1, theirs: 2 }, Reason::Stronger { ours: 1, theirs: 9 },
            Reason::Divided { near: 1, far: 2 }, Reason::Away { secs: 130 }, Reason::WeakGate, Reason::WeakWall, Reason::NoWall,
            Reason::TooStrong, Reason::Thirsty, Reason::Hungry, Reason::BlindSince { at, tick: 0 }, Reason::CameThisWayBefore { at },
            Reason::AllyAsked { player: 3 }, Reason::AllyPressed { player: 3 }, Reason::HomeThreatened { theirs: 1 },
            Reason::CauseRunningOut, Reason::CityBleeds, Reason::Riches, Reason::WaterOnTheWay, Reason::NarrowGround { width: 4 },
            Reason::Bait, Reason::Weary { lost: 2 }, Reason::Growing, Reason::Better, Reason::CityOpen, Reason::CityOurs, Reason::StepFailed { step: Step::Withdraw },
        ];
        for &goal in Goal::ALL {
            for &method in Method::ALL {
                for &turn in Turn::ALL {
                    for reason in reasons {
                        let t = Thought { tick: 0, goal, method, reason, turn, spot: Spot::Field, place: at, against: 2, hope: 50 };
                        let line = thought(&t, &n);
                        assert!(line.is_ascii() && line.len() < 180 && line.ends_with('.'), "{line}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_reason_without_a_name_keeps_its_meaning() {
        let (player, side) = names();
        let n = Names { player: &player, side: &side };
        let r = Reason::CameThisWayBefore { at: Tile::new(1, 1) };
        assert_eq!(why(&r, 0, &n), "they came this way before");
        assert_eq!(why(&r, 2, &n), "Salama 2 came this way before");
        let mut p = a_plan(Goal::Relieve, Method::Direct, Spot::Home, Reason::HomeThreatened { theirs: 2 });
        p.against = 0;
        assert_eq!(plan(&p, &n), "I am coming home: two companies are close to home.");
    }

    #[test]
    fn north_is_up_the_map() {
        assert_eq!(bearing(Tile::new(50, 50), Tile::new(50, 5)), "north");
        assert_eq!(bearing(Tile::new(50, 50), Tile::new(90, 90)), "south-east");
    }
}
