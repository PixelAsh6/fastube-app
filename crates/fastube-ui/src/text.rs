//! The only place text is laid out. Everything goes through here so that a
//! text that does not fit is elided on purpose, and so that layout tests can
//! see every overflow through the probe.

use std::cell::RefCell;
use std::sync::Arc;

use egui::epaint::text::{Galley, LayoutJob};
use egui::{Color32, FontId, LayerId, Painter, Pos2, Rect, Ui};

use crate::theme::Role;

/// A rect that is partly visible and partly cut off by its clip rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overflow {
    pub what: &'static str,
    pub rect: Rect,
    pub clip: Rect,
}

/// Two texts drawn over each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlap {
    pub first: (&'static str, Rect),
    pub second: (&'static str, Rect),
}

/// What one watched frame went wrong with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub cut: Vec<Overflow>,
    pub overlapped: Vec<Overlap>,
}

thread_local! {
    static PROBE: RefCell<Option<Report>> = const { RefCell::new(None) };
    /// Visible rects of the scrolling areas of the frame being watched.
    static SCROLLING: RefCell<Vec<Rect>> = const { RefCell::new(Vec::new()) };
    /// Every text drawn while watching: its layer, its role and where.
    static DRAWN: RefCell<Vec<(LayerId, &'static str, Rect)>> = const { RefCell::new(Vec::new()) };
}

/// Starts watching a frame: texts cut off by a clip edge and texts drawn
/// over each other are recorded. Call [`probe_end`] on the same thread.
pub fn probe_begin() {
    PROBE.with_borrow_mut(|probe| *probe = Some(Report::default()));
    SCROLLING.with_borrow_mut(Vec::clear);
    DRAWN.with_borrow_mut(Vec::clear);
}

/// Stops watching and returns what the frame got wrong.
pub fn probe_end() -> Report {
    SCROLLING.with_borrow_mut(Vec::clear);
    let drawn = DRAWN.with_borrow_mut(std::mem::take);
    let mut overlapped = Vec::new();
    for (index, first) in drawn.iter().enumerate() {
        for second in &drawn[index + 1..] {
            // A popover, a menu or a scrim lies over the page on its own
            // layer; only texts on one layer can be drawn over each other by
            // mistake.
            if first.0 != second.0 {
                continue;
            }
            let (a, b) = (first.2, second.2);
            let across = a.right().min(b.right()) - a.left().max(b.left());
            let down = a.bottom().min(b.bottom()) - a.top().max(b.top());
            // A hair of overlap is two lines set tight, not two texts on top
            // of each other.
            if across > 0.75 && down > 0.75 {
                overlapped.push(Overlap {
                    first: (first.1, first.2),
                    second: (second.1, second.2),
                });
            }
        }
    }
    let mut report = PROBE.with_borrow_mut(|probe| probe.take().unwrap_or_default());
    report.overlapped = overlapped;
    report
}

/// Tells the probe that the contents of `ui` scroll: a text cut off at the
/// top or bottom of what is visible has only scrolled out of sight. Call it
/// first thing inside a scroll area's closure.
pub fn scrolling(ui: &Ui) {
    if PROBE.with_borrow(|probe| probe.is_none()) {
        return;
    }
    let clip = ui.clip_rect();
    SCROLLING.with_borrow_mut(|list| {
        if !list.contains(&clip) {
            list.push(clip);
        }
    });
}

/// Reports `rect` on `layer` against `clip`. Returns whether it is whole.
///
/// A text that is wholly out of sight has only been scrolled or paged away,
/// so it is no problem. A partly visible text is a problem when it crosses
/// the left or right edge, or the top or bottom edge of something that does
/// not scroll.
pub fn fits(what: &'static str, rect: Rect, clip: Rect, layer: LayerId, color: Color32) -> bool {
    if PROBE.with_borrow(|probe| probe.is_none()) {
        return rect.is_finite() && clip.contains_rect(rect);
    }
    let shown = color.a() > 0;
    let ok = if !rect.is_finite() {
        false
    } else if clip.contains_rect(rect) {
        if shown {
            DRAWN.with_borrow_mut(|drawn| drawn.push((layer, what, rect)));
        }
        true
    } else {
        let visible = rect.intersects(clip);
        if visible && shown {
            // A text faded out completely is not on the screen.
            DRAWN.with_borrow_mut(|drawn| drawn.push((layer, what, rect)));
        }
        let sides = rect.left() < clip.left() || rect.right() > clip.right();
        let ends = rect.top() < clip.top() || rect.bottom() > clip.bottom();
        let scrolls = SCROLLING.with_borrow(|list| list.contains(&clip));
        !(visible && (sides || (ends && !scrolls)))
    };
    if !ok {
        PROBE.with_borrow_mut(|probe| {
            if let Some(report) = probe.as_mut() {
                report.cut.push(Overflow { what, rect, clip });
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
    fits(role.name(), rect, ui.clip_rect(), ui.layer_id(), color);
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
    fits(role.name(), rect, ui.clip_rect(), ui.layer_id(), color);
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
    fits(role.name(), rect, ui.clip_rect(), ui.layer_id(), color);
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
    fits(role.name(), rect, ui.clip_rect(), ui.layer_id(), color);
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
    fn probe_reports_cut_and_overlapped_text() {
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(100.0, 20.0));
        let at = |x: f32, y: f32, w: f32, h: f32| {
            Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
        };
        let page = LayerId::background();
        let popover = LayerId::new(egui::Order::Foreground, egui::Id::unique("popover"));
        // What the text helpers ask for a text in plain view.
        let shown = |what, rect: Rect, clip: Rect| fits(what, rect, clip, page, Color32::WHITE);

        // Whole, and wholly out of sight: scrolled or paged away.
        probe_begin();
        assert!(shown("inside", at(0.0, 0.0, 100.0, 20.0), clip));
        assert!(shown("gone", at(0.0, 40.0, 50.0, 20.0), clip));
        assert!(shown("away", at(130.0, 0.0, 50.0, 20.0), clip));
        assert_eq!(probe_end(), Report::default());

        // Partly visible and past an edge of something that does not scroll.
        probe_begin();
        assert!(!shown("side", at(0.0, 0.0, 100.5, 10.0), clip));
        assert!(!shown("bottom", at(0.0, 10.0, 50.0, 20.0), clip));
        assert!(!shown("nan", Rect::NAN, clip));
        let report = probe_end();
        let names: Vec<&str> = report.cut.iter().map(|cut| cut.what).collect();
        assert_eq!(names, ["side", "bottom", "nan"]);
        assert!(report.overlapped.is_empty());

        // Two texts on one spot. Two lines that only touch are fine, a text
        // faded out completely is not there, and a popover lies over a page
        // on its own layer.
        probe_begin();
        let spot = at(10.0, 10.0, 40.0, 16.0);
        assert!(shown("title", spot, Rect::EVERYTHING));
        assert!(shown("title", spot, Rect::EVERYTHING));
        assert!(shown("small", at(10.0, 26.0, 40.0, 16.0), Rect::EVERYTHING));
        assert!(fits(
            "faded",
            spot,
            Rect::EVERYTHING,
            page,
            Color32::TRANSPARENT
        ));
        assert!(fits(
            "over",
            spot,
            Rect::EVERYTHING,
            popover,
            Color32::WHITE
        ));
        // Out of sight entirely: not even counted.
        assert!(shown("gone", spot, at(200.0, 200.0, 10.0, 10.0)));
        let report = probe_end();
        assert!(report.cut.is_empty());
        assert_eq!(report.overlapped.len(), 1);
        assert_eq!(report.overlapped[0].first.0, "title");

        // With no probe running, a bad rect is still reported as one.
        assert!(!shown("outside", Rect::EVERYTHING, clip));
        assert_eq!(probe_end(), Report::default());
    }
}
