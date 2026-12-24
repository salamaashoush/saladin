use super::Outside;
use super::setup::{TEAMS, cycle, next, preview, theatres};
use super::title::{livery, sheet};
use crate::action::{Field, UiAction};
use crate::art::{Icon, Surface};
use crate::el::{El, Tip, col, el, icon, prose, row, spacer, text};
use crate::kit;
use crate::theme::{self, Livery, Side, Type, space};
use crate::words;
use bevy::prelude::*;
use saladin_protocol::net_msg::{Lobby, ROOM_CODE_LEN, normalize_room_code};
use saladin_protocol::{Control, LobbySeat};
use saladin_sim::rules::MAX_PLAYERS;
use saladin_sim::{Difficulty, Faction, MAX_TEAMS, Persona};

fn door(l: &Livery, device: Icon, title: &str, line: &str) -> El {
    col(space::BASE)
        .grow()
        .surface(Surface::well(l))
        .pad(28., 26.)
        .kid(el().centred().size(84., 84.).surface(Surface::medallion(l, l.accent)).kid(icon(device, 48.)))
        .kid(text(title, Type::Title).px(27.))
        .kid(prose(line, Type::Voice).tint(theme::PEARL_DIM))
}

pub fn friends(o: &Outside) -> El {
    let l = livery();
    let code = normalize_room_code(&o.forms.code);
    let whole = code.len() == ROOM_CODE_LEN;
    let name = row(space::BASE)
        .rigid()
        .kid(text("You ride as", Type::Voice).tint(theme::PEARL_DIM))
        .kid(kit::field(&l, Field::Name, &o.forms.name, 24, "your name", 260.))
        .kid(kit::quiet(&l, "Remember it", UiAction::Set(crate::action::Setting::Name)).shut(o.forms.name.trim() == o.settings.player_name.trim()))
        .kid(spacer())
        .maybe(o.room.state.error.as_ref().map(|e| {
            row(space::SMALL).pad(16., 10.).round(4.).fill(theme::BAD.with_alpha(0.16)).kid(icon(Icon::Close, 18.).tint(theme::BAD)).kid(text(format!("{e}."), Type::Strong))
        }));
    let open = door(&l, Icon::Horn, "Open a room", "Friends anywhere join with a six-letter code. No router to open and nothing to set up.")
        .kid(spacer())
        .kid(kit::button(&l, "Open a room", UiAction::HostRoom).surface(Surface::button(&l).chosen(true)).h(48.).first());
    let join = door(&l, Icon::Seal, "Join by code", "Write the code you were given.")
        .kid(kit::code_field(&l, Field::Code, &o.forms.code, 12, 290.))
        .kid(spacer())
        .kid(
            row(space::SMALL)
                .kid(kit::button(&l, "Join", UiAction::JoinCode).h(48.).grow().shut(!whole))
                .kid(kit::quiet(&l, "Only watch", UiAction::WatchCode).h(48.).grow().shut(!whole)),
        );
    let near = door(&l, Icon::House, "In one house", "Everyone on the same network. One of you hosts, and the others write his address.")
        .kid(kit::field(&l, Field::Address, &o.forms.address, 64, "192.168.0.12", 262.))
        .kid(spacer())
        .kid(
            row(space::SMALL)
                .kid(kit::button(&l, "Join", UiAction::JoinAddress).h(48.).grow().shut(o.forms.address.trim().is_empty()))
                .kid(kit::quiet(&l, "Host here", UiAction::HostHere).h(48.).grow()),
        );
    sheet(o, "With friends", "Up to eight, under as many banners as you like", 700., col(space::WIDE).kid(name).kid(row(18.).align(AlignItems::Stretch).grow_tall().kids([open, join, near])), row(0.))
}

fn seat(o: &Outside, l: &Livery, room: &Lobby, i: usize, s: &LobbySeat, host: bool) -> El {
    let you = o.room.state.you;
    let mine = s.setup.player == you;
    let team = room.seats.iter().find(|s| s.setup.player == you).map(|s| s.setup.team);
    let side = if mine { Side::Mine } else if Some(s.setup.team) == team { Side::Ally } else { Side::Enemy };
    let dye = o.prefs.dyes.of(i as u8, side);
    let faction = s.setup.faction;
    let other = if faction == Faction::Ayyubid { Faction::Crusader } else { Faction::Ayyubid };
    let teams: Vec<u8> = (0..MAX_TEAMS).collect();
    let banner = |by| UiAction::Seat { faction, team: next(&teams, s.setup.team, by) };
    let turn = UiAction::Seat { faction: other, team: s.setup.team };
    let state = match s.setup.control {
        Control::Bot { difficulty, persona } => {
            text(format!("{}, {}", words::persona(persona).0, words::difficulty(difficulty).0.to_lowercase()), Type::Small)
        }
        Control::Human if s.setup.player == room.host => text("host", Type::Small),
        Control::Human => text("", Type::Small),
    };
    row(space::SMALL)
        .key(s.setup.player)
        .h(56.)
        .rigid()
        .pad(12., 0.)
        .round(4.)
        .fill(theme::PEARL.with_alpha(if mine { 0.09 } else { 0.04 }))
        .kid(kit::seat_shield(faction, dye, i as u8, 36.))
        .kid(col(0.).w(168.).clip().kid(text(s.setup.name.clone(), Type::Strong).px(18.)).kid(state))
        .kid(cycle(l, words::faction(faction), 134., turn.clone(), turn, Tip::new(words::faction(faction), words::faction_line(faction)), mine))
        .kid(cycle(l, TEAMS[usize::from(s.setup.team)], 122., banner(-1), banner(1), Tip::new("Banner", "Those under one banner share sight, passage and victory."), mine))
        .kid(spacer())
        .kid(if s.is_bot() {
            if host {
                kit::icon_button(l, Icon::Close, 30., UiAction::RemoveBot(s.setup.player), Tip::new("Send him home", ""))
            } else {
                el()
            }
        } else if s.ready {
            row(6.).kid(icon(Icon::Check, 20.).tint(theme::GOOD)).kid(text("Ready", Type::Strong).tint(theme::GOOD))
        } else {
            text("Not ready", Type::Body).tint(theme::PEARL_FAINT)
        })
}

pub fn room(o: &Outside) -> El {
    let l = livery();
    let state = &o.room.state;
    let Some(lobby) = &state.lobby else {
        let body = col(space::BASE).centred().kid(icon(Icon::Net, 60.).tint(theme::PEARL_DIM)).kid(text(
            state.error.clone().map_or_else(|| "Calling the relay".into(), |e| format!("{e}.")),
            Type::Voice,
        ).px(23.));
        return sheet(o, "The room", "", 700., body, row(0.));
    };
    let host = state.is_host();
    let ready = state.me().is_some_and(|s| s.ready);
    let watching = state.me().is_none();
    let side = (o.canvas.size.y - 350.).min(560.).min(o.canvas.size.x * 0.32);
    let code = state.room_code.clone().filter(|c| !c.is_empty());
    let badge = match &code {
        Some(code) => row(space::BASE)
            .rigid()
            .kid(text("Room", Type::Voice).tint(theme::PEARL_DIM))
            .kids(code.chars().enumerate().map(|(i, ch)| {
                row(0.).key(i as u64).centred().size(34., 42.).round(4.).fill(theme::INK.with_alpha(0.8)).edge(1.5, theme::BRASS).kid(text(ch.to_string(), Type::FigureLarge).px(25.))
            }))
            .kid(
                row(6.)
                    .centred()
                    .h(40.)
                    .pad(14., 0.)
                    .surface(Surface::quiet(&l))
                    .act(UiAction::CopyCode(code.clone()))
                    .kid(icon(Icon::Copy, 18.))
                    .kid(text("Copy", Type::Strong)),
            ),
        None => row(space::BASE)
            .rigid()
            .kid(text("Friends on this network write", Type::Voice).tint(theme::PEARL_DIM))
            .kid(text(o.room.addresses.first().cloned().unwrap_or_else(|| "this machine's address".into()), Type::FigureLarge).px(25.).tint(theme::BRASS_LIGHT)),
    };
    let seats = lobby.seats.iter().enumerate().map(|(i, s)| seat(o, &l, lobby, i, s, host));
    let n = lobby.seats.len();
    let add = (host && n < MAX_PLAYERS).then(|| {
        let persona = Persona::ALL[n % Persona::ALL.len()];
        row(5.).key(98).rigid().h(42.).kid(icon(Icon::Plus, 16.).tint(theme::BRASS_LIGHT)).kid(text("A bot:", Type::Small)).kids(Difficulty::ALL.iter().map(|&d| {
            let (name, line) = words::difficulty(d);
            kit::choice(&l, name, false, UiAction::AddBot { difficulty: d, persona, faction: Faction::Crusader, team: lobby.free_team() }).tip(Tip::new(name, line))
        }))
    });
    let said = o.room.chat.iter().rev().take(40).rev().map(|(from, words)| {
        let i = lobby.seats.iter().position(|s| s.setup.player == *from);
        let name = i.map_or("Watcher", |i| lobby.seats[i].setup.name.as_str());
        let dye = i.map_or(theme::PEARL_DIM, |i| theme::text_of(o.prefs.dyes.of(i as u8, Side::Enemy)));
        row(space::SMALL).rigid().align(AlignItems::FlexStart).kid(text(name, Type::Strong).tint(dye)).kid(prose(words.clone(), Type::Body).grow())
    });
    let chat = col(space::SMALL)
        .grow_tall()
        .surface(Surface::well(&l))
        .pad(14., 12.)
        .kid(col(4.).scrolls().kids(said).node(|n| {
            n.flex_grow = 1.;
            n.flex_basis = px(0);
        }))
        .kid(
            row(space::SMALL)
                .rigid()
                .kid(kit::field(&l, Field::Chat, &o.forms.chat, 200, "say something", 380.))
                .kid(kit::quiet(&l, "Send", UiAction::SendChat)),
        );
    let left = col(space::BASE)
        .grow()
        .tall()
        .kid(badge)
        .kid(kit::section("Who rides"))
        .kid(col(5.).rigid().kids(seats).maybe(add))
        .kid(chat);
    let starts: Vec<(Faction, u8, bool)> =
        lobby.seats.iter().enumerate().map(|(i, s)| (s.setup.faction, i as u8, s.setup.player == state.you)).collect();
    let right = col(space::SMALL)
        .w(side + 18.)
        .rigid()
        .kid(preview(&o.survey, o.prefs.dyes, &starts, side))
        .kid(theatres(&l, lobby.theatre, |theatre| UiAction::RoomMap { seed: lobby.seed, theatre }, host))
        .kid(
            row(space::SMALL)
                .kid(prose(words::theatre(lobby.theatre).1, Type::Voice).px(16.5).tint(theme::PEARL_DIM).grow())
                .when(host, |e| {
                    e.kid(
                        row(6.)
                            .centred()
                            .rigid()
                            .h(38.)
                            .pad(14., 0.)
                            .surface(Surface::button(&l))
                            .act(UiAction::RollRoom(lobby.theatre))
                            .tip(Tip::new("Another ground", format!("This is map {}.", lobby.seed)))
                            .kid(icon(Icon::Dice, 21.))
                            .kid(text("Roll", Type::Strong)),
                    )
                }),
        );
    let missing = lobby.seats.iter().filter(|s| !s.ready && !s.is_bot()).count();
    let one_side = lobby.seats.iter().all(|s| s.setup.team == lobby.seats[0].setup.team);
    let why = if one_side {
        "Everybody rides under one banner. Somebody must take another.".to_string()
    } else if missing > 0 {
        format!("{} not ready yet.", words::count(missing as i32, "rider is", "riders are"))
    } else if host {
        "Everybody is ready.".into()
    } else {
        "Everybody is ready. The host gives the word.".into()
    };
    let watch = if lobby.watchers > 0 { format!("  {} watching.", lobby.watchers) } else { String::new() };
    let foot = row(space::BASE)
        .rigid()
        .kid(text(format!("{why}{watch}"), Type::Voice).tint(theme::PEARL_DIM))
        .kid(spacer())
        .when(!watching, |e| e.kid(kit::grand(&l, if ready { "Stand down" } else { "Ready" }, UiAction::Ready(!ready)).surface(Surface::button(&l).chosen(!ready))))
        .when(host, |e| e.kid(kit::grand(&l, "To war", UiAction::StartRoom).shut(!lobby.may_start())));
    sheet(o, "The room", if watching { "You are watching" } else if host { "You are the host" } else { "The host picks the ground" }, 1000., row(26.).align(AlignItems::Stretch).kid(left).kid(right), foot)
}
