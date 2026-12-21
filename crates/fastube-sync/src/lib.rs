//! FasTUBE sync engine: the client side of the relay protocol, one native
//! implementation shared by the Windows app (host or guest) and reusable
//! pieces for the Kotlin mirror's conformance tests.
//!
//! The wire format lives in fastube-proto (with committed JSON vectors both
//! implementations parse). This crate adds:
//! - `clock`: offset estimation from 5 ping round trips (quickest RTT wins)
//!   and playback-position derivation from host state + anchor time.
//! - `room`: a `SyncSession` WebSocket pump. The host application owns the
//!   real playback state and re-anchors it on every play/pause/seek; guests
//!   mirror state, send commands, and sync their clock.

pub mod clock;
pub mod error;
pub mod room;

pub use clock::{ClockSync, Sample, derive_position_ms};
pub use error::SyncError;
pub use room::{SessionCmd, SyncEvent, SyncSession};

#[cfg(test)]
mod tests {
    use super::*;
    use fastube_proto::{RepeatMode, RoomState};

    fn state(position_ms: u32, anchor_ms: u64, playing: bool) -> RoomState {
        RoomState {
            track: None,
            playing,
            position_ms,
            anchor_ms,
            queue: Vec::new(),
            shuffle: false,
            repeat: RepeatMode::Off,
            mode: fastube_proto::RoomMode::AllListening,
            volume: 1.0,
        }
    }

    #[test]
    fn host_reanchor_is_seek_compensation() {
        // the host seeks to 42 s and anchors the new state at host now()
        let mut s = state(42_000, 1_000_000, true);
        s.position_ms = 42_000;
        s.anchor_ms = 1_010_000;
        // guest with a +2 s offset reads local 1_011_000 as host 1_013_000,
        // 3 host-seconds after the anchor: 45 s
        let p = derive_position_ms(
            s.position_ms,
            s.anchor_ms,
            true,
            2_000.0,
            200_000,
            1_011_000,
        );
        assert_eq!(p, 45_000);
    }

    #[test]
    fn paused_guest_holds_position() {
        let s = state(42_000, 1_000_000, false);
        let p = derive_position_ms(s.position_ms, s.anchor_ms, false, 0.0, 200_000, 1_999_999);
        assert_eq!(p, 42_000);
    }
}
