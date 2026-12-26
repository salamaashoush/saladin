use crate::companies::{CompanyKind, Role, company_def};
use crate::enums::{Faction, u8_enum};
use crate::goods::{Good, Goods};
use crate::map::SiteKind;
use crate::math::Fx;
use crate::rng::hash2_u32;

/// Everyone starts here, in tenths; at zero a host dissolves.
pub const CAUSE_START: i32 = 10_000;
/// Falling below each of these brings an offer of help.
pub const CAUSE_CALLS: [i32; 3] = [7_500, 5_000, 2_500];
pub const CALL_TICKS: u64 = 45 * 20;

/// Before this nobody's claim to the City is heard.
pub const CITY_OPENS: u64 = 8 * 60 * 20;
/// From here on a City nobody holds wears everyone down.
pub const CITY_FORSAKEN: u64 = 10 * 60 * 20;
/// Unbroken time in the City that is hailed at home.
pub const CITY_HAIL: u64 = 3 * 60 * 20;
pub const HAIL_GAIN: i32 = 600;

/// What a holder of the City takes from each rival every economy tick, what he
/// takes on top while he also holds the wider country, and what an open City
/// takes from everyone.
pub const DRAIN_CITY: i32 = 20;
pub const DRAIN_COUNTRY: i32 = 5;
pub const DRAIN_OPEN: i32 = 5;
/// What a finished great work takes from every enemy of its owner, wherever the
/// City is: less than half of what the City takes, and it cannot be marched past.
pub const DRAIN_GREAT: i32 = 8;
/// A host lying this near a Keep besets it when it weighs as much as this and as
/// much as everything its lord has there, and has stood for so long.
pub const BESET_REACH: Fx = crate::fx!("36");
pub const BESET_LEAST: Fx = crate::fx!("3");
pub const BESET_AFTER: u64 = 30 * 20;
/// What a lord shut up in his castle loses every economy tick. While it lasts his
/// hold on the City wears nobody down.
pub const DRAIN_SIEGE: i32 = 10;
/// After this long a war nobody is winning wears everyone down twice as fast.
pub const WEARY: u64 = 20 * 60 * 20;
/// Drain one endowment turns away, and the most they turn away together.
pub const ENDOWMENT_PCT: i32 = 15;
pub const ENDOWMENT_MAX_PCT: i32 = 30;

/// What the men of a host cost at home, for every point of strength they weighed.
/// Dying in sight of home counts for half.
pub const TOLL_POINT: i32 = 120;
/// For a company that weighs one point in the host.
pub const TOLL_COMPANY: i32 = 150;
pub const TOLL_TERMS: i32 = 100;
pub const TOLL_COMMANDER: i32 = 800;
pub const TOLL_KEEP: i32 = 4_000;
/// What taking a Keep, by storm or on terms, wins for the taker, and the share of
/// its lord's stores he finds in it. A heap of stones wins nobody anything.
pub const HAIL_KEEP: i32 = TOLL_KEEP / 2;
pub const SPOILS: (i32, i32) = (1, 3);

u8_enum!(
    /// What Cause was lost to.
    Toll { City = 0, Country = 1, Open = 2, Dead = 3, Companies = 4, Commander = 5, Keep = 6, Great = 7, Siege = 8 } default City
);

pub const TOLLS: usize = Toll::ALL.len();

u8_enum!(Call {
    Fleet = 0, Loan = 1, Masons = 2, Vow = 3, Pilgrims = 4,
    Emirs = 5, WaterTrain = 6, Guides = 7, Fidais = 8, Alms = 9,
} default Fleet);

u8_enum!(Grant { Demesne = 0, Fief = 1, Endowment = 2 } default Demesne);

u8_enum!(Moment { KeepTwo = 0, HolyCity = 1, KeepThree = 2 } default KeepTwo);

u8_enum!(Choice { First = 0, Second = 1 } default First);

u8_enum!(
    /// What a council's choice gives for the rest of the match.
    Boon {
        MilitaryOrder = 0, ItalianCompact = 1, PilgrimRoad = 2, TrueCross = 3, ConcentricWalls = 4,
        GreatEngines = 5, Askar = 6, TurkmenClans = 7, Diwan = 8, Preaching = 9, Sappers = 10,
        FireMasters = 11,
    } default MilitaryOrder
);

pub fn boon(side: Faction, moment: Moment, choice: Choice) -> Boon {
    let first = match side {
        Faction::Crusader => 0,
        Faction::Ayyubid => 6,
    };
    Boon::ALL[first + moment as usize * 2 + choice as usize]
}

/// What one man's death takes, by how much of a host he was.
pub fn toll_man(kind: CompanyKind, home: bool) -> i32 {
    let of = crate::companies::strength_of(kind, 1) * i64::from(TOLL_POINT);
    (if home { of / 2 } else { of }).round().to_num()
}

/// What the end of a whole company takes.
pub fn toll_company(kind: CompanyKind) -> i32 {
    (crate::companies::company_def(kind).weight * i64::from(TOLL_COMPANY)).round().to_num()
}

/// Drain per economy tick on a rival of the City's holder, for the City and for
/// the country round it. A holder cut off from his seat takes half: all of it
/// would make his road not worth cutting, none would let both armies sit still.
pub fn city_drain(linked: bool, holds_more: bool, endowments: i32) -> (i32, i32) {
    let kept = 100 - (endowments.max(0) * ENDOWMENT_PCT).min(ENDOWMENT_MAX_PCT);
    let (whole, wide) = if linked { (DRAIN_CITY, holds_more) } else { (DRAIN_CITY / 2, false) };
    let all = (whole + if wide { DRAIN_COUNTRY } else { 0 }) * kept / 100;
    let city = whole * kept / 100;
    (city, all - city)
}

/// Drain per economy tick on everyone while the City is nobody's.
pub fn open_drain(tick: u64) -> i32 {
    match tick {
        t if t < CITY_OPENS => 0,
        t if t < WEARY => DRAIN_OPEN,
        _ => DRAIN_OPEN * 2,
    }
}

/// Offers a realm should have had by now.
pub fn calls_due(left: i32) -> usize {
    CAUSE_CALLS.iter().filter(|&&line| left < line).count()
}

/// Three of a side's calls it has not used, the same on every machine.
pub fn draw_calls(seed: u64, player: u64, nth: usize, side: Faction, used: &[Call]) -> [Call; 3] {
    let own = match side {
        Faction::Crusader => &Call::ALL[..5],
        Faction::Ayyubid => &Call::ALL[5..],
    };
    let salt = seed as u32 ^ (seed >> 32) as u32 ^ 0xca11;
    let mut left: Vec<Call> = own.iter().copied().filter(|c| !used.contains(c)).collect();
    left.sort_by_key(|&c| (hash2_u32(player as i32, nth as i32 * 16 + c as i32, salt), c));
    // Three offers from five calls always leave three.
    [left[0], left[1 % left.len()], left[2 % left.len()]]
}

/// A company this near a site counts there. The City is wide enough for a whole
/// line of battle to stand in it.
pub fn site_reach(kind: SiteKind) -> Fx {
    if kind == SiteKind::City { crate::fx!("20") } else { crate::fx!("8") }
}
/// Longest gap in the chain that joins a site to its holder's seat.
pub const LINK_REACH: Fx = crate::fx!("70");
/// Least strength that can claim a site, and the City.
pub const CLAIM_LEAST: Fx = crate::fx!("0.5");
pub const CLAIM_CITY: Fx = crate::fx!("3");
/// The City's militia lays down its arms to this many companies.
pub const CITY_YIELDS: Fx = crate::fx!("5");
pub const CITY_MILITIA: usize = 3;

/// Share of a claim made in one second.
pub fn claim_step(held: bool) -> Fx {
    if held { crate::fx!("0.0334") } else { crate::fx!("0.0501") }
}

pub fn claim_least(kind: SiteKind) -> Fx {
    if kind == SiteKind::City { CLAIM_CITY } else { CLAIM_LEAST }
}

/// What a company costs a realm with these advantages.
pub fn price_for(kind: CompanyKind, has: impl Fn(Boon) -> bool, fief: bool, alms: bool) -> Goods {
    let def = company_def(kind);
    let mut price = def.price;
    if has(Boon::MilitaryOrder) && matches!(kind, CompanyKind::Sergeants | CompanyKind::Knights) {
        price.add(Good::Gold, 20);
    }
    if fief && def.role == Role::Horse {
        price = price.share(3, 4);
    }
    if alms || (has(Boon::TurkmenClans) && kind == CompanyKind::Turkmens) {
        price.0[Good::Gold as usize] = 0;
    }
    price
}

/// Divides the nerve a company loses with each man.
pub fn resolve_with(kind: CompanyKind, has: impl Fn(Boon) -> bool) -> Fx {
    let own = company_def(kind).resolve;
    let sworn = match kind {
        CompanyKind::Sergeants | CompanyKind::Knights => has(Boon::MilitaryOrder),
        CompanyKind::Levy => has(Boon::Preaching),
        _ => false,
    };
    if sworn { own + crate::fx!("0.3") } else { own }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_city_alone_ends_a_match() {
        let mut left = CAUSE_START;
        let mut tick = CITY_FORSAKEN;
        while left > 0 {
            left -= open_drain(tick);
            tick += 40;
        }
        assert!(tick <= 55 * 60 * 20, "nobody falls for {} s", tick / 20);
    }

    #[test]
    fn endowments_soften_the_drain_and_never_stop_it() {
        let whole = |n| {
            let (city, country) = city_drain(true, true, n);
            city + country
        };
        assert_eq!(whole(0), DRAIN_CITY + DRAIN_COUNTRY);
        assert!(whole(1) < whole(0) && whole(2) < whole(1));
        assert_eq!(whole(2), whole(9));
        assert_eq!(city_drain(true, false, 0), (DRAIN_CITY, 0));
        assert_eq!(city_drain(false, true, 0), (DRAIN_CITY / 2, 0));
    }

    #[test]
    fn no_call_is_offered_twice_and_every_offer_has_three() {
        for seed in 0..40 {
            for side in [Faction::Crusader, Faction::Ayyubid] {
                let mut used = Vec::new();
                for nth in 0..3 {
                    let offer = draw_calls(seed, 7, nth, side, &used);
                    assert!(offer[0] != offer[1] && offer[1] != offer[2] && offer[0] != offer[2]);
                    assert!(offer.iter().all(|c| !used.contains(c)));
                    used.push(offer[nth]);
                }
            }
        }
        let first: std::collections::BTreeSet<_> =
            (0..40).map(|s| draw_calls(s, 1, 0, Faction::Crusader, &[])[0]).collect();
        assert_eq!(first.len(), 5, "some call never comes first");
    }

    #[test]
    fn every_choice_gives_its_side_something_of_its_own() {
        let mut seen = std::collections::BTreeSet::new();
        for &side in Faction::ALL {
            for &m in Moment::ALL {
                for &c in Choice::ALL {
                    assert!(seen.insert(boon(side, m, c)));
                }
            }
        }
        assert_eq!(boon(Faction::Crusader, Moment::HolyCity, Choice::Second), Boon::TrueCross);
        assert_eq!(boon(Faction::Ayyubid, Moment::KeepThree, Choice::First), Boon::Sappers);
    }

    #[test]
    fn a_fief_makes_horse_cheaper_and_alms_take_the_gold_off() {
        let none = |_| false;
        let full = company_def(CompanyKind::Mamluks).price;
        assert!(full.covers(&price_for(CompanyKind::Mamluks, none, true, false)));
        assert_eq!(price_for(CompanyKind::Mamluks, none, true, false).get(Good::Gold), full.get(Good::Gold) * 3 / 4);
        assert_eq!(price_for(CompanyKind::SpearGuard, none, true, false), company_def(CompanyKind::SpearGuard).price);
        assert_eq!(price_for(CompanyKind::Mamluks, none, false, true).get(Good::Gold), 0);
        let order = |b| b == Boon::MilitaryOrder;
        assert_eq!(price_for(CompanyKind::Knights, order, false, false).get(Good::Gold), 160);
        assert!(resolve_with(CompanyKind::Knights, order) > resolve_with(CompanyKind::Knights, none));
    }
}
