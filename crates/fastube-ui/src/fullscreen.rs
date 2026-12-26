//! The fullscreen view: the cover, the title and the seek row in one
//! column and the lyrics in another, with the queue on the right when Q is
//! pressed. Entered with F or the bar's fullscreen button; left with Escape
//! or F.

use egui::Ui;

use crate::shell::{Geometry, Pass};

/// Draws the fullscreen view over the whole window.
pub(crate) fn draw(_root: &mut Ui, _p: &mut Pass, _g: &Geometry) {}
