use saladin_protocol::{
    PlayerCommand,
    net_msg::{self, JoinIntent, LobbyPlayer, Msg, RejectReason},
};
use saladin_sim::{AiDifficulty, BuildingKind, Faction, UnitKind, V2, fx};

#[test]
fn upgraded_codec_preserves_every_message_envelope() {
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
            version: net_msg::PROTOCOL_VERSION,
            name: "Salama".into(),
            intent: JoinIntent::Direct,
        },
        Msg::Hello {
            version: net_msg::PROTOCOL_VERSION,
            name: "Salama".into(),
            intent: JoinIntent::CreateRoom,
        },
        Msg::Hello {
            version: net_msg::PROTOCOL_VERSION,
            name: "Salama".into(),
            intent: JoinIntent::JoinRoom {
                code: "ABC234".into(),
            },
        },
        Msg::Reject {
            reason: RejectReason::VersionMismatch {
                server: 10,
                client: 9,
            },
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
        let old = bincode_legacy::serialize(&message).unwrap();
        let current = net_msg::encode(&message);
        assert_eq!(current, old, "wire bytes changed for {message:?}");
        let decoded_old = net_msg::decode(&old).expect("new reader accepts old bytes");
        assert_eq!(net_msg::encode(&decoded_old), old);
        let decoded_new: Msg =
            bincode_legacy::deserialize(&current).expect("old reader accepts new bytes");
        assert_eq!(net_msg::encode(&decoded_new), current);
    }
}
