//! Crossfade styles: how the outgoing and incoming tracks trade loudness.

use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum CrossfadeStyle {
    /// Straight-line gain on both sides.
    #[default]
    Linear,
    /// Equal-power: the sum stays near constant loudness for uncorrelated
    /// material (sin/cos curves).
    Smooth,
    /// Like smooth, but the low band swaps mid-fade: the outgoing bass
    /// hands over to the incoming one around the middle.
    BassSwap,
}

/// Fade factors at `progress` (0 = outgoing only, 1 = incoming only).
/// Returns `(outgoing_gain, incoming_gain)`.
pub fn factors(style: CrossfadeStyle, progress: f32) -> (f32, f32) {
    let t = progress.clamp(0.0, 1.0);
    match style {
        CrossfadeStyle::Linear => (1.0 - t, t),
        // equal-power curves; the incoming fades in on a cosine so early
        // steps stay quiet
        CrossfadeStyle::Smooth | CrossfadeStyle::BassSwap => {
            let out = (t * std::f32::consts::FRAC_PI_2).cos();
            let inc = (t * std::f32::consts::FRAC_PI_2).sin();
            (out, inc)
        }
    }
}

/// Whether the low band of `track` should be handed over at this point.
/// Bass-swap: the outgoing keeps only its bass during the middle 40%.
pub fn bass_swap_active(style: CrossfadeStyle, progress: f32) -> bool {
    style == CrossfadeStyle::BassSwap && (0.3..=0.7).contains(&progress)
}

/// Crossfade configuration.
#[derive(Clone, Copy, Debug)]
pub struct Crossfade {
    pub style: CrossfadeStyle,
    pub duration: Duration,
}

impl Crossfade {
    pub fn is_off(&self) -> bool {
        self.duration.is_zero()
    }
}
