use crate::*;
use saladin_sim::battle_line::{self, default_files, slot_at, spare_at};
use saladin_sim::companies::COMPANY_MIN;
use saladin_sim::structures::hp_at;
use saladin_sim::{
    BuildState, BuildingKind, CompanyKind, Difficulty, Faction, Good, Goods, MapSpec, Order, Persona, Shape,
    Tile, company_def,
};

pub const START_STOCK: Goods =
    Goods::of(&[(Good::Wood, 150), (Good::Stone, 60), (Good::Food, 200), (Good::Gold, 50)]);
pub const START_SETTLERS: usize = 8;
pub const COMMANDER_HP: i32 = 260;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Control {
    #[default]
    Human,
    Bot { difficulty: Difficulty, persona: Persona },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSetup {
    /// Never zero, which is the relay, and below `FIRST_ID`.
    pub player: u64,
    pub name: String,
    pub faction: Faction,
    pub team: u8,
    pub control: Control,
}

/// Everything that decides how a match begins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchSetup {
    pub map: MapSpec,
    pub rules: Rules,
    pub seats: Vec<SeatSetup>,
}

impl MatchSetup {
    pub fn sound(&self) -> bool {
        let mut ids: Vec<u64> = self.seats.iter().map(|s| s.player).collect();
        ids.sort_unstable();
        ids.dedup();
        !ids.is_empty()
            && ids.len() == self.seats.len()
            && ids.len() <= saladin_sim::MAX_PLAYERS
            && usize::from(self.map.players) >= ids.len()
            && ids.iter().all(|id| (1..FIRST_ID).contains(id))
            && self.seats.iter().all(|s| s.team < MAX_TEAMS)
    }
}

/// Seat everyone. Runs as the first command of a match.
pub(crate) fn begin(world: &mut World, setup: &MatchSetup) -> Result<(), Why> {
    if world.resource::<Match>().phase != Phase::Forming || !setup.sound() {
        return Err(Why::NotNow);
    }
    // A client lays the ground beforehand, off its render thread.
    if world.get_resource::<Map>().is_none_or(|m| m.spec() != setup.map) {
        world.insert_resource(Map(Arc::new(GameMap::generate(setup.map))));
    }
    let map = world.resource::<Map>().clone();
    if map.seats().len() < setup.seats.len() {
        return Err(Why::NotNow);
    }
    *world.resource_mut::<Match>() =
        Match { phase: Phase::Running, rules: setup.rules, winner: None, ended_at: 0 };
    let salt = setup.map.seed as u32 ^ (setup.map.seed >> 32) as u32;
    world.insert_resource(SimRng(Rng::new(saladin_sim::rng::mix_seed(salt, 0x5a1a))));

    for n in map.nodes() {
        let node = Node { kind: n.kind, at: n.pos, left: n.amount, cap: n.amount, regen: n.regen };
        spawn(world, node);
    }
    for s in &map.plan().sites {
        let site = Site {
            kind: s.kind,
            at: s.at,
            claimant: 0,
            claim: saladin_sim::Fx::ZERO,
            grant: Default::default(),
            settled_at: 0,
            linked: false,
        };
        spawn(world, (Owner(0), site));
    }
    for (slot, seat) in setup.seats.iter().enumerate() {
        let realm = Realm {
            name: seat.name.clone(),
            faction: seat.faction,
            team: seat.team,
            colour: slot as u8,
            control: seat.control,
            stewarded: false,
            deputies: Deputies::default(),
            fallen_at: None,
            roll: 0,
        };
        let e = world.spawn((GameId(seat.player), realm, Treasury(START_STOCK))).id();
        if seat.control != Control::Human {
            world.entity_mut(e).insert(Mind::default());
        }
    }
    Works::rebuild(world);
    for (slot, seat) in setup.seats.iter().enumerate() {
        found_town(world, &map, seat, map.seats()[slot].keep);
    }
    Ok(())
}

fn found_town(world: &mut World, map: &Map, seat: &SeatSetup, keep: Tile) {
    let player = seat.player;
    let half = saladin_sim::KEEP_FOOTPRINT / 2;
    let middle = Tile::new(map.size() / 2, map.size() / 2).centre();
    // Its door opens on the road, or else on the most open ground.
    let door = saladin_sim::planner::town::front(map, keep, middle);
    raise_piece(world, player, BuildingKind::Keep, keep.step(-half, -half), door, 1);

    // Places around the Keep, nearest first, on ground a man can stand on.
    let reach = half + 6;
    let mut spots: Vec<Tile> = (-reach..=reach)
        .flat_map(|dy| (-reach..=reach).map(move |dx| keep.step(dx, dy)))
        .filter(|&t| map.region(saladin_sim::Domain::Land, t.centre()) == map.region(saladin_sim::Domain::Land, keep.centre()))
        .filter(|&t| map.point_clear(saladin_sim::Domain::Land, t.centre()) && world.resource::<Works>().cell(t).is_none())
        .collect();
    spots.sort_by_key(|t| (saladin_sim::dist2(t.centre(), keep.centre()), *t));
    let mut spots = spots.into_iter();
    for spot in spots.by_ref().take(START_SETTLERS) {
        spawn_settler(world, player, spot.centre());
    }
    let spot = spots.next().unwrap_or(keep);
    let stand = Route { anchor: spot.centre(), arrived: true, ..Route::default() };
    spawn(world, (Owner(player), Body::at(spot.centre(), 0), Health::full(COMMANDER_HP), Commander::default(), stand));

    // Both sides begin with as much strength, whatever their first company weighs.
    let escort: &[(CompanyKind, usize)] = match seat.faction {
        Faction::Ayyubid => &[(CompanyKind::SpearGuard, 14), (CompanyKind::Archers, 5)],
        Faction::Crusader => &[(CompanyKind::Sergeants, 12)],
    };
    let facing = saladin_sim::formation::heading_of(middle.sub(keep.centre()));
    for &(kind, men) in escort {
        let muster = spots.nth(12).unwrap_or(keep).centre();
        raise_company(world, player, kind, men, muster, facing);
    }
}

pub fn spawn_settler(world: &mut World, player: u64, at: V2) -> u64 {
    spawn(world, (Owner(player), Body::at(at, 0), Health::full(30), Settler::default()))
}

/// A company drawn up around `at`, every man on ground he can stand on.
pub fn raise_company(
    world: &mut World,
    player: u64,
    kind: CompanyKind,
    men: usize,
    at: V2,
    facing: u8,
) -> u64 {
    let def = company_def(kind);
    let map = world.resource::<Map>().clone();
    let at = map.nearest_open(def.domain, at, 12).unwrap_or(at);
    let id = new_company(world, player, kind, men.max(if def.men == 1 { 1 } else { COMPANY_MIN }), at, facing);
    let files = default_files(men as i32);
    let pitch = battle_line::pitch(kind);
    let clear = |p: &V2| {
        map.segment_clear(def.domain, at, *p) && world.resource::<Works>().cell(Tile::under(*p)).is_none()
    };
    // The same places the company would take up by itself on this ground.
    let n = men as i32;
    let mut spare = (0..4 * n).map(|k| spare_at(at, facing, k, n, files, pitch)).filter(|p| clear(p));
    let places: Vec<V2> = (0..n)
        .map(|slot| {
            let own = slot_at(at, facing, Shape::Line, slot, n, files, pitch);
            if clear(&own) { own } else { spare.next().unwrap_or(at) }
        })
        .collect();
    for (slot, place) in places.into_iter().enumerate() {
        let soldier = Soldier::new(kind, slot as u8);
        let body = Body::at(place, facing);
        spawn(world, (Owner(player), Member(id), soldier, body, Health::full(def.hp)));
    }
    if let Some(mut t) = get_mut::<Tally>(world, player) {
        t.raised += men as u32;
    }
    world.resource_mut::<Chronicle>().0.push(Event::Raised { company: id });
    id
}

/// An empty company standing at `at`; its men follow.
pub(crate) fn new_company(world: &mut World, player: u64, kind: CompanyKind, size: usize, at: V2, facing: u8) -> u64 {
    let number = get_mut::<Realm>(world, player).map_or(0, |mut r| {
        r.roll += 1;
        r.roll
    });
    let tick = world.resource::<Tick>().0;
    let order = Order::stand(at, facing, tick);
    let files = default_files(size as i32);
    let route = Route { order: Some(order), anchor: at, heading: facing, arrived: true, files, ..Route::default() };
    spawn(world, (Owner(player), Company::new(kind, number, size as u8), Orders::stand(order), route))
}

/// Put a finished building on the map.
pub fn raise_piece(world: &mut World, player: u64, kind: BuildingKind, at: Tile, facing: u8, level: u8) -> u64 {
    let b = Building { kind, at, facing, level, state: BuildState::Standing };
    let id = spawn(world, (Owner(player), b, Health::full(hp_at(kind, level))));
    furnish(world, id);
    id
}

/// Give a building the parts its kind works with, and enter it in `Works`.
pub(crate) fn furnish(world: &mut World, id: u64) {
    let (Some(e), Some(&b), Some(&Owner(owner))) = (entity(world, id), get::<Building>(world, id), get::<Owner>(world, id))
    else {
        return;
    };
    let def = b.def();
    let mut open = false;
    if b.standing() {
        let mut e = world.entity_mut(e);
        if def.recipe.is_some() || matches!(b.kind, BuildingKind::Fishery | BuildingKind::PitchWorks | BuildingKind::Market) {
            e.insert_if_new(Workshop::default());
        }
        if !def.raises.is_empty() || b.kind == BuildingKind::Keep {
            e.insert_if_new(Yard::default());
        }
        if matches!(def.footing, saladin_sim::structures::Footing::Gate(_)) {
            e.insert_if_new(Gate { open: true, ..Gate::default() });
            open = e.get::<Gate>().is_some_and(|g| g.open);
        }
    }
    if b.standing() && let Some(crop) = saladin_sim::farming::husbandry(b.kind) && get::<Field>(world, id).is_none() {
        let map = world.resource::<Map>().clone();
        let soil: saladin_sim::Fx = b.tiles().map(|t| map.tile(t).soil).sum();
        let cap = crop.cap(soil / b.tiles().count() as i64);
        world.entity_mut(e).insert(Field { crop: crop.first_day(cap), cap, ripe: false, standing: 0, young: true });
    }
    let team = get::<Realm>(world, owner).map_or(works::NEUTRAL, |r| r.team);
    world.resource_mut::<Works>().put(id, owner, team, &b, open);
}
