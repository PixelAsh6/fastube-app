//! Regenerate the conformance vectors. Run whenever a frame shape changes,
//! then re-run the vectors test and review the diff.

use std::fs;
use std::path::Path;

use fastube_proto::*;

fn main() {
    let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors"));
    fs::create_dir_all(dir).unwrap();

    let perms = Perms {
        control: true,
        add: true,
        pick: false,
    };
    let track = |id: &str, title: &str, ms: u32| TrackRef {
        video_id: id.into(),
        title: title.into(),
        artist: "Some Artist".into(),
        duration_ms: ms,
    };

    let frames: Vec<(&str, Frame)> = vec![
        (
            "hello",
            Frame::Hello {
                room: "jam-4f2a".into(),
                key: "d06fbe19".into(),
                device: DeviceInfo {
                    id: "dev-pc-1".into(),
                    name: "Laptop".into(),
                    kind: DeviceKind::Pc,
                },
                as_speaker: false,
            },
        ),
        (
            "welcome",
            Frame::Welcome {
                you: DeviceInfo {
                    id: "dev-pc-1".into(),
                    name: "Laptop".into(),
                    kind: DeviceKind::Pc,
                },
                members: vec![
                    Member {
                        device: DeviceInfo {
                            id: "dev-host".into(),
                            name: "Desktop".into(),
                            kind: DeviceKind::Pc,
                        },
                        role: Role::Host,
                        perms: Perms::empty(),
                    },
                    Member {
                        device: DeviceInfo {
                            id: "dev-phone".into(),
                            name: "Phone".into(),
                            kind: DeviceKind::Phone,
                        },
                        role: Role::Guest,
                        perms,
                    },
                ],
                epoch: 7,
            },
        ),
        (
            "member_joined",
            Frame::MemberJoined(Member {
                device: DeviceInfo {
                    id: "dev-phone".into(),
                    name: "Phone".into(),
                    kind: DeviceKind::Phone,
                },
                role: Role::Guest,
                perms: Perms::empty(),
            }),
        ),
        (
            "member_left",
            Frame::MemberLeft {
                device_id: "dev-phone".into(),
            },
        ),
        (
            "room_closed",
            Frame::RoomClosed {
                reason: "host left".into(),
            },
        ),
        (
            "state",
            Frame::State {
                state: RoomState {
                    track: Some(track("un6MNozSrwQ", "Some Song", 213_000)),
                    playing: true,
                    position_ms: 41_500,
                    anchor_ms: 1_766_310_720_000,
                    queue: vec![track("abc123", "Next Song", 187_000)],
                    shuffle: false,
                    repeat: RepeatMode::Off,
                    mode: RoomMode::AllListening,
                    volume: 0.8,
                },
            },
        ),
        (
            "cmd_seek",
            Frame::Cmd {
                cmd: Command::Seek {
                    position_ms: 63_000,
                },
                from: Some("dev-phone".into()),
            },
        ),
        (
            "cmd_play_next",
            Frame::Cmd {
                cmd: Command::PlayNext {
                    track: track("xyz789", "Queued Song", 201_000),
                },
                from: Some("dev-phone".into()),
            },
        ),
        (
            "cmd_volume",
            Frame::Cmd {
                cmd: Command::Volume { value: 0.35 },
                from: Some("dev-phone".into()),
            },
        ),
        (
            "cmd_set_mode",
            Frame::Cmd {
                cmd: Command::SetMode {
                    mode: RoomMode::ControlOnly,
                },
                from: Some("dev-host".into()),
            },
        ),
        (
            "reject",
            Frame::Reject {
                cmd_t: "seek".into(),
                reason: "no control permission".into(),
                to: Some("dev-phone".into()),
            },
        ),
        (
            "ping",
            Frame::Ping(Ping {
                id: 3,
                t1: 1_766_310_720_123,
            }),
        ),
        (
            "pong",
            Frame::Pong(Pong {
                id: 3,
                t1: 1_766_310_720_123,
                t2: 1_766_310_720_130,
                t3: 1_766_310_720_131,
            }),
        ),
        (
            "transfer",
            Frame::Transfer(Transfer {
                target: "dev-phone".into(),
                position_ms: 88_000,
                epoch: 8,
            }),
        ),
        ("transfer_ready", Frame::TransferReady { epoch: 8 }),
    ];

    for (name, frame) in frames {
        let path = dir.join(format!("{name}.json"));
        fs::write(&path, serde_json::to_string_pretty(&frame).unwrap() + "\n").unwrap();
        println!("wrote {}", path.display());
    }
}
