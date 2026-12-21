//! Two-instance sync check, host side. Runs against a local wrangler dev
//! relay: publishes authoritative state, re-anchors on seek commands from
//! the guest, prints everything it sees. Pair with sync_guest.rs:
//!   wrangler dev (in relay/)   then   cargo run -p fastube-sync --example sync_host
//!   cargo run -p fastube-sync --example sync_guest

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fastube_proto::{Command, DeviceInfo, DeviceKind, RepeatMode, RoomMode, RoomState, TrackRef};
use fastube_sync::{SyncEvent, SyncSession};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn anchored(position_ms: u32) -> RoomState {
    RoomState {
        track: Some(TrackRef {
            video_id: "un6MNozSrwQ".into(),
            title: "Probe Track".into(),
            artist: "Probe Artist".into(),
            duration_ms: 300_000,
        }),
        playing: true,
        position_ms,
        anchor_ms: now_ms(),
        queue: vec![],
        shuffle: false,
        repeat: RepeatMode::Off,
        mode: RoomMode::AllListening,
        volume: 0.9,
    }
}

#[tokio::main]
async fn main() {
    let url = std::env::var("RELAY_URL")
        .unwrap_or_else(|_| "ws://127.0.0.1:8787/ws/host-guest-pc".into());
    let mut session = SyncSession::connect(
        &url,
        "host-guest-pc",
        "probe-key",
        DeviceInfo {
            id: "dev-pc-host".into(),
            name: "PC Host".into(),
            kind: DeviceKind::Pc,
        },
    )
    .await
    .expect("connect");

    let deadline = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match session.recv_event().await {
                Some(SyncEvent::Joined { members, epoch, .. }) => {
                    println!("joined, {members:?}, epoch {epoch}");
                    break;
                }
                Some(ev) => println!("early event {ev:?}"),
                None => panic!("socket closed before join"),
            }
        }
    })
    .await;
    assert!(deadline.is_ok(), "never joined");

    session.publish_state(anchored(10_000));
    println!("host: published state at 10 s (300 s track), now serving guests; ctrl-c to stop");

    loop {
        match tokio::time::timeout(Duration::from_secs(30), session.recv_event()).await {
            Ok(Some(SyncEvent::Command { cmd, from })) => {
                let guest = from.as_deref().unwrap_or("?");
                match cmd {
                    Command::Seek { position_ms } => {
                        println!("host: guest {guest} seeks to {position_ms} ms; re-anchoring");
                        session.publish_state(anchored(position_ms));
                    }
                    Command::Play | Command::Pause | Command::Next | Command::Prev => {
                        println!("host: transport cmd {cmd:?} from {guest} (no-op in probe)");
                        session.publish_state(anchored(10_000));
                    }
                    other => println!("host: cmd {other:?} from {guest}"),
                }
            }
            // a late joiner missed the initial broadcast: republish
            Ok(Some(SyncEvent::MemberJoined(_))) => {
                println!("host: member joined, republishing state");
                session.publish_state(anchored(10_000));
            }
            Ok(Some(ev)) => println!("host: {ev:?}"),
            Ok(None) => {
                println!("host: session ended");
                break;
            }
            Err(_) => println!("host: idle 30 s, still alive"),
        }
    }
}
