use bevy_app::App;
use bevy_ecs::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

pub fn seat(player: u64, team: u8) -> SeatSetup {
    let faction = if player % 2 == 1 { Faction::Crusader } else { Faction::Ayyubid };
    SeatSetup { player, name: format!("Salama {player}"), faction, team, control: Control::Human }
}

pub fn app() -> App {
    let mut app = App::new();
    app.add_plugins(SimPlugin);
    app
}

/// A drawn map with one player to each seat, everyone for himself.
pub fn drawn(art: &str) -> App {
    let map = GameMap::from_ascii(art);
    let seats = (1..=map.seats().len() as u64).map(|p| seat(p, p as u8 - 1)).collect();
    begun(map, seats)
}

pub fn begun(map: GameMap, seats: Vec<SeatSetup>) -> App {
    let mut app = app();
    let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats };
    app.insert_resource(Map(Arc::new(map)));
    give(&mut app, 0, PlayerCommand::Begin(setup));
    tick(&mut app, 1);
    assert_eq!(app.world().resource::<Match>().phase, Phase::Running);
    app
}

/// Open grass with two seats far apart.
pub fn field() -> App {
    let mut rows = vec![vec!['.'; 60]; 60];
    rows[8][8] = '1';
    rows[51][51] = '2';
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    drawn(&art.join("\n"))
}

pub fn give(app: &mut App, player: u64, c: PlayerCommand) {
    app.world_mut().resource_mut::<CommandQueue>().0.push((player, c));
}

/// Ticks, each checked against every invariant.
pub fn tick(app: &mut App, n: u64) {
    for _ in 0..n {
        step(app.world_mut());
        let broken = invariants::check(app.world());
        assert!(broken.is_empty(), "tick {}: {broken:?}", app.world().resource::<Tick>().0);
    }
}

pub fn refused(app: &App) -> Vec<Why> {
    app.world().resource::<Refusals>().0.iter().map(|r| r.why).collect()
}

/// Give one command and say whether it was refused.
pub fn ask(app: &mut App, player: u64, c: PlayerCommand) -> Result<(), Why> {
    give(app, player, c);
    tick(app, 1);
    refused(app).first().map_or(Ok(()), |w| Err(*w))
}

pub fn hash(app: &App) -> u64 {
    app.world().resource::<StateHash>().0
}

pub fn companies(app: &mut App, player: u64) -> Vec<u64> {
    let w = app.world_mut();
    let mut q = w.query_filtered::<(&GameId, &Owner), With<Company>>();
    let mut ids: Vec<u64> = q.iter(w).filter(|(_, o)| o.0 == player).map(|(id, _)| id.0).collect();
    ids.sort_unstable();
    ids
}

/// Sends a player's soldiers off the map, where his bows would only disturb.
pub fn disarm(app: &mut App, player: u64) {
    for id in companies(app, player) {
        let w = app.world_mut();
        for (man, _) in commands::men_of(w, id) {
            despawn(w, man);
        }
        despawn(w, id);
    }
}

pub fn men(app: &App, company: u64) -> Vec<(u64, V2)> {
    commands::men_of(app.world(), company)
        .into_iter()
        .map(|(id, e)| (id, app.world().get::<Body>(e).unwrap().pos))
        .collect()
}

pub fn march(companies: Vec<u64>, x: i32, y: i32) -> PlayerCommand {
    let at = V2::new(Fx::from_num(x), Fx::from_num(y));
    PlayerCommand::Order { companies, intent: Intent::to(Task::March, at), queued: false }
}

/// An empty meadow of two sides, without the people a match begins with.
pub fn meadow(size: usize) -> App {
    let mut rows = vec![vec!['.'; size]; size];
    rows[2][2] = '1';
    rows[size - 3][size - 3] = '2';
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let mut app = drawn(&art.join("\n"));
    let w = app.world_mut();
    let mut q = w.query_filtered::<&GameId, Or<(With<Soldier>, With<Company>, With<Settler>)>>();
    let all: Vec<u64> = q.iter(w).map(|id| id.0).collect();
    all.into_iter().for_each(|id| despawn(w, id));
    app
}

/// A full company standing with its front rank at a tile, facing a compass point.
pub fn raise(app: &mut App, player: u64, kind: CompanyKind, at: (i32, i32), facing: u8) -> u64 {
    let men = usize::from(company_def(kind).men);
    setup::raise_company(app.world_mut(), player, kind, men, Tile::new(at.0, at.1).centre(), facing)
}

pub fn build(app: &mut App, player: u64, kind: BuildingKind, at: (i32, i32), facing: u8) -> u64 {
    setup::raise_piece(app.world_mut(), player, kind, Tile::new(at.0, at.1), facing, 1)
}

pub fn send(app: &mut App, player: u64, companies: &[u64], task: Task, at: (i32, i32)) {
    let intent = Intent::to(task, Tile::new(at.0, at.1).centre());
    give(app, player, PlayerCommand::Order { companies: companies.to_vec(), intent, queued: false });
}

pub fn part<T: Component + Clone>(app: &App, id: u64) -> T {
    get::<T>(app.world(), id).unwrap().clone()
}

/// How many of a company are left, nobody when it is gone.
pub fn strength(app: &App, company: u64) -> usize {
    men(app, company).len()
}
