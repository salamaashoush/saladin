use bevy::prelude::*;
use saladin_bridge::LocalPlayer;
use saladin_mcp::orders::{self, Mason, Order};
use saladin_mcp::seat::{Ask, Bot, Desk, Hosting, Pace, Table, tick, world_for};
use saladin_mcp::{brief, guide};
use saladin_protocol::{
    Building, Control, Deputies, GameId, Map, MatchSetup, Owner, PlayerCommand, Realm, SeatSetup, StateHash, get,
};
use saladin_sim::map::MapSpec;
use saladin_sim::{BuildingKind, Difficulty, Faction, GameMap, Persona, Rules, Theatre};
use std::sync::Arc;

const SECOND: usize = 20;

fn seated() -> App {
    let spec = MapSpec { seed: 5, theatre: Theatre::Outremer, players: 2 };
    let seat = |player, control, faction| SeatSetup {
        player,
        name: format!("Salama {player}"),
        faction,
        team: player as u8 - 1,
        control,
    };
    let setup = MatchSetup {
        map: spec,
        rules: Rules::ALL,
        seats: vec![
            seat(1, Control::Human, Faction::Ayyubid),
            seat(2, Control::Bot { difficulty: Difficulty::Easy, persona: Persona::Steward }, Faction::Crusader),
        ],
    };
    let mut app = world_for(Map(Arc::new(GameMap::generate(spec))), LocalPlayer { id: 1, team: 0 });
    tick(&mut app, vec![(0, PlayerCommand::Begin(setup))]);
    run(&mut app, 1);
    app
}

fn run(app: &mut App, seconds: usize) {
    for _ in 0..seconds * SECOND {
        tick(app, Vec::new());
    }
}

fn order(text: &str) -> Order {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn give(app: &mut App, list: &[&str]) -> Vec<Result<usize, String>> {
    app.world_mut().resource_mut::<Mason>().new_turn();
    let mut all = Vec::new();
    let told = list
        .iter()
        .map(|text| {
            let made = orders::commands(app.world_mut(), &order(text))?;
            let n = made.len();
            all.extend(made.into_iter().map(|c| (1, c)));
            Ok(n)
        })
        .collect();
    tick(app, all);
    told
}

fn own(app: &mut App, kind: BuildingKind) -> usize {
    app.world_mut().query::<(&Owner, &Building)>().iter(app.world()).filter(|(o, b)| o.0 == 1 && b.kind == kind).count()
}

#[test]
fn every_order_the_guide_shows_is_understood() {
    let page = guide::topic("orders", Faction::Ayyubid).unwrap();
    let shown: Vec<&str> = page.lines().filter(|l| l.starts_with('{')).collect();
    assert!(shown.len() > 8);
    shown.into_iter().for_each(|l| drop(order(l)));
}

#[test]
fn the_guide_names_only_what_there_is() {
    for side in [Faction::Ayyubid, Faction::Crusader] {
        for topic in guide::TOPICS.split(", ") {
            assert!(!guide::topic(topic, side).unwrap().is_empty());
        }
    }
    assert!(guide::topic("cooking", Faction::Ayyubid).unwrap_err().contains("economy"));
}

#[test]
fn what_is_built_in_one_turn_does_not_stand_in_its_own_way() {
    let mut app = seated();
    let told = give(&mut app, &[r#"{"do":"build","what":"farm","count":2}"#, r#"{"do":"build","what":"house"}"#, r#"{"do":"build","what":"well"}"#]);
    assert_eq!(told, vec![Ok(2), Ok(1), Ok(1)]);
    run(&mut app, 1);
    for (kind, n) in [(BuildingKind::Farm, 2), (BuildingKind::House, 1), (BuildingKind::Well, 1)] {
        assert_eq!(own(&mut app, kind), n, "{kind:?}");
    }
}

#[test]
fn a_wrong_order_is_told_what_would_be_right() {
    let mut app = seated();
    let told = give(
        &mut app,
        &[
            r#"{"do":"build","what":"castle"}"#,
            r#"{"do":"raise","what":"knights"}"#,
            r#"{"do":"raise","what":"mamluks"}"#,
            r#"{"do":"go","who":7,"to":"City"}"#,
            r#"{"do":"go","who":"all","to":"Atlantis"}"#,
            r#"{"do":"go","who":"all","to":[9000,2]}"#,
        ],
    );
    for (told, word) in told.iter().zip(["barracks", "spear_guard", "costs", "Yours are", "The state lists", "off the map"]) {
        let why = told.as_ref().expect_err(word);
        assert!(why.contains(word), "{why}");
    }
}

#[test]
fn a_company_goes_where_it_is_sent() {
    let mut app = seated();
    assert_eq!(give(&mut app, &[r#"{"do":"go","who":"foot","to":"Bayt Zayn","how":"march"}"#]), vec![Ok(1)]);
    run(&mut app, 45);
    let text = brief::state(app.world_mut());
    assert!(text.contains("Bayt Zayn") && text.contains("Salama 1 at") || text.contains("you, demesne"), "{text}");
}

/// A deputy builds and sets people to work, and leaves the war alone.
#[test]
fn a_deputy_for_the_town_leaves_the_army_to_its_lord() {
    let mut app = seated();
    give(&mut app, &[r#"{"do":"delegate","town":true}"#]);
    run(&mut app, 1);
    assert_eq!(get::<Realm>(app.world(), 1).unwrap().deputies, Deputies { town: true, ..Default::default() });
    let before = whereabouts(&mut app);
    run(&mut app, 90);
    assert!(own(&mut app, BuildingKind::Farm) > 0, "nobody has sown a field");
    assert_eq!(whereabouts(&mut app), before, "companies nobody ordered have marched");
    assert!(brief::state(app.world_mut()).contains("deputies' hands: town"));
    give(&mut app, &[r#"{"do":"delegate","town":false}"#]);
    run(&mut app, 2);
    let built = own(&mut app, BuildingKind::House) + own(&mut app, BuildingKind::Farm);
    run(&mut app, 60);
    assert_eq!(own(&mut app, BuildingKind::House) + own(&mut app, BuildingKind::Farm), built, "a deputy sent home went on building");
}

/// Posts of the companies, by what they were told to do.
fn whereabouts(app: &mut App) -> Vec<(u64, saladin_sim::Order)> {
    let mut q = app.world_mut().query::<(&GameId, &Owner, &saladin_protocol::Orders)>();
    let mut out: Vec<_> = q.iter(app.world()).filter(|(_, o, _)| o.0 == 1).map(|(id, _, o)| (id.0, o.now)).collect();
    out.sort_by_key(|o| o.0);
    out
}

/// Reading the match must not change it, or a model's seat would part from the
/// others.
#[test]
fn reading_leaves_the_match_as_it_was() {
    let (mut read, mut plain) = (seated(), seated());
    for _ in 0..30 {
        brief::state(read.world_mut());
        brief::chart(read.world());
        orders::commands(read.world_mut(), &order(r#"{"do":"build","what":"farm"}"#)).ok();
        run(&mut read, 1);
        run(&mut plain, 1);
        assert_eq!(read.world().resource::<StateHash>().0, plain.world().resource::<StateHash>().0);
    }
}

fn table(name: &str, address: Option<String>, hosting: Option<Hosting>) -> Ask {
    Ask::Sit(Box::new(Table {
        address,
        room: None,
        name: name.into(),
        faction: Faction::Ayyubid,
        team: None,
        pace: Pace::Patient(20.0),
        hosting,
        replay: None,
        until: Some(40 * 20),
    }))
}

/// The match keeps still while a model thinks.
#[tokio::test]
async fn time_passes_only_in_a_turn() {
    let desk = Desk::open();
    let bots = vec![Bot { difficulty: Difficulty::Easy, persona: Persona::Steward, faction: Faction::Crusader }];
    let hosting = Hosting { seed: 5, theatre: Theatre::Outremer, bots, seats: 2 };
    desk.ask(table("Salama", None, Some(hosting))).await.unwrap();
    let first = desk.ask(Ask::Turn { orders: vec![order(r#"{"do":"build","what":"farm"}"#)], seconds: 3 }).await;
    // The match may still be forming when the first turn asks for something.
    let first = match first {
        Ok(text) => text,
        Err(_) => desk.ask(Ask::Turn { orders: Vec::new(), seconds: 3 }).await.unwrap(),
    };
    assert!(first.contains("## Your town"), "{first}");
    let told = desk.ask(Ask::Turn { orders: vec![order(r#"{"do":"build","what":"farm"}"#)], seconds: 3 }).await.unwrap();
    assert!(told.contains("build 1 farm: done"), "{told}");
    let read = || Ask::Read(Box::new(|w: &mut World| Ok(w.resource::<saladin_protocol::Tick>().0.to_string())));
    let then = desk.ask(read()).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert_eq!(desk.ask(read()).await.unwrap(), then);
}

#[tokio::test]
async fn a_match_with_a_limit_ends_there() {
    let desk = Desk::open();
    let bots = vec![Bot { difficulty: Difficulty::Easy, persona: Persona::Steward, faction: Faction::Crusader }];
    desk.ask(table("Salama", None, Some(Hosting { seed: 5, theatre: Theatre::Outremer, bots, seats: 2 }))).await.unwrap();
    let turn = || Ask::Turn { orders: Vec::new(), seconds: 25 };
    let mut told = Vec::new();
    for _ in 0..4 {
        told.push(desk.ask(turn()).await);
    }
    assert!(told.iter().flatten().any(|t| t.contains("0:40 into the match") && t.contains("TIME IS UP")), "{told:?}");
    assert!(told.last().unwrap().as_ref().is_err_and(|why| why.contains("TIME IS UP")));
}

/// Two seats over one relay stay the same world.
#[tokio::test]
async fn two_models_share_one_match() {
    let address = saladin_protocol::spawn_host_relay("127.0.0.1:0").unwrap().to_string();
    let (a, b) = (Desk::open(), Desk::open());
    let hosting = Hosting { seed: 5, theatre: Theatre::Outremer, bots: Vec::new(), seats: 2 };
    a.ask(table("Salama", Some(address.clone()), Some(hosting))).await.unwrap();
    b.ask(table("Salama too", Some(address), None)).await.unwrap();
    let hash = || {
        Ask::Read(Box::new(|w: &mut World| {
            Ok(format!("{} {}", w.resource::<saladin_protocol::Tick>().0, w.resource::<StateHash>().0))
        }))
    };
    let turn = |text: &[&str]| Ask::Turn { orders: text.iter().map(|t| order(t)).collect(), seconds: 4 };
    let _ = tokio::join!(a.ask(turn(&[])), b.ask(turn(&[])));
    let mut same = 0;
    for _ in 0..5 {
        let (x, y) = tokio::join!(
            a.ask(turn(&[r#"{"do":"build","what":"house"}"#, r#"{"do":"say","text":"Peace?"}"#])),
            b.ask(turn(&[r#"{"do":"go","who":"all","to":"City"}"#])),
        );
        x.unwrap();
        y.unwrap();
        let (x, y) = (a.ask(hash()).await.unwrap(), b.ask(hash()).await.unwrap());
        if x.split(' ').next() == y.split(' ').next() {
            assert_eq!(x, y);
            same += 1;
        }
    }
    assert!(same > 0, "the two never stood at one tick");
}
