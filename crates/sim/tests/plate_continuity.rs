use saladin_sim::{
    Fx, terrain::compose_seed, fx,
    plates::{PlateSample, Plates},
};

fn fields(s: PlateSample) -> [Fx; 5] {
    [s.base, s.belt, s.rift, s.boundary, s.ore]
}

#[test]
fn competing_plate_neighbors_blend_continuously_at_recorded_faults() {
    let cases = [
        (1, fx!("241.1235669537"), fx!("227"), true),
        (4, fx!("174.9534757193"), fx!("104"), true),
        (7, fx!("215"), fx!("141.997776271"), false),
        (42, fx!("56.8782860832"), fx!("63"), true),
        (12345, fx!("156"), fx!("103.998388975"), false),
        (1, fx!("159.824938237"), fx!("249"), true),
        (4, fx!("86"), fx!("98.300981282"), false),
        (7, fx!("118.5320195884"), fx!("61"), true),
        (42, fx!("72.724715392"), fx!("174"), true),
        (12345, fx!("252"), fx!("91.5749695094"), false),
    ];
    for (seed, x, y, horizontal) in cases {
        let modern = Plates::new(compose_seed(seed, 0));
        let legacy = Plates::new(seed);
        let delta = |plates: &Plates, step: Fx| {
            let (dx, dy) = if horizontal {
                (step, Fx::ZERO)
            } else {
                (Fx::ZERO, step)
            };
            let a = fields(plates.sample(x - dx, y - dy));
            let b = fields(plates.sample(x + dx, y + dy));
            a.into_iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .max()
                .unwrap()
        };
        assert!(delta(&legacy, fx!("0.00001")) > fx!("0.4"));
        let coarse = delta(&modern, fx!("0.01"));
        let fine = delta(&modern, fx!("0.00001"));
        assert!(fine < fx!("0.0001"), "seed {seed}: remaining jump {fine}");
        assert!(
            fine * fx!("100") < coarse,
            "seed {seed}: jump did not shrink with sampling distance"
        );
    }
}
