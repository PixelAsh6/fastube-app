//! Easing and small animators. Every animator lands exactly on its target,
//! so a finished animation never keeps the window repainting.

use egui::Id;

pub use egui::emath::easing::{cubic_in_out, cubic_out};

/// 0 -> 1 or 1 -> 0 over `secs`, eased out. With reduced motion the value
/// jumps to the target.
pub fn fade(ctx: &egui::Context, id: Id, target: bool, secs: f32, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return f32::from(u8::from(target));
    }
    ctx.animate_bool_with_time_and_easing(id, target, secs, cubic_out)
}

/// smoothstep: slow in, slow out, used for width changes.
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

/// Moves a number toward `target` over `secs` with `ease`. The previous
/// position becomes the new start when the target changes mid-flight.
pub fn value(
    ctx: &egui::Context,
    id: Id,
    target: f32,
    secs: f32,
    ease: fn(f32) -> f32,
    reduce_motion: bool,
) -> f32 {
    let now = ctx.input(|i| i.time);
    let mut tween = ctx
        .data_mut(|data| data.get_temp::<Tween>(id))
        .unwrap_or(Tween {
            from: target,
            to: target,
            start: now - f64::from(secs.max(0.0)),
        });

    let at = |tween: Tween, now: f64| -> f32 {
        if secs <= 0.0 || now - tween.start >= f64::from(secs) {
            tween.to
        } else {
            let t = ((now - tween.start) as f32 / secs).clamp(0.0, 1.0);
            tween.from + (tween.to - tween.from) * ease(t)
        }
    };

    let shown = if reduce_motion {
        tween = Tween {
            from: target,
            to: target,
            start: now,
        };
        target
    } else {
        if tween.to != target {
            tween.from = at(tween, now);
            tween.to = target;
            tween.start = now;
        }
        at(tween, now)
    };
    ctx.data_mut(|data| data.insert_temp(id, tween));
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothstep_runs_from_zero_to_one() {
        assert_eq!(smoothstep(-1.0), 0.0);
        assert_eq!(smoothstep(0.5), 0.5);
        assert_eq!(smoothstep(2.0), 1.0);
    }
}
