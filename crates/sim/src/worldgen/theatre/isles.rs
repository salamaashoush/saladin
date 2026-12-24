//! An island sea. Homes come in equal shares: every home isle seats the same
//! number of players, whatever the form.

use super::*;
use crate::worldgen::line::heading;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    Arc,
    Ring,
    Scatter,
    Caldera,
    Twin,
    Straits,
    Cluster,
    Spine,
    Crescent,
    Mainland,
}

fn isle(isles: &mut Vec<Isle>, at: V2, turn: Fx, length: Fx, radius: Fx, bend: Fx, seats: usize) {
    let d = heading(turn);
    let n = v(-d.y, d.x);
    let points = [
        at.sub(d.scale(length / 2)),
        at.sub(d.scale(length / 5)).add(n.scale(bend)),
        at.add(d.scale(length * fx!("0.22"))).add(n.scale(bend * fx!("0.7"))),
        at.add(d.scale(length / 2)),
    ];
    isles.push(Isle { line: Line::smooth(&points), radius, seats });
}

fn round(isles: &mut Vec<Isle>, turn: Fx, at: V2, radius: Fx) {
    isle(isles, at, turn, radius, radius, Fx::ZERO, 0);
}

/// Homes on a ring that reaches into the corners of the square.
fn around(turn: Fx, reach: Fx) -> V2 {
    let d = heading(turn);
    let corner = (d.x * d.y).abs() * 2;
    MIDDLE.add(d.scale(reach * (Fx::ONE + corner * fx!("0.26"))))
}

pub(super) fn draw(players: usize, dice: &mut Dice) -> Plan {
    let even = players.is_multiple_of(2);
    let mut forms = vec![Form::Crescent, Form::Ring];
    if players <= 6 {
        forms.extend([Form::Caldera, Form::Arc, Form::Scatter]);
    }
    // Long shores have no spot equally far from many homes.
    if players <= 4 {
        forms.push(Form::Spine);
    }
    if players <= 3 {
        forms.push(Form::Mainland);
    }
    if even {
        forms.extend([Form::Twin, Form::Straits]);
    }
    if matches!(players, 6 | 8) {
        forms.extend([Form::Cluster, Form::Cluster]);
    }
    let form = dice.pick(&forms);
    let mut p = Plan::new(Theatre::Isles, fx!("4.8"), fx!("0.6"), fx!("0.0004"));
    let mut isles: Vec<Isle> = Vec::new();
    // Fewer homes mean more room for each.
    let room = ((fx!("5.5") - Fx::from_num(players)) * fx!("0.2")).clamp(Fx::ZERO, fx!("0.5"));
    let few = Fx::from_num(8 - players.min(8) as i32) / 6;

    match form {
        Form::Arc => {
            let start = dice.between(fx!("-0.1"), fx!("0.04"));
            let homes = players.max(4);
            let step = fx!("0.52") / Fx::from_num(homes as i32 - 1);
            for k in 0..homes {
                let turn = start + step * k as i64;
                let at = v(fx!("120"), fx!("120")).add(heading(turn).scale(fx!("190")));
                let (length, radius, bend) = (dice.between(fx!("26"), fx!("38")) + few * 36, dice.between(fx!("25"), fx!("30")), dice.about(fx!("9")));
                isle(&mut isles, at, turn + fx!("0.25"), length, radius, bend, usize::from(k < players));
            }
            round(&mut isles, dice.up_to(Fx::ONE), v(fx!("130"), fx!("140")), fx!("28"));
        }
        Form::Ring | Form::Caldera => {
            let start = dice.up_to(Fx::ONE);
            for k in 0..players.max(3) {
                let turn = start + Fx::from_num(k as i32) / players.max(3) as i64;
                let around_each = fx!("700") / players.max(3) as i64;
                // Leave a channel wide enough for a fleet between neighbours.
                let fits = around_each - fx!("95");
                let length = fits.min(if form == Form::Caldera { fx!("90") } else { dice.between(fx!("52"), fx!("68")) }).max(fx!("16"));
                let bend = if form == Form::Caldera { fx!("-16") } else { fx!("-8") };
                isle(&mut isles, around(turn, fx!("128")), turn + fx!("0.25"), length, dice.between(fx!("26"), fx!("30")), bend, usize::from(k < players));
            }
            round(&mut isles, dice.up_to(Fx::ONE), MIDDLE, if form == Form::Caldera { fx!("32") } else { fx!("28") });
            if form == Form::Ring && players <= 5 {
                let side = heading(start + dice.up_to(Fx::ONE)).scale(fx!("52"));
                round(&mut isles, dice.up_to(Fx::ONE), MIDDLE.add(side), fx!("13"));
            }
        }
        Form::Scatter => {
            let mut at: Vec<V2> = Vec::new();
            for _ in 0..500 {
                let q = v(dice.between(fx!("58"), fx!("326")), dice.between(fx!("58"), fx!("326")));
                if at.iter().all(|a| dist(*a, q) > fx!("112") + room * 60) {
                    at.push(q);
                }
            }
            // Homes are the outermost isles, so none is shut in by the others.
            at.sort_by_key(|q| std::cmp::Reverse(dist(*q, MIDDLE)));
            for (k, q) in at.into_iter().enumerate() {
                let home = k < players;
                let (length, radius) = if home { (dice.between(fx!("44"), fx!("60")), fx!("28")) } else { (dice.between(fx!("20"), fx!("40")), fx!("21")) };
                let (turn, bend) = (dice.up_to(Fx::ONE), dice.about(fx!("9")));
                isle(&mut isles, q, turn, length, radius, bend, usize::from(home));
            }
        }
        Form::Twin => {
            for side in [-1, 1] {
                let at = v(MIDDLE.x + fx!("92") * side, MIDDLE.y + dice.about(fx!("16")));
                let (turn, bend) = (fx!("0.25") + dice.about(fx!("0.05")), dice.about(fx!("16")));
                isle(&mut isles, at, turn, dice.between(fx!("190"), fx!("225")), dice.between(fx!("38"), fx!("46")), bend, players / 2);
            }
            for y in [fx!("90"), fx!("292")] {
                let at = v(MIDDLE.x + dice.about(fx!("6")), y + dice.about(fx!("20")));
                round(&mut isles, dice.up_to(Fx::ONE), at, if y < MIDDLE.y { fx!("26") } else { fx!("14") });
            }
        }
        Form::Straits => {
            for side in [-1, 1] {
                let at = v(MIDDLE.x + fx!("196") * side, MIDDLE.y);
                isle(&mut isles, at, fx!("0.25"), fx!("520"), fx!("104"), dice.about(fx!("18")), players / 2);
            }
            for k in 0..3 {
                let at = v(MIDDLE.x + dice.about(fx!("16")), fx!("80") + fx!("112") * k);
                let radius = if k == 1 { fx!("28") } else { dice.between(fx!("13"), fx!("19")) };
                round(&mut isles, dice.up_to(Fx::ONE), at, radius);
            }
        }
        Form::Cluster => {
            let homes = players / 2;
            let start = dice.up_to(Fx::ONE);
            for k in 0..homes {
                let turn = start + Fx::from_num(k as i32) / homes as i64;
                let bend = dice.about(fx!("14"));
                isle(&mut isles, around(turn, fx!("116")), turn + fx!("0.25"), dice.between(fx!("88"), fx!("104")), fx!("34"), bend, 2);
            }
            round(&mut isles, dice.up_to(Fx::ONE), MIDDLE, fx!("28"));
        }
        Form::Spine => {
            let turn = dice.between(fx!("0.08"), fx!("0.17"));
            let across = heading(turn + fx!("0.25"));
            let bend = dice.about(fx!("24"));
            isle(&mut isles, MIDDLE, turn, fx!("270"), dice.between(fx!("56"), fx!("66")), bend, players);
            for (side, reach) in [(1, fx!("138")), (-1, fx!("138"))] {
                for along in [fx!("-46"), fx!("50")] {
                    let at = MIDDLE.add(across.scale(reach * side)).add(heading(turn).scale(along + dice.about(fx!("14"))));
                    let radius = dice.between(fx!("17"), fx!("23"));
                    round(&mut isles, dice.up_to(Fx::ONE), at, radius);
                }
            }
        }
        Form::Crescent => {
            let open = dice.up_to(Fx::ONE);
            let points: Vec<V2> = (0..9).map(|k| around(open + fx!("0.11") + fx!("0.78") * k / 8, fx!("112"))).collect();
            isles.push(Isle { line: Line::smooth(&points), radius: fx!("44"), seats: players });
            round(&mut isles, dice.up_to(Fx::ONE), MIDDLE, fx!("28"));
            round(&mut isles, dice.up_to(Fx::ONE), around(open, fx!("120")), fx!("17"));
        }
        Form::Mainland => {
            isle(&mut isles, v(fx!("4"), MIDDLE.y), fx!("0.25"), fx!("520"), fx!("142"), dice.about(fx!("14")), players);
            for y in [fx!("70"), fx!("192"), fx!("314")] {
                let at = v(fx!("250") + dice.about(fx!("16")), y + dice.about(fx!("16")));
                let radius = dice.between(fx!("20"), fx!("27"));
                round(&mut isles, dice.up_to(Fx::ONE), at, radius);
            }
        }
    }
    if !matches!(form, Form::Mainland | Form::Straits | Form::Crescent | Form::Spine) {
        for i in isles.iter_mut().filter(|i| i.seats > 0) {
            let middle = i.line.at(i.line.length() / 2);
            let points = i.line.points.iter().map(|q| q.sub(middle).scale(Fx::ONE + room).add(middle)).collect();
            i.line = Line::new(points);
            i.radius *= Fx::ONE + room;
        }
    }
    let to_the_edge = matches!(form, Form::Mainland | Form::Straits);
    p.isles = if to_the_edge { isles } else { fit(isles, dice) };

    let settled = p.isles.clone();
    skerries(&mut p.isles, dice);

    for isle in settled {
        let length = isle.line.length();
        if to_the_edge && isle.seats > 0 {
            let inland = if isle.line.first().x < MIDDLE.x { fx!("0.30") } else { fx!("-0.30") };
            let spine = Line::new(isle.line.shifted(v(isle.radius * inland, Fx::ZERO)));
            let bends: Vec<V2> = (0..=8).map(|k| spine.at(spine.length() * k / 8).add(v(dice.about(fx!("26")), Fx::ZERO))).collect();
            let line = Line::smooth(&bends);
            let k = p.range(line.clone(), isle.radius * fx!("0.22"), fx!("0.9"));
            p.open_up(dice, On::Barrier(k), &line, 3 + players / 4, &[Opening::Gap, Opening::Pass, Opening::High], fx!("48"));
        } else if length > fx!("150") {
            // Run the ridge out into the water so nobody walks round its ends.
            let mut course = isle.line.points.clone();
            let reach = isle.radius + fx!("14");
            let (a, b) = (course[0].sub(course[1]), course[course.len() - 1].sub(course[course.len() - 2]));
            course.insert(0, course[0].add(a.scale(reach / a.len())));
            course.push(course[course.len() - 1].add(b.scale(reach / b.len())));
            let line = Line::new(course);
            let k = p.range(line.clone(), isle.radius * fx!("0.5"), Fx::ONE);
            let count = (length / 90).to_num::<usize>() + players / 4;
            p.open_up(dice, On::Barrier(k), &line, count.max(2), &[Opening::Pass, Opening::Gap, Opening::High], fx!("46"));
        } else {
            let lift = dice.between(fx!("0.4"), fx!("0.9"));
            p.hill(isle.line.clone(), isle.radius * fx!("0.55"), lift);
        }
    }
    if form == Form::Caldera || dice.chance(40) {
        let isle = p.isles.iter().rfind(|i| i.seats == 0).unwrap_or(&p.isles[0]);
        p.features.push(Feature { country: Country::Cones, at: isle.line.at(isle.line.length() / 2), radius: fx!("16") });
    }
    p.name = format!("{form:?}");
    p
}

/// Specks of land out in open water.
fn skerries(isles: &mut Vec<Isle>, dice: &mut Dice) {
    let mut left = 5;
    for _ in 0..60 {
        let at = v(dice.between(fx!("16"), fx!("368")), dice.between(fx!("16"), fx!("368")));
        let radius = dice.between(fx!("6"), fx!("10"));
        let clear = isles.iter().all(|i| i.line.near(at).side.abs() > i.radius + radius + fx!("20") && i.line.points.iter().all(|q| dist(*q, at) > i.radius + radius + fx!("20")));
        if left > 0 && clear {
            round(isles, dice.up_to(Fx::ONE), at, radius);
            left -= 1;
        }
    }
}

/// Scale the group to fill the square, then fatten each isle.
fn fit(isles: Vec<Isle>, dice: &mut Dice) -> Vec<Isle> {
    let (mut lo, mut hi) = (v(Fx::MAX, Fx::MAX), v(Fx::MIN, Fx::MIN));
    for i in &isles {
        for q in &i.line.points {
            lo = v(lo.x.min(q.x - i.radius), lo.y.min(q.y - i.radius));
            hi = v(hi.x.max(q.x + i.radius), hi.y.max(q.y + i.radius));
        }
    }
    let span = hi.sub(lo);
    let scale = fx!("1.12").min(fx!("352") / span.x).min(fx!("352") / span.y);
    let middle = lo.add(hi).scale(fx!("0.5"));
    isles
        .into_iter()
        .map(|i| {
            let points = i.line.points.iter().map(|q| q.sub(middle).scale(scale).add(MIDDLE)).collect();
            let fat = if i.seats > 0 { fx!("1.12") } else { dice.between(Fx::ONE, fx!("1.2")) };
            Isle { line: Line::new(points), radius: i.radius * scale.max(Fx::ONE) * fat, seats: i.seats }
        })
        .collect()
}
