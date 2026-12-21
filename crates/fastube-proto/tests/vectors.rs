//! Conformance vectors: every frame shape serializes to its committed JSON
//! byte-for-byte on serialize, and parses back to the same value. The Kotlin
//! implementation parses the same files. Add a vector whenever a frame shape
//! changes.

use std::fs;
use std::path::Path;

use fastube_proto::*;

fn vectors_dir() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors"))
}

fn check(name: &str, frame: &Frame) {
    let path = vectors_dir().join(format!("{name}.json"));
    let committed =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("missing vector {name}.json: {e}"));
    let ours = serde_json::to_string_pretty(frame).unwrap();
    // exact text match keeps the two implementations byte-compatible
    let a: serde_json::Value = serde_json::from_str(&committed).unwrap();
    let b: serde_json::Value = serde_json::from_str(&ours).unwrap();
    assert_eq!(a, b, "vector {name}.json drifted from the wire format");
    let back: Frame = serde_json::from_str(&committed).unwrap();
    assert_eq!(&back, frame, "vector {name}.json does not roundtrip");
}

#[test]
fn vectors_conform() {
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

    check(
        "hello",
        &Frame::Hello {
            room: "jam-4f2a".into(),
            key: "d06fbe19".into(),
            device: DeviceInfo {
                id: "dev-pc-1".into(),
                name: "Laptop".into(),
                kind: DeviceKind::Pc,
            },
            as_speaker: false,
        },
    );
    check(
        "welcome",
        &Frame::Welcome {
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
    );
    check(
        "member_joined",
        &Frame::MemberJoined(Member {
            device: DeviceInfo {
                id: "dev-phone".into(),
                name: "Phone".into(),
                kind: DeviceKind::Phone,
            },
            role: Role::Guest,
            perms: Perms::empty(),
        }),
    );
    check(
        "member_left",
        &Frame::MemberLeft {
            device_id: "dev-phone".into(),
        },
    );
    check(
        "room_closed",
        &Frame::RoomClosed {
            reason: "host left".into(),
        },
    );
    check(
        "state",
        &Frame::State {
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
    );
    check(
        "cmd_seek",
        &Frame::Cmd {
            cmd: Command::Seek {
                position_ms: 63_000,
            },
            from: Some("dev-phone".into()),
        },
    );
    check(
        "cmd_play_next",
        &Frame::Cmd {
            cmd: Command::PlayNext {
                track: track("xyz789", "Queued Song", 201_000),
            },
            from: Some("dev-phone".into()),
        },
    );
    check(
        "cmd_volume",
        &Frame::Cmd {
            cmd: Command::Volume { value: 0.35 },
            from: Some("dev-phone".into()),
        },
    );
    check(
        "cmd_set_mode",
        &Frame::Cmd {
            cmd: Command::SetMode {
                mode: RoomMode::ControlOnly,
            },
            from: Some("dev-host".into()),
        },
    );
    check(
        "reject",
        &Frame::Reject {
            cmd_t: "seek".into(),
            reason: "no control permission".into(),
            to: Some("dev-phone".into()),
        },
    );
    check(
        "ping",
        &Frame::Ping(Ping {
            id: 3,
            t1: 1_766_310_720_123,
        }),
    );
    check(
        "pong",
        &Frame::Pong(Pong {
            id: 3,
            t1: 1_766_310_720_123,
            t2: 1_766_310_720_130,
            t3: 1_766_310_720_131,
        }),
    );
    check(
        "transfer",
        &Frame::Transfer(Transfer {
            target: "dev-phone".into(),
            position_ms: 88_000,
            epoch: 8,
        }),
    );
    check("transfer_ready", &Frame::TransferReady { epoch: 8 });
}

#[test]
fn every_vector_file_is_covered() {
    let expected: Vec<String> = [
        "hello",
        "welcome",
        "member_joined",
        "member_left",
        "room_closed",
        "state",
        "cmd_seek",
        "cmd_play_next",
        "cmd_volume",
        "cmd_set_mode",
        "reject",
        "ping",
        "pong",
        "transfer",
        "transfer_ready",
    ]
    .iter()
    .map(|s| format!("{s}.json"))
    .collect();
    let mut on_disk: Vec<String> = fs::read_dir(vectors_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    let mut sorted = expected;
    sorted.sort();
    assert_eq!(on_disk, sorted, "vectors dir and coverage list disagree");
}
