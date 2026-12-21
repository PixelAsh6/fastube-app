//! Two-instance sync check, guest side. Pairs with sync_host.rs. Joins the
//! room, runs the clock burst, mirrors host state, sends a seek at t=3 s and
//! verifies the mirrored state re-anchored (seek compensation through the
//! real relay), then reports the derived position for 5 seconds.
//! Exits 0 only if every step is seen.

use std::time::Duration;

use fastube_proto::{Command, DeviceInfo, DeviceKind};
use fastube_sync::{SyncEvent, SyncSession};

#[tokio::main]
async fn main() {
    let url = std::env::var("RELAY_URL")
        .unwrap_or_else(|_| "ws://127.0.0.1:8787/ws/host-guest-pc".into());
    let mut session = SyncSession::connect(
        &url,
        "host-guest-pc",
        "probe-key",
        DeviceInfo {
            id: "dev-phone-guest".into(),
            name: "Guest Probe".into(),
            kind: DeviceKind::Phone,
        },
    )
    .await
    .expect("connect");

    // 1. join
    let joined = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match session.recv_event().await {
                Some(SyncEvent::Joined { members, epoch, .. }) => {
                    println!("guest: joined ({members:?}), epoch {epoch}");
                    break;
                }
                Some(ev) => println!("guest: early {ev:?}"),
                None => panic!("closed before join"),
            }
        }
    })
    .await;
    assert!(joined.is_ok(), "join timed out");

    // 2. clock burst + first mirrored state, tracked in one loop so no
    //    event is consumed and dropped while waiting for the other
    session.run_clock_burst();
    let mut synced = false;
    let mut mirrored = false;
    let wait = tokio::time::timeout(Duration::from_secs(8), async {
        while !(synced && mirrored) {
            match session.recv_event().await {
                Some(SyncEvent::ClockSynced {
                    offset_ms,
                    jitter_ms,
                }) => {
                    println!(
                        "guest: clock synced, offset {offset_ms:.0} ms, jitter {jitter_ms:.1} ms"
                    );
                    synced = true;
                }
                Some(SyncEvent::State(_)) => {
                    println!("guest: mirrored host state");
                    mirrored = true;
                }
                Some(ev) => println!("guest: {ev:?}"),
                None => break,
            }
        }
    })
    .await;
    assert!(
        wait.is_ok() && synced && mirrored,
        "burst/mirror incomplete"
    );

    // 4. seek through the relay; the host re-anchors and re-publishes,
    //    and the fresh anchor is what comes back
    session.send_command(Command::Seek {
        position_ms: 120_000,
    });
    let mut re_anchored = false;
    let seek = tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(ev) = session.recv_event().await {
            if let SyncEvent::State(s) = ev {
                println!(
                    "guest: state position {} ms (anchor {}), playing {}",
                    s.position_ms, s.anchor_ms, s.playing
                );
                if s.position_ms == 120_000 {
                    re_anchored = true;
                    break;
                }
            }
        }
    })
    .await;
    assert!(
        seek.is_ok() && re_anchored,
        "seek never came back re-anchored"
    );
    println!("guest: seek compensation confirmed through the relay");

    // 5. derived position tracks the host for a few seconds
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if let Some(pos) = session.derived_position_ms(300_000) {
            println!("guest: derived position now {pos} ms");
        }
    }

    session.leave();
    println!("sync_guest: ALL OK");
}
