//! The dialogs that wait for an answer: the add-to-playlist picker and the
//! confirmation of a destructive step. Both sit on a scrim over everything
//! else, and Escape or a click outside puts them away.

use egui::Ui;

use crate::shell::{Geometry, Pass};

/// Draws the open dialog.
pub(crate) fn draw(_root: &mut Ui, _p: &mut Pass, _g: &Geometry) {}
