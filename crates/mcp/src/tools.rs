//! What a model can call.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::schemars::{self, JsonSchema};
use rmcp::{tool, tool_router};
use saladin_bridge::LocalPlayer;
use saladin_protocol::{Realm, get};
use saladin_sim::{Difficulty, Faction, Persona, Theatre};
use serde::Deserialize;

use crate::orders::{Order, read};
use crate::seat::{Ask, Bot, Desk, Hosting, Pace, Table};
use crate::{brief, guide};

/// Longest a turn may ask for.
const LONGEST: u64 = 120;

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
pub struct Rival {
    /// easy, normal or hard. Normal if left out.
    pub difficulty: Option<String>,
    /// raider, besieger, steward or zealot.
    pub persona: Option<String>,
    /// ayyubid or crusader.
    pub faction: Option<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct Host {
    /// Your name in the match.
    pub name: Option<String>,
    /// ayyubid or crusader.
    pub faction: Option<String>,
    /// Lords played by the game itself. One of normal strength if left out.
    pub rivals: Option<Vec<Rival>>,
    /// Other people or models to wait for before the match starts. They join at `address`.
    pub guests: Option<u8>,
    /// The country: outremer (coast), orontes (river), taurus (mountains) or isles.
    pub country: Option<String>,
    pub seed: Option<u64>,
    /// A relay such as 192.168.1.20:5000 that others can reach. Needed when there are guests.
    pub address: Option<String>,
    /// How many times faster than life the match runs while you wait in a turn. It stands still while you think. 4 if left
    /// out; 0 lets time run on at its own pace.
    pub speed: Option<f32>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct Join {
    /// The host's address, such as 192.168.1.20 or relay.example.com:5000.
    pub address: String,
    /// The six letters of the room, when the address is a public relay.
    pub room: Option<String>,
    pub name: Option<String>,
    pub faction: Option<String>,
    /// 1 to 8. Those of one team are allies.
    pub team: Option<u8>,
    /// As for `host_match`. Left out, time runs on while you think, which is what matches with people need.
    pub speed: Option<f32>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct Turn {
    /// What to do, in order. May be empty.
    #[serde(default)]
    pub orders: Vec<Order>,
    /// Seconds of the match to let pass before you are told what came of it, 1 to 120. Grave news cuts it short.
    pub seconds: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct Page {
    /// start, buildings, companies, economy, war or orders.
    pub topic: Option<String>,
}

#[derive(Clone)]
pub struct Seat(Desk);

fn word<T: Copy + std::fmt::Debug>(what: &str, said: Option<&str>, all: &[T], or: T) -> Result<T, String> {
    said.map_or(Ok(or), |s| read(what, s, all, |t| format!("{t:?}")))
}

fn pace(speed: Option<f32>, or: Pace) -> Pace {
    match speed {
        Some(s) if s <= 0.0 => Pace::Live,
        Some(s) => Pace::Patient(s.min(20.0)),
        None => or,
    }
}

fn called(name: Option<String>) -> String {
    let kept: String = name.unwrap_or_default().chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(20).collect();
    if kept.trim().is_empty() { "Machine".into() } else { kept.trim().into() }
}

fn replay() -> Option<std::path::PathBuf> {
    std::env::var_os("SALADIN_REPLAY").map(Into::into)
}

fn until() -> Option<u64> {
    let minutes: u64 = std::env::var("SALADIN_MINUTES").ok()?.parse().ok()?;
    Some(minutes * 60 * saladin_protocol::TICKS_PER_SECOND)
}

fn hosting(h: &Host) -> Result<Table, String> {
    let faction = word("side", h.faction.as_deref(), Faction::ALL, Faction::Ayyubid)?;
    let other = if faction == Faction::Ayyubid { Faction::Crusader } else { Faction::Ayyubid };
    let guests = usize::from(h.guests.unwrap_or(0));
    if guests > 0 && h.address.is_none() {
        return Err("Guests need an `address` they can reach: a relay started with saladin-server, or a player's own host.".into());
    }
    let rivals = h.rivals.clone().unwrap_or_else(|| if guests > 0 { Vec::new() } else { vec![Rival::default()] });
    let bots = rivals
        .iter()
        .map(|r| {
            Ok(Bot {
                difficulty: word("difficulty", r.difficulty.as_deref(), Difficulty::ALL, Difficulty::Normal)?,
                persona: word("persona", r.persona.as_deref(), Persona::ALL, Persona::Steward)?,
                faction: word("side", r.faction.as_deref(), Faction::ALL, other)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let seats = 1 + guests + bots.len();
    if !(2..=saladin_sim::MAX_PLAYERS).contains(&seats) {
        return Err(format!("A match seats 2 to {}, and this makes {seats}.", saladin_sim::MAX_PLAYERS));
    }
    Ok(Table {
        address: h.address.clone(),
        room: None,
        name: called(h.name.clone()),
        faction,
        team: Some(0),
        pace: pace(h.speed, if guests > 0 { Pace::Live } else { Pace::Patient(4.0) }),
        hosting: Some(Hosting {
            seed: h.seed.unwrap_or(1),
            theatre: word("country", h.country.as_deref(), Theatre::ALL, Theatre::Outremer)?,
            bots,
            seats,
        }),
        replay: replay(),
        until: until(),
    })
}

fn joining(j: Join) -> Result<Table, String> {
    Ok(Table {
        address: Some(j.address),
        room: j.room,
        name: called(j.name),
        faction: word("side", j.faction.as_deref(), Faction::ALL, Faction::Ayyubid)?,
        team: j.team.map(|t| t.clamp(1, saladin_sim::MAX_PLAYERS as u8) - 1),
        pace: pace(j.speed, Pace::Live),
        hosting: None,
        replay: replay(),
        until: until(),
    })
}

#[tool_router(server_handler)]
impl Seat {
    #[tool(description = "Start a match of Saladin, a strategy game of the Crusades, against lords the game plays, or against guests at an address. Read `guide` first if you do not know the game.")]
    async fn host_match(&self, Parameters(host): Parameters<Host>) -> Result<String, String> {
        self.0.ask(Ask::Sit(Box::new(hosting(&host)?))).await
    }

    #[tool(description = "Take a seat in a match that somebody else hosts.")]
    async fn join_match(&self, Parameters(join): Parameters<Join>) -> Result<String, String> {
        self.0.ask(Ask::Sit(Box::new(joining(join)?))).await
    }

    #[tool(description = "Play: give orders, let some seconds of the match pass, and read what became of each order, the news and the state. This is the one tool you call again and again. In a lobby it waits for the start.")]
    async fn turn(&self, Parameters(turn): Parameters<Turn>) -> Result<String, String> {
        let seconds = turn.seconds.unwrap_or(20).clamp(1, LONGEST);
        self.0.ask(Ask::Turn { orders: turn.orders, seconds }).await
    }

    #[tool(description = "Read the state again without letting time pass.")]
    async fn look(&self) -> Result<String, String> {
        self.0.ask(Ask::Read(Box::new(|world| Ok(brief::state(world))))).await
    }

    #[tool(description = "The country drawn in letters, with your companies, those seen of the enemy, and the names of places.")]
    async fn map(&self) -> Result<String, String> {
        self.0.ask(Ask::Read(Box::new(|world| Ok(brief::chart(world))))).await
    }

    #[tool(description = "How the game is played. Pages: start, buildings, companies, economy, war, orders.")]
    async fn guide(&self, Parameters(page): Parameters<Page>) -> Result<String, String> {
        let said = page.topic.unwrap_or_default();
        let own = said.clone();
        let seated = self.0.ask(Ask::Read(Box::new(move |world| {
            let me = world.resource::<LocalPlayer>().id;
            let side = get::<Realm>(world, me).map(|r| r.faction).unwrap_or_default();
            guide::topic(&own, side)
        })));
        match seated.await {
            Ok(text) => Ok(text),
            // Before the match both sides are worth reading about; one will do.
            Err(_) => guide::topic(&said, Faction::Ayyubid),
        }
    }
}

impl Seat {
    pub fn open() -> Seat {
        Seat(Desk::open())
    }

    pub async fn leave(&self) {
        let _ = self.0.ask(Ask::Leave).await;
    }
}
