use std::collections::BTreeSet;

use bevy::prelude::*;
use saladin_bridge::act::Pick;
use saladin_bridge::{Groups, Selection};
use saladin_protocol::{
    Building, Commander, Company, Fate, GameId, Housed, Node as Deposit, Owner, Raising, Settler, Site, Soldier, Works,
};
use saladin_sim::{CompanyKind, Tile};

use super::pointer::{Hand, Pointer, to_sim, under};
use super::{company_of, me, owner, row};
use crate::camera::{CameraState, GameCamera};
use crate::render::actors::scene::ActorScene;
use crate::render::sync::row_of;
use crate::terrain::{HeightField, height_at};

fn held(world: &World, keys: [KeyCode; 2]) -> bool {
    world.resource::<ButtonInput<KeyCode>>().any_pressed(keys)
}

pub fn shift(world: &World) -> bool {
    held(world, [KeyCode::ShiftLeft, KeyCode::ShiftRight])
}

pub fn ctrl(world: &World) -> bool {
    held(world, [KeyCode::ControlLeft, KeyCode::ControlRight])
}

fn alt(world: &World) -> bool {
    held(world, [KeyCode::AltLeft, KeyCode::AltRight])
}

fn put(list: &mut Vec<u64>, id: u64) {
    if let Err(at) = list.binary_search(&id) {
        list.insert(at, id);
    }
}

/// In if it was out, out if it was in.
fn flip(list: &mut Vec<u64>, id: u64) {
    match list.binary_search(&id) {
        Ok(at) => {
            list.remove(at);
        }
        Err(at) => list.insert(at, id),
    }
}

/// Adds `more` to what is held. A building or a stranger is only ever held
/// alone, so either side gives way to people.
pub fn join(held: &mut Selection, more: Selection) {
    if more.companies.is_empty() && more.settlers.is_empty() && more.men.is_empty() && !more.commander {
        *held = more;
        return;
    }
    (held.building, held.other) = (None, None);
    more.companies.into_iter().for_each(|id| put(&mut held.companies, id));
    more.settlers.into_iter().for_each(|id| put(&mut held.settlers, id));
    more.men.into_iter().for_each(|id| put(&mut held.men, id));
    held.commander |= more.commander;
}

/// What a click on this row takes hold of.
fn holding(world: &World, id: u64) -> Selection {
    let own = owner(world, id) == me(world) && me(world) != 0;
    if let Some(company) = company_of(world, id) {
        if own {
            return Selection { companies: vec![company], ..default() };
        }
        return Selection { other: Some(company), ..default() };
    }
    if own && row::<Company>(world, id).is_some() {
        return Selection { companies: vec![id], ..default() };
    }
    if own && row::<Settler>(world, id).is_some() {
        return Selection { settlers: vec![id], ..default() };
    }
    if own && row::<Commander>(world, id).is_some_and(|c| c.fate == Fate::Free) {
        return Selection { commander: true, ..default() };
    }
    if own && row::<Building>(world, id).is_some() {
        return Selection { building: Some(id), ..default() };
    }
    Selection { other: Some(id), ..default() }
}

/// The row clicked: something drawn, or the earthwork the pointer rests on.
fn clicked(world: &World) -> Option<u64> {
    under(world).or_else(|| {
        let at = Tile::under(to_sim(world.resource::<Pointer>().ground?));
        let works = world.resource::<Works>();
        works.plan(me(world), at).or_else(|| works.cell(at).map(|cell| cell.id))
    })
}

pub fn click(world: &mut World) {
    let hit = clicked(world);
    let add = shift(world);
    let one_man = alt(world) && hit.is_some_and(|id| owner(world, id) == me(world) && company_of(world, id).is_some());
    let mut selection = world.resource::<Selection>().clone();
    match hit {
        None if add => return,
        None => selection = Selection::default(),
        Some(man) if one_man => {
            let company = company_of(world, man);
            let same = selection.men.first().and_then(|first| company_of(world, *first)) == company;
            if !add || !same {
                selection = Selection::default();
            }
            flip(&mut selection.men, man);
        }
        Some(id) => {
            let what = holding(world, id);
            if !add {
                selection = what;
            } else if let [company] = what.companies[..] {
                (selection.building, selection.other) = (None, None);
                flip(&mut selection.companies, company);
            } else if let [settler] = what.settlers[..] {
                (selection.building, selection.other) = (None, None);
                flip(&mut selection.settlers, settler);
            } else {
                join(&mut selection, what);
            }
        }
    }
    take(world, selection);
}

/// Takes hold of something and lets it answer.
pub fn take(world: &mut World, selection: Selection) {
    if *world.resource::<Selection>() == selection {
        return;
    }
    super::feedback::hail(world, &selection);
    world.insert_resource(selection);
}

/// Every company of the clicked kind on the screen, or every settler.
pub fn all_like(world: &mut World) {
    let Some(hit) = under(world) else { return };
    if owner(world, hit) != me(world) {
        return;
    }
    let kind = company_of(world, hit).and_then(|id| row::<Company>(world, id)).map(|c| c.kind);
    let settlers = row::<Settler>(world, hit).is_some();
    let everything = Rect::from_center_half_size(Vec2::ZERO, Vec2::splat(1e6));
    let mut found = shown(world, everything);
    found.companies.retain(|id| row::<Company>(world, *id).map(|c| c.kind) == kind);
    if !settlers {
        found.settlers.clear();
    }
    found.commander = false;
    if found.is_empty() {
        return;
    }
    if shift(world) {
        let mut all = world.resource::<Selection>().clone();
        join(&mut all, found);
        found = all;
    }
    take(world, found);
}

/// The player's own people drawn inside a part of the screen.
fn shown(world: &mut World, frame: Rect) -> Selection {
    let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<GameCamera>>();
    let Ok((camera, pose)) = cameras.single(world) else { return Selection::default() };
    let screen = camera.logical_viewport_rect().unwrap_or_default();
    let mine = me(world);
    let mut out = Selection::default();
    let mut companies = BTreeSet::new();
    for draw in &world.resource::<ActorScene>().figures {
        let id = row_of(draw.id);
        if id == 0 || owner(world, id) != mine {
            continue;
        }
        let Ok(at) = camera.world_to_viewport(pose, draw.at + Vec3::Y * 0.4) else { continue };
        if !frame.contains(at) || !screen.contains(at) {
            continue;
        }
        if let Some(company) = company_of(world, id) {
            companies.insert(company);
        } else if row::<Settler>(world, id).is_some() {
            put(&mut out.settlers, id);
        } else if row::<Commander>(world, id).is_some() {
            out.commander = true;
        }
    }
    out.companies = companies.into_iter().collect();
    out
}

/// A box takes soldiers before townsfolk: whoever sweeps over a battle does not
/// want the carpenter.
pub fn within(world: &mut World, frame: Rect) {
    let mut found = shown(world, frame);
    if found.marches() {
        found.settlers.clear();
    }
    let add = shift(world);
    if add {
        if found.is_empty() {
            return;
        }
        let mut all = world.resource::<Selection>().clone();
        join(&mut all, found);
        found = all;
    }
    take(world, found);
}

pub fn pick(world: &mut World, pick: Pick) {
    let mine = me(world);
    match pick {
        Pick::StoreGroup(n) => {
            let companies = world.resource::<Selection>().companies.clone();
            if let Some(slot) = world.resource_mut::<Groups>().0.get_mut(usize::from(n)) {
                *slot = companies;
            }
        }
        Pick::Group(n) => {
            let Some(group) = world.resource::<Groups>().0.get(usize::from(n)).cloned() else { return };
            if group.is_empty() {
                return;
            }
            let selection = Selection { companies: group.clone(), ..default() };
            if *world.resource::<Selection>() == selection {
                if let Some(at) = row::<saladin_protocol::Route>(world, group[0]).map(|route| route.anchor) {
                    look(world, at);
                }
            } else {
                take(world, selection);
            }
        }
        Pick::IdleSettlers => {
            let mut all = world.query_filtered::<(&GameId, &Owner, &Settler), Without<Housed>>();
            let mut settlers: Vec<u64> = all
                .iter(world)
                .filter(|(_, owner, settler)| owner.0 == mine && settler.work == 0)
                .map(|(id, ..)| id.0)
                .collect();
            settlers.sort_unstable();
            if !settlers.is_empty() {
                take(world, Selection { settlers, ..default() });
            }
        }
        Pick::Next(kind) => {
            let mut all = world.query_filtered::<(&GameId, &Owner, &Building), Without<Raising>>();
            let mut of_kind: Vec<(u64, saladin_sim::V2)> = all
                .iter(world)
                .filter(|(_, owner, b)| owner.0 == mine && b.kind == kind && b.standing())
                .map(|(id, _, b)| (id.0, b.centre()))
                .collect();
            of_kind.sort_unstable_by_key(|b| b.0);
            let now = world.resource::<Selection>().building.unwrap_or(0);
            let Some(&(id, at)) = of_kind.iter().find(|b| b.0 > now).or(of_kind.first()) else { return };
            take(world, Selection { building: Some(id), ..default() });
            look(world, at);
        }
    }
}

pub fn look(world: &mut World, at: saladin_sim::V2) {
    let (x, z) = (at.x.to_num::<f32>(), at.y.to_num::<f32>());
    let y = world.get_resource::<HeightField>().map_or(0.0, |field| height_at(field, x, z));
    world.resource_mut::<CameraState>().look(Vec3::new(x, y, z));
}

/// Lets go of what has died or gone.
pub fn prune(world: &mut World) {
    let mine = me(world);
    let mut now = world.resource::<Selection>().clone();
    let own = |id: u64| owner(world, id) == mine;
    now.companies.retain(|id| own(*id) && row::<Company>(world, *id).is_some());
    now.settlers.retain(|id| own(*id) && row::<Settler>(world, *id).is_some());
    now.men.retain(|id| own(*id) && row::<Soldier>(world, *id).is_some());
    now.building = now.building.filter(|id| row::<Building>(world, *id).is_some());
    now.other = now.other.filter(|id| {
        let sight = world.resource::<saladin_bridge::Sighted>();
        row::<Deposit>(world, *id).is_some()
            || row::<Site>(world, *id).is_some()
            || sight.0.companies.iter().any(|c| c.id == *id)
            || sight.0.people.iter().any(|p| p.0 == *id)
            || sight.0.buildings.iter().any(|b| b.id == *id)
            || row::<Building>(world, *id).is_some()
    });
    world.resource_mut::<Selection>().set_if_neq(now);
    let mut groups = world.resource::<Groups>().clone();
    groups.0.iter_mut().for_each(|g| g.retain(|id| row::<Company>(world, *id).is_some()));
    world.resource_mut::<Groups>().set_if_neq(groups);
}

/// Companies told to split, whose new half has not appeared yet.
#[derive(Resource, Default)]
pub struct Parting {
    pub parents: Vec<(u64, CompanyKind, f64)>,
    known: BTreeSet<u64>,
}

/// A part split off joins the selection and the groups of its parent.
pub fn adopt(world: &mut World) {
    let mine = me(world);
    let mut all = world.query::<(&GameId, &Owner, &Company)>();
    let mut own: Vec<(u64, CompanyKind)> =
        all.iter(world).filter(|(_, owner, _)| owner.0 == mine).map(|(id, _, c)| (id.0, c.kind)).collect();
    own.sort_unstable_by_key(|c| c.0);
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let mut parting = world.resource_mut::<Parting>();
    parting.parents.retain(|p| p.2 > now);
    let mut born = Vec::new();
    for (id, kind) in &own {
        if !parting.known.contains(id)
            && let Some(at) = parting.parents.iter().position(|p| p.1 == *kind)
        {
            born.push((parting.parents.remove(at).0, *id));
        }
    }
    parting.known = own.into_iter().map(|c| c.0).collect();
    for (parent, child) in born {
        let mut selection = world.resource_mut::<Selection>();
        if selection.companies.contains(&parent) {
            put(&mut selection.companies, child);
        }
        for group in world.resource_mut::<Groups>().0.iter_mut().filter(|g| g.contains(&parent)) {
            put(group, child);
        }
    }
}

#[derive(Component)]
pub struct DragBox;

pub fn spawn_box(mut commands: Commands) {
    commands.spawn((
        DragBox,
        Node { position_type: PositionType::Absolute, border: UiRect::all(Val::Px(1.5)), display: Display::None, ..default() },
        BorderColor::all(Color::srgba(0.98, 0.93, 0.78, 0.9)),
        BackgroundColor(Color::srgba(0.98, 0.93, 0.78, 0.07)),
        Pickable::IGNORE,
    ));
}

pub fn draw_box(hand: Res<Hand>, pointer: Res<Pointer>, scale: Res<UiScale>, mut node: Single<&mut Node, With<DragBox>>) {
    let frame = hand.pressed.zip(pointer.screen).filter(|(from, to)| from.distance(*to) > super::pointer::DRAG);
    let Some((from, to)) = frame else {
        if node.display != Display::None {
            node.display = Display::None;
        }
        return;
    };
    let frame = Rect::from_corners(from / scale.0, to / scale.0);
    node.display = Display::Flex;
    (node.left, node.top) = (Val::Px(frame.min.x), Val::Px(frame.min.y));
    (node.width, node.height) = (Val::Px(frame.width()), Val::Px(frame.height()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_join_people_and_push_a_building_aside() {
        let mut held = Selection { building: Some(9), ..default() };
        join(&mut held, Selection { companies: vec![4], ..default() });
        join(&mut held, Selection { companies: vec![2, 4], settlers: vec![7], ..default() });
        assert_eq!(held, Selection { companies: vec![2, 4], settlers: vec![7], ..default() });
        flip(&mut held.companies, 4);
        assert_eq!(held.companies, vec![2]);
        join(&mut held, Selection { building: Some(9), ..default() });
        assert_eq!(held, Selection { building: Some(9), ..default() });
    }
}
