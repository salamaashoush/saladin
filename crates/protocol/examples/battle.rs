//! Matchups of equal cost, and the same men in better and worse positions.
//!
//! cargo run --release -p saladin-protocol --example battle [runs] [name]
//!
//! cargo run --release -p saladin-protocol --example battle draws [fights]
//!
//! With a name only the matchups that contain it are fought, and the first run of
//! each is told second by second.

mod field;

use field::{Field, meadow};
use saladin_protocol::*;
use saladin_sim::*;

const LIMIT: u32 = 20 * 150 + 1;

/// What a full company is worth: arms are iron and wood that somebody smithed,
/// and every man of it was a pair of working hands.
fn worth(k: CompanyKind) -> f64 {
    let d = company_def(k);
    let p = &d.price;
    let of = |g| f64::from(p.get(g));
    of(Good::Food) + of(Good::Wood) + 1.5 * of(Good::Gold) + 4.0 * of(Good::Arms) + 5.0 * of(Good::Pitch) + 12.0 * f64::from(d.men)
}

#[derive(Default)]
struct Result {
    wins: [u32; 2],
    lost: [f64; 2],
    at_break: Vec<f64>,
    secs: f64,
    /// Seconds from the first wound to the first company that ran.
    held: Vec<f64>,
    /// Say what happens while it does.
    told: bool,
}

/// One line on how a company stands.
fn tell(f: &mut Field, side: &str, id: u64) {
    let men = f.men(id);
    let w = f.world();
    let Some(kind) = get::<Company>(w, id).map(|c| c.kind) else { return };
    let (Some(r), Some(n), Some(c)) = (get::<Route>(w, id), get::<Nerve>(w, id), get::<Contact>(w, id)) else { return };
    let hp: i32 = commands::men_of(w, id).iter().filter_map(|m| w.get::<Health>(m.1)).map(|h| h.hp).sum();
    let mid = men.iter().fold(V2::ZERO, |a, p| a.add(*p)).scale(Fx::ONE / Fx::from_num(men.len().max(1) as i32));
    println!(
        "  {side} {id} {:12} {:>2} men {hp:>5} hp, nerve {:>3.0}{} at {:.1},{:.1} standard {:.1},{:.1} facing {:>2}, {} abreast, foe {} {}",
        company_def(kind).label,
        men.len(),
        n.now,
        if n.broken { " running" } else { "" },
        mid.x,
        mid.y,
        r.anchor.x,
        r.anchor.y,
        r.heading,
        r.files,
        c.foe,
        if c.locked { "locked" } else { "" }
    );
}

/// One side of a trial: what it brings and what it is told.
#[derive(Clone)]
struct Side {
    army: Vec<(CompanyKind, usize)>,
    /// Told this many ticks after the start.
    plan: Vec<(u32, Plan)>,
    /// Tiles along the front and in depth from its usual place, and its facing.
    place: (i32, i32),
    facing: Option<u8>,
}

#[derive(Clone, Copy)]
enum Plan {
    Advance,
    Drill(Drill),
    Shape(Shape),
    /// Foot stands braced with bows behind it while the horse rides round, and
    /// charges when the enemy is locked with the foot.
    HammerAndAnvil,
    /// Foot goes forward with bows behind it, and the horse does as above.
    Captain,
    /// Keep away from whoever comes near and shoot from a distance.
    Kite,
}

impl Side {
    fn of(army: Vec<(CompanyKind, usize)>) -> Side {
        Side { army, plan: vec![(0, Plan::Advance)], place: (0, 0), facing: None }
    }

    fn told(mut self, plan: &[(u32, Plan)]) -> Side {
        self.plan = plan.to_vec();
        self
    }

    /// As many men of one kind as `budget` pays for.
    fn bought(kind: CompanyKind, budget: f64) -> Side {
        let full = usize::from(company_def(kind).men);
        let mut men = (budget / worth(kind) * full as f64).round() as usize;
        let mut army = Vec::new();
        while men >= 2 {
            let n = men.min(full);
            army.push((kind, n));
            men -= n;
        }
        Side::of(army)
    }
}

/// An army of equal worth for either side, by the shares of its price that go to
/// the line, to shooters, to heavy and to light horse.
fn host(side: Faction, budget: f64, shares: [f64; 4]) -> Side {
    use CompanyKind::*;
    let kinds = match side {
        Faction::Crusader => [Sergeants, Crossbows, Knights, Turcopoles],
        _ => [SpearGuard, Archers, Mamluks, Turkmens],
    };
    let army = kinds.iter().zip(shares).flat_map(|(&k, share)| Side::bought(k, budget * share).army).collect();
    Side { army, plan: vec![(0, Plan::Captain)], place: (0, 0), facing: None }
}

fn trial(art: &str, sides: &[Side; 2], run: u32, out: &mut Result) {
    // Every other run the sides change ends, so the ground favours nobody.
    let swap = run % 2 == 1;
    let mut f = Field::new(art);
    let mut ids: [Vec<u64>; 2] = Default::default();
    // Luck goes by a man's number, so no two runs call up the same men.
    for _ in 0..run {
        let id = f.raise(1, CompanyKind::Levy, 11, (4, 4), 0);
        for (man, _) in commands::men_of(f.world(), id) {
            despawn(f.world(), man);
        }
        despawn(f.world(), id);
    }
    for (s, side) in sides.iter().enumerate() {
        let west = (s == 0) != swap;
        for (n, &(kind, men)) in side.army.iter().enumerate() {
            let along = 36 + (n as i32 + 1) / 2 * if n % 2 == 0 { 6 } else { -6 } + side.place.0;
            // Bowmen stand behind whoever screens them.
            let screened = company_def(kind).role == Role::Missile && side.army.iter().any(|a| company_def(a.0).role == Role::Foot);
            let along = if screened { 36 + side.place.0 } else { along };
            let depth = if screened { 5 } else { 0 } + 9 + side.place.1 + run as i32 % 5 / 2;
            // Nobody meets on a drawing board: they come a little apart and askew.
            let stray = |salt| (hash2_u32(run as i32, n as i32 + 10 * s as i32, salt) % 7) as i32 - 3;
            let (depth, along) = (depth + stray(1), along + stray(2));
            let x = if west { 36 - depth } else { 36 + depth };
            let look = if west { 0 } else { 8 };
            let id = f.raise(s as u64 + 1, kind, men, (x, along + run as i32 % 3), side.facing.unwrap_or(look));
            ids[s].push(id);
        }
    }
    let count = |f: &mut Field, ids: &[u64]| ids.iter().map(|&i| f.men(i).len()).sum::<usize>();
    let start = [count(&mut f, &ids[0]), count(&mut f, &ids[1])];
    for _ in 0..run {
        f.tick();
    }
    let mut shapes = [Shape::Line; 2];
    let mut ended = LIMIT;
    let mut kiting = [false; 2];
    let mut hammer = [false; 2];
    let mut leads = [false; 2];
    let mut broke = [0usize; 2];
    let mut met = None;
    for t in 0..LIMIT {
        for s in 0..2 {
            for (_, plan) in sides[s].plan.iter().filter(|p| p.0 == t) {
                match *plan {
                    Plan::Advance => {}
                    Plan::Drill(drill) => f.give(s as u64 + 1, PlayerCommand::Drill { companies: ids[s].clone(), drill }),
                    Plan::Shape(shape) => shapes[s] = shape,
                    Plan::HammerAndAnvil => hammer[s] = true,
                    Plan::Captain => leads[s] = true,
                    Plan::Kite => kiting[s] = true,
                }
            }
            let advances = sides[s].plan.iter().any(|p| p.0 == t && matches!(p.1, Plan::Advance));
            if advances {
                let goal = Tile::new(36, 36).centre();
                f.order(s as u64 + 1, &ids[s].clone(), Intent { shape: shapes[s], ..Intent::to(Task::Advance, goal) });
            }
            if hammer[s] || leads[s] {
                strike_the_anvil(&mut f, s, &ids, t, hammer[s], if swap == (s == 1) { 1 } else { -1 });
            }
            if kiting[s] && t % 10 == 0 {
                kite(&mut f, s, &ids);
            }
        }
        if out.told && t % 20 == 0 {
            println!("{:>4} s", t / 20);
            for (s, &id) in ids.iter().enumerate().flat_map(|(s, i)| i.iter().map(move |i| (s, i))) {
                tell(&mut f, ["A", "B"][s], id);
            }
        }
        let sizes: Vec<(u64, usize, usize)> = (0..2)
            .flat_map(|s| ids[s].iter().map(move |i| (*i, s)))
            .map(|(i, s)| (i, s, commands::men_of(f.world(), i).len()))
            .collect();
        f.tick();
        if met.is_none() {
            let whole = |f: &mut Field, i: u64| {
                let men = commands::men_of(f.world(), i);
                men.iter().all(|m| get::<Health>(f.world(), m.0).is_some_and(|h| h.hp >= h.max))
            };
            met = sizes.iter().any(|s| !whole(&mut f, s.0)).then_some(t);
        }
        for e in &f.world().resource::<Chronicle>().0 {
            if let Event::Broke { company } = e
                && let Some(&(_, s, men)) = sizes.iter().find(|x| x.0 == *company)
            {
                if broke == [0, 0] {
                    out.held.push(f64::from(t - met.unwrap_or(t)) / 20.0);
                }
                broke[s] += 1;
                let whole = sides[s].army[ids[s].iter().position(|i| i == company).unwrap()].1;
                out.at_break.push(1.0 - men as f64 / whole as f64);
            }
        }
        // Beaten when every company has run or is dead.
        let fights = |f: &mut Field, s: usize| {
            ids[s].iter().any(|&i| get::<Nerve>(f.world(), i).is_some_and(|n| n.breaks == 0))
        };
        // A host is beaten when three in ten of it still stand to their colours.
        let mut stands = |s: usize| {
            let steady = |f: &mut Field, i: u64| get::<Nerve>(f.world(), i).is_some_and(|n| !n.broken);
            let mut left = 0.0;
            for (&i, &(kind, men)) in ids[s].iter().zip(&sides[s].army) {
                if t % 10 == 0 && steady(&mut f, i) {
                    left += worth(kind) / f64::from(company_def(kind).men) * f.men(i).len().min(men) as f64;
                }
            }
            let whole: f64 = sides[s].army.iter().map(|&(k, n)| worth(k) / f64::from(company_def(k).men) * n as f64).sum();
            left / whole
        };
        let left = if ids[0].len().min(ids[1].len()) > 3 && t % 10 == 0 { [stands(0), stands(1)] } else { [1.0; 2] };
        if left.iter().any(|&l| l < 0.3) || t == LIMIT - 1 && ids[0].len().min(ids[1].len()) > 3 {
            let winner = usize::from(left[1] > left[0]);
            out.wins[winner] += 1;
            ended = t;
            break;
        }
        let (a, b) = (fights(&mut f, 0), fights(&mut f, 1));
        if !a || !b {
            out.wins[0] += u32::from(a && !b);
            out.wins[1] += u32::from(b && !a);
            ended = t;
            break;
        }
    }
    out.secs += f64::from(ended) / 20.0;
    for s in 0..2 {
        out.lost[s] += 1.0 - count(&mut f, &ids[s]) as f64 / start[s] as f64;
    }
}

/// Ride off when an enemy is within four tiles, otherwise close to range.
fn kite(f: &mut Field, s: usize, ids: &[Vec<u64>; 2]) {
    let foes: Vec<V2> = ids[1 - s].iter().flat_map(|&i| f.men(i)).collect();
    for &id in &ids[s] {
        let Some(at) = get::<Route>(f.world(), id).map(|r| r.anchor) else { continue };
        let Some(near) = foes.iter().min_by_key(|p| dist2(**p, at)) else { continue };
        let gap = dist(*near, at);
        let away = steer::unit(at.sub(*near));
        let reach = company_def(get::<Company>(f.world(), id).unwrap().kind).range;
        if gap < fx!("4") {
            let mut to = at.add(away.scale(fx!("9")));
            // Bend round the edge of the field instead of running into it.
            if to.x < fx!("4") || to.y < fx!("4") || to.x > fx!("68") || to.y > fx!("68") {
                to = at.add(V2::new(-away.y, away.x).scale(fx!("9")));
            }
            let to = V2::new(to.x.clamp(fx!("2"), fx!("70")), to.y.clamp(fx!("2"), fx!("70")));
            f.order(s as u64 + 1, &[id], Intent::to(Task::March, to));
        } else if gap > reach {
            f.order(s as u64 + 1, &[id], Intent::to(Task::Advance, *near));
        }
    }
}

fn strike_the_anvil(f: &mut Field, s: usize, ids: &[Vec<u64>; 2], t: u32, brace: bool, ahead: i32) {
    let player = s as u64 + 1;
    let kind = |f: &mut Field, id: u64| get::<Company>(f.world(), id).map(|c| company_def(c.kind).role);
    for &id in &ids[s] {
        let Some(role) = kind(f, id) else { continue };
        let engaged = ids[s].iter().any(|&i| kind(f, i) == Some(Role::Foot) && get::<Contact>(f.world(), i).is_some_and(|c| c.locked));
        match role {
            Role::Foot | Role::Missile if t == 0 && !brace => {
                f.order(player, &[id], Intent::to(Task::Advance, Tile::new(36, 36).centre()))
            }
            Role::Foot if t == 0 => f.give(player, PlayerCommand::Drill { companies: vec![id], drill: Drill::Brace }),
            Role::Horse if t == 0 => f.order(player, &[id], Intent::to(Task::March, Tile::new(36 + 4 * ahead, 10).centre())),
            Role::Horse if t.is_multiple_of(20) && engaged => {
                let Some(at) = get::<Route>(f.world(), id).map(|r| r.anchor) else { continue };
                let marks: Vec<(u64, V2)> = ids[1 - s]
                    .iter()
                    .filter_map(|&i| Some((i, get::<Route>(f.world(), i)?.anchor)))
                    .collect();
                let busy = get::<Contact>(f.world(), id).is_some_and(|c| c.foe != 0);
                // A charge is worth most in the back of a man on foot.
                let rides = |f: &mut Field, id: u64| kind(f, id) == Some(Role::Horse);
                let marks: Vec<(bool, Fx, u64, V2)> = marks.iter().map(|m| (rides(f, m.0), dist2(m.1, at), m.0, m.1)).collect();
                if let Some(&(.., foe, to)) = marks.iter().min_by_key(|m| (m.0, m.1, m.2))
                    && !busy
                {
                    f.order(player, &[id], Intent { subject: foe, ..Intent::to(Task::Attack, to) });
                    f.give(player, PlayerCommand::Drill { companies: vec![id], drill: Drill::Charge });
                }
            }
            _ => {}
        }
    }
}

fn report(name: &str, art: &str, sides: [Side; 2], runs: u32) {
    judged(name, art, sides, runs, (0.0, 100.0));
}

fn judged(name: &str, art: &str, sides: [Side; 2], runs: u32, meant: (f64, f64)) {
    let only = std::env::args().nth(2);
    if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) {
        return;
    }
    let mut r = Result::default();
    let all: Vec<u32> = (0..runs).collect();
    for some in all.chunks(7) {
        let ended: Vec<Result> = std::thread::scope(|s| {
            let going: Vec<_> = some
                .iter()
                .map(|&run| {
                    let (told, sides) = (only.is_some() && run == 0, &sides);
                    s.spawn(move || {
                        let mut one = Result { told, ..Result::default() };
                        trial(art, sides, run, &mut one);
                        one
                    })
                })
                .collect();
            going.into_iter().map(|g| g.join().expect("a trial ends")).collect()
        });
        for one in ended {
            r.secs += one.secs;
            r.held.extend(one.held);
            r.at_break.extend(one.at_break);
            for s in 0..2 {
                r.wins[s] += one.wins[s];
                r.lost[s] += one.lost[s];
            }
        }
    }
    let n = f64::from(runs);
    let at_break = if r.at_break.is_empty() { f64::NAN } else { 100.0 * r.at_break.iter().sum::<f64>() / r.at_break.len() as f64 };
    println!(
        "{name:52} {:>4.0}% {:>4.0}% {:>8.0}% {:>6.0}% {:>9.0}% {:>7.0} s {:>5.0} s{}",
        100.0 * f64::from(r.wins[0]) / n,
        100.0 * f64::from(r.wins[1]) / n,
        100.0 * r.lost[0] / n,
        100.0 * r.lost[1] / n,
        at_break,
        r.secs / n,
        r.held.iter().sum::<f64>() / r.held.len().max(1) as f64,
        match 100.0 * f64::from(r.wins[0]) / n {
            won if won < meant.0 => format!("   meant {:.0} or more", meant.0),
            won if won > meant.1 => format!("   meant {:.0} or less", meant.1),
            _ => String::new(),
        }
    );
}

/// Wins out of a hundred the first is meant to have of the second when both simply
/// walk at each other: what each kind is for, and what it has to fear.
fn meant(a: CompanyKind, b: CompanyKind) -> (f64, f64) {
    use CompanyKind::*;
    match (a, b) {
        (Levy, Sergeants | Knights | Mamluks) => (0.0, 25.0),
        (Levy, SpearGuard) => (10.0, 45.0),
        // Bowmen alone in a field are anybody's who reaches them.
        (Levy, Archers) => (20.0, 60.0),
        (Levy, Crossbows) => (40.0, 85.0),
        (Levy, Turcopoles | Turkmens) => (50.0, 100.0),
        (Levy, Naffatun) => (60.0, 100.0),
        (Sergeants, SpearGuard) => (40.0, 75.0),
        (Sergeants, Archers) => (70.0, 100.0),
        (Sergeants, Turkmens) => (70.0, 100.0),
        (Sergeants, Mamluks) => (40.0, 75.0),
        (Sergeants, Naffatun) => (40.0, 80.0),
        (Crossbows, SpearGuard | Archers) => (0.0, 40.0),
        (Crossbows, Mamluks) => (50.0, 85.0),
        (Crossbows, Turkmens | Naffatun) => (65.0, 100.0),
        (Knights, SpearGuard) => (5.0, 30.0),
        (Knights, Mamluks) => (40.0, 65.0),
        (Knights, _) => (75.0, 100.0),
        (Turcopoles, SpearGuard | Mamluks) => (0.0, 30.0),
        (Turcopoles, Archers) => (60.0, 90.0),
        (Turcopoles, Turkmens) => (30.0, 60.0),
        (Turcopoles, Naffatun) => (70.0, 95.0),
        _ => (0.0, 100.0),
    }
}

fn header(title: &str) {
    println!("\n{title}");
    println!("{:52} {:>5} {:>5} {:>9} {:>7} {:>10} {:>9} {:>7}", "", "win A", "win B", "lost A", "lost B", "at break", "length", "held");
}

/// Fights between hosts drawn by lot, one line each: what either side brought and
/// who won. `scripts/odds.py` fits the bots' judgement of a fight to them.
fn draws(fights: u32) {
    use CompanyKind::*;
    let art = meadow(72);
    for kind in [Levy, Sergeants, Crossbows, Knights, Turcopoles, SpearGuard, Archers, Turkmens, Mamluks] {
        let d = company_def(kind);
        let (bite, armor) = (saladin_sim::combat::DAMAGE_MATRIX[d.damage as usize], d.armor as usize);
        println!(
            "# {kind:?} {:?} {} {} {} {} {} {} {} {}",
            d.role, d.hp, d.attack, d.strike_ticks, d.charge, u8::from(d.braces), d.men, d.weight, armor
        );
        println!("% {kind:?} {} {} {} {}", bite[0], bite[1], bite[2], bite[3]);
    }
    let next = std::sync::atomic::AtomicU32::new(0);
    std::thread::scope(|s| {
        for _ in 0..16 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n >= fights {
                        break;
                    }
                    let roll = |salt: u32, of: u32| hash2_u32(n as i32, 0x51, salt) % of;
                    let points = 2.0 + f64::from(roll(1, 60)) / 10.0;
                    let sides: [Side; 2] = std::array::from_fn(|side| {
                        let own = 100 * (side as u32 + 1);
                        let kinds = if roll(own, 2) == 0 {
                            [Sergeants, Sergeants, Knights, Crossbows, Turcopoles, Levy]
                        } else {
                            [SpearGuard, SpearGuard, Mamluks, Archers, Turkmens, Levy]
                        };
                        let mut left = points * (0.75 + f64::from(roll(own + 1, 50)) / 100.0);
                        let mut army = Vec::new();
                        while left > 0.3 && army.len() < 14 {
                            let kind = kinds[roll(own + 2 + army.len() as u32, if points > 3.0 { 11 } else { 10 }) as usize / 2];
                            let def = company_def(kind);
                            let weight: f64 = def.weight.to_num();
                            let share = (left / weight).min(1.0);
                            army.push((kind, ((share * f64::from(def.men)) as usize).max(3)));
                            left -= weight * share;
                        }
                        Side { army, plan: vec![(0, Plan::Captain)], place: (0, 0), facing: None }
                    });
                    let mut out = Result::default();
                    trial(&art, &sides, n % 23, &mut out);
                    let says = |s: &Side| s.army.iter().map(|(k, m)| format!("{k:?}:{m}")).collect::<Vec<_>>().join(",");
                    println!("{} {} {} {:.3} {:.3}", says(&sides[0]), says(&sides[1]), out.wins[0], out.lost[0], out.lost[1]);
                }
            });
        }
    });
}

fn main() {
    use CompanyKind::*;
    if std::env::args().nth(1).as_deref() == Some("draws") {
        return draws(std::env::args().nth(2).and_then(|n| n.parse().ok()).unwrap_or(2000));
    }
    let runs = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or(10);
    let field = meadow(72);

    header("equal cost, both sides advance");
    let fighters = [Levy, Sergeants, Crossbows, Knights, Turcopoles, SpearGuard, Archers, Turkmens, Mamluks, Naffatun];
    let budget = 2.0 * worth(Sergeants);
    for (n, &a) in fighters.iter().enumerate() {
        for &b in &fighters[n + 1..] {
            let (da, db) = (company_def(a), company_def(b));
            if da.side.is_some() && da.side == db.side {
                continue;
            }
            let name = format!("{} v {}", da.label, db.label);
            judged(&name, &field, [Side::bought(a, budget), Side::bought(b, budget)], runs, meant(a, b));
        }
    }

    header("mixed armies of equal cost: Crusaders v Ayyubids, both under a captain");
    let hosts = [
        ("a line", [0.55, 0.25, 0.2, 0.0]),
        ("shooters", [0.35, 0.45, 0.0, 0.2]),
        ("horse", [0.35, 0.15, 0.3, 0.2]),
    ];
    for (ours, a) in hosts {
        for (theirs, b) in hosts {
            let sides = [host(Faction::Crusader, 2600.0, a), host(Faction::Ayyubid, 2600.0, b)];
            report(&format!("mixed, {ours} v {theirs}"), &field, sides, runs);
        }
    }

    header("whole companies, as realms near their limit lead them");
    let led = |of: &[(CompanyKind, usize)]| {
        let army = of.iter().flat_map(|&(k, n)| vec![(k, usize::from(company_def(k).men)); n]).collect();
        Side { army, plan: vec![(0, Plan::Captain)], place: (0, 0), facing: None }
    };
    let stages = [
        ("early", led(&[(Sergeants, 3)]), led(&[(SpearGuard, 4)])),
        ("early with bows", led(&[(Sergeants, 2), (Crossbows, 1)]), led(&[(SpearGuard, 2), (Archers, 2)])),
        ("middle", led(&[(Sergeants, 3), (Crossbows, 1), (Knights, 2)]), led(&[(SpearGuard, 3), (Archers, 2), (Mamluks, 1), (Turkmens, 2)])),
        ("late", led(&[(Sergeants, 3), (Crossbows, 1), (Knights, 3)]), led(&[(SpearGuard, 4), (Archers, 2), (Mamluks, 3)])),
        ("late, light horse", led(&[(Sergeants, 3), (Knights, 3), (Turcopoles, 1)]), led(&[(SpearGuard, 4), (Mamluks, 3), (Turkmens, 1)])),
    ];
    for (name, a, b) in stages {
        report(&format!("led {name}"), &field, [a, b], runs);
    }

    header("the same men, better or worse placed (A has the idea)");
    let two = |k| Side::of(vec![(k, usize::from(company_def(k).men)); 2]);
    let hold = [(0, Plan::Drill(Drill::Brace))];
    let charge = |at| [(0, Plan::Advance), (at, Plan::Drill(Drill::Charge))];
    let one = |k| Side::of(vec![(k, usize::from(company_def(k).men))]);
    for (a, b) in [(Sergeants, SpearGuard), (Sergeants, Sergeants), (SpearGuard, SpearGuard), (Sergeants, Mamluks), (Levy, Levy)] {
        report(&format!("one of {} v one of {}", company_def(a).label, company_def(b).label), &field, [one(a), one(b)], runs);
    }
    let backed = |foot, bows| Side::of([one(foot), one(bows)].into_iter().flat_map(|s| s.army).collect());
    report("sergeants and crossbows v two of sergeants", &field, [backed(Sergeants, Crossbows), two(Sergeants)], runs);
    report("sergeants and crossbows v one of mamluks", &field, [backed(Sergeants, Crossbows), one(Mamluks)], runs);
    report("spears and archers v two of spears", &field, [backed(SpearGuard, Archers), two(SpearGuard)], runs);
    report("spears and archers v sergeants and crossbows", &field, [backed(SpearGuard, Archers), backed(Sergeants, Crossbows)], runs);
    report("sergeants v sergeants, head on", &field, [two(Sergeants), two(Sergeants)], runs);
    let mut flank = two(Sergeants);
    flank.place = (-16, -9);
    report("sergeants from the flank v holding line", &field, [flank, two(Sergeants).told(&hold)], runs);
    report("knights walk into sergeants", &field, [two(Knights), two(Sergeants)], runs);
    report("knights charge sergeants", &field, [two(Knights).told(&charge(20)), two(Sergeants)], runs);
    report("knights charge braced sergeants", &field, [two(Knights).told(&charge(20)), two(Sergeants).told(&hold)], runs);
    let same_price = |k, of| Side::bought(k, 2.0 * worth(of));
    report("knights walk into spears of equal cost", &field, [two(Knights), same_price(SpearGuard, Knights)], runs);
    report("knights charge spears of equal cost", &field, [two(Knights).told(&charge(20)), same_price(SpearGuard, Knights)], runs);
    report("knights charge braced spears of equal cost", &field, [two(Knights).told(&charge(20)), same_price(SpearGuard, Knights).told(&hold)], runs);
    report("knights charge archers", &field, [two(Knights).told(&charge(20)), two(Archers)], runs);
    report("mamluks charge sergeants", &field, [two(Mamluks).told(&charge(20)), two(Sergeants)], runs);
    let wedge = [(0, Plan::Shape(Shape::Wedge)), (0, Plan::Advance), (60, Plan::Drill(Drill::Charge))];
    report("sergeants in wedge charge sergeants", &field, [two(Sergeants).told(&wedge), two(Sergeants)], runs);
    report("turkmens stand and shoot v sergeants", &field, [two(Turkmens), two(Sergeants)], runs);
    report("turkmens kite sergeants", &field, [two(Turkmens).told(&[(0, Plan::Kite)]), two(Sergeants)], runs);
    report("turkmens kite crossbows", &field, [two(Turkmens).told(&[(0, Plan::Kite)]), two(Crossbows)], runs);
    let screen = Side::of(vec![(SpearGuard, 12), (SpearGuard, 12), (Archers, 14)]);
    report("two of spears and one of archers v two of sergeants", &field, [screen.clone(), two(Sergeants)], runs);
    report("spears and archers v three of spears", &field, [screen, Side::of(vec![(SpearGuard, 12); 3])], runs);
    let army = Side::of(vec![(Sergeants, 12), (Sergeants, 12), (Crossbows, 12), (Knights, 8)]);
    report("one army all advancing v the same", &field, [army.clone(), army.clone()], runs);
    report("hammer and anvil v the same army advancing", &field, [army.clone().told(&[(0, Plan::HammerAndAnvil)]), army], runs);
    report("archers v braced sergeants", &field, [two(Archers), two(Sergeants).told(&hold)], runs);
}
