use saladin_protocol::{
    PlayerCommand,
    net_msg::{self, FrameError, JoinIntent, LobbyPlayer, Msg, RejectReason},
};
use saladin_sim::{AiDifficulty, BuildingKind, Faction, UnitKind, V2, fx};

#[test]
fn every_message_survives_the_wire() {
    let player = LobbyPlayer {
        id: 7,
        name: "Salama".into(),
        faction: Faction::Ayyubid,
        ready: true,
        is_ai: false,
        ai_difficulty: AiDifficulty::Hard,
    };
    let commands = vec![
        PlayerCommand::Join {
            player_id: 7,
            name: "Salama".into(),
            faction: Faction::Ayyubid,
            match_id: 1,
        },
        PlayerCommand::Build {
            player_id: 7,
            kind: BuildingKind::Harbour,
            pos: V2::new(fx!("12.125"), fx!("25.5")),
            facing: 3,
            builders: vec![8, 9],
        },
        PlayerCommand::Train {
            player_id: 7,
            kind: UnitKind::Barge,
        },
    ];
    let messages = vec![
        Msg::Hello {
            name: "Salama".into(),
            intent: JoinIntent::Direct,
        },
        Msg::Hello {
            name: "Salama".into(),
            intent: JoinIntent::CreateRoom,
        },
        Msg::Hello {
            name: "Salama".into(),
            intent: JoinIntent::JoinRoom {
                code: "ABC234".into(),
            },
        },
        Msg::Reject {
            reason: RejectReason::RoomNotFound,
        },
        Msg::RoomInfo {
            code: "ABC234".into(),
        },
        Msg::Roster {
            you: 7,
            host: 7,
            players: vec![player.clone()],
            seed: u64::MAX,
            preset: 3,
        },
        Msg::SetFaction {
            faction: Faction::Crusader,
        },
        Msg::SetReady { ready: true },
        Msg::AddAi {
            difficulty: AiDifficulty::Hard,
            faction: Faction::Crusader,
        },
        Msg::RemoveAi { id: u64::MAX },
        Msg::SetMap {
            seed: u64::MAX,
            preset: 3,
        },
        Msg::Start,
        Msg::Welcome {
            seed: u64::MAX,
            preset: 3,
            players: vec![player],
        },
        Msg::PeerLeft { id: 7 },
        Msg::Submit {
            tick: u64::MAX,
            player_id: 7,
            cmds: commands.clone(),
        },
        Msg::Batch {
            tick: u64::MAX,
            entries: vec![(7, commands), (8, vec![])],
        },
    ];
    for message in messages {
        let decoded = net_msg::decode(&net_msg::encode(&message)).expect("round trips");
        assert_eq!(format!("{decoded:?}"), format!("{message:?}"));
    }
}

#[test]
fn a_frame_from_another_build_is_named_not_misread() {
    let mut frame = net_msg::encode(&Msg::Start);
    let theirs = net_msg::PROTOCOL_VERSION + 1;
    frame[..2].copy_from_slice(&theirs.to_le_bytes());
    assert_eq!(net_msg::decode(&frame).unwrap_err(), FrameError::Version { theirs });
    for damaged in [&[][..], &[0], &net_msg::PROTOCOL_VERSION.to_le_bytes()] {
        assert!(net_msg::decode(damaged).is_err());
    }
}
