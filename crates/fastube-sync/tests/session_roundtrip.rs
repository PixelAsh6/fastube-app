//! End-to-end session test over an in-process fake relay: a raw broadcast
//! WebSocket server standing in for the room DO. Exercises the full path:
//! publish -> mirror, guest command -> host event, clock burst -> offset,
//! and derived position from the mirrored state.

use std::time::Duration;

use fastube_proto::{Command, DeviceInfo, RepeatMode, RoomMode, RoomState, TrackRef};
use fastube_sync::{SyncEvent, SyncSession};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

async fn fake_relay(listener: TcpListener) {
    // broadcast server standing in for the room DO: hello records the
    // device id, guest commands get the sender annotated like the relay
    let conns = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<(Option<_>, _)>::new()));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let Ok(ws) = accept_async(stream).await else {
            return;
        };
        let conns = conns.clone();
        tokio::spawn(async move {
            let (tx, mut rx) = ws.split();
            let id = {
                let mut list = conns.lock().await;
                list.push((None, tx));
                list.len() - 1
            };
            while let Some(Ok(msg)) = rx.next().await {
                let Message::Text(text) = msg else { continue };
                let mut out_msg = text.as_str().to_string();
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&out_msg) {
                    if v.get("t").and_then(|t| t.as_str()) == Some("hello") {
                        if let Some(dev) = v.get("device").and_then(|d| d.get("id")) {
                            conns.lock().await[id].0 = dev.as_str().map(String::from);
                        }
                    } else if v.get("t").and_then(|t| t.as_str()) == Some("cmd") {
                        // mirror the DO: stamp the sender
                        let sender = conns.lock().await[id].0.clone();
                        let mut v = v;
                        v["from"] = sender.into();
                        out_msg = v.to_string();
                    }
                }
                let msg = Message::text(out_msg);
                let mut list = conns.lock().await;
                for (ix, (_, out)) in list.iter_mut().enumerate() {
                    if ix != id {
                        let _ = out.send(msg.clone()).await;
                    }
                }
            }
        });
    }
}

fn device(id: &str, name: &str) -> DeviceInfo {
    DeviceInfo {
        id: id.into(),
        name: name.into(),
        kind: fastube_proto::DeviceKind::Pc,
    }
}

#[tokio::test]
async fn host_guest_roundtrip_over_fake_relay() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("ws://{addr}");
    tokio::spawn(fake_relay(listener));

    let mut host = SyncSession::connect(&url, "t-room", "k", device("h", "Host"))
        .await
        .unwrap();
    let mut guest = SyncSession::connect(&url, "t-room", "k", device("g", "Guest"))
        .await
        .unwrap();

    // host publishes state anchored at now; guest mirrors it
    let track = TrackRef {
        video_id: "vid1".into(),
        title: "Song".into(),
        artist: "Artist".into(),
        duration_ms: 300_000,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    host.publish_state(RoomState {
        track: Some(track),
        playing: true,
        position_ms: 10_000,
        anchor_ms: now,
        queue: vec![],
        shuffle: false,
        repeat: RepeatMode::Off,
        mode: RoomMode::AllListening,
        volume: 0.9,
    });

    // guest sees the state
    let mut saw_state = None;
    for _ in 0..20 {
        let ev = guest.recv_event().await;
        if let SyncEvent::State(s) = ev.unwrap() {
            saw_state = Some(s);
            break;
        }
    }
    let st = saw_state.expect("guest never received state");
    assert!(st.playing && st.track.is_some());

    // guest sends a command; host receives it with the sender id
    guest.send_command(Command::Seek {
        position_ms: 60_000,
    });
    let mut got_cmd = false;
    for _ in 0..20 {
        let ev = host.recv_event().await;
        if let SyncEvent::Command { cmd, from } = ev.unwrap() {
            assert!(matches!(
                cmd,
                Command::Seek {
                    position_ms: 60_000
                }
            ));
            assert_eq!(from.as_deref(), Some("g"));
            got_cmd = true;
            break;
        }
    }
    assert!(got_cmd, "host never received the guest command");

    // host applies the seek and re-anchors (seek compensation), then the
    // guest clock-syncs and derives a position in the right neighborhood
    host.publish_state(RoomState {
        track: st.track.clone(),
        playing: true,
        position_ms: 60_000,
        anchor_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64,
        queue: vec![],
        shuffle: false,
        repeat: RepeatMode::Off,
        mode: RoomMode::AllListening,
        volume: 0.9,
    });
    guest.run_clock_burst();
    let mut synced = false;
    for _ in 0..50 {
        match guest.recv_event().await {
            Some(SyncEvent::ClockSynced { offset_ms, .. }) => {
                // same machine through the local loopback: offset ~ 0
                assert!(
                    offset_ms.abs() < 250.0,
                    "offset should be near zero, got {offset_ms}"
                );
                synced = true;
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(synced, "clock burst never completed");

    // derived position: host said 60 s just now; derive for a 300 s track
    let pos = guest
        .derived_position_ms(300_000)
        .expect("no offset or state");
    assert!(
        (60_000..=62_500).contains(&pos),
        "derived position {pos} out of range"
    );

    host.leave();
    guest.leave();
    let _ = tokio::time::timeout(Duration::from_millis(300), guest.recv_event()).await;
}
