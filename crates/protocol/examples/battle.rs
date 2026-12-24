//! Matchups of equal cost, and the same men in better and worse positions.
//!
//! cargo run --release -p saladin-protocol --example battle [runs] [name]
//!
//! With a name only the matchups that contain it are fought, and the first run of
//! each is told second by second.

mod field;

use field::{Field, meadow};
use saladin_protocol::*;
use saladin_sim::*;

const LIMIT: u32 = 20 * 150;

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

fn trial(art: &str, sides: &[Side; 2], run: u32, out: &mut Result) {
    // Every other run the sides change ends, so the ground favours nobody.
    let swap = run % 2 == 1;
    let mut f = Field::new(art);
    let mut ids: [Vec<u64>; 2] = Default::default();
    for (s, side) in sides.iter().enumerate() {
        let west = (s == 0) != swap;
        for (n, &(kind, men)) in side.army.iter().enumerate() {
            let along = 36 + (n as i32 + 1) / 2 * if n % 2 == 0 { 6 } else { -6 } + side.place.0;
            // Bowmen stand behind whoever screens them.
            let screened = company_def(kind).role == Role::Missile && side.army.iter().any(|a| company_def(a.0).role == Role::Foot);
            let along = if screened { 36 + side.place.0 } else { along };
            let depth = if screened { 5 } else { 0 } + 9 + side.place.1 + run as i32 % 5 / 2;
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
    let mut broke = [0usize; 2];
    for t in 0..LIMIT {
        for s in 0..2 {
            for (_, plan) in sides[s].plan.iter().filter(|p| p.0 == t) {
                match *plan {
                    Plan::Advance => {}
                    Plan::Drill(drill) => f.give(s as u64 + 1, PlayerCommand::Drill { companies: ids[s].clone(), drill }),
                    Plan::Shape(shape) => shapes[s] = shape,
                    Plan::HammerAndAnvil => hammer[s] = true,
                    Plan::Kite => kiting[s] = true,
                }
            }
            let advances = sides[s].plan.iter().any(|p| p.0 == t && matches!(p.1, Plan::Advance));
            if advances {
                let goal = Tile::new(36, 36).centre();
                f.order(s as u64 + 1, &ids[s].clone(), Intent { shape: shapes[s], ..Intent::to(Task::Advance, goal) });
            }
            if hammer[s] {
                strike_the_anvil(&mut f, s, &ids, t, if swap == (s == 1) { 1 } else { -1 });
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
        for e in &f.world().resource::<Chronicle>().0 {
            if let Event::Broke { company } = e
                && let Some(&(_, s, men)) = sizes.iter().find(|x| x.0 == *company)
            {
                broke[s] += 1;
                let whole = sides[s].army[ids[s].iter().position(|i| i == company).unwrap()].1;
                out.at_break.push(1.0 - men as f64 / whole as f64);
            }
        }
        // Beaten when every company has run or is dead.
        let fights = |f: &mut Field, s: usize| {
            ids[s].iter().any(|&i| get::<Nerve>(f.world(), i).is_some_and(|n| n.breaks == 0))
        };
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

fn strike_the_anvil(f: &mut Field, s: usize, ids: &[Vec<u64>; 2], t: u32, ahead: i32) {
    let player = s as u64 + 1;
    let kind = |f: &mut Field, id: u64| get::<Company>(f.world(), id).map(|c| company_def(c.kind).role);
    for &id in &ids[s] {
        let Some(role) = kind(f, id) else { continue };
        let engaged = ids[s].iter().any(|&i| kind(f, i) == Some(Role::Foot) && get::<Contact>(f.world(), i).is_some_and(|c| c.locked));
        match role {
            Role::Foot if t == 0 => f.give(player, PlayerCommand::Drill { companies: vec![id], drill: Drill::Brace }),
            Role::Horse if t == 0 => f.order(player, &[id], Intent::to(Task::March, Tile::new(36 + 4 * ahead, 10).centre())),
            Role::Horse if t.is_multiple_of(20) && engaged => {
                let Some(at) = get::<Route>(f.world(), id).map(|r| r.anchor) else { continue };
                let marks: Vec<(u64, V2)> = ids[1 - s]
                    .iter()
                    .filter_map(|&i| Some((i, get::<Route>(f.world(), i)?.anchor)))
                    .collect();
                let busy = get::<Contact>(f.world(), id).is_some_and(|c| c.foe != 0);
                if let Some(&(foe, to)) = marks.iter().min_by_key(|m| dist2(m.1, at))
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
    let only = std::env::args().nth(2);
    if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) {
        return;
    }
    let mut r = Result::default();
    for run in 0..runs {
        r.told = only.is_some() && run == 0;
        trial(art, &sides, run, &mut r);
    }
    let n = f64::from(runs);
    let at_break = if r.at_break.is_empty() { f64::NAN } else { 100.0 * r.at_break.iter().sum::<f64>() / r.at_break.len() as f64 };
    println!(
        "{name:52} {:>4.0}% {:>4.0}% {:>8.0}% {:>6.0}% {:>9.0}% {:>7.0} s",
        100.0 * f64::from(r.wins[0]) / n,
        100.0 * f64::from(r.wins[1]) / n,
        100.0 * r.lost[0] / n,
        100.0 * r.lost[1] / n,
        at_break,
        r.secs / n
    );
}

fn header(title: &str) {
    println!("\n{title}");
    println!("{:52} {:>5} {:>5} {:>9} {:>7} {:>10} {:>9}", "", "win A", "win B", "lost A", "lost B", "at break", "length");
}

fn main() {
    use CompanyKind::*;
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
            report(&name, &field, [Side::bought(a, budget), Side::bought(b, budget)], runs);
        }
    }

    header("the same men, better or worse placed (A has the idea)");
    let two = |k| Side::of(vec![(k, usize::from(company_def(k).men)); 2]);
    let hold = [(0, Plan::Drill(Drill::Brace))];
    let charge = |at| [(0, Plan::Advance), (at, Plan::Drill(Drill::Charge))];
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
