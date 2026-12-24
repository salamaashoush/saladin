use crate::{Body, Building, Commander, Housed, Match, Owner, Realm, SimSet, Site, Soldier, Vision, GameId};
use bevy_ecs::prelude::*;
use bevy_platform::collections::HashMap;
use saladin_sim::{Rules, company_def, fx};

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(look.in_set(SimSet::Know));
}

/// Allies share what they see.
fn look(
    rules: Res<Match>,
    mut vision: ResMut<Vision>,
    realms: Query<(&GameId, &Realm)>,
    men: Query<(&Owner, &Body, &Soldier), Without<Housed>>,
    leaders: Query<(&Owner, &Body), With<Commander>>,
    buildings: Query<(&Owner, &Building)>,
    sites: Query<(&Owner, &Site)>,
) {
    let teams: HashMap<u64, usize> = realms.iter().map(|(id, r)| (id.0, usize::from(r.team))).collect();
    for s in &mut vision.0 {
        s.close_eyes();
        if !rules.rules.has(Rules::FOG) {
            let middle = fx!("192");
            s.look(saladin_sim::V2::new(middle, middle), fx!("400"));
        }
    }
    let mut look = |owner: &Owner, at, radius| {
        if let Some(&team) = teams.get(&owner.0) {
            vision.0[team].look(at, radius);
        }
    };
    // Front men stand for their company; ranks behind them see nothing new.
    for (o, b, s) in men.iter().filter(|(_, _, s)| s.slot.is_multiple_of(8)) {
        look(o, b.pos, company_def(s.kind).sight);
    }
    leaders.iter().for_each(|(o, b)| look(o, b.pos, fx!("14")));
    for (o, b) in buildings.iter().filter(|(_, b)| b.standing() && b.def().sight > 0) {
        look(o, b.centre(), b.def().sight);
    }
    sites.iter().for_each(|(o, s)| look(o, s.at.centre(), fx!("14")));
}
