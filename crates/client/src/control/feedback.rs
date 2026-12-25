//! What the player gets back before the simulation has heard him: marks on the
//! ground, the places of his men, voices, and the outline of what he laid out.

use bevy::prelude::*;
use saladin_bridge::{OrderGiven, Plan, Selection, Verb};
use saladin_protocol::{Company, Node, Realm, Site, Works};
use saladin_sim::battle_line::{Muster, Station};
use saladin_sim::{Faction, Intent, NodeKind, Shape, Tile, V2, placement};

use super::{me, row};
use crate::audio::{Bark, Speaker, VoiceQueue};
use crate::render::actors::scene::{ActorScene, BurstDraw, BurstLook};
use crate::terrain::{HeightField, height_at};

pub const MARCH: u32 = 0x8FD07A;
pub const ATTACK: u32 = 0xE0563A;

pub const MARK_SECONDS: f32 = 0.55;
pub const STAND_SECONDS: f32 = 1.1;
/// A plan shown before its blueprint exists. Far longer than any delay.
const LAID_SECONDS: f32 = 2.0;
const SAME_SPOT: f32 = 0.75;
const SAME_MOMENT: f64 = 0.3;

pub struct Laid {
    pub plan: Plan,
    pub at: Tile,
    pub age: f32,
}

#[derive(Resource, Default)]
pub struct Echo {
    pub marks: Vec<(V2, u32, f32)>,
    /// The line just ordered, and how old it is.
    pub line: Option<(Vec<(Muster, Station)>, Shape, f32)>,
    pub laid: Vec<Laid>,
    dust: Vec<V2>,
    last: Option<(Vec<u64>, Intent, f64)>,
}

impl Echo {
    pub fn mark(&mut self, at: V2, colour: u32) {
        self.marks.push((at, colour, 0.0));
    }

    pub fn stand(&mut self, line: Vec<(Muster, Station)>, shape: Shape) {
        self.line = Some((line, shape, 0.0));
    }

    pub fn lay(&mut self, plan: Plan, tiles: &[Tile]) {
        // A long wall raises a little dust all along, not a storm.
        let every = tiles.len().div_ceil(24).max(1);
        self.dust.extend(tiles.iter().step_by(every).map(|t| placement::centre(plan.kind, *t, plan.facing)));
        self.laid.extend(tiles.iter().map(|&at| Laid { plan, at, age: 0.0 }));
    }

    /// Whether this order only says again what was just said.
    pub fn repeats(&mut self, companies: &[u64], intent: &Intent, now: f64) -> bool {
        let near = |a: V2, b: V2| {
            let (x, y) = ((a.x - b.x).to_num::<f32>(), (a.y - b.y).to_num::<f32>());
            Vec2::new(x, y).length() < SAME_SPOT
        };
        let again = self.last.as_ref().is_some_and(|(who, last, then)| {
            who == companies
                && now - then < SAME_MOMENT
                && near(last.at, intent.at)
                && Intent { at: intent.at, ..*last } == *intent
        });
        if !again {
            self.last = Some((companies.to_vec(), *intent, now));
        }
        again
    }
}

fn faction(world: &World) -> Faction {
    row::<Realm>(world, me(world)).map_or(Faction::default(), |realm| realm.faction)
}

fn speaker(world: &World, company: u64) -> Option<Speaker> {
    row::<Company>(world, company).map(|c| Speaker::Company(c.kind, faction(world)))
}

fn say(world: &mut World, who: Speaker, bark: Bark) {
    world.resource_mut::<VoiceQueue>().0.push((who, bark));
}

/// Those just taken in hand say so.
pub fn hail(world: &mut World, selection: &Selection) {
    let who = if selection.commander {
        Some(Speaker::Commander(faction(world)))
    } else if let Some(company) = selection.companies.first() {
        speaker(world, *company)
    } else {
        (!selection.settlers.is_empty()).then(|| Speaker::Settler(faction(world)))
    };
    if let Some(who) = who {
        say(world, who, Bark::Chosen);
    }
}

pub fn answer_settlers(world: &mut World, work: u64) {
    let bark = match row::<Node>(world, work).map(|node| node.kind) {
        Some(NodeKind::Timber) => Bark::Wood,
        Some(NodeKind::Herd | NodeKind::Fish) => Bark::Food,
        Some(NodeKind::Gold) => Bark::Gold,
        Some(_) => Bark::Stone,
        None if row::<Site>(world, work).is_some() => Bark::Build,
        None => Bark::March,
    };
    say(world, Speaker::Settler(faction(world)), bark);
}

pub fn answer_commander(world: &mut World) {
    say(world, Speaker::Commander(faction(world)), Bark::March);
}

/// The words an order is taken with.
fn reply(verb: Option<Verb>, at_foes: bool) -> Bark {
    match verb {
        Some(Verb::Advance | Verb::Charge) => Bark::Attack,
        Some(Verb::Hold | Verb::Brace | Verb::Guard) => Bark::Hold,
        Some(Verb::Withdraw | Verb::Feign) => Bark::Retreat,
        _ if at_foes => Bark::Attack,
        _ => Bark::March,
    }
}

pub fn answer(world: &mut World, mut read: Local<bevy::ecs::message::MessageCursor<OrderGiven>>) {
    let given: Vec<OrderGiven> = read.read(world.resource::<Messages<OrderGiven>>()).cloned().collect();
    for order in given {
        let at_foes = world.resource::<Echo>().marks.last().is_some_and(|mark| mark.1 == ATTACK);
        let bark = reply(order.verb, at_foes);
        // Where the commander rides along, the word is his; standing still is
        // for the men to promise.
        let who = if world.resource::<Selection>().commander && bark != Bark::Hold {
            Some(Speaker::Commander(faction(world)))
        } else {
            order.companies.first().and_then(|id| speaker(world, *id))
        };
        if let Some(who) = who {
            say(world, who, bark);
        }
    }
}

pub fn fade(world: &mut World) {
    let dt = world.resource::<Time<Real>>().delta_secs();
    let mine = me(world);
    let mut echo = std::mem::take(&mut *world.resource_mut::<Echo>());
    echo.marks.iter_mut().for_each(|mark| mark.2 += dt);
    echo.marks.retain(|mark| mark.2 < MARK_SECONDS);
    if let Some(line) = &mut echo.line {
        line.2 += dt;
    }
    echo.line = echo.line.filter(|line| line.2 < STAND_SECONDS);
    let works = world.resource::<Works>();
    echo.laid.iter_mut().for_each(|laid| laid.age += dt);
    echo.laid.retain(|laid| {
        laid.age < LAID_SECONDS && works.plan(mine, laid.at).is_none() && works.cell(laid.at).is_none_or(|c| c.owner != mine)
    });
    let heights = |at: V2| {
        let (x, z) = (at.x.to_num::<f32>(), at.y.to_num::<f32>());
        Vec3::new(x, world.get_resource::<HeightField>().map_or(0.0, |field| height_at(field, x, z)) + 0.1, z)
    };
    let puffs: Vec<Vec3> = std::mem::take(&mut echo.dust).into_iter().map(heights).collect();
    *world.resource_mut::<Echo>() = echo;
    let mut scene = world.resource_mut::<ActorScene>();
    scene.bursts.extend(puffs.into_iter().map(|at| BurstDraw { look: BurstLook::Dust, at, toward: Vec3::Y, force: 1.6 }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use saladin_sim::BuildingKind;
    use saladin_sim::{Fx, Task};

    #[test]
    fn an_order_is_answered_in_kind() {
        assert_eq!(reply(Some(Verb::Charge), false), Bark::Attack);
        assert_eq!(reply(Some(Verb::Brace), true), Bark::Hold);
        assert_eq!(reply(Some(Verb::Withdraw), true), Bark::Retreat);
        assert_eq!(reply(None, true), Bark::Attack);
        assert_eq!(reply(None, false), Bark::March);
    }

    #[test]
    fn hammering_one_spot_is_one_order_and_moving_on_is_another() {
        let mut echo = Echo::default();
        let to = |x: i32| Intent::to(Task::March, V2::new(Fx::from_num(x), Fx::from_num(9)));
        assert!(!echo.repeats(&[1], &to(4), 0.0));
        assert!(echo.repeats(&[1], &to(4), 0.1));
        assert!(!echo.repeats(&[1, 2], &to(4), 0.15), "somebody joined");
        assert!(!echo.repeats(&[1, 2], &to(8), 0.2), "somewhere else");
        assert!(!echo.repeats(&[1, 2], &to(8), 0.9), "long after");
    }

    #[test]
    fn a_wall_drawn_without_towers_raises_dust_only_for_itself() {
        let mut echo = Echo::default();
        let wall: Vec<Tile> = (0..60).map(|x| Tile::new(x, 9)).collect();
        echo.lay(Plan::of(BuildingKind::Wall), &wall);
        echo.lay(Plan::of(BuildingKind::Tower), &[]);
        assert_eq!(echo.laid.len(), 60);
        assert!((12..=24).contains(&echo.dust.len()), "{} puffs", echo.dust.len());
    }
}
