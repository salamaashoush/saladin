use super::mock::{self, ALLY, FOE, ME, NOW, Troupe, edit};
use bevy::prelude::*;
use saladin_bridge::{
    BuildHint, CameraView, Groups, Hover, Link, Loading, LocalPlayer, Mode, Notice, Outcome, Plan, Room, Screen, Selection, Settings,
};
use saladin_interface::action::{Chart, Drawer, Letter, Overlay, Page, ResultsTab, SettingsTab, Trade, UiAction};
use saladin_interface::mount::Acts;
use saladin_interface::facts::fights::{Fight, Fights};
use saladin_interface::facts::past::{Deed, EVERY, Past, Remembered, Sample, What};
use saladin_interface::facts::tell::Tidings;
use saladin_interface::ground::Survey;
use saladin_interface::state::{CatchingUp, Drafted, Forms, Library, Nav, Playback, Preferences, Shelf};
use saladin_interface::teach::Lessons;
use saladin_interface::theme::Dyes;
use saladin_protocol::net_msg::Lobby;
use saladin_protocol::Event;
use saladin_protocol::*;
use saladin_sim::prospect::Effect;
use saladin_sim::{
    BuildingKind, Call, Difficulty, Faction, Good, Goods, Moment, Persona, Rules, Theatre, Tile,
};

pub struct Scene {
    pub name: &'static str,
    pub set: fn(&mut World),
    /// Once the first of it is on screen.
    pub then: fn(&mut World),
}

const fn scene(name: &'static str, set: fn(&mut World)) -> Scene {
    Scene { name, set, then: |_| {} }
}

pub const ALL: &[Scene] = &[
    scene("title", |w| menu(w, Page::Title)),
    scene("title_absent", |w| {
        menu(w, Page::Title);
        w.resource_mut::<Forms>().absent = Some(("K7RM2X".into(), 9));
    }),
    scene("skirmish", |w| {
        menu(w, Page::Skirmish);
        w.resource_mut::<Drafted>().0 = mock::setup(Faction::Ayyubid, 4);
        w.resource_mut::<Forms>().seed = "11".into();
    }),
    Scene { then: |w| _ = w.write_message(Notice::Said("Cannot reach relay.example.com:5000: connection refused".into())), ..scene("unreachable", |w| menu(w, Page::Friends)) },
    scene("skirmish_eight", |w| {
        menu(w, Page::Skirmish);
        let mut s = mock::setup(Faction::Crusader, 8);
        s.map.theatre = Theatre::Isles;
        w.resource_mut::<Drafted>().0 = s;
        w.resource_mut::<Forms>().seed = "11".into();
    }),
    scene("friends", |w| {
        menu(w, Page::Friends);
        let mut f = w.resource_mut::<Forms>();
        (f.name, f.code) = ("Salama".into(), "K7RM".into());
    }),
    scene("lobby", lobby),
    scene("chronicles", |w| {
        menu(w, Page::Replays);
        let shelf = |title: &str, detail: &str, recorded| Shelf { path: title.into(), title: title.into(), detail: detail.into(), recorded, opens: !title.starts_with("Isles") };
        w.resource_mut::<Library>().kept = vec![
            shelf("Outremer, map 1187", "Yesterday. Minute 14, with Al-Adil against Conrad and Gerard", false),
            shelf("The siege of Kafr Lawz", "Tuesday. Won in 38 minutes against Conrad", true),
            shelf("Isles, map 402", "Tuesday. Lost in 51 minutes, four banners", true),
        ];
    }),
    scene("settings_game", |w| settings(w, SettingsTab::Game)),
    scene("settings_keys", |w| settings(w, SettingsTab::Keys)),
    scene("settings_picture", |w| settings(w, SettingsTab::Picture)),
    scene("settings_sound", |w| settings(w, SettingsTab::Sound)),
    scene("settings_reading", |w| settings(w, SettingsTab::Reading)),
    Scene { then: |w| go(w, Screen::Loading), ..scene("loading", |w| {
        menu(w, Page::Skirmish);
        w.resource_mut::<Drafted>().0 = mock::setup(Faction::Ayyubid, 4);
        w.insert_resource(Loading { share: 0.62, doing: "Cutting the rivers" });
    }) },
    scene("loading_back", |w| {
        go(w, Screen::Loading);
        w.insert_resource(CatchingUp { done: 11_400, of: 17_260 });
    }),
    Scene { then: later, ..scene("field", play) },
    Scene { then: |w| { later(w); companies(w, &[1]); }, ..scene("company", play) },
    Scene { then: |w| { later(w); companies(w, &[2]); }, ..scene("company_honour", play) },
    Scene { then: |w| { later(w); companies(w, &[1, 2, 3, 5]); }, ..scene("companies", play) },
    Scene { then: |w| { calm(w); w.resource_mut::<Nav>().building = true; }, ..scene("build_hearth", play) },
    Scene { then: |w| { calm(w); tab(w, Trade::Food); }, ..scene("build_food", play) },
    Scene { then: |w| { calm(w); tab(w, Trade::Industry); }, ..scene("build_industry", play) },
    Scene { then: |w| { calm(w); tab(w, Trade::War); }, ..scene("build_war", play) },
    Scene { then: |w| { calm(w); tab(w, Trade::Castle); }, ..scene("build_castle", play) },
    Scene { then: |w| { calm(w); place_wall(w); }, ..scene("place_wall", play) },
    Scene { then: |w| { calm(w); place_mill(w); }, ..scene("place_refused", play) },
    Scene { then: |w| { calm(w); place(w, BuildingKind::House, &[Effect::Served(BuildingKind::Well), Effect::Served(BuildingKind::Bakery), Effect::Unserved(BuildingKind::Shrine), Effect::Unserved(BuildingKind::Market), Effect::Fouled(BuildingKind::Smithy)]); }, ..scene("place_house", play) },
    Scene { then: |w| { calm(w); place(w, BuildingKind::Smithy, &[Effect::Yard(25), Effect::Fouls(3)]); }, ..scene("place_smithy", play) },
    Scene { then: |w| { calm(w); place(w, BuildingKind::Mill, &[Effect::Wind(34), Effect::Carry { tiles: 14, seconds: 19 }]); point(w, Vec2::new(0.93, 0.52)); }, ..scene("place_corner", play) },
    Scene { then: |w| { calm(w); place(w, BuildingKind::Store, &[Effect::Deposits { good: Good::Stone, count: 4, pct: 30 }, Effect::Deposits { good: Good::Wood, count: 11, pct: 0 }]); }, ..scene("place_store", play) },
    Scene { then: |w| { calm(w); let id = w.resource::<Troupe>().0.great; edit::<Building>(w, id, |b| b.level = 2); hold(w, |t| t.great); }, ..scene("great_work", play) },
    Scene { then: |w| { calm(w); hold(w, |t| t.barracks); }, ..scene("barracks", play) },
    Scene { then: |w| { calm(w); rest_on(w, |a| matches!(a, UiAction::Command(PlayerCommand::Raise { .. }))); let mut p = w.resource_mut::<Preferences>(); (p.tip_delay, p.hold_tips) = (0., false); }, ..scene("hired", |w| { play(w); hold(w, |t| t.barracks); hired(w); }) },
    Scene { then: |w| { calm(w); hold(w, |t| t.smithy); }, ..scene("smithy", play) },
    Scene { then: |w| { calm(w); hold(w, |t| t.market); }, ..scene("market", play) },
    Scene { then: |w| { calm(w); hold(w, |t| t.gate); }, ..scene("gate", play) },
    Scene { then: |w| { calm(w); hold(w, |t| t.site); }, ..scene("rising", play) },
    Scene { then: |w| { calm(w); let k = mock::keep_of(w, ME); hold(w, move |_| k); }, ..scene("keep", play) },
    Scene { then: |w| { calm(w); other(w, |t| t.village); }, ..scene("village", play) },
    Scene { then: |w| { calm(w); w.resource_mut::<Nav>().drawer = Some(Drawer::Town); }, ..scene("town", play) },
    Scene { then: |w| { calm(w); w.resource_mut::<Nav>().drawer = Some(Drawer::Allies); }, ..scene("allies", play) },
    Scene { then: |w| { later(w); w.resource_mut::<Nav>().drawer = Some(Drawer::Chronicle); }, ..scene("chronicle", play) },
    Scene { then: |w| { calm(w); w.resource_mut::<Nav>().drawer = Some(Drawer::Council); }, ..scene("council_record", play) },
    Scene { then: |w| { calm(w); w.resource_mut::<Nav>().drawer = Some(Drawer::Help); }, ..scene("help", play) },
    Scene { then: |w| { calm(w); w.resource_mut::<Nav>().atlas = true; }, ..scene("atlas", play) },
    Scene { then: |w| { calm(w); council(w); open(w, Letter::Council(Moment::HolyCity)); }, ..scene("council", play) },
    Scene { then: |w| { later(w); call(w); open(w, Letter::Help); }, ..scene("call", play) },
    Scene { then: |w| { later(w); terms(w); let place = w.resource::<Troupe>().0.village; open(w, Letter::Terms(place)); }, ..scene("terms", play) },
    Scene { then: |w| { later(w); terms(w); call(w); council(w); }, ..scene("letters", play) },
    Scene { then: |w| { later(w); besieging(w); }, ..scene("siege", play) },
    Scene { then: |w| { later(w); battle(w); }, ..scene("battle", play) },
    Scene { then: |w| { calm(w); lesson(w, "village"); }, ..scene("lesson", play) },
    Scene { then: |w| { calm(w); lesson(w, "house"); }, ..scene("lesson_build", play) },
    Scene { then: |w| { calm(w); w.resource_mut::<Nav>().overlay = Some(Overlay::Menu); }, ..scene("pause", play) },
    Scene { then: |w| { calm(w); w.resource_mut::<Nav>().overlay = Some(Overlay::Menu); w.write_message(Notice::Saved); w.write_message(Notice::Said("The recording could not be written".into())); }, ..scene("saved", play) },
    Scene { then: |w| { calm(w); w.insert_resource(Link { networked: true, ..default() }); w.resource_mut::<Nav>().overlay = Some(Overlay::ConfirmLeave); }, ..scene("leave", play) },
    Scene { then: |w| { calm(w); talk(w); }, ..scene("chat", play) },
    Scene { then: |w| { calm(w); rest_on(w, |a| matches!(a, UiAction::Drawer(Drawer::Town))); w.resource_mut::<Preferences>().tip_delay = 0.; }, ..scene("tip_deep", play) },
    Scene { then: |w| { calm(w); rest_on(w, |a| matches!(a, UiAction::Mode(Mode::Build(p)) if p.kind == BuildingKind::Shrine)); let mut p = w.resource_mut::<Preferences>(); (p.tip_delay, p.hold_tips) = (0., false); }, ..scene("tip_build", play) },
    Scene { then: |w| { later(w); lost_line(w); }, ..scene("lost_line", play) },
    Scene { then: |w| { calm(w); watch(w); }, ..scene("watching", play) },
    Scene { then: |w| ended(w, ResultsTab::Story, Outcome::Won), ..scene("results_story", play) },
    Scene { then: |w| ended(w, ResultsTab::Graphs, Outcome::Won), ..scene("results_graphs", play) },
    Scene { then: |w| ended(w, ResultsTab::Minds, Outcome::Lost), ..scene("results_minds", play) },
    Scene { then: |w| ended(w, ResultsTab::Companies, Outcome::Won), ..scene("results_companies", play) },
    Scene { then: |w| { later(w); w.resource_mut::<Preferences>().dyes = Dyes::RedGreen; }, ..scene("dyes", play) },
    Scene { then: |w| { later(w); companies(w, &[1]); }, ..scene("crusader", |w| war(w, Faction::Crusader, 4)) },
    Scene { then: later, ..scene("eight", |w| war(w, Faction::Ayyubid, 8)) },
];

/// A host larger than the realm can lead, serving for gold.
fn hired(world: &mut World) {
    let keep = mock::keep_of(world, ME);
    let at = get::<Building>(world, keep).expect("a keep").centre();
    edit::<Treasury>(world, ME, |t| t.0 = Goods([900; 9]));
    while saladin_protocol::commands::strength_led(world, ME).0 < saladin_protocol::commands::strength_led(world, ME).1 + saladin_sim::Fx::ONE {
        saladin_protocol::setup::raise_company(world, ME, saladin_sim::CompanyKind::Mamluks, 8, at, 0);
    }
}

/// Back to nothing, between one picture and the next.
pub fn clear(world: &mut World) {
    // The pointer rests on nothing.
    point(world, Vec2::splat(2.));
    go(world, Screen::Menu);
    let gone: Vec<Entity> = world.query_filtered::<Entity, With<GameId>>().iter(world).collect();
    for e in gone {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    world.insert_resource(Match::default());
    world.insert_resource(Tick(0));
    world.insert_resource(NextEntityId::default());
    world.insert_resource(GameIndex::default());
    world.insert_resource(Vision::default());
    world.insert_resource(Works::default());
    world.insert_resource(Selection::default());
    world.insert_resource(Groups::default());
    world.insert_resource(Mode::Select);
    world.insert_resource(BuildHint::default());
    world.insert_resource(Hover::default());
    world.insert_resource(Room::default());
    world.insert_resource(Link::default());
    world.insert_resource(Loading::default());
    world.insert_resource(Outcome::Undecided);
    world.insert_resource(LocalPlayer::default());
    world.insert_resource(Nav::default());
    world.insert_resource(Preferences { lessons: false, ..default() });
    world.insert_resource(Forms::default());
    world.insert_resource(Drafted::default());
    world.insert_resource(Library::default());
    world.insert_resource(Survey::default());
    world.insert_resource(Tidings::default());
    world.resource_mut::<Settings>().player_name = "Salama".into();
    world.insert_resource(Past::default());
    world.remove_resource::<Playback>();
    world.remove_resource::<CatchingUp>();
}

fn go(world: &mut World, screen: Screen) {
    world.resource_mut::<NextState<Screen>>().set(screen);
}

fn menu(world: &mut World, page: Page) {
    world.resource_mut::<Nav>().page = page;
}

fn settings(world: &mut World, tab: SettingsTab) {
    menu(world, Page::Settings);
    world.resource_mut::<Nav>().settings = tab;
}

fn play(world: &mut World) {
    war(world, Faction::Ayyubid, 4);
}

fn war(world: &mut World, faction: Faction, players: usize) {
    mock::begin(world, mock::setup(faction, players));
    mock::stage(world);
    let keep = world.resource::<Map>().seats()[0].keep;
    let c = Vec2::new(keep.tx as f32, keep.ty as f32);
    world.insert_resource(CameraView {
        center: c,
        ground: [c + Vec2::new(-34., -22.), c + Vec2::new(34., -22.), c + Vec2::new(24., 15.), c + Vec2::new(-24., 15.)],
        yaw: 0.,
        view_size: 40.,
    });
    go(world, Screen::Playing);
}

/// What came in and went out over the last minute, and the alarms of the hour.
fn flows(world: &mut World) {
    let me = mock::entity(world, ME);
    let stock = world.get::<Treasury>(me).expect("a treasury").0;
    for i in 0..30u64 {
        world.resource_mut::<Tick>().0 = NOW + i * 40;
        let mut now = stock;
        // Ends where it is, having come from elsewhere.
        let back = 29 - i as i32;
        now.add(Good::Wood, -back * 3);
        now.add(Good::Stone, back);
        now.add(Good::Food, back * 5 - i as i32 % 2 * 6);
        now.add(Good::Gold, -back);
        now.add(Good::Arms, -(back / 5));
        *world.get_mut::<Treasury>(me).expect("a treasury") = Treasury(now);
        world.run_schedule(Update);
    }
    world.resource_mut::<Tick>().0 = NOW + 30 * 40;
}

fn calm(world: &mut World) {
    flows(world);
}

fn later(world: &mut World) {
    flows(world);
    let t = world.resource::<Tick>().0;
    let men = world.resource::<Troupe>().0.companies.clone();
    edit::<Nerve>(world, men[1], |n| n.last_blow = t);
    edit::<Nerve>(world, men[4], |n| n.last_blow = t);
    mock::news(world);
}

fn companies(world: &mut World, which: &[usize]) {
    let all = &world.resource::<Troupe>().0.companies;
    let mut companies: Vec<u64> = which.iter().map(|&i| all[i]).collect();
    companies.sort_unstable();
    world.insert_resource(Selection { companies, ..default() });
}

fn hold(world: &mut World, of: impl Fn(&mock::Cast) -> u64) {
    let id = of(&world.resource::<Troupe>().0);
    world.insert_resource(Selection { building: Some(id), ..default() });
}

fn other(world: &mut World, of: fn(&mock::Cast) -> u64) {
    let id = of(&world.resource::<Troupe>().0);
    world.insert_resource(Selection { other: Some(id), ..default() });
}

fn tab(world: &mut World, t: Trade) {
    let mut nav = world.resource_mut::<Nav>();
    (nav.building, nav.build) = (true, t);
}

/// Rest the pointer on what does this when pressed.
fn rest_on(world: &mut World, wanted: impl Fn(&UiAction) -> bool) {
    let mut q = world.query::<(&Acts, &UiGlobalTransform)>();
    let at = q.iter(world).find(|(a, _)| a.left.as_ref().is_some_and(&wanted)).map(|(_, t)| t.translation).expect("something to rest on");
    let canvas = world.resource::<saladin_interface::layout::Canvas>();
    let part = at / (canvas.size * canvas.scale);
    point(world, part);
}

/// Rest the pointer at this part of the screen.
fn point(world: &mut World, part: Vec2) {
    use bevy::camera::{NormalizedRenderTarget, RenderTarget};
    use bevy::picking::pointer::{Location, PointerAction, PointerId, PointerInput};
    let size = world.resource::<saladin_interface::layout::Canvas>();
    let position = size.size * size.scale * part;
    let mut q = world.query::<&RenderTarget>();
    let Some(RenderTarget::Image(target)) = q.iter(world).next().cloned() else { return };
    let location = Location { target: NormalizedRenderTarget::Image(target), position };
    world.write_message(PointerInput::new(PointerId::Mouse, location, PointerAction::Move { delta: Vec2::ONE }));
}

fn talk(world: &mut World) {
    world.resource_mut::<Room>().chat = vec![
        (ALLY, "Hold the well at Ayn Hilwa. I come from the north.".into()),
        (ME, "Two companies there already.".into()),
        (FOE, "Your bread will not last the hour, Salama.".into()),
    ];
    world.resource_mut::<Nav>().chatting = true;
}

fn place(world: &mut World, kind: BuildingKind, effects: &[Effect]) {
    world.insert_resource(Mode::Build(Plan::of(kind)));
    world.insert_resource(BuildHint {
        effects: effects.to_vec(),
        tiles: 1,
        refused: 0,
        cost: saladin_sim::structures::price_at(kind, 1),
        affordable: true,
        fault: None,
        at: Some(Tile::new(100, 100)),
        ..Default::default()
    });
    point(world, Vec2::new(0.52, 0.45));
}

fn place_wall(world: &mut World) {
    world.insert_resource(Mode::Build(Plan { thick: 3, ..Plan::of(BuildingKind::Wall) }));
    world.insert_resource(BuildHint {
        effects: Vec::new(),
        tiles: 42,
        refused: 0,
        cost: Goods::of(&[(Good::Stone, 252)]),
        affordable: false,
        fault: None,
        at: Some(Tile::new(100, 100)),
        ..Default::default()
    });
    point(world, Vec2::new(0.52, 0.45));
}

fn place_mill(world: &mut World) {
    world.insert_resource(Mode::Build(Plan::of(BuildingKind::Tower)));
    world.insert_resource(BuildHint {
        effects: Vec::new(),
        tiles: 1,
        refused: 1,
        cost: saladin_sim::structures::price_at(BuildingKind::Tower, 1),
        affordable: true,
        fault: Some(saladin_sim::placement::Fault::BadGround),
        at: Some(Tile::new(100, 100)),
        ..Default::default()
    });
    point(world, Vec2::new(0.52, 0.45));
}

fn open(world: &mut World, letter: Letter) {
    world.resource_mut::<Nav>().letter = Some(letter);
}

fn council(world: &mut World) {
    edit::<Council>(world, ME, |c| c.open = Some(Moment::HolyCity));
}

fn call(world: &mut World) {
    let until = world.resource::<Tick>().0 + 34 * 20;
    edit::<Cause>(world, ME, |c| {
        (c.left, c.offer) = (4_960, Some(Offer { calls: [Call::Emirs, Call::WaterTrain, Call::Alms], until }));
    });
}

fn battle(world: &mut World) {
    world.insert_resource(Fights(vec![Fight { id: 1, at: Vec2::new(100., 100.), around: 5., men: [38, 52], leads: [ME, FOE], ours: 36 }]));
}

fn terms(world: &mut World) {
    let t = world.resource::<Tick>().0;
    let village = world.resource::<Troupe>().0.village;
    let e = mock::entity(world, village);
    world.entity_mut(e).insert(Siege { by: FOE, since: t - 2_400, terms: Terms::Offered { until: t + 22 * 20 } });
}

fn besieging(world: &mut World) {
    let t = world.resource::<Tick>().0;
    let keep = mock::keep_of(world, FOE);
    let e = mock::entity(world, keep);
    world.entity_mut(e).insert(Siege { by: ME, since: t - 2_400, terms: Terms::None });
}

fn lesson(world: &mut World, name: &str) {
    let mut p = world.resource_mut::<Preferences>();
    p.lessons = true;
    let all = ["look", "house", "farm", "company", "march", "village", "labour", "barracks", "cause"];
    p.learned = all.iter().take_while(|n| **n != name).map(|n| (*n).into()).collect();
    if name == "village" {
        let mut q = world.query::<(&GameId, &saladin_protocol::Site, &Owner)>();
        let mine: Vec<u64> = q.iter(world).filter(|(_, s, o)| o.0 == ME && s.kind == saladin_sim::SiteKind::Village).map(|(id, ..)| id.0).collect();
        for id in mine {
            mock::own_site(world, id, 0, default(), false);
        }
    }
    world.resource_mut::<Lessons>().show(name);
}

fn lost_line(world: &mut World) {
    world.insert_resource(Link { networked: true, delay: 3, waiting: 4, away: vec![ALLY], broken: None });
    edit::<Realm>(world, ALLY, |r| r.stewarded = true);
}

fn watch(world: &mut World) {
    world.insert_resource(LocalPlayer::default());
    world.insert_resource(Playback { recorded: true, length: 44_000, speed: 2., paused: false, follow: Some(ALLY) });
}

fn ended(world: &mut World, tab: ResultsTab, outcome: Outcome) {
    let men = world.resource::<Troupe>().0.companies.clone();
    let (village, city) = (world.resource::<Troupe>().0.village, world.resource::<Troupe>().0.city);
    let foes: Vec<u64> = {
        let mut all = world.query::<(&GameId, &Owner, &Company)>();
        all.iter(world).filter(|(_, o, _)| o.0 == FOE).map(|(id, ..)| id.0).collect()
    };
    let end = 45_600;
    world.resource_mut::<Tick>().0 = end;
    world.resource_mut::<Match>().phase = Phase::Over;
    let n = (end / EVERY) as i32;
    let won = outcome == Outcome::Won;
    let curve = |last: i32, dip: f32, bend: f32, seed: i32| -> Vec<Sample> {
        (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let fall = (1000 - last) as f32 * (t.powf(1.7) * (1. - dip) + dip * (1. / (1. + (-14. * (t - bend)).exp())));
                let wave = ((i * 7 + seed * 31) as f32 * 0.21).sin();
                Sample {
                    cause: (1000. - fall).round() as i32,
                    strength: (((t * 12.).min(9.) + wave * 1.6) * 100.).max(0.) as i32,
                    people: (8. + t * 38. + wave * 3. - (t - 0.7).max(0.) * 40.) as i32,
                    food: (220. + wave * 130. + t * 160.) as i32,
                    gold: (90. + (wave + 1.) * 120. * t) as i32,
                }
            })
            .collect()
    };
    let (mine, theirs) = if won { (430, 0) } else { (0, 380) };
    let samples = vec![
        (ME, curve(mine, 0.75, 0.36, 1)),
        (ALLY, curve(mine + 120, 0.3, 0.6, 2)),
        (FOE, curve(theirs, 0.8, 0.66, 3)),
        (mock::FOE_TWO, curve(theirs + 40, 0.5, 0.8, 4)),
    ];
    for (id, s) in &samples {
        let left = s.last().expect("a sample").cause * 10;
        edit::<Cause>(world, *id, |c| c.left = left);
    }
    let companies = men
        .iter()
        .enumerate()
        .filter_map(|(i, id)| {
            let c = world.get::<Company>(mock::entity(world, *id))?;
            Some((id + 1_000_000, Remembered { owner: ME, kind: c.kind, number: c.number + 9, kills: 3 + i as u16 * 2, honours: 0, gone: Some(21_000 + i as u64 * 900), at: Some(Vec2::new(150. + 19. * i as f32, 210. - 13. * i as f32)) }))
        })
        .collect();
    let mut events = vec![
        (7_400, Event::SiteTaken { site: village, by: ME }),
        (12_600, Event::SiteTaken { site: city, by: FOE }),
        (14_020, Event::CommanderDown { player: ME, by: FOE }),
        (21_900, Event::Shattered { company: men[1] }),
        (22_300, Event::Shattered { company: men[4] }),
        (22_400, Event::Broke { company: foes[0] }),
        (27_100, Event::TermsAnswered { place: village, accepted: true }),
        (31_500, Event::SiteTaken { site: city, by: ME }),
        (38_800, Event::CommanderDown { player: FOE, by: ALLY }),
    ];
    if won {
        events.push((44_900, Event::RealmFell { player: mock::FOE_TWO }));
        events.push((45_590, Event::RealmFell { player: FOE }));
    } else {
        events.push((45_590, Event::RealmFell { player: ME }));
    }
    for (id, t) in [(ME, (96, 71, 142, 5_120)), (ALLY, (64, 80, 120, 4_310)), (FOE, (88, 120, 160, 5_400)), (mock::FOE_TWO, (51, 67, 90, 3_070))] {
        edit::<Tally>(world, id, |y| (y.slain, y.lost, y.raised, y.gathered) = (t.0, t.1, t.2, t.3));
    }
    let mut deeds: Vec<Deed> = events.into_iter().map(|(tick, event)| Deed::told(tick, event)).collect();
    let keep = Some(Vec2::new(210., 160.));
    for (tick, what) in [
        (40_100, What::Climbed { by: ME, of: FOE }),
        (41_200, What::Breached { of: FOE, kind: BuildingKind::Gatehouse }),
        (41_900, What::Entered { by: ME, of: FOE }),
    ] {
        deeds.push(Deed { tick, what, at: keep, seen: true });
    }
    world.insert_resource(Past { samples, deeds, companies });
    world.insert_resource(outcome);
    let mut nav = world.resource_mut::<Nav>();
    (nav.results, nav.chart) = (tab, Chart::Cause);
}

fn lobby(world: &mut World) {
    go(world, Screen::Lobby);
    let seat = |player: u64, name: &str, faction, team, ready, control| LobbySeat {
        setup: SeatSetup { player, name: name.into(), faction, team, control },
        ready,
    };
    let bot = Control::Bot { difficulty: Difficulty::Normal, persona: Persona::Besieger };
    let lobby = Lobby {
        host: ME,
        seats: vec![
            seat(1, "Salama", Faction::Ayyubid, 0, true, Control::Human),
            seat(2, "Guest One", Faction::Ayyubid, 0, true, Control::Human),
            seat(3, "Guest Two", Faction::Crusader, 1, false, Control::Human),
            seat(4, "Conrad", Faction::Crusader, 1, false, bot),
        ],
        watchers: 1,
        seed: 11,
        theatre: Theatre::Outremer,
        rules: Rules::ALL,
    };
    let mut room = world.resource_mut::<Room>();
    (room.state.connected, room.state.you) = (true, ME);
    room.state.room_code = Some("K7RM2X".into());
    room.state.lobby = Some(lobby);
    room.chat = vec![
        (2, "The Orontes last time was too narrow for my horse.".into()),
        (1, "Outremer then. I take the coast.".into()),
        (3, "One minute, tea.".into()),
    ];
}
