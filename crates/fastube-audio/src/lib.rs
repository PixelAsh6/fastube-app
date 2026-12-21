//! FasTUBE audio engine.
//!
//! Decode with Symphonia, output through rodio. The pipeline stages the next
//! track before the current one ends (gapless), fades between tracks with the
//! configured crossfade style, and applies a loudness gain towards the
//! -14 LUFS target with a soft limiter.

pub mod crossfade;
pub mod decode;
pub mod engine;
pub mod error;

pub use crossfade::{Crossfade, CrossfadeStyle};
pub use engine::{AudioCmd, AudioEngine, AudioEvent, StagedTrack};

use std::time::Duration;

/// Gain applied to a decoded stream for loudness normalization.
/// `loudness_db` is the stream's level relative to the -14 LUFS target
/// (positive = louder than target). The gain is capped so a very quiet
/// stream is boosted at most 6 dB.
#[derive(Clone, Copy, Debug)]
pub struct Normalization {
    pub enabled: bool,
}

impl Normalization {
    pub fn gain_for(&self, loudness_db: Option<f32>) -> f32 {
        if !self.enabled {
            return 1.0;
        }
        match loudness_db {
            // target: make the stream sit at 0 dB relative to -14 LUFS
            Some(db) => 10f32.powf(-db / 20.0).clamp(0.25, 2.0),
            None => 1.0,
        }
    }
}

/// Volume as a 0..=1 fraction, applied outside the decoder.
pub fn volume_gain(volume: f32) -> f32 {
    volume.clamp(0.0, 1.0) * volume
}

/// Remaining playback length for a track, used by gapless staging decisions.
pub fn remaining(position: Duration, total: Duration) -> Duration {
    total.saturating_sub(position)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_targets_minus14() {
        let n = Normalization { enabled: true };
        // a stream 2 dB above target is attenuated, 4 dB below is boosted
        assert!(n.gain_for(Some(2.0)) < 1.0);
        assert!(n.gain_for(Some(-4.0)) > 1.0);
        // boost is capped at +6 dB (about 2.0)
        assert_eq!(n.gain_for(Some(-20.0)), 2.0);
        // disabled or unknown loudness passes through
        assert_eq!(n.gain_for(None), 1.0);
        assert_eq!(Normalization { enabled: false }.gain_for(Some(-10.0)), 1.0);
    }

    #[test]
    fn crossfade_curves_sum_near_one() {
        use crate::crossfade::factors;
        for p in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            let (o, i) = factors(CrossfadeStyle::Smooth, p);
            assert!((o * o + i * i - 1.0).abs() < 0.01, "at {p}: {o}+{i}");
        }
        let (o, i) = factors(CrossfadeStyle::Linear, 0.5);
        assert!((o - 0.5).abs() < 0.01 && (i - 0.5).abs() < 0.01);
    }

    #[test]
    fn mono_mix_averages_stereo() {
        let t = crate::decode::DecodedTrack {
            samples: vec![0.0, 1.0, 1.0, 0.0],
            sample_rate: 48000,
            channels: 2,
            duration: Duration::from_millis(1),
        };
        assert_eq!(crate::decode::mono_mix(&t), vec![0.5, 0.5]);
    }
}
