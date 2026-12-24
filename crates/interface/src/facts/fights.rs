//! Who is getting the better of it, wherever men are fighting. Reckoned from the
//! player's own companies and from what his side can see of the others.

use super::{Book, Gather, Me, turn, v2};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use saladin_bridge::Sighted;
use saladin_protocol::{Body, Company, GameId, Housed, Member, Nerve, Owner, Realm, Tick};
use saladin_sim::planner::odds::{Band, odds};
use saladin_sim::{CompanyKind, Fx};

/// Companies of two sides this near each other fight, if either is under blows.
const REACH: f32 = 13.;
/// How much of the way to the new balance the old one goes in one look.
const EASE: f32 = 0.35;
/// A company reaches this far from its middle, and no mark hangs further off.
const BREADTH: f32 = 2.;
const FURTHEST: f32 = 9.;

#[derive(Clone, Debug, PartialEq)]
pub struct Fight {
    pub id: u64,
    pub at: Vec2,
    /// How far out from there the companies in it stand.
    pub around: f32,
    /// Men in it: ours, then theirs.
    pub men: [i32; 2],
    /// Whoever has most men in it on each side.
    pub leads: [u64; 2],
    /// Hundredths of a chance that ours win.
    pub ours: i32,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Fights(pub Vec<Fight>);

/// A company on the field, of ours or of theirs.
#[derive(Clone, Copy, Debug)]
struct Host {
    id: u64,
    owner: u64,
    ours: bool,
    kind: CompanyKind,
    men: i32,
    nerve: i32,
    broken: bool,
    fighting: bool,
    at: Vec2,
}

impl Host {
    fn band(&self) -> Band {
        Band { kind: self.kind, men: Fx::from_num(self.men), heart: Fx::from_num(self.nerve) / 100 }
    }
}

fn reckon(hosts: &[Host], old: &[Fight]) -> Vec<Fight> {
    // Every company starts in a fight of its own; those that meet share one.
    let mut of: Vec<usize> = (0..hosts.len()).collect();
    let mut met = vec![false; hosts.len()];
    for (i, a) in hosts.iter().enumerate().filter(|(_, h)| h.ours) {
        for (j, b) in hosts.iter().enumerate().filter(|(_, h)| !h.ours) {
            if (a.fighting || b.fighting) && a.at.distance(b.at) < REACH {
                (met[i], met[j]) = (true, true);
                let (from, to) = (of[j], of[i]);
                of.iter_mut().filter(|f| **f == from).for_each(|f| *f = to);
            }
        }
    }
    let mut out: Vec<Fight> = Vec::new();
    for root in 0..hosts.len() {
        let all: Vec<&Host> = hosts.iter().enumerate().filter(|(i, _)| met[*i] && of[*i] == root).map(|(_, h)| h).collect();
        if all.is_empty() {
            continue;
        }
        let side = |ours: bool| all.iter().filter(move |h| h.ours == ours);
        let bands = |ours: bool| side(ours).filter(|h| !h.broken).map(|h| h.band()).collect::<Vec<_>>();
        let (mine, his) = (bands(true), bands(false));
        if mine.is_empty() && his.is_empty() {
            continue;
        }
        let men = |ours: bool| side(ours).map(|h| h.men).sum::<i32>();
        let lead = |ours: bool| side(ours).max_by_key(|h| (h.men, h.id)).map_or(0, |h| h.owner);
        let id = all.iter().filter(|h| h.ours).map(|h| h.id).min().unwrap_or(0);
        let at = all.iter().map(|h| h.at * h.men as f32).sum::<Vec2>() / (men(true) + men(false)).max(1) as f32;
        let around = all.iter().map(|h| h.at.distance(at) + BREADTH).fold(0., f32::max).min(FURTHEST).round();
        let chance = odds(&mine, &his).to_num::<f32>() * 100.;
        // The same fight goes on, whichever company of it is the oldest now.
        let before = old.iter().filter(|f| f.at.distance(at) < REACH).min_by(|a, b| a.at.distance(at).total_cmp(&b.at.distance(at)));
        let before = before.filter(|b| out.iter().all(|f| f.id != b.id));
        let ours = before.map_or(chance, |b| b.ours as f32 + (chance - b.ours as f32) * EASE);
        // Rounded away from the old value, or it would never arrive.
        let ours = if before.is_some_and(|b| chance > b.ours as f32) { ours.ceil() } else { ours.floor() };
        out.push(Fight { id: before.map_or(id, |b| b.id), at: at.round(), around, men: [men(true), men(false)], leads: [lead(true), lead(false)], ours: ours as i32 });
    }
    out.sort_by_key(|f| f.id);
    out
}

type Row = (&'static GameId, &'static Owner, &'static Company, &'static Nerve);

fn gather(
    (me, tick, sighted): (Res<Me>, Res<Tick>, Res<Sighted>),
    realms: Query<(&GameId, &Realm)>,
    companies: Query<Row>,
    men: Query<(&Member, &Body), Without<Housed>>,
    mut fights: ResMut<Fights>,
) {
    let teams: HashMap<u64, u8> = realms.iter().map(|(id, r)| (id.0, r.team)).collect();
    let ours = |owner: u64| teams.get(&owner) == Some(&me.team);
    let mut hosts: Vec<Host> = companies
        .iter()
        .filter(|(_, o, ..)| me.above || ours(o.0))
        .map(|(id, o, c, n)| Host {
            id: id.0,
            owner: o.0,
            ours: ours(o.0),
            kind: c.kind,
            men: 0,
            nerve: n.now.to_num(),
            broken: n.broken,
            fighting: n.under_blows(tick.0),
            at: Vec2::ZERO,
        })
        .collect();
    hosts.sort_by_key(|h| h.id);
    for (m, b) in &men {
        if let Ok(i) = hosts.binary_search_by_key(&m.0, |h| h.id) {
            hosts[i].men += 1;
            hosts[i].at += v2(b.pos);
        }
    }
    hosts.retain(|h| h.men > 0);
    hosts.iter_mut().for_each(|h| h.at /= h.men as f32);
    if !me.above {
        hosts.extend(sighted.0.companies.iter().filter(|b| !ours(b.owner)).map(|b| Host {
            id: b.id,
            owner: b.owner,
            ours: false,
            kind: b.kind,
            men: b.men.into(),
            nerve: b.nerve.into(),
            broken: b.broken,
            fighting: b.fighting,
            at: v2(b.at),
        }));
    }
    let next = Fights(reckon(&hosts, &fights.0));
    fights.set_if_neq(next);
}

fn forget(mut fights: ResMut<Fights>) {
    *fights = Fights::default();
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Fights>()
        .add_systems(OnEnter(saladin_bridge::Screen::Loading), forget)
        .add_systems(Update, gather.in_set(Gather).after(super::town::TownSet).run_if(turn(Book::Sight)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(id: u64, ours: bool, men: i32, x: f32) -> Host {
        Host { id, owner: if ours { 1 } else { 2 }, ours, kind: CompanyKind::Levy, men, nerve: 80, broken: false, fighting: true, at: Vec2::new(x, 0.) }
    }

    #[test]
    fn one_mark_for_each_fight() {
        let line = [host(1, true, 20, 0.), host(2, true, 20, 9.), host(3, false, 20, 4.), host(4, false, 20, 14.), host(5, true, 20, 80.), host(6, false, 5, 84.)];
        let f = reckon(&line, &[]);
        assert_eq!(f.len(), 2, "{f:?}");
        assert_eq!((f[0].men, f[1].men), ([40, 40], [20, 5]));
        assert_eq!(f[0].ours, 50);
        assert!(f[1].ours > 90);
    }

    #[test]
    fn it_lasts_as_long_as_the_blows() {
        let mut two = [host(1, true, 20, 0.), host(2, false, 20, 4.)];
        two[0].fighting = false;
        assert_eq!(reckon(&two, &[]).len(), 1, "arrows fall on them alone");
        two[1].fighting = false;
        assert!(reckon(&two, &[]).is_empty());
        assert!(reckon(&[host(1, true, 20, 0.)], &[]).is_empty(), "nobody in sight to weigh against");
    }

    #[test]
    fn nerve_counts_and_the_balance_moves_without_leaping() {
        let mut two = [host(1, true, 20, 0.), host(2, false, 20, 4.)];
        let mut f = reckon(&two, &[]);
        two[1].broken = true;
        f = reckon(&two, &f);
        assert!((51..90).contains(&f[0].ours), "{f:?}");
        for _ in 0..30 {
            f = reckon(&two, &f);
        }
        assert_eq!(f[0].ours, 100);
        two[1].broken = false;
        two[1].nerve = 30;
        assert!(reckon(&two, &[])[0].ours > 60, "shaken men stand worse");
    }
}
