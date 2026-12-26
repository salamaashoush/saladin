//! Gets companies over water. Whoever plans says where a company is to go; when a
//! sea lies between, its ships fetch it from the shore and set it down on the far
//! side, and from there it goes on by itself.

use super::Desk;
use super::eyes::{FRESH, HOME, foes_near};
use super::fleet;
use super::hand::{Hand, Own};
use super::marshal::{duty, unsettle};
use crate::*;
use saladin_sim::map::RegionId;
use saladin_sim::mind::{Passage, Seen};
use saladin_sim::planner::Ground;
use saladin_sim::planner::odds::points;
use saladin_sim::{Fx, Intent, SiteKind, Task, V2, company_def, dist, fx};

/// Tiles from the quay within which men are at hand to go aboard, and from its
/// place within which a ship is there.
const AT_HAND: Fx = fx!("10");
const MOORED: Fx = fx!("2.5");
/// Tiles from the quay within which a company is still waited for by a ship that
/// has others aboard.
const CLOSE_BEHIND: Fx = fx!("40");
/// Tiles from an enemy castle nobody lands or sails in unless he has to.
const BATTERED: Fx = fx!("24");
/// Tiles off his shore from which a ship looks at a rival's seat.
const OFFING: Fx = fx!("20");
/// Ticks after which a rival's coast is worth looking at again.
const STALE: u64 = 240 * TICKS_PER_SECOND;

/// Whether this company still has the water before it on its way there.
pub fn before_water(h: &Hand, b: &Own, to: V2) -> bool {
    b.host != 0 || h.overseas(b.at, to)
}

/// The far shore those who are already over wait at for the others, unless most
/// of them stand before the place itself: nobody goes back to the boats from there.
pub fn beach(h: &Hand, mind: &Mind, ids: &[u64], to: V2) -> Option<V2> {
    let land = h.land(to)?;
    let p = mind.wits.passages.iter().find(|p| p.to == land)?;
    let before = |b: &&Own| !before_water(h, b, to) && dist(b.at, to) < CLOSE_BEHIND;
    if ids.iter().filter_map(|&id| h.band(id)).filter(before).count() * 2 >= ids.len() {
        return None;
    }
    ids.iter().filter_map(|&id| h.band(id)).any(|b| before_water(h, b, to)).then(|| p.beach.centre())
}

fn leads(p: &Passage, from: RegionId, to: RegionId) -> bool {
    p.from == from && p.to == to
}

/// How far everything is from where he is going, by shores nobody defends. The
/// land he is leaving is no way there: whoever is afloat would be set down on it
/// again.
fn chart(desk: &mut Desk, h: &Hand, mind: &Mind, leaving: Option<RegionId>, to: V2) -> Vec<u16> {
    let ground = desk.study.ground();
    let foes = mind.sightings.iter().filter(|s| matches!(s.what, Seen::Company { .. }) && h.tick - s.tick < FRESH * 6);
    let shun: Vec<V2> = mind.wits.rivals.iter().map(|r| r.seat.centre()).chain(foes.map(|s| s.at)).collect();
    desk.study.measure(to, None, true, |c| {
        let p = ground.at(c);
        if c < ground.cells() && leaving.is_some() && h.land(p) == leaving {
            return u32::MAX;
        }
        if shun.iter().any(|&s| dist(s, p) <= BATTERED) { 400 } else { 0 }
    })
}

/// The way over for men on this shore: they are met where they and a ship can
/// both be soonest.
fn crossing(desk: &mut Desk, h: &Hand, mind: &Mind, from: V2, to: V2) -> Option<Passage> {
    let ground = desk.study.ground();
    let field = chart(desk, h, mind, h.land(from), to);
    let walk = desk.study.measure(from, None, false, |_| 0);
    let ships: Vec<V2> = h.hulls.iter().map(|s| s.at).collect();
    let sail = desk.study.sail(&ships);
    let (shore, sea) = ground.meeting(&walk, &sail, &field)?;
    let p = landing(h, &ground, &field, sea, to)?;
    let (quay, berth) = ground.quay(shore)?;
    Some(Passage { from: h.land(quay.centre())?, quay, berth, ..p })
}

/// Where a ship on this cell of the sea sets its men down.
fn landing(h: &Hand, ground: &Ground, field: &[u16], sea: usize, to: V2) -> Option<Passage> {
    let [(quay, berth), (beach, off)] = ground.passage(&ground.way_from(field, sea))?;
    // Where the way leads over a third country, the first landing is there.
    let landed = h.land(beach.centre()).or(h.land(to))?;
    Some(Passage { from: h.land(quay.centre())?, to: landed, quay, berth, off, beach })
}

pub fn go(desk: &mut Desk, b: &Own, task: Task, at: V2, subject: u64) {
    let told = b.order.task == task && b.order.subject == subject && dist(b.order.at, at) < 5;
    if !told {
        let intent = Intent { subject, ..Intent::to(task, at) };
        desk.orders.push(PlayerCommand::Order { companies: vec![b.id], intent, queued: false });
    }
}

/// Bring a ship to the quay and as many as it has room for aboard, those at hand
/// first. They are taken off the list of those who wait.
fn load(desk: &mut Desk, h: &Hand, ship: &Own, p: Passage, room: usize, waiting: &mut Vec<(Passage, Fx, u64)>) {
    go(desk, ship, Task::March, p.berth.centre(), 0);
    let moored = dist(ship.at, p.berth.centre()) <= MOORED;
    let mut left = room;
    waiting.retain(|&(way, far, id)| {
        let Some(b) = h.band(id).filter(|_| way == p && left > 0) else { return true };
        left -= 1;
        if far > AT_HAND {
            go(desk, b, Task::March, p.quay.centre(), 0);
        } else if moored {
            go(desk, b, Task::Occupy, ship.at, ship.id);
        }
        false
    });
}

pub fn sail(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    if h.hulls.is_empty() {
        mind.wits.passages.clear();
        return;
    }
    let ground = desk.study.ground();
    let mut used: Vec<Passage> = Vec::new();
    let mut waiting: Vec<(Passage, Fx, u64)> = Vec::new();
    for d in mind.wits.duties.clone() {
        let Some(b) = h.band(d.company).filter(|b| b.host == 0 && !b.broken) else { continue };
        let Some((from, to)) = h.land(b.at).zip(h.land(d.at)).filter(|(a, b)| a != b) else { continue };
        let known = used.iter().chain(&mind.wits.passages).find(|p| leads(p, from, to)).copied();
        let way = known.or_else(|| crossing(desk, h, mind, b.at, d.at));
        let Some(p) = way else { continue };
        used.push(p);
        waiting.push((p, dist(b.at, p.quay.centre()), b.id));
    }
    waiting.sort_unstable();
    let open = fleet::open_sea(h, mind);
    let mut idle: Vec<&Own> = Vec::new();
    for ship in &h.hulls {
        let mut aboard = h.bands.iter().filter(|b| b.host == ship.id);
        let boards = |id: u64| h.band(id).is_some_and(|b| b.order.task == Task::Occupy && b.order.subject == ship.id);
        let called = waiting.iter().find(|w| boards(w.2)).map(|w| w.0);
        let Some(cargo) = aboard.next() else {
            match called {
                Some(p) => load(desk, h, ship, p, usize::from(company_def(ship.kind).cargo), &mut waiting),
                None => idle.push(ship),
            }
            continue;
        };
        let room = usize::from(company_def(ship.kind).cargo).saturating_sub(1 + aboard.count());
        let to = duty(mind, cargo.id).map_or(h.seat, |d| d.at);
        let Some(land) = h.land(to) else { continue };
        // Whoever is close behind is waited for: the way is long and the hold is not full.
        let here = waiting.iter().find(|w| w.0.to == land && w.1 <= CLOSE_BEHIND && dist(ship.at, w.0.berth.centre()) <= MOORED);
        if let Some(p) = here.map(|w| w.0).filter(|_| room > 0) {
            load(desk, h, ship, p, room, &mut waiting);
            continue;
        }
        let known = mind.wits.passages.iter().filter(|p| p.to == land).min_by_key(|p| dist(p.off.centre(), ship.at)).copied();
        let way = known.or_else(|| {
            let home = h.land(h.seat).filter(|&l| l != land);
            let field = chart(desk, h, mind, home, to);
            landing(h, &ground, &field, ground.afloat(ship.at)?, to)
        });
        let Some(p) = way else { continue };
        if dist(ship.at, p.off.centre()) <= MOORED {
            desk.orders.push(PlayerCommand::Unload { host: ship.id, to: p.beach.centre() });
            unsettle(mind, cargo.id);
        } else {
            go(desk, ship, Task::March, p.off.centre(), 0);
        }
        used.push(p);
    }
    used.sort_unstable();
    used.dedup();
    mind.wits.passages = used;
    while let Some(&(p, ..)) = waiting.first() {
        // An empty ship does not run past those who would sink her.
        let berth = p.berth.centre();
        let may = idle.iter().enumerate().filter(|(_, s)| open || dist(s.at, berth) <= CLOSE_BEHIND);
        // One that is under way keeps at it, though the way out of a harbour may
        // lead her further off at first than those who still lie there.
        let bound = |s: &Own| s.order.task == Task::March && dist(s.order.at, berth) <= MOORED;
        let Some((i, _)) = may.min_by_key(|(_, s)| (!bound(s), dist(s.at, berth), s.id)) else { break };
        let ship = idle.remove(i);
        load(desk, h, ship, p, usize::from(company_def(ship.kind).cargo), &mut waiting);
    }
    for (p, far, id) in waiting {
        if let Some(b) = h.band(id).filter(|_| far > AT_HAND) {
            go(desk, b, Task::March, p.quay.centre(), 0);
        }
    }
    look_out(desk, h, mind, &idle);
}

/// A ship with nobody to carry looks at the coasts nobody has seen lately, and
/// otherwise lies at home.
fn look_out(desk: &mut Desk, h: &Hand, mind: &Mind, idle: &[&Own]) {
    let ground = desk.study.ground();
    let mut free = idle.iter();
    let city = mind.wits.holdings.iter().filter(|s| s.kind == SiteKind::City).map(|s| (s.at, s.seen));
    let coasts = mind.wits.rivals.iter().map(|r| (r.seat, r.seen)).chain(city);
    let old = |seen: u64| seen == 0 || h.tick - seen > STALE;
    let asked = mind.wits.question;
    let next = coasts.filter(|c| old(c.1) || asked == Some(c.0)).min_by_key(|c| (asked != Some(c.0), c.1, c.0));
    let safe = points(&foes_near(h, mind, h.seat, HOME, FRESH)) == Fx::ZERO;
    if let Some((seat, _)) = next.filter(|_| safe && fleet::open_sea(h, mind))
        && let Some(ship) = free.next()
        && let Some(start) = ground.afloat(ship.at)
    {
        let field = desk.study.field(seat.centre(), true);
        let way = ground.way_from(&field, start);
        let sea = way.iter().map(|&c| usize::from(c)).take_while(|&c| c >= ground.cells());
        let off = sea.take_while(|&c| dist(ground.at(c), seat.centre()) > OFFING).last();
        if let Some(c) = off {
            go(desk, ship, Task::March, ground.at(c), 0);
        }
    }
    let home = h.berth(desk.map);
    for ship in free {
        if let Some(at) = home.filter(|&at| dist(at, ship.at) > 6) {
            go(desk, ship, Task::March, at, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::raise_company;
    use crate::systems::bot::marshal::assign;
    use saladin_sim::mind::Post;
    use saladin_sim::{CompanyKind, GameMap, Order, Rules, Tile};
    use std::sync::Arc;

    /// Player 1 on the north shore of a strait, player 2 on the south.
    fn strait() -> bevy_app::App {
        let mut rows = vec![".".repeat(96); 96];
        rows[40..50].fill("~".repeat(96));
        rows[16].replace_range(16..17, "1");
        rows[80].replace_range(80..81, "2");
        let map = GameMap::from_ascii(&rows.join("\n"));
        let seat = |player: u64| SeatSetup {
            player,
            name: format!("Salama {player}"),
            faction: Default::default(),
            team: player as u8 - 1,
            control: Control::Human,
        };
        let setup = MatchSetup { map: map.spec(), rules: Rules::ALL, seats: vec![seat(1), seat(2)] };
        let mut app = bevy_app::App::new();
        app.add_plugins(SimPlugin);
        app.insert_resource(Map(Arc::new(map)));
        app.world_mut().resource_mut::<CommandQueue>().0.push((0, PlayerCommand::Begin(setup)));
        step(app.world_mut());
        app
    }

    fn over(h: &Hand, to: V2) -> Passage {
        let [quay, berth, off, beach] = [39, 41, 48, 51].map(|y| Tile::new(30, y));
        Passage { from: h.land(h.seat).unwrap(), to: h.land(to).unwrap(), quay, berth, off, beach }
    }

    #[test]
    fn nobody_who_stands_before_the_castle_goes_back_to_the_beach() {
        let mut app = strait();
        let mut raise = |x, y| raise_company(app.world_mut(), 1, CompanyKind::Sergeants, 12, Tile::new(x, y).centre(), 0);
        let behind = raise(20, 24);
        let ashore = [raise(30, 54), raise(36, 54)];
        let before = [raise(60, 72), raise(60, 78)];
        let h = Hand::read(app.world_mut(), 1);
        let to = Tile::new(66, 76).centre();
        let way = over(&h, to);
        assert_ne!(way.from, way.to);
        let mut mind = Mind::default();
        mind.wits.passages = vec![way];
        assert_eq!(beach(&h, &mind, &[behind, ashore[0], ashore[1]], to), Some(way.beach.centre()));
        assert_eq!(beach(&h, &mind, &[behind, before[0], before[1]], to), None);
        assert_eq!(beach(&h, &mind, &before, to), None);
    }

    #[test]
    fn a_ship_on_her_way_to_fetch_men_is_not_called_off_for_a_nearer_one() {
        let mut app = strait();
        let w = app.world_mut();
        let to = Tile::new(66, 76).centre();
        let party = raise_company(w, 1, CompanyKind::Sergeants, 12, Tile::new(30, 38).centre(), 0);
        let far = raise_company(w, 1, CompanyKind::Barge, 1, Tile::new(70, 44).centre(), 0);
        let near = raise_company(w, 1, CompanyKind::Barge, 1, Tile::new(60, 44).centre(), 0);
        let map = w.resource::<Map>().clone();
        let mut study = super::super::Study::default();
        study.keep_up(&map);
        for under_way in [near, far] {
            let h = Hand::read(w, 1);
            let way = over(&h, to);
            get_mut::<Orders>(w, under_way).unwrap().now = Order { task: Task::March, ..Order::stand(way.berth.centre(), 0, 0) };
            let h = Hand::read(w, 1);
            let mut mind = Mind::default();
            mind.wits.passages = vec![way];
            assign(&mut mind, party, Post::Host, to, 0, 0);
            let mut desk = Desk { map: &map, study: &mut study, orders: Vec::new(), sails: true };
            sail(&mut desk, &h, &mut mind);
            let other = if under_way == near { far } else { near };
            let sent = |id: u64| {
                desk.orders.iter().any(|c| matches!(c, PlayerCommand::Order { companies, intent, .. } if companies.contains(&id) && dist(intent.at, way.berth.centre()) < 3))
            };
            assert!(!sent(under_way) && !sent(other), "{under_way} of {near} and {far} is on her way: {:?}", desk.orders);
            get_mut::<Orders>(w, under_way).unwrap().now = Order::stand(h.seat, 0, 0);
        }
    }

    #[test]
    fn an_escort_stays_with_one_of_two_ships_side_by_side() {
        let mut app = strait();
        let w = app.world_mut();
        let off = Tile::new(90, 44).centre();
        let pair = [89, 91].map(|x| raise_company(w, 1, CompanyKind::Barge, 1, Tile::new(x, 44).centre(), 0));
        for id in pair {
            get_mut::<Orders>(w, id).unwrap().now = Order { task: Task::March, ..Order::stand(off, 0, 0) };
        }
        let galley = raise_company(w, 1, CompanyKind::Galley, 1, Tile::new(88, 45).centre(), 0);
        for with in pair {
            get_mut::<Orders>(w, galley).unwrap().now = Order { task: Task::Guard, subject: with, ..Order::stand(off, 0, 0) };
            let h = Hand::read(w, 1);
            assert_eq!(fleet::bound(&h, h.seat).map(|s| s.id), Some(with));
        }
    }
}
