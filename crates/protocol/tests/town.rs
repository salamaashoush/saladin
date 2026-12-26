//! A town as the player meets it: people who carry things, buildings that rise,
//! and nobody idle without saying why.

#[path = "../examples/town/plan.rs"]
mod plan;

use bevy_app::App;
use bevy_ecs::prelude::*;
use plan::{Layout, Steward, Watch, begin, give};
use saladin_protocol::PlayerCommand as C;
use saladin_protocol::rows::digests;
use saladin_protocol::save::{Loaded, save};
use saladin_protocol::systems::ledger;
use saladin_protocol::*;
use saladin_sim::dist2;
use saladin_sim::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

const MINUTE: u64 = 60 * TICKS_PER_SECOND;

/// Open grass, the Keep in the middle, and whatever `put` draws on it.
fn meadow(put: &[(usize, usize, char)]) -> App {
    let mut rows = vec![vec!['.'; 60]; 60];
    rows[30][30] = '1';
    for &(x, y, c) in put {
        rows[y][x] = c;
    }
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    begin(Arc::new(GameMap::from_ascii(&art.join("\n"))), 1)
}

fn run(app: &mut App, ticks: u64) {
    for _ in 0..ticks {
        step(app.world_mut());
        let broken = invariants::check(app.world());
        assert!(broken.is_empty(), "tick {}: {broken:?}", app.world().resource::<Tick>().0);
    }
}

fn ask(app: &mut App, c: C) -> Result<(), Why> {
    give(app.world_mut(), 1, c);
    run(app, 1);
    app.world().resource::<Refusals>().0.first().map_or(Ok(()), |r| Err(r.why))
}

fn until(app: &mut App, seconds: u64, what: &str, mut done: impl FnMut(&mut World) -> bool) -> u64 {
    for t in 0..seconds * TICKS_PER_SECOND {
        if done(app.world_mut()) {
            return t;
        }
        run(app, 1);
    }
    let l = ledger(app.world(), 1);
    panic!("not within {seconds} s: {what}; {l:?}");
}

fn stock(app: &App) -> Goods {
    get::<Treasury>(app.world(), 1).unwrap().0
}

fn grant(app: &mut App, goods: &[(Good, i32)]) {
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0.add_all(&Goods::of(goods));
}

fn settlers(w: &mut World) -> Vec<(u64, V2, Settler, bool)> {
    let mut out: Vec<_> = w
        .query::<(&GameId, &Body, &Settler, Has<Housed>)>()
        .iter(w)
        .map(|(id, b, s, h)| (id.0, b.pos, *s, h))
        .collect();
    out.sort_unstable_by_key(|s| s.0);
    out
}

fn find(w: &mut World, kind: BuildingKind) -> Option<(u64, Building)> {
    w.query::<(&GameId, &Building)>().iter(w).filter(|(_, b)| b.kind == kind).map(|(id, b)| (id.0, *b)).min_by_key(|b| b.0)
}

fn standing(kind: BuildingKind) -> impl FnMut(&mut World) -> bool {
    move |w| find(w, kind).is_some_and(|b| b.1.standing())
}

/// The place for a building nearest to one so far from the middle of the Keep.
fn plot(app: &mut App, kind: BuildingKind, dx: i32, dy: i32) -> Tile {
    let far = |t: &(i32, i32)| (t.0 * t.0 + t.1 * t.1, *t);
    let mut steps: Vec<(i32, i32)> = (-8..=8).flat_map(|y| (-8..=8).map(move |x| (x, y))).collect();
    steps.sort_unstable_by_key(far);
    let wanted = Tile::under(find(app.world_mut(), BuildingKind::Keep).unwrap().1.centre()).step(dx - 1, dy - 1);
    let mut near = steps.into_iter().map(|(x, y)| wanted.step(x, y));
    near.find(|&t| commands::check_build(app.world(), 1, kind, t, 0).is_ok()).expect("ground for it near by")
}

/// Order a building beside the Keep and see it finished.
fn raise(app: &mut App, kind: BuildingKind, dx: i32, dy: i32) -> u64 {
    let at = plot(app, kind, dx, dy);
    ask(app, C::Build { kind, at, facing: 0 }).unwrap();
    until(app, 240, "the building stands", standing(kind));
    find(app.world_mut(), kind).unwrap().0
}

const EVERYTHING: [(Good, i32); 5] =
    [(Good::Wood, 300), (Good::Stone, 300), (Good::Iron, 100), (Good::Gold, 300), (Good::Food, 100)];

struct Played {
    app: App,
    steward: Steward,
    made: i32,
    watch: Watch,
}

fn played(map: &Arc<GameMap>, layout: Layout, minutes: u64) -> Played {
    let mut app = begin(map.clone(), 1);
    let mut steward = Steward::new(1, layout);
    let mut watch = Watch::default();
    let (mut last, mut made) = (stock(&app), 0);
    for _ in 0..minutes * MINUTE {
        steward.think(app.world_mut());
        let before = get::<Prices>(app.world(), 1).unwrap().0;
        step(app.world_mut());
        let now = stock(&app);
        if !plan::sells(&before, &get::<Prices>(app.world(), 1).unwrap().0) {
            made += [Good::Food, Good::Wood, Good::Stone, Good::Iron, Good::Arms]
                .iter()
                .map(|&g| (now.get(g) - last.get(g)).max(0) * market::worth(g) / 100)
                .sum::<i32>();
        }
        last = now;
        if app.world().resource::<Tick>().0 % 4 == 1 {
            watch.look(app.world_mut());
        }
    }
    Played { app, steward, made, watch }
}

/// Generated ground is the dearest thing here, so every test that asks for the
/// same gets the same.
fn generated(seed: u64, theatre: Theatre, players: u8) -> Arc<GameMap> {
    type Kept = Mutex<HashMap<MapSpec, Arc<OnceLock<Arc<GameMap>>>>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let spec = MapSpec { seed, theatre, players };
    let slot = KEPT.get_or_init(Kept::default).lock().unwrap().entry(spec).or_default().clone();
    slot.get_or_init(|| Arc::new(GameMap::generate(spec))).clone()
}

const COMPARED: [u64; 4] = [5, 7, 8, 9];

/// Ten minutes of the same town under every hand: what it made, how it was
/// left, and who gave its orders.
struct Tenth {
    made: i32,
    save: Vec<u8>,
    steward: Steward,
}

fn tenth_minute(seed: u64, layout: Layout) -> &'static Tenth {
    static KEPT: [[OnceLock<Tenth>; 4]; COMPARED.len()] = [const { [const { OnceLock::new() }; 4] }; COMPARED.len()];
    let n = COMPARED.iter().position(|s| *s == seed).expect("one of those compared");
    KEPT[n][layout as usize].get_or_init(|| {
        let mut p = played(&generated(seed, Theatre::Outremer, 1), layout, 10);
        assert!(p.watch.worst <= 30, "seed {seed} {layout:?}: {} ticks, {}", p.watch.worst, p.watch.who);
        let broken = invariants::check(p.app.world());
        assert!(broken.is_empty(), "seed {seed} {layout:?}: {broken:?}");
        Tenth { made: p.made, save: save(p.app.world_mut()), steward: p.steward }
    })
}

/// Which ground a seed stands for where all four theatres are looked at.
fn theatre_of(seed: u64) -> Theatre {
    Theatre::ALL[seed as usize / 4 % Theatre::ALL.len()]
}

#[test]
fn a_town_left_to_itself_feeds_itself_and_grows() {
    for seed in [1, 8] {
        let mut app = begin(generated(seed, Theatre::Outremer, 1), 1);
        let before = stock(&app);
        run(&mut app, 4 * MINUTE);
        let l = ledger(app.world(), 1);
        assert_eq!(l.people, l.beds, "seed {seed}: room and nobody came: {l:?}");
        let now = stock(&app);
        assert!(now.get(Good::Wood) > before.get(Good::Wood), "seed {seed}: {now:?}");
        assert!(now.get(Good::Food) > 0, "seed {seed}: starving with no orders given: {now:?}");
    }
}

#[test]
fn every_start_has_ground_for_two_farms_close_by() {
    std::thread::scope(|s| {
        for lot in 0..6u64 {
            s.spawn(move || {
                for seed in lot * 5 + 1..=lot * 5 + 5 {
                    let theatre = theatre_of(seed);
                    let mut app = begin(generated(seed, theatre, 1), 1);
                    let keep = find(app.world_mut(), BuildingKind::Keep).unwrap().1.at;
                    let spots = (-18..=18).flat_map(|y| (-18..=18).map(move |x| keep.step(x, y)));
                    let mut fits: Vec<Tile> = Vec::new();
                    for t in spots {
                        let clear = fits.iter().all(|f| (f.tx - t.tx).abs() >= 5 || (f.ty - t.ty).abs() >= 5);
                        if clear && commands::check_build(app.world(), 1, BuildingKind::Farm, t, 0).is_ok() {
                            fits.push(t);
                        }
                    }
                    assert!(fits.len() >= 2, "seed {seed} {theatre:?}: {} farms fit", fits.len());
                }
            });
        }
    });
}

#[test]
fn a_careless_layout_costs_dearly_and_a_clever_one_pays() {
    let runs: Vec<[i32; 4]> = std::thread::scope(|s| {
        let of = |seed| s.spawn(move || plan::ALL.map(|l| tenth_minute(seed, l).made));
        let all: Vec<_> = COMPARED.into_iter().map(of).collect();
        all.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let [poor, plain, fine, master] = [0, 1, 2, 3].map(|n| runs.iter().map(|r| r[n]).sum::<i32>());
    assert!(poor * 5 < plain * 4, "careless {poor}, plain {plain}: {runs:?}");
    assert!(fine * 100 > plain * 110, "clever {fine}, plain {plain}: {runs:?}");
    assert!(master * 100 > plain * 125, "masterly {master}, plain {plain}: {runs:?}");
}

#[test]
fn nobody_stands_still_without_a_reason_on_any_ground() {
    std::thread::scope(|s| {
        // Outremer is watched for longer, under all four hands, where they are
        // compared.
        for lot in 1..4u64 {
            s.spawn(move || {
                for seed in (lot * 4)..=(lot * 4 + 3) {
                    let theatre = theatre_of(seed);
                    let layout = plan::ALL[seed as usize % 4];
                    let mut app = begin(generated(seed, theatre, 1), 1);
                    let (mut steward, mut watch) = (Steward::new(1, layout), Watch::default());
                    for _ in 0..7 * MINUTE {
                        steward.think(app.world_mut());
                        step(app.world_mut());
                        if app.world().resource::<Tick>().0 % 4 == 1 {
                            watch.look(app.world_mut());
                        }
                    }
                    assert!(watch.worst <= 30, "seed {seed} {theatre:?} {layout:?}: {} ticks, {}", watch.worst, watch.who);
                    let broken = invariants::check(app.world());
                    assert!(broken.is_empty(), "seed {seed} {theatre:?}: {broken:?}");
                }
            });
        }
    });
}

#[test]
fn a_tree_belongs_to_the_store_with_the_shortest_way_to_it() {
    // A cliff between the Keep and the tree, open only at the far end.
    let mut put: Vec<(usize, usize, char)> = (0..57).map(|x| (x, 22, '#')).collect();
    put.push((22, 16, 'T'));
    let mut app = meadow(&put);
    let settlers_work = |w: &mut World| settlers(w).iter().any(|s| s.2.calling == Calling::Wood && s.2.work != 0);
    run(&mut app, 20 * TICKS_PER_SECOND);
    assert!(!settlers_work(app.world_mut()), "too far round from the Keep");
    assert_eq!(ledger(app.world(), 1).cut_off, [NodeKind::Timber], "the town is told that it is there");
    setup::raise_piece(app.world_mut(), 1, BuildingKind::Store, Tile::new(42, 14), 0, 1);
    until(&mut app, 60, "somebody goes for the tree", settlers_work);
    until(&mut app, 60, "nothing is cut off any more", |w| ledger(w, 1).cut_off.is_empty());
}

#[test]
fn full_stores_stop_the_work_but_trap_no_carrier() {
    let mut app = meadow(&[(34, 30, 'T'), (35, 32, 'T'), (26, 30, 'S'), (30, 26, 'I')]);
    run(&mut app, MINUTE / 2);
    let room = ledger(app.world(), 1).room;
    let full: Vec<(Good, i32)> = Good::ALL.iter().map(|&g| (g, room)).collect();
    grant(&mut app, &full);
    run(&mut app, MINUTE);
    for (id, _, s, _) in settlers(app.world_mut()) {
        assert!(s.load.is_none(), "{id} still holds {:?}", s.load);
        assert!(s.wait.is_some() || s.errand != Errand::Idle, "{id} idles: {s:?}");
    }
    let l = ledger(app.world(), 1);
    assert!(l.resting.iter().any(|r| matches!(r.1, Wait::Full(_))), "{l:?}");
    // Room again: back to work, unasked.
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Food, 100)]);
    until(&mut app, 60, "wood comes in again", |w| get::<Treasury>(w, 1).unwrap().0.get(Good::Wood) > 0);
}

#[test]
fn grain_is_carried_to_the_mill_and_flour_to_the_oven() {
    let mut app = meadow(&[(40, 40, 'T')]);
    grant(&mut app, &EVERYTHING);
    raise(&mut app, BuildingKind::Farm, 5, 0);
    raise(&mut app, BuildingKind::Mill, 5, 6);
    let mill = find(app.world_mut(), BuildingKind::Mill).unwrap().0;
    grant(&mut app, &[(Good::Grain, 60)]);
    run(&mut app, MINUTE / 4);
    let l = ledger(app.world(), 1);
    assert!(l.held_up.contains(&(mill, Wait::NeedsWorks(BuildingKind::Bakery))), "a mill with no bakery says so: {l:?}");
    grant(&mut app, &EVERYTHING);
    let bakery = raise(&mut app, BuildingKind::Bakery, 0, 6);
    let carried = |good: Good| move |w: &mut World| settlers(w).iter().any(|s| s.2.load.is_some_and(|l| l.0 == good) && s.2.calling == Calling::Craft);
    until(&mut app, 60, "somebody carries grain or it is there", carried(Good::Flour));
    until(&mut app, 90, "somebody carries bread", carried(Good::Food));
    // Halted, the oven keeps its flour and says why it is cold.
    ask(&mut app, C::Halt { building: bakery, paused: true }).unwrap();
    run(&mut app, 40);
    assert!(ledger(app.world(), 1).held_up.contains(&(bakery, Wait::Halted)));
}

#[test]
fn two_bushels_go_further_as_bread() {
    let food_after = |chain: bool| {
        let mut app = meadow(&[]);
        grant(&mut app, &EVERYTHING);
        grant(&mut app, &EVERYTHING);
        if chain {
            raise(&mut app, BuildingKind::Farm, 5, 0);
            raise(&mut app, BuildingKind::Mill, 5, 6);
            raise(&mut app, BuildingKind::Bakery, 0, 6);
            let farm = find(app.world_mut(), BuildingKind::Farm).unwrap().0;
            ask(&mut app, C::Demolish { buildings: vec![farm] }).unwrap();
        }
        get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Grain, 200)]);
        let was = settlers(app.world_mut()).len() as i32;
        run(&mut app, 3 * MINUTE);
        let s = stock(&app);
        let shops: i32 = app.world_mut().query::<&Workshop>().iter(app.world()).map(|w| w.input.get(Good::Grain) + w.input.get(Good::Flour) * 2 + w.output).sum();
        s.get(Good::Food) + s.get(Good::Grain) + s.get(Good::Flour) + shops + was * 2 * 3
    };
    let (raw, bread) = (food_after(false), food_after(true));
    assert!(bread > raw + 80, "raw {raw}, bread {bread}");
}

#[test]
fn a_field_is_cut_only_when_ripe_and_hands_bring_it_on() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    let farm = raise(&mut app, BuildingKind::Farm, 5, 0);
    let mut last = *get::<Field>(app.world(), farm).unwrap();
    let mut seasons = 0;
    for _ in 0..5 * MINUTE {
        run(&mut app, 1);
        let f = *get::<Field>(app.world(), farm).unwrap();
        assert!(f.crop >= last.crop || last.ripe, "cut green: {last:?} then {f:?}");
        seasons += i32::from(f.ripe && !last.ripe);
        last = f;
    }
    assert!((2..=5).contains(&seasons), "{seasons} harvests in five minutes");
}

/// Seconds until a new plot is first ripe, with nobody to tend it.
fn first_harvest(kind: BuildingKind, wheel: bool) -> u64 {
    let mut app = meadow(&[(37, 24, '='), (38, 24, '='), (37, 25, '='), (38, 25, '=')]);
    grant(&mut app, &EVERYTHING);
    if wheel {
        raise(&mut app, BuildingKind::Farm, 0, -7);
        raise(&mut app, BuildingKind::Noria, 6, -4);
    }
    let plot = {
        let at = plot(&mut app, kind, 5, 2);
        ask(&mut app, C::Build { kind, at, facing: 0 }).unwrap();
        let here = move |w: &mut World| w.query::<(&GameId, &Building)>().iter(w).find(|(_, b)| b.kind == kind && b.at == at).map(|(id, b)| (id.0, b.standing()));
        until(&mut app, 240, "the plot stands", |w| here(w).is_some_and(|p| p.1));
        here(app.world_mut()).unwrap().0
    };
    ask(&mut app, C::SetLabour { shares: [0, 1, 0, 0, 0] }).unwrap();
    until(&mut app, 900, "it is ripe", |w| get::<Field>(w, plot).unwrap().ripe) / TICKS_PER_SECOND
}

#[test]
fn an_orchard_bears_untended_and_a_water_wheel_brings_it_on() {
    let (dry, wet) = (first_harvest(BuildingKind::Orchard, false), first_harvest(BuildingKind::Orchard, true));
    assert!(wet * 100 < dry * 85, "dry {dry} s, watered {wet} s");
}

#[test]
fn fruit_is_picked_ripe_and_counts_as_a_dish() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    let plot = raise(&mut app, BuildingKind::Orchard, 5, 0);
    assert!(get::<Field>(app.world(), plot).unwrap().young);
    let mut last = *get::<Field>(app.world(), plot).unwrap();
    let mut picked = false;
    for _ in 0..12 * MINUTE {
        run(&mut app, 1);
        if stock(&app).get(Good::Food) < 60 {
            grant(&mut app, &[(Good::Food, 40)]);
        }
        let f = *get::<Field>(app.world(), plot).unwrap();
        assert!(f.crop >= last.crop || last.ripe, "picked green: {last:?} then {f:?}");
        last = f;
        let now = app.world().resource::<Tick>().0;
        picked |= get::<Table>(app.world(), 1).unwrap().has(mood::Dish::Fruit, now);
        if picked && !f.young {
            return;
        }
    }
    panic!("no fruit came to the table: {last:?}");
}

#[test]
fn a_building_is_paid_in_goods_carried_to_it_and_called_off_whole() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    let keep = find(app.world_mut(), BuildingKind::Keep).unwrap().1.at;
    let before = stock(&app);
    ask(&mut app, C::Build { kind: BuildingKind::Barracks, at: keep.step(12, 0), facing: 0 }).unwrap();
    assert_eq!(stock(&app).get(Good::Wood), before.get(Good::Wood), "nothing is taken before it is carried");
    until(&mut app, 60, "timber on a shoulder", |w| settlers(w).iter().any(|s| s.2.load.is_some_and(|l| l.0 == Good::Wood)));
    until(&mut app, 60, "it rises", |w| find(w, BuildingKind::Barracks).unwrap().1.state == BuildState::Rising);
    let id = find(app.world_mut(), BuildingKind::Barracks).unwrap().0;
    ask(&mut app, C::Cancel { building: id, whole: false }).unwrap();
    // What was still on the way is carried home again.
    until(&mut app, 60, "every plank is back", |w| get::<Treasury>(w, 1).unwrap().0.get(Good::Wood) >= before.get(Good::Wood));
    assert!(settlers(app.world_mut()).iter().all(|s| s.2.load.is_none_or(|l| l.0 != Good::Stone)));
}

#[test]
fn a_keep_is_raised_higher_while_it_still_serves() {
    let mut app = meadow(&[(40, 30, 'T')]);
    grant(&mut app, &EVERYTHING);
    let keep = find(app.world_mut(), BuildingKind::Keep).unwrap().0;
    let (room, hp) = (ledger(app.world(), 1).room, *get::<Health>(app.world(), keep).unwrap());
    ask(&mut app, C::Upgrade { building: keep }).unwrap();
    until(&mut app, 240, "the second storey stands", |w| get::<Building>(w, keep).unwrap().level == 2);
    run(&mut app, 8);
    assert!(ledger(app.world(), 1).room > room);
    let now = *get::<Health>(app.world(), keep).unwrap();
    assert!(now.max > hp.max && now.hp == now.max, "{now:?}");
}

#[test]
fn builders_mend_what_is_broken_for_part_of_its_price() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    let house = raise(&mut app, BuildingKind::House, 5, 0);
    let before = stock(&app).get(Good::Wood);
    let max = get::<Health>(app.world(), house).unwrap().max;
    get_mut::<Health>(app.world_mut(), house).unwrap().hp = max / 4;
    until(&mut app, 120, "the house is whole", |w| get::<Health>(w, house).unwrap().hp == max);
    let price = structures::price_at(BuildingKind::House, 1).get(Good::Wood);
    let spent = before - stock(&app).get(Good::Wood);
    assert!(spent > 0 && spent <= price / 2, "{spent} of {price}");
}

#[test]
fn nobody_walks_away_from_a_wall_he_is_building() {
    let mut app = begin(generated(4, Theatre::ALL[0], 2), 1);
    let mut steward = Steward::new(1, Layout::Master);
    let mut at_it: HashMap<u64, u64> = HashMap::new();
    let mut worked = 0;
    for _ in 0..8 * 60 * TICKS_PER_SECOND {
        let w = app.world_mut();
        steward.think(w);
        step(w);
        let now = settlers(w);
        for (id, _, s, _) in &now {
            let Some(&site) = at_it.get(id) else { continue };
            worked += 1;
            let done = get::<Raising>(w, site).is_none();
            assert!(done || s.calling == Calling::Building, "{id} left {site} for {:?}", s.calling);
        }
        let busy = |s: &Settler| s.calling == Calling::Building && s.errand == Errand::Working && s.wait.is_none();
        at_it = now.iter().filter(|(.., s, _)| busy(s)).map(|(id, _, s, _)| (*id, s.work)).collect();
    }
    assert!(worked > 1000, "nobody built anything: {worked}");
}

#[test]
fn townsmen_walk_to_the_hall_and_men_walk_out_one_by_one() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &EVERYTHING);
    let hall = raise(&mut app, BuildingKind::Barracks, 6, 0);
    let kind = CompanyKind::Sergeants;
    grant(&mut app, &[(Good::Arms, 24)]);
    let people = settlers(app.world_mut()).len() as i32;
    let old: Vec<u64> = app.world_mut().query_filtered::<&GameId, With<Company>>().iter(app.world()).map(|i| i.0).collect();
    ask(&mut app, C::Raise { at: hall, kind, count: 1 }).unwrap();
    until(&mut app, 30, "somebody walks to the hall", |w| settlers(w).iter().any(|s| matches!(s.2.errand, Errand::Enlisting { .. })));
    let new = |w: &mut World| w.query::<(&GameId, &Company)>().iter(w).map(|(i, _)| i.0).find(|i| !old.contains(i));
    until(&mut app, 60, "the first man steps out", |w| new(w).is_some());
    let company = new(app.world_mut()).unwrap();
    assert!(commands::men_of(app.world(), company).len() <= 2, "they came all at once");
    // Half raised, it takes orders already.
    let men = i32::from(company_def(kind).men);
    until(&mut app, 90, "the company is whole", |w| commands::men_of(w, company).len() as i32 == men);
    run(&mut app, 100);
    assert!(get::<Yard>(app.world(), hall).unwrap().queue.is_empty());
    let left = settlers(app.world_mut()).iter().filter(|s| !matches!(s.2.errand, Errand::Enlisting { .. })).count() as i32;
    let beds = ledger(app.world(), 1).beds;
    assert!(left <= (people - labour::recruits_for(kind, men) + 8).min(beds), "nobody was taken: {people} then {left}");
}

#[test]
fn men_still_arming_find_no_room_in_a_company_joined_full_and_make_their_own() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &EVERYTHING);
    let hall = raise(&mut app, BuildingKind::Barracks, 6, 0);
    let kind = CompanyKind::Sergeants;
    let whole = usize::from(company_def(kind).men);
    grant(&mut app, &[(Good::Arms, 24)]);
    let old: Vec<u64> = app.world_mut().query_filtered::<&GameId, With<Company>>().iter(app.world()).map(|i| i.0).collect();
    ask(&mut app, C::Raise { at: hall, kind, count: 1 }).unwrap();
    let ours = |w: &mut World| -> Vec<u64> {
        let mut all: Vec<_> = w.query_filtered::<&GameId, With<Company>>().iter(w).map(|i| i.0).filter(|i| !old.contains(i)).collect();
        all.sort_unstable();
        all
    };
    until(&mut app, 120, "half of them are out", |w| ours(w).first().is_some_and(|&c| commands::men_of(w, c).len() == whole / 2));
    let first = ours(app.world_mut())[0];
    let at = get::<Route>(app.world(), first).unwrap().anchor;
    let mut rest = companies::COMPANY_MAX - whole / 2;
    while rest > 0 {
        let more = rest.min(whole);
        let other = setup::raise_company(app.world_mut(), 1, kind, more, at, 0);
        ask(&mut app, C::Merge { into: first, from: vec![other] }).unwrap();
        rest -= more;
    }
    until(&mut app, 90, "the hall is empty", |w| get::<Yard>(w, hall).unwrap().queue.is_empty());
    let sizes: Vec<usize> = ours(app.world_mut()).iter().map(|&c| commands::men_of(app.world(), c).len()).collect();
    assert_eq!(sizes.iter().sum::<usize>(), companies::COMPANY_MAX + whole - whole / 2, "{sizes:?}");
}

#[test]
fn a_hall_does_not_wait_for_a_recruit_who_has_no_way_there() {
    let water: Vec<_> = (0..60).map(|y| (46, y, '~')).collect();
    let mut app = meadow(&water);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &EVERYTHING);
    let hall = raise(&mut app, BuildingKind::Barracks, 6, 0);
    grant(&mut app, &[(Good::Arms, 24)]);
    // Those over the water are nearer to the hall than the rest.
    for (n, s) in settlers(app.world_mut()).into_iter().enumerate() {
        let at = if n < 3 { Tile::new(48, 28 + n as i32) } else { Tile::new(6, 20 + n as i32) };
        get_mut::<Body>(app.world_mut(), s.0).unwrap().pos = at.centre();
    }
    ask(&mut app, C::Raise { at: hall, kind: CompanyKind::Sergeants, count: 1 }).unwrap();
    until(&mut app, 120, "a company under arms", |w| get::<Yard>(w, hall).unwrap().queue.is_empty());
}

#[test]
fn trees_over_the_water_do_not_hide_those_that_can_be_walked_to() {
    let water = (0..60).map(|y| (38, y, '~'));
    let beyond = (0..16).map(|k| (39 + k % 2, 23 + k, 'T'));
    let ashore = (0..4).map(|k| (8, 26 + k * 2, 'T'));
    let put: Vec<_> = water.chain(beyond).chain(ashore).collect();
    let mut app = meadow(&put);
    let trees = |w: &mut World| -> i32 { w.query::<&Node>().iter(w).filter(|n| n.kind == NodeKind::Timber).map(|n| n.left).sum() };
    let before = trees(app.world_mut());
    run(&mut app, 2 * MINUTE);
    assert!(trees(app.world_mut()) < before, "nobody felled a tree");
}

#[test]
fn a_company_called_off_sends_its_recruits_home_and_gives_back_the_price() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &EVERYTHING);
    let hall = raise(&mut app, BuildingKind::Barracks, 6, 0);
    grant(&mut app, &[(Good::Arms, 24)]);
    run(&mut app, 100);
    let gold = stock(&app).get(Good::Arms);
    let people = settlers(app.world_mut()).len();
    ask(&mut app, C::Raise { at: hall, kind: CompanyKind::Sergeants, count: 1 }).unwrap();
    until(&mut app, 60, "a recruit is inside", |w| settlers(w).iter().any(|s| s.3));
    ask(&mut app, C::CancelRaise { at: hall, index: 0 }).unwrap();
    until(&mut app, 20, "all back at work", |w| settlers(w).iter().all(|s| !s.3 && !matches!(s.2.errand, Errand::Enlisting { .. })));
    assert!(settlers(app.world_mut()).len() + 1 >= people);
    assert!(stock(&app).get(Good::Arms) + 1 >= gold, "arms kept");
}

#[test]
fn the_bell_brings_everyone_in_and_lets_them_out_again() {
    let mut app = meadow(&[(36, 30, 'T'), (24, 30, 'S')]);
    run(&mut app, MINUTE / 2);
    ask(&mut app, C::Alarm { on: true }).unwrap();
    until(&mut app, 30, "all inside", |w| settlers(w).iter().all(|s| s.3));
    assert!(settlers(app.world_mut()).iter().all(|s| s.2.load.is_none()));
    ask(&mut app, C::Alarm { on: false }).unwrap();
    until(&mut app, 10, "all out", |w| settlers(w).iter().all(|s| !s.3));
    until(&mut app, 60, "back at work", |w| settlers(w).iter().filter(|s| s.2.errand == Errand::Working).count() > 3);
}

#[test]
fn a_pinned_man_stays_at_his_work_and_is_freed_when_it_ends() {
    let mut app = meadow(&[(36, 30, 'T'), (24, 30, 'S'), (36, 31, 'T')]);
    run(&mut app, 100);
    let who = settlers(app.world_mut()).iter().find(|s| s.2.calling != Calling::Rock).unwrap().0;
    let rock = app.world_mut().query::<(&GameId, &Node)>().iter(app.world()).find(|n| n.1.kind == NodeKind::Stone).unwrap().0.0;
    ask(&mut app, C::Assign { settlers: vec![who], work: rock }).unwrap();
    // The board may want no digger at all, and he digs on.
    ask(&mut app, C::SetLabour { shares: [1, 1, 0, 0, 0] }).unwrap();
    for _ in 0..20 {
        run(&mut app, 100);
        let s = settlers(app.world_mut()).into_iter().find(|s| s.0 == who).unwrap().2;
        assert!(s.pinned && s.calling == Calling::Rock && s.work == rock, "{s:?}");
    }
    get_mut::<Node>(app.world_mut(), rock).unwrap().left = 1;
    until(&mut app, 60, "he is free", |w| settlers(w).iter().find(|s| s.0 == who).is_some_and(|s| !s.2.pinned));
}

#[test]
fn hard_rule_empties_a_town_and_kind_rule_fills_it() {
    let mut app = meadow(&[]);
    let start = settlers(app.world_mut()).len();
    ask(&mut app, C::SetPolicy { ration: Ration::None, tax: Tax::Heavy }).unwrap();
    until(&mut app, 180, "people leave", |w| settlers(w).len() < start);
    // Somebody always stays, or there would be nothing left to mend.
    run(&mut app, 5 * MINUTE);
    assert_eq!(settlers(app.world_mut()).len() as i32, labour::LAST_HANDS);
    grant(&mut app, &[(Good::Food, 300)]);
    ask(&mut app, C::SetPolicy { ration: Ration::Double, tax: Tax::None }).unwrap();
    until(&mut app, 360, "people come", |w| settlers(w).len() as i32 > labour::LAST_HANDS + 2);
}

#[test]
fn a_walled_in_town_says_there_is_no_way_out() {
    let mut app = meadow(&[(45, 30, 'T'), (45, 31, 'T')]);
    grant(&mut app, &EVERYTHING);
    let at = find(app.world_mut(), BuildingKind::Keep).unwrap().1.at;
    let ring = vec![at.step(-6, -6), at.step(9, -6), at.step(9, 9), at.step(-6, 9), at.step(-6, -6)];
    ask(&mut app, C::Draw { kind: BuildingKind::Palisade, corners: ring, thick: 1, level: 1, towers: false }).unwrap();
    until(&mut app, 420, "the ring is closed", |w| w.query::<&Raising>().iter(w).count() == 0);
    let mut watch = Watch::default();
    for _ in 0..MINUTE {
        run(&mut app, 1);
        if app.world().resource::<Tick>().0 % 4 == 1 {
            watch.look(app.world_mut());
        }
    }
    assert!(watch.worst <= 30, "{}: {}", watch.worst, watch.who);
}

#[test]
fn a_site_beside_a_walled_in_store_is_served_from_another() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    let keep = find(app.world_mut(), BuildingKind::Keep).unwrap().1.at;
    let id = raise(&mut app, BuildingKind::Store, 14, 0);
    let shut = get::<Building>(app.world(), id).unwrap().at;
    let ring = vec![shut.step(-2, -2), shut.step(5, -2), shut.step(5, 5), shut.step(-2, 5), shut.step(-2, -2)];
    ask(&mut app, C::Draw { kind: BuildingKind::Palisade, corners: ring, thick: 1, level: 1, towers: false }).unwrap();
    until(&mut app, 420, "the ring is closed", |w| w.query::<&Raising>().iter(w).count() == 0);
    let at = shut.step(8, 1);
    assert!(dist2(at.centre(), shut.centre()) < dist2(at.centre(), keep.centre()));
    ask(&mut app, C::Build { kind: BuildingKind::House, at, facing: 0 }).unwrap();
    until(&mut app, 240, "the house stands", standing(BuildingKind::House));
}

#[test]
fn a_wall_is_taken_down_in_one_order() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    let keep = find(app.world_mut(), BuildingKind::Keep).unwrap();
    let from = keep.1.at.step(-4, 9);
    let line = |to: Tile| C::Draw { kind: BuildingKind::Palisade, corners: vec![from, to], thick: 1, level: 1, towers: false };
    ask(&mut app, line(from.step(5, 0))).unwrap();
    until(&mut app, 240, "the palisade stands", |w| w.query::<&Raising>().iter(w).count() == 0);
    ask(&mut app, line(from.step(9, 0))).unwrap();
    let fence = |app: &mut App| -> Vec<u64> {
        let mut all = app.world_mut().query::<(&GameId, &Building)>();
        all.iter(app.world()).filter(|(_, b)| b.kind == BuildingKind::Palisade).map(|(id, _)| id.0).collect()
    };
    let mut buildings = fence(&mut app);
    assert_eq!(buildings.len(), 10, "six stand and four are drawn");
    let back: i32 = buildings.iter().map(|&id| commands::recovers(app.world(), id).get(Good::Wood)).sum();
    let before = stock(&app).get(Good::Wood);
    // The Keep among them stays, and does not save the rest.
    buildings.push(keep.0);
    ask(&mut app, C::Demolish { buildings }).unwrap();
    assert!(fence(&mut app).is_empty());
    assert!(back > 0 && stock(&app).get(Good::Wood) >= before + back);
    assert!(find(app.world_mut(), BuildingKind::Keep).is_some());
    let cried = app.world().resource::<Chronicle>().0.iter().any(|e| matches!(e, saladin_protocol::Event::Razed { .. }));
    assert!(!cried, "nobody is told that he lost what he took down himself");
    assert_eq!(ask(&mut app, C::Demolish { buildings: vec![keep.0] }), Err(Why::WrongKind));
}

#[test]
fn a_glut_sells_for_less_and_the_price_comes_back() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &EVERYTHING);
    raise(&mut app, BuildingKind::Store, 0, 6);
    raise(&mut app, BuildingKind::Market, 6, 0);
    ask(&mut app, C::SetLabour { shares: [0, 0, 0, 0, 0] }).ok();
    grant(&mut app, &[(Good::Iron, 400)]);
    let sell = |app: &mut App| {
        let before = stock(app).get(Good::Gold);
        ask(app, C::Trade { sell: Good::Iron, amount: 50, buy: Good::Gold }).unwrap();
        stock(app).get(Good::Gold) - before
    };
    let prices: Vec<i32> = (0..5).map(|_| sell(&mut app)).collect();
    assert!(prices[4] < prices[0], "{prices:?}");
    run(&mut app, 4 * MINUTE);
    let later = sell(&mut app);
    assert!(later > prices[4], "{prices:?} then {later}");
}

/// Meadow to the west and the sea to the east, with `put` drawn over both.
fn coast(put: &[(usize, usize, char)]) -> App {
    let sea = (0..60).flat_map(|y| (40..60).map(move |x| (x, y, '~')));
    meadow(&sea.chain(put.iter().copied()).collect::<Vec<_>>())
}

fn away_from_work(app: &mut App) {
    ask(app, C::SetLabour { shares: [0, 0, 0, 0, 1] }).unwrap();
}

#[test]
fn a_store_that_falls_takes_its_share_and_one_pulled_down_does_not() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    let store = raise(&mut app, BuildingKind::Store, 5, 0);
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Stone, 350), (Good::Iron, 70), (Good::Gold, 90)]);
    // The Keep holds 400 of the 700.
    commands::raze(app.world_mut(), store);
    let left = stock(&app);
    assert_eq!((left.get(Good::Stone), left.get(Good::Iron), left.get(Good::Gold)), (200, 40, 90));
    grant(&mut app, &EVERYTHING);
    let store = raise(&mut app, BuildingKind::Store, 5, 0);
    let before = stock(&app).get(Good::Stone);
    ask(&mut app, C::Demolish { buildings: vec![store] }).unwrap();
    assert!(stock(&app).get(Good::Stone) >= before);
}

/// A fishery on the shore with three to man it, and `put` drawn on the sea.
fn fishery(put: &[(usize, usize, char)]) -> (App, u64) {
    let mut app = coast(put);
    grant(&mut app, &EVERYTHING);
    let id = raise(&mut app, BuildingKind::Fishery, 9, 0);
    ask(&mut app, C::SetLabour { shares: [1, 0, 0, 0, 0] }).unwrap();
    (app, id)
}

fn boats(w: &mut World) -> Vec<(u64, V2, Voyage)> {
    let voyage = |s: &(u64, V2, Settler, bool)| if let Errand::Afloat(trip) = s.2.errand { Some((s.0, s.1, trip)) } else { None };
    settlers(w).iter().filter_map(voyage).collect()
}

fn schools(app: &mut App) -> Vec<i32> {
    let mut all: Vec<_> = app.world_mut().query::<(&GameId, &Node)>().iter(app.world()).map(|(id, n)| (id.0, n.left)).collect();
    all.sort_unstable();
    all.into_iter().map(|n| n.1).collect()
}

/// Food landed in so many minutes, after the boats have found their stride.
fn landed(app: &mut App, minutes: u64) -> u64 {
    let gathered = |app: &App| get::<Tally>(app.world(), 1).unwrap().gathered;
    // Stores with room in them, or nobody would put out.
    let live = |app: &mut App, minutes: u64| {
        for _ in 0..minutes * 6 {
            get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Food, 100), (Good::Wood, 100)]);
            run(app, MINUTE / 6);
        }
    };
    live(app, 1);
    let before = gathered(app);
    live(app, minutes);
    gathered(app) - before
}

#[test]
fn three_boats_row_to_a_school_cast_and_carry_their_catch_to_the_store() {
    let (mut app, id) = fishery(&[(50, 30, 'F'), (52, 34, 'F')]);
    until(&mut app, 60, "three boats at the school", |w| boats(w).iter().filter(|b| b.2.leg == Leg::Netting).count() == 3);
    let mut at: Vec<V2> = boats(app.world_mut()).iter().map(|b| b.1).collect();
    assert!(at.iter().all(|p| p.x > 46), "far out: {at:?}");
    at.dedup();
    assert_eq!(at.len(), 3, "no two in one place");
    let sailor = boats(app.world_mut())[0].0;
    until(&mut app, 60, "a catch on a shoulder, ashore", |w| {
        settlers(w).iter().any(|s| s.0 == sailor && matches!(s.2.errand, Errand::Hauling { .. }) && s.2.load == Some((Good::Food, 12)))
    });
    assert!(boats(app.world_mut()).iter().all(|b| b.0 != sailor));
    until(&mut app, 60, "him out again", |w| boats(w).iter().any(|b| b.0 == sailor));
    assert_eq!(settlers(app.world_mut()).iter().filter(|s| s.2.work == id).count(), 3);
}

#[test]
fn boats_keep_clear_of_one_another() {
    let (mut app, _) = fishery(&[(50, 30, 'F'), (52, 34, 'F')]);
    let mut most = 0;
    for _ in 0..2 * MINUTE {
        run(&mut app, 1);
        for leg in [Leg::Out, Leg::Netting] {
            let there: Vec<V2> = boats(app.world_mut()).iter().filter(|b| b.2.leg == leg).map(|b| b.1).collect();
            most = most.max(there.len());
            for (n, a) in there.iter().enumerate() {
                assert!(there[..n].iter().all(|b| saladin_sim::dist2(*a, *b) > 3), "{leg:?}: {there:?}");
            }
        }
    }
    assert_eq!(most, 3);
}

#[test]
fn a_near_school_feeds_more_than_a_far_one_and_empty_water_nobody() {
    let near = landed(&mut fishery(&[(43, 28, 'F'), (43, 32, 'F')]).0, 5);
    let far = landed(&mut fishery(&[(54, 27, 'F'), (54, 33, 'F')]).0, 5);
    assert!(near > 5 * 50 && near * 10 > far * 12, "{near} near by, {far} far out");
    let (mut app, id) = fishery(&[]);
    assert_eq!(landed(&mut app, 1), 0);
    assert!(ledger(app.world(), 1).held_up.contains(&(id, Wait::NoDeposit(NodeKind::Fish))));
}

#[test]
fn a_school_is_let_be_while_it_is_thin_and_breeds_again() {
    let (mut app, id) = fishery(&[(44, 30, 'F')]);
    landed(&mut app, 5);
    let mut least = i32::MAX;
    for n in 0..4 * MINUTE {
        if n % 200 == 0 {
            get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Food, 100)]);
        }
        run(&mut app, 1);
        least = least.min(schools(&mut app)[0]);
    }
    assert!((30..70).contains(&least), "fished down to {least}");
    assert!(landed(&mut app, 4) > 4 * 25, "and feeds them for good");
    ask(&mut app, C::Demolish { buildings: vec![id] }).unwrap();
    until(&mut app, 420, "a full school", |w| w.query::<&Node>().iter(w).all(|n| n.left == n.cap));
}

#[test]
fn boats_come_home_when_the_bell_rings_or_an_enemy_ship_comes() {
    let (mut app, _) = fishery(&[(52, 30, 'F')]);
    until(&mut app, 60, "a net down", |w| boats(w).iter().any(|b| b.2.leg == Leg::Netting));
    ask(&mut app, C::Alarm { on: true }).unwrap();
    run(&mut app, 4);
    assert!(boats(app.world_mut()).iter().all(|b| b.2.leg == Leg::Home));
    until(&mut app, 30, "everybody ashore and indoors", |w| settlers(w).iter().all(|s| s.3));
    ask(&mut app, C::Alarm { on: false }).unwrap();
    until(&mut app, 60, "boats out again", |w| boats(w).iter().any(|b| b.1.x > 48));
    let galley = setup::raise_company(app.world_mut(), 2, CompanyKind::Galley, 1, Tile::new(56, 36).centre(), 0);
    until(&mut app, 30, "none out there", |w| boats(w).is_empty());
    run(&mut app, 20 * TICKS_PER_SECOND);
    assert!(boats(app.world_mut()).is_empty(), "nobody sets out while she lies there");
    for (id, _) in commands::men_of(app.world(), galley) {
        despawn(app.world_mut(), id);
    }
    despawn(app.world_mut(), galley);
    until(&mut app, 60, "boats out once she is gone", |w| !boats(w).is_empty());
}

#[test]
fn whoever_is_out_in_a_boat_rows_home_first_whatever_is_asked_of_them() {
    let (mut app, id) = fishery(&[(52, 30, 'F'), (52, 33, 'F')]);
    let out = |app: &mut App| {
        until(app, 60, "three far out", |w| boats(w).iter().filter(|b| b.1.x > 50).count() == 3);
        boats(app.world_mut()).iter().map(|b| b.0).collect::<Vec<u64>>()
    };
    let crew = out(&mut app);
    ask(&mut app, C::Release { settlers: crew.clone() }).unwrap();
    let home = |w: &mut World| boats(w).iter().all(|b| b.2.leg == Leg::Home || !crew.contains(&b.0));
    assert!(home(app.world_mut()));
    until(&mut app, 30, "them on dry ground", |w| boats(w).iter().all(|b| b.1.x < 52));
    out(&mut app);
    // Their fishery falls behind them.
    ask(&mut app, C::Demolish { buildings: vec![id] }).unwrap();
    until(&mut app, 40, "all of them ashore", |w| boats(w).is_empty());
    assert_eq!(settlers(app.world_mut()).iter().filter(|s| s.2.work == id).count(), 0);
}

#[test]
fn hunters_leave_the_herd_for_a_new_field_or_boat() {
    let herds = [(25, 24, 'H'), (27, 24, 'H'), (29, 24, 'H'), (31, 24, 'H')];
    for (kind, dx, places) in [(BuildingKind::Fishery, 9, 3), (BuildingKind::Farm, 5, 3)] {
        let mut app = coast(&[&herds[..], &[(46, 30, 'F')]].concat());
        grant(&mut app, &EVERYTHING);
        let id = raise(&mut app, kind, dx, 0);
        get_mut::<Building>(app.world_mut(), id).unwrap().state = BuildState::Rubble;
        get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Food, 60)]);
        ask(&mut app, C::SetLabour { shares: [1, 0, 0, 0, 0] }).unwrap();
        let hunting = |w: &mut World| -> Vec<u64> {
            settlers(w).iter().filter(|s| get::<Node>(w, s.2.work).is_some()).map(|s| s.0).collect()
        };
        until(&mut app, 60, "a hunt", |w| hunting(w).len() >= 6);
        let hunters = hunting(app.world_mut());
        // Nobody idle is left to fill the new place in their stead.
        for (id, ..) in settlers(app.world_mut()).into_iter().filter(|s| !hunters.contains(&s.0)) {
            despawn(app.world_mut(), id);
        }
        get_mut::<Building>(app.world_mut(), id).unwrap().state = BuildState::Standing;
        until(&mut app, 60, "hunters at the new place", |w| {
            let there: Vec<u64> = settlers(w).iter().filter(|s| s.2.work == id).map(|s| s.0).collect();
            there.len() == places && there.iter().any(|s| hunters.contains(s))
        });
        assert!(app.world_mut().query::<&Node>().iter(app.world()).any(|n| n.kind == NodeKind::Herd && n.left > 0));
    }
}

#[test]
fn pitch_is_drawn_until_the_seep_is_dry_and_then_the_works_say_so() {
    let mut app = meadow(&[(38, 30, 'P')]);
    grant(&mut app, &EVERYTHING);
    let works = raise(&mut app, BuildingKind::PitchWorks, 6, 3);
    until(&mut app, 120, "pitch in the stores", |w| get::<Treasury>(w, 1).unwrap().0.get(Good::Pitch) > 0);
    let seep = app.world_mut().query::<(&GameId, &Node)>().iter(app.world()).next().unwrap().0.0;
    get_mut::<Node>(app.world_mut(), seep).unwrap().left = 0;
    until(&mut app, 60, "the works stand still and say why", |w| {
        ledger(w, 1).held_up.contains(&(works, Wait::NoDeposit(NodeKind::Pitch)))
    });
}

#[test]
fn a_barge_is_launched_on_the_water() {
    let mut app = coast(&[]);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &EVERYTHING);
    let harbour = raise(&mut app, BuildingKind::Harbour, 8, 0);
    ask(&mut app, C::Raise { at: harbour, kind: CompanyKind::Barge, count: 1 }).unwrap();
    let hull = |w: &mut World| w.query::<(&Body, &Soldier)>().iter(w).find(|b| b.1.kind == CompanyKind::Barge).map(|b| b.0.pos);
    until(&mut app, 120, "the hull floats", |w| hull(w).is_some());
    let at = hull(app.world_mut()).unwrap();
    assert!(app.world().resource::<Map>().point_clear(Domain::Sea, at), "launched on dry land at {at:?}");
}

#[test]
fn a_battered_company_is_filled_up_at_a_store_and_pays_for_it() {
    let mut app = meadow(&[]);
    grant(&mut app, &[(Good::Food, 200), (Good::Wood, 200), (Good::Arms, 40), (Good::Gold, 200)]);
    let (company, kind) = app.world_mut().query::<(&GameId, &Company)>().iter(app.world()).map(|(i, c)| (i.0, c.kind)).next().unwrap();
    let whole = commands::men_of(app.world(), company).len();
    for (id, _) in commands::men_of(app.world(), company).into_iter().take(5) {
        let e = entity(app.world(), id).unwrap();
        app.world_mut().despawn(e);
    }
    away_from_work(&mut app);
    let before = stock(&app);
    ask(&mut app, C::Refill { companies: vec![company], on: true }).unwrap();
    until(&mut app, 60, "the ranks are full", |w| commands::men_of(w, company).len() == whole);
    let after = stock(&app);
    let paid: i32 = Good::ALL.iter().map(|&g| (before.get(g) - after.get(g)).max(0)).sum();
    let price: i32 = company_def(kind).price.0.iter().sum();
    assert!(paid > 0 && paid < price, "{paid} for five men of a company at {price}");
}

#[test]
fn nobody_mends_under_the_eyes_of_the_enemy() {
    let mut rows = vec![vec!['.'; 60]; 60];
    (rows[30][20], rows[30][50]) = ('1', '2');
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    let mut app = begin(Arc::new(GameMap::from_ascii(&art.join("\n"))), 2);
    grant(&mut app, &EVERYTHING);
    let house = raise(&mut app, BuildingKind::House, 5, 0);
    let max = get::<Health>(app.world(), house).unwrap().max;
    let near = get::<Building>(app.world(), house).unwrap().centre().add(V2::new(fx!("9"), fx!("0")));
    let foe = setup::raise_company(app.world_mut(), 2, CompanyKind::SpearGuard, 12, near, 0);
    get_mut::<Health>(app.world_mut(), house).unwrap().hp = max / 2;
    run(&mut app, MINUTE / 2);
    assert!(get::<Health>(app.world(), house).unwrap().hp <= max / 2, "mended under their noses");
    give(app.world_mut(), 2, C::Disband { company: foe });
    until(&mut app, 60, "mended once they are gone", |w| get::<Health>(w, house).unwrap().hp == max);
}

#[test]
fn what_the_ghost_promises_is_what_the_town_gets() {
    use saladin_sim::prospect::{Effect, YARD_PCT};
    // Arms made in four minutes by a smithy at `dx` from the Keep.
    let forged = |dx: i32| {
        let mut app = meadow(&[]);
        grant(&mut app, &EVERYTHING);
        raise(&mut app, BuildingKind::Barracks, 0, 6);
        let at = plot(&mut app, BuildingKind::Smithy, dx, 0);
        let said = commands::prospect(app.world(), 1, BuildingKind::Smithy, at, 0);
        grant(&mut app, &EVERYTHING);
        raise(&mut app, BuildingKind::Smithy, dx, 0);
        ask(&mut app, C::SetLabour { shares: [0, 0, 0, 1, 0] }).unwrap();
        let was = stock(&app).get(Good::Arms);
        run(&mut app, 4 * MINUTE);
        (said, stock(&app).get(Good::Arms) - was)
    };
    let (near, far) = (forged(4), forged(15));
    assert!(near.0.contains(&Effect::Yard(YARD_PCT)), "{near:?}");
    assert!(far.0.iter().any(|e| matches!(e, Effect::Carry { tiles, .. } if *tiles > 8)), "{far:?}");
    assert!(near.1 * 100 >= far.1 * (100 + YARD_PCT), "beside the store {}, far off {}", near.1, far.1);
}

#[test]
fn homes_in_reach_of_a_well_are_glad_of_it_and_the_ghost_says_so_first() {
    use saladin_sim::prospect::Effect;
    let mood = |dx: i32| {
        let mut app = meadow(&[]);
        grant(&mut app, &EVERYTHING);
        raise(&mut app, BuildingKind::House, 6, 0);
        let at = plot(&mut app, BuildingKind::Well, dx, 0);
        let said = commands::prospect(app.world(), 1, BuildingKind::Well, at, 0);
        raise(&mut app, BuildingKind::Well, dx, 0);
        run(&mut app, 2 * MINUTE);
        (said, get::<Mood>(app.world(), 1).unwrap().0)
    };
    let (near, far) = (mood(10), mood(-14));
    assert_eq!((near.0, far.0), (vec![Effect::Serves(1)], vec![Effect::Serves(0)]));
    assert_eq!(near.1, far.1 + 10);
}

#[test]
fn a_mood_left_alone_settles_where_it_was_foretold() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    raise(&mut app, BuildingKind::House, 5, 0);
    raise(&mut app, BuildingKind::House, -14, 0);
    raise(&mut app, BuildingKind::Well, 5, 4);
    raise(&mut app, BuildingKind::Barracks, 0, 6);
    grant(&mut app, &EVERYTHING);
    raise(&mut app, BuildingKind::Smithy, 9, 0);
    grant(&mut app, &[(Good::Food, 400)]);
    run(&mut app, 2 * TICKS_PER_SECOND);
    let comfort = systems::comfort(app.world(), 1).expect("felt at every beat");
    assert_eq!((comfort.homes, comfort.served, comfort.smoked), (2, [1, 0, 0, 0], 1));
    let policy = *get::<Policy>(app.world(), 1).unwrap();
    run(&mut app, 2 * MINUTE);
    assert_eq!(get::<Mood>(app.world(), 1).unwrap().0, comfort.mood(policy.ration, policy.tax));
}

#[test]
fn a_great_work_lifts_the_cause_stage_by_stage_and_its_fall_takes_it_back() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    raise(&mut app, BuildingKind::House, 5, 0);
    raise(&mut app, BuildingKind::Shrine, 5, 6);
    let cause = |app: &App| get::<Cause>(app.world(), 1).unwrap().left;
    let before = cause(&app);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &[(Good::Stone, 600), (Good::Wood, 300), (Good::Gold, 500), (Good::Food, 600)]);
    let (one, other) = (plot(&mut app, BuildingKind::GreatWork, -12, 0), plot(&mut app, BuildingKind::GreatWork, 0, -12));
    ask(&mut app, C::Build { kind: BuildingKind::GreatWork, at: one, facing: 0 }).unwrap();
    let second = ask(&mut app, C::Build { kind: BuildingKind::GreatWork, at: other, facing: 0 });
    assert_eq!(second, Err(Why::Place(placement::Fault::OnlyOne)));
    until(&mut app, 60, "builders come", |w| find(w, BuildingKind::GreatWork).unwrap().1.state == BuildState::Rising);
    until(&mut app, 600, "the first stage stands", standing(BuildingKind::GreatWork));
    let id = find(app.world_mut(), BuildingKind::GreatWork).unwrap().0;
    assert_eq!(cause(&app), before + structures::GREAT_CAUSE[0]);
    let seen = systems::great_works(app.world());
    assert!(seen.len() == 1 && seen[0].owner == 1 && seen[0].stage == 1, "{seen:?}");
    commands::raze(app.world_mut(), id);
    assert_eq!(cause(&app), before);
}

#[test]
fn a_feast_costs_food_and_gold_and_cheers_the_town_for_a_while() {
    let run_with = |feast: bool| {
        let mut app = meadow(&[]);
        grant(&mut app, &[(Good::Food, 300), (Good::Gold, 100)]);
        let before = stock(&app);
        if feast {
            ask(&mut app, C::Feast).unwrap();
            assert!(stock(&app).get(Good::Food) < before.get(Good::Food) && stock(&app).get(Good::Gold) < before.get(Good::Gold));
            assert_eq!(ask(&mut app, C::Feast), Err(Why::NotNow));
        }
        run(&mut app, 100 * TICKS_PER_SECOND);
        let during = get::<Mood>(app.world(), 1).unwrap().0;
        run(&mut app, MINUTE);
        (during, get::<Mood>(app.world(), 1).unwrap().0)
    };
    let (feast, plain) = (run_with(true), run_with(false));
    assert!(feast.0 >= plain.0 + 10, "{feast:?} against {plain:?}");
    assert_eq!(feast.1, plain.1, "it does not last");
}

#[test]
fn porters_sell_what_the_stores_can_spare_and_leave_the_rest() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    raise(&mut app, BuildingKind::Store, 0, 6);
    let market = raise(&mut app, BuildingKind::Market, 6, 0);
    let room = ledger(app.world(), 1).room;
    get_mut::<Treasury>(app.world_mut(), 1).unwrap().0 = Goods::of(&[(Good::Wood, room), (Good::Food, 200)]);
    ask(&mut app, C::SetLabour { shares: [0, 0, 0, 1, 0] }).unwrap();
    run(&mut app, 3 * MINUTE);
    let s = stock(&app);
    let kept = room * 7 / 10;
    assert!(s.get(Good::Gold) > 30, "{s:?}");
    assert!((kept - 80..kept + 40).contains(&s.get(Good::Wood)), "{} of {room} left", s.get(Good::Wood));
    until(&mut app, 60, "the market has nothing to do and says so", |w| ledger(w, 1).held_up.contains(&(market, Wait::NoSurplus)));
}

#[test]
fn a_greater_smithy_goes_on_working_as_it_is_raised_and_sends_men_out_in_mail() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &EVERYTHING);
    let hall = raise(&mut app, BuildingKind::Barracks, 0, 6);
    let smithy = raise(&mut app, BuildingKind::Smithy, 5, 0);
    grant(&mut app, &EVERYTHING);
    ask(&mut app, C::Upgrade { building: smithy }).unwrap();
    let mut watch = Watch::default();
    for _ in 0..4 * MINUTE {
        run(&mut app, 1);
        watch.look(app.world_mut());
    }
    assert!(watch.worst <= 30, "{}: {}", watch.worst, watch.who);
    assert_eq!(get::<Building>(app.world(), smithy).unwrap().level, 2);
    grant(&mut app, &[(Good::Arms, 24), (Good::Food, 200), (Good::Gold, 200)]);
    let kind = CompanyKind::Sergeants;
    let old: Vec<u64> = app.world_mut().query::<(&GameId, &Soldier)>().iter(app.world()).map(|s| s.0.0).collect();
    ask(&mut app, C::Raise { at: hall, kind, count: 1 }).unwrap();
    let new = |w: &mut World| w.query::<(&GameId, &Soldier, &Health)>().iter(w).find(|s| !old.contains(&s.0.0)).map(|s| s.2.max);
    until(&mut app, 90, "a man steps out", |w| new(w).is_some());
    assert!(new(app.world_mut()).unwrap() > company_def(kind).hp);
}

#[test]
fn the_last_strokes_on_a_smithy_are_done_while_its_smiths_work_on() {
    let mut app = meadow(&[]);
    grant(&mut app, &EVERYTHING);
    grant(&mut app, &EVERYTHING);
    raise(&mut app, BuildingKind::Barracks, 0, 6);
    let smithy = raise(&mut app, BuildingKind::Smithy, 5, 0);
    grant(&mut app, &EVERYTHING);
    ask(&mut app, C::SetLabour { shares: [1, 1, 0, 2, 1] }).unwrap();
    let smiths = |w: &mut World| w.query::<&Settler>().iter(w).filter(|s| s.work == smithy && s.calling == Calling::Craft).count();
    until(&mut app, 60, "two smiths have come", |w| smiths(w) == 2);
    ask(&mut app, C::Upgrade { building: smithy }).unwrap();
    let (goods, labour) = saladin_sim::labour::work_to_raise(BuildingKind::Smithy, 2);
    let mut raising = get_mut::<Raising>(app.world_mut(), smithy).unwrap();
    (raising.paid, raising.done) = (goods, labour - Fx::from_num(4));
    until(&mut app, 60, "the smithy is greater", |w| get::<Building>(w, smithy).unwrap().level == 2);
}

#[test]
fn a_hall_of_arms_leads_one_more_company_and_a_fourth_adds_nothing() {
    let mut app = meadow(&[]);
    let cap = |app: &mut App| commands::strength_led(app.world_mut(), 1).1.to_num::<i32>();
    let halls = [(0, 6), (6, 0), (-6, 0), (0, -7)].map(|(x, y)| {
        let at = plot(&mut app, BuildingKind::Barracks, x, y);
        setup::raise_piece(app.world_mut(), 1, BuildingKind::Barracks, at, 0, 1)
    });
    let plain = cap(&mut app);
    grant(&mut app, &EVERYTHING);
    ask(&mut app, C::Upgrade { building: halls[0] }).unwrap();
    assert_eq!(cap(&mut app), plain, "work begun leads nobody");
    until(&mut app, 300, "the hall is raised", |w| get::<Building>(w, halls[0]).unwrap().level == 2);
    assert_eq!(cap(&mut app), plain + 1);
    for (n, &hall) in halls.iter().enumerate().skip(1) {
        let e = app.world().resource::<GameIndex>().get(hall).unwrap();
        app.world_mut().get_mut::<Building>(e).unwrap().level = 2;
        assert_eq!(cap(&mut app), plain + (n as i32 + 1).min(3));
    }
    let e = app.world().resource::<GameIndex>().get(halls[0]).unwrap();
    app.world_mut().get_mut::<Building>(e).unwrap().level = 1;
    assert_eq!(cap(&mut app), plain + 3, "the fourth stood ready");
}

#[test]
fn the_eye_sees_what_everybody_does() {
    use systems::{Doing, Scene, scene};
    let mut app = begin(generated(5, Theatre::Outremer, 1), 1);
    let mut steward = Steward::new(1, Layout::Fine);
    let mut out = Scene::default();
    let mut seen = std::collections::BTreeSet::new();
    let mut turned = false;
    for t in 0..8 * MINUTE {
        steward.think(app.world_mut());
        step(app.world_mut());
        if t % 20 != 0 {
            continue;
        }
        scene(app.world(), &mut out);
        assert_eq!(out.people.len(), settlers(app.world_mut()).len());
        for p in &out.people {
            assert_eq!(p.doing == Doing::Carrying, p.load.is_some() && p.wait.is_none() && p.doing != Doing::Within && p.doing != Doing::Resting, "{p:?}");
            seen.insert(format!("{:?}", p.doing));
        }
        for b in &out.places {
            assert!(b.done >= Fx::ZERO && b.done <= Fx::ONE, "{b:?}");
            assert!(!b.working || b.hands > 0, "nobody there and yet it works: {b:?}");
            turned |= b.kind == BuildingKind::Mill && b.working;
        }
    }
    for want in ["Walking", "Carrying", "Felling", "Digging", "Tending", "Reaping", "Building", "Crafting"] {
        assert!(seen.contains(want), "nobody was ever {want}: {seen:?}");
    }
    assert!(turned, "the mill never turned");
}

#[test]
fn a_town_of_twenty_minutes_still_has_work_for_everybody() {
    std::thread::scope(|s| {
        for seed in COMPARED {
            s.spawn(move || {
                let tenth = tenth_minute(seed, Layout::Plain);
                let map = generated(seed, Theatre::Outremer, 1);
                let mut app = begin(map.clone(), 1);
                Loaded::read(&tenth.save).unwrap().restore(app.world_mut(), map).unwrap();
                let mut steward = tenth.steward.clone();
                let mut late = Watch::default();
                for t in 10 * MINUTE..20 * MINUTE {
                    steward.think(app.world_mut());
                    step(app.world_mut());
                    if t % 4 == 1 && t >= 15 * MINUTE {
                        late.look(app.world_mut());
                    }
                }
                let idle: u64 = late.resting.values().sum();
                assert!(idle * 100 < late.looks * 6, "seed {seed}: {idle} of {}: {:?}", late.looks, late.resting);
                let l = ledger(app.world(), 1);
                let over: Vec<Good> = Good::ALL.iter().copied().filter(|&g| g != Good::Gold && stock(&app).get(g) >= l.room).collect();
                assert!(over.is_empty(), "seed {seed}: the stores are choked with {over:?}");
            });
        }
    });
}

/// The meadow, and an enemy whose Keep lies far away in the corner.
fn border(put: &[(usize, usize, char)]) -> App {
    let mut rows = vec![vec!['.'; 90]; 90];
    (rows[30][30], rows[84][84]) = ('1', '2');
    for &(x, y, c) in put {
        rows[y][x] = c;
    }
    let art: Vec<String> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    begin(Arc::new(GameMap::from_ascii(&art.join("\n"))), 2)
}

fn mine(w: &mut World) -> Vec<(u64, V2, Settler, bool)> {
    let own: Vec<u64> = w.query::<(&GameId, &Owner, &Settler)>().iter(w).filter(|s| s.1.0 == 1).map(|s| s.0.0).collect();
    settlers(w).into_iter().filter(|s| own.contains(&s.0)).collect()
}

fn foes_at(app: &mut App, kind: CompanyKind, x: i32, y: i32) -> u64 {
    let at = Tile::new(x, y).centre();
    setup::raise_company(app.world_mut(), 2, kind, usize::from(company_def(kind).men), at, 0)
}

fn advance(app: &mut App, company: u64, x: i32, y: i32) {
    let intent = Intent::to(Task::Advance, Tile::new(x, y).centre());
    give(app.world_mut(), 2, C::Order { companies: vec![company], intent, queued: false });
}

#[test]
fn people_run_from_a_raid_say_why_and_come_back_to_work() {
    let mut app = border(&[]);
    grant(&mut app, &EVERYTHING);
    raise(&mut app, BuildingKind::Farm, 9, 0);
    ask(&mut app, C::SetLabour { shares: [1, 0, 0, 0, 0] }).unwrap();
    let working = |w: &mut World| mine(w).iter().filter(|s| s.2.errand == Errand::Working).count();
    until(&mut app, 60, "hands in the field", |w| working(w) >= 3);
    let whole = mine(app.world_mut()).len();
    let raid = foes_at(&mut app, CompanyKind::SpearGuard, 66, 31);
    advance(&mut app, raid, 45, 31);
    let foes = |w: &World| -> Vec<V2> {
        commands::men_of(w, raid).iter().filter_map(|m| get::<Body>(w, m.0)).map(|b| b.pos).collect()
    };
    until(&mut app, 40, "the raiders reach the field", |w| foes(w).iter().any(|f| f.x < 48));
    for _ in 0..20 * TICKS_PER_SECOND {
        run(&mut app, 1);
        let foes = foes(app.world());
        for s in mine(app.world_mut()).iter().filter(|s| !s.3) {
            assert!(foes.iter().all(|f| dist(*f, s.1) > 6), "{s:?} is among them");
        }
    }
    assert!(mine(app.world_mut()).iter().filter(|s| s.2.wait == Some(Wait::Enemy)).count() >= 3);
    let wall = 30 + placement::half(BuildingKind::Keep).to_num::<i32>();
    advance(&mut app, raid, wall + 3, 31);
    until(&mut app, 30, "everybody is in the Keep", |w| mine(w).iter().all(|s| s.3 && s.2.wait == Some(Wait::Enemy)));
    assert!(mine(app.world_mut()).len() >= whole, "the raid caught somebody on foot");
    give(app.world_mut(), 2, C::Disband { company: raid });
    until(&mut app, 30, "back in the field", |w| working(w) >= 3);
}

#[test]
fn nobody_goes_for_a_load_where_the_enemy_stands() {
    let mut app = border(&[(46, 30, 'S'), (46, 31, 'S'), (46, 32, 'S'), (24, 30, 'S'), (24, 31, 'S')]);
    ask(&mut app, C::SetLabour { shares: [0, 0, 1, 0, 0] }).unwrap();
    until(&mut app, 60, "somebody digs in the east", |w| mine(w).iter().any(|s| s.1.x > 43 && s.2.errand == Errand::Working));
    let camp = foes_at(&mut app, CompanyKind::SpearGuard, 58, 31);
    let hold = Intent::to(Task::Hold, Tile::new(58, 31).centre());
    give(app.world_mut(), 2, C::Order { companies: vec![camp], intent: hold, queued: false });
    run(&mut app, 15 * TICKS_PER_SECOND);
    let before = stock(&app).get(Good::Stone);
    for _ in 0..MINUTE {
        run(&mut app, 1);
        let foes: Vec<V2> = commands::men_of(app.world(), camp).iter().filter_map(|m| get::<Body>(app.world(), m.0)).map(|b| b.pos).collect();
        for s in mine(app.world_mut()) {
            assert!(s.3 || foes.iter().all(|f| dist(*f, s.1) > 10), "{s:?} walks up to the enemy");
        }
    }
    assert!(stock(&app).get(Good::Stone) > before, "the quarry in the west is safe and lay idle");
}

#[test]
fn diggers_kept_from_the_rock_by_the_enemy_are_given_other_work() {
    let rock = (0..8).map(|n| (52 + n % 4 * 2, 40 + n / 4 * 3, 'S'));
    let trees = (0..12).map(|n| (30 + n % 4 * 2, 46 + n / 4 * 2, 'T'));
    let near = [(22, 30, 'S')];
    let mut app = border(&rock.chain(trees).chain(near).collect::<Vec<_>>());
    ask(&mut app, C::SetLabour { shares: [0, 1, 8, 0, 0] }).unwrap();
    let at = |w: &mut World, c: Calling| mine(w).iter().filter(|s| s.2.calling == c).count();
    until(&mut app, 30, "most are diggers", |w| at(w, Calling::Rock) >= 6);
    foes_at(&mut app, CompanyKind::Archers, 56, 41);
    until(&mut app, 60, "all but two fell trees", |w| at(w, Calling::Rock) == 2 && at(w, Calling::Wood) >= 5);
}

#[test]
fn the_last_deposit_keeps_its_two_diggers_and_the_rest_fell_trees() {
    let trees = (0..12).map(|n| (30 + n % 4 * 2, 46 + n / 4 * 2, 'T'));
    let mut app = meadow(&trees.chain([(22, 30, 'S')]).collect::<Vec<_>>());
    ask(&mut app, C::SetLabour { shares: [0, 1, 8, 0, 0] }).unwrap();
    run(&mut app, 30 * TICKS_PER_SECOND);
    for _ in 0..MINUTE {
        run(&mut app, 1);
        let l = ledger(app.world(), 1);
        assert_eq!(l.callings[Calling::Rock as usize], 2, "{l:?}");
        assert!(l.resting.is_empty(), "{l:?}");
    }
}

#[test]
fn behind_a_closed_wall_the_work_goes_on() {
    let ring = |app: &mut App| {
        for (x, y) in (18..=44).flat_map(|x| (18..=44).map(move |y| (x, y))) {
            if x == 18 || y == 18 || x == 44 || y == 44 {
                setup::raise_piece(app.world_mut(), 1, BuildingKind::Wall, Tile::new(x, y), 0, 1);
            }
        }
    };
    let at_work = |walled: bool| {
        let mut app = border(&[(38, 30, 'S'), (38, 32, 'S'), (38, 34, 'S')]);
        if walled {
            ring(&mut app);
        }
        ask(&mut app, C::SetLabour { shares: [0, 0, 1, 0, 0] }).unwrap();
        let camp = foes_at(&mut app, CompanyKind::SpearGuard, 51, 32);
        let hold = Intent::to(Task::Hold, Tile::new(51, 32).centre());
        give(app.world_mut(), 2, C::Order { companies: vec![camp], intent: hold, queued: false });
        run(&mut app, 20 * TICKS_PER_SECOND);
        
        mine(app.world_mut()).iter().filter(|s| s.1.x > 34 && s.2.errand == Errand::Working).count()
    };
    assert!(at_work(true) >= 2, "they hid behind their own wall");
    assert_eq!(at_work(false), 0);
}

#[test]
fn a_raid_runs_the_same_in_two_worlds_and_from_a_file() {
    let map = generated(3, Theatre::Outremer, 2);
    let mut worlds = [begin(map.clone(), 2), begin(map.clone(), 2)];
    let mut stewards = [0, 1].map(|_| Steward::new(1, Layout::Plain));
    let keep = map.seats()[0].keep.centre();
    let mut hid = 0;
    for t in 0..6 * MINUTE {
        for (app, steward) in worlds.iter_mut().zip(&mut stewards) {
            steward.think(app.world_mut());
            if t % (2 * MINUTE) == MINUTE {
                let from = map.nearest_open(Domain::Land, keep.add(V2::new(fx!("24"), fx!("6"))), 20).unwrap();
                let men = usize::from(company_def(CompanyKind::Mamluks).men);
                let id = setup::raise_company(app.world_mut(), 2, CompanyKind::Mamluks, men, from, 0);
                give(app.world_mut(), 2, C::Order { companies: vec![id], intent: Intent::to(Task::Advance, keep), queued: false });
            }
            step(app.world_mut());
        }
        // In the thick of it, with people on the run.
        if t == 3 * MINUTE + 200 {
            let bytes = save(worlds[0].world_mut());
            Loaded::read(&bytes).unwrap().restore(worlds[1].world_mut(), map.clone()).unwrap();
        }
        let [a, b] = worlds.each_ref().map(|w| w.world().resource::<StateHash>().0);
        assert_eq!(a, b, "parted at {t}");
        hid += usize::from(mine(worlds[0].world_mut()).iter().any(|s| s.2.errand == Errand::Sheltering && !s.3));
    }
    assert!(hid > 100, "nobody ever ran: {hid}");
}

#[test]
fn every_seat_begins_with_the_same_town() {
    let mut app = begin(generated(3, Theatre::Outremer, 4), 4);
    for _ in 0..8 {
        let mut heads = [0; 4];
        for (o, _) in app.world_mut().query::<(&Owner, &Settler)>().iter(app.world()) {
            heads[o.0 as usize - 1] += 1;
        }
        let bread = [1, 2, 3, 4].map(|p| get::<Treasury>(app.world(), p).unwrap().0.get(Good::Food));
        assert!(heads.iter().all(|&h| h == heads[0]) && bread.iter().all(|&b| b == bread[0]), "{heads:?} {bread:?}");
        run(&mut app, 5);
    }
}

#[test]
fn two_worlds_raise_the_same_four_towns_and_so_does_a_loaded_one() {
    let map = generated(3, Theatre::Outremer, 4);
    let mut worlds = [begin(map.clone(), 4), begin(map.clone(), 4)];
    let crew = || [Layout::Plain, Layout::Fine, Layout::Poor, Layout::Master].into_iter().zip(1..).map(|(l, p)| Steward::new(p, l)).collect::<Vec<_>>();
    let mut stewards = [crew(), crew()];
    for t in 0..7 * MINUTE {
        for (app, crew) in worlds.iter_mut().zip(&mut stewards) {
            let w = app.world_mut();
            crew.iter_mut().for_each(|s| s.think(w));
            if t == 3 * MINUTE || t == 3 * MINUTE + 300 {
                give(w, 2, C::Alarm { on: t == 3 * MINUTE });
            }
            // A feast still under way when the file is written, and a fall after.
            if t == 4 * MINUTE - 200 {
                get_mut::<Treasury>(w, 4).unwrap().0 = Goods::of(&[(Good::Food, 400), (Good::Gold, 200), (Good::Wood, 200)]);
                give(w, 4, C::Feast);
            }
            if t == 4 * MINUTE - 100 {
                assert!(get::<Feast>(w, 4).unwrap().0 > 4 * MINUTE);
            }
            if t == 5 * MINUTE {
                let house = w.query::<(&GameId, &Building, &Owner)>().iter(w).filter(|b| b.1.kind == BuildingKind::House && b.2.0 == 2).map(|b| b.0.0).min().unwrap();
                commands::raze(w, house);
            }
            step(w);
        }
        // From a file half way, the same town goes on; what it remembers of its
        // ways is only a memory.
        if t == 4 * MINUTE {
            let bytes = save(worlds[0].world_mut());
            Loaded::read(&bytes).unwrap().restore(worlds[1].world_mut(), map.clone()).unwrap();
        }
        let [a, b] = worlds.each_ref().map(|w| w.world().resource::<StateHash>().0);
        if a != b {
            let [x, y] = worlds.each_mut().map(|w| digests(w.world_mut()));
            panic!("parted at {t}: {x:?} {y:?}");
        }
    }
    let w = worlds[0].world_mut();
    let built: Vec<u32> = w.query::<&Tally>().iter(w).map(|t| t.built).collect();
    assert!(built.iter().all(|&b| b >= 8), "the towns hardly rose: {built:?}");
    assert!(w.query::<&Tally>().iter(w).any(|t| t.raised > 12));
}

#[test]
fn masons_stand_round_what_they_build() {
    let mut app = meadow(&[]);
    grant(&mut app, &[(Good::Wood, 2_000), (Good::Stone, 2_000), (Good::Gold, 500)]);
    let at = plot(&mut app, BuildingKind::Barracks, 9, 2);
    ask(&mut app, C::Build { kind: BuildingKind::Barracks, at, facing: 0 }).unwrap();
    let mut most = 0;
    for _ in 0..240 {
        run(&mut app, 10);
        let at: Vec<V2> = settlers(app.world_mut())
            .into_iter()
            .filter(|(.., s, _)| s.errand == Errand::Working && s.calling == Calling::Building)
            .map(|s| s.1)
            .collect();
        let alone = |n: usize| at[n + 1..].iter().all(|o| dist(at[n], *o) > Fx::ONE);
        most = most.max(if (0..at.len()).all(alone) { at.len() } else { 0 });
    }
    assert!(most >= 3, "at best {most} masons had room to swing a hammer");
}
