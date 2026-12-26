use crate::Table;
use crate::mock::{ME, Troupe};
use bevy::input_focus::InputFocus;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use saladin_bridge::act::Pick;
use saladin_bridge::{Act, InterfaceFocus, LocalPlayer, Mode, Notice, Plan, Screen, Selection, Shell, Verb};
use saladin_interface::action::{Drawer, Overlay, Page, Trade, UiAction};
use saladin_interface::keys::Binding;
use saladin_interface::mount::Acts;
use saladin_interface::state::{Nav, Playback, Preferences};
use saladin_interface::tips::Tips;
use saladin_protocol::{PlayerCommand, Policy, Tick, Treasury};
use saladin_sim::{BuildingKind, CompanyKind, Good, Ration};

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
        if ["title", "skirmish"].contains(&scene) {
            land_drawn(&mut t);
        }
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

/// The part of the client that these tests need: it takes up a mode it is
/// asked for, and Escape puts a plan down while no panel has the keyboard.
fn seat_a_client(t: &mut Table) {
    fn client(
        mut acts: MessageReader<Act>,
        input: Res<ButtonInput<KeyCode>>,
        focus: Res<InterfaceFocus>,
        mut before: Local<bool>,
        mut mode: ResMut<Mode>,
    ) {
        for act in acts.read() {
            if let Act::Mode(m) = act {
                *mode = m.clone();
            }
        }
        if input.just_pressed(KeyCode::Escape) && !focus.typing && !*before {
            *mode = Mode::Select;
        }
        *before = focus.typing;
    }
    use saladin_bridge::FrameSet::{Control, Interface};
    t.0.add_systems(Update, client.in_set(Control)).configure_sets(Update, Control.after(Interface));
}

fn typing(t: &mut Table) -> bool {
    t.world().resource::<InterfaceFocus>().typing
}

fn mode(t: &mut Table) -> Mode {
    t.world().resource::<Mode>().clone()
}

#[test]
fn a_plan_picked_with_the_mouse_gives_the_keyboard_back() {
    let mut t = Table::new(DESK);
    seat_a_client(&mut t);
    t.show("field");
    t.world().insert_resource(Selection::default());
    t.frames(4);
    let tab = t.find(|a| matches!(a, UiAction::BuildTab(Trade::Castle)));
    t.press(tab, PointerButton::Primary);
    assert!(typing(&mut t), "the letters choose a building now");
    let card = t.find(|a| matches!(a, UiAction::Mode(Mode::Build(p)) if p.kind == BuildingKind::Palisade));
    t.press(card, PointerButton::Primary);
    assert!(matches!(mode(&mut t), Mode::Build(p) if p.kind == BuildingKind::Palisade));
    assert!(!typing(&mut t), "Enter and Escape are for the line");
    t.press(Vec2::new(900., 500.), PointerButton::Primary);
    t.press(Vec2::new(980., 500.), PointerButton::Primary);
    t.key(KeyCode::Escape);
    assert_eq!(mode(&mut t), Mode::Select);
    assert!(!typing(&mut t));
}

#[test]
fn escape_and_the_build_key_both_leave_the_build_menu() {
    let mut t = Table::new(DESK);
    seat_a_client(&mut t);
    t.show("company");
    for shut in [KeyCode::Escape, KeyCode::KeyB] {
        t.key(KeyCode::KeyB);
        assert!(typing(&mut t));
        t.key(shut);
        assert!(!typing(&mut t), "{shut:?}");
        assert_eq!(t.world().resource::<Nav>().overlay, None);
    }
    t.world().insert_resource(Mode::Build(Plan::of(BuildingKind::Wall)));
    t.frames(2);
    t.key(KeyCode::KeyB);
    t.frames(4);
    assert_eq!(mode(&mut t), Mode::Select, "the menu takes the place of the plan");
    assert!(typing(&mut t));
}

type Deed = (&'static str, fn(&mut Table));

/// Everything that can hold the keyboard, and everything that can take its
/// panel away without asking it.
#[test]
fn no_panel_keeps_the_keyboard_after_it_has_gone() {
    let hold: [Deed; 4] = [
        ("the build menu", |t| t.key(KeyCode::KeyB)),
        ("the chat", |t| t.key(KeyCode::Enter)),
        ("the focus", |t| {
            t.world().resource_mut::<Nav>().drawer = Some(Drawer::Town);
            t.frames(4);
            t.key(KeyCode::Slash);
            let world = t.world();
            let close = world
                .query::<(Entity, &Acts)>()
                .iter(world)
                .find(|(_, a)| matches!(a.left, Some(UiAction::ShutDrawer)))
                .expect("a way to shut the drawer")
                .0;
            world.insert_resource(InputFocus::from_entity(close));
            world.resource_mut::<bevy::input_focus::InputFocusVisible>().0 = true;
        }),
        ("a key being changed", |t| {
            let mut nav = t.world().resource_mut::<Nav>();
            nav.overlay = Some(Overlay::Settings);
            nav.settings = saladin_interface::action::SettingsTab::Keys;
            t.frames(4);
            let line = t.find(|a| matches!(a, UiAction::Listen(Binding::Town)));
            t.press(line, PointerButton::Primary);
        }),
    ];
    let take: [Deed; 6] = [
        ("a menu raised and lowered", |t| {
            for a in [UiAction::Raise(Overlay::Menu), UiAction::Lower] {
                t.world().write_message(a);
                t.frames(6);
            }
        }),
        ("the campaign map", |t| {
            t.world().write_message(UiAction::Atlas);
            t.world().write_message(UiAction::ShutDrawer);
        }),
        ("a plan in hand", |t| {
            t.world().insert_resource(Mode::Build(Plan::of(BuildingKind::House)));
            t.world().write_message(UiAction::ShutDrawer);
            t.world().write_message(UiAction::Atlas);
        }),
        ("the end of the host", |t| {
            let e = crate::mock::entity(t.world(), ME);
            t.world().get_mut::<saladin_protocol::Realm>(e).unwrap().fallen_at = Some(1);
            t.world().resource_mut::<Tick>().0 += 1;
            t.world().write_message(UiAction::ShutDrawer);
            t.world().write_message(UiAction::Atlas);
        }),
        ("the end of the war", |t| {
            t.world().insert_resource(saladin_bridge::Outcome::Won);
            t.frames(6);
            t.world().write_message(UiAction::Lower);
        }),
        ("another match", |t| {
            for s in [Screen::Menu, Screen::Loading, Screen::Playing] {
                t.world().resource_mut::<NextState<Screen>>().set(s);
                t.frames(4);
            }
        }),
    ];
    let mut t = Table::new(DESK);
    for (held, hold) in hold {
        for (taken, take) in take {
            t.show("field");
            hold(&mut t);
            t.frames(2);
            assert!(typing(&mut t), "{held} takes the keyboard");
            take(&mut t);
            t.frames(8);
            t.world().resource_mut::<Nav>().overlay = None;
            t.frames(8);
            if (held, taken) == ("the build menu", "the campaign map") {
                // They lie side by side, so the letters still choose.
                assert!(typing(&mut t));
                t.key(KeyCode::Escape);
                assert!(t.world().resource::<Nav>().atlas, "one thing at a time");
            }
            assert!(!typing(&mut t), "{held}, after {taken}");
        }
    }
}

/// On the pages outside a match the keyboard is always the interface's, but
/// nothing left over from one page may swallow the keys of the next.
#[test]
fn escape_leads_back_from_every_page() {
    let mut t = Table::new(DESK);
    t.show("settings_keys");
    let line = t.find(|a| matches!(a, UiAction::Listen(Binding::Town)));
    t.press(line, PointerButton::Primary);
    t.world().write_message(UiAction::SettingsTab(saladin_interface::action::SettingsTab::Sound));
    t.frames(6);
    assert_eq!(t.world().resource::<Nav>().listening, None);
    t.key(KeyCode::Escape);
    for page in ["skirmish", "friends", "settings_picture"] {
        t.show(page);
        t.key(KeyCode::Tab);
        t.key(KeyCode::Escape);
        assert_ne!(t.world().resource::<Nav>().page, Page::Settings, "{page}");
        assert_eq!(t.world().resource::<Nav>().page, Page::Title, "{page}");
    }
}

fn said(t: &mut Table, words: &str) -> bool {
    let world = t.world();
    world.query::<&Text>().iter(world).any(|text| text.0.contains(words))
}

#[test]
fn a_lesson_ends_with_its_match() {
    let mut t = Table::new(DESK);
    t.show("lesson");
    assert!(said(&mut t, "End lessons"));
    t.world().resource_mut::<NextState<Screen>>().set(Screen::Menu);
    t.frames(6);
    assert!(!said(&mut t, "End lessons"));
}

#[test]
fn the_ledger_shows_the_goods_of_whoever_is_followed() {
    let mut t = Table::new(DESK);
    t.show("field");
    t.world().insert_resource(LocalPlayer::default());
    t.world().insert_resource(Playback { recorded: true, length: 44_000, speed: 1., paused: true, follow: None });
    for id in [crate::mock::ALLY, crate::mock::FOE] {
        let e = crate::mock::entity(t.world(), id);
        let wood = 7_000 + id as i32;
        let mut stock = t.world().get_mut::<Treasury>(e).unwrap();
        let more = wood - stock.0.get(Good::Wood);
        stock.0.add(Good::Wood, more);
        t.world().resource_mut::<Playback>().follow = Some(id);
        t.frames(3);
        assert_eq!(t.world().resource::<saladin_interface::facts::Me>().id, id);
        assert!(said(&mut t, &wood.to_string()), "the wood of {id}, though no tick has passed");
    }
}

#[test]
fn the_fallen_have_no_town_to_count() {
    let mut t = Table::new(DESK);
    t.show("field");
    assert!(said(&mut t, "idle") || said(&mut t, "all at work"));
    let e = crate::mock::entity(t.world(), ME);
    t.world().get_mut::<saladin_protocol::Realm>(e).unwrap().fallen_at = Some(1);
    t.world().resource_mut::<Tick>().0 += 20;
    t.frames(6);
    assert!(!said(&mut t, "idle") && !said(&mut t, "all at work"));
}

#[test]
fn a_save_is_told_where_it_was_asked_for() {
    let mut t = Table::new(DESK);
    t.show("pause");
    let at = t.find(|a| matches!(a, UiAction::Save));
    t.press(at, PointerButton::Primary);
    assert!(matches!(t.asked()[..], [Act::Shell(Shell::Match(_))]));
    assert!(!said(&mut t, "Saved at"));
    t.world().write_message(Notice::Saved);
    t.frames(2);
    assert!(said(&mut t, "Saved at"));
}

#[test]
fn a_fault_outside_a_match_is_told_and_then_put_away() {
    let mut t = Table::new(DESK);
    t.show("friends");
    t.world().write_message(Notice::Said("Cannot reach 192.0.2.7".into()));
    t.frames(2);
    assert!(said(&mut t, "Cannot reach 192.0.2.7."));
    t.frames(160);
    assert!(!said(&mut t, "Cannot reach 192.0.2.7."));
}

/// The land of the match being set up is painted away from the frame, and that
/// takes as long as it takes.
fn land_drawn(t: &mut Table) {
    use saladin_interface::ground::Survey;
    for _ in 0..6_000 {
        t.frames(1);
        let asked = t.world().resource::<saladin_interface::state::Drafted>().0.map;
        if t.world().resource::<Survey>().spec == Some(asked) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the land was never drawn");
}

#[test]
fn only_another_land_sends_the_scouts_out() {
    use saladin_interface::action::Draft;
    use saladin_interface::ground::Survey;
    let mut t = Table::new(DESK);
    t.show("skirmish");
    let scouts = |t: &mut Table| said(t, "The scouts are drawing this ground");
    land_drawn(&mut t);
    t.frames(1);
    assert!(!scouts(&mut t), "gone as soon as the land lies there");
    let first = t.world().resource::<Survey>().spec.unwrap();
    t.world().write_message(UiAction::Draft(Draft::AddLord));
    t.frames(2);
    assert!(!scouts(&mut t), "one more seat is the same land");
    t.world().write_message(UiAction::Draft(Draft::DropLord(1)));
    t.world().write_message(UiAction::Draft(Draft::Seed(first.seed + 1)));
    t.frames(2);
    assert!(scouts(&mut t));
    land_drawn(&mut t);
    t.world().write_message(UiAction::Draft(Draft::Seed(first.seed)));
    t.frames(2);
    assert!(!scouts(&mut t), "a land seen before is still there");
    assert_eq!(t.world().resource::<Survey>().spec, Some(first));
}

fn company_card(t: &mut Table) -> (u64, Vec2) {
    let id = t.world().resource::<Troupe>().0.companies[2];
    (id, t.find(move |a| matches!(a, UiAction::Select { what, .. } if what.companies == [id])))
}

#[test]
fn the_right_button_does_only_what_is_meant_for_it() {
    let mut t = Table::new(DESK);
    t.show("field");
    let (id, card) = company_card(&mut t);
    t.press(card, PointerButton::Secondary);
    let asked = t.asked();
    assert!(matches!(&asked[..], [Act::Select { what, add: true }] if what.companies == [id]), "{asked:?}");
    t.press(card, PointerButton::Middle);
    assert!(t.asked().is_empty());
    t.press(card, PointerButton::Primary);
    assert!(matches!(t.asked()[..], [Act::Select { add: false, .. }]), "the left one is as it was");

    t.show("barracks");
    let muster = t.find(|a| matches!(a, UiAction::Mode(Mode::Rally(_))));
    t.press(muster, PointerButton::Secondary);
    assert!(matches!(t.asked()[..], [Act::Command(PlayerCommand::Rally { at: None, .. })]));
    // Room for another company, and the goods for it.
    for id in t.world().resource::<Troupe>().0.companies.clone().split_off(3) {
        let e = crate::mock::entity(t.world(), id);
        t.world().despawn(e);
    }
    let me = crate::mock::entity(t.world(), ME);
    for good in [Good::Food, Good::Wood, Good::Iron, Good::Arms, Good::Gold] {
        t.world().get_mut::<Treasury>(me).unwrap().0.add(good, 500);
    }
    t.world().resource_mut::<Tick>().0 += 1;
    t.frames(4);
    let raise = t.find(|a| matches!(a, UiAction::Command(PlayerCommand::Raise { kind: CompanyKind::SpearGuard, .. })));
    t.press(raise, PointerButton::Secondary);
    let asked = t.asked();
    assert!(matches!(asked[..], [Act::Command(PlayerCommand::Raise { count: 5, .. })]), "{asked:?}");
}

#[test]
fn the_right_button_leaves_everything_else_alone() {
    let mut t = Table::new(DESK);
    t.show("company");
    let hold = t.find(|a| matches!(a, UiAction::Verb(Verb::Hold)));
    t.press(hold, PointerButton::Secondary);
    assert!(t.asked().is_empty());
    let menu = t.find(|a| matches!(a, UiAction::Raise(Overlay::Menu)));
    t.press(menu, PointerButton::Secondary);
    assert_eq!(t.world().resource::<Nav>().overlay, None);

    t.show("settings_sound");
    let world = t.world();
    let slider = world
        .query_filtered::<&UiGlobalTransform, With<bevy::ui_widgets::Slider>>()
        .iter(world)
        .next()
        .expect("a slider")
        .translation;
    let at = slider + Vec2::new(-60., 0.);
    let state = |t: &mut Table| (t.asked().len(), t.world().resource::<Preferences>().clone());
    let before = state(&mut t).1;
    t.press(at, PointerButton::Secondary);
    assert!(state(&mut t) == (0, before.clone()));
    t.press(at, PointerButton::Primary);
    assert!(state(&mut t) != (0, before), "the left one moves it");
}

#[test]
fn enter_and_space_do_what_the_left_button_does() {
    let mut t = Table::new(DESK);
    t.show("field");
    let (id, _) = company_card(&mut t);
    for key in [KeyCode::Enter, KeyCode::Space] {
        let world = t.world();
        let card = world
            .query::<(Entity, &Acts)>()
            .iter(world)
            .find(|(_, a)| matches!(&a.left, Some(UiAction::Select { what, .. }) if what.companies == [id]))
            .expect("the card")
            .0;
        world.insert_resource(InputFocus::from_entity(card));
        world.resource_mut::<bevy::input_focus::InputFocusVisible>().0 = true;
        t.key(key);
        let asked = t.asked();
        assert!(matches!(&asked[..], [Act::Select { what, add: false }] if what.companies == [id]), "{key:?}: {asked:?}");
    }
}

struct Bench;

/// Lays an element of a test's own over whatever is on screen.
fn lay_over(t: &mut Table, view: saladin_interface::el::El) {
    let world = t.world();
    let mount = world.register_system(saladin_interface::mount::mount::<Bench>);
    world.run_system_with(mount, Some(view)).expect("it can be drawn");
    t.frames(3);
}

fn write(t: &mut Table, words: &str) {
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, KeyboardInput};
    for letter in words.chars() {
        let (key_code, logical_key) =
            if letter == '\n' { (KeyCode::Enter, Key::Enter) } else { (KeyCode::KeyB, Key::Character(letter.to_string().into())) };
        for state in [ButtonState::Pressed, ButtonState::Released] {
            let text = (letter != '\n').then(|| letter.to_string().into());
            t.world().write_message(KeyboardInput { key_code, logical_key: logical_key.clone(), state, text, repeat: false, window: Entity::PLACEHOLDER });
        }
        t.frames(1);
    }
    t.frames(2);
}

#[test]
fn a_page_takes_several_lines_and_a_field_only_one() {
    use saladin_interface::action::Field;
    use saladin_interface::state::Forms;
    let mut t = Table::new(DESK);
    t.show("field");
    let l = saladin_interface::theme::Livery::default();
    for (view, field, meant) in [
        (saladin_interface::kit::page(&l, Field::Note, "", 400, "", 4), Field::Note, "one\ntwo"),
        (saladin_interface::kit::field(&l, Field::Relay, "", 400, "", 300.), Field::Relay, "onetwo"),
    ] {
        t.world().resource_mut::<Forms>().slot(field).clear();
        lay_over(&mut t, view.w(300.).pin(Some(700.), Some(400.), None, None).z(90));
        let world = t.world();
        let mut q = world.query::<(Entity, &saladin_interface::mount::Writes, &ComputedNode)>();
        let (e, height) = q.iter(world).find(|(_, w, _)| w.0 == field).map(|(e, _, n)| (e, n.size().y)).expect("a place to write");
        assert_eq!(height > 60., field == Field::Note, "{field:?} is {height} high");
        world.insert_resource(InputFocus::from_entity(e));
        t.frames(2);
        // Enter never breaks the only line.
        write(&mut t, "one\ntwo");
        assert_eq!(t.world().resource_mut::<Forms>().slot(field), meant);
    }
}

#[test]
fn a_lent_interface_hears_neither_keys_nor_presses() {
    use saladin_interface::state::Lent;
    let mut t = Table::new(DESK);
    t.show("field");
    let (_, card) = company_card(&mut t);
    t.world().resource_mut::<Lent>().0 = true;
    lay_over(&mut t, saladin_interface::el::el().cover().solid().mark(saladin_interface::interact::mark::GLASS).z(90));
    t.press(card, PointerButton::Primary);
    assert!(t.asked().is_empty());
    let focus = *t.world().resource::<InterfaceFocus>();
    assert!(!focus.pointer && !focus.typing, "what is seen through the glass is the field: {focus:?}");
    let before = t.world().resource::<Nav>().clone();
    for key in [KeyCode::KeyB, KeyCode::F2, KeyCode::KeyM, KeyCode::Escape] {
        t.key(key);
    }
    assert!(*t.world().resource::<Nav>() == before);
    t.world().resource_mut::<Lent>().0 = false;
    t.key(KeyCode::KeyB);
    assert!(t.world().resource::<Nav>().building);
}

#[test]
fn a_tip_that_was_up_stays_while_the_interface_is_lent() {
    use saladin_interface::state::Lent;
    let mut t = Table::new(DESK);
    t.show("field");
    let (_, card) = company_card(&mut t);
    t.hover(card);
    t.frames(12);
    let tip = t.world().resource::<Tips>().says().expect("a tip").0.clone();
    t.world().resource_mut::<Lent>().0 = true;
    t.hover(Vec2::new(960., 500.));
    t.frames(12);
    assert_eq!(t.world().resource::<Tips>().says().map(|(t, _)| t.clone()), Some(tip));
    t.world().resource_mut::<Lent>().0 = false;
    t.frames(2);
    assert!(t.world().resource::<Tips>().says().is_none());
}
