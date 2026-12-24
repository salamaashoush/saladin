//! A river country: one long valley, its marshes and gorge, hills either side.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Course {
    Through,
    WestBend,
    EastBend,
    Confluence,
}

pub(super) fn draw(players: usize, d: &mut Dice) -> Plan {
    let course = d.pick(&[Course::Through, Course::WestBend, Course::EastBend, Course::Confluence]);
    let lake = d.chance(50);
    let sill = d.chance(60);
    let sea = course == Course::WestBend || d.chance(20);
    let jebels = 1 + d.below(3);
    let mut p = Plan::new(Theatre::Orontes, fx!("5.4"), fx!("0.6"), fx!("0.0010"));

    if sea {
        let x = d.between(fx!("18"), fx!("40"));
        p.coast = Some(d.wander(x, fx!("16")));
        p.bays.push(Bay { at: d.between(fx!("80"), fx!("300")), width: fx!("24"), depth: fx!("24") });
    }
    let x = d.between(fx!("170"), fx!("205"));
    let valley = d.wander(x, fx!("24"));
    let sway = d.wander(Fx::ZERO, fx!("9"));
    let off = d.between(fx!("52"), fx!("64"));
    let range = Line::new(valley.points.iter().zip(&sway.points).map(|(q, s)| v(q.x - off + s.x, q.y)).collect());
    let wall = p.range(range.clone(), d.between(fx!("24"), fx!("31")), Fx::ONE);

    let bend = d.between(fx!("240"), fx!("290"));
    let mut fall = vec![(Fx::ZERO, fx!("1.45")), (Fx::ONE, fx!("0.3"))];
    let mut river = valley.clone();
    match course {
        Course::WestBend => {
            let mut head = until(&valley, bend - fx!("14"));
            let at = range.x_at(bend);
            let turn = [
                head[head.len() - 1],
                v(at + fx!("30"), bend),
                v(at, bend + d.about(fx!("6"))),
                v(at - fx!("34"), bend + fx!("6")),
                v(fx!("10"), bend + d.about(fx!("20"))),
                v(fx!("-90"), bend),
            ];
            head.extend_from_slice(&Line::smooth(&turn).points[1..]);
            river = Line::new(head);
            fall = vec![(Fx::ZERO, fx!("1.45")), (fx!("0.6"), Fx::ONE), (fx!("0.85"), fx!("0.15")), (Fx::ONE, fx!("-0.1"))];
            p.gate(On::Barrier(wall), v(at, bend), Opening::Gorge);
        }
        Course::EastBend => {
            let mut head = until(&valley, bend - fx!("14"));
            let turn = [
                head[head.len() - 1],
                v(x + fx!("40"), bend + fx!("10")),
                v(x + fx!("110"), bend - fx!("10")),
                v(x + fx!("190"), bend + fx!("25")),
                v(END, bend),
            ];
            head.extend_from_slice(&Line::smooth(&turn).points[1..]);
            river = Line::new(head);
        }
        Course::Through | Course::Confluence => {}
    }
    p.trunks.push(Trunk { line: river.clone(), width: fx!("4.4"), fall });
    let count = 2 + d.below(2) + players / 5;
    p.open_up(d, On::Barrier(wall), &range, count, &[Opening::Gap, Opening::Pass, Opening::High], fx!("55"));
    p.open_up(d, On::River, &river, 4 + players / 4, &[Opening::Ford, Opening::Bridge, Opening::Causeway, Opening::Ford], fx!("48"));

    if course == Course::Confluence {
        let y = d.between(fx!("150"), fx!("240"));
        let joint = v(valley.x_at(y), y);
        let turn = [
            v(END, y - d.between(fx!("30"), fx!("80"))),
            v(x + fx!("190"), y - fx!("30")),
            v(x + fx!("110"), y - d.up_to(fx!("40"))),
            v(x + fx!("50"), y - fx!("10")),
            joint,
        ];
        let branch = Line::smooth(&turn);
        let t = river.near(joint).along / river.length();
        let level = fx!("1.45") + (fx!("0.3") - fx!("1.45")) * t;
        p.trunks.push(Trunk { line: branch.clone(), width: fx!("3.2"), fall: vec![(Fx::ZERO, fx!("1.8")), (Fx::ONE, level)] });
        p.open_up(d, On::River, &branch, 2, &[Opening::Ford, Opening::Bridge], fx!("45"));
    }
    if lake {
        p.lake_on(&valley, d.between(fx!("70"), fx!("110")), fx!("13"), fx!("20"));
    }
    let fen = d.between(fx!("150"), fx!("215"));
    p.features.push(Feature { country: Country::Marsh, at: v(valley.x_at(fen), fen), radius: d.between(fx!("24"), fx!("34")) });
    if sill {
        let y = if lake { fen + d.between(fx!("44"), fx!("54")) } else { fen - d.between(fx!("48"), fx!("60")) };
        let (bank, root) = (valley.x_at(y), range.x_at(y));
        let k = p.spur(&[v(root, y), v(bank - fx!("26"), y + fx!("4")), v(bank + fx!("3"), y)], fx!("13"), fx!("0.6"));
        p.gate(On::Barrier(k), v(bank, y), Opening::Gorge);
        let far = [v(bank + fx!("12"), y), v(bank + fx!("36"), y - fx!("6")), v(bank + fx!("66"), y + d.about(fx!("16")))];
        p.hill(Line::smooth(&far), fx!("13"), fx!("0.55"));
    }
    for k in 0..jebels {
        let at = v(x + d.between(fx!("66"), fx!("120")), fx!("60") + fx!("280") * (2 * k as i64 + 1) / (2 * jebels as i64) + d.about(fx!("18")));
        let (lean, half) = (d.about(fx!("0.5")), d.between(fx!("26"), fx!("44")));
        let ridge = [at.add(v(lean * half, -half)), at.add(v(fx!("6"), Fx::ZERO)), at.add(v(-lean * half, half))];
        p.hill(Line::smooth(&ridge), d.between(fx!("18"), fx!("26")), fx!("0.55"));
    }
    p.ramp = Some((x + fx!("50"), fx!("110"), fx!("1.1")));
    if d.chance(35) {
        p.features.push(Feature { country: Country::LavaField, at: v(x + fx!("135"), d.between(fx!("60"), fx!("320"))), radius: d.between(fx!("28"), fx!("38")) });
    }
    p.name = format!(
        "{course:?}{}{}{} {jebels} Jebel",
        if lake { " Lake" } else { "" },
        if sill { " Sill" } else { "" },
        if sea { " Sea" } else { "" },
    );
    p
}
