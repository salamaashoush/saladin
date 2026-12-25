use crate::enums::{ArmorClass, DamageType, Faction, u8_enum};
use crate::goods::{Good, Goods};
use crate::math::Fx;
use crate::map::Domain;

/// Fewest and most men one company may hold.
pub const COMPANY_MIN: usize = 2;
pub const COMPANY_MAX: usize = 24;
/// Strength points a realm may field: at the first Keep, per further tier, and
/// at the very most.
pub const CAP_BASE: i32 = 4;
pub const CAP_PER_TIER: i32 = 2;
pub const CAP_MAX: i32 = 14;
/// Halls of arms that each add a point.
pub const CAP_HALLS: i32 = 3;

/// The most a realm can lead when it pays those beyond its strength: half as
/// many again.
pub fn hire_cap(cap: Fx) -> Fx {
    cap * 3 / 2
}

/// Gold a minute for a host this far over its strength. A company or two is a
/// lord's whim; a whole second host eats a treasury in minutes.
pub fn hire_pay(over: Fx) -> i32 {
    let over = over.max(Fx::ZERO);
    (over * 15 + over * over * 25).round().to_num()
}

u8_enum!(CompanyKind {
    Levy = 0,
    Sergeants = 1,
    Crossbows = 2,
    Knights = 3,
    Turcopoles = 4,
    SpearGuard = 5,
    Archers = 6,
    Turkmens = 7,
    Mamluks = 8,
    Naffatun = 9,
    Ram = 10,
    Mangonel = 11,
    Barge = 12,
    Galley = 13,
    RoundShip = 14,
    FireGalley = 15,
} default Levy);

u8_enum!(Role { Foot = 0, Missile = 1, Horse = 2, Engine = 3, Hull = 4 } default Foot);

u8_enum!(
    /// A standard one company may carry.
    Standard { None = 0, Preacher = 1, Relic = 2 } default None
);

u8_enum!(Trait { Steady = 0, HardRiders = 1, Frugal = 2 } default Steady);

#[derive(Clone, Copy, Debug)]
pub struct CompanyDef {
    pub label: &'static str,
    pub side: Option<Faction>,
    pub role: Role,
    pub domain: Domain,
    /// Men in a full company.
    pub men: u8,
    /// Strength points a full company weighs: its place in the host a realm can
    /// lead. One side's foot is the better man for man, the other's the more.
    pub weight: Fx,
    pub hp: i32,
    pub attack: i32,
    pub damage: DamageType,
    pub armor: ArmorClass,
    /// Combat ticks between blows.
    pub strike_ticks: u8,
    pub speed: Fx,
    pub range: Fx,
    pub radius: Fx,
    pub sight: Fx,
    /// Sets spears against a charge.
    pub braces: bool,
    /// Multiplies the first blow of a charge; one means it cannot charge.
    pub charge: Fx,
    /// Goes for bowmen with the sword.
    pub sabres: bool,
    /// Divides the nerve lost with every man.
    pub resolve: Fx,
    /// Price of a full company.
    pub price: Goods,
    pub raise_secs: Fx,
    /// Companies carried across water. Ships outrun any march: the sea is a road.
    pub cargo: u8,
}

impl CompanyDef {
    /// Horse that shoots and keeps its distance, in no close order.
    pub fn skirmishes(&self) -> bool {
        self.role == Role::Horse && self.range > crate::fx!("3")
    }

    /// Puts its bow away and rides in among `foe`.
    pub fn rides_down(&self, foe: CompanyKind) -> bool {
        self.sabres && company_def(foe).role == Role::Missile
    }
}

const FOOT: CompanyDef = CompanyDef {
    label: "",
    side: None,
    role: Role::Foot,
    domain: Domain::Land,
    men: 12,
    weight: Fx::ONE,
    hp: 60,
    attack: 8,
    damage: DamageType::Pierce,
    armor: ArmorClass::Leather,
    strike_ticks: 7,
    speed: crate::fx!("2.2"),
    range: crate::fx!("1.2"),
    radius: crate::fx!("0.26"),
    sight: crate::fx!("12"),
    braces: false,
    charge: Fx::ONE,
    sabres: false,
    resolve: Fx::ONE,
    price: Goods::NONE,
    raise_secs: crate::fx!("30"),
    cargo: 0,
};

const HORSE: CompanyDef = CompanyDef {
    role: Role::Horse,
    men: 8,
    radius: crate::fx!("0.42"),
    sight: crate::fx!("16"),
    ..FOOT
};

const ENGINE: CompanyDef = CompanyDef {
    role: Role::Engine,
    men: 1,
    damage: DamageType::Siege,
    armor: ArmorClass::Unarmored,
    radius: crate::fx!("0.5"),
    ..FOOT
};

const HULL: CompanyDef = CompanyDef {
    role: Role::Hull,
    domain: Domain::Sea,
    men: 1,
    // A fleet is kept beside an army, and costs only half a place in it.
    weight: crate::fx!("0.5"),
    damage: DamageType::Pierce,
    armor: ArmorClass::Stone,
    radius: crate::fx!("0.8"),
    sight: crate::fx!("16"),
    ..FOOT
};

const DEFS: [CompanyDef; CompanyKind::ALL.len()] = [
    CompanyDef {
        label: "Levy spears",
        weight: crate::fx!("0.5"),
        men: 16,
        hp: 55,
        armor: ArmorClass::Unarmored,
        resolve: crate::fx!("0.9"),
        price: Goods::of(&[(Good::Wood, 40)]),
        raise_secs: crate::fx!("8"),
        attack: 7,
        range: crate::fx!("1.5"),
        ..FOOT
    },
    CompanyDef {
        label: "Sergeants",
        side: Some(Faction::Crusader),
        hp: 88,
        attack: 18,
        damage: DamageType::Slash,
        armor: ArmorClass::Mail,
        speed: crate::fx!("2.0"),
        range: crate::fx!("1.1"),
        braces: true,
        resolve: crate::fx!("1.2"),
        price: Goods::of(&[(Good::Food, 150), (Good::Wood, 20), (Good::Gold, 70), (Good::Arms, 12)]),
        ..FOOT
    },
    CompanyDef {
        label: "Crossbowmen",
        side: Some(Faction::Crusader),
        role: Role::Missile,
        hp: 74,
        attack: 32,
        damage: DamageType::Bolt,
        strike_ticks: 22,
        speed: crate::fx!("2.0"),
        range: crate::fx!("9"),
        price: Goods::of(&[(Good::Food, 120), (Good::Wood, 40), (Good::Gold, 50), (Good::Arms, 6)]),
        sight: crate::fx!("14"),
        ..FOOT
    },
    CompanyDef {
        label: "Knights",
        side: Some(Faction::Crusader),
        hp: 190,
        attack: 20,
        damage: DamageType::Slash,
        armor: ArmorClass::Mail,
        speed: crate::fx!("3.4"),
        charge: crate::fx!("3.5"),
        resolve: crate::fx!("1.3"),
        price: Goods::of(&[(Good::Food, 170), (Good::Wood, 20), (Good::Gold, 140), (Good::Arms, 16)]),
        raise_secs: crate::fx!("45"),
        ..HORSE
    },
    CompanyDef {
        label: "Turcopoles",
        weight: crate::fx!("0.65"),
        side: Some(Faction::Crusader),
        hp: 95,
        speed: crate::fx!("3.9"),
        sabres: true,
        range: crate::fx!("5.5"),
        price: Goods::of(&[(Good::Food, 90), (Good::Wood, 40), (Good::Gold, 50)]),
        strike_ticks: 10,
        attack: 13,
        ..HORSE
    },
    CompanyDef {
        label: "Spear guard",
        weight: crate::fx!("0.7"),
        side: Some(Faction::Ayyubid),
        men: 14,
        hp: 113,
        attack: 12,
        braces: true,
        price: Goods::of(&[(Good::Food, 110), (Good::Wood, 25), (Good::Gold, 42)]),
        range: crate::fx!("1.5"),
        ..FOOT
    },
    CompanyDef {
        label: "Foot archers",
        weight: crate::fx!("0.95"),
        side: Some(Faction::Ayyubid),
        role: Role::Missile,
        men: 15,
        hp: 54,
        attack: 12,
        strike_ticks: 8,
        armor: ArmorClass::Unarmored,
        speed: crate::fx!("2.4"),
        range: crate::fx!("8.5"),
        price: Goods::of(&[(Good::Food, 120), (Good::Wood, 35), (Good::Gold, 38)]),
        sight: crate::fx!("14"),
        ..FOOT
    },
    CompanyDef {
        label: "Turkmen horse",
        weight: crate::fx!("0.6"),
        side: Some(Faction::Ayyubid),
        men: 10,
        hp: 86,
        attack: 11,
        speed: crate::fx!("4"),
        range: crate::fx!("6"),
        price: Goods::of(&[(Good::Food, 100), (Good::Wood, 30), (Good::Gold, 60)]),
        strike_ticks: 10,
        ..HORSE
    },
    CompanyDef {
        label: "Mamluk askar",
        side: Some(Faction::Ayyubid),
        hp: 203,
        attack: 21,
        damage: DamageType::Slash,
        armor: ArmorClass::Mail,
        speed: crate::fx!("3.6"),
        charge: crate::fx!("2.5"),
        resolve: crate::fx!("1.4"),
        price: Goods::of(&[(Good::Food, 180), (Good::Wood, 20), (Good::Gold, 150), (Good::Arms, 16)]),
        raise_secs: crate::fx!("45"),
        ..HORSE
    },
    CompanyDef {
        label: "Naffatun",
        side: Some(Faction::Ayyubid),
        role: Role::Missile,
        men: 8,
        hp: 70,
        attack: 28,
        strike_ticks: 12,
        damage: DamageType::Siege,
        speed: crate::fx!("2.1"),
        range: crate::fx!("3"),
        price: Goods::of(&[(Good::Food, 80), (Good::Wood, 40), (Good::Gold, 80), (Good::Pitch, 6)]),
        ..FOOT
    },
    CompanyDef {
        label: "Ram",
        hp: 400,
        // Its roof of wet hides: men with axes stop a ram, arrows do not.
        armor: ArmorClass::Stone,
        attack: 40,
        strike_ticks: 10,
        speed: crate::fx!("1.2"),
        range: crate::fx!("1.5"),
        price: Goods::of(&[(Good::Wood, 140)]),
        ..ENGINE
    },
    CompanyDef {
        label: "Mangonel",
        hp: 90,
        attack: 30,
        strike_ticks: 20,
        speed: Fx::ONE,
        range: crate::fx!("13"),
        price: Goods::of(&[(Good::Wood, 140), (Good::Gold, 60), (Good::Arms, 4)]),
        sight: crate::fx!("16"),
        ..ENGINE
    },
    CompanyDef {
        label: "Barge",
        weight: Fx::ZERO,
        hp: 260,
        attack: 0,
        speed: crate::fx!("4"),
        armor: ArmorClass::Leather,
        radius: crate::fx!("0.5"),
        sight: crate::fx!("12"),
        price: Goods::of(&[(Good::Wood, 120)]),
        cargo: 2,
        ..HULL
    },
    CompanyDef {
        label: "War galley",
        hp: 560,
        attack: 13,
        strike_ticks: 9,
        speed: crate::fx!("5"),
        range: crate::fx!("7"),
        price: Goods::of(&[(Good::Food, 60), (Good::Wood, 180), (Good::Gold, 40)]),
        cargo: 1,
        raise_secs: crate::fx!("35"),
        ..HULL
    },
    CompanyDef {
        label: "Round ship",
        side: Some(Faction::Crusader),
        hp: 1100,
        attack: 26,
        damage: DamageType::Bolt,
        strike_ticks: 16,
        speed: crate::fx!("3.3"),
        range: crate::fx!("9"),
        radius: Fx::ONE,
        price: Goods::of(&[(Good::Food, 80), (Good::Wood, 280), (Good::Gold, 110)]),
        cargo: 3,
        raise_secs: crate::fx!("50"),
        ..HULL
    },
    CompanyDef {
        label: "Fire galley",
        side: Some(Faction::Ayyubid),
        hp: 420,
        attack: 34,
        damage: DamageType::Siege,
        strike_ticks: 14,
        speed: crate::fx!("5.2"),
        range: crate::fx!("4"),
        price: Goods::of(&[(Good::Food, 40), (Good::Wood, 180), (Good::Gold, 60), (Good::Pitch, 6)]),
        raise_secs: crate::fx!("40"),
        ..HULL
    },
];

pub fn company_def(kind: CompanyKind) -> &'static CompanyDef {
    &DEFS[kind as usize]
}

/// Strength points `men` of this kind take up. Splitting never changes the sum
/// for a realm because it is counted over men, not banners.
pub fn strength_of(kind: CompanyKind, men: i32) -> Fx {
    let def = company_def(kind);
    def.weight * i64::from(men.max(0)) / i64::from(def.men)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_company_beyond_the_host_costs_more_than_the_last() {
        let pay: Vec<i32> = (0..=7).map(|n| hire_pay(Fx::from_num(n))).collect();
        assert_eq!((pay[0], pay[1], hire_pay(Fx::from_num(-3))), (0, 40, 0));
        assert!(pay.windows(3).all(|w| w[2] - w[1] > w[1] - w[0]), "{pay:?}");
    }

    #[test]
    fn each_side_can_field_every_role_that_fights() {
        for side in [Faction::Ayyubid, Faction::Crusader] {
            for role in [Role::Foot, Role::Missile, Role::Horse, Role::Engine] {
                assert!(
                    CompanyKind::ALL.iter().any(|&k| {
                        let d = company_def(k);
                        d.role == role && d.side.is_none_or(|s| s == side)
                    }),
                    "{side:?} has no {role:?}"
                );
            }
        }
    }

    #[test]
    fn splitting_a_company_does_not_change_what_it_counts_for() {
        let whole = strength_of(CompanyKind::Knights, 8);
        let parts = strength_of(CompanyKind::Knights, 3) + strength_of(CompanyKind::Knights, 5);
        assert_eq!(whole, Fx::ONE);
        assert_eq!(parts, whole);
    }

    #[test]
    fn a_host_wiped_out_costs_either_side_about_as_much() {
        let per_point = |k: CompanyKind| {
            let d = company_def(k);
            Fx::from_num(crate::cause::toll_man(k, false) * i32::from(d.men)) / d.weight
        };
        let known = per_point(CompanyKind::Sergeants);
        for &k in CompanyKind::ALL.iter().filter(|&&k| !matches!(company_def(k).role, Role::Hull | Role::Engine)) {
            assert!((per_point(k) - known).abs() < known / 8, "{k:?}: {} against {known}", per_point(k));
        }
    }

    #[test]
    fn only_hulls_swim_and_every_company_fits_its_limits() {
        for &k in CompanyKind::ALL {
            let d = company_def(k);
            assert_eq!(d.domain == Domain::Sea, d.role == Role::Hull, "{}", d.label);
            assert!(usize::from(d.men) <= COMPANY_MAX && d.hp > 0 && d.speed > Fx::ZERO);
        }
    }
}
