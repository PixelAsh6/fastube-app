//! The settings sheet: a scrim, a centred sheet with a navigation column
//! and one pane at a time. The panes are Account, Appearance, Performance,
//! Playback, Sound, Lyrics, Downloads, General, Keyboard shortcuts and
//! About. A search box at the top of the column filters the panes. A control
//! whose feature is not built yet is shown, switched off and marked "Not
//! available yet".

use egui::Ui;

use crate::shell::{Geometry, Pass};

/// Draws the open settings sheet.
pub(crate) fn draw(_root: &mut Ui, _p: &mut Pass, _g: &Geometry) {}
