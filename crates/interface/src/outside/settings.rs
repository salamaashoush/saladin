use crate::action::{Dial, Field, Setting, SettingsTab, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Tip, col, el, icon, prose, row, spacer, text};
use crate::keys::Binding;
use crate::kit;
use crate::layout::Canvas;
use crate::state::{Cue, Nav, Preferences};
use crate::theme::{self, Dyes, Livery, Side, Type, space};
use bevy::prelude::*;
use saladin_bridge::{GraphicsQuality, Settings};
use saladin_sim::Faction;
use saladin_sim::rules::MAX_PLAYERS;

fn entry(name: &str, line: &str, value: El) -> El {
    row(space::BASE)
        .rigid()
        .node(|n| n.min_height = px(58))
        .kid(col(0.).grow().kid(text(name, Type::Strong).px(18.)).kid(prose(line, Type::Small)))
        .kid(value)
}

fn dial(l: &Livery, d: Dial, v: f32, range: (f32, f32), step: f32, said: String) -> El {
    row(space::BASE).kid(kit::slider(l, d, v, range, step, 280.)).kid(row(0.).w(56.).justify(JustifyContent::FlexEnd).kid(text(said, Type::Figure).px(17.)))
}

fn percent_of(v: f32) -> String {
    format!("{}%", (v * 100.).round() as i32)
}

fn game(l: &Livery, p: &Preferences, s: &Settings) -> Vec<El> {
    vec![
        entry("Your name", "As the others see it.", row(6.).kid(name_field(l, s)).kid(kit::quiet(l, "Keep", UiAction::Set(Setting::Name)))),
        entry("Relay", "The machine that carries rooms over the internet.", row(6.).kid(relay_field(l, s)).kid(kit::quiet(l, "Keep", UiAction::Set(Setting::Relay)))),
        entry("Look by the edge", "The view moves when the pointer touches the edge of the screen.", kit::switch(l, s.edge_scroll, UiAction::Set(Setting::EdgeScroll(!s.edge_scroll)))),
        entry("Lessons", "A few words of guidance in a match. Turning them on begins them again.", kit::switch(l, p.lessons, UiAction::Set(Setting::Lessons(!p.lessons)))),
        entry("All goods in the ledger", "Otherwise the lesser goods show when they run short or are asked for.", kit::switch(l, p.all_goods, UiAction::Set(Setting::AllGoods(!p.all_goods)))),
        entry("Tips that go deeper", "Stay on something and its tip tells the rest. Alt always does.", kit::switch(l, p.hold_tips, UiAction::Set(Setting::HoldTips(!p.hold_tips)))),
        entry("Wait before a tip", "", dial(l, Dial::TipDelay, p.tip_delay, (0., 1.5), 0.05, format!("{:.2} s", p.tip_delay))),
    ]
}

fn name_field(l: &Livery, s: &Settings) -> El {
    kit::field(l, Field::Name, &s.player_name, 24, "your name", 240.)
}

fn relay_field(l: &Livery, s: &Settings) -> El {
    kit::field(l, Field::Relay, &s.relay_addr, 64, "address:port", 240.)
}

fn picture(l: &Livery, p: &Preferences, s: &Settings) -> Vec<El> {
    let tiers = std::iter::once((None, "Automatic")).chain(GraphicsQuality::ALL.map(|q| (Some(q), q.label())));
    let all: Vec<(Option<GraphicsQuality>, &str)> = tiers.collect();
    vec![
        entry("Quality", "Shadows, water, grass and air. Automatic follows your graphics card.", kit::choices(l, s.graphics, &all, |q| UiAction::Set(Setting::Quality(q)))),
        entry("Smooth edges over time", "Softer lines, at the price of a faint trail behind quick things.", kit::switch(l, s.temporal_antialiasing, UiAction::Set(Setting::Smoothing(!s.temporal_antialiasing)))),
        entry("Movement in the panels", "Off, they appear and change without sliding or swelling.", kit::switch(l, p.motion, UiAction::Set(Setting::Motion(!p.motion)))),
    ]
}

fn sound(l: &Livery, p: &Preferences, s: &Settings) -> Vec<El> {
    let vol = |name: &str, line: &str, d: Dial, v: f32| entry(name, line, dial(l, d, v, (0., 1.), 0.05, percent_of(v)));
    vec![
        vol("Everything", "", Dial::Master, s.master_volume),
        vol("Music", "", Dial::Music, p.music),
        vol("Voices", "What companies answer to an order.", Dial::Voices, p.voices),
        vol("The world", "Blades, hooves, fire, bells and the panels.", Dial::Effects, p.effects),
    ]
}

fn reading(l: &Livery, p: &Preferences, s: &Settings, canvas: &Canvas) -> Vec<El> {
    let swatches = |d: Dyes| {
        row(3.).kids((0..MAX_PLAYERS as u8).map(|i| {
            let faction = if i.is_multiple_of(2) { Faction::Ayyubid } else { Faction::Crusader };
            let side = if i == 0 { Side::Mine } else if i < 4 { Side::Ally } else { Side::Enemy };
            kit::seat_shield(faction, d.of(i, side), i, 26.)
        }))
    };
    let dyes = col(5.).kids(Dyes::ALL.map(|d| {
        row(space::BASE)
            .h(42.)
            .pad(14., 0.)
            .surface(Surface::quiet(l).chosen(p.dyes == d))
            .act(UiAction::Set(Setting::Dyes(d)))
            .kid(text(d.label(), Type::Strong).w(140.))
            .kid(swatches(d))
    }));
    vec![
        entry(
            "Size of the panels",
            &format!("Drawn at {}% of the picture's own pixels.", (canvas.scale * 100.).round() as i32),
            dial(l, Dial::Scale, s.ui_scale, (0.8, 1.4), 0.05, percent_of(s.ui_scale)),
        ),
        entry("Colours of the banners", "Every seat also carries its own mark, and each people its own shape of shield.", dyes),
    ]
}

fn keys(l: &Livery, nav: &Nav, p: &Preferences) -> El {
    let cell = |b: Binding| {
        let waiting = nav.listening == Some(b);
        row(space::SMALL)
            .key(crate::keys::Binding::all().position(|o| o == b).unwrap_or(0) as u64)
            .w(326.)
            .h(34.)
            .rigid()
            .pad(10., 0.)
            .round(3.)
            .hover_fill(theme::PEARL.with_alpha(0.08))
            .act(UiAction::Listen(b))
            .kid(text(b.label(), Type::Body))
            .kid(spacer())
            .kid(if waiting {
                row(0.).key(1).mark(crate::interact::mark::KEY).centred().h(24.).pad(10., 0.).round(3.).fill(l.accent).kid(text("press a key", Type::Strong).px(15.))
            } else {
                kit::cap(&p.keys.name(b)).h(24.).min_w(28.)
            })
    };
    let group = |name: &str, of: Vec<Binding>| col(1.).rigid().w(326.).kid(kit::section(name).margin(0., 0., 0., 4.)).kids(of.into_iter().map(cell));
    let (battle, rest): (Vec<Binding>, Vec<Binding>) = Binding::all().partition(|b| b.is_battle());
    let (field, panels): (Vec<Binding>, Vec<Binding>) = rest.into_iter().partition(|b| {
        matches!(b, Binding::Verb(_) | Binding::PanUp | Binding::PanLeft | Binding::PanDown | Binding::PanRight | Binding::TurnLeft | Binding::TurnRight)
    });
    col(space::SMALL).kid(row(20.).align(AlignItems::FlexStart).kid(group("Orders", battle)).kid(group("The field", field)).kid(group("Panels", panels))).kid(
        row(space::BASE)
            .kid(prose("Press a line, then its new key. A key already taken changes places with the old one. Numbers belong to the groups.", Type::Small).grow())
            .kid(kit::quiet(l, "As they were", UiAction::ResetKeys).shut(p.keys.is_usual())),
    )
}

/// The seats as they will be told apart, and words as they will be read.
fn sample(l: &Livery, p: &Preferences) -> El {
    let shields = (0..MAX_PLAYERS as u8).map(|i| {
        let (faction, side, name) = match i {
            0 => (Faction::Ayyubid, Side::Mine, "You"),
            1 | 3 => (Faction::Crusader, Side::Ally, "Ally"),
            2 => (Faction::Ayyubid, Side::Ally, "Ally"),
            _ => (if i.is_multiple_of(2) { Faction::Ayyubid } else { Faction::Crusader }, Side::Enemy, "Enemy"),
        };
        col(5.).align(AlignItems::Center).kid(kit::seat_shield(faction, p.dyes.of(i, side), i, 62.)).kid(kit::ink(name, Type::Small))
    });
    leaf(l, "As you will see it")
        .kid(row(0.).justify(JustifyContent::SpaceBetween).kids(shields))
        .kid(kit::vellum_rule())
        .kid(kit::ink("Withdraw before they break. Two withdrawals cost less than one flight.", Type::Voice))
        .kid(kit::ink("If you read this at ease from where you sit, the size is right.", Type::Small))
}

/// What there is to listen to while the lines above are set.
fn hear(l: &Livery) -> El {
    let sounds = [
        (Cue::Tidings, Icon::Bell, "Tidings", "one soft bell"),
        (Cue::Alarm, Icon::Attack, "Alarm", "a horn, near"),
        (Cue::Grave, Icon::City, "Grave news", "three bells"),
        (Cue::Summons, Icon::Standard, "Summons", "a low drum"),
        (Cue::Coin, Icon::Gold, "Coin", "counted on a table"),
    ];
    leaf(l, "Learn them by ear").kid(row(space::SMALL).kids(sounds.map(|(cue, device, name, line)| {
        col(3.)
            .grow()
            .pad(6., 12.)
            .align(AlignItems::Center)
            .round(5.)
            .edge(1., theme::RUBRIC.with_alpha(0.35))
            .hover_fill(theme::RUBRIC.with_alpha(0.12))
            .act(UiAction::Hear(cue))
            .kid(icon(device, 38.).when(device != Icon::Gold, |e| e.tint(theme::RUBRIC)))
            .kid(kit::ink(name, Type::Strong))
            .kid(kit::ink(line, Type::Voice).px(16.5).tint(theme::SCRIPT_DIM))
    })))
}

/// How large the picture is, and the panels on it.
fn measure(l: &Livery, canvas: &Canvas) -> El {
    let px = canvas.size * canvas.scale;
    let fact = |device: Icon, name: String, line: &str| {
        row(space::BASE).grow().kid(icon(device, 42.).tint(theme::RUBRIC)).kid(col(0.).grow().kid(kit::ink(name, Type::Strong).px(19.)).kid(kit::ink(line, Type::Voice).px(17.).tint(theme::SCRIPT_DIM)))
    };
    leaf(l, "On this screen").kid(
        row(space::HUGE)
            .kid(fact(Icon::Screen, format!("{} by {}", px.x.round(), px.y.round()), "Quality is what to lower first when the war stutters."))
            .kid(fact(Icon::Eye, format!("Panels at {}%", (canvas.scale * 100.).round() as i32), "Chosen from the screen. Reading has a line to change it.")),
    )
}

fn leaf(l: &Livery, name: &str) -> El {
    col(space::BASE)
        .surface(Surface::vellum(l).illuminated())
        .rigid()
        .pad(38., 28.)
        .kid(text(name, Type::Heading).tint(theme::RUBRIC))
}

pub fn panel(l: &Livery, nav: &Nav, p: &Preferences, s: &Settings, canvas: &Canvas) -> El {
    let tab = |t: SettingsTab, device: Icon, words: &str| {
        row(space::BASE)
            .h(46.)
            .pad(16., 0.)
            .surface(Surface::quiet(l).chosen(nav.settings == t))
            .act(UiAction::SettingsTab(t))
            .kid(crate::el::icon(device, 23.))
            .kid(text(words, Type::Strong).px(17.5))
            .tip(Tip::new(words, ""))
    };
    let tabs = col(5.)
        .w(182.)
        .rigid()
        .kid(tab(SettingsTab::Game, Icon::Hand, "Game").first())
        .kid(tab(SettingsTab::Keys, Icon::Keyboard, "Keys"))
        .kid(tab(SettingsTab::Picture, Icon::Screen, "Picture"))
        .kid(tab(SettingsTab::Sound, Icon::Sound, "Sound"))
        .kid(tab(SettingsTab::Reading, Icon::Eye, "Reading"));
    let list = |of: Vec<El>| {
        let n = of.len();
        col(space::SMALL).kids(of.into_iter().enumerate().flat_map(|(i, e)| {
            let line = (i + 1 < n).then(|| el().h(1.).rigid().fill(theme::BRASS.with_alpha(0.18)));
            std::iter::once(e).chain(line)
        }))
    };
    let with = |of: Vec<El>, leaf: El| list(of).kid(spacer().min_h(space::SMALL)).kid(leaf);
    let body = match nav.settings {
        SettingsTab::Game => list(game(l, p, s)),
        SettingsTab::Keys => keys(l, nav, p),
        SettingsTab::Picture => with(picture(l, p, s), measure(l, canvas)),
        SettingsTab::Sound => with(sound(l, p, s), hear(l)),
        SettingsTab::Reading => with(reading(l, p, s, canvas), sample(l, p)),
    };
    let tall = (canvas.size.y - 210.).min(700.);
    kit::titled(l, "Settings", Icon::Gear, None).w(1260.).kid(
        row(28.)
            .align(AlignItems::FlexStart)
            .h(tall)
            .pad(6., 10.)
            .kid(tabs)
            .kid(body.key(nav.settings as u64).grow().scrolls().node(|n| n.height = px(tall - 20.))),
    )
}
