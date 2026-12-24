use crate::Table;
use crate::mock::{ME, Troupe};
use bevy::input_focus::InputFocus;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use saladin_bridge::act::Pick;
use saladin_bridge::{Act, InterfaceFocus, Mode, Selection, Shell, Verb};
use saladin_interface::action::{Drawer, Overlay, Page, Trade, UiAction};
use saladin_interface::keys::Binding;
use saladin_interface::mount::Acts;
use saladin_interface::state::{Nav, Preferences};
use saladin_interface::tips::Tips;
use saladin_protocol::{PlayerCommand, Policy, Tick, Treasury};
use saladin_sim::{BuildingKind, Good, Ration};

const DESK: UVec2 = UVec2::new(1920, 1080);

#[test]
fn a_press_on_a_card_picks_that_company() {
    let mut t = Table::new(DESK);
    t.show("field");
    let id = t.world().resource::<Troupe>().0.companies[2];
    let is_card = move |a: &UiAction| matches!(a, UiAction::Select { what, .. } if what.companies == [id]);
    let at = t.find(is_card);
    t.press(at, PointerButton::Primary);
    let asked = t.asked();
    assert!(matches!(&asked[..], [Act::Select { what, add: false }] if what.companies == [id]), "{asked:?}");
}

#[test]
fn the_pointer_belongs_to_a_panel_only_while_over_it() {
    let mut t = Table::new(DESK);
    t.show("field");
    t.hover(Vec2::new(300., 60.));
    assert!(t.world().resource::<InterfaceFocus>().pointer);
    t.hover(Vec2::new(960., 500.));
    assert!(!t.world().resource::<InterfaceFocus>().pointer);
}

#[test]
fn orders_go_out_as_verbs_and_the_shut_ones_do_not() {
    let mut t = Table::new(DESK);
    t.show("company");
    let at = t.find(|a| matches!(a, UiAction::Verb(Verb::Withdraw)));
    t.press(at, PointerButton::Primary);
    assert!(matches!(t.asked()[..], [Act::Verb(Verb::Withdraw)]));
    let at = t.find(|a| matches!(a, UiAction::Verb(Verb::Merge)));
    t.press(at, PointerButton::Primary);
    assert!(t.asked().is_empty(), "one company has nobody to merge with");
}

#[test]
fn bread_is_a_command_and_the_drawer_shows_what_the_sim_made_of_it() {
    let mut t = Table::new(DESK);
    t.show("town");
    let at = t.find(|a| matches!(a, UiAction::Command(PlayerCommand::SetPolicy { ration: Ration::Double, .. })));
    t.press(at, PointerButton::Primary);
    assert!(matches!(t.asked()[..], [Act::Command(PlayerCommand::SetPolicy { ration: Ration::Double, .. })]));
    let e = crate::mock::entity(t.world(), ME);
    assert_eq!(t.world().get::<Policy>(e).unwrap().ration, Ration::Full, "the interface itself changed nothing");
}

#[test]
fn three_keys_place_a_mill() {
    let mut t = Table::new(DESK);
    t.show("build_hearth");
    t.world().resource_mut::<Nav>().building = false;
    t.key(KeyCode::KeyB);
    t.key(KeyCode::Digit2);
    assert_eq!(t.world().resource::<Nav>().build, Trade::Food);
    let i = saladin_interface::hud::deck::build_list(Trade::Food).iter().position(|k| *k == BuildingKind::Mill).unwrap();
    t.key([KeyCode::KeyQ, KeyCode::KeyW, KeyCode::KeyE, KeyCode::KeyR, KeyCode::KeyT][i]);
    let asked = t.asked();
    assert!(matches!(&asked[..], [Act::Mode(Mode::Build(p))] if p.kind == BuildingKind::Mill), "{asked:?}");
}

#[test]
fn a_war_can_be_begun_without_the_mouse() {
    let mut t = Table::new(DESK);
    t.show("title");
    for _ in 0..2 {
        let doing = focused(&mut t);
        if matches!(doing, Some(UiAction::Page(Page::Skirmish))) {
            break;
        }
        t.key(KeyCode::Tab);
    }
    t.key(KeyCode::Enter);
    assert_eq!(t.world().resource::<Nav>().page, Page::Skirmish);
    for _ in 0..60 {
        if matches!(focused(&mut t), Some(UiAction::BeginSkirmish)) {
            break;
        }
        t.key(KeyCode::Tab);
    }
    t.key(KeyCode::Enter);
    let asked = t.asked();
    assert!(matches!(&asked[..], [Act::Shell(Shell::Skirmish(s))] if s.seats.len() >= 2), "{asked:?}");
}

/// Everything that can be pressed on this page is reached by Tab alone.
#[test]
fn tab_walks_through_every_page() {
    let mut t = Table::new(DESK);
    for page in ["skirmish", "friends", "lobby", "settings_keys", "settings_picture", "pause", "results_story"] {
        t.show(page);
        let world = t.world();
        let mut q = world.query_filtered::<(Entity, &Acts), (With<bevy::ui_widgets::Button>, Without<bevy::ui::InteractionDisabled>)>();
        let modal = if ["pause", "results_story"].contains(&page) { Some(under_the_overlay(world)) } else { None };
        let mut left: Vec<Entity> =
            q.iter(world).filter(|(e, a)| a.left.is_some() && modal.as_ref().is_none_or(|m| m.contains(e))).map(|(e, _)| e).collect();
        let n = left.len();
        assert!(n > 1, "{page} has something to press");
        for _ in 0..n + 12 {
            t.key(KeyCode::Tab);
            let now = t.world().resource::<InputFocus>().get();
            left.retain(|e| Some(*e) != now);
        }
        assert!(left.is_empty(), "{page}: {} of {n} never reached", left.len());
    }
}

fn under_the_overlay(world: &mut World) -> Vec<Entity> {
    let mut q = world.query::<(Entity, &bevy::input_focus::tab_navigation::TabGroup)>();
    let root = q.iter(world).find(|(_, g)| g.modal).expect("a modal page").0;
    let mut all = vec![root];
    let mut i = 0;
    while i < all.len() {
        if let Some(kids) = world.get::<Children>(all[i]) {
            all.extend(kids.iter());
        }
        i += 1;
    }
    all
}

fn focused(t: &mut Table) -> Option<UiAction> {
    let e = t.world().resource::<InputFocus>().get()?;
    t.world().get::<Acts>(e)?.left.clone()
}

#[test]
fn escape_shuts_one_thing_at_a_time() {
    let mut t = Table::new(DESK);
    t.show("town");
    t.key(KeyCode::Escape);
    assert_eq!(t.world().resource::<Nav>().drawer, None);
    t.key(KeyCode::Escape);
    assert_eq!(t.world().resource::<Nav>().overlay, Some(Overlay::Menu));
    t.key(KeyCode::Escape);
    assert_eq!(t.world().resource::<Nav>().overlay, None);
}

#[test]
fn escape_leaves_a_selection_to_the_client() {
    let mut t = Table::new(DESK);
    t.show("company");
    t.key(KeyCode::Escape);
    assert_eq!(t.world().resource::<Nav>().overlay, None);
    assert!(!t.world().resource::<Selection>().is_empty());
}

#[test]
fn a_new_key_opens_what_the_old_one_did() {
    let mut t = Table::new(DESK);
    t.show("settings_keys");
    let at = t.find(|a| matches!(a, UiAction::Listen(Binding::Town)));
    t.press(at, PointerButton::Primary);
    t.key(KeyCode::F9);
    assert_eq!(t.world().resource::<Preferences>().keys.key(Binding::Town), KeyCode::F9);
    let keys = t.world().resource::<Preferences>().clone();
    t.show("field");
    t.world().insert_resource(keys);
    t.key(KeyCode::F9);
    assert_eq!(t.world().resource::<Nav>().drawer, Some(Drawer::Town));
}

#[test]
fn a_tip_waits_and_then_goes_deeper() {
    let mut t = Table::new(DESK);
    t.show("field");
    let at = t.find(|a| matches!(a, UiAction::Drawer(Drawer::Town)));
    t.hover(at);
    assert!(!t.world().resource::<Tips>().says().is_some(), "not at once");
    t.frames(12);
    assert!(matches!(t.world().resource::<Tips>().says(), Some((_, false))));
    t.frames(40);
    assert!(matches!(t.world().resource::<Tips>().says(), Some((_, true))));
    t.hover(Vec2::new(960., 500.));
    assert!(!t.world().resource::<Tips>().says().is_some());
}

#[test]
fn nothing_is_drawn_while_nothing_changes() {
    let mut t = Table::new(DESK);
    for scene in ["title", "skirmish", "town", "build_castle", "results_graphs"] {
        t.show(scene);
        // Tidings leave by themselves.
        t.frames(500);
        let before = t.work();
        t.frames(60);
        assert_eq!(t.work(), before, "{scene}");
    }
}

#[test]
fn a_tick_that_changes_one_good_touches_a_few_words() {
    let mut t = Table::new(DESK);
    t.show("town");
    t.frames(500);
    let me = crate::mock::entity(t.world(), ME);
    let before = t.work();
    t.world().resource_mut::<Tick>().0 += 1;
    t.world().get_mut::<Treasury>(me).unwrap().0.add(Good::Wood, 1);
    t.frames(2);
    let after = t.work();
    assert_eq!((after.made, after.gone), (before.made, before.gone), "nothing is built anew");
    let changed = after.changed - before.changed;
    assert!((1..=12).contains(&changed), "{changed} elements changed");
}

#[test]
fn idle_hands_and_groups_are_asked_for_by_name() {
    let mut t = Table::new(DESK);
    t.show("field");
    let at = t.find(|a| matches!(a, UiAction::Pick(Pick::Group(1))));
    t.press(at, PointerButton::Primary);
    assert!(matches!(t.asked()[..], [Act::Pick(Pick::Group(1))]));
}

#[test]
fn enter_opens_a_line_and_enter_sends_it() {
    let mut t = Table::new(DESK);
    t.show("field");
    t.key(KeyCode::Enter);
    assert!(t.world().resource::<Nav>().chatting);
    assert!(t.world().resource::<InterfaceFocus>().typing, "letters are for the line, not for the army");
    t.world().resource_mut::<saladin_interface::state::Forms>().chat = "To the well".into();
    t.key(KeyCode::Enter);
    let asked = t.asked();
    assert!(
        matches!(&asked[..], [Act::Shell(Shell::Tell(saladin_protocol::net_msg::Msg::Say { text }))] if text == "To the well"),
        "{asked:?}"
    );
    assert!(!t.world().resource::<Nav>().chatting);
    assert!(!t.world().resource::<InterfaceFocus>().typing);

    t.world().insert_resource(Mode::Build(saladin_bridge::Plan::of(BuildingKind::Wall)));
    t.frames(1);
    t.key(KeyCode::Enter);
    assert!(!t.world().resource::<Nav>().chatting, "Enter ends the wall");
}

#[test]
fn a_company_that_is_no_more_stays_on_the_roll() {
    use saladin_interface::facts::past::Past;
    let mut t = Table::new(DESK);
    t.show("field");
    t.world().resource_mut::<Tick>().0 += 400;
    t.frames(2);
    let id = t.world().resource::<Troupe>().0.companies[2];
    assert_eq!(t.world().resource::<Past>().companies[&id].gone, None);
    let e = crate::mock::entity(t.world(), id);
    t.world().despawn(e);
    t.world().resource_mut::<Tick>().0 += 400;
    t.frames(2);
    assert!(t.world().resource::<Past>().companies[&id].gone.is_some());
}
