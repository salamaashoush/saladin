//! The Levant: sea, coastal plain, a range, the rift, and dry country beyond.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lay {
    /// Coast, plain, range, rift, uplands, side by side.
    Shore,
    /// The range runs out to sea and pinches the plain to nothing.
    Headland,
    /// Two close ranges with the river trapped between them.
    Twin,
    /// No sea: the rift lies in the middle with hills on both sides.
    Inland,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Rift {
    SaltSea,
    Gulf,
    Gorge,
    Through,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum East {
    Scarp,
    Range,
    Slope,
}

pub(super) fn draw(players: usize, d: &mut Dice) -> Plan {
    let lay = d.pick(&[Lay::Shore, Lay::Shore, Lay::Headland, Lay::Twin, Lay::Inland]);
    let rift = match lay {
        Lay::Inland => d.pick(&[Rift::SaltSea, Rift::Gulf, Rift::Through]),
        Lay::Twin => d.pick(&[Rift::Gorge, Rift::Gorge, Rift::Through, Rift::SaltSea]),
        _ => d.pick(&[Rift::SaltSea, Rift::Gulf, Rift::Gorge, Rift::Through]),
    };
    let east = if lay == Lay::Twin { East::Range } else { d.pick(&[East::Scarp, East::Range, East::Slope]) };
    let gates = 2 + d.below(2) + players / 4;
    let mut p = Plan::new(Theatre::Outremer, fx!("5.8"), fx!("0.68"), fx!("0.0011"));

    let coast = match lay {
        Lay::Inland => fx!("-10"),
        Lay::Twin => d.between(fx!("34"), fx!("56")),
        _ => d.between(fx!("48"), fx!("82")),
    };
    if lay != Lay::Inland {
        p.coast = Some(d.wander(coast, fx!("20")));
        for _ in 0..1 + d.below(2) {
            let bay = Bay { at: d.between(fx!("70"), fx!("320")), width: d.between(fx!("16"), fx!("30")), depth: d.between(fx!("22"), fx!("42")) };
            p.bays.push(bay);
        }
        p.bays.push(Bay { at: d.between(fx!("90"), fx!("300")), width: d.between(fx!("10"), fx!("16")), depth: -d.between(fx!("22"), fx!("34")) });
    }

    let middle = coast + d.between(fx!("72"), fx!("92"));
    let range = if lay == Lay::Headland {
        let up = d.chance(50);
        let course = d.wander(Fx::ZERO, fx!("12"));
        let points = course.points.iter().map(|q| {
            let t = (q.y / 384).clamp(Fx::ZERO, Fx::ONE);
            let t = if up { t } else { Fx::ONE - t };
            v(coast - fx!("34") + (middle + fx!("26") - coast) * t * fx!("1.25") + q.x, q.y)
        });
        Line::new(points.collect())
    } else {
        d.wander(middle, fx!("20"))
    };
    let wall = p.range(range.clone(), d.between(fx!("26"), fx!("34")), Fx::ONE);

    let gap = if lay == Lay::Twin { d.between(fx!("52"), fx!("60")) } else { d.between(fx!("64"), fx!("78")) };
    let floor = d.wander(middle + gap, fx!("14"));
    let end = d.between(fx!("235"), fx!("300"));
    match rift {
        Rift::SaltSea => {
            p.trunks.push(Trunk { line: Line::new(until(&floor, end + fx!("26"))), width: fx!("3.6"), fall: vec![(Fx::ZERO, fx!("1.15")), (Fx::ONE, fx!("0.30"))] });
            let at = v(floor.x_at(end + fx!("26")), end + fx!("26"));
            p.basins.push(Basin { at, radius: v(d.between(fx!("11"), fx!("15")), d.between(fx!("28"), fx!("38"))), level: Some(fx!("0.28")), salt: true });
            p.lake_on(&floor, d.between(fx!("70"), fx!("130")), fx!("10"), fx!("17"));
        }
        Rift::Gulf => {
            let mut course = until(&floor, end - fx!("20"));
            course.push(v(floor.x_at(end - fx!("6")), end - fx!("6")));
            p.trunks.push(Trunk { line: Line::new(course), width: fx!("3.6"), fall: vec![(Fx::ZERO, fx!("1.5")), (Fx::ONE, fx!("-0.1"))] });
            let arm = floor.points.iter().copied().filter(|q| q.y > end - fx!("14")).collect();
            p.arms.push((Line::new(arm), d.between(fx!("11"), fx!("16"))));
            p.lake_on(&floor, d.between(fx!("70"), fx!("150")), fx!("11"), fx!("20"));
        }
        Rift::Gorge => {
            let mut course = until(&floor, end - fx!("14"));
            let x = range.x_at(end);
            let turn = [
                course[course.len() - 1],
                v(x + fx!("34"), end + fx!("2")),
                v(x, end + d.about(fx!("6"))),
                v(x - fx!("30"), end + fx!("4")),
                v(coast - fx!("30"), end + d.about(fx!("14"))),
                v(coast - fx!("90"), end),
            ];
            course.extend_from_slice(&Line::smooth(&turn).points[1..]);
            let fall = vec![(Fx::ZERO, fx!("1.5")), (fx!("0.62"), Fx::ONE), (fx!("0.86"), fx!("0.18")), (Fx::ONE, fx!("-0.1"))];
            p.trunks.push(Trunk { line: Line::new(course), width: fx!("3.6"), fall });
            p.gate(On::Barrier(wall), v(x, end), Opening::Gorge);
            p.lake_on(&floor, d.between(fx!("60"), fx!("120")), fx!("9"), fx!("15"));
        }
        Rift::Through => {
            p.trunks.push(Trunk { line: floor.clone(), width: fx!("3.8"), fall: vec![(Fx::ZERO, fx!("1.4")), (Fx::ONE, fx!("0.25"))] });
            p.lake_on(&floor, d.between(fx!("150"), fx!("240")), fx!("13"), fx!("24"));
        }
    }
    p.open_up(d, On::Barrier(wall), &range, gates, &[Opening::Gap, Opening::Pass, Opening::High, Opening::Pass], fx!("55"));
    let river = p.trunks[0].line.clone();
    p.open_up(d, On::River, &river, 3 + players / 6, &[Opening::Ford, Opening::Bridge, Opening::Ford], fx!("50"));

    let rise = match east {
        East::Scarp => {
            let off = d.between(fx!("22"), fx!("30"));
            let edge = d.wander(Fx::ZERO, fx!("11"));
            let course: Vec<V2> = edge.points.iter().map(|q| v(floor.x_at(q.y) + off + q.x.max(fx!("-8")), q.y)).collect();
            let k = p.scarp(Line::new(course));
            let line = p.barriers[k].line.clone();
            p.rises.push(Rise { barrier: k, left: false, by: fx!("1.9") });
            p.open_up(d, On::Barrier(k), &line, 3 + players / 6, &[Opening::Ramp, Opening::Ramp, Opening::Pass], fx!("55"));
            off
        }
        East::Range => {
            let off = d.between(fx!("46"), fx!("56"));
            let lift = if lay == Lay::Twin { Fx::ONE } else { fx!("0.8") };
            let line = d.wander(middle + gap + off, fx!("14"));
            let k = p.range(line.clone(), d.between(fx!("20"), fx!("26")), lift);
            let count = 2 + d.below(2) + players / 6;
            p.open_up(d, On::Barrier(k), &line, count, &[Opening::Gap, Opening::Pass, Opening::High], fx!("55"));
            p.rises.push(Rise { barrier: k, left: false, by: fx!("0.8") });
            off
        }
        East::Slope => {
            p.ramp = Some((middle + gap + fx!("18"), fx!("90"), fx!("1.5")));
            fx!("30")
        }
    };

    let spur = lay == Lay::Shore && d.chance(50);
    if spur {
        let y = d.between(fx!("110"), fx!("280"));
        let x = range.x_at(y);
        let k = p.spur(&[v(x, y), v(x - fx!("34"), y + d.about(fx!("8"))), v(coast - fx!("22"), y + d.about(fx!("14")))], fx!("12"), fx!("0.55"));
        let line = p.barriers[k].line.clone();
        let at = line.at(line.length() * d.between(fx!("0.52"), fx!("0.62")));
        p.gate(On::Barrier(k), at, Opening::Pass);
    }

    let beyond = middle + gap + rise + d.between(fx!("52"), fx!("70"));
    let (lava, sand) = d.pick(&[(true, false), (false, true), (true, true)]);
    if lava {
        p.features.push(Feature { country: Country::LavaField, at: v(beyond, d.between(fx!("80"), fx!("180"))), radius: d.between(fx!("30"), fx!("40")) });
    }
    if sand {
        p.features.push(Feature { country: Country::SandSea, at: v(beyond - fx!("6"), d.between(fx!("230"), fx!("320"))), radius: d.between(fx!("30"), fx!("40")) });
    }
    p.name = format!("{lay:?} {rift:?} {east:?}{}", if spur { " Spur" } else { "" });
    p
}
