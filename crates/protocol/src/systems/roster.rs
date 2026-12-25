use crate::*;
use saladin_sim::{BuildState, Buckets, BuildingKind, CompanyKind, Fx, Tile, company_def};

/// A man afoot, mounted or at an engine, or a commander at large.
#[derive(Clone, Copy)]
pub(super) struct Man {
    pub entity: Entity,
    pub id: u64,
    /// Zero for a commander.
    pub company: u64,
    pub band: usize,
    pub team: u8,
    pub soldier: Soldier,
    pub body: Body,
    pub radius: Fx,
}

/// One company as the systems of a tick see it.
#[derive(Clone, Copy)]
pub(super) struct Band {
    pub id: u64,
    pub entity: Entity,
    pub owner: u64,
    pub team: u8,
    pub kind: CompanyKind,
    pub from: usize,
    pub to: usize,
    /// Where its men are on the whole, and how far the furthest is from there.
    pub middle: V2,
    pub spread: Fx,
}

impl Band {
    pub fn men(&self) -> std::ops::Range<usize> {
        self.from..self.to
    }
}

type Ranked = (Entity, &'static GameId, &'static Member, &'static Soldier, &'static Body);
type Leaders = (Entity, &'static GameId, &'static Owner, &'static Commander, &'static Body);

/// The Keep a commander has gone into: one of his own side's that he stands at
/// with no company and nowhere to go. Nobody gets at him there until its doors
/// are forced.
pub(super) fn within_keep(world: &World, owner: u64, him: &Commander, body: &Body) -> Option<u64> {
    if him.with != 0 || him.goal.is_some() {
        return None;
    }
    let team = get::<Realm>(world, owner)?.team;
    let works = world.resource::<Works>();
    // No Keep fits between tiles half its width apart.
    const STEP: i32 = saladin_sim::KEEP_FOOTPRINT / 2;
    [-STEP, 0, STEP]
        .into_iter()
        .flat_map(|y| [-STEP, 0, STEP].map(|x| Tile::under(body.pos).step(x, y)))
        .filter_map(|t| works.cell(t))
        .find(|c| c.kind == BuildingKind::Keep && c.team == team && c.state == BuildState::Standing)
        .map(|c| c.id)
}

/// Everybody who can march or fight, company by company in id order and man by
/// man in rank order; commanders last. Rebuilt in place, so it allocates only
/// while it grows.
#[derive(Default)]
pub(super) struct Roster {
    pub men: Vec<Man>,
    pub bands: Vec<Band>,
    /// First commander in `men`.
    pub leaders: usize,
    pub near: Buckets,
    ranked: Option<QueryState<Ranked, Without<Housed>>>,
    leading: Option<QueryState<Leaders, Without<Housed>>>,
}

pub(super) const LEADER_RADIUS: Fx = saladin_sim::scale::span("mount");

impl Roster {
    pub fn call(&mut self, world: &mut World) {
        let ranked = self.ranked.get_or_insert_with(|| world.query_filtered());
        self.men.clear();
        self.bands.clear();
        self.men.extend(ranked.iter(world).map(|(entity, id, m, soldier, body)| Man {
            entity,
            id: id.0,
            company: m.0,
            band: 0,
            team: works::NEUTRAL,
            soldier: *soldier,
            body: *body,
            radius: company_def(soldier.kind).radius,
        }));
        self.men.sort_unstable_by_key(|m| (m.company, m.soldier.slot, m.id));

        let mut from = 0;
        while from < self.men.len() {
            let id = self.men[from].company;
            let to = from + self.men[from..].iter().take_while(|m| m.company == id).count();
            if let Some(entity) = entity(world, id) {
                let owner = world.get::<Owner>(entity).map_or(0, |o| o.0);
                let team = get::<Realm>(world, owner).map_or(works::NEUTRAL, |r| r.team);
                let men = &mut self.men[from..to];
                let sum = men.iter().fold(V2::ZERO, |a, m| a.add(m.body.pos));
                let n = Fx::from_num(men.len() as i32);
                let middle = V2::new(sum.x / n, sum.y / n);
                let far = men.iter().map(|m| saladin_sim::dist2(m.body.pos, middle)).max();
                for m in men.iter_mut() {
                    (m.band, m.team) = (self.bands.len(), team);
                }
                self.bands.push(Band {
                    id,
                    entity,
                    owner,
                    team,
                    kind: men[0].soldier.kind,
                    from,
                    to,
                    middle,
                    spread: saladin_sim::fx_sqrt(far.unwrap_or(Fx::ZERO)),
                });
            }
            from = to;
        }

        self.leaders = self.men.len();
        let leading = self.leading.get_or_insert_with(|| world.query_filtered());
        for (entity, id, owner, him, body) in leading.iter(world) {
            if him.fate == Fate::Free && within_keep(world, owner.0, him, body).is_none() {
                self.men.push(Man {
                    entity,
                    id: id.0,
                    company: 0,
                    band: usize::MAX,
                    team: get::<Realm>(world, owner.0).map_or(works::NEUTRAL, |r| r.team),
                    soldier: Soldier::new(CompanyKind::Knights, 0),
                    body: *body,
                    radius: LEADER_RADIUS,
                });
            }
        }
        self.men[self.leaders..].sort_unstable_by_key(|m| m.id);
    }

    /// Sort everybody by the tile he stands on.
    pub fn scatter(&mut self, size: i32) {
        self.near.fill(size, self.men.iter().map(|m| m.body.pos));
    }

}
