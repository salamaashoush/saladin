//! How marching feels, in numbers: ticks from an order to the first step, how
//! well ranks keep on the way, and what a gate does to a column.
//!
//! cargo run --release -p saladin-protocol --example movement

mod field;

use field::{Field, meadow};
use saladin_protocol::*;
use saladin_sim::battle_line::{pitch, slot_at};
use saladin_sim::*;
use std::time::Instant;

fn to(x: i32, y: i32) -> Intent {
    Intent::to(Task::March, Tile::new(x, y).centre())
}

fn tiles(v: Fx) -> f64 {
    v.to_num()
}

/// Mean and worst distance between men and the places of their halted line, and
/// between neighbours in it.
fn error(f: &mut Field, id: u64) -> (f64, f64) {
    let route = get::<Route>(f.world(), id).unwrap().clone();
    let (kind, order) = (get::<Company>(f.world(), id).unwrap().kind, get::<Orders>(f.world(), id).unwrap().now);
    let men = f.men(id);
    let n = men.len() as i32;
    let off: Vec<f64> = men
        .iter()
        .enumerate()
        .map(|(s, p)| {
            let at = slot_at(route.anchor, route.heading, order.shape, s as i32, n, route.files, pitch(kind));
            tiles(dist(at, *p))
        })
        .collect();
    (off.iter().sum::<f64>() / off.len() as f64, off.iter().copied().fold(0.0, f64::max))
}

fn first_step() {
    println!("\norder to first step, ticks until half and all of the men have moved");
    let cases: [(&str, CompanyKind, u8, (i32, i32)); 6] = [
        ("foot, ahead", CompanyKind::Sergeants, 0, (60, 30)),
        ("foot, about face", CompanyKind::Sergeants, 0, (6, 30)),
        ("foot, to the flank", CompanyKind::SpearGuard, 0, (30, 60)),
        ("horse, ahead", CompanyKind::Knights, 0, (60, 30)),
        ("horse, about face", CompanyKind::Mamluks, 0, (6, 30)),
        ("levy of 16, slantwise", CompanyKind::Levy, 0, (55, 52)),
    ];
    for (name, kind, facing, goal) in cases {
        let mut f = Field::new(&meadow(70));
        let id = f.raise(1, kind, usize::from(company_def(kind).men), (30, 30), facing);
        (0..20).for_each(|_| f.tick());
        let before = f.men(id);
        f.order(1, &[id], to(goal.0, goal.1));
        let (mut half, mut all) = (None, None);
        for t in 0..40 {
            f.tick();
            let moved = f.men(id).iter().zip(&before).filter(|(a, b)| a != b).count();
            if half.is_none() && moved * 2 >= before.len() {
                half = Some(t);
            }
            if all.is_none() && moved == before.len() {
                all = Some(t);
            }
        }
        println!("  {name:24} half {half:?} all {all:?}");
    }
}

fn formation() {
    println!("\nformation error in tiles from each man's place: mean / worst");
    for (name, kind, corner) in [
        ("sergeants, straight", CompanyKind::Sergeants, false),
        ("sergeants, round a corner", CompanyKind::Sergeants, true),
        ("knights, round a corner", CompanyKind::Knights, true),
    ] {
        let mut f = Field::new(&meadow(80));
        let id = f.raise(1, kind, usize::from(company_def(kind).men), (12, 20), 0);
        if corner {
            for y in 0..34 {
                setup::raise_piece(f.world(), 1, BuildingKind::Palisade, Tile::new(36, y), 0, 1);
            }
        }
        f.order(1, &[id], Intent { facing: Some(4), ..to(60, 20) });
        let (mut width, mut n) = (0.0, 0.0);
        let (mut arrived, mut dressed) = (None, None);
        for t in 0..1200 {
            f.tick();
            let r = get::<Route>(f.world(), id).unwrap().clone();
            if !r.arrived {
                // On the way: how far the men are from the centre of their ranks.
                let men = f.men(id);
                let c = Fx::from_num(men.len() as i32);
                let mid = men.iter().fold(V2::ZERO, |a, p| a.add(V2::new(p.x / c, p.y / c)));
                width += men.iter().map(|p| tiles(dist(*p, mid))).fold(0.0, f64::max);
                n += 1.0;
            } else {
                arrived = arrived.or(Some(t));
                if dressed.is_none() && error(&mut f, id).1 < 0.25 {
                    dressed = Some(t);
                }
            }
        }
        let (mean, worst) = error(&mut f, id);
        println!(
            "  {name:26} radius on the way {:.1}, halted {mean:.2} / {worst:.2}, wheeled into line {:?} ticks after halting",
            width / n,
            dressed.zip(arrived).map(|(d, a)| d - a)
        );
    }
}

fn gate() {
    println!("\nthrough a gate two tiles wide");
    println!("  {:34} {:>8} {:>8} {:>12} {:>10}", "", "seconds", "alone", "held up 2 s", "stragglers");
    for (name, kinds, both_ways) in [
        ("one company", vec![CompanyKind::Sergeants], false),
        ("three companies", vec![CompanyKind::Sergeants, CompanyKind::Crossbows, CompanyKind::Levy], false),
        (
            "six, horse among them",
            vec![CompanyKind::Sergeants, CompanyKind::Crossbows, CompanyKind::Knights, CompanyKind::Levy, CompanyKind::Sergeants, CompanyKind::Turcopoles],
            false,
        ),
        ("four, two from either side", vec![CompanyKind::Sergeants; 4], true),
    ] {
        let mut f = Field::new(&meadow(70));
        for y in 0..70 {
            if y != 30 && y != 31 {
                setup::raise_piece(f.world(), 1, BuildingKind::Wall, Tile::new(35, y), 0, 1);
            }
        }
        setup::raise_piece(f.world(), 1, BuildingKind::Gatehouse, Tile::new(35, 30), 1, 1);
        let ids: Vec<(u64, bool)> = kinds
            .iter()
            .enumerate()
            .map(|(n, &k)| {
                let back = both_ways && n % 2 == 1;
                let (row, col) = ((n % 3) as i32 * 9, (n / 3) as i32 * 5);
                let x = if back { 50 + col } else { 20 - col };
                (f.raise(1, k, usize::from(company_def(k).men), (x, 21 + row), if back { 8 } else { 0 }), back)
            })
            .collect();
        for side in [false, true] {
            let going: Vec<u64> = ids.iter().filter(|i| i.1 == side).map(|i| i.0).collect();
            if !going.is_empty() {
                f.order(1, &going, to(if side { 20 } else { 52 }, 30));
            }
        }
        let total: usize = kinds.iter().map(|&k| usize::from(company_def(k).men)).sum();
        let alone = kinds.iter().map(|&k| 32.0 / tiles(company_def(k).speed)).fold(0.0, f64::max);
        // Where everybody was two seconds ago, by turns.
        let mut past: Vec<Vec<Vec<V2>>> = vec![ids.iter().map(|i| f.men(i.0)).collect(); 40];
        let (mut worst, mut done, mut through) = (0, None, 0);
        for t in 1..2400usize {
            f.tick();
            through = 0;
            let mut stalled = 0;
            let now: Vec<Vec<V2>> = ids.iter().map(|i| f.men(i.0)).collect();
            for (n, &(id, back)) in ids.iter().enumerate() {
                let halted = get::<Route>(f.world(), id).unwrap().arrived;
                for p in &now[n] {
                    let over = if back { p.x < Fx::from_num(34) } else { p.x > Fx::from_num(37) };
                    through += usize::from(over);
                    let stood = past[t % 40][n].iter().any(|q| dist(*p, *q) < fx!("0.3"));
                    stalled += usize::from(t > 40 && stood && !over && !halted);
                }
            }
            past[t % 40] = now;
            worst = worst.max(stalled);
            if through == total && done.is_none() {
                done = Some(t);
                break;
            }
        }
        let secs = done.map_or("never".into(), |t| format!("{:.1}", t as f64 / 20.0));
        println!("  {name:34} {secs:>8} {alone:>8.1} {worst:>12} {:>10}", total - through);
    }
}

fn arrival() {
    println!("\na mixed army sent 40 tiles with one click");
    let mut f = Field::new(&meadow(100));
    let kinds = [CompanyKind::Crossbows, CompanyKind::Knights, CompanyKind::Sergeants, CompanyKind::Sergeants, CompanyKind::Turcopoles];
    let ids: Vec<u64> = kinds
        .iter()
        .enumerate()
        .map(|(n, &k)| f.raise(1, k, usize::from(company_def(k).men), (18 + (n as i32 * 7) % 11, 30 + n as i32 * 6), 2))
        .collect();
    f.order(1, &ids, Intent { facing: Some(0), ..to(62, 44) });
    let mut at = vec![None; ids.len()];
    for t in 0..1600 {
        f.tick();
        for (n, id) in ids.iter().enumerate() {
            if at[n].is_none() && get::<Route>(f.world(), *id).unwrap().arrived {
                at[n] = Some(t);
            }
        }
    }
    for (n, id) in ids.iter().enumerate() {
        let r = get::<Route>(f.world(), *id).unwrap().clone();
        let (mean, worst) = error(&mut f, *id);
        println!(
            "  {:12} arrived at {:>5.1} s, stands at {:>5.1},{:<5.1} error {mean:.2} / {worst:.2}",
            company_def(kinds[n]).label,
            at[n].map_or(f64::NAN, |t| f64::from(t) / 20.0),
            tiles(r.anchor.x),
            tiles(r.anchor.y)
        );
    }
}

fn cost() {
    println!("\ncost of a tick, 8 armies of 200 men on generated ground");
    let map = GameMap::generate(MapSpec { seed: 3, theatre: Theatre::Outremer, players: 8 });
    let seats: Vec<SeatSetup> = (1..=8)
        .map(|player| SeatSetup {
            player,
            name: String::new(),
            faction: Faction::Crusader,
            team: ((player - 1) % 4) as u8,
            control: Control::Human,
        })
        .collect();
    let keeps: Vec<V2> = map.seats().iter().map(|s| s.keep.centre()).collect();
    let middle = Tile::new(map.size() / 2, map.size() / 2).centre();
    let goal = map.nearest_open(Domain::Land, middle, 60).unwrap();
    let mut app = bevy_app::App::new();
    app.add_plugins(SimPlugin);
    let begin = PlayerCommand::Begin(MatchSetup { map: map.spec(), rules: Rules::ALL, seats });
    app.insert_resource(Map(std::sync::Arc::new(map)));
    let mut f = Field(app);
    f.give(0, begin);
    f.tick();
    let mut armies = Vec::new();
    for (p, keep) in keeps.iter().enumerate() {
        let army: Vec<u64> = (0..18)
            .map(|n| {
                let at = keep.add(V2::new(Fx::from_num(n % 6 * 6 - 15), Fx::from_num(n / 6 * 5 + 6)));
                let kind = [CompanyKind::Sergeants, CompanyKind::Crossbows, CompanyKind::Knights][n as usize % 3];
                setup::raise_company(f.world(), p as u64 + 1, kind, 12.min(usize::from(company_def(kind).men)), at, 0)
            })
            .collect();
        armies.push(army);
    }
    let timed = |f: &mut Field, ticks: u32| {
        let mut worst = 0.0f64;
        let start = Instant::now();
        for _ in 0..ticks {
            let one = Instant::now();
            f.tick();
            worst = worst.max(one.elapsed().as_secs_f64() * 1000.0);
        }
        (start.elapsed().as_secs_f64() * 1000.0 / f64::from(ticks), worst)
    };
    let men = |f: &mut Field| {
        let w = f.world();
        w.query::<&Soldier>().iter(w).count()
    };
    let show = |what: &str, men: usize, (mean, worst): (f64, f64)| println!("  {what:34} {men:>5} men {mean:>7.3} ms mean {worst:>7.2} ms worst");
    let n = men(&mut f);
    let t = timed(&mut f, 200);
    show("standing", n, t);
    for (p, army) in armies.iter().enumerate() {
        f.order(p as u64 + 1, army, Intent::to(Task::Advance, goal));
    }
    let t = timed(&mut f, 1);
    show("the tick all are ordered off", n, t);
    let t = timed(&mut f, 400);
    show("all on the march", n, t);
    let mut dearest = (0.0, 0.0);
    let mut left = n;
    for _ in 0..60 {
        let now = men(&mut f);
        let spent = timed(&mut f, 50);
        if spent.0 > dearest.0 {
            (dearest, left) = (spent, now);
        }
    }
    show("the dearest 50 ticks of the battle", left, dearest);
}

fn main() {
    first_step();
    formation();
    gate();
    arrival();
    cost();
}
