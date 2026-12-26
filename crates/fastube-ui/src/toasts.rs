//! Toasts: one line at a time, centred above the player bar, in for a
//! quarter of a second, shown for four, gone in four tenths. It carries an
//! optional action, such as Undo after the queue is cleared.

use egui::Ui;

use crate::shell::{Geometry, Pass};

/// Draws the toast, when the model has one.
pub(crate) fn draw(_root: &mut Ui, _p: &mut Pass, _g: &Geometry) {}
