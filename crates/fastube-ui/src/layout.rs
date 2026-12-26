//! Sizes and the arithmetic every screen shares: grids, breakpoints and the
//! fullscreen column split. Layout rule 2 lives here: cells never stretch and
//! leftover space stays at the right.

/// Sizes in points from the design.
pub mod size {
    pub const TITLE_H: f32 = 56.0;
    pub const BAR_H: f32 = 86.0;
    pub const SIDEBAR: f32 = 236.0;
    pub const SIDEBAR_MIN: f32 = 200.0;
    pub const SIDEBAR_MAX: f32 = 300.0;
    pub const RAIL: f32 = 64.0;
    pub const NAV_ITEM: f32 = 42.0;
    pub const NAV_ICON: f32 = 19.0;
    pub const SIDEBAR_ROW: f32 = 48.0;
    pub const QUEUE: f32 = 340.0;
    pub const QUEUE_MIN: f32 = 300.0;
    pub const QUEUE_MAX: f32 = 720.0;
    /// Below this window width the queue floats instead of docking.
    pub const QUEUE_FLOATS_BELOW: f32 = 1000.0;
    pub const CARD: f32 = 180.0;
    pub const CARD_GAP: f32 = 18.0;
    pub const CARD_RADIUS: u8 = 8;
    pub const THUMB_RADIUS: u8 = 5;
    pub const PANEL_RADIUS: u8 = 14;
    pub const MENU_RADIUS: u8 = 14;
    pub const MENU_ROW_RADIUS: u8 = 8;
    /// A page row: a cover, and three lines of text a little shorter than it.
    pub const ROW: f32 = 64.0;
    pub const THUMB: f32 = 52.0;
    /// A queue row: a cover, and two lines of text.
    pub const ROW_DENSE: f32 = 56.0;
    pub const THUMB_DENSE: f32 = 40.0;
    /// A page row narrower than this has no album column.
    pub const ROW_ALBUM_MIN: f32 = 620.0;
    pub const PILL_H: f32 = 38.0;
    pub const CHIP_H: f32 = 34.0;
    pub const SEARCH_H: f32 = 42.0;
    pub const SEARCH_MAX_W: f32 = 560.0;
    pub const TOGGLE_W: f32 = 44.0;
    pub const TOGGLE_H: f32 = 26.0;
    pub const CONTENT_LEFT: f32 = 28.0;
    pub const CONTENT_TOP: f32 = 18.0;
    pub const CONTENT_BOTTOM: f32 = 40.0;
    pub const WINDOW_MIN: (f32, f32) = (760.0, 480.0);
    pub const WINDOW_DEFAULT: (f32, f32) = (1200.0, 780.0);
    pub const VIDEO_CARD: (f32, f32) = (320.0, 180.0);
    pub const NOTCH_H: f32 = 32.0;
    pub const NOTCH_BUTTON: (f32, f32) = (30.0, 24.0);
    pub const WINDOW_BUTTON_GLYPH: f32 = 10.0;
    pub const PLAY_DISC: f32 = 46.0;
    pub const FS_PLAY_DISC: f32 = 48.3;
    pub const ICON_BUTTON: f32 = 36.0;
    pub const BAR_ART: f32 = 60.0;
    pub const VOLUME_SLIDER: (f32, f32) = (90.0, 20.0);
    pub const PAGE_COVER: f32 = 232.0;
    pub const PAGE_COVER_RADIUS: u8 = 10;
    pub const TOP_RESULT: (f32, f32, f32) = (260.0, 420.0, 236.0);
    pub const TOP_RESULT_RADIUS: u8 = 14;
    pub const AVATAR_BIG: f32 = 110.0;
    pub const RESIZE_BORDER: f32 = 5.0;
    pub const RESIZE_CORNER: f32 = 14.0;
    /// The devices popover and its rows.
    pub const POPOVER_W: f32 = 360.0;
    pub const OUTPUT_ROW: f32 = 32.0;
    pub const DEVICE_ROW: f32 = 42.0;
    pub const FIELD_H: f32 = 36.0;
    pub const QR: f32 = 56.0;
}

/// How many cells of `cell` points fit in `width` with `gap` between them.
pub fn grid(width: f32, cell: f32, gap: f32) -> usize {
    if width <= 0.0 || cell <= 0.0 {
        return 0;
    }
    ((width + gap) / (cell + gap)).floor().max(0.0) as usize
}

/// Columns of the quick-picks grid on Home.
pub fn quick_picks_cols(width: f32) -> usize {
    ((width + 16.0) / 376.0).round().max(1.0) as usize
}

/// Height of the artist hero banner for a banner `width` points wide.
pub fn artist_banner_h(width: f32) -> f32 {
    (width * 0.34).clamp(240.0, 380.0)
}

/// Width of the sidebar as drawn right now.
pub fn sidebar_width(expanded: bool, preference: f32) -> f32 {
    if expanded {
        preference.clamp(size::SIDEBAR_MIN, size::SIDEBAR_MAX)
    } else {
        size::RAIL
    }
}

/// Below `QUEUE_FLOATS_BELOW` a right panel would leave the page too narrow
/// to lay out, so it floats over the page's right side instead of taking
/// room from it.
pub fn panel_floats(window_width: f32) -> bool {
    window_width < size::QUEUE_FLOATS_BELOW
}

/// Which player bar controls fit at a window `width`. Controls fold in this
/// order as the window narrows: lyrics, shuffle and repeat, add / dislike /
/// menu, queue, the volume slider (it becomes an icon), then the time labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarFold {
    pub lyrics: bool,
    pub shuffle_repeat: bool,
    pub extras: bool,
    pub queue: bool,
    pub volume_slider: bool,
    pub time: bool,
}

impl BarFold {
    pub const FULL: Self = Self {
        lyrics: true,
        shuffle_repeat: true,
        extras: true,
        queue: true,
        volume_slider: true,
        time: true,
    };

    /// Widths are chosen so the left cluster (art, title, extra buttons) and
    /// the transport never overlap: the transport keeps a 214 point minimum,
    /// centred on the window.
    pub fn at(width: f32) -> Self {
        let mut fold = Self::FULL;
        fold.lyrics = width >= 1280.0;
        fold.shuffle_repeat = width >= 1180.0;
        fold.extras = width >= 1040.0;
        fold.queue = width >= 940.0;
        fold.volume_slider = width >= 860.0;
        fold.time = width >= 780.0;
        fold
    }
}

/// Column split of the fullscreen view. `a` is the width left of the queue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FsColumns {
    pub art: f32,
    pub lyrics: f32,
    /// Side of the cover.
    pub cover: f32,
}

/// Art column = clamp(a x 0.46, 360, a x 0.6); cover side =
/// min(art x 0.64, height x 0.5, 720).
pub fn fullscreen(a: f32, height: f32) -> FsColumns {
    let a = a.max(0.0);
    let max = a * 0.6;
    let art = (a * 0.46).clamp(360.0_f32.min(max), max);
    let lyrics = a - art;
    let cover = (art * 0.64).min(height * 0.5).clamp(0.0, 720.0);
    FsColumns { art, lyrics, cover }
}

/// Rows of a list that can overlap `viewport`, given `count` rows of
/// `row_h` points starting at `top`.
pub fn visible_rows(
    viewport_top: f32,
    viewport_bottom: f32,
    top: f32,
    row_h: f32,
    count: usize,
) -> std::ops::Range<usize> {
    if row_h <= 0.0 || count == 0 {
        return 0..0;
    }
    let first = ((viewport_top - top) / row_h).floor().max(0.0) as usize;
    let last = ((viewport_bottom - top) / row_h).ceil().max(0.0) as usize;
    first.min(count)..last.min(count).max(first.min(count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_counts_whole_cells_and_never_stretches() {
        assert_eq!(grid(0.0, 180.0, 18.0), 0);
        assert_eq!(grid(-5.0, 180.0, 18.0), 0);
        assert_eq!(grid(180.0, 180.0, 18.0), 1);
        assert_eq!(grid(377.9, 180.0, 18.0), 1);
        assert_eq!(grid(378.0, 180.0, 18.0), 2);
        // 1200 window with sidebar and queue open.
        assert_eq!(grid(1200.0 - 236.0 - 340.0 - 28.0, 180.0, 18.0), 3);
        // 1920 window with the sidebar open.
        assert_eq!(grid(1920.0 - 236.0 - 28.0, 180.0, 18.0), 8);
    }

    #[test]
    fn quick_picks_round_to_the_nearest_column_but_at_least_one() {
        assert_eq!(quick_picks_cols(300.0), 1);
        assert_eq!(quick_picks_cols(376.0), 1);
        assert_eq!(quick_picks_cols(564.0), 2);
        assert_eq!(quick_picks_cols(1320.0), 4);
    }

    #[test]
    fn artist_banner_is_clamped() {
        assert_eq!(artist_banner_h(400.0), 240.0);
        assert_eq!(artist_banner_h(1000.0), 340.0);
        assert_eq!(artist_banner_h(2000.0), 380.0);
    }

    #[test]
    fn sidebar_width_follows_the_preference_inside_its_range() {
        assert_eq!(sidebar_width(true, 150.0), 200.0);
        assert_eq!(sidebar_width(true, 260.0), 260.0);
        assert_eq!(sidebar_width(true, 400.0), 300.0);
        assert_eq!(sidebar_width(false, 260.0), 64.0);
    }

    #[test]
    fn bar_controls_fold_in_the_designed_order() {
        assert_eq!(BarFold::at(1280.0), BarFold::FULL);
        assert!(!BarFold::at(1279.0).lyrics);
        let fold = BarFold::at(1100.0);
        assert!(!fold.lyrics && !fold.shuffle_repeat);
        assert!(fold.extras && fold.queue && fold.volume_slider && fold.time);
        let fold = BarFold::at(980.0);
        assert!(!fold.extras);
        assert!(fold.queue && fold.volume_slider && fold.time);
        let fold = BarFold::at(900.0);
        assert!(!fold.queue);
        assert!(fold.volume_slider && fold.time);
        let fold = BarFold::at(800.0);
        assert!(!fold.volume_slider);
        assert!(fold.time);
        assert!(!BarFold::at(779.0).time);
    }

    #[test]
    fn fullscreen_columns_share_the_width() {
        let wide = fullscreen(1920.0, 1080.0);
        assert!((wide.art - 883.2).abs() < 0.01);
        assert!((wide.art + wide.lyrics - 1920.0).abs() < 0.01);
        // Half the window height (540) is smaller than 64% of the art column.
        assert!((wide.cover - 540.0).abs() < 0.01);

        // Narrow: the art column bottoms out at 60% of what is left.
        let narrow = fullscreen(560.0, 480.0);
        assert!((narrow.art - 336.0).abs() < 0.01);
        assert!((narrow.cover - 215.04).abs() < 0.01);

        // Short window: the height caps the cover.
        let short = fullscreen(1280.0, 400.0);
        assert_eq!(short.cover, 200.0);

        assert_eq!(fullscreen(0.0, 1080.0).art, 0.0);
    }

    #[test]
    fn visible_rows_cover_the_viewport_and_stay_in_range() {
        assert_eq!(visible_rows(0.0, 280.0, 0.0, 56.0, 100), 0..5);
        assert_eq!(visible_rows(112.0, 300.0, 0.0, 56.0, 3), 2..3);
        assert_eq!(visible_rows(-50.0, 10.0, 0.0, 56.0, 10), 0..1);
        assert_eq!(visible_rows(0.0, 100.0, 0.0, 56.0, 0), 0..0);
        assert_eq!(visible_rows(0.0, 100.0, 0.0, 0.0, 10), 0..0);
    }
}
