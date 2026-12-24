use crate::{Fx, V2, fx, hash2};

#[derive(Clone, Copy)]
struct Region {
    center: V2,
    axis: V2,
    along: Fx,
    across: Fx,
}

impl Region {
    fn field(self, point: V2) -> Fx {
        let delta = V2::new(point.x - self.center.x, point.y - self.center.y);
        let along = (delta.x * self.axis.x + delta.y * self.axis.y) / self.along;
        let across = (delta.y * self.axis.x - delta.x * self.axis.y) / self.across;
        Fx::ONE - along * along - across * across
    }
}

pub(crate) struct Geography {
    regions: [Region; 3],
    gulf: Option<Region>,
    uplands: bool,
}

fn blend(a: Fx, b: Fx) -> Fx {
    let overlap = (fx!("0.3") - (a - b).abs()).max(Fx::ZERO) / fx!("0.3");
    a.max(b) + overlap * overlap * fx!("0.075")
}

impl Geography {
    pub(crate) fn new(seed: u64) -> Self {
        let random = |key| hash2(key, 719, seed ^ 0x9187_61af);
        let direction = V2::new(random(1) - fx!("0.5"), random(2) - fx!("0.5"));
        let axis = if direction.len() < fx!("0.01") { V2::new(Fx::ONE, Fx::ZERO) }
            else { V2::new(direction.x / direction.len(), direction.y / direction.len()) };
        let normal = V2::new(-axis.y, axis.x);
        let center = V2::new(fx!("115") + random(3) * fx!("154"), fx!("115") + random(4) * fx!("154"));
        let reach = fx!("45") + random(5) * fx!("85");
        let bend = (random(6) - fx!("0.5")) * fx!("170");
        let point = |along: Fx, across: Fx| V2::new(
            center.x + axis.x * along + normal.x * across,
            center.y + axis.y * along + normal.y * across);
        let region = |key, center| Region {
            center, axis,
            along: fx!("116") + random(key) * fx!("65"),
            across: fx!("112") + random(key + 1) * fx!("50"),
        };
        let regions = [region(10, point(-reach, Fx::ZERO)),
            region(12, point(Fx::ZERO, bend)), region(14, point(reach, Fx::ZERO))];
        let gulf = (random(20) > fx!("0.3")).then(|| {
            let side = if random(21) > fx!("0.5") { Fx::ONE } else { -Fx::ONE };
            Region { center: point((random(22) - fx!("0.5")) * fx!("120"), side * fx!("180")),
                axis: normal, along: fx!("105") + random(23) * fx!("50"),
                across: fx!("35") + random(24) * fx!("50") }
        });
        Self { regions, gulf, uplands: false }
    }

    pub(crate) fn with_uplands(mut self, enabled: bool) -> Self {
        self.uplands = enabled;
        self
    }

    pub(crate) fn uplift(&self, point: V2, continentalness: Fx, seed: u64, relief: Fx) -> Fx {
        if !self.uplands { return Fx::ZERO; }
        let smooth = |t: Fx| { let t=t.clamp(Fx::ZERO,Fx::ONE); t*t*(fx!("3")-fx!("2")*t) };
        let coast = smooth((continentalness-fx!("0.54"))/fx!("0.12"));
        let broad = crate::noise::fbm(point.x*fx!("0.014"),point.y*fx!("0.014"),seed^0xa117_9d03,3);
        let upland = smooth((broad-fx!("0.26"))*fx!("2.1"));
        coast * upland * fx!("0.45") * relief.clamp(fx!("0.9"),fx!("1.3"))
    }

    pub(crate) fn continentalness(&self, point: V2, crust: Fx, detail: Fx) -> Fx {
        let mut field = self.regions.iter().map(|region| region.field(point))
            .reduce(blend).unwrap();
        if let Some(gulf) = self.gulf {
            field = -blend(-field, gulf.field(point));
        }
        let extent = Fx::from_num(crate::WORLD_SIZE);
        let edge = point.x.min(point.y).min(extent - point.x).min(extent - point.y)
            + (detail - fx!("0.5")) * fx!("8");
        // A coastal passage must remain inside the playable world for fleets.
        field = -blend(-field, -(edge - fx!("10")) / fx!("20"));
        (fx!("0.495") + field * fx!("0.17") + crust * fx!("0.10")
            + (detail - fx!("0.5")) * fx!("0.16")).clamp(Fx::ZERO, fx!("1.2"))
    }
}
