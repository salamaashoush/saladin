//! What the town earns, eats and feels: the season on the fields, bread and
//! taxes, who comes to live here and who leaves.

use crate::commands::home_keep;
use super::work::{Dest, Town};
use super::{every, running};
use crate::*;
use saladin_sim::companies::{hire_pay, strength_of};
use saladin_sim::fishing;
use saladin_sim::farming::{husbandry, lodge_loss, watered};
use saladin_sim::flow::{Aim, TILE};
use saladin_sim::labour::beds;
use saladin_sim::mood::*;
use saladin_sim::prospect::{FOUL_REACH, fouls};
use saladin_sim::{BuildingKind, Domain, Fx, Good, NodeKind, Ration, Tile};

const BEAT: u64 = 40;
const BEAT_SECS: u64 = BEAT / TICKS_PER_SECOND;
/// Economy ticks in a minute, over which bread and taxes are spread.
const MINUTE: u64 = 60 * TICKS_PER_SECOND / BEAT;

pub(super) fn add(schedule: &mut Schedule) {
    // Behind the whole set rather than in it, so it is ordered against the
    // supply of armies without naming it.
    schedule.add_systems(
        ((grow, recover).chain().run_if(every(BEAT)), live)
            .chain()
            .after(SimSet::Economy)
            .before(SimSet::Close)
            .run_if(running),
    );
}

/// The season of every field.
fn grow(
    tick: Res<Tick>,
    hands: Query<&Settler>,
    pieces: Query<(&Owner, &Building)>,
    mut fields: Query<(&GameId, &Owner, &Building, &mut Field)>,
) {
    let turning = |(o, b): (&Owner, &Building)| (b.kind == BuildingKind::Noria && b.standing()).then(|| (o.0, b.centre()));
    let wheels: Vec<(u64, V2)> = pieces.iter().filter_map(turning).collect();
    for (id, owner, b, mut f) in &mut fields {
        let Some(crop) = husbandry(b.kind).filter(|_| b.standing()) else { continue };
        if f.ripe {
            f.standing += 1;
            if i32::from(f.standing) > crop.grace {
                f.crop = (f.crop - lodge_loss(f.cap, tick.0 / BEAT)).max(0);
            }
            if f.crop == 0 {
                (f.ripe, f.standing, f.young) = (false, 0, false);
            }
            continue;
        }
        let tending = hands.iter().filter(|s| s.work == id.0 && s.errand == Errand::Working).count();
        let wet = watered(b.centre(), wheels.iter().filter(|w| w.0 == owner.0).map(|w| w.1));
        f.crop = (f.crop + crop.growth(tending as i32, f.cap, tick.0 / BEAT, wet, f.young)).min(f.cap);
        f.ripe = f.crop == f.cap;
    }
}

/// Fish swim back and merchants forget.
fn recover(tick: Res<Tick>, mut nodes: Query<&mut Node>, mut prices: Query<&mut Prices>) {
    for mut n in &mut nodes {
        let grown = match n.kind {
            NodeKind::Fish => fishing::breed(n.left, n.cap, tick.0 / BEAT),
            _ => n.regen.min(n.cap - n.left),
        };
        if grown > 0 {
            n.left += grown;
        }
    }
    if tick.0.is_multiple_of(2 * BEAT) {
        for mut p in &mut prices {
            if p.0 != Default::default() {
                p.0.settle();
            }
        }
    }
}

fn live(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    // Whoever has his turn early must not be given a beat the others lack.
    if tick < BEAT {
        return;
    }
    let map = world.resource::<Map>().clone();
    let mood_on = world.resource::<Match>().rules.has(Rules::MOOD);
    let mut realms: Vec<(u64, u8, bool)> =
        world.query::<(&GameId, &Realm)>().iter(world).map(|(id, r)| (id.0, r.team, r.fallen_at.is_none())).collect();
    realms.sort_unstable();
    let mut town = world.remove_resource::<Town>().unwrap_or_default();
    // One realm after another through the beat, never two on one tick, and
    // never on the ticks when armies fight and everything slow falls due.
    let turn = |rank: usize| tick % BEAT == (rank as u64 * 4 + 2) % BEAT;
    for (_, (player, team, _)) in realms.into_iter().enumerate().filter(|(rank, r)| turn(*rank) && r.2) {
        let mut souls: Vec<(bool, u64)> = world
            .query::<(&GameId, &Owner, &Settler)>()
            .iter(world)
            .filter(|(_, o, _)| o.0 == player)
            .map(|(id, _, s)| (s.wait.is_some() && !s.pinned, id.0))
            .collect();
        souls.sort_unstable();
        let mut homes: Vec<(u64, Building)> = world
            .query::<(&GameId, &Owner, &Building)>()
            .iter(world)
            .filter(|(_, o, b)| o.0 == player && b.standing())
            .map(|(id, _, b)| (id.0, *b))
            .collect();
        homes.sort_unstable_by_key(|h| h.0);
        let heads = souls.len() as i32;
        let beds: i32 = homes.iter().map(|h| beds(h.1.kind, h.1.level)).sum();
        let (Some(policy), Some(mut stock)) = (get::<Policy>(world, player).copied(), get::<Treasury>(world, player).copied())
        else {
            continue;
        };
        let n = tick / BEAT;
        stock.0.add(Good::Gold, due(taxed(policy.tax, heads), n, 10 * MINUTE));
        // Bread first, then whatever can be boiled.
        let asked = due(eaten(policy.ration, heads), n, MINUTE);
        let mut hungry = asked;
        for good in [Good::Food, Good::Grain, Good::Flour] {
            let eats = hungry.min(stock.0.get(good));
            stock.0.add(good, -eats);
            hungry -= eats;
        }
        let larder: i32 = [Good::Food, Good::Grain, Good::Flour].iter().map(|&g| stock.0.get(g)).sum();
        if let Some(mut t) = get_mut::<Treasury>(world, player).filter(|t| **t != stock) {
            *t = stock;
        }
        serve_for_pay(world, player, n);
        let was = get::<Famine>(world, player).map_or(0, |f| f.0);
        // On a beat when nothing was due, all goes on as it was.
        let ate = match policy.ration {
            Ration::None => heads == 0,
            _ if hungry > 0 => false,
            _ => asked > 0 || larder > 0 || was == 0,
        };
        let famine = famine(was, BEAT_SECS as i32, ate);
        if famine != was && let Some(mut f) = get_mut::<Famine>(world, player) {
            f.0 = famine;
        }
        if famine > was && famine % 60 < BEAT_SECS as i32 && famine >= 60 {
            world.resource_mut::<Chronicle>().0.push(Event::Starves { player });
        }
        let ration = if ate { policy.ration } else { Ration::None };

        let was = get::<Mood>(world, player).map_or(MOOD_START, |m| m.0);
        let mood = if mood_on {
            let dishes = get::<Table>(world, player).map_or(0, |t| t.dishes(tick));
            let comfort = Comfort { dishes, ..homes_at(world, &map, &mut town, &homes, team) };
            let mut all = world.get_resource_or_init::<Comforts>();
            all.0.retain(|c| c.0 != player);
            all.0.push((player, comfort));
            let pride: i32 = homes.iter().filter(|h| h.1.kind == BuildingKind::GreatWork).map(|h| i32::from(h.1.level) * PRIDE).sum();
            let feast = if get::<Feast>(world, player).is_some_and(|f| f.0 > tick) { FEAST } else { 0 };
            let target = (comfort.mood(ration, policy.tax) + pride + feast).min(100) - gloom(famine);
            // Up slowly, down twice as fast.
            (was + if target > was { i32::from(n.is_multiple_of(2)) } else { (target - was).max(-1) }).max(0)
        } else {
            MOOD_START
        };
        if mood != was && let Some(mut m) = get_mut::<Mood>(world, player) {
            m.0 = mood;
        }
        // The bell keeps them within doors, but not for ever with nothing to eat.
        if policy.alarm && famine == 0 {
            continue;
        }
        let due = |secs: u64| n * BEAT_SECS % secs < BEAT_SECS;
        let keep = home_keep(world, player);
        if mood >= WELCOMING && heads < beds && ration != Ration::None && due(arrival_secs(mood)) {
            let Some((id, b)) = keep else { continue };
            let toward = Tile::new(map.size() / 2, map.size() / 2).centre();
            if let Some(door) = town.door(Dest::Piece(id, b), team, toward, tick / BEAT) {
                debug_assert!(map.point_clear(Domain::Land, door));
                setup::spawn_settler(world, player, door);
            }
        } else if mood < LEAVING && due(DEPARTURE_SECS) {
            let go = leavers(heads).min(heads - saladin_sim::labour::LAST_HANDS).max(0);
            for &(_, id) in souls.iter().rev().take(go as usize) {
                despawn(world, id);
            }
        }
    }
    world.insert_resource(town);
}

/// The companies that serve this realm for gold, oldest first, and how much of
/// their strength has to be paid for: no more than it is over what it may lead.
pub fn hired(world: &mut World, player: u64) -> (Vec<u64>, Fx) {
    let mut all = world.query::<(&GameId, &Owner, &Company)>();
    let mut ids: Vec<u64> = all.iter(world).filter(|(_, o, c)| o.0 == player && c.hired).map(|(id, ..)| id.0).collect();
    if ids.is_empty() {
        return (ids, Fx::ZERO);
    }
    ids.sort_unstable();
    let mut men = world.query::<(&Member, &Soldier)>();
    let theirs: Fx = men.iter(world).filter(|(m, _)| ids.contains(&m.0)).map(|(_, s)| strength_of(s.kind, 1)).sum();
    let (led, cap) = commands::strength_led(world, player);
    (ids, theirs.min(led - cap).max(Fx::ZERO))
}

/// Pays the companies raised beyond a realm's strength. When the gold runs out
/// the newest go home, a man at every beat; once there is room they are his own.
fn serve_for_pay(world: &mut World, player: u64, beat: u64) {
    let (companies, weight) = hired(world, player);
    if companies.is_empty() {
        return;
    }
    if weight == Fx::ZERO {
        for id in companies {
            if let Some(mut c) = get_mut::<Company>(world, id) {
                c.hired = false;
            }
        }
        return;
    }
    let owed = due(hire_pay(weight), beat, MINUTE);
    let Some(mut purse) = get_mut::<Treasury>(world, player) else { return };
    let held = purse.0.get(Good::Gold);
    purse.0.add(Good::Gold, -owed.min(held));
    if held >= owed {
        return;
    }
    // No captain leaves with others aboard.
    let Some(newest) = companies.into_iter().rev().find(|&c| !commands::laden(world, c)) else { return };
    let men = commands::men_of(world, newest);
    if let Some(&(man, _)) = men.last() {
        despawn(world, man);
    }
    if men.len() <= 1 {
        despawn(world, newest);
    } else if beat.is_multiple_of(8) {
        world.resource_mut::<Chronicle>().0.push(Event::Unpaid { player, company: newest });
    }
}

/// What reaches the homes of each lord, as his town last felt it. Kept for
/// whoever wants to foretell the mood: it is found anew at every beat.
#[derive(Resource, Default)]
pub(crate) struct Comforts(Vec<(u64, Comfort)>);

/// Exactly what the mood of the town was reckoned from, or nothing before its
/// first beat.
pub fn comfort(world: &World, player: u64) -> Option<Comfort> {
    world.get_resource::<Comforts>()?.0.iter().find(|c| c.0 == player).map(|c| c.1)
}

fn homes_at(world: &World, map: &Map, town: &mut Town, homes: &[(u64, Building)], team: u8) -> Comfort {
    let houses = || homes.iter().filter(|h| h.1.kind == BuildingKind::House).map(|h| h.1);
    let foul = |at: V2| homes.iter().any(|h| fouls(h.1.kind) && saladin_sim::dist2(h.1.centre(), at) <= FOUL_REACH * FOUL_REACH);
    let served = SERVICES.map(|kind| {
        let mut reached = 0;
        for house in houses() {
            let mut sides = Vec::with_capacity(8);
            Dest::Piece(0, house).goals(&mut sides);
            let near = homes.iter().filter(|h| h.1.kind == kind).any(|&(id, b)| {
                let works = get::<Workshop>(world, id).is_none_or(|w| !w.paused);
                let crow = saladin_sim::dist(b.centre(), house.centre());
                works
                    && crow <= Fx::from_num(SERVICE_REACH * 2)
                    && sides.iter().any(|&t| {
                        let aim = Aim { team, place: id, service: true };
                        town.flow
                            .cost_from(map, aim, |g| Dest::Piece(id, b).goals(g), t)
                            .is_some_and(|d| d <= SERVICE_REACH as u32 * TILE)
                    })
            });
            reached += i32::from(near);
        }
        reached
    });
    Comfort { homes: houses().count() as i32, served, smoked: houses().filter(|h| foul(h.centre())).count() as i32, dishes: 0 }
}
