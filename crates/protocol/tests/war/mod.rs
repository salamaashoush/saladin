//! A drawn country and the few things a test of a campaign does to it.

use bevy_app::App;
use bevy_ecs::prelude::*;
use saladin_protocol::Event;
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

pub struct Country {
    rows: Vec<Vec<char>>,
}

impl Country {
    /// A square of one kind of ground.
    pub fn of(ground: char, side: usize) -> Country {
        Country { rows: vec![vec![ground; side]; side] }
    }

    pub fn put(mut self, marks: &[(char, usize, usize)]) -> Country {
        for &(c, x, y) in marks {
            self.rows[y][x] = c;
        }
        self
    }

    pub fn fill(mut self, c: char, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>) -> Country {
        for y in ys {
            self.rows[y][xs.clone()].fill(c);
        }
        self
    }

    pub fn map(&self) -> Arc<GameMap> {
        let art: Vec<String> = self.rows.iter().map(|r| r.iter().collect()).collect();
        Arc::new(GameMap::from_ascii(&art.join("\n")))
    }
}

pub fn seat(player: u64, team: u8, faction: Faction) -> SeatSetup {
    SeatSetup { player, name: format!("Salama {player}"), faction, team, control: Control::Human }
}

/// Odd players are Crusaders, even ones Ayyubids.
pub fn setup(map: &GameMap, teams: &[u8]) -> MatchSetup {
    let side = |p: usize| if p.is_multiple_of(2) { Faction::Crusader } else { Faction::Ayyubid };
    let seats = teams.iter().enumerate().map(|(i, &t)| seat(i as u64 + 1, t, side(i))).collect();
    MatchSetup { map: map.spec(), rules: Rules::ALL, seats }
}

pub fn begin(map: Arc<GameMap>, teams: &[u8]) -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    let setup = setup(&map, teams);
    app.insert_resource(Map(map));
    order(&mut app, 0, PlayerCommand::Begin(setup));
    tick(&mut app, 1);
    assert_eq!(app.world().resource::<Match>().phase, Phase::Running);
    empty_towns(&mut app);
    app
}

/// Send the townspeople away, so that only the war moves a treasury.
fn empty_towns(app: &mut App) {
    let w = app.world_mut();
    let people: Vec<Entity> = w.query_filtered::<Entity, With<Settler>>().iter(w).collect();
    people.into_iter().for_each(|e| w.despawn(e).then_some(()).unwrap());
    for mut p in w.query::<&mut Policy>().iter_mut(w) {
        (p.ration, p.tax) = (Ration::None, Tax::None);
    }
}

pub fn order(app: &mut App, player: u64, c: PlayerCommand) {
    app.world_mut().resource_mut::<CommandQueue>().0.push((player, c));
}

/// Play on, asking every invariant, and hand back all that happened.
pub fn tick(app: &mut App, n: u64) -> Vec<Event> {
    let mut seen = Vec::new();
    for _ in 0..n {
        step(app.world_mut());
        seen.extend(app.world().resource::<Chronicle>().0.iter().copied());
        let broken = invariants::check(app.world());
        assert!(broken.is_empty(), "tick {}: {broken:?}", now(app));
    }
    seen
}

pub fn secs(app: &mut App, n: u64) -> Vec<Event> {
    tick(app, n * TICKS_PER_SECOND)
}

pub fn now(app: &App) -> u64 {
    app.world().resource::<Tick>().0
}

pub fn at(x: i32, y: i32) -> V2 {
    Tile::new(x, y).centre()
}

/// Full companies of a kind, standing at a place.
pub fn host(app: &mut App, player: u64, kind: CompanyKind, n: usize, x: i32, y: i32) -> Vec<u64> {
    let men = usize::from(company_def(kind).men);
    (0..n).map(|_| setup::raise_company(app.world_mut(), player, kind, men, at(x, y), 0)).collect()
}

pub fn build(app: &mut App, player: u64, kind: BuildingKind, x: i32, y: i32) -> u64 {
    setup::raise_piece(app.world_mut(), player, kind, Tile::new(x, y), 0, 1)
}

pub fn site(app: &mut App, kind: SiteKind, nth: usize) -> u64 {
    let w = app.world_mut();
    let mut q = w.query::<(&GameId, &Site)>();
    let mut ids: Vec<u64> = q.iter(w).filter(|(_, s)| s.kind == kind).map(|(id, _)| id.0).collect();
    ids.sort_unstable();
    ids[nth]
}

/// Hand a place over without a fight, settled from the next second.
pub fn cede(app: &mut App, site: u64, to: u64) {
    let e = entity(app.world(), site).unwrap();
    let from = now(app).next_multiple_of(TICKS_PER_SECOND);
    get_mut::<Site>(app.world_mut(), site).unwrap().settled_at = from;
    app.world_mut().entity_mut(e).insert(Owner(to));
}

pub fn stock(app: &App, player: u64, good: Good) -> i32 {
    get::<Treasury>(app.world(), player).unwrap().0.get(good)
}
