//! A general who sees the whole map, judges odds badly on purpose, and gives
//! every order through the same commands as a player.

use crate::stand_in::{Dice, keep_of, minute, raise_near};
use bevy_ecs::prelude::World;
use saladin_protocol::systems::{Band, Lay, Side};
use saladin_protocol::*;
use saladin_sim::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bent {
    /// Goes for the City and sits in it.
    Pilgrim,
    /// Many small parties, everywhere.
    Raider,
    /// Engines and the enemy's Keep.
    Besieger,
    /// Looks for the enemy's army.
    Captain,
}

pub const BENTS: [Bent; 4] = [Bent::Pilgrim, Bent::Raider, Bent::Besieger, Bent::Captain];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Aim {
    Gather,
    Home,
    City,
    Storm(u64),
    Hunt,
}

pub struct General {
    pub player: u64,
    pub bent: Bent,
    /// Largest error in reading a strength: 0.25 is a quarter either way.
    pub blur: f64,
    pub(crate) aim: Aim,
    since: f64,
    beaten: f64,
    /// Companies that set out together. The rest wait at the muster.
    van: Vec<u64>,
    given: BTreeMap<u64, (Task, u64, Tile)>,
    thoughts: u64,
    /// How wrong he is just now. A misreading lasts, or he would dither.
    error: f64,
}

const NEAR: Fx = fx!("16");

impl General {
    pub fn new(player: u64, bent: Bent, blur: f64) -> General {
        General { player, bent, blur, aim: Aim::Gather, since: 0.0, beaten: -9.0, van: Vec::new(), given: BTreeMap::new(), thoughts: 0, error: 0.0 }
    }

    fn order(&mut self, world: &mut World, ids: Vec<u64>, task: Task, at: V2, subject: u64) {
        let key = (task, subject, Tile::under(at));
        // One order for the whole body, so that it keeps one pace.
        if ids.iter().all(|id| self.given.get(id) == Some(&key)) {
            return;
        }
        let fresh = ids;
        for &id in &fresh {
            self.given.insert(id, key);
        }
        let intent = Intent { subject, ..Intent::to(task, at) };
        self.say(world, PlayerCommand::Order { companies: fresh, intent, queued: false });
    }

    fn say(&self, world: &mut World, c: PlayerCommand) {
        world.resource_mut::<CommandQueue>().0.push((self.player, c));
    }

    fn judge(&self, strength: Fx) -> f64 {
        strength.to_num::<f64>() * (1.0 + self.error)
    }

    pub fn think(&mut self, world: &mut World) {
        let lay = Lay::read(world);
        let Some(side) = lay.side(self.player).copied().filter(|s| !s.fallen) else { return };
        let Some(seat) = side.seat else { return };
        let m = minute(world);
        // Say everything again now and then, in case men are caught on a corner.
        if self.thoughts.is_multiple_of(45) {
            self.error = (world.resource_mut::<Dice>().roll() * 2.0 - 1.0) * self.blur;
        }
        self.thoughts += 1;
        if self.thoughts.is_multiple_of(5) {
            let there = |id: &u64, to: Tile| {
                lay.bands.iter().any(|b| b.id == *id && dist2(b.at, to.centre()) <= fx!("400"))
            };
            self.given.retain(|id, g| there(id, g.2));
        }
        self.given.retain(|id, _| lay.bands.iter().any(|b| b.id == *id && !b.broken));
        self.govern(world, &lay, &side);
        self.raise(world, &lay, m);

        let mine: Vec<Band> = lay.bands.iter().filter(|b| b.owner == self.player && !b.broken).copied().collect();
        let (runners, host) = self.detail(mine, m);
        self.run(world, &lay, &side, &runners, m);
        if host.is_empty() {
            return;
        }
        let muster = muster(world, &lay, &side);
        self.van.retain(|id| host.iter().any(|b| b.id == *id));
        let (out, waiting): (Vec<Band>, Vec<Band>) = host.iter().partition(|b| self.van.contains(&b.id));
        let ready = |b: &&Band| dist2(b.at, muster) <= fx!("400") || dist2(b.at, seat.at) <= fx!("225");
        let rested: Vec<Band> = waiting.iter().filter(ready).copied().collect();
        let relief: Fx = rested.iter().map(|b| b.strength).sum();
        if self.away() && relief >= if out.is_empty() { Fx::ZERO } else { fx!("2.5") } {
            self.van.extend(rested.iter().map(|b| b.id));
        }
        let out = if out.is_empty() { rested } else { out };
        let power: Fx = out.iter().map(|b| b.strength).sum();
        let centre = centre(if out.is_empty() { &host } else { &out });
        let rivals = |b: &&Band| b.team != side.team && b.team != works::NEUTRAL;
        let against: Fx = lay.near(centre, NEAR).filter(rivals).map(|b| b.strength).sum();
        let ours = lay.strength_near(side.team, centre, NEAR);
        // Leave a lost field while there is an army to take away.
        if self.judge(against) * 0.6 > ours.to_num::<f64>().max(0.5) && dist2(centre, seat.at) > fx!("400") {
            (self.aim, self.since, self.beaten) = (Aim::Home, m, m);
        } else if m - self.since > self.patience() || self.aim == Aim::Gather {
            let aim = self.choose(world, &lay, &side, power, m);
            if aim != self.aim {
                (self.aim, self.since) = (aim, m);
            }
        }
        if !self.away() {
            self.van.clear();
        }
        self.pursue(world, &lay, &side, &host, centre, muster);
    }

    /// Minutes before he thinks again about what he set out to do.
    fn patience(&self) -> f64 {
        match self.aim {
            Aim::Storm(_) => 7.0,
            Aim::Hunt => 2.5,
            _ => 0.5,
        }
    }

    fn away(&self) -> bool {
        matches!(self.aim, Aim::City | Aim::Storm(_) | Aim::Hunt)
    }

    fn govern(&mut self, world: &mut World, lay: &Lay, side: &Side) {
        if get::<Council>(world, self.player).is_some_and(|c| c.open.is_some()) {
            let choice = if world.resource_mut::<Dice>().roll() < 0.5 { Choice::First } else { Choice::Second };
            self.say(world, PlayerCommand::Choose { choice });
        }
        let cause = get::<Cause>(world, self.player).expect("a realm has a cause").clone();
        if let Some(o) = cause.offer {
            let n = (world.resource_mut::<Dice>().roll() * 3.0) as usize;
            self.say(world, PlayerCommand::Answer { call: o.calls[n.min(2)] });
        }
        let drained = lay.city().is_some_and(|c| c.1 != 0 && lay.team(c.1) != side.team);
        let villages = lay.sites.iter().filter(|s| s.1 == self.player && s.2.kind == SiteKind::Village);
        for (n, (id, _, s)) in villages.enumerate() {
            let want = match n {
                0 => Grant::Fief,
                1 if drained => Grant::Endowment,
                _ => Grant::Demesne,
            };
            if s.grant != want {
                self.say(world, PlayerCommand::SetGrant { site: *id, grant: want });
            }
        }
        let foe = lay.sides.iter().filter(|s| !s.fallen && s.team != side.team);
        let best = foe.filter_map(|s| get::<Cause>(world, s.id)).map(|c| c.left).max().unwrap_or(0);
        // Some would rather not see the end of a lost war.
        let hopeless = cause.left < 1500 && best > cause.left * 4 && drained;
        if hopeless && world.resource_mut::<Dice>().roll() < 0.012 {
            self.say(world, PlayerCommand::Capitulate);
        }
    }

    fn raise(&mut self, world: &mut World, lay: &Lay, m: f64) {
        let halls: Vec<(u64, BuildingKind, usize)> = {
            let mut q = world.query::<(&GameId, &Owner, &Building, &Yard)>();
            let mut v: Vec<_> = q
                .iter(world)
                .filter(|(_, o, ..)| o.0 == self.player)
                .map(|(id, _, b, y)| (id.0, b.kind, y.queue.len()))
                .collect();
            v.sort_unstable_by_key(|h| h.0);
            v
        };
        let engines = lay.bands.iter().filter(|b| b.owner == self.player && b.kind == CompanyKind::Ram).count();
        let wanted = usize::from(self.bent == Bent::Besieger) * 3;
        let crusader = lay.side(self.player).is_some_and(|s| s.faction == Faction::Crusader);
        for (id, hall, queued) in halls {
            if queued >= 1 {
                continue;
            }
            let roll = world.resource_mut::<Dice>().roll();
            let pick = |list: &[CompanyKind]| list[((roll * list.len() as f64) as usize).min(list.len() - 1)];
            let kind = match (hall, crusader) {
                (BuildingKind::Barracks, true) => pick(&[CompanyKind::Sergeants, CompanyKind::Sergeants, CompanyKind::Crossbows]),
                (BuildingKind::Barracks, false) => pick(&[CompanyKind::SpearGuard, CompanyKind::Archers]),
                (BuildingKind::Stable, true) => pick(&[CompanyKind::Turcopoles, CompanyKind::Knights, CompanyKind::Knights]),
                (BuildingKind::Stable, false) => pick(&[CompanyKind::Turkmens, CompanyKind::Mamluks, CompanyKind::Mamluks]),
                (BuildingKind::Workshop, _) if engines < wanted || (m > 13.0 && engines < 1) => CompanyKind::Ram,
                _ => continue,
            };
            self.say(world, PlayerCommand::Raise { at: id, kind, count: 1 });
        }
    }

    /// Split the host from the parties that look after the country.
    fn detail(&self, mut mine: Vec<Band>, m: f64) -> (Vec<Band>, Vec<Band>) {
        let foot = |b: &Band| {
            let d = company_def(b.kind);
            (d.role == Role::Engine, d.role != Role::Horse, d.price.get(Good::Gold), b.id)
        };
        mine.sort_unstable_by_key(foot);
        let most = match self.bent {
            Bent::Raider => mine.len() * 2 / 5 + 1,
            Bent::Pilgrim | Bent::Captain => mine.len() / 5 + 1,
            Bent::Besieger => mine.len() / 6 + 1,
        };
        let n = if m < 5.0 { mine.len() } else { most };
        let host = mine.split_off(n.min(mine.len()));
        (mine, host)
    }

    /// Small parties: save what is being taken, rob the roads, take what nobody
    /// watches.
    fn run(&mut self, world: &mut World, lay: &Lay, side: &Side, runners: &[Band], m: f64) {
        let mut sent: Vec<u64> = Vec::new();
        let mut camels: Vec<(u64, u8, V2)> = Vec::new();
        if let Some(mut q) = world.try_query::<(&GameId, &Owner, &Caravan, &Body)>() {
            camels.extend(q.iter(world).map(|(id, o, _, b)| (id.0, lay.team(o.0), b.pos)));
        }
        camels.sort_unstable_by_key(|c| c.0);
        for r in runners {
            let guard: Fx = lay.near(r.at, fx!("12")).filter(|b| b.team != side.team && b.owner != 0).map(|b| b.strength).sum();
            if self.judge(guard) > r.strength.to_num::<f64>() * 1.4 {
                let home = side.seat.map_or(r.at, |s| s.at);
                self.order(world, vec![r.id], Task::Withdraw, home, 0);
                continue;
            }
            let bold = m > 3.0;
            let prey = camels
                .iter()
                .filter(|c| bold && c.1 != side.team && !sent.contains(&c.0))
                .filter(|c| dist2(c.2, r.at) <= fx!("1600"))
                .min_by_key(|c| (dist2(c.2, r.at), c.0));
            if let Some(&(id, _, at)) = prey {
                sent.push(id);
                self.order(world, vec![r.id], Task::Attack, at, id);
                continue;
            }
            let reach = |at: V2| {
                lay.posts.iter().any(|p| p.owner == self.player && p.kind != BuildingKind::Market && dist2(p.at, at) <= fx!("4900"))
                    || lay.sites.iter().any(|s| s.1 == self.player && s.2.linked && dist2(s.2.at.centre(), at) <= fx!("4900"))
            };
            let map = world.resource::<Map>().clone();
            let mut best: Option<(Fx, u64, V2)> = None;
            for (id, owner, s) in &lay.sites {
                let at = s.at.centre();
                let ours = lay.team(*owner) == side.team && *owner != 0;
                let threatened = ours && s.claimant != 0;
                if s.kind == SiteKind::City || sent.contains(id) || (ours && !threatened) || !map.connected(Domain::Land, r.at, at) {
                    continue;
                }
                let held = *owner != 0 && !ours;
                if (held && m < 5.0) || (!reach(at) && !bold) {
                    continue;
                }
                let guards: Fx = lay.near(at, fx!("12")).filter(|b| b.team != side.team).map(|b| b.strength).sum();
                if guards.to_num::<f64>() > r.strength.to_num::<f64>() * 0.9 {
                    continue;
                }
                let away = dist(at, r.at);
                let score = if threatened { away / 2 } else if reach(at) { away } else { away * 2 };
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, *id, at));
                }
            }
            match best {
                Some((_, id, at)) => {
                    sent.push(id);
                    self.order(world, vec![r.id], Task::March, at, 0);
                }
                None => {
                    // Sit on the nearest place he holds that nobody watches.
                    let post = lay
                        .sites
                        .iter()
                        .filter(|s| s.1 == self.player && s.2.kind != SiteKind::City && !sent.contains(&s.0))
                        .min_by_key(|s| (dist2(r.at, s.2.at.centre()), s.0));
                    if let Some((id, _, s)) = post {
                        sent.push(*id);
                        self.order(world, vec![r.id], Task::March, s.at.centre(), 0);
                    }
                }
            }
        }
    }

    fn choose(&mut self, world: &World, lay: &Lay, side: &Side, power: Fx, m: f64) -> Aim {
        let me = power.to_num::<f64>();
        let seat = side.seat.expect("checked by the caller").at;
        let foes = |at: V2, reach: Fx| -> Fx {
            lay.near(at, reach).filter(|b| b.team != side.team && b.owner != 0).map(|b| b.strength).sum()
        };
        let at_home = foes(seat, fx!("30"));
        if at_home > fx!("0.9") {
            return Aim::Home;
        }
        // Lick the wounds before the next throw.
        if m - self.beaten < 1.2 {
            return Aim::Gather;
        }
        let cause = |id| get::<Cause>(world, id).map_or(0, |c| c.left);
        let mine = cause(self.player);
        let best = lay.sides.iter().filter(|s| !s.fallen && s.team != side.team).map(|s| cause(s.id)).max().unwrap_or(0);
        // The further behind, the longer the odds a man will take.
        let need = (1.25 - f64::from((best - mine).max(0)) / 6000.0 - (m - 18.0).max(0.0) * 0.02).clamp(0.7, 1.25);
        // With nothing left to save, all in.
        let need = if mine < 3000 && best > mine { need.min(0.5) } else { need };
        let Some((_, holder, city)) = lay.city().copied() else { return Aim::Hunt };
        let ours = holder != 0 && lay.team(holder) == side.team;
        let watch = foes(city.at.centre(), fx!("22"));
        let watch = self.judge(watch);

        // An enemy's Keep, if his army is elsewhere or this is what one came for.
        let engines = lay
            .bands
            .iter()
            .filter(|b| b.owner == self.player && b.kind == CompanyKind::Ram)
            .filter(|b| self.van.contains(&b.id) || dist2(b.at, seat) <= fx!("900"))
            .count();
        let prize = lay
            .sides
            .iter()
            .filter(|s| !s.fallen && s.team != side.team)
            .filter_map(|s| {
                let at = s.seat?.at;
                let map = world.resource::<Map>();
                map.connected(Domain::Land, seat, at).then_some((foes(at, fx!("24")), dist2(at, seat), s.id))
            })
            .min();
        if let Some((guard, _, foe)) = prize {
            let guard = self.judge(guard) * 1.5 + 1.0;
            let edge = me / guard;
            let ready = match self.bent {
                Bent::Besieger => engines >= 1 && m > 8.5 && me >= 4.0 && edge > need * 0.75,
                _ => engines >= 1 && me >= 5.0 && edge > 1.4,
            };
            if ready {
                return Aim::Storm(foe);
            }
        }
        if ours {
            return if watch > me * 1.8 { Aim::Gather } else if self.bent == Bent::Pilgrim || watch > 0.5 || me < 7.0 { Aim::City } else { Aim::Hunt };
        }
        let opens = if self.bent == Bent::Pilgrim { 5.0 } else { 7.5 };
        if m >= opens {
            let enough = if holder == 0 { 4.2 } else { 3.2 };
            if me >= enough && me > watch * if self.aim == Aim::City { need * 0.6 } else { need } {
                return Aim::City;
            }
        }
        if self.bent == Bent::Captain && me > 4.0 && m > 6.0 {
            return Aim::Hunt;
        }
        Aim::Gather
    }

    fn pursue(&mut self, world: &mut World, lay: &Lay, side: &Side, host: &[Band], centre: V2, muster: V2) {
        let seat = side.seat.expect("checked by the caller").at;
        let city = lay.city().map(|c| c.2.at.centre());
        let goal = match self.aim {
            Aim::Home => seat,
            Aim::Gather => muster,
            Aim::City => city.unwrap_or(seat),
            Aim::Storm(foe) => match lay.side(foe).filter(|s| !s.fallen).and_then(|s| s.seat) {
                Some(s) => s.at,
                None => {
                    self.aim = Aim::Gather;
                    seat
                }
            },
            Aim::Hunt => {
                let prey = lay
                    .bands
                    .iter()
                    .filter(|b| b.team != side.team && b.owner != 0 && !b.broken)
                    .min_by_key(|b| (dist2(b.at, centre), b.id));
                prey.map_or(city.unwrap_or(seat), |b| b.at)
            }
        };
        let goal = world.resource::<Map>().nearest_open(Domain::Land, goal, 10).unwrap_or(goal);
        self.camp(world, lay, side, centre, goal);
        let away = self.away();
        let keep = match self.aim {
            Aim::Storm(foe) => keep_of(lay, foe),
            _ => None,
        };
        let (mut marching, mut waiting) = (Vec::new(), Vec::new());
        for b in host {
            let foe = lay
                .bands
                .iter()
                .filter(|f| f.team != side.team && (f.owner != 0 || (self.aim == Aim::City && dist2(centre, goal) < fx!("400") && lay.strength_near(side.team, goal, cause::site_reach(SiteKind::City)) < cause::CITY_YIELDS)))
                .filter(|f| dist2(f.at, b.at) <= NEAR * NEAR)
                .min_by_key(|f| (f.broken, dist2(f.at, b.at), f.id));
            let ram = b.kind == CompanyKind::Ram;
            if let Some(f) = foe.filter(|_| !ram && self.aim != Aim::Home || dist2(b.at, seat) < fx!("900")) {
                self.order(world, vec![b.id], Task::Attack, f.at, f.id);
            } else if let Some(keep) = keep.filter(|_| self.van.contains(&b.id) && dist2(b.at, goal) < fx!("625")) {
                self.order(world, vec![b.id], Task::Attack, goal, keep);
            } else if away && !self.van.contains(&b.id) {
                waiting.push(b.id);
            } else {
                marching.push(b.id);
            }
        }
        self.order(world, waiting, Task::March, muster, 0);
        let task = if away { Task::Advance } else { Task::March };
        self.order(world, marching, task, goal, 0);
        // The commander goes with the strongest company he can soon reach.
        let him = {
            let mut q = world.query::<(&Owner, &Commander, &Body)>();
            q.iter(world).find(|(o, c, _)| o.0 == self.player && c.fate == Fate::Free).map(|(_, c, b)| (c.with, b.pos))
        };
        let Some((with, at)) = him.filter(|h| !host.iter().any(|b| b.id == h.0)) else { return };
        let lead = host.iter().filter(|b| dist2(b.at, at) <= fx!("1600")).max_by_key(|b| (b.strength, b.id));
        match lead {
            Some(b) => self.say(world, PlayerCommand::Ride { with: b.id, to: None }),
            None if with == 0 && dist2(at, muster) > fx!("100") => {
                self.say(world, PlayerCommand::Ride { with: 0, to: Some(muster) });
            }
            None => {}
        }
    }

    /// Carry the chain of supply forward: a camp wherever the next one would
    /// be out of reach of the last.
    fn camp(&mut self, world: &mut World, lay: &Lay, side: &Side, centre: V2, goal: V2) {
        if !matches!(self.aim, Aim::City | Aim::Storm(_)) || keep_of(lay, self.player).is_none() {
            return;
        }
        let nearest = lay
            .posts
            .iter()
            .filter(|p| p.owner == self.player && p.kind != BuildingKind::Market)
            .map(|p| dist(p.at, centre))
            .chain(
                lay.sites.iter().filter(|s| s.1 == self.player && s.2.linked && s.2.kind != SiteKind::City).map(|s| dist(s.2.at.centre(), centre)),
            )
            .min()
            .unwrap_or(Fx::ZERO);
        let arrived = dist2(centre, goal) < fx!("300") && nearest > fx!("40");
        if !(arrived || nearest > fx!("56")) || nearest > fx!("69") {
            return;
        }
        if lay.near(centre, fx!("24")).any(|b| b.team != side.team && b.owner != 0) {
            return;
        }
        let price = structure_def(BuildingKind::Camp).price;
        if get_mut::<Treasury>(world, self.player).is_some_and(|mut t| t.0.pay(&price)) {
            raise_near(world, self.player, BuildingKind::Camp, centre, 14);
        }
    }
}

/// Where a host assembles: a short way out of town, towards the City.
fn muster(world: &World, lay: &Lay, side: &Side) -> V2 {
    let seat = side.seat.expect("checked by the caller").at;
    let to = lay.city().map_or(seat, |c| c.2.at.centre()).sub(seat);
    let far = to.len().max(Fx::ONE);
    let at = seat.add(to.scale(fx!("20").min(far) / far));
    world.resource::<Map>().nearest_open(Domain::Land, at, 12).unwrap_or(seat)
}

fn centre(host: &[Band]) -> V2 {
    let n = Fx::from_num(host.len() as i32);
    let sum = host.iter().fold(V2::ZERO, |a, b| a.add(b.at));
    V2::new(sum.x / n, sum.y / n)
}
