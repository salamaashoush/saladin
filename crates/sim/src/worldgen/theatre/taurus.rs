//! A mountain wall between a warm plain and a cold tableland.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shape {
    Single,
    Fork,
    Double,
    Cross,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sea {
    Dry,
    Coast,
    Gulf,
}

pub(super) fn draw(players: usize, d: &mut Dice) -> Plan {
    let shape = d.pick(&[Shape::Single, Shape::Fork, Shape::Double, Shape::Cross]);
    let sea = d.pick(&[Sea::Dry, Sea::Coast, Sea::Gulf]);
    let lakes = d.below(3);
    let mut p = Plan::new(Theatre::Taurus, fx!("7.6"), fx!("0.62"), fx!("0.0009"));
    p.cold = true;

    let bow = d.about(fx!("46"));
    let x = d.between(fx!("150"), fx!("185")) + if sea == Sea::Dry { Fx::ZERO } else { fx!("12") };
    let course: Vec<V2> = (0..10)
        .map(|k| {
            let y = START + (END - START) * k / 9;
            let t = (y - fx!("192")) / 170;
            v(x + bow * (Fx::ONE - t * t) + d.about(fx!("9")), y)
        })
        .collect();
    let range = Line::smooth(&course);
    let wall = p.range(range.clone(), d.between(fx!("33"), fx!("42")), Fx::ONE);
    p.rises.push(Rise { barrier: wall, left: false, by: fx!("1.7") });
    match sea {
        Sea::Dry => {}
        Sea::Coast => {
            let at = d.between(fx!("18"), fx!("42"));
            p.coast = Some(d.wander(at, fx!("14")));
        }
        Sea::Gulf => {
            p.coast = Some(d.wander(fx!("-40"), fx!("8")));
            p.bays.push(Bay { at: d.between(fx!("110"), fx!("270")), width: d.between(fx!("48"), fx!("64")), depth: d.between(fx!("100"), fx!("125")) });
        }
    }

    let y = d.between(fx!("110"), fx!("280"));
    let at = range.x_at(y);
    let head = v(at + fx!("95"), y - fx!("34"));
    let river = Line::smooth(&[
        head,
        v(at + fx!("48"), y - fx!("10")),
        v(at, y),
        v(at - fx!("45"), y + d.between(fx!("-10"), fx!("22"))),
        v(at - fx!("90"), y + d.between(fx!("-20"), fx!("30"))),
        v(START, y + d.about(fx!("30"))),
    ]);
    let fall = vec![(Fx::ZERO, fx!("1.95")), (fx!("0.22"), fx!("1.55")), (fx!("0.5"), fx!("0.35")), (Fx::ONE, fx!("-0.05"))];
    p.trunks.push(Trunk { line: river.clone(), width: fx!("3.6"), fall });
    p.gate(On::Barrier(wall), v(at, y), Opening::Gorge);
    let lower = Line::new(river.points.iter().copied().filter(|q| q.x < at - fx!("24")).collect());
    p.open_up(d, On::River, &lower, 2, &[Opening::Ford, Opening::Bridge], fx!("40"));
    p.basins.push(Basin { at: head, radius: v(fx!("17"), fx!("24")), level: Some(fx!("1.95")), salt: false });

    let high = y < fx!("192");
    match shape {
        Shape::Single => {}
        Shape::Fork => {
            let y = if high { y + fx!("90") } else { y - fx!("90") };
            let s = if high { Fx::ONE } else { -Fx::ONE };
            let x = range.x_at(y);
            let k = p.spur(&[v(x, y), v(x + fx!("60"), y + s * 14), v(x + fx!("130"), y - s * 4), v(END, y + s * 30)], fx!("24"), fx!("0.7"));
            let line = p.barriers[k].line.clone();
            p.open_up(d, On::Barrier(k), &line, 2 + players / 6, &[Opening::Pass, Opening::Gap], fx!("45"));
        }
        Shape::Double => {
            let off = d.between(fx!("78"), fx!("90"));
            let line = Line::new(range.shifted(v(-off, Fx::ZERO)));
            let k = p.range(line.clone(), fx!("20"), fx!("0.5"));
            let (at, _) = line.points.iter().map(|q| (*q, river.near(*q).side.abs())).min_by_key(|(_, far)| *far).expect("a course has points");
            p.gate(On::Barrier(k), at, Opening::Gorge);
            p.open_up(d, On::Barrier(k), &line, 2 + players / 6, &[Opening::Gap, Opening::Pass], fx!("55"));
        }
        Shape::Cross => {
            let y = if high { y + fx!("80") } else { y - fx!("80") };
            let x = range.x_at(y);
            let k = p.spur(&[v(x, y), v(x - fx!("50"), y + fx!("8")), v(x - fx!("105"), y - fx!("6")), v(START, y + fx!("10"))], fx!("17"), fx!("0.55"));
            let line = p.barriers[k].line.clone();
            p.open_up(d, On::Barrier(k), &line, 2 + players / 6, &[Opening::Pass, Opening::Gap], fx!("40"));
        }
    }
    let count = 2 + d.below(2) + players / 5;
    p.open_up(d, On::Barrier(wall), &range, count, &[Opening::Pass, Opening::Gap, Opening::High], fx!("52"));
    for k in 0..lakes {
        let at = v(x + d.between(fx!("110"), fx!("170")), [fx!("70"), fx!("300")][k] + d.about(fx!("20")));
        let radius = v(d.between(fx!("12"), fx!("20")), d.between(fx!("12"), fx!("24")));
        p.basins.push(Basin { at, radius, level: Some(fx!("1.9")), salt: k == 1 });
    }
    p.features.push(Feature { country: Country::Cones, at: v(x + d.between(fx!("100"), fx!("150")), d.between(fx!("120"), fx!("260"))), radius: d.between(fx!("24"), fx!("34")) });
    p.name = format!("{shape:?} {sea:?} {lakes} Lakes");
    p
}
