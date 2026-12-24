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

/// The same for a company on the march, whose places follow its standard.
fn out_of_place(f: &mut Field, id: u64) -> (f64, f64) {
    let route = get::<Route>(f.world(), id).unwrap().clone();
    let kind = get::<Company>(f.world(), id).unwrap().kind;
    let slots: Vec<i32> = commands::men_of(f.world(), id)
        .iter()
        .map(|m| i32::from(f.world().get::<Soldier>(m.1).unwrap().slot))
        .collect();
    let line = steer::Trail {
        points: &route.points,
        next: usize::from(route.next),
        anchor: Spot { at: route.anchor, layer: route.layer },
        heading: route.heading,
    };
    let (men, files, spread) = (slots.len() as i32, i32::from(route.files).max(1), pitch(kind));
    let off: Vec<f64> = f
        .men(id)
        .iter()
        .zip(&slots)
        .map(|(p, slot)| {
            let rank = slot / files;
            let abreast = (men - rank * files).min(files);
            let back = -spread * Fx::from_num(rank);
            let course = line.course(back);
            let file = (Fx::from_num(slot % files) - Fx::from_num(abreast - 1) / 2) * spread;
            tiles(dist(line.along(back).at.add(V2::new(course.y, -course.x).scale(file)), *p))
        })
        .collect();
    (off.iter().sum::<f64>() / off.len() as f64, off.iter().copied().fold(0.0, f64::max))
}

fn formation() {
    println!("\ntiles between men and their places on the march (from 2 s after setting off) and in line,");
    println!("and seconds until the line stands beyond what one man needs to walk there");
    println!("  {:28} {:>14} {:>14} {:>8}", "", "march", "halted", "late");
    for (name, kind, corner, facing) in [
        ("sergeants, straight", CompanyKind::Sergeants, false, 0),
        ("sergeants, facing left", CompanyKind::Sergeants, false, 4),
        ("sergeants, round a corner", CompanyKind::Sergeants, true, 4),
        ("levy of 16, straight", CompanyKind::Levy, false, 0),
        ("knights, facing left", CompanyKind::Knights, false, 4),
        ("knights, round a corner", CompanyKind::Knights, true, 4),
    ] {
        let mut f = Field::new(&meadow(80));
        let id = f.raise(1, kind, usize::from(company_def(kind).men), (12, 20), 0);
        if corner {
            for y in 0..34 {
                setup::raise_piece(f.world(), 1, BuildingKind::Palisade, Tile::new(36, y), 0, 1);
            }
        }
        f.order(1, &[id], Intent { facing: Some(facing), ..to(60, 20) });
        let (mut sum, mut worst, mut n) = (0.0, 0.0f64, 0.0);
        let mut dressed = None;
        let mut way = 0.0;
        for t in 0..1200 {
            f.tick();
            let r = get::<Route>(f.world(), id).unwrap().clone();
            if t == 0 {
                way = r.points.windows(2).map(|w| tiles(dist(w[0].at, w[1].at))).sum();
            }
            if !r.arrived && t > 40 {
                let e = out_of_place(&mut f, id);
                (sum, worst, n) = (sum + e.0, worst.max(e.1), n + 1.0);
            }
            if r.arrived && dressed.is_none() && error(&mut f, id).1 < 0.25 {
                dressed = Some(t);
            }
        }
        let halted = error(&mut f, id);
        let late = dressed.map_or(f64::NAN, |t| f64::from(t) / 20.0 - way / tiles(company_def(kind).speed));
        println!(
            "  {name:28} {:>6.2} / {worst:>4.2}  {:>6.2} / {:>4.2}  {late:>7.1}",
            sum / n, halted.0, halted.1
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

/// The same match played several times over: every tick is as dear as its cheapest
/// showing, which leaves out what else the machine was doing.
fn cost(replays: usize) {
    println!("\ncost of a tick, 8 armies of 200 men on generated ground, best of {replays} replays");
    let mut best: Vec<(f64, usize)> = Vec::new();
    for _ in 0..replays {
        let one = war();
        if best.is_empty() {
            best = one;
        } else {
            best.iter_mut().zip(one).for_each(|(b, o)| b.0 = b.0.min(o.0));
        }
    }
    let show = |what: &str, ticks: &[(f64, usize)]| {
        let mean = ticks.iter().map(|t| t.0).sum::<f64>() / ticks.len() as f64;
        let mut all: Vec<f64> = ticks.iter().map(|t| t.0).collect();
        all.sort_by(f64::total_cmp);
        println!(
            "  {what:34} {:>5} men {mean:>7.3} ms mean {:>7.2} ms 99 in 100 {:>7.2} ms worst",
            ticks[0].1,
            all[all.len() * 99 / 100],
            all[all.len() - 1]
        );
    };
    show("standing", &best[..STANDS]);
    show("the tick all are ordered off", &best[STANDS..STANDS + 1]);
    show("the second after it", &best[STANDS + 1..STANDS + 21]);
    show("all on the march", &best[STANDS + 1..STANDS + 400]);
    let sum = |c: &[(f64, usize)]| c.iter().map(|t| t.0).sum::<f64>();
    let battle = best[STANDS + 400..].chunks(50).max_by(|a, b| sum(a).total_cmp(&sum(b))).unwrap();
    show("the dearest 50 ticks of the battle", battle);
}

const STANDS: usize = 200;

/// Milliseconds and men of every tick of a war of everybody against everybody.
fn war() -> Vec<(f64, usize)> {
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
    let mut out = Vec::new();
    for t in 0..STANDS + 400 + 2000 {
        if t == STANDS {
            for (p, army) in armies.iter().enumerate() {
                f.order(p as u64 + 1, army, Intent::to(Task::Advance, goal));
            }
        }
        let men = if t % 50 == 0 || t == STANDS + 1 {
            let w = f.world();
            w.query::<&Soldier>().iter(w).count()
        } else {
            out.last().map_or(0, |l: &(f64, usize)| l.1)
        };
        let one = Instant::now();
        f.tick();
        out.push((one.elapsed().as_secs_f64() * 1000.0, men));
    }
    out
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("cost") {
        return cost(std::env::args().nth(2).and_then(|n| n.parse().ok()).unwrap_or(5));
    }
    first_step();
    formation();
    gate();
    arrival();
    cost(5);
}
