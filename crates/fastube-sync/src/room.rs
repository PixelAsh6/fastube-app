//! The room session: one WebSocket to the relay, role-agnostic.
//!
//! The session is a thin pump, not a playback brain:
//! - HOST publishes authoritative state whenever its real playback state
//!   changes (`publish_state`), and receives guest commands as
//!   [`SyncEvent::Command`] to apply to its own engine. It re-anchors the
//!   state (fresh `anchor_ms`) on every play/pause/seek, which is what makes
//!   seek compensation work downstream.
//! - GUEST mirrors [`SyncEvent::State`], derives playback position with
//!   `clock::derive_position_ms`, and sends [`Command`]s the host executes.
//! - Both roles auto-answer `ping` frames with `pong` (t2 = t3 = now), so a
//!   guest's clock burst needs nothing from the host application.
//!
//! Seek compensation end to end: host seeks -> new state with position +
//! anchor -> guest reads it and advances with its offset-corrected clock.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use fastube_proto::{Command, DeviceInfo, Frame, Member, Pong, RoomState, Transfer};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::clock::{ClockSync, derive_position_ms};
use crate::error::SyncError;

pub type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// What the application sees from the session.
#[derive(Clone, Debug)]
pub enum SyncEvent {
    Connected,
    Joined {
        you: DeviceInfo,
        members: Vec<Member>,
        epoch: u64,
    },
    /// Authoritative state snapshot (host -> guest).
    State(RoomState),
    MemberJoined(Member),
    MemberLeft(String),
    RoomClosed(String),
    /// A routed command with its sender (host receives these).
    Command {
        cmd: Command,
        from: Option<String>,
    },
    /// A clock burst finished; `offset_ms` is host_clock - local_clock.
    ClockSynced {
        offset_ms: f64,
        jitter_ms: f64,
    },
    /// Connect hand-off frames, surfaced to the application.
    Transfer(Transfer),
    TransferReady {
        epoch: u64,
    },
    /// A command or hello was refused.
    Rejected {
        cmd_t: String,
        reason: String,
    },
    /// The socket closed (relay dropped us or the room ended).
    Disconnected(String),
}

/// Commands the application gives the session.
#[derive(Clone, Debug)]
pub enum SessionCmd {
    /// Send a command upstream (guest -> host). The host does not use this;
    /// it applies locally and publishes state instead.
    Send(Command),
    /// Host-only: publish authoritative state to the room.
    Publish(RoomState),
    /// Run a 5-ping clock burst (guest; the host answers automatically).
    ClockBurst,
    /// Close the session politely.
    Leave,
}

struct Shared {
    offset_ms: Mutex<Option<f64>>,
    last_state: Mutex<Option<RoomState>>,
}

impl Shared {
    fn offset(&self) -> Option<f64> {
        *self.offset_ms.lock().unwrap()
    }

    fn set_offset(&self, v: f64) {
        *self.offset_ms.lock().unwrap() = Some(v);
    }

    fn set_state(&self, s: RoomState) {
        *self.last_state.lock().unwrap() = Some(s);
    }
}

pub struct SyncSession {
    cmd_tx: mpsc::UnboundedSender<SessionCmd>,
    event_rx: mpsc::UnboundedReceiver<SyncEvent>,
    shared: Arc<Shared>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl SyncSession {
    /// Connect to `url` (wss://host/room-id or ws:// for local dev) and run
    /// the session loop in the background.
    pub async fn connect(
        url: &str,
        room: &str,
        key: &str,
        device: DeviceInfo,
    ) -> Result<Self, SyncError> {
        let (stream, _) = tokio_tungstenite::connect_async(url)
            .await
            .map_err(|e| SyncError::Connect(format!("{e}")))?;
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            offset_ms: Mutex::new(None),
            last_state: Mutex::new(None),
        });

        let hello = Frame::Hello {
            room: room.to_string(),
            key: key.to_string(),
            device: device.clone(),
            as_speaker: false,
        };
        let mut ws = stream;
        ws.send(Message::text(serde_json::to_string(&hello)?))
            .await
            .map_err(|e| SyncError::Connect(format!("{e}")))?;

        let (ws_tx, ws_rx) = ws.split();
        let shared2 = shared.clone();
        tokio::spawn(session_loop(ws_tx, ws_rx, cmd_rx, event_tx, shared2));

        Ok(SyncSession {
            cmd_tx,
            event_rx,
            shared,
        })
    }

    pub fn send_command(&self, cmd: Command) {
        let _ = self.cmd_tx.send(SessionCmd::Send(cmd));
    }

    /// Host-only: publish authoritative state.
    pub fn publish_state(&self, state: RoomState) {
        self.shared.set_state(state.clone());
        let _ = self.cmd_tx.send(SessionCmd::Publish(state));
    }

    /// Guest: run the 5-ping clock burst. Result arrives as
    /// [`SyncEvent::ClockSynced`].
    pub fn run_clock_burst(&self) {
        let _ = self.cmd_tx.send(SessionCmd::ClockBurst);
    }

    /// Latest measured offset (host_clock - local_clock), if synced.
    pub fn offset_ms(&self) -> Option<f64> {
        self.shared.offset()
    }

    /// Position of the current track right now, from the last received or
    /// published state plus the clock offset. Guest-side convenience.
    pub fn derived_position_ms(&self, duration_ms: u32) -> Option<u32> {
        let last = self.shared.last_state.lock().unwrap().clone()?;
        let offset = self.shared.offset()?;
        Some(derive_position_ms(
            last.position_ms,
            last.anchor_ms,
            last.playing,
            offset,
            duration_ms,
            now_ms(),
        ))
    }

    pub async fn recv_event(&mut self) -> Option<SyncEvent> {
        self.event_rx.recv().await
    }

    pub fn leave(&self) {
        let _ = self.cmd_tx.send(SessionCmd::Leave);
    }
}

async fn session_loop(
    mut ws_tx: futures_util::stream::SplitSink<WsStream, Message>,
    mut ws_rx: futures_util::stream::SplitStream<WsStream>,
    mut cmd_rx: mpsc::UnboundedReceiver<SessionCmd>,
    event_tx: mpsc::UnboundedSender<SyncEvent>,
    shared: Arc<Shared>,
) {
    let _ = event_tx.send(SyncEvent::Connected);
    let mut clock = ClockSync::new();
    let mut burst: Option<u8> = None; // pings left in the current burst
    let mut burst_timer = tokio::time::interval(std::time::Duration::from_millis(150));
    burst_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else { break };
                match cmd {
                    SessionCmd::Send(c) => {
                        let frame = Frame::Cmd { cmd: c, from: None };
                        if ws_tx.send(Message::text(serde_json::to_string(&frame).unwrap_or_default())).await.is_err() {
                            break;
                        }
                    }
                    SessionCmd::Publish(state) => {
                        let frame = Frame::State { state };
                        if ws_tx.send(Message::text(serde_json::to_string(&frame).unwrap_or_default())).await.is_err() {
                            break;
                        }
                    }
                    SessionCmd::ClockBurst => {
                        clock.reset();
                        burst = Some(5);
                        burst_timer.reset();
                    }
                    SessionCmd::Leave => {
                        let _ = ws_tx.close().await;
                        break;
                    }
                }
            }
            // burst pings spaced out so queueing samples differ; when the
            // last ping is out, the burst is over and any pongs still in
            // flight count, so report the result here rather than per-pong
            _ = burst_timer.tick(), if burst.is_some() => {
                let ping = clock.next_ping(now_ms());
                let frame = Frame::Ping(ping);
                if ws_tx.send(Message::text(serde_json::to_string(&frame).unwrap_or_default())).await.is_err() {
                    break;
                }
                let was_last = burst == Some(1);
                burst = burst.take().and_then(|left| (left > 1).then_some(left - 1));
                if was_last
                    && clock.ready()
                    && let (Some(offset), Some(jitter)) = (clock.offset_ms(), clock.jitter_ms())
                {
                    shared.set_offset(offset);
                    let _ = event_tx.send(SyncEvent::ClockSynced {
                        offset_ms: offset,
                        jitter_ms: jitter,
                    });
                }
            }
            msg = ws_rx.next() => {
                let Some(Ok(msg)) = msg else {
                    let _ = event_tx.send(SyncEvent::Disconnected("socket closed".into()));
                    break;
                };
                let Message::Text(text) = msg else { continue };
                let Ok(frame) = serde_json::from_str::<Frame>(&text) else { continue };
                match frame {
                    // auto-answer clock pings: the host application does no work
                    Frame::Ping(ping) => {
                        let now = now_ms();
                        let pong = Pong { id: ping.id, t1: ping.t1, t2: now, t3: now };
                        let _ = ws_tx.send(Message::text(serde_json::to_string(&Frame::Pong(pong)).unwrap_or_default())).await;
                    }
                    Frame::Pong(pong) => {
                        // samples only; the result is reported when the burst ends
                        clock.on_pong(&pong, now_ms());
                    }
                    Frame::Welcome { you, members, epoch } => {
                        let _ = event_tx.send(SyncEvent::Joined { you, members, epoch });
                    }
                    Frame::State { state } => {
                        shared.set_state(state.clone());
                        let _ = event_tx.send(SyncEvent::State(state));
                    }
                    Frame::MemberJoined(m) => {
                        let _ = event_tx.send(SyncEvent::MemberJoined(m));
                    }
                    Frame::MemberLeft { device_id } => {
                        let _ = event_tx.send(SyncEvent::MemberLeft(device_id));
                    }
                    Frame::RoomClosed { reason } => {
                        let _ = event_tx.send(SyncEvent::RoomClosed(reason));
                    }
                    Frame::Cmd { cmd, from } => {
                        let _ = event_tx.send(SyncEvent::Command { cmd, from });
                    }
                    Frame::Reject { cmd_t, reason, to: _ } => {
                        let _ = event_tx.send(SyncEvent::Rejected { cmd_t, reason });
                    }
                    Frame::Transfer(t) => {
                        let _ = event_tx.send(SyncEvent::Transfer(t));
                    }
                    Frame::TransferReady { epoch } => {
                        let _ = event_tx.send(SyncEvent::TransferReady { epoch });
                    }
                    Frame::Hello { .. } => {}
                }
            }
        }
    }
}
