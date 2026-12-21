//! FasTUBE relay wire protocol, v1.
//!
//! One JSON frame per WebSocket message. Every frame carries `v` (protocol
//! version) and `t` (frame type); the receiver rejects unknown `t` values so
//! both native implementations (Rust, Kotlin) can evolve independently of the
//! relay, which only routes.
//!
//! Trust model: the relay is a dumb authenticated pipe. The HOST is
//! authoritative for playback state; guests send commands that the host
//! executes and re-broadcasts as `state`. Connect sessions (Auralis) use the
//! same frames with the paired phone as a controller and exactly one speaker.
//!
//! Clock sync (5 pings, quickest RTT wins) lives in fastube-sync / the Kotlin
//! mirror; the protocol only carries the timestamps.
//!
//! Conformance: `tests/vectors/*.json` holds one serialized frame per file.
//! The Rust tests roundtrip each vector; the Kotlin tests parse the same
//! files. Add a vector whenever a frame shape changes.

use serde::{Deserialize, Serialize};

pub const PROTO_VERSION: u32 = 1;

/// Queue window carried in state frames (full queues are host-local).
pub const QUEUE_WINDOW: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Pc,
    Phone,
    Watch,
    Speaker,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
}

/// A room member: its device and what it may do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub device: DeviceInfo,
    /// host = authoritative; guest = mirrors and commands; speaker = the one
    /// device producing audio in a connect session.
    pub role: Role,
    /// Listen Together permissions granted by the host.
    #[serde(default)]
    pub perms: Perms,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Host,
    Guest,
    Speaker,
}

/// Listen Together permissions the host grants a guest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Perms {
    /// Control playback (play/pause/seek/next/...).
    #[serde(default)]
    pub control: bool,
    /// Add tracks to the queue.
    #[serde(default)]
    pub add: bool,
    /// Pick tracks (load the queue).
    #[serde(default)]
    pub pick: bool,
}

impl Perms {
    pub const fn empty() -> Self {
        Self {
            control: false,
            add: false,
            pick: false,
        }
    }
}

/// Room-wide Listen Together mode, flipped by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomMode {
    /// Every member streams the same track, clock-synced.
    AllListening,
    /// Guests mirror and control only; no local audio.
    ControlOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    Off,
    One,
    All,
}

/// A track reference as it travels on the wire.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackRef {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: u32,
}

/// Authoritative playback state, broadcast by the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomState {
    pub track: Option<TrackRef>,
    pub playing: bool,
    /// Position in the current track at `anchor_ms`.
    pub position_ms: u32,
    /// Host monotonic wall-clock (unix ms) when `position_ms` was true.
    /// Guests derive their local position: position + (now - anchor) when
    /// playing, corrected by their measured clock offset.
    pub anchor_ms: u64,
    /// Queue window behind the current track, oldest first.
    pub queue: Vec<TrackRef>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub mode: RoomMode,
    pub volume: f32,
}

/// What a guest asks the host to do. The host validates permissions, applies
/// it locally and re-broadcasts `state`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Command {
    Play,
    Pause,
    Seek {
        position_ms: u32,
    },
    Next,
    Prev,
    /// Jump to a queue index (0-based within the full queue).
    Select {
        index: u32,
    },
    /// Replace the host's queue and start at index 0.
    Load {
        queue: Vec<TrackRef>,
    },
    Shuffle {
        on: bool,
    },
    Repeat {
        mode: RepeatMode,
    },
    /// Append to the end of the queue.
    Add {
        track: TrackRef,
    },
    /// Insert at the front of the queue (play next).
    PlayNext {
        track: TrackRef,
    },
    Move {
        from: u32,
        to: u32,
    },
    Remove {
        index: u32,
    },
    /// 0.0..=1.0; for a connect speaker this is session volume.
    Volume {
        value: f32,
    },
    /// Host-only: flip the room-wide Listen Together mode.
    SetMode {
        mode: RoomMode,
    },
    /// Host-only: change a guest's permissions.
    SetPerms {
        device_id: String,
        perms: Perms,
    },
}

/// Clock-sync probe. `t1` is stamped by the sender, `t2` echoed back, `t3`
/// stamped by the responder. Offset = ((t2 - t1) + (t3 - t4)) / 2 over the
/// quickest of 5 RTTs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ping {
    pub id: u32,
    pub t1: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pong {
    pub id: u32,
    pub t1: u64,
    pub t2: u64,
    pub t3: u64,
}

/// Connect hand-off: move the single speaker role to another device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    pub target: String,
    /// Position to resume at, frozen by the old speaker before it stops.
    pub position_ms: u32,
    /// Incremented on every commit so late state frames are dropped.
    pub epoch: u64,
}

/// One frame per WebSocket message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame {
    /// Client -> relay, first message after open. Authenticates the room.
    Hello {
        room: String,
        key: String,
        device: DeviceInfo,
        #[serde(default)]
        as_speaker: bool,
    },
    /// Relay -> client after a successful hello.
    Welcome {
        you: DeviceInfo,
        members: Vec<Member>,
        epoch: u64,
    },
    /// Relay -> all.
    MemberJoined(Member),
    MemberLeft {
        device_id: String,
    },
    RoomClosed {
        reason: String,
    },
    /// Host -> relay -> all: authoritative state snapshot.
    State {
        state: RoomState,
    },
    /// Any member -> host: a command to execute. The relay fills `from`
    /// with the sending device id when routing; the host uses it to check
    /// that device's permissions.
    Cmd {
        cmd: Command,
        #[serde(default)]
        from: Option<String>,
    },
    /// Command rejected (bad perms, stale epoch, unknown device). `to` is
    /// the device the rejection addresses; the relay routes on it.
    Reject {
        cmd_t: String,
        reason: String,
        #[serde(default)]
        to: Option<String>,
    },
    Ping(Ping),
    Pong(Pong),
    /// Connect: speaker hand-off negotiation.
    Transfer(Transfer),
    /// The target accepted a transfer and is playing at the frozen position.
    TransferReady {
        epoch: u64,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_roundtrips_with_type_tag() {
        let f = Frame::Cmd {
            cmd: Command::Seek { position_ms: 42000 },
            from: None,
        };
        let s = serde_json::to_string(&f).unwrap();
        assert!(s.contains(r#""t":"cmd""#), "{s}");
        assert!(s.contains(r#""t":"seek""#), "{s}");
        assert_eq!(serde_json::from_str::<Frame>(&s).unwrap(), f);
    }

    #[test]
    fn unknown_frame_type_is_rejected() {
        assert!(serde_json::from_str::<Frame>(r#"{"t":"mystery"}"#).is_err());
    }

    #[test]
    fn perms_default_to_none() {
        let m: Member =
            serde_json::from_str(r#"{"device":{"id":"a","name":"PC","kind":"pc"},"role":"guest"}"#)
                .unwrap();
        assert_eq!(m.perms, Perms::empty());
    }
}
