//! The only place text is laid out. Everything goes through here so that a
//! text that does not fit is elided on purpose, and so that layout tests can
//! see every overflow through the probe.

use std::cell::RefCell;
use std::sync::Arc;

use egui::epaint::text::{Galley, LayoutJob};
use egui::{Color32, FontId, Painter, Pos2, Rect, Ui};

use crate::theme::Role;

/// A rect that left its clip rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overflow {
    pub what: &'static str,
    pub rect: Rect,
    pub clip: Rect,
}

thread_local! {
    static PROBE: RefCell<Option<Vec<Overflow>>> = const { RefCell::new(None) };
}

/// Starts recording overflows. Call [`probe_end`] on the same thread.
pub fn probe_begin() {
    PROBE.with_borrow_mut(|probe| *probe = Some(Vec::new()));
}

/// Stops recording and returns everything that overflowed since the last
/// [`probe_begin`].
pub fn probe_end() -> Vec<Overflow> {
    PROBE.with_borrow_mut(|probe| probe.take().unwrap_or_default())
}

/// Reports `rect` against `clip`. Returns whether it fits.
pub fn fits(what: &'static str, rect: Rect, clip: Rect) -> bool {
    let ok = rect.is_finite() && clip.contains_rect(rect);
    if !ok {
        PROBE.with_borrow_mut(|probe| {
            if let Some(issues) = probe.as_mut() {
                issues.push(Overflow { what, rect, clip });
            }
        });
    }
    ok
}

/// Lays out one line, ending in an ellipsis when it is wider than
/// `max_width`.
pub fn one_line(
    painter: &Painter,
    font: FontId,
    text: &str,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if full.size().x <= max_width {
        return full;
    }
    // Binary search for the longest prefix that still fits with its ellipsis.
    let cuts: Vec<usize> = text
        .char_indices()
        .map(|(at, _)| at)
        .chain(std::iter::once(text.len()))
        .collect();
    let (mut fits_upto, mut too_long) = (0, cuts.len() - 1);
    while too_long - fits_upto > 1 {
        let mid = (fits_upto + too_long) / 2;
        let probe = format!("{}\u{2026}", &text[..cuts[mid]]);
        if painter.layout_no_wrap(probe, font.clone(), color).size().x <= max_width {
            fits_upto = mid;
        } else {
            too_long = mid;
        }
    }
    painter.layout_no_wrap(format!("{}\u{2026}", &text[..cuts[fits_upto]]), font, color)
}

/// Lays out wrapped text, at most `max_rows` lines; the last line ends in an
/// ellipsis when text is left over.
pub fn wrapped(
    painter: &Painter,
    font: FontId,
    text: &str,
    color: Color32,
    width: f32,
    max_rows: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap.max_rows = max_rows;
    job.wrap.overflow_character = Some('\u{2026}');
    painter.layout_job(job)
}

/// Paints one elided line with its top-left corner at `pos`. Returns what
/// was painted, in screen coordinates.
pub fn line_at(ui: &Ui, role: Role, text: &str, color: Color32, pos: Pos2, max_width: f32) -> Rect {
    let painter = ui.painter();
    let galley = one_line(painter, role.font(), text, color, max_width);
    let rect = Rect::from_min_size(pos, galley.size());
    fits(role.name(), rect, ui.clip_rect());
    painter.galley(pos, galley, color);
    rect
}

/// Paints one elided line so that its vertical centre lands on `pos.y`.
pub fn line_centred_on(
    ui: &Ui,
    role: Role,
    text: &str,
    color: Color32,
    pos: Pos2,
    max_width: f32,
) -> Rect {
    let painter = ui.painter();
    let galley = one_line(painter, role.font(), text, color, max_width);
    let rect = Rect::from_min_size(
        egui::pos2(pos.x, pos.y - galley.size().y / 2.0),
        galley.size(),
    );
    fits(role.name(), rect, ui.clip_rect());
    painter.galley(rect.min, galley, color);
    rect
}

/// Paints one elided line so that its centre, both ways, lands on `centre`.
pub fn line_centred(
    ui: &Ui,
    role: Role,
    text: &str,
    color: Color32,
    centre: Pos2,
    max_width: f32,
) -> Rect {
    let painter = ui.painter();
    let galley = one_line(painter, role.font(), text, color, max_width);
    let rect = Rect::from_center_size(centre, galley.size());
    fits(role.name(), rect, ui.clip_rect());
    painter.galley(rect.min, galley, color);
    rect
}

/// Paints one elided line, vertically centred in `rect` and left-aligned.
pub fn line_in(ui: &Ui, role: Role, text: &str, color: Color32, rect: Rect) -> Rect {
    line_centred_on(
        ui,
        role,
        text,
        color,
        egui::pos2(rect.left(), rect.center().y),
        rect.width(),
    )
}

/// Paints wrapped text with its top-left corner at `pos`. Returns what was
/// painted.
pub fn block_at(
    ui: &Ui,
    role: Role,
    text: &str,
    color: Color32,
    pos: Pos2,
    width: f32,
    max_rows: usize,
) -> Rect {
    let painter = ui.painter();
    let galley = wrapped(painter, role.font(), text, color, width, max_rows);
    let rect = Rect::from_min_size(pos, galley.size());
    fits(role.name(), rect, ui.clip_rect());
    painter.galley(pos, galley, color);
    rect
}

/// Width of `text` at this role, without painting it.
pub fn width(ui: &Ui, role: Role, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), role.font(), Color32::PLACEHOLDER)
        .size()
        .x
}

/// Height of one line at this role.
pub fn line_height(ui: &Ui, role: Role) -> f32 {
    ui.painter()
        .layout_no_wrap(String::new(), role.font(), Color32::PLACEHOLDER)
        .size()
        .y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_records_only_overflow() {
        probe_begin();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(100.0, 20.0));
        assert!(fits(
            "inside",
            Rect::from_min_size(Pos2::ZERO, egui::vec2(100.0, 20.0)),
            clip
        ));
        assert!(!fits(
            "outside",
            Rect::from_min_size(Pos2::ZERO, egui::vec2(100.5, 20.0)),
            clip
        ));
        assert!(!fits("nan", Rect::NAN, clip));
        let issues = probe_end();
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].what, "outside");
        // With no probe running, a bad rect is reported and then dropped.
        assert!(!fits("outside", Rect::EVERYTHING, clip));
        assert!(probe_end().is_empty());
    }
}
