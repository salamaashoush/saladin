//! From hands to actions: presses, keys and typing come in, and what is not
//! the interface's own business leaves as an `Act`.

use crate::action::{Dial, Draft, Drawer, Field, Overlay, Page, Setting, UiAction};
use crate::facts::Me;
use crate::facts::tell::Tidings;
use crate::facts::war::WarFacts;
use crate::keys::{self, Binding};
use crate::mount::{Acts, Dials, Mark, Writes};
use crate::state::{Cue, Drafted, Forms, Lent, Nav, Playback, Preferences, lord};
use crate::teach::Lessons;
use bevy::input_focus::tab_navigation::{NavAction, TabGroup, TabIndex, TabNavigation, TabNavigationError};
use bevy::input_focus::{FocusCause, InputFocus, InputFocusVisible};
use bevy::picking::hover::HoverMap;
use bevy::picking::PickingSystems;
use bevy::picking::pointer::{PointerAction, PointerButton, PointerId, PointerInput};
use bevy::prelude::*;
use bevy::text::{EditableText, TextEditChange};
use bevy::ui::{InteractionDisabled, Pressed};
use bevy::ui_widgets::{Activate, ValueChange};
use saladin_bridge::{
    Act, InterfaceFocus, MatchCommand, Mode, Room, Screen, Selection, Settings, Shell,
};
use saladin_protocol::net_msg::{JoinIntent, Msg, ROOM_CODE_LEN, normalize_room_code};
use saladin_sim::{MAX_PLAYERS, Persona, Rules};

type Pressable = (&'static Acts, Has<InteractionDisabled>, Has<Pressed>);

#[derive(bevy::ecs::system::SystemParam)]
struct Told<'w> {
    out: MessageWriter<'w, UiAction>,
    cues: MessageWriter<'w, Cue>,
}

impl Told<'_> {
    fn left(&mut self, acts: &Acts) {
        if let Some(a) = &acts.left {
            self.cues.write(if matches!(a, UiAction::Commands(_) | UiAction::Command(_)) { Cue::Seal } else { Cue::Press });
            self.out.write(a.clone());
        }
    }
}

/// Enter and Space on whatever has the focus. The widget sends the same for a
/// click, but with every button of the mouse and without saying which, so a
/// click is left to `clicked`: only then is the button held down.
fn pressed(press: On<Activate>, hands: Query<Pressable>, mut told: Told) {
    if let Ok((acts, false, false)) = hands.get(press.entity) {
        told.left(acts);
    }
}

fn clicked(click: On<PointerClick>, hands: Query<Pressable>, mut told: Told) {
    let Ok((acts, false, held)) = hands.get(click.entity) else { return };
    match click.button {
        PointerButton::Primary if held => told.left(acts),
        PointerButton::Secondary => {
            if let Some(a) = &acts.right {
                told.cues.write(Cue::Press);
                told.out.write(a.clone());
            }
        }
        _ => {}
    }
}

/// Another button than the left one is down, or was until this frame. Sliders
/// do not ask which one moves them.
#[derive(Resource, Default)]
struct WrongHand {
    held: bool,
    now: bool,
}

fn which_hand(mut inputs: MessageReader<PointerInput>, mut wrong: ResMut<WrongHand>) {
    let mut now = wrong.held;
    for input in inputs.read() {
        match input.action {
            PointerAction::Press(b) if b != PointerButton::Primary => (wrong.held, now) = (true, true),
            PointerAction::Release(b) if b != PointerButton::Primary => wrong.held = false,
            _ => {}
        }
    }
    wrong.now = now;
}

/// A shut button says no when it is pressed, instead of nothing at all.
fn refused(press: On<PointerPress>, hands: Query<(), (With<Acts>, With<InteractionDisabled>)>, mut cues: MessageWriter<Cue>) {
    if press.button == PointerButton::Primary && hands.contains(press.entity) {
        cues.write(Cue::Refuse);
    }
}

fn touched(over: On<PointerEnter>, hands: Query<&Acts, Without<InteractionDisabled>>, mut cues: MessageWriter<Cue>) {
    if hands.get(over.entity).is_ok_and(|a| a.left.is_some()) {
        cues.write(Cue::Hover);
    }
}

fn dialled(change: On<ValueChange<f32>>, dials: Query<&Dials>, wrong: Res<WrongHand>, mut out: MessageWriter<UiAction>) {
    if !wrong.now
        && let Ok(d) = dials.get(change.source) {
        out.write(UiAction::Set(Setting::Dial(d.0, change.value)));
    }
}

fn typed(change: On<TextEditChange>, fields: Query<(&Writes, &EditableText)>, mut forms: ResMut<Forms>) {
    let Ok((w, text)) = fields.get(change.event_target()) else { return };
    let value = text.value().to_string();
    let slot = forms.bypass_change_detection().slot(w.0);
    if *slot != value {
        *slot = value;
        forms.set_changed();
    }
}

impl Forms {
    pub fn slot(&mut self, field: Field) -> &mut String {
        match field {
            Field::Name => &mut self.name,
            Field::Relay => &mut self.relay,
            Field::Address => &mut self.address,
            Field::Code => &mut self.code,
            Field::Seed => &mut self.seed,
            Field::Chat => &mut self.chat,
            Field::Note => &mut self.note,
        }
    }
}

type Reached = (With<TabIndex>, Without<InteractionDisabled>);

#[derive(bevy::ecs::system::SystemParam)]
struct Hands<'w, 's> {
    input: Res<'w, ButtonInput<KeyCode>>,
    focus: ResMut<'w, InputFocus>,
    visible: ResMut<'w, InputFocusVisible>,
    tabs: TabNavigation<'w, 's>,
    fields: Query<'w, 's, &'static Writes>,
    focusable: Query<'w, 's, (Entity, &'static UiGlobalTransform, &'static ComputedNode), Reached>,
    groups: Query<'w, 's, (Entity, &'static TabGroup)>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl Hands<'_, '_> {
    fn typing(&self) -> Option<Field> {
        self.focus.get().and_then(|e| self.fields.get(e).ok()).map(|w| w.0)
    }

    fn within(&self, e: Entity) -> Option<Entity> {
        std::iter::once(e).chain(self.parents.iter_ancestors(e)).find(|&a| self.groups.get(a).is_ok_and(|(_, g)| g.modal))
    }

    fn step(&mut self, action: NavAction) {
        // A page that covers everything takes the focus from what is under it.
        let cover = self.groups.iter().find(|(_, g)| g.modal).map(|(e, _)| e);
        let inside = self.focus.get().and_then(|e| self.within(e)).is_some();
        let found = match cover {
            Some(cover) if !inside => self.tabs.initialize(cover, action),
            _ => self.tabs.navigate(&self.focus, action),
        };
        let next = match found {
            Ok(next) => next,
            // What held the focus has left the screen.
            Err(TabNavigationError::NoTabGroupForCurrentFocus { new_focus, .. }) => new_focus,
            Err(_) => return,
        };
        self.focus.set(next, FocusCause::Navigated);
        self.visible.0 = true;
    }

    /// The nearest thing in this direction, by where things lie on screen.
    fn toward(&mut self, dir: Vec2) {
        let Some((from, at, _)) = self.focus.get().and_then(|e| self.focusable.get(e).ok()) else {
            self.step(NavAction::First);
            return;
        };
        let (at, home) = (at.translation, self.within(from));
        let next = self
            .focusable
            .iter()
            .filter(|(e, _, n)| *e != from && n.size().min_element() > 0. && self.within(*e) == home)
            .filter_map(|(e, t, _)| {
                let d = t.translation - at;
                let along = d.dot(dir);
                (along > 1.).then(|| (e, along + 2.5 * d.perp_dot(dir).abs()))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((e, _)) = next {
            self.focus.set(e, FocusCause::Navigated);
            self.visible.0 = true;
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Where<'w> {
    screen: Res<'w, State<Screen>>,
    mode: Res<'w, Mode>,
    picked: Res<'w, Selection>,
    war: Res<'w, WarFacts>,
    me: Res<'w, Me>,
}

/// Keys the interface answers to. The rest are the client's.
fn read_keys(
    mut hands: Hands,
    at: Where,
    mut nav: ResMut<Nav>,
    mut prefs: ResMut<Preferences>,
    mut out: MessageWriter<UiAction>,
) {
    if let Some(b) = nav.listening {
        if let Some(&key) = hands.input.get_just_pressed().next() {
            if keys::may_bind(key) {
                prefs.keys.set(b, key);
            }
            nav.listening = None;
        }
        return;
    }
    if hands.input.get_just_pressed().next().is_none() {
        return;
    }
    let playing = *at.screen.get() == Screen::Playing;
    let typing = hands.typing();
    let covered = nav.overlay.is_some() || !playing;
    let walking = covered || hands.visible.0 && hands.focus.get().is_some();
    if hands.input.just_pressed(KeyCode::Escape) {
        if nav.chatting || typing.is_some() {
            nav.chatting = false;
            hands.focus.clear();
        } else if playing && hands.visible.0 && nav.overlay.is_none() {
            hands.visible.0 = false;
            hands.focus.clear();
        } else if playing && nav.overlay.is_none() && nav.building {
            nav.building = false;
        } else if nav.overlay.is_some() {
            out.write(UiAction::Lower);
        } else if !playing {
            out.write(UiAction::Back);
        } else if *at.mode == Mode::Select && at.picked.is_empty() {
            out.write(if nav.atlas {
                UiAction::Atlas
            } else if nav.letter.is_some() {
                UiAction::Letter(None)
            } else if nav.drawer.is_some() {
                UiAction::ShutDrawer
            } else {
                UiAction::Raise(Overlay::Menu)
            });
        }
        return;
    }
    if let Some(field) = typing {
        if hands.input.just_pressed(KeyCode::Tab) {
            let back = hands.input.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
            hands.step(if back { NavAction::Previous } else { NavAction::Next });
        } else if hands.input.just_pressed(KeyCode::Enter) {
            match field {
                Field::Chat => {
                    out.write(UiAction::SendChat);
                }
                Field::Code => {
                    out.write(UiAction::JoinCode);
                }
                Field::Address => {
                    out.write(UiAction::JoinAddress);
                }
                Field::Note => {}
                _ => hands.step(NavAction::Next),
            }
        }
        return;
    }
    if walking {
        let back = hands.input.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        if hands.input.just_pressed(KeyCode::Tab) {
            hands.step(if back { NavAction::Previous } else { NavAction::Next });
        }
        for (key, dir) in [
            (KeyCode::ArrowUp, Vec2::NEG_Y),
            (KeyCode::ArrowDown, Vec2::Y),
            (KeyCode::ArrowLeft, Vec2::NEG_X),
            (KeyCode::ArrowRight, Vec2::X),
        ] {
            if hands.input.just_pressed(key) {
                hands.toward(dir);
            }
        }
        return;
    }
    let mut open = |nav: &Nav, b: Binding, d: Drawer| {
        if hands.input.just_pressed(prefs.keys.key(b)) {
            out.write(if nav.drawer == Some(d) { UiAction::ShutDrawer } else { UiAction::Drawer(d) });
        }
    };
    open(&nav, Binding::Town, Drawer::Town);
    open(&nav, Binding::Chronicle, Drawer::Chronicle);
    open(&nav, Binding::Allies, Drawer::Allies);
    open(&nav, Binding::Council, Drawer::Council);
    open(&nav, Binding::Help, Drawer::Help);
    let hit = |b: Binding| hands.input.just_pressed(prefs.keys.key(b));
    if hit(Binding::Atlas) {
        out.write(UiAction::Atlas);
    } else if hit(Binding::Chat) && !matches!(*at.mode, Mode::Build(_)) {
        out.write(UiAction::Chat);
    } else if hit(Binding::Build) && !at.war.over && !at.me.watching && !at.me.fallen {
        nav.building = !nav.building;
        // The plan in hand would hide the menu.
        if nav.building && matches!(*at.mode, Mode::Build(_)) {
            out.write(UiAction::Mode(Mode::Select));
        }
    } else if hit(Binding::Reach) {
        hands.step(NavAction::First);
    } else if nav.building {
        // Letters choose a building while its menu has them.
        if let Some(i) = build_key(&hands.input)
            && let Some(kind) = crate::hud::deck::build_list(nav.build).get(i)
        {
            out.write(UiAction::Mode(Mode::Build(saladin_bridge::Plan::of(*kind))));
        }
        for (i, t) in crate::action::Trade::ALL.into_iter().enumerate() {
            if hands.input.just_pressed([KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5][i]) {
                nav.build = t;
            }
        }
    }
}

/// The letters under the left hand, in the order the buttons lie.
pub const BUILD_KEYS: [KeyCode; 10] = [
    KeyCode::KeyQ,
    KeyCode::KeyW,
    KeyCode::KeyE,
    KeyCode::KeyR,
    KeyCode::KeyT,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::KeyF,
    KeyCode::KeyG,
];

fn build_key(input: &ButtonInput<KeyCode>) -> Option<usize> {
    BUILD_KEYS.iter().position(|&k| input.just_pressed(k))
}

#[derive(bevy::ecs::system::SystemParam)]
struct Minds<'w> {
    nav: ResMut<'w, Nav>,
    prefs: ResMut<'w, Preferences>,
    forms: ResMut<'w, Forms>,
    draft: ResMut<'w, Drafted>,
    lessons: ResMut<'w, Lessons>,
    told: ResMut<'w, Tidings>,
    settings: Res<'w, Settings>,
    room: Res<'w, Room>,
    playback: Option<Res<'w, Playback>>,
    time: Res<'w, Time<Real>>,
}

fn carry_out(
    mut asked: MessageReader<UiAction>,
    mut m: Minds,
    mut focus: ResMut<InputFocus>,
    mut acts: MessageWriter<Act>,
    mut cues: MessageWriter<Cue>,
    mut playback: MessageWriter<crate::state::PlaybackRequest>,
    mut copy: MessageWriter<crate::state::CopyText>,
) {
    use UiAction as A;
    for a in asked.read() {
        let shell = match a.clone() {
            A::Command(c) => {
                acts.write(Act::Command(c));
                None
            }
            A::Commands(all) => {
                for c in all {
                    acts.write(Act::Command(c));
                }
                None
            }
            A::Verb(v) => {
                acts.write(Act::Verb(v));
                None
            }
            A::Mode(mode) => {
                // The next letters are for whatever was taken in hand.
                if mode != Mode::Select {
                    m.nav.building = false;
                }
                acts.write(Act::Mode(mode));
                None
            }
            A::Select { what, add } => {
                acts.write(Act::Select { what, add });
                None
            }
            A::Pick(p) => {
                acts.write(Act::Pick(p));
                None
            }
            A::Look(at) => {
                acts.write(Act::Look(at));
                None
            }
            A::LookAt(id) => {
                acts.write(Act::LookAt(id));
                None
            }
            A::Pause(on) => Some(Shell::Match(MatchCommand::Pause(on))),
            A::Save => Some(Shell::Match(MatchCommand::Save)),
            A::Load => Some(Shell::Match(MatchCommand::Load)),
            A::Page(p) => {
                if p == Page::Settings {
                    m.nav.from = m.nav.page;
                }
                m.nav.page = p;
                cues.write(Cue::Unroll);
                None
            }
            A::Back => {
                if m.room.state.connected || m.room.state.lobby.is_some() {
                    Some(Shell::Leave)
                } else {
                    m.nav.page = if m.nav.page == Page::Settings { m.nav.from } else { Page::Title };
                    cues.write(Cue::Fold);
                    None
                }
            }
            A::Raise(o) => {
                m.nav.overlay = Some(o);
                cues.write(Cue::Unroll);
                None
            }
            A::Lower => {
                m.nav.overlay = match m.nav.overlay {
                    Some(Overlay::Settings | Overlay::ConfirmLeave) => Some(Overlay::Menu),
                    _ => None,
                };
                cues.write(Cue::Fold);
                None
            }
            A::Drawer(d) => {
                m.nav.drawer = Some(d);
                cues.write(Cue::Unroll);
                None
            }
            A::Letter(which) => {
                m.nav.letter = which;
                cues.write(if which.is_some() { Cue::Unroll } else { Cue::Fold });
                None
            }
            A::ShutDrawer => {
                m.nav.drawer = None;
                cues.write(Cue::Fold);
                None
            }
            A::BuildTab(t) => {
                (m.nav.build, m.nav.building) = (t, true);
                None
            }
            A::ShowBuild(on) => {
                m.nav.building = on;
                None
            }
            A::ResultsTab(t) => {
                m.nav.results = t;
                None
            }
            A::Hear(cue) => {
                cues.write(cue);
                None
            }
            A::SettingsTab(t) => {
                m.nav.settings = t;
                None
            }
            A::Chart(c) => {
                m.nav.chart = c;
                None
            }
            A::Atlas => {
                m.nav.atlas = !m.nav.atlas;
                cues.write(if m.nav.atlas { Cue::Unroll } else { Cue::Fold });
                None
            }
            A::Dismiss(id) => {
                m.told.hanging.retain(|&h| h != id);
                None
            }
            A::SkipLesson => {
                m.lessons.skip();
                None
            }
            A::EndLessons => {
                m.prefs.lessons = false;
                None
            }
            A::Chat => {
                m.nav.chatting = !m.nav.chatting;
                None
            }
            A::SendChat => {
                let text = std::mem::take(&mut m.forms.chat);
                m.nav.chatting = false;
                focus.clear();
                (!text.trim().is_empty()).then(|| Shell::Tell(Msg::Say { text: text.trim().into() }))
            }
            A::Barter(b) => {
                m.nav.barter(b);
                None
            }
            A::Draft(d) => {
                let now = m.time.elapsed().as_nanos() as u64;
                m.draft.0.map.players = m.draft.0.map.players.max(2);
                draft(&mut m.draft, d, now);
                m.forms.seed = m.draft.0.map.seed.to_string();
                None
            }
            A::BeginSkirmish => {
                let mut setup = m.draft.0.clone();
                setup.seats[0].name = name_of(&m.settings, &m.forms);
                setup.sound().then_some(Shell::Skirmish(setup))
            }
            A::HostHere => Some(Shell::Host),
            A::HostRoom => Some(join(&m.settings, JoinIntent::CreateRoom)),
            A::JoinCode => {
                let code = normalize_room_code(&m.forms.code);
                (code.len() == ROOM_CODE_LEN).then(|| join(&m.settings, JoinIntent::JoinRoom { code }))
            }
            A::WatchCode => {
                let code = normalize_room_code(&m.forms.code);
                (code.len() == ROOM_CODE_LEN).then(|| join(&m.settings, JoinIntent::Spectate { code }))
            }
            A::JoinAddress => {
                let address = m.forms.address.trim().to_string();
                (!address.is_empty()).then_some(Shell::Join { address, intent: JoinIntent::Direct })
            }
            A::Rejoin => m
                .forms
                .absent
                .clone()
                .map(|(code, token)| join(&m.settings, JoinIntent::Rejoin { code, token })),
            A::Seat { faction, team } => Some(Shell::Tell(Msg::SetSeat { faction, team })),
            A::Ready(ready) => Some(Shell::Tell(Msg::SetReady { ready })),
            A::AddBot { difficulty, persona, faction, team } => {
                Some(Shell::Tell(Msg::AddBot { difficulty, persona, faction, team }))
            }
            A::RemoveBot(player) => Some(Shell::Tell(Msg::RemoveBot { player })),
            A::RoomMap { seed, theatre } => Some(Shell::Tell(Msg::SetMap { seed, theatre, rules: Rules::ALL })),
            A::RollRoom(theatre) => {
                let seed = roll(m.time.elapsed().as_nanos() as u64);
                Some(Shell::Tell(Msg::SetMap { seed, theatre, rules: Rules::ALL }))
            }
            A::StartRoom => Some(Shell::Tell(Msg::Start)),
            A::CopyCode(code) => {
                copy.write(crate::state::CopyText(code));
                cues.write(Cue::Tidings);
                None
            }
            A::Open(path) => {
                playback.write(crate::state::PlaybackRequest::Open(path));
                None
            }
            A::Playback(p) => {
                playback.write(crate::state::PlaybackRequest::Ask(p));
                None
            }
            A::Set(s) => {
                let mut settings = m.settings.clone();
                match s {
                    Setting::EdgeScroll(on) => settings.edge_scroll = on,
                    Setting::Quality(q) => settings.graphics = q,
                    Setting::Smoothing(on) => settings.temporal_antialiasing = on,
                    Setting::Dial(Dial::Master, v) => settings.master_volume = v,
                    Setting::Dial(Dial::Scale, v) => settings.ui_scale = (v * 20.).round() / 20.,
                    Setting::Dial(Dial::Seek, v) => {
                        if m.playback.is_some() {
                            playback.write(crate::state::PlaybackRequest::Ask(crate::action::PlaybackAsk::Seek(v as u64)));
                        }
                    }
                    Setting::Dial(d, v) => {
                        if let Some(slot) = m.prefs.dial(d) {
                            *slot = v;
                        }
                    }
                    Setting::Name => settings.player_name = m.forms.name.trim().into(),
                    Setting::Relay => settings.relay_addr = m.forms.relay.trim().into(),
                    Setting::Dyes(d) => m.prefs.dyes = d,
                    Setting::Motion(on) => m.prefs.motion = on,
                    Setting::Lessons(on) => {
                        m.prefs.lessons = on;
                        if on {
                            m.prefs.learned.clear();
                        }
                    }
                    Setting::HoldTips(on) => m.prefs.hold_tips = on,
                    Setting::AllGoods(on) => m.prefs.all_goods = on,
                }
                (settings != *m.settings).then_some(Shell::Settings(settings))
            }
            // Heard by the client, whose bench it is.
            A::Bench(_) => None,
            A::Listen(b) => {
                m.nav.listening = Some(b);
                None
            }
            A::ResetKeys => {
                m.prefs.keys.reset();
                None
            }
            A::Leave => {
                m.nav.overlay = None;
                m.nav.page = Page::Title;
                Some(Shell::Leave)
            }
            A::Quit => Some(Shell::Quit),
        };
        if let Some(s) = shell {
            acts.write(Act::Shell(s));
        }
    }
}

fn name_of(settings: &Settings, forms: &Forms) -> String {
    [&forms.name, &settings.player_name].into_iter().map(|s| s.trim()).find(|s| !s.is_empty()).unwrap_or("Commander").into()
}

fn join(settings: &Settings, intent: JoinIntent) -> Shell {
    Shell::Join { address: settings.relay_addr.clone(), intent }
}

/// A map number short enough to read out to a friend.
fn roll(salt: u64) -> u64 {
    (salt.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 20) % 99_999 + 1
}

fn draft(d: &mut Drafted, change: Draft, salt: u64) {
    let setup = &mut d.0;
    match change {
        Draft::Theatre(t) => setup.map.theatre = t,
        Draft::Seed(s) => setup.map.seed = s,
        Draft::Roll => setup.map.seed = roll(salt),
        Draft::Faction(i, f) => setup.seats[i].faction = f,
        Draft::Team(i, t) => setup.seats[i].team = t,
        Draft::Difficulty(i, to) => {
            if let saladin_protocol::Control::Bot { difficulty, .. } = &mut setup.seats[i].control {
                *difficulty = to;
            }
        }
        Draft::Persona(i, to) => {
            if let saladin_protocol::Control::Bot { persona, .. } = &mut setup.seats[i].control {
                *persona = to;
            }
        }
        Draft::AddLord if setup.seats.len() < MAX_PLAYERS => {
            let id = (1..).find(|id| setup.seats.iter().all(|s| s.player != *id)).expect("there is always another number");
            let n = setup.seats.len();
            let persona = Persona::ALL[n % Persona::ALL.len()];
            // Newcomers fill the emptier side.
            let team = u8::from(setup.seats.iter().filter(|s| s.team == 0).count() > setup.seats.iter().filter(|s| s.team == 1).count());
            let faction = if team == setup.seats[0].team { setup.seats[0].faction } else { setup.seats.get(1).map_or(setup.seats[0].faction, |s| s.faction) };
            setup.seats.push(lord(id, faction, team, persona, saladin_sim::Difficulty::Normal));
        }
        Draft::AddLord => {}
        Draft::DropLord(i) => {
            if i > 0 && setup.seats.len() > 2 {
                setup.seats.remove(i);
            }
        }
    }
    for s in setup.seats.iter_mut().skip(1) {
        if let saladin_protocol::Control::Bot { persona, .. } = s.control {
            s.name = crate::words::lord_name(s.faction, persona).into();
        }
    }
    setup.map.players = setup.seats.len().max(2) as u8;
}

/// Seeds are typed as numbers; anything else is made into one.
fn read_seed(forms: Res<Forms>, mut draft: ResMut<Drafted>) {
    let typed = forms.seed.trim();
    if typed.is_empty() {
        return;
    }
    let seed = typed.parse().unwrap_or_else(|_| {
        typed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)) % 99_999 + 1
    });
    if draft.0.map.seed != seed {
        draft.0.map.seed = seed;
    }
}

/// The interface has the pointer, or the keyboard.
fn publish_focus(
    (hover, focus, visible): (Res<HoverMap>, Res<InputFocus>, Res<InputFocusVisible>),
    nodes: Query<(), With<Node>>,
    fields: Query<(), With<Writes>>,
    marks: Query<&Mark>,
    (nav, lent): (Res<Nav>, Res<Lent>),
    screen: Res<State<Screen>>,
    mut out: ResMut<InterfaceFocus>,
) {
    if lent.0 {
        let glass = |e: &Entity| marks.get(*e).is_ok_and(|m| m.0 == mark::GLASS);
        let over = hover.get(&PointerId::Mouse).is_some_and(|m| m.keys().any(|e| nodes.contains(*e) && !glass(e)));
        out.set_if_neq(InterfaceFocus { pointer: over, typing: focus.get().is_some_and(|e| fields.contains(e)) });
        return;
    }
    let covered = nav.overlay.is_some() || *screen.get() != Screen::Playing;
    let over = hover.get(&PointerId::Mouse).is_some_and(|m| m.keys().any(|e| nodes.contains(*e)));
    let typing = nav.listening.is_some()
        || nav.building
        || covered
        || focus.get().is_some_and(|e| fields.contains(e) || visible.0 && nodes.contains(e));
    out.set_if_neq(InterfaceFocus { pointer: over || covered, typing });
}

/// Frames a panel may take to appear after it was given the keyboard.
const TO_APPEAR: u8 = 3;

/// The keyboard goes back when the panel that held it is no longer drawn,
/// whatever took it away.
fn give_back(
    mut nav: ResMut<Nav>,
    (mut focus, mut visible): (ResMut<InputFocus>, ResMut<InputFocusVisible>),
    marks: Query<&Mark>,
    nodes: Query<(), With<Node>>,
    screen: Res<State<Screen>>,
    mut missing: Local<[u8; 3]>,
) {
    let held = [
        nav.building.then_some(mark::BUILD),
        nav.chatting.then_some(mark::CHAT),
        nav.listening.map(|_| mark::KEY),
    ];
    for (n, held) in missing.iter_mut().zip(held) {
        *n = if held.is_some_and(|name| marks.iter().all(|m| m.0 != name)) { *n + 1 } else { 0 };
    }
    let gone = missing.map(|n| n >= TO_APPEAR);
    if gone != [false; 3] {
        nav.building &= !gone[0];
        nav.chatting &= !gone[1];
        if gone[2] {
            nav.listening = None;
        }
        *missing = default();
    }
    if focus.get().is_some_and(|e| !nodes.contains(e)) {
        focus.clear();
        if visible.0 && *screen.get() == Screen::Playing && nav.overlay.is_none() {
            visible.0 = false;
        }
    }
}

/// Names of the panels that can hold the keyboard.
pub mod mark {
    pub const BUILD: &str = "build";
    pub const CHAT: &str = "chat";
    pub const KEY: &str = "key";
    /// Lies over everything and takes every press, though what is seen through
    /// it is still the field.
    pub const GLASS: &str = "inspector glass";
}

/// A button pressed on the field must not go on listening for Space.
fn let_go(
    focus: Option<ResMut<InputFocus>>,
    mut visible: ResMut<InputFocusVisible>,
    fields: Query<(), With<Writes>>,
    mouse: Res<ButtonInput<MouseButton>>,
    nav: Res<Nav>,
    screen: Res<State<Screen>>,
) {
    if !mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) && !mouse.any_just_released([MouseButton::Left]) {
        return;
    }
    if visible.0 {
        visible.0 = false;
    }
    let Some(mut focus) = focus else { return };
    if *screen.get() == Screen::Playing && nav.overlay.is_none() && focus.get().is_some_and(|e| !fields.contains(e)) {
        focus.clear();
    }
}

/// A brass ring around whatever the keyboard holds.
fn ring(
    mut commands: Commands,
    focus: Res<InputFocus>,
    visible: Res<InputFocusVisible>,
    ringed: Query<Entity, With<Outline>>,
    nodes: Query<(), With<Node>>,
) {
    let want = focus.get().filter(|e| visible.0 && nodes.contains(*e));
    for e in &ringed {
        if Some(e) != want {
            commands.entity(e).remove::<Outline>();
        }
    }
    if let Some(e) = want {
        commands.entity(e).insert_if_new(Outline::new(px(2), px(3), crate::theme::BRASS_LIGHT));
    }
}

/// Bring what the keyboard holds into view.
fn follow_focus(
    focus: Res<InputFocus>,
    places: Query<(&ComputedNode, &UiGlobalTransform)>,
    parents: Query<&ChildOf>,
    mut scrolls: Query<(&mut ScrollPosition, &ComputedNode, &UiGlobalTransform)>,
) {
    let Some(e) = focus.get() else { return };
    let Ok((node, at)) = places.get(e) else { return };
    let Some(holder) = parents.iter_ancestors(e).find(|&a| scrolls.contains(a)) else { return };
    let Ok((mut scroll, frame, frame_at)) = scrolls.get_mut(holder) else { return };
    let half = (node.size().y / 2., frame.size().y / 2.);
    let off = at.translation.y - frame_at.translation.y;
    let past = (off + half.0 + 12. - half.1).max(0.) + (off - half.0 - 12. + half.1).min(0.);
    if past != 0. {
        scroll.0.y = (scroll.0.y + past * node.inverse_scale_factor()).max(0.);
    }
}

fn fill_forms(settings: Res<Settings>, draft: Res<Drafted>, mut forms: ResMut<Forms>) {
    forms.name = settings.player_name.clone();
    forms.relay = settings.relay_addr.clone();
    forms.seed = draft.0.map.seed.to_string();
}

/// The match is over: say so once, over whatever was open.
fn crown(outcome: Res<saladin_bridge::Outcome>, mut nav: ResMut<Nav>, mut cues: MessageWriter<Cue>) {
    match *outcome {
        saladin_bridge::Outcome::Undecided => return,
        saladin_bridge::Outcome::Lost => cues.write(Cue::Lost),
        _ => cues.write(Cue::Won),
    };
    nav.overlay = Some(Overlay::Results);
    nav.drawer = None;
    nav.atlas = false;
}

fn clear_nav(mut nav: ResMut<Nav>, mut focus: ResMut<InputFocus>) {
    let page = nav.page;
    *nav = Nav { page, ..default() };
    focus.clear();
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hear;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Nav>()
        .init_resource::<Lent>()
        .init_resource::<Preferences>()
        .init_resource::<Forms>()
        .init_resource::<Drafted>()
        .init_resource::<WrongHand>()
        .add_systems(PreUpdate, which_hand.before(PickingSystems::ProcessInput))
        .add_message::<UiAction>()
        .add_message::<crate::state::PlaybackRequest>()
        .add_message::<crate::state::CopyText>()
        .add_observer(pressed)
        .add_observer(clicked)
        .add_observer(refused)
        .add_observer(touched)
        .add_observer(dialled)
        .add_observer(typed)
        .add_systems(PostStartup, fill_forms)
        .add_systems(OnEnter(Screen::Playing), clear_nav)
        .add_systems(OnExit(Screen::Playing), clear_nav)
        .add_systems(
            Update,
            (
                let_go,
                read_keys.run_if(|lent: Res<Lent>| !lent.0),
                read_seed.run_if(resource_changed::<Forms>),
                crown.run_if(resource_changed::<saladin_bridge::Outcome>),
                carry_out,
                publish_focus,
                ring.run_if(resource_changed::<InputFocus>.or_else(resource_changed::<InputFocusVisible>)),
                follow_focus.run_if(resource_changed::<InputFocus>),
            )
                .chain()
                .in_set(Hear),
        )
        .add_systems(Update, give_back.after(crate::Draw).after(Hear));
}
