//! Clock sync: estimate the offset between the local clock and the host's
//! wall clock from 5 ping round trips, quickest RTT wins, and derive the
//! playback position from host state + anchor time.
//!
//! All times on the wire are unix milliseconds (u64). `offset` is
//! `host_clock - local_clock`: add it to a local reading to get the host's
//! idea of now.

use fastube_proto::{Ping, Pong};

/// One completed round trip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Ping id this sample belongs to.
    pub id: u32,
    /// Round trip time in ms.
    pub rtt_ms: f64,
    /// host_clock - local_clock, ms.
    pub offset_ms: f64,
}

/// Accumulates pings and derives the offset estimate.
#[derive(Clone, Debug)]
pub struct ClockSync {
    ping_counter: u32,
    samples: Vec<Sample>,
}

impl ClockSync {
    pub fn new() -> Self {
        ClockSync {
            ping_counter: 0,
            samples: Vec::new(),
        }
    }

    /// Next ping to send. t1 is the local unix ms when sent.
    pub fn next_ping(&mut self, now_local_ms: u64) -> Ping {
        let id = self.ping_counter;
        self.ping_counter = self.ping_counter.wrapping_add(1);
        Ping {
            id,
            t1: now_local_ms,
        }
    }

    /// Feed a pong; t4 is the local unix ms when the pong arrived.
    /// Returns the completed sample.
    pub fn on_pong(&mut self, pong: &Pong, t4_local_ms: u64) -> Sample {
        // signed math: (t3 - t4) is routinely negative because t4 is local
        let rtt = t4_local_ms.saturating_sub(pong.t1) as f64;
        // (t2 - t1) is host offset from local on the way out; (t3 - t4) is
        // the same on the way back; averaging cancels symmetric delay.
        let offset = ((pong.t2 as i64 - pong.t1 as i64) + (pong.t3 as i64 - t4_local_ms as i64))
            as f64
            / 2.0;
        let sample = Sample {
            id: pong.id,
            rtt_ms: rtt,
            offset_ms: offset,
        };
        self.samples.push(sample);
        sample
    }

    /// True once enough samples are in to trust the estimate.
    pub fn ready(&self) -> bool {
        self.samples.len() >= 3
    }

    /// Offset from the quickest round trip: the least-delayed sample is the
    /// most accurate, since asymmetric queueing is what skews the average.
    pub fn offset_ms(&self) -> Option<f64> {
        self.samples
            .iter()
            .min_by(|a, b| a.rtt_ms.total_cmp(&b.rtt_ms))
            .map(|s| s.offset_ms)
    }

    /// Jitter: how spread the quickest half of the samples is. Large jitter
    /// means the estimate is untrustworthy and the guest should re-ping.
    pub fn jitter_ms(&self) -> Option<f64> {
        let mut rtts: Vec<f64> = self.samples.iter().map(|s| s.rtt_ms).collect();
        if rtts.len() < 2 {
            return None;
        }
        rtts.sort_by(|a, b| a.total_cmp(b));
        let half = rtts.len().div_ceil(2);
        let quick = &rtts[..half];
        let mean = quick.iter().sum::<f64>() / quick.len() as f64;
        Some(quick.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / quick.len() as f64)
            .map(|v| v.sqrt())
    }

    /// Forget samples (e.g. after a reconnect or a network switch).
    pub fn reset(&mut self) {
        self.samples.clear();
    }
}

impl Default for ClockSync {
    fn default() -> Self {
        Self::new()
    }
}

/// Derive the playback position at local time `now_local_ms` from a host
/// state frame. When the host is playing, position advances with the
/// corrected clock; when paused it is exactly the reported position.
pub fn derive_position_ms(
    position_ms: u32,
    anchor_ms: u64,
    playing: bool,
    offset_ms: f64,
    duration_ms: u32,
    now_local_ms: u64,
) -> u32 {
    if !playing {
        return position_ms;
    }
    let now_host = now_local_ms as f64 + offset_ms;
    let advanced = position_ms as f64 + (now_host - anchor_ms as f64);
    advanced.clamp(0.0, duration_ms as f64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simulate a ping/pong exchange with a known host offset and a delay
    /// split (outbound/inbound asymmetry skews real measurements).
    fn exchange(sync: &mut ClockSync, id: u32, offset: f64, out: u64, back: u64) -> Sample {
        let t1 = 10_000 + u64::from(id) * 10;
        let ping = sync.next_ping(t1);
        assert_eq!(ping.id, id);
        let t2 = (t1 as f64 + offset) as u64 + out;
        let t3 = t2;
        let t4 = (t2 as f64 - offset) as u64 + back;
        sync.on_pong(
            &Pong {
                id: ping.id,
                t1: ping.t1,
                t2,
                t3,
            },
            t4,
        )
    }

    #[test]
    fn symmetric_delay_recovers_offset_exactly() {
        let mut sync = ClockSync::new();
        let s = exchange(&mut sync, 0, 250.0, 30, 30);
        assert!((s.offset_ms - 250.0).abs() < 0.001, "{:?}", s.offset_ms);
        assert_eq!(s.rtt_ms, 60.0);
        assert!(!sync.ready(), "one sample is not enough to trust");
        exchange(&mut sync, 1, 250.0, 30, 30);
        exchange(&mut sync, 2, 250.0, 30, 30);
        assert!(sync.ready());
        assert_eq!(sync.offset_ms(), Some(250.0));
    }

    #[test]
    fn quickest_rtt_wins_over_asymmetric_delay() {
        let mut sync = ClockSync::new();
        // asymmetric delay skews the per-sample estimate
        exchange(&mut sync, 0, 0.0, 100, 5);
        exchange(&mut sync, 1, 0.0, 90, 5);
        // the quickest is nearly symmetric and lands closest to truth
        let best = exchange(&mut sync, 2, 0.0, 12, 12);
        exchange(&mut sync, 3, 0.0, 50, 5);
        exchange(&mut sync, 4, 0.0, 80, 5);
        assert_eq!(sync.offset_ms().unwrap(), best.offset_ms);
        // jitter exists but the pick is the quickest sample regardless
        assert!(sync.jitter_ms().unwrap() > 0.0);
    }

    #[test]
    fn reset_forgets_samples() {
        let mut sync = ClockSync::new();
        exchange(&mut sync, 0, 100.0, 10, 10);
        sync.reset();
        assert!(!sync.ready());
        assert_eq!(sync.offset_ms(), None);
        // ping ids keep counting
        let p = sync.next_ping(1);
        assert_eq!(p.id, 1);
    }

    #[test]
    fn position_advances_with_offset_and_clamps() {
        // anchor is HOST time. offset +2 s: local 1_001_000 reads as host
        // 1_003_000, i.e. 3 host-seconds after the anchor: position 13 s
        let p = derive_position_ms(10_000, 1_000_000, true, 2_000.0, 200_000, 1_001_000);
        assert_eq!(p, 13_000);
        // paused: exactly the reported position
        let p = derive_position_ms(10_000, 1_000_000, false, 2_000.0, 200_000, 1_003_000);
        assert_eq!(p, 10_000);
        // never past the end
        let p = derive_position_ms(190_000, 1_000_000, true, 0.0, 200_000, 1_050_000);
        assert_eq!(p, 200_000);
        // anchor in the future (clock skew) clamps to zero
        let p = derive_position_ms(5_000, 2_000_000, true, 0.0, 200_000, 1_000_000);
        assert_eq!(p, 0);
    }
}
